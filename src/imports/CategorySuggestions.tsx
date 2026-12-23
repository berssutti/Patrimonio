import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  Bot,
  Check,
  LoaderCircle,
  Sparkles,
  Tags,
  X,
} from "lucide-react";
import { Badge, Modal, Money, formatDate } from "../ui";
import { Alert, useSnackbar } from "../components/Snackbar";
import "./category-suggestions.css";

type CallFn = (cmd: string, args?: Record<string, unknown>) => Promise<any>;

type Suggestion = {
  transactionId: string;
  description: string;
  date?: string;
  kind?: string;
  amountCents?: number;
  categoryId: string;
  categoryName: string;
  source: "rule" | "history" | "merchant" | "ai";
  confidence?: number;
  merchantId?: string;
  merchantName?: string;
  matchedAlias?: string;
};

const SOURCE_LABEL: Record<string, string> = {
  rule: "Regra",
  history: "Histórico",
  merchant: "Estabelecimento",
  ai: "IA",
};

function sourceTone(source: string): "positive" | "info" | "lime" | "neutral" {
  if (source === "rule") return "positive";
  if (source === "history") return "info";
  if (source === "merchant") return "lime";
  if (source === "ai") return "lime";
  return "neutral";
}

function percent(value: unknown): string {
  if (typeof value !== "number" || !Number.isFinite(value)) return "";
  return `${Math.round(value * 100)}%`;
}

