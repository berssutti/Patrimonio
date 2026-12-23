import "./alerts.css";
import { useState } from "react";
import { Bell, Check, ExternalLink, Eye, RotateCcw, X } from "lucide-react";
import type { DashboardAlert } from "../contract";
import type { EvidenceDestination } from "./assistant/AiReports";
import { Badge, EmptyState, Modal } from "../ui";
import { useSnackbar } from "../components/Snackbar";

export type AlertExecute = (action: Record<string, unknown>) => Promise<void>;

/**
 * Central de notificações (Fase 8B): consome os alertas determinísticos
 * do snapshot redigido (`alerts`, mesclados com o estado persistido no
 * backend) e oferece navegar à origem, marcar como lido, dispensar e
 * reabrir. Nada aqui calcula condições financeiras: o resumo vem pronto
 * do backend (`alertSummary`) e as ações são escritas de estado pelo
 * fluxo normal (`alert_read`/`alert_dismiss`/`alert_reopen`, auditadas).
 */
export function alertsFromState(state: Record<string, any>): DashboardAlert[] {
  const list = Array.isArray(state?.alerts)
    ? state.alerts
    : Array.isArray(state?.dashboardAlerts)
      ? state.dashboardAlerts
      : [];
  // Deduplicação defensiva por id estável (o backend já deduplica).
  const seen = new Set<string>();
  const out: DashboardAlert[] = [];
  for (const alert of list) {
    const id = String(alert?.id || alert?.key || "");
    if (!id || seen.has(id)) continue;
    seen.add(id);
    out.push(alert as DashboardAlert);
  }
  return out;
}

export function unreadAlertCount(state: Record<string, any>): number {
  const summary = state?.alertSummary;
  if (summary && typeof summary.unread === "number") return summary.unread;
  return alertsFromState(state).filter(
    (a) => !a.status || a.status === "unread",
  ).length;
}

/**
 * Traduz um alerta para a tela de origem, sem inventar destinos:
 * diagnóstico → Visão geral; orçamento → Orçamento no mês; meta →
 * Objetivos com a meta; fatura → Cartões com a primeira fatura aberta;
 * sincronização → Sincronização; relatório → Assistente IA.
 * Tipo desconhecido → `null` (a UI degrada para só leitura).
 */
export function alertDestination(
  alert: DashboardAlert,
): EvidenceDestination | null {
  const month =
    typeof alert.month === "string" && /^\d{4}-\d{2}$/.test(alert.month)
      ? alert.month
      : undefined;
  switch (alert.kind) {
    case "diagnosis":
      return {
        page: "Visão geral",
        ...(month ? { month } : {}),
        ...(alert.dimensionId ? { diagnosisId: String(alert.dimensionId) } : {}),
      };
    case "budget_over":
      return {
        page: "Orçamento",
        ...(month ? { month } : {}),
        ...(alert.categoryId ? { categoryId: String(alert.categoryId) } : {}),
      };
    case "goal_attention":
      return {
        page: "Objetivos",
        ...(alert.goalId ? { goalId: String(alert.goalId) } : {}),
      };
    case "invoice_open": {
      const keys = Array.isArray(alert.invoiceKeys) ? alert.invoiceKeys : [];
      const invoiceKey =
        (typeof alert.invoiceKey === "string" && alert.invoiceKey) ||
        (typeof keys[0] === "string" && keys[0]) ||
        undefined;
      return {
        page: "Cartões",
        ...(invoiceKey ? { invoiceKey: String(invoiceKey) } : {}),
      };
    }
    case "sync_failure":
      return { page: "Sincronização" };
    case "report_new":
      return { page: "Assistente IA" };
    case "backup_missing":
      return { page: "Configurações" };
    default:
      return null;
  }
}

const STATUS_LABEL: Record<string, string> = {
  unread: "Não lido",
  read: "Lido",
  dismissed: "Dispensado",
};

