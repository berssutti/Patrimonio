import "./portfolio.css";
import { cents as toCents, localDate } from "../values";
import React, { useState } from "react";
import { Badge, EmptyState, Money, TableWrap, formatMoney } from "../ui";
import { useSnackbar } from "../components/Snackbar";
import { NumericInput } from "../numeric";

type Item = Record<string, any>;
export default function Cards({
  state,
  execute,
  focusInvoiceKey,
}: {
  state: Item;
  execute: (a: Item) => Promise<void>;
  /** Fatura focada a partir de uma evidência de relatório (6D). */
  focusInvoiceKey?: string;
}) {
  const focusedInvoice = focusInvoiceKey
    ? (state.invoices || []).find((i: Item) => i.key === focusInvoiceKey)
    : undefined;
  const [cardId, setCard] = useState(focusedInvoice?.cardId || ""),
    [description, setDescription] = useState(""),
    [amount, setAmount] = useState(""),
    [date, setDate] = useState(localDate()),
    [payDate, setPayDate] = useState(localDate()),
    [count, setCount] = useState("1"),
    [accountId, setAccount] = useState(""),
    [payAmount, setPayAmount] = useState(""),
    [invoiceKey, setInvoiceKey] = useState(focusInvoiceKey || "");
  const snackbar = useSnackbar();
  const cards: Item[] = state.cards || [],
    accounts: Item[] = state.accounts || [],
    transactions: Item[] = state.transactions || [];
  const card = cards.find((x) => x.id === cardId);
  const cardCurrency =
    accounts.find((a) => a.id === card?.accountId)?.currency || "BRL";
  const money = (v: number) => formatMoney(v || 0, cardCurrency);
  const invoices: Item[] = (state.invoices || []).filter(
    (i: Item) => i.cardId === cardId,
  );
  const expenses = transactions.filter(
    (t) =>
      t.status !== "cancelled" &&
      t.kind === "expense" &&
      t.accountId === card?.accountId,
  );
  const months = Array.from(
    new Set(expenses.map((t) => String(t.date).slice(0, 7))),
  )
    .sort()
    .reverse();
  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (!card) return;
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "installment_purchase",
        item: {
          id: crypto.randomUUID(),
          kind: "expense",
          accountId: card.accountId,
          cardId: card.id,
          description,
          amount: toCents(amount),
          date,
          installmentCount: Number(count),
        },
      });
      if (!snackbar.isSessionCurrent(token)) return;
      setDescription("");
      setAmount("");
      snackbar.success("Compra registrada.", { key: "card.purchase" });
    } catch (e) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = e instanceof Error ? e.message : String(e);
      snackbar.error(detail.trim() || "Não foi possível registrar a compra.", {
        key: "card.purchase",
      });
    }
  }
  async function pay(e: React.FormEvent) {
    e.preventDefault();
    if (!card) return;
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "transactions",
        item: {
          id: crypto.randomUUID(),
          kind: "transfer",
          accountId,
          destinationAccountId: card.accountId,
          description: `Pagamento ${card.name}`,
          invoiceKey: invoiceKey || undefined,
          amount: toCents(payAmount),
          date: payDate,
        },
      });
      if (!snackbar.isSessionCurrent(token)) return;
      setPayAmount("");
      snackbar.success("Pagamento da fatura registrado.", {
        key: "invoice.pay",
      });
    } catch (e) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = e instanceof Error ? e.message : String(e);
      snackbar.error(
        detail.trim() || "Não foi possível registrar o pagamento da fatura.",
        { key: "invoice.pay" },
      );
    }
  }
  return (
    <section className="card section-space portfolio-enter">
      <div className="panel-head">
        <div>
          <h2>Compras e faturas</h2>
          <p className="subtitle">
            Selecione um cartão para registrar compras e pagamentos.
          </p>
        </div>
      </div>
      <label className="field cards-selector">
        <span>Cartão</span>
        <select
          value={cardId}
          onChange={(e) => {
            setInvoiceKey("");
            setCard(e.target.value);
          }}
        >
          <option value="">Selecione um cartão</option>
          {cards.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name}
            </option>
          ))}
        </select>
      </label>

      {!cards.length && (
        <EmptyState title="Nenhum cartão cadastrado.">
          Cadastre um cartão para registrar compras e acompanhar as faturas.
        </EmptyState>
      )}

      {cards.length > 0 && !card && (
        <EmptyState title="Nenhum cartão selecionado.">
          Escolha um cartão acima para ver compras, faturas e pagamentos.
        </EmptyState>
      )}

      {card && (
        <>
          <div className="cards-summary">
            <dl className="meta-grid">
              <div>
                <dt>Cartão</dt>
                <dd>{card.name}</dd>
              </div>
              <div>
                <dt>Fechamento</dt>
                <dd>Dia {card.closingDay}</dd>
              </div>
              <div>
                <dt>Vencimento</dt>
                <dd>Dia {card.dueDay}</dd>
              </div>
              {card.limit != null && (
                <div>
                  <dt>Limite</dt>
                  <dd>
                    <Money value={card.limit} currency={cardCurrency} />
                  </dd>
                </div>
              )}
              <div>
                <dt>Moeda da conta</dt>
                <dd>{cardCurrency}</dd>
              </div>
            </dl>
          </div>

          <div className="cards-forms-grid">
            <form onSubmit={submit} className="cards-subpanel">
              <h3>Nova compra</h3>
              <p className="subtitle">
                O valor total será dividido entre as parcelas.
              </p>
              <div className="section-space">
                <label className="field">
                  <span>Descrição</span>
                  <input
                    required
                    value={description}
                    onChange={(e) => setDescription(e.target.value)}
                  />
                </label>
                <label className="field">
                  <span>Valor total ({cardCurrency})</span>
                  <NumericInput
                    format="money"
                    currency={cardCurrency}
                    required
                    min="0.01"
                    step="0.01"
                    value={amount}
                    onChange={setAmount}
                  />
                </label>
                <p className="field-hint">
                  Valores lançados na moeda da conta vinculada: {cardCurrency}.
                </p>
                <label className="field">
                  <span>Data</span>
                  <input
                    type="date"
                    required
                    value={date}
                    onChange={(e) => setDate(e.target.value)}
                  />
                </label>
                <label className="field">
                  <span>Parcelas</span>
                  <NumericInput
                    format="integer"
                    required
                    min="1"
                    max="120"
                    step="1"
                    value={count}
                    onChange={setCount}
                  />
                </label>
              </div>
              <div className="portfolio-form-actions">
                <button className="button">Registrar compra</button>
              </div>
            </form>

            <form onSubmit={pay} className="cards-subpanel">
              <h3>Pagamento do cartão</h3>
              <p className="subtitle">
                O pagamento é registrado como transferência.
              </p>
              <div className="section-space">
                <label className="field">
                  <span>Data do pagamento</span>
                  <input
                    type="date"
                    required
                    value={payDate}
                    onChange={(e) => setPayDate(e.target.value)}
                  />
                </label>
                <label className="field">
                  <span>Conta de origem</span>
                  <select
                    required
                    value={accountId}
                    onChange={(e) => setAccount(e.target.value)}
                  >
                    <option value="">Selecione</option>
                    {accounts
                      .filter((x) => x.type !== "credit")
                      .map((x) => (
                        <option key={x.id} value={x.id}>
                          {x.name}
                        </option>
                      ))}
                  </select>
                </label>
                <label className="field">
                  <span>Fatura</span>
                  <select
                    required
                    value={invoiceKey}
                    onChange={(e) => setInvoiceKey(e.target.value)}
                  >
                    <option value="">Selecione uma fatura</option>
                    {invoices
                      .filter((i) => i.remaining > 0)
                      .map((i) => (
                        <option key={i.key} value={i.key}>
                          {i.dueDate} · {money(i.remaining)} pendente
                        </option>
                      ))}
                  </select>
                </label>
                <label className="field">
                  <span>Valor ({cardCurrency})</span>
                  <NumericInput
                    format="money"
                    currency={cardCurrency}
                    required
                    step="0.01"
                    min="0.01"
                    value={payAmount}
                    onChange={setPayAmount}
                  />
                </label>
                <p className="field-hint">
                  Pagamento na moeda da fatura: {cardCurrency}.
                </p>
              </div>
              <div className="portfolio-form-actions">
                <button className="button secondary">
                  Registrar pagamento
                </button>
              </div>
            </form>
          </div>

          <div className="section-space">
            <h3>Faturas</h3>
            {invoices.length ? (
              <TableWrap>
                <table className="list">
                  <thead>
                    <tr>
                      <th>Fechamento</th>
                      <th>Vencimento</th>
                      <th className="num">Total</th>
                      <th className="num">Pago</th>
                      <th className="num">Em aberto</th>
                      <th className="num">Crédito</th>
                      <th>Status</th>
                    </tr>
                  </thead>
                  <tbody>
                    {invoices.map((i) => (
                      <tr key={i.key}>
                        <td>{i.closingDate}</td>
                        <td>{i.dueDate}</td>
                        <td className="num">
                          <Money value={i.total} currency={cardCurrency} />
                        </td>
                        <td className="num">
                          <Money value={i.paid} currency={cardCurrency} />
                        </td>
                        <td className="num cards-open-amount">
                          <Money value={i.remaining} currency={cardCurrency} />
                        </td>
                        <td className="num">
                          <Money
                            value={i.credit || 0}
                            currency={cardCurrency}
                          />
                        </td>
                        <td>
                          {i.remaining > 0 ? (
                            <Badge tone="warning">Em aberto</Badge>
                          ) : (
                            <Badge tone="positive">Paga</Badge>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </TableWrap>
            ) : (
              <EmptyState
                className="portfolio-empty--compact"
                title="Nenhuma fatura encontrada."
              />
            )}
          </div>

          <div className="section-space">
            <h3>Compras por mês</h3>
            <p className="subtitle">
              Fechamento dia {card.closingDay} · Vencimento dia {card.dueDay}.
              Os valores abaixo agrupam parcelas pela data registrada.
            </p>
            {months.length ? (
              <div className="cards-months-grid">
                {months.map((month) => {
                  const monthExpenses = expenses.filter((t) =>
                    String(t.date).startsWith(month),
                  );
                  const monthTotal = monthExpenses.reduce(
                    (n, t) => n + Number(t.amount || 0),
                    0,
                  );
                  return (
                    <article key={month} className="cards-month-card">
                      <div className="cards-month-head">
                        <strong>
                          {month} ·{" "}
                          <Money value={monthTotal} currency={cardCurrency} />
                        </strong>
                        <Badge tone="neutral">
                          {monthExpenses.length}{" "}
                          {monthExpenses.length === 1 ? "compra" : "compras"}
                        </Badge>
                      </div>
                      <TableWrap>
                        <table className="list list--compact">
                          <thead>
                            <tr>
                              <th>Data</th>
                              <th>Descrição</th>
                              <th className="num">Valor</th>
                            </tr>
                          </thead>
                          <tbody>
                            {monthExpenses.map((t) => (
                              <tr key={t.id}>
                                <td>{t.date}</td>
                                <td>{t.description}</td>
                                <td className="num">
                                  <Money
                                    value={t.amount}
                                    currency={cardCurrency}
                                  />
                                </td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </TableWrap>
                    </article>
                  );
                })}
              </div>
            ) : (
              <EmptyState
                className="portfolio-empty--compact"
                title="Nenhuma compra registrada neste cartão."
              />
            )}
          </div>
        </>
      )}
    </section>
  );
}
