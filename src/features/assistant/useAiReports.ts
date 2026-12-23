import { useCallback, useEffect, useRef, useState } from "react";
import type {
  AiReport,
  AiReportSchedule,
  AiReportsPayload,
} from "../../contract";
import { useSnackbar } from "../../components/Snackbar";
import type { CallFn } from "./AiSettings";

/**
 * Intervalo do agendamento proativo enquanto o app está aberto (Fase 6.6):
 * a cada minuto a UI chama `ai_ensure_due_reports` (idempotente no
 * backend). Não há segundo plano com o app fechado — o timer só existe
 * enquanto o shell está montado, desbloqueado, com perfil ativo.
 */
export const AI_REPORTS_POLL_MS = 60_000;

export interface UseAiReportsOptions {
  call: CallFn;
  /** Falso = perfil sem módulo `ai`, app bloqueado ou sem perfil: nada é consultado. */
  enabled: boolean;
  /** Identidade estável do perfil ativo; trocar de perfil reinicia tudo. */
  profileKey?: string;
  pollMs?: number;
}

export type AiReportsController = ReturnType<typeof useAiReports>;

type RefreshReportsFn = (
  options?: { silent?: boolean; explicit?: boolean },
) => Promise<AiReportsPayload | null>;
type GenerateReportFn = (period?: string) => Promise<any>;
type OpenReportFn = (report: AiReport) => Promise<AiReport | null>;

function errText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

function isReport(value: any): value is AiReport {
  return Boolean(
    value &&
      typeof value === "object" &&
      typeof value.id === "string" &&
      typeof value.period === "string",
  );
}

/**
 * Estado dos relatórios proativos (Fase 6.6/6D), compartilhado pelo shell
 * (badge de não lidos + timer de `ai_ensure_due_reports`) e pela central
 * de relatórios. Ao ativar/trocar de perfil, chama na hora
 * `ai_ensure_due_reports` e em seguida `ai_list_reports`; o mesmo
 * `ensure` se repete a cada `pollMs` enquanto habilitado. Erros do
 * `ensure` em segundo plano são silenciosos; a listagem explícita
 * (`refresh`) expõe o erro para a central mostrar com "tentar de novo".
 */