export function AlertList({
  alerts,
  execute,
  onNavigate,
  readOnly = false,
  showDismissedByDefault = false,
}: {
  alerts: DashboardAlert[];
  execute?: AlertExecute;
  onNavigate?: (alert: DashboardAlert) => void;
  readOnly?: boolean;
  showDismissedByDefault?: boolean;
}) {
  const snackbar = useSnackbar();
  const [showDismissed, setShowDismissed] = useState(showDismissedByDefault);
  const [busyId, setBusyId] = useState("");
  const visible = alerts.filter(
    (a) => showDismissed || a.status !== "dismissed",
  );
  const dismissedCount = alerts.filter(
    (a) => a.status === "dismissed",
  ).length;

  async function act(alert: DashboardAlert, type: string) {
    if (!execute) return;
    setBusyId(alert.id);
    const token = snackbar.getSessionToken();
    try {
      await execute({ type, alert });
    } catch (e) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(e instanceof Error ? e.message : String(e), {
          key: `alerts.${type}:${alert.id}`,
        });
      }
    } finally {
      setBusyId("");
    }
  }

  function navigate(alert: DashboardAlert) {
    if (!onNavigate) return;
    try {
      onNavigate(alert);
    } catch {
      snackbar.error("Não foi possível abrir a origem do alerta.", {
        key: `alerts.open:${alert.id}`,
      });
    }
  }

  if (!alerts.length) {
    return (
      <EmptyState icon={<Bell size={22} aria-hidden="true" />} title="Nenhum alerta">
        Nenhum alerta de diagnóstico, orçamento, metas, faturas,
        sincronização ou relatórios neste momento.
      </EmptyState>
    );
  }

  return (
    <div>
      {dismissedCount > 0 && (
        <label className="checkbox-field alerts-show-dismissed">
          <input
            type="checkbox"
            checked={showDismissed}
            onChange={(e) => setShowDismissed(e.target.checked)}
          />
          Mostrar dispensados ({dismissedCount})
        </label>
      )}
      {visible.length === 0 ? (
        <EmptyState
          icon={<Bell size={22} aria-hidden="true" />}
          title="Nenhum alerta ativo"
        >
          Todos os alertas atuais estão dispensados.
        </EmptyState>
      ) : (
        <ul className="alerts-list">
          {visible.map((alert) => {
            const destination = alertDestination(alert);
            const status = alert.status || "unread";
            const busy = busyId === alert.id;
            const label = `${alert.title}: ${alert.message}`;
            return (
              <li key={alert.id} className={`alerts-item alerts-item--${status}`}>
                <div className="alerts-item-main">
                  <Badge tone={alert.severity === "critical" ? "negative" : "warning"}>
                    {alert.title}
                  </Badge>{" "}
                  <Badge tone={status === "dismissed" ? "neutral" : "info"}>
                    {STATUS_LABEL[status] || status}
                  </Badge>
                  <span className="alerts-message">{alert.message}</span>
                  {typeof alert.dismissedAt === "string" && alert.dismissedAt && (
                    <span className="muted"> Dispensado em {alert.dismissedAt.slice(0, 10)}.</span>
                  )}
                </div>
                <div className="alerts-item-actions">
                  {destination && onNavigate && (
                    <button
                      type="button"
                      className="button secondary small"
                      aria-label={`Abrir origem: ${label}`}
                      onClick={() => navigate(alert)}
                    >
                      <ExternalLink size={14} aria-hidden="true" /> Abrir
                    </button>
                  )}
                  {execute && !readOnly && status === "unread" && (
                    <button
                      type="button"
                      className="button secondary small"
                      disabled={busy}
                      aria-label={`Marcar como lido: ${label}`}
                      onClick={() => void act(alert, "alert_read")}
                    >
                      <Eye size={14} aria-hidden="true" /> Marcar como lido
                    </button>
                  )}
                  {execute && !readOnly && status !== "dismissed" && (
                    <button
                      type="button"
                      className="button secondary small"
                      disabled={busy}
                      aria-label={`Dispensar: ${label}`}
                      onClick={() => void act(alert, "alert_dismiss")}
                    >
                      <X size={14} aria-hidden="true" /> Dispensar
                    </button>
                  )}
                  {execute && !readOnly && status === "dismissed" && (
                    <button
                      type="button"
                      className="button secondary small"
                      disabled={busy}
                      aria-label={`Reabrir alerta: ${label}`}
                      onClick={() => void act(alert, "alert_reopen")}
                    >
                      <RotateCcw size={14} aria-hidden="true" /> Reabrir
                    </button>
                  )}
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

export function NotificationCenter({
  state,
  execute,
  onNavigate,
  onClose,
  readOnly = false,
}: {
  state: Record<string, any>;
  execute?: AlertExecute;
  onNavigate?: (alert: DashboardAlert) => void;
  onClose: () => void;
  readOnly?: boolean;
}) {
  const alerts = alertsFromState(state);
  const summary = state?.alertSummary;
  const unread = unreadAlertCount(state);
  return (
    <Modal title="Notificações" onClose={onClose} size="lg">
      <div className="alerts-center">
        <p className="subtitle">
          {unread === 0
            ? "Nenhum alerta não lido."
            : `${unread} alerta(s) não lido(s).`}
          {summary
            ? ` ${summary.total ?? alerts.length} no total (${summary.read ?? 0} lido(s), ${summary.dismissed ?? 0} dispensado(s)).`
            : ""}
        </p>
        <AlertList
          alerts={alerts}
          execute={execute}
          onNavigate={onNavigate}
          readOnly={readOnly}
        />
        <p className="field-hint">
          <Check size={13} aria-hidden="true" /> Alertas são calculados
          sobre a sua visão (perfil ativo) e o estado lido/dispensado é
          compartilhado pela família, sincronizado e incluído no backup.
        </p>
      </div>
    </Modal>
  );
}
