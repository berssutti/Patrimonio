import React, { useState } from "react";
import { Store, Trash2 } from "lucide-react";
import { Badge } from "../ui";
import { Alert, useSnackbar } from "../components/Snackbar";
import "./imports.css";

/**
 * Estabelecimentos conhecidos (Fase 2): nome + apelidos associados a uma
 * categoria. São apenas sugestões — nada é aplicado automaticamente aos
 * lançamentos sem confirmação. A validação (categoria existente, tipo
 * compatível, apelidos duplicados) é refeita no backend.
 */
export default function Merchants({
  state,
  execute,
}: {
  state: any;
  execute: (action: any) => Promise<void>;
}) {
  const merchants: any[] = state.merchants || [];
  const categories: any[] = state.categories || [];
  const [name, setName] = useState("");
  const [aliases, setAliases] = useState("");
  const [categoryId, setCategoryId] = useState("");
  const [kind, setKind] = useState<"expense" | "income">("expense");
  const [editingId, setEditingId] = useState("");
  const [error, setError] = useState("");
  const snackbar = useSnackbar();

  function categoryName(id: string) {
    return categories.find((c) => c.id === id)?.name || id || "—";
  }

  function resetForm() {
    setName("");
    setAliases("");
    setCategoryId("");
    setKind("expense");
    setEditingId("");
    setError("");
  }

  async function save(e: React.FormEvent) {
    e.preventDefault();
    const aliasList = aliases
      .split(/[,\n]/)
      .map((alias) => alias.trim())
      .filter(Boolean);
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "merchants",
        item: {
          ...(editingId ? { id: editingId } : {}),
          name: name.trim(),
          aliases: aliasList,
          categoryId,
          kind,
        },
      });
      resetForm();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Estabelecimento salvo.", {
          key: "imports.merchants.save",
        });
      }
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }

  function startEdit(merchant: any) {
    setEditingId(merchant.id);
    setName(merchant.name || "");
    setAliases((merchant.aliases || []).join(", "));
    setCategoryId(merchant.categoryId || "");
    setKind(merchant.kind === "income" ? "income" : "expense");
    setError("");
  }

  async function remove(merchant: any) {
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "delete",
        collection: "merchants",
        id: merchant.id,
      });
      if (editingId === merchant.id) resetForm();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Estabelecimento removido.", {
          key: "imports.merchants.remove",
        });
      }
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }

  return (
    <section
      className="card imports-enter"
      style={{ animationDelay: "65ms" }}
      aria-label="Estabelecimentos conhecidos"
    >
      <div className="panel-head">
        <div>
          <h2>Estabelecimentos conhecidos</h2>
          <p className="subtitle">
            Lembre estabelecimentos para sugerir a categoria em lançamentos
            futuros. As sugestões aparecem depois das regras e do histórico
            e só são aplicadas com a sua confirmação.
          </p>
        </div>
        <span className="metric-icon" aria-hidden="true">
          <Store size={17} />
        </span>
      </div>
      {error && <Alert variant="error" message={error} />}
      <form onSubmit={save}>
        <div className="form-grid form-grid--three">
          <label className="field">
            <span>Nome do estabelecimento</span>
            <input
              aria-label="Nome do estabelecimento"
              placeholder="Nome do estabelecimento"
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
          </label>
          <label className="field">
            <span>Apelidos (separados por vírgula)</span>
            <input
              aria-label="Apelidos do estabelecimento"
              placeholder="Apelidos do estabelecimento"
              value={aliases}
              onChange={(e) => setAliases(e.target.value)}
            />
          </label>
          <label className="field">
            <span>Categoria</span>
            <select
              aria-label="Categoria do estabelecimento"
              value={categoryId}
              onChange={(e) => setCategoryId(e.target.value)}
            >
              <option value="">Selecione uma categoria</option>
              {categories.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                </option>
              ))}
            </select>
          </label>
          <label className="field">
            <span>Tipo</span>
            <select
              aria-label="Tipo do estabelecimento"
              value={kind}
              onChange={(e) => setKind(e.target.value as "expense" | "income")}
            >
              <option value="expense">Despesa</option>
              <option value="income">Receita</option>
            </select>
          </label>
          <div className="field">
            <span aria-hidden="true">&nbsp;</span>
            <button
              type="submit"
              className="button secondary"
              disabled={!name.trim() || !categoryId}
            >
              {editingId ? "Salvar estabelecimento" : "Adicionar estabelecimento"}
            </button>
            {editingId && (
              <button
                type="button"
                className="button secondary"
                onClick={resetForm}
              >
                Cancelar edição
              </button>
            )}
          </div>
        </div>
      </form>
      {merchants.length > 0 ? (
        <ul className="imports-rules">
          {merchants.map((merchant) => (
            <li key={merchant.id} className="imports-rule">
              <span className="imports-rule-pattern">{merchant.name}</span>
              <span aria-hidden="true">→</span>
              <Badge tone="info">{categoryName(merchant.categoryId)}</Badge>
              <span className="muted">
                {merchant.kind === "income" ? "Receita" : "Despesa"}
              </span>
              <span className="muted">
                {(merchant.aliases || []).join(", ")}
              </span>
              <button
                type="button"
                className="button secondary small"
                aria-label={`Editar estabelecimento ${merchant.name}`}
                onClick={() => startEdit(merchant)}
              >
                Editar
              </button>
              <button
                type="button"
                className="icon-button danger"
                aria-label={`Remover estabelecimento ${merchant.name}`}
                title="Remover"
                onClick={() => void remove(merchant)}
              >
                <Trash2 size={15} aria-hidden="true" /> Remover
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="muted">
          Nenhum estabelecimento lembrado. Adicione um nome (ou use “Lembrar
          estabelecimento” nas sugestões de categorização) para recebê-lo
          como sugestão.
        </p>
      )}
    </section>
  );
}