export default function CategorySuggestions({
  state,
  execute,
  call,
}: {
  state: any;
  execute: (action: any) => Promise<void>;
  call: CallFn;
}) {
  const transactions: any[] = state.transactions || [];
  const uncategorizedCount = useMemo(
    () =>
      transactions.filter(
        (tx) =>
          (tx.kind === "expense" || tx.kind === "income") &&
          !["cancelled", "planned"].includes(tx.status || "realized") &&
          !String(tx.categoryId || "").trim(),
      ).length,
    [transactions],
  );

  const [deterministic, setDeterministic] = useState<Suggestion[]>([]);
  const [aiSuggestions, setAiSuggestions] = useState<Suggestion[]>([]);
  const [unmatchedCount, setUnmatchedCount] = useState(0);
  const [loaded, setLoaded] = useState(false);
  const [loading, setLoading] = useState(false);
  const [aiBusy, setAiBusy] = useState(false);
  const [busyId, setBusyId] = useState("");
  const [error, setError] = useState("");
  const [approval, setApproval] = useState<any>(null);
  const snackbar = useSnackbar();
  const [ignored, setIgnored] = useState<Set<string>>(() => new Set());
  const [rememberingId, setRememberingId] = useState("");
  const [rememberName, setRememberName] = useState("");
  const [rememberBusy, setRememberBusy] = useState(false);
  const [remembered, setRemembered] = useState<Set<string>>(() => new Set());

  const loadDeterministic = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const result = await call("ai_category_suggestions");
      setDeterministic(
        Array.isArray(result?.suggestions) ? result.suggestions : [],
      );
      setUnmatchedCount(Number(result?.unmatchedCount) || 0);
      setLoaded(true);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, [call]);

  useEffect(() => {
    if (uncategorizedCount > 0) void loadDeterministic();
    // Recarrega quando a quantidade de lançamentos sem categoria muda após
    // uma confirmação do usuário.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [uncategorizedCount]);

  const visible = useMemo(() => {
    const byTransaction = new Map<string, Suggestion>();
    for (const item of deterministic) byTransaction.set(item.transactionId, item);
    for (const item of aiSuggestions) byTransaction.set(item.transactionId, item);
    return [...byTransaction.values()].filter((s) => !ignored.has(s.transactionId));
  }, [deterministic, aiSuggestions, ignored]);

  const shownUnmatched = Math.max(
    0,
    unmatchedCount - aiSuggestions.length,
  );

  async function applyOne(suggestion: Suggestion) {
    const category = (state.categories || []).find(
      (item: any) => item.id === suggestion.categoryId,
    );
    if (!category) {
      setError("A categoria sugerida não existe mais. Recalcule as sugestões.");
      setIgnored((current) => new Set(current).add(suggestion.transactionId));
      return;
    }
    if (category.kind && suggestion.kind && category.kind !== suggestion.kind) {
      setError("A categoria sugerida não é compatível com o tipo do lançamento.");
      return;
    }
    const tx = transactions.find((item) => item.id === suggestion.transactionId);
    if (!tx) {
      setIgnored((current) => new Set(current).add(suggestion.transactionId));
      setError("O lançamento não existe mais no espaço.");
      return;
    }
    if (tx.categoryId) {
      // Já classificado por outra ação: apenas retira a sugestão obsoleta.
      setIgnored((current) => new Set(current).add(suggestion.transactionId));
      return;
    }
    setBusyId(suggestion.transactionId);
    setError("");
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "transactions",
        item: { ...tx, categoryId: suggestion.categoryId },
      });
      setAiSuggestions((current) =>
        current.filter((item) => item.transactionId !== suggestion.transactionId),
      );
      setDeterministic((current) =>
        current.filter((item) => item.transactionId !== suggestion.transactionId),
      );
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Categoria aplicada ao lançamento.", {
          key: "imports.categorySuggestions.apply",
        });
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusyId("");
    }
  }

  function startRemember(suggestion: Suggestion) {
    setError("");
    setRememberingId(suggestion.transactionId);
    setRememberName(suggestion.description || "");
  }

  async function saveRemember(suggestion: Suggestion) {
    const name = rememberName.trim();
    if (!name) return;
    const category = (state.categories || []).find(
      (item: any) => item.id === suggestion.categoryId,
    );
    const kind = suggestion.kind || category?.kind || "expense";
    setRememberBusy(true);
    setError("");
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "merchants",
        item: {
          name,
          aliases: [name],
          categoryId: suggestion.categoryId,
          kind,
        },
      });
      setRemembered((current) =>
        new Set(current).add(suggestion.transactionId),
      );
      setRememberingId("");
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success(
          "Estabelecimento lembrado para sugestões futuras. Nenhum lançamento foi alterado por esse registro.",
          { key: "imports.categorySuggestions.merchant.remember" },
        );
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setRememberBusy(false);
    }
  }

  async function runAi() {
    setAiBusy(true);
    setError("");
    const token = snackbar.getSessionToken();
    try {
      const result = await call("ai_categorize_with_ai", { limit: 10 });
      if (result?.status === "approval_required" && result?.approval) {
        setApproval(result.approval);
      } else if (result?.status === "completed") {
        finishAi(result, token);
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setAiBusy(false);
    }
  }

  function finishAi(result: any, token: number) {
    const items: Suggestion[] = Array.isArray(result?.suggestions)
      ? result.suggestions
      : [];
    setAiSuggestions((current) => {
      const merged = new Map(current.map((item) => [item.transactionId, item]));
      for (const item of items) merged.set(item.transactionId, item);
      return [...merged.values()];
    });
    if (snackbar.isSessionCurrent(token)) {
      snackbar.info(
        items.length
          ? `${items.length} sugestão(ões) da IA aguardam sua confirmação.`
          : "A IA não encontrou categorias seguras para os lançamentos restantes.",
        { key: "imports.categorySuggestions.ai" },
      );
    }
  }

  async function approve() {
    if (!approval) return;
    setAiBusy(true);
    setError("");
    const token = snackbar.getSessionToken();
    try {
      const result = await call("ai_categorize_approve", {
        approvalId: approval.id,
      });
      setApproval(null);
      if (result?.status === "completed") finishAi(result, token);
    } catch (e) {
      setApproval(null);
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setAiBusy(false);
    }
  }

  async function cancelApproval() {
    if (!approval) return;
    const token = snackbar.getSessionToken();
    try {
      await call("ai_categorize_cancel", { approvalId: approval.id });
    } catch {
      /* aprovação expirada ou já consumida */
    }
    setApproval(null);
    if (snackbar.isSessionCurrent(token)) {
      snackbar.info("Envio para categorização cancelado.", {
        key: "imports.categorySuggestions.ai.cancel",
      });
    }
  }

  if (uncategorizedCount === 0 && visible.length === 0) return null;

  return (
    <section
      className="card cat-suggest"
      aria-labelledby="cat-suggest-title"
    >
      <div className="panel-head cat-suggest-head">
        <div>
          <h2 id="cat-suggest-title">
            <Sparkles size={18} aria-hidden="true" /> Sugestões de categorização
          </h2>
          <p className="subtitle">
            Regras, histórico e estabelecimentos conhecidos vêm primeiro. A
            IA só analisa o que sobrar, e nenhuma categoria é aplicada sem
            sua confirmação.
          </p>
        </div>
        <div className="cat-suggest-actions">
          <button
            type="button"
            className="button secondary"
            onClick={() => void loadDeterministic()}
            disabled={loading || aiBusy}
          >
            {loading ? (
              <LoaderCircle className="icon-spin" size={16} aria-hidden="true" />
            ) : (
              <Tags size={16} aria-hidden="true" />
            )}
            Recalcular
          </button>
          <button
            type="button"
            className="button secondary"
            onClick={() => void runAi()}
            disabled={aiBusy || loading || shownUnmatched === 0 || !loaded}
            title={
              shownUnmatched === 0
                ? "Não há lançamentos sem sugestão determinística."
                : "Analisa os lançamentos restantes com o provedor configurado."
            }
          >
            {aiBusy ? (
              <LoaderCircle className="icon-spin" size={16} aria-hidden="true" />
            ) : (
              <Bot size={16} aria-hidden="true" />
            )}
            Classificar restantes com IA ({shownUnmatched})
          </button>
        </div>
      </div>

      {error && <Alert variant="error" message={error} />}

      {visible.length === 0 ? (
        <p className="muted cat-suggest-empty">
          {loading
            ? "Procurando padrões nos lançamentos sem categoria..."
            : shownUnmatched > 0
              ? "Nenhuma regra ou histórico semelhante foi encontrado. Você pode classificar os restantes com IA ou manualmente."
              : "Nenhuma sugestão pendente."}
        </p>
      ) : (
        <div className="cat-suggest-table-wrap">
          <table className="cat-suggest-table">
            <thead>
              <tr>
                <th scope="col">Lançamento</th>
                <th scope="col">Sugestão</th>
                <th scope="col">Origem</th>
                <th scope="col" className="num">Valor</th>
                <th scope="col" className="num">Ação</th>
              </tr>
            </thead>
            <tbody>
              {visible.map((suggestion) => {
                const busy = busyId === suggestion.transactionId;
                return (
                  <React.Fragment key={suggestion.transactionId}>
                  <tr>
                    <td>
                      <span className="cell-primary">
                        {suggestion.description || "Sem descrição"}
                      </span>
                      {suggestion.date && (
                        <span className="cat-suggest-date">
                          {formatDate(suggestion.date)}
                        </span>
                      )}
                      {suggestion.source === "merchant" &&
                        suggestion.merchantName && (
                          <span className="cat-suggest-date">
                            Estabelecimento: {suggestion.merchantName}
                          </span>
                        )}
                    </td>
                    <td>
                      <strong>{suggestion.categoryName}</strong>
                    </td>
                    <td>
                      <Badge tone={sourceTone(suggestion.source)}>
                        {SOURCE_LABEL[suggestion.source] || suggestion.source}
                        {suggestion.source !== "rule" &&
                        typeof suggestion.confidence === "number"
                          ? ` · ${percent(suggestion.confidence)}`
                          : ""}
                      </Badge>
                    </td>
                    <td className="num">
                      {typeof suggestion.amountCents === "number" ? (
                        <Money value={suggestion.amountCents} sign />
                      ) : (
                        "—"
                      )}
                    </td>
                    <td className="num">
                      <span className="cat-suggest-row-actions">
                        <button
                          type="button"
                          className="button"
                          disabled={busy || busyId !== ""}
                          onClick={() => void applyOne(suggestion)}
                          title="Aplicar categoria ao lançamento"
                        >
                          {busy ? (
                            <LoaderCircle
                              className="icon-spin"
                              size={14}
                              aria-hidden="true"
                            />
                          ) : (
                            <Check size={14} aria-hidden="true" />
                          )}
                          Aplicar
                        </button>
                        {suggestion.source !== "merchant" &&
                          !remembered.has(suggestion.transactionId) && (
                            <button
                              type="button"
                              className="button secondary"
                              disabled={busy || rememberBusy}
                              title="Lembrar este estabelecimento com a categoria sugerida para sugestões futuras"
                              onClick={() => startRemember(suggestion)}
                            >
                              Lembrar estabelecimento
                            </button>
                          )}
                        <button
                          type="button"
                          className="icon-button"
                          aria-label={`Ignorar sugestão para ${suggestion.description}`}
                          title="Ignorar sugestão"
                          disabled={busy}
                          onClick={() =>
                            setIgnored((current) =>
                              new Set(current).add(suggestion.transactionId),
                            )
                          }
                        >
                          <X size={15} aria-hidden="true" />
                        </button>
                      </span>
                    </td>
                  </tr>
                  {rememberingId === suggestion.transactionId && (
                    <tr key={`${suggestion.transactionId}-remember`}>
                      <td colSpan={5}>
                        <span className="cat-suggest-row-actions">
                          <label className="field">
                            <span>Nome do estabelecimento</span>
                            <input
                              aria-label="Nome do estabelecimento"
                              value={rememberName}
                              onChange={(e) => setRememberName(e.target.value)}
                            />
                          </label>
                          <button
                            type="button"
                            className="button"
                            disabled={!rememberName.trim() || rememberBusy}
                            onClick={() => void saveRemember(suggestion)}
                          >
                            Salvar estabelecimento
                          </button>
                          <button
                            type="button"
                            className="button secondary"
                            disabled={rememberBusy}
                            onClick={() => setRememberingId("")}
                          >
                            Cancelar
                          </button>
                        </span>
                      </td>
                    </tr>
                  )}
                  </React.Fragment>
                );
              })}
            </tbody>
          </table>
        </div>
      )}

      <p className="cat-suggest-foot">
        Aplicar uma sugestão registra a categoria na transação e na auditoria
        do espaço. O aprendizado usa regras e histórico confirmado; não treina
        modelos.
      </p>

      {approval && (
        <Modal title="Aprovar envio para categorização" onClose={() => void cancelApproval()}>
          <p className="subtitle" style={{ marginTop: 0 }}>
            O provedor <strong>{approval.provider}</strong> em{" "}
            <strong>{approval.host}</strong> receberá as descrições abaixo
            usando o modelo <strong>{approval.model}</strong> no modo{" "}
            <strong>{approval.privacyMode}</strong>. Nada será alterado sem sua
            confirmação posterior.
          </p>
          <pre className="cat-suggest-preview" aria-label="Conteúdo exato a enviar">
            {approval.preview}
          </pre>
          <div className="modal-actions">
            <button
              type="button"
              className="button secondary"
              onClick={() => void cancelApproval()}
              disabled={aiBusy}
            >
              Cancelar envio
            </button>
            <button
              type="button"
              className="button"
              onClick={() => void approve()}
              disabled={aiBusy}
            >
              {aiBusy ? (
                <LoaderCircle className="icon-spin" size={16} aria-hidden="true" />
              ) : (
                <Check size={16} aria-hidden="true" />
              )}
              Aprovar envio
            </button>
          </div>
        </Modal>
      )}
    </section>
  );
}
