import "./assistant.css";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  CalendarRange,
  LoaderCircle,
  RefreshCw,
  ShieldCheck,
  TrendingDown,
  TrendingUp,
} from "lucide-react";
import { Badge, Money, formatMonth } from "../../ui";
import { Alert } from "../../components/Alert";
import { useSnackbar } from "../../components/Snackbar";

type CallFn = (cmd: string, args?: Record<string, unknown>) => Promise<any>;

type LoadReviewFn = (
  target?: string,
  options?: { explicit?: boolean },
) => Promise<void>;

function currentMonth(): string {
  const now = new Date();
  return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}`;
}

function pct(value: unknown, signed = false): string {
  if (typeof value !== "number" || !Number.isFinite(value)) return "—";
  const text = `${Math.abs(value).toLocaleString("pt-BR", {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  })}%`;
  if (!signed) return value < 0 ? `−${text}` : text;
  return value > 0 ? `+${text}` : value < 0 ? `−${text}` : text;
}

function Variation({ data, invert = false }: { data?: any; invert?: boolean }) {
  if (!data || typeof data.deltaPercent !== "number") {
    return <span className="ai-review-variation muted">Sem base no mês anterior</span>;
  }
  const positive = data.deltaPercent > 0;
  const good = invert ? !positive : positive;
  return (
    <span
      className={
        "ai-review-variation " +
        (data.deltaPercent === 0 ? "muted" : good ? "pos" : "neg")
      }
    >
      {positive ? <TrendingUp size={14} aria-hidden="true" /> : <TrendingDown size={14} aria-hidden="true" />}
      {pct(data.deltaPercent, true)} vs. mês anterior
    </span>
  );
}

export function MonthlyReview({ call }: { call: CallFn }) {
  const snackbar = useSnackbar();
  const [month, setMonth] = useState(currentMonth);
  const [report, setReport] = useState<any>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const requestSequence = useRef(0);
  const loadRef = useRef<LoadReviewFn | null>(null);

  const load = useCallback(
    async (target = month, options: { explicit?: boolean } = {}) => {
      const sequence = ++requestSequence.current;
      const explicit = options.explicit === true;
      const token = snackbar.getSessionToken();
      setLoading(true);
      setError("");
      try {
        const result = await call("ai_monthly_review", { month: target });
        if (sequence !== requestSequence.current) return;
        setReport(result);
        if (
          explicit &&
          snackbar.isSessionCurrent(token) &&
          sequence === requestSequence.current
        ) {
          snackbar.success("Revisão mensal atualizada.", {
            key: "ai.monthly-review.refresh",
          });
        }
      } catch (e) {
        if (sequence !== requestSequence.current) return;
        const message =
          (e instanceof Error ? e.message : String(e)).trim() ||
          "Não foi possível carregar a revisão mensal.";
        if (explicit) {
          if (snackbar.isSessionCurrent(token)) {
            snackbar.error(message, {
              key: "ai.monthly-review.refresh",
              action: {
                label: "Tentar novamente",
                onClick: () =>
                  void loadRef.current?.(target, { explicit: true }),
              },
            });
          }
        } else {
          setError(message);
        }
      } finally {
        if (sequence === requestSequence.current) setLoading(false);
      }
    },
    [call, month, snackbar],
  );

  loadRef.current = load;

  useEffect(() => {
    void load(month);
    // O mês é a única dependência da consulta.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [month]);

  return (
    <section className="card ai-review" aria-labelledby="ai-review-title">
      <div className="panel-head ai-review-head">
        <div>
          <h2 id="ai-review-title">Revisão mensal automática</h2>
          <p className="subtitle">
            Fatos calculados pelo motor financeiro ao abrir a página. Nenhum
            dado sai do computador para gerar este resumo.
          </p>
        </div>
        <div className="ai-review-controls">
          <label className="ai-review-month">
            <span className="sr-only">Mês da revisão</span>
            <CalendarRange size={16} aria-hidden="true" />
            <input
              type="month"
              value={month}
              aria-label="Mês da revisão"
              onChange={(event) => {
                if (event.target.value) setMonth(event.target.value);
              }}
            />
          </label>
          <button
            type="button"
            className="button secondary"
            onClick={() => void load(month, { explicit: true })}
            disabled={loading}
          >
            {loading ? (
              <LoaderCircle className="icon-spin" size={16} aria-hidden="true" />
            ) : (
              <RefreshCw size={16} aria-hidden="true" />
            )}
            Atualizar
          </button>
        </div>
      </div>

      {error && (
        <Alert
          variant="error"
          message={error}
          action={{
            label: "Tentar novamente",
            onClick: () => void load(month, { explicit: true }),
          }}
          onDismiss={() => setError("")}
          dismissLabel="Fechar mensagem de erro"
        />
      )}

      {loading && !report ? (
        <p className="muted ai-review-loading" aria-live="polite">
          <LoaderCircle className="icon-spin" size={16} aria-hidden="true" /> Calculando a revisão de {formatMonth(month)}...
        </p>
      ) : report ? (
        <>
          <div className="ai-review-meta">
            <span>{formatMonth(report.month)}</span>
            {report.partial && <Badge tone="warning">Mês parcial</Badge>}
            {!report.hasData && <Badge tone="neutral">Sem movimentações realizadas</Badge>}
            <span className="ai-review-safe">
              <ShieldCheck size={14} aria-hidden="true" /> Gerado localmente
            </span>
          </div>

          {!report.hasData ? (
            <p className="muted">
              Ainda não há receitas ou despesas realizadas neste mês. Escolha
              outro período ou registre movimentações para acompanhar a
              evolução.
            </p>
          ) : (
            <>
              <div className="ai-review-kpis">
                <div className="ai-review-kpi">
                  <span className="ai-review-kpi-label">Receitas</span>
                  <strong>
                    <Money value={report.incomeCents} />
                  </strong>
                  <Variation data={report.incomeVariation} />
                </div>
                <div className="ai-review-kpi">
                  <span className="ai-review-kpi-label">Despesas</span>
                  <strong>
                    <Money value={report.expenseCents} />
                  </strong>
                  <Variation data={report.expenseVariation} invert />
                </div>
                <div className="ai-review-kpi">
                  <span className="ai-review-kpi-label">Economia</span>
                  <strong>
                    <Money value={report.netCents} sign />
                  </strong>
                  <Variation data={report.netVariation} />
                </div>
                <div className="ai-review-kpi">
                  <span className="ai-review-kpi-label">Taxa de poupança</span>
                  <strong>{report.savingsRatePercent == null ? "—" : pct(report.savingsRatePercent)}</strong>
                  <span className="ai-review-variation muted">
                    {report.previousSavingsRatePercent == null
                      ? "Sem base no mês anterior"
                      : `Antes: ${pct(report.previousSavingsRatePercent)} · ${
                          report.savingsRateChangePoints == null
                            ? ""
                            : `${pct(report.savingsRateChangePoints, true)} p.p.`
                        }`}
                  </span>
                </div>
              </div>

              {Array.isArray(report.highlights) && report.highlights.length > 0 && (
                <div className="ai-review-highlights">
                  <h3>O que mudou</h3>
                  <ul>
                    {report.highlights.map((line: string, index: number) => (
                      <li key={index}>{line}</li>
                    ))}
                  </ul>
                </div>
              )}

              <div className="ai-review-columns">
                <div>
                  <h3>Maiores variações por categoria</h3>
                  {Array.isArray(report.categoryChanges) && report.categoryChanges.length > 0 ? (
                    <div className="ai-review-table-wrap">
                      <table className="ai-review-table">
                        <thead>
                          <tr>
                            <th scope="col">Categoria</th>
                            <th scope="col" className="num">Mês atual</th>
                            <th scope="col" className="num">Variação</th>
                          </tr>
                        </thead>
                        <tbody>
                          {report.categoryChanges.map((row: any, index: number) => {
                            const up = Number(row.deltaCents) > 0;
                            return (
                              <tr key={index}>
                                <td>
                                  {row.category}
                                  {row.partial && (
                                    <Badge tone="warning" className="ai-review-inline-badge">
                                      Parcial
                                    </Badge>
                                  )}
                                </td>
                                <td className="num">
                                  <Money value={row.currentCents} />
                                </td>
                                <td className={"num " + (up ? "money-neg" : row.deltaCents < 0 ? "money-pos" : "")}>
                                  <Money value={row.deltaCents} sign />
                                </td>
                              </tr>
                            );
                          })}
                        </tbody>
                      </table>
                    </div>
                  ) : (
                    <p className="muted">Sem variação relevante entre os dois meses.</p>
                  )}
                </div>

                <div className="ai-review-side">
                  <h3>Atenção e compromissos</h3>
                  <ul className="ai-review-attention">
                    <li>
                      <span>Orçamentos excedidos</span>
                      <strong>
                        {Array.isArray(report.budgetsOver) ? report.budgetsOver.length : 0}
                      </strong>
                    </li>
                    <li>
                      <span>Faturas em aberto</span>
                      <strong>
                        {report.openInvoicesCount > 0 ? (
                          <>
                            {report.openInvoicesCount} · <Money value={report.openInvoicesCents} />
                          </>
                        ) : (
                          "Nenhuma"
                        )}
                      </strong>
                    </li>
                    <li>
                      <span>Metas com alerta de compatibilidade</span>
                      <strong>{report.goalsWithAlerts ?? 0}</strong>
                    </li>
                    <li>
                      <span>Metas abaixo da projeção atual</span>
                      <strong>{report.goalsBelowProjection ?? 0}</strong>
                    </li>
                  </ul>
                  {Array.isArray(report.budgetsOver) && report.budgetsOver.length > 0 && (
                    <div className="ai-review-over">
                      {report.budgetsOver.map((row: any, index: number) => (
                        <p key={index}>
                          <strong>{row.category}:</strong> <Money value={row.actualCents} /> realizados
                          contra <Money value={row.plannedCents} /> planejados
                          {" "}(+<Money value={row.overCents} />).
                        </p>
                      ))}
                    </div>
                  )}
                </div>
              </div>

              <p className="ai-review-foot">
                Números determinísticos do cofre local. Para uma explicação em
                linguagem natural, pergunte ao Assistente IA qual foi a revisão
                deste mês; ele consulta os mesmos dados.
              </p>
            </>
          )}
        </>
      ) : null}
    </section>
  );
}

export default MonthlyReview;
