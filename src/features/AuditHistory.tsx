import React, { useCallback, useEffect, useId, useRef, useState } from "react";
import { ChevronLeft, ChevronRight, Download, History, RefreshCw, Search } from "lucide-react";
import type { AuditEntry, AuditFilters, LedgerStatus } from "../contract";
import { Badge, EmptyState } from "../ui";
import { Alert, useSnackbar } from "../components/Snackbar";

/**
 * Tela "Auditoria" de Configurações (Fase 8A, item 8.2).
 *
 * Só é montada para perfis autorizados no shell (proprietário ou
 * `manageUsers`, como as demais configurações sensíveis), e o backend
 * volta a autorizar cada comando (`audit_list`, `audit_export_csv`,
 * `ledger_status`, `ledger_rebuild`) — perfil comum nunca lê a auditoria.
 * Leituras nunca alteram documento, livro ou auditoria; reconstruir o
 * livro é a única escrita desta tela e é auditada no backend.
 */

export type AuditCallFn = (
  command: string,
  args?: Record<string, unknown>,
) => Promise<any>;

export type AuditHistoryProps = {
  call: AuditCallFn;
  /** Perfis conhecidos (id → nome) para o filtro e a coluna Autor. */
  users?: { id: string; name?: string }[];
};

const PAGE_SIZE = 25;

function formatWhen(value: string | null): string {
  if (!value) return "—";
  return value.slice(0, 19).replace("T", " ");
}

function pretty(value: unknown): string {
  if (value === null || value === undefined) return "—";
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}

