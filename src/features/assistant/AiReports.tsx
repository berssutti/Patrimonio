import "./assistant.css";
import { useEffect, useId, useRef, useState } from "react";
import {
  Bot,
  ExternalLink,
  FileText,
  LoaderCircle,
  RefreshCw,
  Sparkles,
} from "lucide-react";
import type {
  AiReport,
  AiReportEvidence,
  AssistantScreenContext,
} from "../../contract";
import { Badge, EmptyState, Money, formatDate, formatMonth, shiftMonth, todayIso } from "../../ui";
import { Alert } from "../../components/Alert";
import type { CallFn } from "./AiSettings";
import type { AiReportsController } from "./useAiReports";

/**
 * Central de relatórios proativos (Fase 6.6, interface 6D).
 *
 * Consome o backend determinístico da 6B (`ai_list_reports`,
 * `ai_get_report`, `ai_mark_report_read`, `ai_generate_report`; o
 * `ai_ensure_due_reports` periódico é do hook no shell). Cada evidência
 * vira uma fonte clicável: `evidenceDestination` traduz o `kind` para a
 * tela de origem existente no shell, com mês/categoria/meta/fatura —
 * evidência sem tela conhecida degrada para texto com aviso claro.
 * "Explicar com IA" apenas pré-preenche o assistente (drawer ou página)
 * com a pergunta e o contexto da tela; nada é enviado fora das regras
 * de privacidade/aprovação/limite do chat existente.
 */

export type EvidenceDestination = {
  page: string;
  month?: string;
  categoryId?: string;
  goalId?: string;
  invoiceKey?: string;
  diagnosisId?: string;
};

export type AiReportExplainRequest = {
  question: string;
  context: AssistantScreenContext;
  report: AiReport;
  evidence?: AiReportEvidence;
};

export type AiReportsProps = {
  /** Controller do shell (`useAiReports`): fonte única do badge/lista. */
  controller: AiReportsController;
  /** Chamado para buscar `ai_settings` (disponibilidade do "Explicar com IA"). */
  call?: CallFn;
  /** Navegação para a tela de origem da evidência (shell). */
  onEvidenceNavigate?: (destination: EvidenceDestination) => void;
  /** Abre o assistente com a pergunta/contexto pré-preenchidos (shell). */
  onExplain?: (request: AiReportExplainRequest) => void;
  /** Força o motivo de indisponibilidade do botão de IA (testes/standalone). */
  explainBlockedReason?: string | null;
};

/** Rótulos em português dos tipos de evidência do backend (6B). */
export const EVIDENCE_KIND_LABELS: Record<string, string> = {
  monthly_summary: "Resumo do mês",
  category_change: "Variação por categoria",
  budget_over: "Orçamento excedido",
  invoice_open: "Faturas em aberto",
  goal_attention: "Meta em atenção",
  diagnosis: "Diagnóstico",
};

function firstInvoiceKey(evidence: AiReportEvidence): string | undefined {
  const invoices = (evidence.detail as any)?.invoices;
  if (Array.isArray(invoices)) {
    for (const invoice of invoices) {
      if (typeof invoice?.key === "string" && invoice.key) return invoice.key;
    }
  }
  if (evidence.id && evidence.id !== "invoices:open") return evidence.id;
  return undefined;
}

/**
 * Traduz uma evidência para a tela de origem. Regras (sem inventar
 * destinos): resumo/diagnóstico → Visão geral no mês; variação de
 * categoria → Transações filtradas por mês+categoria; orçamento
 * excedido → Orçamento no mês; fatura → Cartões com a fatura focada;
 * meta → Objetivos com a meta destacada. `kind` desconhecido → `null`.
 */
