import {
  CalendarClock,
  Landmark,
  ReceiptText,
  TrendingUp,
  Wallet,
} from "lucide-react";
import {
  Badge,
  EmptyState,
  Money,
  ProgressBar,
  formatMonth,
} from "../ui";
import { AlertList, alertsFromState } from "./Alerts";
import { Alert } from "../components/Snackbar";

type Item = Record<string, any>;

export function dashboardDetails(state: Item, month: string) {
  const rows: Item[] = state.transactions || [];
  const accounts: Item[] = state.accounts || [];
  const today = state.asOf || new Date().toLocaleDateString("sv-SE");
  const actual = rows.filter(
    (t) =>
      String(t.date).startsWith(month) &&
      t.date <= today &&
      !["planned", "cancelled"].includes(t.status),
  );
  const partial = actual.some(
    (t) =>
      ["income", "expense", "refund"].includes(t.kind) && t.amountBrl == null,
  );
  const categories = new Map<string, number>();
  for (const t of actual) {
    if (!["expense", "refund"].includes(t.kind) || t.amountBrl == null)
      continue;
    const source =
      t.kind === "refund" ? rows.find((x) => x.id === t.refundOf) : t;
    const name =
      (state.categories || []).find((c: Item) => c.id === source?.categoryId)
        ?.name || "Sem categoria";
    categories.set(
      name,
      (categories.get(name) || 0) +
        (t.kind === "refund" ? -1 : 1) * Number(t.amountBrl),
    );
  }
  let future = 0,
    futurePartial = false;
  const futureRows = rows.filter(
    (t) =>
      String(t.date).startsWith(month) &&
      t.status !== "cancelled" &&
      (t.status === "planned" || t.date > today),
  );
  for (const t of futureRows) {
    if (t.kind !== "expense") continue;
    if (t.amountBrl == null) futurePartial = true;
    else future += Number(t.amountBrl);
  }
  // Fase 1: faturas com vencimento no mês e dívidas com dueDate no mês
  // também são compromissos futuros (Fase 1 completa os vencimentos).
  for (const inv of state.invoices || []) {
    if (!(Number(inv.remaining) > 0) || !String(inv.dueDate || "").startsWith(month))
      continue;
    const account = accounts.find((a) => a.id === inv.accountId);
    if (inv.amountBrl != null) future += Number(inv.amountBrl);
    else if ((account?.currency || "BRL") !== "BRL") futurePartial = true;
    else future += Number(inv.remaining || 0);
  }
  const liabilityRows: Item[] =
    state.portfolio?.rows?.length
      ? state.portfolio.rows.filter((r: Item) => r.kind === "liability")
      : (state.assets || []).filter((a: Item) => a.kind === "liability");
  for (const row of liabilityRows) {
    // Passivo manual vinculado a financiamento sai dos compromissos: valem
    // as parcelas do cronograma da conta `loan` (loop abaixo).
    if (row.excludedFromTotals === true) continue;
    const due = String(row.dueDate || "");
    if (!/^\d{4}-\d{2}-\d{2}$/.test(due) || !due.startsWith(month)) continue;
    if (row.brl != null) future += Math.abs(Number(row.brl));
    else if ((row.currency || "BRL") !== "BRL") futurePartial = true;
    else future += Math.abs(Number(row.amount || 0));
  }
  // Parcelas de financiamentos/empréstimos vencendo no mês (cronograma).
  for (const account of accounts) {
    if (account.type !== "loan") continue;
    for (const installment of account.loanSchedule || []) {
      const due = String(installment.dueDate || "");
      if (!due.startsWith(month)) continue;
      if ((account.currency || "BRL") !== "BRL") futurePartial = true;
      else future += Math.abs(Number(installment.amount || 0));
    }
  }
  for (const r of state.recurrences || []) {
    if (r.kind !== "expense" || !/^\d{4}-\d{2}-\d{2}$/.test(r.date || ""))
      continue;
    let date = new Date(r.date + "T00:00:00Z");
    const anchor = Number(r.anchorDay || date.getUTCDate());
    for (let i = 0; i < 10000 && date.toISOString().slice(0, 7) <= month; i++) {
      const day = date.toISOString().slice(0, 10);
      if (
        day.startsWith(month) &&
        day >= today &&
        !rows.some(
          (t) =>
            t.recurrenceId === r.id &&
            t.date === day &&
            t.status !== "cancelled",
        )
      ) {
        const account = accounts.find((a) => a.id === r.accountId);
        if ((account?.currency || "BRL") !== "BRL") futurePartial = true;
        else future += Number(r.amount || 0);
      }
      if (r.frequency === "weekly") date.setUTCDate(date.getUTCDate() + 7);
      else {
        const year = date.getUTCFullYear(),
          nextMonth = date.getUTCMonth() + (r.frequency === "annual" ? 12 : 1);
        const lastDay = new Date(Date.UTC(year, nextMonth + 1, 0)).getUTCDate();
        date = new Date(Date.UTC(year, nextMonth, Math.min(anchor, lastDay)));
      }
    }
  }
  return {
    categories: [...categories.entries()].sort((a, b) => b[1] - a[1]),
    partial,
    future,
    futurePartial,
  };
}