export function useAiReports({
  call,
  enabled,
  profileKey = "perfil-atual",
  pollMs = AI_REPORTS_POLL_MS,
}: UseAiReportsOptions) {
  const [reports, setReports] = useState<AiReport[]>([]);
  const [unreadCount, setUnreadCount] = useState(0);
  const [schedule, setSchedule] = useState<AiReportSchedule | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [generating, setGenerating] = useState(false);
  const [openingId, setOpeningId] = useState<string | null>(null);
  const snackbar = useSnackbar();
  const refreshRef = useRef<RefreshReportsFn | null>(null);
  const generateReportRef = useRef<GenerateReportFn | null>(null);
  const openReportRef = useRef<OpenReportFn | null>(null);

  const callRef = useRef(call);
  callRef.current = call;
  const enabledRef = useRef(enabled);
  enabledRef.current = enabled;
  const sequenceRef = useRef(0);

  const applyListPayload = useCallback((payload: any) => {
    const list: AiReport[] = Array.isArray(payload?.reports)
      ? payload.reports.filter(isReport)
      : [];
    setReports(list);
    setUnreadCount(
      typeof payload?.unreadCount === "number" && Number.isFinite(payload.unreadCount)
        ? payload.unreadCount
        : list.filter((report) => !report.readAt).length,
    );
    if (payload?.schedule) setSchedule(payload.schedule);
  }, []);

  const refresh = useCallback(
    async (
      options: { silent?: boolean; explicit?: boolean } = {},
    ): Promise<AiReportsPayload | null> => {
      if (!enabledRef.current) return null;
      const sequence = sequenceRef.current;
      const explicit = options.explicit === true;
      const token = explicit ? snackbar.getSessionToken() : null;
      if (!options.silent) {
        setLoading(true);
        if (explicit) setError("");
      }
      try {
        const payload = await callRef.current("ai_list_reports");
        if (sequence !== sequenceRef.current || !enabledRef.current) return null;
        applyListPayload(payload);
        setError("");
        if (
          explicit &&
          token !== null &&
          snackbar.isSessionCurrent(token) &&
          sequence === sequenceRef.current
        ) {
          snackbar.success("Relatórios atualizados.", {
            key: "ai.report.refresh",
          });
        }
        return (payload ?? null) as AiReportsPayload | null;
      } catch (e) {
        if (sequence === sequenceRef.current && !options.silent) {
          if (explicit) {
            if (token !== null && snackbar.isSessionCurrent(token)) {
              snackbar.error(
                errText(e).trim() || "Não foi possível atualizar os relatórios.",
                {
                  key: "ai.report.refresh",
                  action: {
                    label: "Tentar novamente",
                    onClick: () =>
                      void refreshRef.current?.({ explicit: true }),
                  },
                },
              );
            }
          } else {
            setError(errText(e));
          }
        }
        return null;
      } finally {
        if (sequence === sequenceRef.current && !options.silent) {
          setLoading(false);
        }
      }
    },
    [applyListPayload, snackbar],
  );

  refreshRef.current = refresh;

  /**
   * Chama `ai_ensure_due_reports` (gera o vencido, se devido) e relê a
   * lista para o badge/central refletirem o resultado. Silencioso por
   * desenho: falha de fundo não derruba a tela nem limpa o que já foi
   * carregado. Com `visibleListError`, a listagem seguinte expõe erro
   * (usado apenas na carga inicial da central).
   */
  const ensureDue = useCallback(
    async (options: { visibleListError?: boolean } = {}) => {
      if (!enabledRef.current) return null;
      const sequence = sequenceRef.current;
      let due: any = null;
      try {
        due = await callRef.current("ai_ensure_due_reports");
      } catch {
        // Silencioso: sem permissão/rede o badge mantém o último valor.
        due = null;
      }
      if (sequence !== sequenceRef.current || !enabledRef.current) return due;
      if (due && typeof due.unreadCount === "number") {
        setUnreadCount(due.unreadCount);
      }
      if (due?.schedule) setSchedule(due.schedule);
      await refresh(
        options.visibleListError
          ? { silent: false, explicit: false }
          : { silent: true },
      );
      return due;
    },
    [refresh],
  );

  useEffect(() => {
    sequenceRef.current += 1;
    if (!enabled) {
      setReports([]);
      setUnreadCount(0);
      setSchedule(null);
      setSelectedId(null);
      setError("");
      setLoading(false);
      setOpeningId(null);
      return;
    }
    const sequence = sequenceRef.current;
    setReports([]);
    setUnreadCount(0);
    setSelectedId(null);
    setError("");
    setLoading(true);
    void ensureDue({ visibleListError: true }).finally(() => {
      if (sequence === sequenceRef.current) setLoading(false);
    });
    const timer = window.setInterval(() => {
      void ensureDue();
    }, pollMs);
    return () => {
      window.clearInterval(timer);
    };
    // Depende só de habilitado/perfil/intervalo: o `call` do shell é
    // estável e lido via ref.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, profileKey, pollMs]);

  /**
   * Abre um relatório: busca o detalhe (`ai_get_report`, com fallback
   * para o item da lista) e marca como lido (`ai_mark_report_read`)
   * quando ainda não lido, atualizando badge/lista na hora.
   */
  const openReport = useCallback(async (report: AiReport) => {
    if (!enabledRef.current) return null;
    setOpeningId(report.id);
    const token = snackbar.getSessionToken();
    try {
      let detailed: AiReport = report;
      try {
        const got = await callRef.current("ai_get_report", { id: report.id });
        if (got && typeof got === "object" && typeof got.period === "string" && typeof got.content === "string") {
          detailed = { ...report, ...(got as AiReport) };
        }
      } catch (e) {
        if (snackbar.isSessionCurrent(token)) {
          snackbar.error(
            errText(e).trim() || "Não foi possível abrir o relatório.",
            {
              key: "ai.report.open",
              action: {
                label: "Tentar novamente",
                onClick: () => void openReportRef.current?.(report),
              },
            },
          );
        }
        return null;
      }
      setSelectedId(detailed.id);
      if (!detailed.readAt) {
        const marked = await callRef.current("ai_mark_report_read", {
          id: detailed.id,
        });
        const readAt =
          typeof marked?.readAt === "string" && marked.readAt
            ? marked.readAt
            : new Date().toISOString();
        setReports((current) =>
          current.map((item) =>
            item.id === detailed.id ? { ...item, readAt } : item,
          ),
        );
        if (typeof marked?.unreadCount === "number") {
          setUnreadCount(marked.unreadCount);
        } else {
          setUnreadCount((current) => Math.max(0, current - 1));
        }
      }
      return detailed;
    } catch (e) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(
          errText(e).trim() || "Não foi possível marcar o relatório como lido.",
          {
            key: "ai.report.mark-read",
            action: {
              label: "Tentar novamente",
              onClick: () => void openReportRef.current?.(report),
            },
          },
        );
      }
      return null;
    } finally {
      setOpeningId(null);
    }
  }, [snackbar]);

  openReportRef.current = openReport;

  /** Gera sob demanda (`ai_generate_report`) e relê a lista. */
  const generateReport = useCallback(
    async (period?: string) => {
      if (!enabledRef.current) return null;
      setGenerating(true);
      setError("");
      const token = snackbar.getSessionToken();
      try {
        const result = period
          ? await callRef.current("ai_generate_report", { period })
          : await callRef.current("ai_generate_report", {});
        const createdReport: AiReport | undefined = isReport(result?.report)
          ? result.report
          : undefined;
        const listed = await refresh({ silent: true });
        if (createdReport) {
          setSelectedId(createdReport.id);
          const alreadyListed = Array.isArray(listed?.reports)
            ? listed.reports.some((item: any) => item?.id === createdReport.id)
            : false;
          if (!alreadyListed) {
            setReports((current) =>
              current.some((item) => item.id === createdReport.id)
                ? current
                : [createdReport, ...current],
            );
            if (!createdReport.readAt) {
              setUnreadCount((current) => current + 1);
            }
          }
          if (snackbar.isSessionCurrent(token)) {
            snackbar.success(
              result?.created === false
                ? `Relatório de ${createdReport.period} já existia e foi mantido.`
                : `Relatório de ${createdReport.period} gerado.`,
              { key: "ai.report.generate" },
            );
          }
        } else if (snackbar.isSessionCurrent(token)) {
          snackbar.success("Verificação de relatórios vencidos concluída.", {
            key: "ai.report.generate",
          });
        }
        return result;
      } catch (e) {
        if (snackbar.isSessionCurrent(token)) {
          snackbar.error(
            errText(e).trim() || "Não foi possível gerar o relatório.",
            {
              key: "ai.report.generate",
              action: {
                label: "Tentar novamente",
                onClick: () => void generateReportRef.current?.(period),
              },
            },
          );
        }
        return null;
      } finally {
        setGenerating(false);
      }
    },
    [refresh, snackbar],
  );

  generateReportRef.current = generateReport;

  const selectedReport =
    (selectedId ? reports.find((report) => report.id === selectedId) : undefined) ??
    null;

  return {
    enabled,
    reports,
    unreadCount,
    schedule,
    selectedId,
    selectedReport,
    loading,
    error,
    generating,
    openingId,
    setError,
    refresh,
    ensureDue,
    openReport,
    generateReport,
  };
}

export default useAiReports;