export function evidenceDestination(
  evidence: AiReportEvidence,
): EvidenceDestination | null {
  const month =
    typeof evidence.month === "string" && /^\d{4}-\d{2}$/.test(evidence.month)
      ? evidence.month
      : undefined;
  const categoryId = evidence.categoryId || undefined;
  switch (evidence.kind) {
    case "monthly_summary":
      return { page: "Visão geral", ...(month ? { month } : {}) };
    case "diagnosis":
      return {
        page: "Visão geral",
        ...(month ? { month } : {}),
        ...(evidence.id ? { diagnosisId: evidence.id } : {}),
      };
    case "category_change":
      return {
        page: "Transações",
        ...(month ? { month } : {}),
        ...(categoryId ? { categoryId } : {}),
      };
    case "budget_over":
      return {
        page: "Orçamento",
        ...(month ? { month } : {}),
        ...(categoryId ? { categoryId } : {}),
      };
    case "invoice_open": {
      const invoiceKey = firstInvoiceKey(evidence);
      return {
        page: "Cartões",
        ...(month ? { month } : {}),
        ...(invoiceKey ? { invoiceKey } : {}),
      };
    }
    case "goal_attention": {
      const goalId = evidence.goalId || evidence.id || undefined;
      return { page: "Objetivos", ...(month ? { month } : {}), ...(goalId ? { goalId } : {}) };
    }
    default:
      return null;
  }
}

function centsText(value: number): string {
  return new Intl.NumberFormat("pt-BR", {
    style: "currency",
    currency: "BRL",
  }).format(value / 100);
}

function humanize(key: string): string {
  const labels: Record<string, string> = {
    plannedCents: "Planejado",
    actualCents: "Realizado",
    overCents: "Excedeu",
    currentCents: "Mês atual",
    previousCents: "Mês anterior",
    deltaCents: "Variação",
    incomeCents: "Receitas",
    expenseCents: "Despesas",
    netCents: "Economia",
    remainingCents: "Restante",
    targetCents: "Meta",
    partial: "Dados parciais",
    hasData: "Com movimentações",
    reachesTarget: "Atinge a meta na projeção",
    compatibilityAttention: "Compatibilidade em atenção",
    status: "Situação",
    unit: "Unidade",
    basisPoints: "Progresso",
    savingsRatePercent: "Taxa de poupança",
    previousSavingsRatePercent: "Taxa de poupança anterior",
    count: "Quantidade",
    overdue: "Vencida",
  };
  if (labels[key]) return labels[key];
  return key
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/Cents$/, "")
    .trim();
}

type DetailEntry = { label: string; cents?: number; text?: string };

/** Linhas conferíveis do `detail` da evidência (sem inventar valores). */
export function evidenceDetailEntries(evidence: AiReportEvidence): DetailEntry[] {
  const detail = (evidence.detail ?? {}) as Record<string, unknown>;
  const entries: DetailEntry[] = [];
  for (const [key, value] of Object.entries(detail)) {
    if (value == null || key === "invoices" || key === "threshold") continue;
    const label = humanize(key);
    if (typeof value === "number" && /Cents$/.test(key)) {
      entries.push({ label, cents: value });
    } else if (typeof value === "boolean") {
      entries.push({ label, text: value ? "Sim" : "Não" });
    } else if (typeof value === "number") {
      if (/Percent$/.test(key)) {
        entries.push({
          label,
          text: `${value.toLocaleString("pt-BR", { maximumFractionDigits: 1 })}%`,
        });
      } else if (key === "basisPoints") {
        entries.push({
          label,
          text: `${(value / 100).toLocaleString("pt-BR", { maximumFractionDigits: 1 })}% da meta`,
        });
      } else {
        entries.push({ label, text: String(value) });
      }
    } else if (typeof value === "string" && value.trim()) {
      if (key === "status") continue; // aparece como selo na linha principal
      entries.push({ label, text: value });
    }
  }
  return entries;
}

function evidenceValueText(evidence: AiReportEvidence): string {
  if (typeof evidence.valueCents === "number") return centsText(evidence.valueCents);
  if (evidence.valueBrl) return evidence.valueBrl;
  return "";
}

