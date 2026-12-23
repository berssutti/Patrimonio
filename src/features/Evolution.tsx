import { BarChart3 } from "lucide-react";
import {
  Badge,
  EmptyState,
  Money,
  TableWrap,
  cx,
  formatMonthShort,
} from "../ui";

type Item = Record<string, any>;
const money = (v: number) =>
  new Intl.NumberFormat("pt-BR", {
    style: "currency",
    currency: "BRL",
  }).format(v / 100);

export default function Evolution({
  transactions,
  history = [],
}: {
  transactions: Item[];
  history?: Item[];
}) {
  const grouped = new Map<string, { income: number; expense: number }>();
  transactions.forEach((t) => {
    if (
      !/^\d{4}-\d{2}-\d{2}$/.test(t.date || "") ||
      !["income", "expense", "refund"].includes(t.kind)
    )
      return;
    const m = t.date.slice(0, 7),
      row = grouped.get(m) || { income: 0, expense: 0 };
    if (t.kind === "refund") row.expense -= Number(t.amount || 0);
    else row[t.kind as "income" | "expense"] += Number(t.amount || 0);
    grouped.set(m, row);
  });
  const rows = Array.from(grouped)
    .sort(([a], [b]) => a.localeCompare(b))
    .slice(-6);
  const max = Math.max(
    1,
    ...rows.flatMap(([, v]) => [v.income, Math.max(0, v.expense)]),
  );
  const netWorthAll = [...history]
    .filter((h) => h.netWorth != null)
    .sort((a, b) => String(a.month).localeCompare(String(b.month)));
  const netWorthRows = netWorthAll.slice(-6);
  const netWorthVariation = (month: string): string => {
    const index = netWorthAll.findIndex((h) => h.month === month);
    if (index <= 0) return "—";
    const current = Number(netWorthAll[index].netWorth);
    const previous = Number(netWorthAll[index - 1].netWorth);
    if (!Number.isFinite(current) || !Number.isFinite(previous) || previous === 0)
      return "Sem base";
    const percent = ((current - previous) / Math.abs(previous)) * 100;
    return `${percent > 0 ? "+" : ""}${percent.toFixed(1).replace(".", ",")}%`;
  };

  const summary =
    rows.length > 0
      ? rows
          .map(
            ([month, v]) =>
              `${formatMonthShort(month)}: receitas ${money(v.income)}, despesas ${money(Math.max(0, v.expense))}, resultado ${money(v.income - v.expense)}`,
          )
          .join(". ")
      : "";

  return (
    <div className="card section-space">
      <div className="panel-head">
        <div>
          <h2>Evolução mensal</h2>
          <p className="subtitle">
            Receitas e despesas realizadas em reais nos últimos meses.
          </p>
        </div>
        {rows.length > 0 && (
          <div className="evolution-legend" aria-hidden="true">
            <span>
              <i className="legend-dot legend-dot--income" /> Receitas
            </span>
            <span>
              <i className="legend-dot legend-dot--expense" /> Despesas
            </span>
          </div>
        )}
      </div>

      {rows.length ? (
        <>
          <div
            className="evolution-chart chart-sensitive"
            role="img"
            aria-label={`Evolução mensal. ${summary}`}
          >
            {rows.map(([month, v]) => {
              const balance = v.income - v.expense;
              const incomeWidth =
                v.income > 0 ? Math.max(2, (v.income / max) * 100) : 0;
              const expenseWidth =
                v.expense > 0 ? Math.max(2, (v.expense / max) * 100) : 0;
              return (
                <div className="evolution-row" key={month}>
                  <span className="evolution-month">
                    <time dateTime={`${month}-01`}>
                      {formatMonthShort(month)}
                    </time>
                  </span>
                  <div className="evolution-bars">
                    <div className="evolution-bar-line">
                      <span
                        className="evolution-bar evolution-bar--income"
                        style={{ width: `${incomeWidth}%` }}
                        title={`Receitas: ${money(v.income)}`}
                      />
                    </div>
                    <div className="evolution-bar-line">
                      <span
                        className="evolution-bar evolution-bar--expense"
                        style={{ width: `${expenseWidth}%` }}
                        title={`Despesas: ${money(Math.max(0, v.expense))}`}
                      />
                    </div>
                  </div>
                  <div className="evolution-net">
                    <span className="muted">Resultado</span>
                    <strong
                      className={cx(
                        balance > 0 && "money-pos",
                        balance < 0 && "money-neg",
                      )}
                    >
                      <Money value={balance} sign />
                    </strong>
                  </div>
                </div>
              );
            })}
          </div>
          <p className="evolution-footnote">
            Barras superiores representam receitas; barras inferiores,
            despesas. O resultado do mês aparece à direita.
          </p>
        </>
      ) : (
        <EmptyState
          icon={<BarChart3 size={22} aria-hidden="true" />}
          title="Sem movimentações para exibir"
        >
          Adicione transações para visualizar a evolução mensal.
        </EmptyState>
      )}

      {netWorthRows.length > 0 && (
        <div className="evolution-networth">
          <div className="panel-head">
            <div>
              <h3>Patrimônio por mês</h3>
              <p className="subtitle">
                Patrimônio líquido registrado no fechamento de cada mês.
              </p>
            </div>
          </div>
          <TableWrap>
            <table className="list list--compact">
              <thead>
                <tr>
                  <th scope="col">Mês</th>
                  <th scope="col" className="num">
                    Patrimônio líquido
                  </th>
                  <th scope="col" className="num">
                    Variação no mês
                  </th>
                </tr>
              </thead>
              <tbody>
                {netWorthRows.map((h) => (
                  <tr key={h.month}>
                    <td>
                      <time dateTime={`${h.month}-01`}>
                        {formatMonthShort(h.month)}
                      </time>
                      {h.partial && (
                        <>
                          {" "}
                          <Badge tone="warning">Parcial</Badge>
                        </>
                      )}
                    </td>
                    <td className="num">
                      <Money value={h.netWorth} />
                    </td>
                    <td className="num muted">{netWorthVariation(h.month)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableWrap>
        </div>
      )}
    </div>
  );
}
