import React, { useState } from "react";
import { Tag as TagIcon, Trash2 } from "lucide-react";
import { Badge } from "../ui";
import { Alert, useSnackbar } from "../components/Snackbar";
import "../imports/imports.css";

/**
 * Gerenciamento de tags (Fase 3.4): nome único (1–40 caracteres, sem repetir
 * ignorando caixa/espaços) e cor opcional #RRGGBB, validados também no
 * backend. Excluir tag em uso em lançamentos é recusado pelo backend com
 * mensagem clara — remova a tag dos lançamentos antes.
 */
export default function Tags({
  state,
  execute,
}: {
  state: any;
  execute: (action: any) => Promise<void>;
}) {
  const snackbar = useSnackbar();
  const tags: any[] = state.tags || [];
  const readOnly = Boolean(state.privacy?.readOnly);
  const [name, setName] = useState("");
  const [color, setColor] = useState("");
  const [editingId, setEditingId] = useState("");
  const [error, setError] = useState("");

  const usage = (tagId: string) =>
    (state.transactions || []).filter((t: any) =>
      (t.tagIds || []).includes(tagId),
    ).length;

  function resetForm() {
    setName("");
    setColor("");
    setEditingId("");
    setError("");
  }

  async function save(e: React.FormEvent) {
    e.preventDefault();
    setError("");
    const key = editingId ? `tags.update:${editingId}` : "tags.create";
    if (!name.trim()) {
      setError("Informe o nome da tag.");
      return;
    }
    if (name.trim().length > 40) {
      setError("O nome da tag deve ter no máximo 40 caracteres.");
      return;
    }
    if (color.trim() && !/^#[0-9a-fA-F]{6}$/.test(color.trim())) {
      setError("Cor da tag inválida: use o formato #RRGGBB.");
      return;
    }
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "tags",
        item: {
          ...(editingId ? { id: editingId } : {}),
          name: name.trim(),
          ...(color.trim() ? { color: color.trim() } : { color: null }),
        },
      });
      resetForm();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success(editingId ? "Tag atualizada." : "Tag criada.", {
          key,
        });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(
          caught instanceof Error ? caught.message : String(caught),
          { key },
        );
      }
    }
  }

  function startEdit(tag: any) {
    setEditingId(tag.id);
    setName(tag.name || "");
    setColor(tag.color || "");
    setError("");
  }

  async function remove(tag: any) {
    const key = `tags.delete:${tag.id}`;
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "delete",
        collection: "tags",
        id: tag.id,
      });
      if (editingId === tag.id) resetForm();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Tag removida.", { key });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(
          caught instanceof Error ? caught.message : String(caught),
          { key },
        );
      }
    }
  }

  return (
    <section className="card" aria-label="Tags">
      <div className="panel-head">
        <div>
          <h2>Tags</h2>
          <p className="subtitle">
            Rótulos para marcar lançamentos e filtrá-los em Transações e
            Relatórios. Tag em uso não pode ser excluída: remova-a dos
            lançamentos antes.
          </p>
        </div>
        <span className="metric-icon" aria-hidden="true">
          <TagIcon size={17} />
        </span>
      </div>
      {error && (
        <Alert
          variant="error"
          message={error}
          onDismiss={() => setError("")}
          dismissLabel="Fechar erro"
        />
      )}
      {!readOnly && (
        <form onSubmit={save}>
          <div className="form-grid form-grid--three">
            <label className="field">
              <span>Nome da tag</span>
              <input
                aria-label="Nome da tag"
                placeholder="Ex.: Viagem"
                maxLength={40}
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
            </label>
            <label className="field">
              <span>Cor (opcional, #RRGGBB)</span>
              <input
                aria-label="Cor da tag"
                placeholder="#112233"
                value={color}
                onChange={(e) => setColor(e.target.value)}
              />
            </label>
            <div className="field">
              <span aria-hidden="true">&nbsp;</span>
              <button
                type="submit"
                className="button secondary"
                disabled={!name.trim()}
              >
                {editingId ? "Salvar tag" : "Adicionar tag"}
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
      )}
      {tags.length > 0 ? (
        <ul className="imports-rules">
          {tags.map((tag) => (
            <li key={tag.id} className="imports-rule">
              <span className="imports-rule-pattern">{tag.name}</span>
              {tag.color ? (
                <span
                  aria-hidden="true"
                  style={{
                    display: "inline-block",
                    width: 14,
                    height: 14,
                    borderRadius: 4,
                    backgroundColor: tag.color,
                    border: "1px solid var(--border)",
                  }}
                />
              ) : null}
              <Badge tone="info">{usage(tag.id)} lançamento(s)</Badge>
              {!readOnly && (
                <>
                  <button
                    type="button"
                    className="button secondary small"
                    aria-label={`Editar tag ${tag.name}`}
                    onClick={() => startEdit(tag)}
                  >
                    Editar
                  </button>
                  <button
                    type="button"
                    className="icon-button danger"
                    aria-label={`Remover tag ${tag.name}`}
                    title="Remover"
                    onClick={() => void remove(tag)}
                  >
                    <Trash2 size={15} aria-hidden="true" /> Remover
                  </button>
                </>
              )}
            </li>
          ))}
        </ul>
      ) : (
        <p className="muted">
          Nenhuma tag cadastrada. Crie uma tag e marque lançamentos com ela
          no formulário de transação.
        </p>
      )}
    </section>
  );
}
