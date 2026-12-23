import "./portfolio.css";
import React, { useState } from "react";
import { cents, localDate } from "../values";
import { NumericInput } from "../numeric";
import { EmptyState, Money, ProgressBar, TableWrap } from "../ui";
import { Alert } from "../components/Alert";
import { useSnackbar } from "../components/Snackbar";
import { CurrencyField, normalizeCurrencyCode } from "../currency";
import InvestmentAnalytics from "./InvestmentAnalytics";
type Item = Record<string, any>;

/** Erro de validação exibido junto ao campo que precisa ser corrigido. */
function FieldError({ message }: { message: string }) {
  if (!message) return null;
  return (
    <p className="portfolio-field-error" role="alert">
      {message}
    </p>
  );
}

export default function Portfolio({
  state,
  execute,
  refresh,
}: {
  state: Item;
  execute: (a: Item) => Promise<void>;
  refresh?: (date: string) => Promise<void>;
}) {
  const [date, setDate] = useState(localDate()),
    [valuationDate, setValuationDate] = useState(localDate()),
    [kind, setKind] = useState("asset"),
    [name, setName] = useState(""),
    [memberId, setMember] = useState(""),
    [currency, setCurrency] = useState("BRL"),
    [amount, setAmount] = useState(""),
    [assetId, setAsset] = useState(""),
    [dueDate, setDueDate] = useState(""),
    [visibility, setVisibility] = useState("joint"),
    [editingId, setEditingId] = useState(""),
    [currencyError, setCurrencyError] = useState("");
  const snackbar = useSnackbar();
  const [base, setBase] = useState("all"),
    [filterMember, setFilterMember] = useState("");
  const portfolio = state.portfolio || {};
  const rows: Item[] = portfolio.rows || [];
  const latestAssets = Array.from(
    (state.assets || [])
      .reduce((map: Map<string, Item>, item: Item) => {
        const previous = map.get(item.id);
        if (!previous || item.date >= previous.date) map.set(item.id, item);
        return map;
      }, new Map<string, Item>())
      .values(),
  ) as Item[];
  const distribution = (field: string) => {
    const totals = new Map<string, number>();
    rows
      .filter(
        (r) =>
          r.kind !== "liability" &&
          r.kind !== "loan" &&
          r.excludedFromTotals !== true &&
          (base !== "investments" || r.kind === "investment") &&
          (!filterMember || r.memberId === filterMember) &&
          r.brl != null &&
          r.brl > 0,
      )
      .forEach((r) => {
        const key =
          field === "memberId"
            ? (state.members || []).find((m: Item) => m.id === r.memberId)
                ?.name || "Não informado"
            : r[field] || "Não informado";
        totals.set(key, (totals.get(key) || 0) + r.brl);
      });
    const total = [...totals.values()].reduce((a, b) => a + b, 0);
    if (!totals.size)
      return (
        <p className="subtitle">Nenhum valor disponível para esta base.</p>
      );
    return (
      <ul className="portfolio-distribution-list">
        {[...totals].map(([key, value]) => {
          const share = total > 0 ? (100 * value) / total : 0;
          return (
            <li key={key} className="portfolio-distribution-row">
              <div className="portfolio-distribution-head">
                <span>{key}</span>
                <strong>
                  <Money value={value} />{" "}
                  {!portfolio.partial && total > 0
                    ? `(${share.toFixed(1)}%)`
                    : ""}
                </strong>
              </div>
              {!portfolio.partial && total > 0 && (
                <ProgressBar
                  value={share}
                  max={100}
                  label={`${key}: ${share.toFixed(1)}%`}
                />
              )}
            </li>
          );
        })}
      </ul>
    );
  };
  const percentage = (n: number | null | undefined) =>
    n == null ? "Indisponível" : `${(n * 100).toFixed(2)}%`;

  async function save(e: React.FormEvent) {
    e.preventDefault();
    setCurrencyError("");
    if (!normalizeCurrencyCode(currency)) {
      setCurrencyError(
        "Moeda inválida: use um código ISO 4217 de três letras (ex.: BRL, USD, EUR, GBP).",
      );
      return;
    }
    const operationKey = editingId ? `asset.save:${editingId}` : "asset.save";
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "assets",
        item: {
          ...(editingId ? { id: editingId } : {}),
          name,
          memberId,
          visibility,
          currency: normalizeCurrencyCode(currency) || currency,
          date: valuationDate,
          amount: cents(amount),
          kind,
          ...(kind === "liability" && assetId && assetId !== editingId
            ? { assetId }
            : {}),
          ...(kind === "liability" && dueDate ? { dueDate } : {}),
        },
      });
      setName("");
      setAmount("");
      setDueDate("");
      setVisibility("joint");
      setEditingId("");
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.success(
        operationKey === "asset.save"
          ? "Item patrimonial cadastrado."
          : "Avaliação patrimonial atualizada.",
        { key: operationKey },
      );
    } catch (e) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = e instanceof Error ? e.message : String(e);
      snackbar.error(
        detail.trim() || "Não foi possível salvar o bem ou a dívida.",
        { key: operationKey },
      );
    }
  }

  const kindLabels: Item = {
    account: "Conta",
    investment: "Investimento",
    asset: "Bem",
    liability: "Dívida",
    loan: "Financiamento/empréstimo",
  };
  const loanAccounts: Item[] = (state.accounts || []).filter(
    (a: Item) => a.type === "loan",
  );
  const investmentRows = rows.filter((r) => r.kind === "investment");

  return (
    <div className="portfolio-enter">
      <div className="card section-space">
        <div className="portfolio-query-bar">
          <label className="field">
            <span>Data de consulta</span>
            <input
              type="date"
              value={date}
              onChange={(e) => setDate(e.target.value)}
            />
          </label>
          <button
            type="button"
            className="button"
            onClick={() => refresh?.(date)}
          >
            Consultar
          </button>
          <span className="portfolio-effective-date">
            Data efetiva: {portfolio.date || "Não consultada"}
          </span>
        </div>

        <div className="cards">
          <div className="card">
            <div className="metric-label">Ativos</div>
            <div className="metric-value">
              <Money value={portfolio.assets} emptyLabel="Pendente" />
            </div>
          </div>
          <div className="card">
            <div className="metric-label">Passivos</div>
            <div className="metric-value">
              <Money value={portfolio.liabilities} emptyLabel="Pendente" />
            </div>
          </div>
          <div className="card">
            <div className="metric-label">Patrimônio líquido</div>
            <div className="metric-value">
              <Money value={portfolio.netWorth} emptyLabel="Pendente" />
            </div>
          </div>
        </div>

        {portfolio.partial && (
          <Alert
            variant="warning"
            role="alert"
            message="Total parcial: faltam preços ou cotações anteriores à data."
          />
        )}

        <div className="section-space">
          <h3>Posições</h3>
          {rows.length ? (
            <TableWrap>
              <table className="list">
                <thead>
                  <tr>
                    <th>Item</th>
                    <th>Tipo</th>
                    <th>Moeda</th>
                    <th className="num">Valor em BRL</th>
                    <th>Dados utilizados</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((r) => (
                    <tr key={`${r.kind}-${r.id}`}>
                      <td>
                        <span className="cell-primary">{r.name}</span>
                        {r.kind === "loan" && (
                          <span className="cell-sub">Saldo devedor</span>
                        )}
                        {r.excludedFromTotals === true && (
                          <span className="cell-sub">
                            Fora dos totais (vinculado ao financiamento)
                          </span>
                        )}
                      </td>
                      <td>{kindLabels[r.kind] || r.kind}</td>
                      <td>{r.currency}</td>
                      <td className="num">
                        <Money value={r.brl} emptyLabel="Pendente" />
                      </td>
                      <td>
                        <span className="cell-sub">
                          Preço: {r.priceDate || "—"} · Câmbio:{" "}
                          {r.rateDate || "—"}
                        </span>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableWrap>
          ) : (
            <EmptyState title="Nenhuma posição para a data consultada.">
              Ajuste a data de consulta ou cadastre bens e dívidas abaixo.
            </EmptyState>
          )}
        </div>
      </div>

      {loanAccounts.length > 0 && (
        <div className="card section-space">
          <div className="panel-head">
            <div>
              <h2>Financiamentos e empréstimos</h2>
              <p className="subtitle">
                Saldo devedor e parcelas calculados pelo cronograma (PRICE/SAC).
                O devedor entra nos passivos acima, sem contar como caixa.
              </p>
            </div>
          </div>
          <TableWrap>
            <table className="list">
              <thead>
                <tr>
                  <th>Conta</th>
                  <th className="num">Saldo devedor</th>
                  <th>Próxima parcela</th>
                  <th>Parcelas</th>
                  <th>Cronograma</th>
                </tr>
              </thead>
              <tbody>
                {loanAccounts.map((a) => (
                  <tr key={a.id}>
                    <td>
                      <span className="cell-primary">{a.name}</span>
                      <span className="cell-sub">
                        {a.loanSystem === "sac" ? "SAC" : "PRICE"} ·{" "}
                        {a.loanTermMonths ?? "—"} meses
                        {a.settled ? " · quitado" : ""}
                      </span>
                    </td>
                    <td className="num">
                      <Money
                        value={a.outstandingBalance ?? 0}
                        currency={a.currency || "BRL"}
                      />
                    </td>
                    <td>
                      {a.nextDueDate ? (
                        <>
                          {a.nextDueDate}
                          {a.nextPaymentAmount != null && (
                            <>
                              {" · "}
                              <Money
                                value={a.nextPaymentAmount}
                                currency={a.currency || "BRL"}
                              />
                            </>
                          )}
                        </>
                      ) : (
                        "—"
                      )}
                    </td>
                    <td>
                      {a.paidInstallments ?? 0}/{a.totalInstallments ?? a.loanTermMonths ?? "—"}
                    </td>
                    <td>
                      {Array.isArray(a.loanSchedule) && a.loanSchedule.length ? (
                        <details>
                          <summary>Ver parcelas</summary>
                          <TableWrap>
                            <table className="list">
                              <thead>
                                <tr>
                                  <th>Nº</th>
                                  <th>Vencimento</th>
                                  <th className="num">Parcela</th>
                                  <th className="num">Juros</th>
                                  <th className="num">Amortização</th>
                                  <th className="num">Saldo após</th>
                                </tr>
                              </thead>
                              <tbody>
                                {a.loanSchedule.map((i: Item) => (
                                  <tr key={i.number}>
                                    <td>{i.number}</td>
                                    <td>{i.dueDate}</td>
                                    <td className="num">
                                      <Money value={i.amount} currency={a.currency || "BRL"} />
                                    </td>
                                    <td className="num">
                                      <Money value={i.interest} currency={a.currency || "BRL"} />
                                    </td>
                                    <td className="num">
                                      <Money value={i.principal} currency={a.currency || "BRL"} />
                                    </td>
                                    <td className="num">
                                      <Money value={i.balanceAfter} currency={a.currency || "BRL"} />
                                    </td>
                                  </tr>
                                ))}
                              </tbody>
                            </table>
                          </TableWrap>
                        </details>
                      ) : (
                        "Cronograma indisponível nesta consulta"
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableWrap>
        </div>
      )}

      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h2>Indicadores da carteira</h2>
            <p className="subtitle">
              Resultado das posições de investimento na data consultada.
            </p>
          </div>
        </div>
        <dl className="portfolio-indicator-grid">
          <div className="portfolio-indicator">
            <dt>Ganho</dt>
            <dd>
              <Money
                value={portfolio.performance?.gain}
                emptyLabel="Pendente"
              />
            </dd>
          </div>
          <div className="portfolio-indicator">
            <dt>TWR</dt>
            <dd>{percentage(portfolio.performance?.twr)}</dd>
          </div>
          <div className="portfolio-indicator">
            <dt>XIRR</dt>
            <dd>{percentage(portfolio.performance?.xirr)}</dd>
          </div>
        </dl>
        {portfolio.performance?.reason && (
          <p className="subtitle">{portfolio.performance.reason}</p>
        )}
        {investmentRows.length ? (
          <TableWrap>
            <table className="list">
              <thead>
                <tr>
                  <th>Posição</th>
                  <th className="num">Ganho</th>
                  <th className="num">Preço</th>
                  <th className="num">Câmbio</th>
                  <th className="num">TWR</th>
                  <th className="num">XIRR</th>
                  <th>Observação</th>
                </tr>
              </thead>
              <tbody>
                {investmentRows.map((r) => (
                  <tr key={r.id}>
                    <td>
                      <span className="cell-primary">{r.name}</span>
                    </td>
                    <td className="num">
                      <Money
                        value={r.performance?.gain}
                        emptyLabel="Pendente"
                      />
                    </td>
                    <td className="num">
                      <Money
                        value={r.performance?.priceGain}
                        emptyLabel="Pendente"
                      />
                    </td>
                    <td className="num">
                      <Money
                        value={r.performance?.fxGain}
                        emptyLabel="Pendente"
                      />
                    </td>
                    <td className="num">{percentage(r.performance?.twr)}</td>
                    <td className="num">{percentage(r.performance?.xirr)}</td>
                    <td title={r.performance?.reason || undefined}>
                      {r.performance?.reason || "—"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableWrap>
        ) : (
          <EmptyState
            className="portfolio-empty--compact"
            title="Nenhum indicador disponível."
          >
            Os indicadores aparecem quando há posições de investimento.
          </EmptyState>
        )}
      </div>

      <InvestmentAnalytics state={state} execute={execute} />

      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h2>Distribuição patrimonial</h2>
            <p className="subtitle">
              Composição dos ativos pela base e pelo titular selecionados.
            </p>
          </div>
        </div>
        <div className="toolbar">
          <label className="field">
            <span>Base</span>
            <select value={base} onChange={(e) => setBase(e.target.value)}>
              <option value="all">Ativos patrimoniais</option>
              <option value="investments">Carteira de investimentos</option>
            </select>
          </label>
          <label className="field">
            <span>Filtrar titular</span>
            <select
              value={filterMember}
              onChange={(e) => setFilterMember(e.target.value)}
            >
              <option value="">Todos</option>
              {(state.members || []).map((m: Item) => (
                <option key={m.id} value={m.id}>
                  {m.name}
                </option>
              ))}
            </select>
          </label>
        </div>
        {portfolio.partial && (
          <Alert
            variant="warning"
            role="alert"
            message="Percentuais indisponíveis enquanto houver dados pendentes."
          />
        )}
        <div className="portfolio-distribution-grid">
          {[
            "assetClass",
            "geography",
            "memberId",
            "currency",
            "custodian",
            "issuer",
          ].map(
            (field) => (
              <section key={field}>
                <h3>
                  {
                    (
                      {
                        assetClass: "Classe",
                        geography: "Geografia",
                        memberId: "Titular",
                        currency: "Moeda",
                        custodian: "Custodiante",
                        issuer: "Emissor",
                      } as Item
                    )[field]
                  }
                </h3>
                {distribution(field)}
              </section>
            ),
          )}
        </div>
      </div>

      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h2>
              {editingId ? "Atualizar avaliação" : "Cadastrar bem ou dívida"}
            </h2>
            <p className="subtitle">
              Registre uma avaliação ou atualize um item existente.
            </p>
          </div>
        </div>
        <label className="field">
          <span>Atualizar item existente</span>
          <select
            value={editingId}
            onChange={(e) => {
              const id = e.target.value;
              setEditingId(id);
              const item = latestAssets.find((a: Item) => a.id === id);
              if (item) {
                setName(item.name);
                setMember(item.memberId || "");
                setCurrency(item.currency || "BRL");
                setKind(item.kind);
                setAmount(String(item.amount / 100));
                setAsset(item.assetId || "");
                setDueDate(item.dueDate || "");
                setVisibility(item.visibility || "joint");
              } else {
                setName("");
                setMember("");
                setCurrency("BRL");
                setKind("asset");
                setAmount("");
                setAsset("");
                setDueDate("");
                setVisibility("joint");
              }
            }}
          >
            <option value="">Novo item</option>
            {latestAssets.map((a: Item) => (
              <option key={a.id} value={a.id}>
                {a.name}
              </option>
            ))}
          </select>
        </label>
        <form onSubmit={save}>
          <fieldset className="form-section portfolio-fieldset">
            <h3 className="form-section-title">Identificação</h3>
            <div className="form-grid form-grid--three">
              <label className="field">
                <span>Data da avaliação</span>
                <input
                  required
                  type="date"
                  value={valuationDate}
                  onChange={(e) => setValuationDate(e.target.value)}
                />
              </label>
              <label className="field">
                <span>Nome</span>
                <input
                  required
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
              </label>
              <label className="field">
                <span>Tipo</span>
                <select
                  value={kind}
                  disabled={!!editingId}
                  onChange={(e) => {
                    setKind(e.target.value);
                    setAsset("");
                  }}
                >
                  <option value="asset">Bem</option>
                  <option value="liability">Dívida</option>
                </select>
              </label>
              <label className="field">
                <span>Visibilidade</span>
                <select
                  value={visibility}
                  onChange={(e) => setVisibility(e.target.value)}
                >
                  <option value="joint">Conjunta (todos gerenciam)</option>
                  <option value="shared">Compartilhada (somente leitura)</option>
                  <option value="aggregate">Agregada (somente totais)</option>
                  <option value="private">Privada (somente titular)</option>
                </select>
              </label>
            </div>
          </fieldset>
          <fieldset className="form-section portfolio-fieldset">
            <h3 className="form-section-title">Valor e titular</h3>
            <div className="form-grid form-grid--three">
              <label className="field">
                <span>Titular</span>
                <select
                  value={memberId}
                  onChange={(e) => setMember(e.target.value)}
                >
                  <option value="">Não informado</option>
                  {(state.members || []).map((m: Item) => (
                    <option key={m.id} value={m.id}>
                      {m.name}
                    </option>
                  ))}
                </select>
              </label>
              <div className="portfolio-field-group">
                <CurrencyField
                  label="Moeda"
                  value={currency}
                  disabled={!!editingId}
                  onChange={(value) => {
                    setCurrency(value);
                    setCurrencyError("");
                  }}
                />
                <FieldError message={currencyError} />
              </div>
              <label className="field">
                <span>Valor na moeda</span>
                <NumericInput
                  format="money"
                  currency={currency}
                  required
                  min="0"
                  step="0.01"
                  value={amount}
                  onChange={setAmount}
                />
              </label>
              {kind === "liability" && (
                <label className="field">
                  <span>Data de vencimento</span>
                  <input
                    type="date"
                    value={dueDate}
                    onChange={(e) => setDueDate(e.target.value)}
                  />
                </label>
              )}
              {kind === "liability" && (
                <p className="subtitle">
                  Para não contar esta dívida duas vezes, vincule-a a uma conta
                  Financiamento/empréstimo em Contas (campo “Passivo manual
                  vinculado”): o saldo devedor calculado passa a valer e este
                  registro sai dos totais.
                </p>
              )}
              {kind === "liability" && (
                <label className="field">
                  <span>Bem vinculado</span>
                  <select
                    value={assetId}
                    onChange={(e) => setAsset(e.target.value)}
                  >
                    <option value="">Nenhum</option>
                    {latestAssets
                      .filter(
                        (a: Item) => a.kind === "asset" && a.id !== editingId,
                      )
                      .map((a: Item) => (
                        <option key={a.id} value={a.id}>
                          {a.name}
                        </option>
                      ))}
                  </select>
                </label>
              )}
            </div>
          </fieldset>
          <div className="portfolio-form-actions">
            <button className="button">Salvar</button>
          </div>
        </form>
      </div>
    </div>
  );
}
