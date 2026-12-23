import "./portfolio.css";
import { cents as toCents, localDate } from "../values";
import React, { useState } from "react";
import { Badge, EmptyState, Money, TableWrap, cx } from "../ui";
import { useSnackbar } from "../components/Snackbar";
import { CurrencyField, normalizeCurrencyCode } from "../currency";
import { NumericInput, type NumericFormat } from "../numeric";
import InvestmentAnalytics from "./InvestmentAnalytics";
import { ASSET_CLASS_SUGGESTIONS } from "../contract";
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

function currentValue(state: Item, item: Item): number | null {
  const row = (state.portfolio?.rows || []).find(
    (r: Item) => r.id === item.id && r.kind === "investment",
  );
  const amount = row?.amount ?? item.amount ?? 0;
  return Number(amount);
}

export default function Investments({
  state,
  execute,
}: {
  state: Item;
  execute: (a: Item) => Promise<void>;
}) {
  const [investmentId, setInvestment] = useState(""),
    [accountId, setAccount] = useState(""),
    [createAccountId, setCreateAccount] = useState(""),
    [createDate, setCreateDate] = useState(localDate()),
    [seriesDate, setSeriesDate] = useState(localDate()),
    [kind, setKind] = useState("contribution"),
    [amount, setAmount] = useState(""),
    [date, setDate] = useState(localDate()),
    [createCurrencyError, setCreateCurrencyError] = useState(""),
    [createTaxRateError, setCreateTaxRateError] = useState(""),
    [seriesFxError, setSeriesFxError] = useState("");
  const snackbar = useSnackbar();
  const [goalId, setGoal] = useState(""),
    [contractRate, setContractRate] = useState(""),
    [fxCurrency, setFxCurrency] = useState("USD"),
    [seriesSymbol, setSeriesSymbol] = useState("");
  const [name, setName] = useState(""),
    [symbol, setSymbol] = useState(""),
    [memberId, setMember] = useState(""),
    [visibility, setVisibility] = useState("joint"),
    [custodian, setCustodian] = useState(""),
    [issuer, setIssuer] = useState(""),
    [currency, setCurrency] = useState("BRL"),
    [quantity, setQuantity] = useState(""),
    [price, setPrice] = useState(""),
    [averageCost, setCost] = useState(""),
    [initialAmount, setInitialAmount] = useState("");
  const create = async (e: React.FormEvent) => {
    e.preventDefault();
    setCreateCurrencyError("");
    setCreateTaxRateError("");
    const currencyCode = normalizeCurrencyCode(currency);
    if (!currencyCode) {
      setCreateCurrencyError(
        "Moeda inválida: use um código ISO 4217 de três letras (ex.: BRL, USD, EUR, GBP).",
      );
      return;
    }
    const assetClass =
      taxonomyChoice === "__other__" ? taxonomyOther.trim() : taxonomyChoice;
    let taxRateBps: number | undefined;
    if (taxRegime === "taxable" && taxRatePct.trim()) {
      const pct = Number(taxRatePct.trim().replace(",", "."));
      if (!Number.isFinite(pct) || pct <= 0 || pct > 100) {
        setCreateTaxRateError(
          "Alíquota de tributação inválida: informe um percentual maior que 0 e no máximo 100, ou deixe vazio.",
        );
        return;
      }
      taxRateBps = Math.round(pct * 100);
    }
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "investments",
        item: {
          name,
          symbol,
          memberId,
          visibility,
          accountId: createAccountId,
          custodian,
          assetClass,
          issuer,
          currency: currencyCode,
          ...(initialAmount ? { amount: toCents(initialAmount) } : {}),
          date: createDate,
          goalId,
          contractRate,
          geography: geography.trim() || undefined,
          source: "manual",
          risk,
          indexer,
          maturity,
          liquidity,
          taxRegime,
          ...(taxRateBps != null ? { taxRateBps } : {}),
          ...(taxationNotes.trim() ? { taxationNotes: taxationNotes.trim() } : {}),
          ...(quantity && { quantity }),
          ...(price && { price }),
          ...(averageCost && { averageCost }),
        },
      });
      setName("");
      setInitialAmount("");
      setQuantity("");
      setPrice("");
      setCost("");
      setSymbol("");
      setVisibility("joint");
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.success("Investimento cadastrado.", {
        key: "investment.save",
      });
    } catch (e) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = e instanceof Error ? e.message : String(e);
      snackbar.error(
        detail.trim() || "Não foi possível cadastrar o investimento.",
        { key: "investment.save" },
      );
    }
  };
  const [transferQuantity, setTransferQuantity] = useState(""),
    [selected, setSelected] = useState(""),
    [geography, setGeography] = useState(""),
    [risk, setRisk] = useState(""),
    [indexer, setIndexer] = useState(""),
    [maturity, setMaturity] = useState(""),
    [liquidity, setLiquidity] = useState(""),
    [taxonomyChoice, setTaxonomyChoice] = useState(""),
    [taxonomyOther, setTaxonomyOther] = useState(""),
    [taxRegime, setTaxRegime] = useState("unknown"),
    [taxRatePct, setTaxRatePct] = useState(""),
    [taxationNotes, setTaxationNotes] = useState(""),
    [movementSource, setMovementSource] = useState("manual");
  const [fee, setFee] = useState(""),
    [rate, setRate] = useState(""),
    [seriesKind, setSeriesKind] = useState("prices"),
    [seriesValue, setSeriesValue] = useState(""),
    [source, setSource] = useState("");
  const saveSeries = async (e: React.FormEvent) => {
    e.preventDefault();
    setSeriesFxError("");
    if (seriesKind === "rates" && !normalizeCurrencyCode(fxCurrency)) {
      setSeriesFxError(
        "Moeda inválida: use um código ISO 4217 de três letras (ex.: USD, EUR, GBP).",
      );
      return;
    }
    const operationKey =
      seriesKind === "prices" ? "investment.price.save" : "investment.rate.save";
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: seriesKind,
        item:
          seriesKind === "prices"
            ? {
                symbol: seriesSymbol,
                date: seriesDate,
                price: seriesValue,
                source,
              }
            : {
                currency: normalizeCurrencyCode(fxCurrency) || fxCurrency,
                date: seriesDate,
                rate: seriesValue,
                source,
              },
      });
      setSeriesValue("");
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.success(
        seriesKind === "prices"
          ? "Preço registrado."
          : "Cotação de câmbio registrada.",
        { key: operationKey },
      );
    } catch (e) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = e instanceof Error ? e.message : String(e);
      snackbar.error(detail.trim() || "Não foi possível salvar a cotação.", {
        key: operationKey,
      });
    }
  };
  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    const operationKey =
      kind === "valuation"
        ? "investment.valuation"
        : kind === "redemption"
          ? "investment.redemption"
          : kind === "dividend"
            ? "investment.dividend"
            : "investment.contribution";
    const token = snackbar.getSessionToken();
    try {
      const quantitative =
        kind === "valuation" &&
        (state.investments || []).find((i: Item) => i.id === investmentId)
          ?.quantity != null;
      const cents = quantitative ? 0 : toCents(amount);
      await execute(
        kind === "valuation"
          ? {
              type: "investment_valuation",
              investmentId,
              date,
              source: movementSource.trim() || "manual",
              ...((state.investments || []).find(
                (i: Item) => i.id === investmentId,
              )?.quantity
                ? { price: amount }
                : { amount: cents }),
            }
          : {
              type: "investment_transfer",
              investmentId,
              accountId,
              kind,
              amount: cents,
              date,
              source: movementSource.trim() || "manual",
              ...(transferQuantity && { quantity: transferQuantity }),
              ...(fee && { fee: toCents(fee) }),
              ...(rate && { rate }),
            },
      );
      setAmount("");
      setFee("");
      setRate("");
      setTransferQuantity("");
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.success(
        kind === "valuation"
          ? "Valor da posição atualizado."
          : kind === "redemption"
            ? "Resgate registrado."
            : kind === "dividend"
              ? "Provento registrado."
              : "Aporte registrado.",
        { key: operationKey },
      );
    } catch (e) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = e instanceof Error ? e.message : String(e);
      snackbar.error(
        detail.trim() || "Não foi possível registrar a movimentação.",
        { key: operationKey },
      );
    }
  };

  const investments: Item[] = state.investments || [];
  const selectedItem = investments.find((i: Item) => i.id === selected);
  const valuations = (state.investmentValuations || []).filter(
    (v: Item) => v.investmentId === selected,
  );
  const latestValuation = [...valuations].sort((a: Item, b: Item) =>
    `${a.date || ""}|${a.updatedAt || ""}|${a.id || ""}`.localeCompare(
      `${b.date || ""}|${b.updatedAt || ""}|${b.id || ""}`,
    ),
  )[valuations.length - 1];
  const taxRegimeLabel = (v: Item) =>
    v.taxRegime === "exempt"
      ? "Isento"
      : v.taxRegime === "taxable"
        ? `Tributável${v.taxRateBps != null ? ` (${(Number(v.taxRateBps) / 100).toFixed(2)}%)` : ""}`
        : "Desconhecida";
  const movements = (state.transactions || []).filter(
    (t: Item) => t.investmentId === selected,
  );
  const accountOptions = (state.accounts || []).filter(
    (a: Item) => a.type !== "credit",
  );

  const focusCreateForm = () => {
    const section = document.getElementById("portfolio-investment-create");
    section?.scrollIntoView?.({ behavior: "smooth", block: "start" });
    document.getElementById("portfolio-investment-name")?.focus?.();
  };

  const textField = (
    label: string,
    value: string,
    setter: (v: string) => void,
    extra?: { id?: string; required?: boolean },
  ) => (
    <label className="field" key={label}>
      <span>{label}</span>
      <input
        id={extra?.id}
        required={extra?.required}
        value={value}
        onChange={(e) => setter(e.target.value)}
      />
    </label>
  );

  const numericField = (
    label: string,
    value: string,
    setter: (v: string) => void,
    options: {
      format: NumericFormat;
      currency?: string;
      decimals?: number;
      required?: boolean;
    },
  ) => (
    <label className="field" key={label}>
      <span>{label}</span>
      <NumericInput
        format={options.format}
        currency={options.currency}
        decimals={options.decimals}
        required={options.required}
        value={value}
        onChange={setter}
      />
    </label>
  );

  const movementInvestment = investments.find((i: Item) => i.id === investmentId);
  const movementCurrency =
    normalizeCurrencyCode(movementInvestment?.currency) || "BRL";
  const movementUnitPrice =
    kind === "valuation" && movementInvestment?.quantity != null;

  return (
    <div className="portfolio-enter">
      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h2>Carteira de investimentos</h2>
            <p className="subtitle">
              Selecione uma posição para ver avaliações e movimentações.
            </p>
          </div>
          <button type="button" className="button" onClick={focusCreateForm}>
            Cadastrar investimento
          </button>
        </div>
        {investments.length ? (
          <TableWrap>
            <table className="list">
              <thead>
                <tr>
                  <th>Posição</th>
                  <th>Identificador</th>
                  <th>Moeda</th>
                  <th className="num">Valor atual</th>
                </tr>
              </thead>
              <tbody>
                {investments.map((item: Item) => (
                  <tr
                    key={item.id}
                    className={cx(
                      item.id === selected && "portfolio-row-selected",
                    )}
                  >
                    <td>
                      <button
                        type="button"
                        className="portfolio-row-button"
                        aria-pressed={item.id === selected}
                        onClick={() => setSelected(item.id)}
                      >
                        {item.name}
                      </button>
                      {item.assetClass && (
                        <span className="cell-sub">{item.assetClass}</span>
                      )}
                    </td>
                    <td>{item.symbol || "—"}</td>
                    <td>{item.currency || "BRL"}</td>
                    <td className="num">
                      <Money
                        value={currentValue(state, item)}
                        currency={item.currency || "BRL"}
                      />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableWrap>
        ) : (
          <EmptyState title="Nenhum investimento cadastrado.">
            Cadastre o primeiro investimento no formulário abaixo.
          </EmptyState>
        )}
      </div>

      {selected && selectedItem && (
        <div className="card section-space portfolio-detail">
          <div className="panel-head">
            <div>
              <h2>Detalhe e histórico</h2>
              <p className="subtitle">{selectedItem.name}</p>
            </div>
            <Badge tone="info">{selectedItem.currency || "BRL"}</Badge>
          </div>
          <dl className="meta-grid">
            <div>
              <dt>Identificador</dt>
              <dd>{selectedItem.symbol || "Sem identificador"}</dd>
            </div>
            <div>
              <dt>Classe</dt>
              <dd>{selectedItem.assetClass || "Classe não informada"}</dd>
            </div>
            <div>
              <dt>Geografia</dt>
              <dd>{selectedItem.geography || "Não informada"}</dd>
            </div>
            <div>
              <dt>Tributação</dt>
              <dd>
                {taxRegimeLabel(selectedItem)}
                {selectedItem.taxationNotes ? (
                  <span className="cell-sub">{selectedItem.taxationNotes}</span>
                ) : null}
              </dd>
            </div>
            <div>
              <dt>Última atualização</dt>
              <dd>
                {latestValuation
                  ? `${latestValuation.date || "—"} · origem: ${latestValuation.source || "não informada"}`
                  : "Sem avaliação registrada"}
                {latestValuation?.updatedAt ? (
                  <span className="cell-sub">
                    registrado em {String(latestValuation.updatedAt).slice(0, 19).replace("T", " ")}
                  </span>
                ) : null}
              </dd>
            </div>
            <div>
              <dt>Quantidade</dt>
              <dd>{selectedItem.quantity || "Desconhecida"}</dd>
            </div>
            <div>
              <dt>Preço médio</dt>
              <dd>{selectedItem.averageCost || "Desconhecido"}</dd>
            </div>
            <div>
              <dt>Custodiante</dt>
              <dd>{selectedItem.custodian || "Não informado"}</dd>
            </div>
            <div>
              <dt>Valor atual</dt>
              <dd>
                <Money
                  value={currentValue(state, selectedItem)}
                  currency={selectedItem.currency || "BRL"}
                />
              </dd>
            </div>
          </dl>

          <div className="portfolio-history-grid">
            <section>
              <h3>Avaliações</h3>
              {valuations.length ? (
                <TableWrap>
                  <table className="list list--compact">
                    <thead>
                      <tr>
                        <th>Data</th>
                        <th className="num">Valor</th>
                        <th>Origem</th>
                        <th>Registrado em</th>
                      </tr>
                    </thead>
                    <tbody>
                      {valuations.map((v: Item) => (
                        <tr key={v.id}>
                          <td>{v.date}</td>
                          <td className="num">
                            <Money
                              value={v.amount}
                              currency={selectedItem.currency || "BRL"}
                            />
                          </td>
                          <td>{v.source || "não informada"}</td>
                          <td>
                            {v.updatedAt
                              ? String(v.updatedAt).slice(0, 19).replace("T", " ")
                              : "não informado"}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </TableWrap>
              ) : (
                <EmptyState
                  className="portfolio-empty--compact"
                  title="Nenhuma avaliação registrada."
                >
                  As atualizações de valor aparecerão aqui.
                </EmptyState>
              )}
            </section>
            <section>
              <h3>Movimentações</h3>
              {movements.length ? (
                <TableWrap>
                  <table className="list list--compact">
                    <thead>
                      <tr>
                        <th>Data</th>
                        <th>Operação</th>
                        <th className="num">Valor</th>
                      </tr>
                    </thead>
                    <tbody>
                      {movements.map((t: Item) => (
                        <tr key={t.id}>
                          <td>{t.date}</td>
                          <td>
                            {(
                              {
                                investment_contribution: "Aporte",
                                investment_redemption: "Resgate",
                                investment_dividend: "Provento",
                              } as Item
                            )[t.dividend ? "investment_dividend" : t.kind] ||
                              t.kind}
                          </td>
                          <td className="num">
                            <Money
                              value={t.amount}
                              currency={
                                (state.accounts || []).find(
                                  (a: Item) => a.id === t.accountId,
                                )?.currency || "BRL"
                              }
                            />
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </TableWrap>
              ) : (
                <EmptyState
                  className="portfolio-empty--compact"
                  title="Nenhuma movimentação registrada."
                >
                  Aportes, resgates e proventos aparecerão aqui.
                </EmptyState>
              )}
            </section>
          </div>
        </div>
      )}

      <div className="card section-space" id="portfolio-investment-create">
        <div className="panel-head">
          <div>
            <h2>Cadastrar investimento</h2>
            <p className="subtitle">
              Identifique a posição, informe custo e classificação.
            </p>
          </div>
        </div>
        <form onSubmit={create}>
          <fieldset className="form-section portfolio-fieldset">
            <h3 className="form-section-title">Identificação</h3>
            <div className="form-grid form-grid--three">
              {textField("Nome", name, setName, {
                id: "portfolio-investment-name",
                required: true,
              })}
              {textField("Identificador", symbol, setSymbol)}
              <label className="field">
                <span>Titular</span>
                <select
                  value={memberId}
                  onChange={(e) => setMember(e.target.value)}
                >
                  <option value="">Selecione</option>
                  {(state.members || []).map((m: Item) => (
                    <option key={m.id} value={m.id}>
                      {m.name}
                    </option>
                  ))}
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
              {textField("Custodiante", custodian, setCustodian)}
              {textField("Emissor", issuer, setIssuer)}
            </div>
          </fieldset>

          <fieldset className="form-section portfolio-fieldset">
            <h3 className="form-section-title">Posição e custo</h3>
            <div className="form-grid form-grid--three">
              {numericField("Quantidade", quantity, setQuantity, {
                format: "decimal",
                decimals: 8,
              })}
              {numericField("Preço", price, setPrice, {
                format: "money",
                currency,
                decimals: 8,
              })}
              {numericField("Preço médio", averageCost, setCost, {
                format: "money",
                currency,
                decimals: 8,
              })}
              <div className="portfolio-field-group">
                <CurrencyField
                  label="Moeda"
                  value={currency}
                  onChange={(value) => {
                    setCurrency(value);
                    setCreateCurrencyError("");
                  }}
                />
                <FieldError message={createCurrencyError} />
              </div>
              <label className="field">
                <span>Valor total na moeda</span>
                <NumericInput
                  format="money"
                  currency={currency}
                  min="0"
                  step="0.01"
                  value={initialAmount}
                  onChange={setInitialAmount}
                />
              </label>
              <label className="field">
                <span>Data</span>
                <input
                  required
                  type="date"
                  value={createDate}
                  onChange={(e) => setCreateDate(e.target.value)}
                />
              </label>
            </div>
          </fieldset>

          <fieldset className="form-section portfolio-fieldset">
            <h3 className="form-section-title">Classificação e risco</h3>
            <div className="form-grid form-grid--three">
              <label className="field">
                <span>Classe</span>
                <select
                  value={taxonomyChoice}
                  onChange={(e) => setTaxonomyChoice(e.target.value)}
                >
                  <option value="">Selecione (sem classe)</option>
                  {ASSET_CLASS_SUGGESTIONS.map((suggestion) => (
                    <option key={suggestion} value={suggestion}>
                      {suggestion}
                    </option>
                  ))}
                  <option value="__other__">Outro</option>
                </select>
              </label>
              {taxonomyChoice === "__other__" && (
                <label className="field">
                  <span>Outra classe</span>
                  <input
                    value={taxonomyOther}
                    onChange={(e) => setTaxonomyOther(e.target.value)}
                    placeholder="Descreva a classe"
                  />
                </label>
              )}
              {textField("Exposição geográfica", geography, setGeography)}
              <label className="field">
                <span>Regime de tributação</span>
                <select
                  value={taxRegime}
                  onChange={(e) => setTaxRegime(e.target.value)}
                >
                  <option value="unknown">Desconhecido</option>
                  <option value="exempt">Isento</option>
                  <option value="taxable">Tributável</option>
                </select>
              </label>
              {taxRegime === "taxable" && (
                <div className="portfolio-field-group">
                  <label className="field">
                    <span>Alíquota de referência (%)</span>
                    <NumericInput
                      format="percent"
                      min="0"
                      step="0.01"
                      value={taxRatePct}
                      onChange={(value) => {
                        setTaxRatePct(value);
                        setCreateTaxRateError("");
                      }}
                      placeholder="Ex.: 15"
                    />
                  </label>
                  <FieldError message={createTaxRateError} />
                </div>
              )}
              {textField(
                "Observações de tributação",
                taxationNotes,
                setTaxationNotes,
              )}
              {textField("Risco", risk, setRisk)}
              {textField("Taxa contratada", contractRate, setContractRate)}
              {textField("Indexador", indexer, setIndexer)}
              {textField("Vencimento", maturity, setMaturity)}
              {textField("Liquidez", liquidity, setLiquidity)}
            </div>
            <p className="subtitle">
              Sem regime informado, a posição fica como tributação
              desconhecida (nenhuma isenção é presumida) e a rentabilidade
              líquida estimada fica indisponível com alerta.
            </p>
          </fieldset>

          <fieldset className="form-section portfolio-fieldset">
            <h3 className="form-section-title">Relacionamentos e objetivo</h3>
            <div className="form-grid">
              <label className="field">
                <span>Conta</span>
                <select
                  value={createAccountId}
                  onChange={(e) => setCreateAccount(e.target.value)}
                >
                  <option value="">Selecione</option>
                  {accountOptions.map((a: Item) => (
                    <option key={a.id} value={a.id}>
                      {a.name}
                    </option>
                  ))}
                </select>
              </label>
              <label className="field">
                <span>Objetivo associado</span>
                <select
                  value={goalId}
                  onChange={(e) => setGoal(e.target.value)}
                >
                  <option value="">Nenhum</option>
                  {(state.goals || []).map((g: Item) => (
                    <option value={g.id} key={g.id}>
                      {g.name}
                    </option>
                  ))}
                </select>
              </label>
            </div>
          </fieldset>

          <div className="portfolio-form-actions">
            <button className="button">Cadastrar</button>
          </div>
        </form>
      </div>

      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h2>Preços e câmbio</h2>
            <p className="subtitle">
              Registre cotações de instrumentos e taxas para BRL.
            </p>
          </div>
        </div>
        <form onSubmit={saveSeries}>
          <div className="form-grid form-grid--three">
            <label className="field">
              <span>Série</span>
              <select
                value={seriesKind}
                onChange={(e) => setSeriesKind(e.target.value)}
              >
                <option value="prices">Preço de instrumento</option>
                <option value="rates">Câmbio para BRL</option>
              </select>
            </label>
            {seriesKind === "prices" ? (
              <label className="field">
                <span>Identificador</span>
                <input
                  required
                  value={seriesSymbol}
                  onChange={(e) => setSeriesSymbol(e.target.value)}
                />
              </label>
            ) : (
              <div className="portfolio-field-group">
                <CurrencyField
                  label="Moeda"
                  value={fxCurrency}
                  onChange={(value) => {
                    setFxCurrency(value);
                    setSeriesFxError("");
                  }}
                  options={["USD", "EUR", "GBP"]}
                />
                <FieldError message={seriesFxError} />
              </div>
            )}
            <label className="field">
              <span>Valor decimal</span>
              <NumericInput
                format="decimal"
                decimals={8}
                required
                value={seriesValue}
                onChange={setSeriesValue}
              />
            </label>
            <label className="field">
              <span>Data</span>
              <input
                required
                type="date"
                value={seriesDate}
                onChange={(e) => setSeriesDate(e.target.value)}
              />
            </label>
            <label className="field">
              <span>Origem</span>
              <input
                value={source}
                onChange={(e) => setSource(e.target.value)}
              />
            </label>
          </div>
          <div className="portfolio-form-actions">
            <button className="button">Salvar cotação</button>
          </div>
        </form>

        <div className="portfolio-history-grid">
          <section>
            <h3>Histórico de preços</h3>
            <p className="subtitle">Série de preço por instrumento.</p>
            {(state.prices || []).length ? (
              <TableWrap>
                <table className="list list--compact">
                  <thead>
                    <tr>
                      <th>Data</th>
                      <th>Identificador</th>
                      <th className="num">Preço</th>
                      <th>Origem</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(state.prices || []).map((p: Item) => (
                      <tr key={p.id}>
                        <td>{p.date}</td>
                        <td>{p.symbol}</td>
                        <td className="num">{p.price}</td>
                        <td>{p.source || "Origem não informada"}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </TableWrap>
            ) : (
              <EmptyState
                className="portfolio-empty--compact"
                title="Nenhum preço registrado."
              />
            )}
          </section>
          <section>
            <h3>Histórico de câmbio</h3>
            <p className="subtitle">Taxas de câmbio para BRL.</p>
            {(state.rates || []).length ? (
              <TableWrap>
                <table className="list list--compact">
                  <thead>
                    <tr>
                      <th>Data</th>
                      <th>Moeda</th>
                      <th className="num">Taxa</th>
                      <th>Origem</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(state.rates || []).map((r: Item) => (
                      <tr key={r.id}>
                        <td>{r.date}</td>
                        <td>{r.currency}</td>
                        <td className="num">{r.rate} BRL</td>
                        <td>{r.source || "Origem não informada"}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </TableWrap>
            ) : (
              <EmptyState
                className="portfolio-empty--compact"
                title="Nenhuma cotação de câmbio registrada."
              />
            )}
          </section>
        </div>
      </div>

      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h2>Movimentar investimento</h2>
            <p className="subtitle">
              Registre aportes, resgates ou atualize o valor da posição.
            </p>
          </div>
        </div>
        <form onSubmit={save}>
          <fieldset className="form-section portfolio-fieldset">
            <h3 className="form-section-title">Operação</h3>
            <div className="form-grid form-grid--three">
              <label className="field">
                <span>Investimento</span>
                <select
                  required
                  value={investmentId}
                  onChange={(e) => setInvestment(e.target.value)}
                >
                  <option value="">Selecione</option>
                  {investments.map((a: Item) => (
                    <option key={a.id} value={a.id}>
                      {a.name}
                    </option>
                  ))}
                </select>
              </label>
              <label className="field">
                <span>Operação</span>
                <select value={kind} onChange={(e) => setKind(e.target.value)}>
                  <option value="contribution">Aporte</option>
                  <option value="redemption">Resgate</option>
                  <option value="dividend">Provento</option>
                  <option value="valuation">Atualização de valor</option>
                </select>
              </label>
              {kind !== "valuation" && (
                <label className="field">
                  <span>Conta</span>
                  <select
                    required
                    value={accountId}
                    onChange={(e) => setAccount(e.target.value)}
                  >
                    <option value="">Selecione</option>
                    {accountOptions.map((a: Item) => (
                      <option key={a.id} value={a.id}>
                        {a.name}
                      </option>
                    ))}
                  </select>
                </label>
              )}
            </div>
          </fieldset>

          <fieldset className="form-section portfolio-fieldset">
            <h3 className="form-section-title">Valor e data</h3>
            <div className="form-grid form-grid--three">
              <label className="field">
                <span>
                  {kind === "valuation" &&
                  investments.find((i: Item) => i.id === investmentId)?.quantity
                    ? "Preço por unidade"
                    : "Valor na moeda"}
                </span>
                <NumericInput
                  format="money"
                  currency={movementCurrency}
                  decimals={movementUnitPrice ? 8 : 2}
                  required
                  step={movementUnitPrice ? "0.00000001" : "0.01"}
                  min="0"
                  value={amount}
                  onChange={setAmount}
                />
              </label>
              {kind !== "valuation" && (
                <>
                  <label className="field">
                    <span>Quantidade</span>
                    <NumericInput
                      format="decimal"
                      decimals={8}
                      value={transferQuantity}
                      onChange={setTransferQuantity}
                    />
                  </label>
                  <label className="field">
                    <span>Taxas</span>
                    <NumericInput
                      format="money"
                      currency={movementCurrency}
                      min="0"
                      step="0.01"
                      value={fee}
                      onChange={setFee}
                    />
                  </label>
                  <label className="field">
                    <span>Câmbio efetivo</span>
                    <NumericInput
                      format="decimal"
                      decimals={8}
                      value={rate}
                      onChange={setRate}
                    />
                  </label>
                </>
              )}
              <label className="field">
                <span>Data</span>
                <input
                  required
                  type="date"
                  value={date}
                  onChange={(e) => setDate(e.target.value)}
                />
              </label>
              <label className="field">
                <span>Origem da atualização</span>
                <input
                  value={movementSource}
                  onChange={(e) => setMovementSource(e.target.value)}
                  placeholder="manual, corretora, planilha…"
                />
              </label>
            </div>
          </fieldset>

          <div className="portfolio-form-actions">
            <button className="button">Registrar</button>
          </div>
        </form>
      </div>

      <InvestmentAnalytics state={state} execute={execute} />
    </div>
  );
}