/** Pergunta pronta para o assistente sobre o relatório inteiro. */
export function buildReportExplainRequest(
  report: AiReport,
): AiReportExplainRequest {
  const [firstLine, secondLine] = (report.content || "").split("\n");
  const summary = [secondLine, firstLine]
    .filter((line) => line && !/^Revisão mensal/.test(line))
    .join(" ")
    .slice(0, 280);
  return {
    question:
      `Explique a revisão mensal de ${formatMonth(report.period)} (${report.period}).` +
      (summary ? ` Resumo do relatório: ${summary}.` : "") +
      " Quais pontos merecem atenção e quais evidências devo conferir?",
    context: {
      page: "Relatórios proativos",
      section: "Revisão mensal",
      month: report.period,
    },
    report,
  };
}

/** Pergunta pronta para o assistente sobre uma afirmação/evidência. */
export function buildEvidenceExplainRequest(
  report: AiReport,
  evidence: AiReportEvidence,
): AiReportExplainRequest {
  const kindLabel = EVIDENCE_KIND_LABELS[evidence.kind] || "Evidência";
  const valueText = evidenceValueText(evidence);
  const detail = evidenceDetailEntries(evidence)
    .map((entry) =>
      entry.cents != null
        ? `${entry.label}: ${centsText(entry.cents)}`
        : `${entry.label}: ${entry.text}`,
    )
    .join("; ");
  const filters: Record<string, string> = {};
  if (
    (evidence.kind === "category_change" || evidence.kind === "budget_over") &&
    evidence.label
  ) {
    filters.category = evidence.label;
  }
  return {
    question:
      `Explique esta afirmação do relatório de ${formatMonth(report.period)}: ` +
      `${kindLabel} — ${evidence.label}` +
      (valueText ? ` (${valueText})` : "") +
      (detail ? `. Detalhes conferíveis: ${detail}.` : ".") +
      " O que significam esses números e o que devo conferir nos dados de origem?",
    context: {
      page: "Relatórios proativos",
      section: kindLabel,
      month: evidence.month || report.period,
      ...(Object.keys(filters).length ? { filters } : {}),
    },
    report,
    evidence,
  };
}

/**
 * Motivo para o botão "Explicar com IA" ficar desabilitado, a partir do
 * payload de `ai_settings` (as mesmas regras do composer do chat):
 * modo desativado, limite mensal bloqueado ou chave ausente. `null` =
 * disponível; payload ausente = indisponível nesta sessão.
 */
export function explainBlockReasonFromSettings(payload: any): string | null {
  if (!payload?.settings || typeof payload.settings !== "object") {
    return "Assistente IA indisponível nesta sessão.";
  }
  if (payload.settings.privacyMode === "disabled") {
    return "Inteligência artificial desativada — reative em Configurações > Inteligência artificial.";
  }
  if (payload.monthlyUsage?.blocked) {
    return "Limite mensal de IA atingido — aumente o limite em Configurações > Inteligência artificial.";
  }
  const preset = Array.isArray(payload.presets)
    ? payload.presets.find((p: any) => p?.id === payload.settings.provider)
    : undefined;
  if (preset?.requiresKey && !payload.hasKey) {
    return "Chave do provedor não configurada — configure em Configurações > Inteligência artificial.";
  }
  return null;
}

function previousMonth(): string {
  return shiftMonth(todayIso().slice(0, 7), -1);
}