export default function DashboardDetails({
  state,
  month,
  history,
  income,
  metrics,
  execute,
  onNavigateAlert,
  readOnly = false,
}: {
  state: Item;
  month: string;
  history: Item | undefined;
  income: number;
  metrics?: Item;
  /** Fase 8B: escritas de estado de alerta (centro de notificações). */
  execute?: (action: Record<string, unknown>) => Promise<void>;
  onNavigateAlert?: (alert: Item) => void;
  readOnly?: boolean;
}) {
  const activeMetrics =
    metrics?.month === month
      ? metrics
      : state.dashboardMetrics?.month === month
        ? state.dashboardMetrics
        : metrics;
  const variationText = (metric: Item | undefined): string | null => {
    const variation = metric?.variation;
    if (variation?.kind === "percent" && variation.percentBps != null) {
      const bps = Number(variation.percentBps);
      return `${bps > 0 ? "+" : ""}${(bps / 100).toFixed(1).replace(".", ",")}% vs. mês anterior`;
    }
    if (variation?.kind === "percentage_points" && variation.changeBps != null) {
      const bps = Number(variation.changeBps);
      return `${bps > 0 ? "+" : ""}${(bps / 100).toFixed(1).replace(".", ",")} p.p. vs. mês anterior`;
    }
    return metric?.reason ? String(metric.reason) : null;
  };
  const distribution: Item[] = Array.isArray(state.investmentDistributionByClass)
    ? state.investmentDistributionByClass
    : (() => {
        const groups = new Map<string, { amount: number; count: number; partial: boolean }>();
        for (const row of state.portfolio?.rows || []) {
          if (row.kind !== "investment") continue;
          const key = row.assetClass || "Sem classe informada";
          const entry = groups.get(key) || { amount: 0, count: 0, partial: false };
          entry.count += 1;
          if (row.brl != null) entry.amount += Math.abs(Number(row.brl));
          else entry.partial = true;
          groups.set(key, entry);
        }
        const total = [...groups.values()].reduce((sum, g) => sum + g.amount, 0);
        return [...groups.entries()]
          .map(([assetClass, g]) => ({
            assetClass,
            amountBrl: g.partial && g.amount === 0 ? null : g.amount,
            shareBps: total > 0 ? Math.round((g.amount * 10000) / total) : 0,
            count: g.count,
            partial: g.partial,
          }))
          .sort((a, b) => Number(b.amountBrl || 0) - Number(a.amountBrl || 0));
      })();
  const geographyDistribution: Item[] = Array.isArray(
    state.investmentDistributionByGeography,
  )
    ? state.investmentDistributionByGeography
    : (() => {
        const groups = new Map<string, { amount: number; count: number; partial: boolean }>();
        for (const row of state.portfolio?.rows || []) {
          if (row.kind !== "investment") continue;
          const key = row.geography || "Não informado";
          const entry = groups.get(key) || { amount: 0, count: 0, partial: false };
          entry.count += 1;
          if (row.brl != null) entry.amount += Math.abs(Number(row.brl));
          else entry.partial = true;
          groups.set(key, entry);
        }
        const total = [...groups.values()].reduce((sum, g) => sum + g.amount, 0);
        return [...groups.entries()]
          .map(([geography, g]) => ({
            geography,
            amountBrl: g.partial && g.amount === 0 ? null : g.amount,
            shareBps: total > 0 ? Math.round((g.amount * 10000) / total) : 0,
            count: g.count,
            partial: g.partial,
          }))
          .sort((a, b) => Number(b.amountBrl || 0) - Number(a.amountBrl || 0));
      })();
  // Fase 8B: lista mesclada (condições + estado persistido); sem
  // `alerts` (snapshots antigos/testes), cai para `dashboardAlerts`.
  const alerts: Item[] = alertsFromState(state) as unknown as Item[];
  const { categories, partial, future, futurePartial } = dashboardDetails(
    state,
    month,
  );
  const current = month >= (state.asOf || new Date().toLocaleDateString("sv-SE")).slice(0, 7);
  const maxCategory = Math.max(
    1,
    ...categories.map(([, value]) => Math.abs(Number(value) || 0)),
  );
  const commitmentRatio =
    income > 0 && !futurePartial && !partial
      ? (100 * future) / income
      : null;

  const display = (value: any) =>
    value == null ? (
      <span className="money money--empty">Indisponível</span>
    ) : (
      <Money value={value} />
    );

  return (
    <>
      <div className="grid section-space">
        <div className="card">
          <div className="panel-head">
            <div>
              <h2>{current ? "Posição atual" : "Posição no fim do mês"}</h2>
              <p className="subtitle">
                {current
                  ? "Saldos disponíveis e investimentos agora"
                  : `Saldos registrados em ${formatMonth(month)}`}
              </p>
            </div>
            {history?.partial && <Badge tone="warning">Parcial</Badge>}
          </div>

          {history ? (
            <div className="stats-list">
              <div className="stats-row">
                <span className="metric-icon">
                  <Wallet size={16} aria-hidden="true" />
                </span>
                <div className="stats-row-copy">
                  <span>Saldo disponível</span>
                  <strong>{display(history.cash)}</strong>
                  {variationText(activeMetrics?.metrics?.availableBalance) && (
                    <span className="muted">
                      {variationText(activeMetrics?.metrics?.availableBalance)}
                    </span>
                  )}
                </div>
              </div>
              <div className="stats-row">
                <span className="metric-icon">
                  <TrendingUp size={16} aria-hidden="true" />
                </span>
                <div className="stats-row-copy">
                  <span>Investimentos</span>
                  <strong>{display(history.investments)}</strong>
                  {variationText(activeMetrics?.metrics?.investments) && (
                    <span className="muted">
                      {variationText(activeMetrics?.metrics?.investments)}
                    </span>
                  )}
                </div>
              </div>
              {history.partial && (
                <Alert
                  variant="warning"
                  role="status"
                  message="Posição parcial por falta de cotação."
                />
              )}
            </div>
          ) : (
            <EmptyState
              icon={<Landmark size={22} aria-hidden="true" />}
              title="Sem posição histórica"
            >
              Nenhuma posição histórica disponível neste mês.
            </EmptyState>
          )}
        </div>

        <div className="card">
          <div className="panel-head">
            <div>
              <h2>Compromissos futuros do mês</h2>
              <p className="subtitle">
                {futurePartial
                  ? "Valor parcial. Há compromissos em moeda sem conversão."
                  : "Despesas planejadas, parcelas futuras, faturas, recorrências projetadas e dívidas com vencimento."}
              </p>
            </div>
            <span className="metric-icon">
              <CalendarClock size={16} aria-hidden="true" />
            </span>
          </div>
          <div className="metric-value">
            <Money value={future} />
          </div>
          <p className="subtitle">
            Em relação à receita realizada no mês:{" "}
            {commitmentRatio != null ? (
              <Badge tone={commitmentRatio > 100 ? "warning" : "info"}>
                {commitmentRatio.toFixed(1)}%
              </Badge>
            ) : (
              "indisponível"
            )}
          </p>
        </div>
      </div>

      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h2>Despesas por categoria</h2>
            <p className="subtitle">
              {categories.length
                ? `Despesas líquidas de reembolsos em ${formatMonth(month)}`
                : `Nenhuma despesa realizada em ${formatMonth(month)}`}
            </p>
          </div>
          {partial && <Badge tone="warning">Parcial</Badge>}
        </div>
        {partial && (
          <Alert
            variant="warning"
            role="status"
            message="Valores parciais por falta de câmbio histórico."
          />
        )}
        {categories.length ? (
          <div className="category-bars chart-sensitive">
            {categories.map(([name, value]) => {
              const percent = Math.max(
                0,
                Math.min(100, (Math.abs(Number(value)) / maxCategory) * 100),
              );
              return (
                <div className="category-bar-row" key={name}>
                  <div className="category-bar-head">
                    <span>{name}</span>
                    <strong>
                      <Money value={value} sign />
                    </strong>
                  </div>
                  <ProgressBar
                    value={percent}
                    label={`Participação de ${name}`}
                    tone={Number(value) < 0 ? "positive" : "negative"}
                  />
                </div>
              );
            })}
          </div>
        ) : (
          <EmptyState
            icon={<ReceiptText size={22} aria-hidden="true" />}
            title="Nenhuma despesa realizada no mês"
          >
            As despesas realizadas aparecerão aqui, agrupadas por categoria.
          </EmptyState>
        )}
      </div>

      <div className="grid section-space">
        <div className="card">
          <div className="panel-head">
            <div>
              <h2>Investimentos por classe</h2>
              <p className="subtitle">
                Distribuição da carteira por classe de ativo
              </p>
            </div>
          </div>
          {distribution.length ? (
            <ul className="distribution-list">
              {distribution.map((row) => {
                const share = Number(row.shareBps || 0) / 100;
                return (
                  <li key={String(row.assetClass)}>
                    <div className="category-bar-head">
                      <span>{row.assetClass}</span>
                      <strong>
                        {row.amountBrl == null ? (
                          "Indisponível"
                        ) : (
                          <Money value={row.amountBrl} />
                        )}{" "}
                        {row.partial ? (
                          <Badge tone="warning">Parcial</Badge>
                        ) : (
                          `(${share.toFixed(1).replace(".", ",")}%)`
                        )}
                      </strong>
                    </div>
                    {!row.partial && (
                      <ProgressBar
                        value={share}
                        max={100}
                        label={`Participação de ${row.assetClass}`}
                      />
                    )}
                  </li>
                );
              })}
            </ul>
          ) : (
            <EmptyState
              icon={<Landmark size={22} aria-hidden="true" />}
              title="Sem investimentos"
            >
              Nenhum investimento visível para distribuir por classe.
            </EmptyState>
          )}
        </div>

        <div className="card">
          <div className="panel-head">
            <div>
              <h2>Investimentos por geografia</h2>
              <p className="subtitle">
                Distribuição da carteira por exposição geográfica declarada
                (sem o campo: “Não informado”)
              </p>
            </div>
          </div>
          {geographyDistribution.length ? (
            <ul className="distribution-list">
              {geographyDistribution.map((row) => {
                const share = Number(row.shareBps || 0) / 100;
                return (
                  <li key={String(row.geography)}>
                    <div className="category-bar-head">
                      <span>{row.geography}</span>
                      <strong>
                        {row.amountBrl == null ? (
                          "Indisponível"
                        ) : (
                          <Money value={row.amountBrl} />
                        )}{" "}
                        {row.partial ? (
                          <Badge tone="warning">Parcial</Badge>
                        ) : (
                          `(${share.toFixed(1).replace(".", ",")}%)`
                        )}
                      </strong>
                    </div>
                  </li>
                );
              })}
            </ul>
          ) : (
            <EmptyState
              icon={<Landmark size={22} aria-hidden="true" />}
              title="Sem investimentos"
            >
              Nenhum investimento visível para distribuir por geografia.
            </EmptyState>
          )}
        </div>

        <div className="card">
          <div className="panel-head">
            <div>
              <h2>Alertas e análises</h2>
              <p className="subtitle">
                Diagnóstico, orçamento, metas, faturas e sincronização
              </p>
            </div>
          </div>
          {execute || onNavigateAlert ? (
            <AlertList
              alerts={alerts as any}
              execute={execute}
              readOnly={readOnly}
              onNavigate={
                onNavigateAlert
                  ? (alert) => onNavigateAlert(alert as unknown as Item)
                  : undefined
              }
            />
          ) : alerts.filter((a) => a.status !== "dismissed").length ? (
            <ul className="dashboard-alerts-list">
              {alerts
                .filter((a) => a.status !== "dismissed")
                .map((alert) => (
                  <li key={String(alert.id)}>
                    <Badge
                      tone={alert.severity === "critical" ? "negative" : "warning"}
                    >
                      {alert.title}
                    </Badge>{" "}
                    <span>{alert.message}</span>
                  </li>
                ))}
            </ul>
          ) : (
            <EmptyState
              icon={<CalendarClock size={22} aria-hidden="true" />}
              title="Nenhum alerta"
            >
              Nenhum alerta de diagnóstico, orçamento, metas, faturas ou
              sincronização neste momento.
            </EmptyState>
          )}
        </div>
      </div>
    </>
  );
}
