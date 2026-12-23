import { useState } from "react";
import { Link2 } from "lucide-react";
import { Badge, EmptyState, formatDate, formatMoney, useConfirm } from "../ui";
import { useSnackbar } from "../components/Snackbar";

import { candidates, Transaction } from "./candidates";

const kindLabels: Record<string, string> = {
  accept: "Confirmado",
  match: "Vinculado",
  transfer: "Transferência",
  refund: "Estorno ou reembolso",
};

const kindTones: Record<
  string,
  "positive" | "negative" | "warning" | "neutral" | "info" | "lime"
> = {
  accept: "positive",
  match: "info",
  transfer: "neutral",
  refund: "warning",
};

export default function Reconciliation({
  state,
  execute,
}: {
  state: any;
  execute: (action: any) => Promise<void>;
}) {
  const [sourceId, setSource] = useState(""),
    [targetId, setTarget] = useState(""),
    [kind, setKind] = useState("match"),
    [busy, setBusy] = useState(false),
    [query, setQuery] = useState(""),
    [limit, setLimit] = useState(50);
  const { confirm, confirmDialog } = useConfirm();
  const snackbar = useSnackbar();
  const transactions: Transaction[] = state.transactions || [];
  const pending = transactions.filter(
    (t) => t.importBatchId && !t.reconciliationId && t.status !== "cancelled",
  );
  const matches = candidates(
    transactions.find((t) => t.id === sourceId),
    transactions,
    kind,
    state.accounts || [],
  );
  const accountById = new Map(
    (state.accounts || []).map((a: any) => [a.id, a]),
  );
  const label = (t: Transaction) =>
    `${formatDate(t.date)} · ${t.description || t.kind} · ${formatMoney(t.amount, (accountById.get(t.accountId) as any)?.currency || "BRL")} · ${(accountById.get(t.accountId) as any)?.name || "Conta"}`;
  async function apply(action: any) {
    setBusy(true);
    const token = snackbar.getSessionToken();
    const isUndo = action.type === "undo_reconciliation";
    const key = isUndo
      ? "imports.reconciliation.undo"
      : "imports.reconciliation.apply";
    try {
      await execute(action);
      setSource("");
      setTarget("");
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success(
          isUndo ? "Conciliação desfeita." : "Conciliação confirmada.",
          { key },
        );
      }
    } catch (e) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(String(e), { key });
      }
    } finally {
      setBusy(false);
    }
  }
  async function undo(reconciliationId: string) {
    const ok = await confirm({
      title: "Desfazer conciliação?",
      message:
        "Desfazer esta conciliação? Os lançamentos voltarão a ficar pendentes.",
      confirmLabel: "Desfazer conciliação",
      tone: "danger",
    });
    if (!ok) {
      snackbar.info("Desfazer conciliação cancelado.", {
        key: "imports.reconciliation.undo",
      });
      return;
    }
    apply({ type: "undo_reconciliation", reconciliationId });
  }
  const pendingLabel =
    pending.length === 0
      ? "Nenhum lançamento importado sem vínculo"
      : pending.length === 1
        ? "1 lançamento importado sem vínculo"
        : `${pending.length} lançamentos importados sem vínculo`;
  const confirmDisabledReason = !sourceId
    ? "Selecione um lançamento importado para continuar."
    : kind !== "accept" && !targetId
      ? "Selecione a movimentação correspondente para continuar."
      : "";
  const visibleMatches = matches
    .filter(({ transaction: t }) =>
      label(t).toLocaleLowerCase().includes(query.toLocaleLowerCase()),
    )
    .slice(0, limit);
  return (
    <section
      className="card section-space reconciliation imports-enter"
      aria-label="Conciliação financeira"
    >
      <div className="panel-head">
        <div>
          <h2>Conciliação financeira</h2>
          <p className="subtitle">
            Revise os lançamentos importados e vincule a operação
            correspondente. A confiança é uma sugestão baseada em valor, data e
            tipo. Confirme os dados antes de prosseguir.
          </p>
        </div>
        <Badge tone={pending.length > 0 ? "warning" : "positive"}>
          {pendingLabel}
        </Badge>
      </div>
      <div className="reconciliation-form">
        <label className="field">
          <span>Lançamento importado</span>
          <select
            value={sourceId}
            onChange={(e) => {
              setSource(e.target.value);
              setTarget("");
              setQuery("");
              setLimit(50);
            }}
          >
            <option value="">Selecione</option>
            {pending.map((t) => (
              <option key={t.id} value={t.id}>
                {label(t)}
              </option>
            ))}
          </select>
        </label>
        <label className="field">
          <span>Tipo de vínculo</span>
          <select
            value={kind}
            onChange={(e) => {
              setKind(e.target.value);
              setTarget("");
              setLimit(50);
            }}
          >
            <option value="accept">
              Confirmar receita ou despesa independente
            </option>
            <option value="match">
              Movimentação já registrada, fatura, parcela ou investimento
            </option>
            <option value="transfer">Transferência entre contas</option>
            <option value="refund">Estorno ou reembolso de despesa</option>
          </select>
        </label>
        {kind !== "accept" && (
          <label className="field">
            <span>Buscar movimentação</span>
            <input
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setLimit(50);
              }}
              placeholder="Buscar na lista de candidatos"
            />
          </label>
        )}
        {kind !== "accept" && (
          <label className="field">
            <span>Movimentação correspondente</span>
            <select
              value={targetId}
              onChange={(e) => setTarget(e.target.value)}
            >
              <option value="">Selecione</option>
              {visibleMatches.map(({ transaction: t, confidence, signals }) => (
                <option key={t.id} value={t.id}>
                  {confidence} — {label(t)} (
                  {signals.join(", ") || "sem sinais"})
                </option>
              ))}
            </select>
            {sourceId && visibleMatches.length === 0 && (
              <span className="field-hint">
                Nenhum candidato com os filtros atuais.
              </span>
            )}
          </label>
        )}
      </div>
      {kind !== "accept" && matches.length > limit && (
        <button
          type="button"
          className="button secondary small"
          onClick={() => setLimit(limit + 50)}
        >
          Mostrar mais candidatos
        </button>
      )}
      <div className="imports-actions">
        {confirmDisabledReason && (
          <span className="imports-disabled-reason">
            {confirmDisabledReason}
          </span>
        )}
        <button
          type="button"
          className="button"
          disabled={!sourceId || (kind !== "accept" && !targetId) || busy}
          onClick={() =>
            apply(
              kind === "accept"
                ? { type: "reconcile", sourceId, kind }
                : { type: "reconcile", sourceId, targetId, kind },
            )
          }
        >
          <Link2 size={16} aria-hidden="true" />
          <span>Confirmar conciliação</span>
        </button>
      </div>
      <div className="form-section">
        <div className="panel-head">
          <div>
            <h3>Conciliações registradas</h3>
          </div>
        </div>
        {(state.reconciliations || []).length > 0 ? (
          <div className="reconciliation-items">
            {(state.reconciliations || []).map((r: any) => (
              <div key={r.id} className="reconciliation-item">
                <Badge tone={kindTones[r.kind] || "neutral"}>
                  {kindLabels[r.kind] || r.kind}
                </Badge>
                <span className="reconciliation-item-main">
                  <span className="cell-primary">
                    {r.source?.description || r.source?.id}
                  </span>
                  <span aria-hidden="true">↔</span>
                  <span>{r.target?.description || r.target?.id}</span>
                </span>
                <button
                  type="button"
                  className="button secondary small"
                  disabled={busy}
                  onClick={() => undo(r.id)}
                >
                  Desfazer conciliação
                </button>
              </div>
            ))}
          </div>
        ) : (
          <EmptyState
            icon={<Link2 size={22} aria-hidden="true" />}
            title="Nenhuma conciliação registrada"
          >
            Os vínculos confirmados aparecerão aqui.
          </EmptyState>
        )}
      </div>
      {confirmDialog}
    </section>
  );
}