export function AuditHistory({ call, users = [] }: AuditHistoryProps) {
  const snackbar = useSnackbar();
  const uid = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [operation, setOperation] = useState("");
  const [collection, setCollection] = useState("");
  const [userId, setUserId] = useState("");
  const [text, setText] = useState("");
  const [items, setItems] = useState<AuditEntry[]>([]);
  const [total, setTotal] = useState(0);
  const [page, setPage] = useState(1);
  const [pages, setPages] = useState(0);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [expandedId, setExpandedId] = useState<number | null>(null);
  const [history, setHistory] = useState<AuditEntry[]>([]);
  const [ledger, setLedger] = useState<LedgerStatus | null>(null);
  const [rebuilding, setRebuilding] = useState(false);
  const requestSeq = useRef(0);

  const userLabel = useCallback(
    (id: string) =>
      id
        ? users.find((user) => user.id === id)?.name || id
        : "Legado/sem perfil",
    [users],
  );

  const buildFilters = useCallback(
    (targetPage: number): AuditFilters => {
      const filters: AuditFilters = { page: targetPage, pageSize: PAGE_SIZE };
      if (from) filters.from = from;
      if (to) filters.to = to;
      if (operation.trim()) filters.operation = operation.trim();
      if (collection.trim()) filters.collection = collection.trim();
      if (userId) filters.userId = userId;
      if (text.trim()) filters.text = text.trim();
      return filters;
    },
    [from, to, operation, collection, userId, text],
  );

  const load = useCallback(
    async (targetPage: number) => {
      const seq = ++requestSeq.current;
      const token = snackbar.getSessionToken();
      setLoading(true);
      setError("");
      try {
        const result: any = await call("audit_list", {
          filters: buildFilters(targetPage),
        });
        if (seq !== requestSeq.current) return;
        if (result && Array.isArray(result.items)) {
          setItems(result.items);
          setTotal(Number(result.total) || 0);
          setPages(Number(result.pages) || 0);
          setPage(Number(result.page) || targetPage);
        } else {
          setItems([]);
          setTotal(0);
          setPages(0);
          setPage(targetPage);
        }
      } catch (cause) {
        if (seq !== requestSeq.current || !snackbar.isSessionCurrent(token))
          return;
        setError(
          cause instanceof Error && cause.message
            ? cause.message
            : "Não foi possível carregar a auditoria.",
        );
        setItems([]);
        setTotal(0);
        setPages(0);
      } finally {
        if (seq === requestSeq.current) setLoading(false);
      }
    },
    [call, buildFilters, snackbar],
  );

  useEffect(() => {
    void load(1);
  }, [load]);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const result: any = await call("ledger_status");
        if (!cancelled && result && typeof result === "object") {
          setLedger(result as LedgerStatus);
        }
      } catch {
        // Status do livro é informativo: a auditoria continua utilizável.
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [call]);

  const toggleDetail = async (item: AuditEntry) => {
    if (expandedId === item.id) {
      setExpandedId(null);
      setHistory([]);
      return;
    }
    setExpandedId(item.id);
    setHistory([]);
    const entityId = item.entityId || item.record;
    if (!entityId) return;
    try {
      const filters: AuditFilters = { entityId, page: 1, pageSize: 10 };
      if (item.collection) filters.collection = item.collection;
      const result: any = await call("audit_list", { filters });
      if (result && Array.isArray(result.items)) {
        setHistory(result.items);
      }
    } catch {
      setHistory([]);
    }
  };

  const exportCsv = async () => {
    setError("");
    const token = snackbar.getSessionToken();
    try {
      const result: any = await call("audit_export_csv", {
        filters: buildFilters(1),
      });
      if (!snackbar.isSessionCurrent(token)) return;
      if (result === true) {
        snackbar.success("CSV de auditoria exportado.", {
          key: "audit.export",
        });
      } else if (result === false) {
        snackbar.info("Exportação de auditoria cancelada.", {
          key: "audit.export",
        });
      }
    } catch (cause) {
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.error(
        cause instanceof Error && cause.message
          ? cause.message
          : "Não foi possível exportar a auditoria.",
        { key: "audit.export" },
      );
    }
  };

  const rebuildLedger = async () => {
    setRebuilding(true);
    setError("");
    const token = snackbar.getSessionToken();
    try {
      const result: any = await call("ledger_rebuild");
      if (result && typeof result === "object") {
        setLedger(result as LedgerStatus);
      }
      if (snackbar.isSessionCurrent(token)) {
        if (result === false) {
          snackbar.info("Reconstrução do livro-razão cancelada.", {
            key: "audit.ledger.rebuild",
          });
        } else {
          snackbar.success(
            "Livro-razão reconstruído e conferido com o documento.",
            { key: "audit.ledger.rebuild" },
          );
        }
      }
      void load(page);
    } catch (cause) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(
          cause instanceof Error && cause.message
            ? cause.message
            : "Não foi possível reconstruir o livro-razão.",
          { key: "audit.ledger.rebuild" },
        );
      }
    } finally {
      setRebuilding(false);
    }
  };

  const totalPages = Math.max(pages, 1);

  return (
    <section className="card settings-card" aria-label="Auditoria">
      <div className="panel-head">
        <div>
          <h2>Auditoria</h2>
          <p className="subtitle">
            Histórico de alterações relevantes com autor, antes/depois e
            data. Visível somente para quem gerencia a família; exportar
            também exige essa permissão no backend.
          </p>
        </div>
      </div>

      <div className="audit-ledger" aria-live="polite">
        {ledger?.available ? (
          <>
            <Badge tone={ledger.ok ? "positive" : "negative"}>
              {ledger.ok ? "Livro-razão conferido" : "Livro-razão divergente"}
            </Badge>
            <span>
              {ledger.entries ?? 0} lançamentos contábeis ·{" "}
              {ledger.accountsMatched ?? 0}/{ledger.accountsChecked ?? 0}{" "}
              contas conferem com o documento em centavos.
            </span>
          </>
        ) : ledger?.restricted ? (
          <span>Estado do livro-razão restrito a administradores.</span>
        ) : (
          <span>Estado do livro-razão indisponível nesta sessão.</span>
        )}
        <button
          type="button"
          className="button secondary"
          onClick={() => void rebuildLedger()}
          disabled={rebuilding || loading}
        >
          <RefreshCw size={16} aria-hidden="true" />
          {rebuilding ? "Reconstruindo…" : "Reconstruir livro-razão"}
        </button>
      </div>

      <form
        className="audit-filters"
        onSubmit={(event) => {
          event.preventDefault();
          setExpandedId(null);
          setHistory([]);
          void load(1);
        }}
      >
        <label className="field" htmlFor={`${uid}-from`}>
          <span>De</span>
          <input
            id={`${uid}-from`}
            type="date"
            value={from}
            onChange={(event) => setFrom(event.target.value)}
          />
        </label>
        <label className="field" htmlFor={`${uid}-to`}>
          <span>Até</span>
          <input
            id={`${uid}-to`}
            type="date"
            value={to}
            onChange={(event) => setTo(event.target.value)}
          />
        </label>
        <label className="field" htmlFor={`${uid}-operation`}>
          <span>Operação</span>
          <input
            id={`${uid}-operation`}
            type="text"
            placeholder="put, delete, device_sync…"
            value={operation}
            onChange={(event) => setOperation(event.target.value)}
          />
        </label>
        <label className="field" htmlFor={`${uid}-collection`}>
          <span>Coleção</span>
          <input
            id={`${uid}-collection`}
            type="text"
            placeholder="accounts, transactions…"
            value={collection}
            onChange={(event) => setCollection(event.target.value)}
          />
        </label>
        <label className="field" htmlFor={`${uid}-user`}>
          <span>Usuário</span>
          <select
            id={`${uid}-user`}
            value={userId}
            onChange={(event) => setUserId(event.target.value)}
          >
            <option value="">Todos os usuários</option>
            {users.map((user) => (
              <option key={user.id} value={user.id}>
                {user.name || user.id}
              </option>
            ))}
          </select>
        </label>
        <label className="field" htmlFor={`${uid}-text`}>
          <span>Entidade/texto</span>
          <input
            id={`${uid}-text`}
            type="text"
            placeholder="Buscar na entidade ou no conteúdo…"
            value={text}
            onChange={(event) => setText(event.target.value)}
          />
        </label>
        <div className="audit-filter-actions">
          <button type="submit" className="button secondary" disabled={loading}>
            <Search size={16} aria-hidden="true" /> Buscar
          </button>
          <button
            type="button"
            className="button secondary"
            onClick={() => void exportCsv()}
            disabled={loading}
          >
            <Download size={16} aria-hidden="true" /> Exportar CSV
          </button>
        </div>
      </form>

      {error && (
        <Alert
          variant="error"
          message={error}
          action={{
            label: "Tentar novamente",
            onClick: () => void load(page),
          }}
          onDismiss={() => setError("")}
          dismissLabel="Fechar erro"
        />
      )}

      {loading ? (
        <p className="subtitle" aria-live="polite">
          Carregando auditoria…
        </p>
      ) : items.length === 0 ? (
        <EmptyState
          icon={<History size={20} aria-hidden="true" />}
          title="Nenhuma alteração encontrada"
        >
          Ajuste os filtros ou registre uma alteração para vê-la aqui.
        </EmptyState>
      ) : (
        <div className="table-wrap audit-table-wrap">
          <table className="audit-table">
            <caption className="audit-sr-only">
              Registros de auditoria encontrados ({total})
            </caption>
            <thead>
              <tr>
                <th scope="col">Data e hora</th>
                <th scope="col">Operação</th>
                <th scope="col">Coleção</th>
                <th scope="col">Entidade</th>
                <th scope="col">Autor</th>
                <th scope="col">
                  <span className="audit-sr-only">Detalhes</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {items.map((item) => {
                const expanded = expandedId === item.id;
                return (
                  <React.Fragment key={item.id}>
                    <tr>
                      <td>{formatWhen(item.createdAt)}</td>
                      <td>{item.operation}</td>
                      <td>{item.collection || "—"}</td>
                      <td>{item.entityId || item.record || "—"}</td>
                      <td>{userLabel(item.userId)}</td>
                      <td>
                        <button
                          type="button"
                          className="button secondary audit-detail-button"
                          aria-expanded={expanded}
                          aria-label={`Detalhes do registro ${item.id}`}
                          onClick={() => void toggleDetail(item)}
                        >
                          {expanded ? "Fechar" : "Ver antes/depois"}
                        </button>
                      </td>
                    </tr>
                    {expanded && (
                      <tr>
                        <td colSpan={6}>
                          <div className="audit-detail">
                            <div>
                              <h3>Antes</h3>
                              <pre className="audit-json">{pretty(item.before)}</pre>
                            </div>
                            <div>
                              <h3>Depois</h3>
                              <pre className="audit-json">{pretty(item.after)}</pre>
                            </div>
                          </div>
                          <h3 className="audit-history-title">
                            Histórico deste registro
                          </h3>
                          {history.length === 0 ? (
                            <p className="subtitle">
                              Sem outros registros para esta entidade.
                            </p>
                          ) : (
                            <ul className="audit-history">
                              {history.map((entry) => (
                                <li key={entry.id}>
                                  {formatWhen(entry.createdAt)} — {entry.operation}
                                  {" · "}
                                  {userLabel(entry.userId)}
                                </li>
                              ))}
                            </ul>
                          )}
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

      <nav className="audit-pagination" aria-label="Paginação da auditoria">
        <button
          type="button"
          className="button secondary"
          disabled={loading || page <= 1}
          onClick={() => void load(page - 1)}
        >
          <ChevronLeft size={16} aria-hidden="true" /> Anterior
        </button>
        <span aria-live="polite">
          Página {page} de {totalPages} · {total}{" "}
          {total === 1 ? "registro" : "registros"}
        </span>
        <button
          type="button"
          className="button secondary"
          disabled={loading || page >= totalPages}
          onClick={() => void load(page + 1)}
        >
          Próxima <ChevronRight size={16} aria-hidden="true" />
        </button>
      </nav>
    </section>
  );
}

export default AuditHistory;
