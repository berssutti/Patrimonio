import { useCallback, useEffect, useState } from "react";
import { RotateCcw, Trash2 } from "lucide-react";
import { formatDate, formatMoney } from "../ui";
import { Alert, useSnackbar } from "../components/Snackbar";

/**
 * Lixeira de movimentações (release 0.12.0 — plano 1.0).
 *
 * Lista exclusões de `transactions` que ainda não existem no documento e
 * restaura pelo fluxo normal do domínio (autorização, validação, livro-razão
 * e auditoria no backend). Restrita a administradores, como a auditoria.
 */

export type TrashCallFn = (
  command: string,
  args?: Record<string, unknown>,
) => Promise<any>;

type Props = {
  call: TrashCallFn;
  canManage: boolean;
  onRestored?: (snapshot: Record<string, any>) => void;
};

const KIND_LABEL: Record<string, string> = {
  income: "Receita",
  expense: "Despesa",
  refund: "Estorno",
  transfer: "Transferência",
};

function errorMessage(cause: unknown): string {
  return cause instanceof Error && cause.message
    ? cause.message
    : typeof cause === "string" && cause
      ? cause
      : "Não foi possível acessar a lixeira.";
}

export function TrashBin({ call, canManage, onRestored }: Props) {
  const snackbar = useSnackbar();
  const [items, setItems] = useState<any[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [restoringId, setRestoringId] = useState<number | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError("");
    const token = snackbar.getSessionToken();
    try {
      const result = await call("trash_list");
      if (!snackbar.isSessionCurrent(token)) return;
      setItems(Array.isArray(result?.items) ? result.items : []);
    } catch (cause) {
      if (!snackbar.isSessionCurrent(token)) return;
      const message = errorMessage(cause);
      if (!/comando inesperado/i.test(message)) setError(message);
      setItems([]);
    } finally {
      setLoading(false);
    }
  }, [call, snackbar]);

  useEffect(() => {
    if (!canManage) return;
    void load();
  }, [canManage, load]);

  async function restore(entry: any) {
    setRestoringId(Number(entry.auditId));
    setError("");
    const token = snackbar.getSessionToken();
    const key = `trash.restore:${Number(entry.auditId)}`;
    try {
      const snapshot = await call("trash_restore", {
        auditId: Number(entry.auditId),
      });
      if (snapshot && typeof snapshot === "object") onRestored?.(snapshot);
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Movimentação restaurada.", { key });
      }
      await load();
    } catch (cause) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(cause), { key });
      }
    } finally {
      setRestoringId(null);
    }
  }

  if (!canManage) return null;

  return (
    <section className="card settings-card trash-card">
      <div className="panel-head">
        <div>
          <h2>Lixeira de movimentações</h2>
          <p className="subtitle">
            Recupere movimentações excluídas recentemente. A restauração passa
            pelas mesmas validações e permissões de uma inclusão normal e fica
            registrada na auditoria.
          </p>
        </div>
      </div>

      {error && (
        <Alert
          variant="error"
          message={error}
          action={{ label: "Tentar novamente", onClick: () => void load() }}
          onDismiss={() => setError("")}
          dismissLabel="Fechar erro"
        />
      )}

      {loading && !items.length ? (
        <p className="subtitle">Carregando…</p>
      ) : items.length === 0 ? (
        <p className="subtitle trash-empty">
          <Trash2 size={15} aria-hidden="true" /> Nenhuma movimentação excluída
          para restaurar.
        </p>
      ) : (
        <div className="table-wrap">
          <table className="table">
            <thead>
              <tr>
                <th>Data</th>
                <th>Descrição</th>
                <th>Conta</th>
                <th className="num">Valor</th>
                <th>Excluída em</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {items.map((entry) => {
                const amount = Number(entry.amount || 0);
                const signed =
                  entry.kind === "income" || entry.kind === "refund"
                    ? amount
                    : -amount;
                return (
                  <tr key={`${entry.auditId}-${entry.transactionId}`}>
                    <td>{formatDate(entry.date)}</td>
                    <td>
                      {entry.description || "Sem descrição"}
                      <span className="cell-sub">
                        {" "}
                        {KIND_LABEL[entry.kind] || entry.kind}
                      </span>
                    </td>
                    <td>{entry.accountName || entry.accountId || "—"}</td>
                    <td className="num">
                      {formatMoney(signed, entry.currency || "BRL")}
                    </td>
                    <td>{String(entry.deletedAt || "").slice(0, 19).replace("T", " ")}</td>
                    <td>
                      <button
                        type="button"
                        className="button secondary small"
                        disabled={restoringId === Number(entry.auditId)}
                        onClick={() => void restore(entry)}
                      >
                        <RotateCcw size={14} aria-hidden="true" />{" "}
                        {restoringId === Number(entry.auditId)
                          ? "Restaurando..."
                          : "Restaurar"}
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}