export function AiReports({
  controller,
  call,
  onEvidenceNavigate,
  onExplain,
  explainBlockedReason,
}: AiReportsProps) {
  const uid = useId().replace(/[:]/g, "");
  const {
    reports,
    unreadCount,
    schedule,
    selectedReport,
    loading,
    error,
    generating,
    openingId,
    refresh,
    openReport,
    generateReport,
  } = controller;
  const [generateMonth, setGenerateMonth] = useState(previousMonth);
  const [settingsBlock, setSettingsBlock] = useState<string | null | undefined>(
    explainBlockedReason !== undefined ? explainBlockedReason : undefined,
  );
  const callRef = useRef(call);
  callRef.current = call;

  // Disponibilidade do "Explicar com IA": lida de `ai_settings` uma vez
  // (o envio continua passando por todas as regras do chat ao enviar).
  useEffect(() => {
    if (!controller.enabled) return;
    if (explainBlockedReason !== undefined) {
      setSettingsBlock(explainBlockedReason);
      return;
    }
    if (!callRef.current) {
      setSettingsBlock("Assistente IA indisponível nesta sessão.");
      return;
    }
    let cancelled = false;
    (async () => {
      try {
        const payload = await callRef.current?.("ai_settings");
        if (!cancelled) setSettingsBlock(explainBlockReasonFromSettings(payload));
      } catch {
        if (!cancelled) {
          setSettingsBlock("Assistente IA indisponível nesta sessão.");
        }
      }
    })();
    return () => {
      cancelled = true;
    };
    // Só na montagem: trocar de relatório não revalida o provedor.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  if (!controller?.enabled) return null;

  const blockedReason =
    explainBlockedReason !== undefined
      ? explainBlockedReason
      : settingsBlock === undefined
        ? "Assistente IA indisponível nesta sessão."
        : settingsBlock;
  const explainUnavailable = blockedReason != null || !onExplain;

  const scheduleText = schedule?.enabled
    ? `Agendamento ativo: revisão mensal no dia ${schedule.dayOfMonth} (configurável em Configurações > Inteligência artificial).`
    : "Agendamento desativado: gere sob demanda abaixo ou ative em Configurações > Inteligência artificial.";

  function handleExplain(request: AiReportExplainRequest) {
    if (explainUnavailable) return;
    onExplain?.(request);
  }

  const explainButton = (
    label: string,
    ariaLabel: string,
    onClick: () => void,
  ) => (
    <button
      type="button"
      className="button secondary small ai-report-explain"
      aria-label={ariaLabel}
      title={blockedReason ?? undefined}
      disabled={explainUnavailable}
      onClick={onClick}
    >
      <Bot size={14} aria-hidden="true" />
      {label}
    </button>
  );

  return (
    <section className="card ai-reports" aria-labelledby={`${uid}-title`}>
      <div className="panel-head ai-reports-head">
        <div>
          <h2 id={`${uid}-title`}>Relatórios proativos</h2>
          <p className="subtitle">
            Revisões mensais geradas localmente a partir dos dados do seu
            perfil, com as evidências de origem clicáveis. Abrir um
            relatório marca como lido.
          </p>
        </div>
        <span className="metric-icon" aria-hidden="true">
          <FileText size={16} />
        </span>
      </div>

      <div className="ai-reports-toolbar">
        <span className="ai-reports-schedule">
          <Sparkles size={14} aria-hidden="true" />
          <span>{scheduleText}</span>
        </span>
        <span
          className="ai-reports-unread"
          role="status"
          aria-label={`${unreadCount} relatório(s) não lido(s)`}
        >
          {unreadCount > 0 ? (
            <>
              <Badge tone="warning">{unreadCount} não lido(s)</Badge>
            </>
          ) : (
            <span className="muted">Nenhum não lido</span>
          )}
        </span>
      </div>

      <div className="ai-reports-generate">
        <label className="field ai-reports-generate-month" htmlFor={`${uid}-month`}>
          <span>Mês para gerar agora</span>
          <input
            id={`${uid}-month`}
            type="month"
            aria-label="Mês para gerar relatório"
            value={generateMonth}
            onChange={(e) => {
              if (e.target.value) setGenerateMonth(e.target.value);
            }}
          />
        </label>
        <button
          type="button"
          className="button secondary"
          disabled={generating}
          onClick={() => void generateReport(generateMonth)}
        >
          {generating ? (
            <LoaderCircle className="icon-spin" size={15} aria-hidden="true" />
          ) : (
            <FileText size={15} aria-hidden="true" />
          )}
          Gerar relatório
        </button>
        <button
          type="button"
          className="button secondary"
          disabled={loading}
          onClick={() => void refresh({ explicit: true })}
        >
          {loading ? (
            <LoaderCircle className="icon-spin" size={15} aria-hidden="true" />
          ) : (
            <RefreshCw size={15} aria-hidden="true" />
          )}
          Atualizar
        </button>
      </div>

      {error && (
        <Alert
          variant="error"
          message={error}
          action={{
            label: "Tentar novamente",
            onClick: () => void refresh({ explicit: true }),
          }}
        />
      )}

      {loading && reports.length === 0 ? (
        <p role="status" className="muted">
          <LoaderCircle className="icon-spin" size={15} aria-hidden="true" />{" "}
          Carregando relatórios…
        </p>
      ) : reports.length === 0 ? (
        <EmptyState
          icon={<FileText size={22} aria-hidden="true" />}
          title="Nenhum relatório ainda"
        >
          Quando o agendamento vencer (ou ao gerar sob demanda), a revisão
          mensal aparece aqui como não lida — sem rede e sem IA externa.
        </EmptyState>
      ) : (
        <div className="ai-reports-layout">
          <ul className="ai-reports-list" aria-label="Relatórios do perfil">
            {reports.map((report) => {
              const unread = !report.readAt;
              const selected = selectedReport?.id === report.id;
              return (
                <li key={report.id}>
                  <button
                    type="button"
                    className={
                      "ai-report-item" +
                      (unread ? " ai-report-item--unread" : "") +
                      (selected ? " ai-report-item--selected" : "")
                    }
                    aria-label={`Abrir relatório de ${formatMonth(report.period)}${unread ? ", não lido" : ""}`}
                    aria-current={selected ? "true" : undefined}
                    disabled={openingId === report.id}
                    onClick={() => void openReport(report)}
                  >
                    <span className="ai-report-item-main">
                      <strong>
                        {report.type === "monthly_review"
                          ? "Revisão mensal"
                          : report.type}
                      </strong>
                      <span>{formatMonth(report.period)}</span>
                      <span className="muted">
                        Gerado em {formatDate(report.createdAt)}
                      </span>
                    </span>
                    {unread ? (
                      <Badge tone="warning">Não lido</Badge>
                    ) : (
                      <Badge tone="positive">Lido</Badge>
                    )}
                  </button>
                </li>
              );
            })}
          </ul>

          {selectedReport ? (
            <article
              className="ai-report-detail"
              aria-label={`Relatório de ${formatMonth(selectedReport.period)}`}
            >
              <div className="ai-report-detail-head">
                <div>
                  <h3>
                    {selectedReport.type === "monthly_review"
                      ? "Revisão mensal"
                      : selectedReport.type}{" "}
                    · {formatMonth(selectedReport.period)}
                  </h3>
                  <p className="subtitle">
                    Gerado em {formatDate(selectedReport.createdAt)}
                    {selectedReport.readAt
                      ? ` · lido em ${formatDate(selectedReport.readAt)}`
                      : " · não lido"}
                    {" · "}gerado localmente, sem rede.
                  </p>
                </div>
                {explainButton(
                  "Explicar com IA",
                  `Explicar com IA o relatório de ${formatMonth(selectedReport.period)}`,
                  () => handleExplain(buildReportExplainRequest(selectedReport)),
                )}
              </div>

              {blockedReason && (
                <p className="field-hint ai-report-explain-blocked" role="note">
                  Explicar com IA indisponível: {blockedReason}
                </p>
              )}

              <div className="ai-report-content">
                {(selectedReport.content || "").split("\n").filter(Boolean).map((line, index) => (
                  <p key={index}>{line}</p>
                ))}
              </div>

              <h4 className="ai-report-evidence-title">
                Evidências e fontes clicáveis
              </h4>
              {Array.isArray(selectedReport.evidence) &&
              selectedReport.evidence.length ? (
                <ul className="ai-report-evidence-list">
                  {selectedReport.evidence.map((evidence, index) => {
                    const destination = evidenceDestination(evidence);
                    const kindLabel =
                      EVIDENCE_KIND_LABELS[evidence.kind] || "Evidência";
                    const detailEntries = evidenceDetailEntries(evidence);
                    const invoices = Array.isArray(
                      (evidence.detail as any)?.invoices,
                    )
                      ? ((evidence.detail as any).invoices as any[])
                      : [];
                    const diagnosisStatus =
                      typeof (evidence.detail as any)?.status === "string"
                        ? String((evidence.detail as any).status)
                        : "";
                    return (
                      <li className="ai-report-evidence" key={`${evidence.kind}-${index}`}>
                        <div className="ai-report-evidence-head">
                          <Badge
                            tone={
                              diagnosisStatus === "critical"
                                ? "negative"
                                : diagnosisStatus === "attention"
                                  ? "warning"
                                  : "neutral"
                            }
                          >
                            {kindLabel}
                          </Badge>
                          <strong>{evidence.label}</strong>
                          <span className="muted">
                            {formatMonth(evidence.month)}
                          </span>
                          {typeof evidence.valueCents === "number" ? (
                            <Money value={evidence.valueCents} sign />
                          ) : evidence.valueBrl ? (
                            <span>{evidence.valueBrl}</span>
                          ) : null}
                        </div>

                        {detailEntries.length > 0 && (
                          <dl className="meta-grid ai-report-evidence-detail">
                            {detailEntries.map((entry) => (
                              <div key={entry.label}>
                                <dt>{entry.label}</dt>
                                <dd>
                                  {entry.cents != null ? (
                                    <Money value={entry.cents} sign />
                                  ) : (
                                    entry.text
                                  )}
                                </dd>
                              </div>
                            ))}
                          </dl>
                        )}

                        {invoices.length > 0 && (
                          <ul className="ai-report-invoices">
                            {invoices.map((invoice: any, invoiceIndex: number) => (
                              <li key={`${invoice.key ?? invoiceIndex}`}>
                                <span>
                                  Vence em {formatDate(invoice.dueDate)}
                                  {invoice.overdue ? " · vencida" : ""}
                                </span>
                                {typeof invoice.remainingCents === "number" && (
                                  <Money value={invoice.remainingCents} />
                                )}
                              </li>
                            ))}
                          </ul>
                        )}

                        <div className="ai-report-evidence-actions">
                          {destination && onEvidenceNavigate ? (
                            <button
                              type="button"
                              className="button secondary small"
                              aria-label={`Abrir ${evidence.label} em ${destination.page}`}
                              onClick={() => onEvidenceNavigate(destination)}
                            >
                              <ExternalLink size={14} aria-hidden="true" />
                              Abrir dados de origem
                            </button>
                          ) : (
                            <span className="muted ai-report-evidence-unavailable">
                              Sem tela de origem disponível para esta
                              evidência.
                            </span>
                          )}
                          {explainButton(
                            "Explicar com IA",
                            `Explicar com IA: ${kindLabel} ${evidence.label}`,
                            () =>
                              handleExplain(
                                buildEvidenceExplainRequest(
                                  selectedReport,
                                  evidence,
                                ),
                              ),
                          )}
                        </div>
                      </li>
                    );
                  })}
                </ul>
              ) : (
                <p className="muted">
                  Este relatório não traz evidências detalhadas.
                </p>
              )}
            </article>
          ) : (
            <p className="muted ai-report-select-hint">
              Selecione um relatório para ler o conteúdo e abrir as
              evidências de origem.
            </p>
          )}
        </div>
      )}
    </section>
  );
}

export default AiReports;
