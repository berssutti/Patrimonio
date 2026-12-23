import { useState } from "react";
import {
  Check,
  FileText,
  FileUp,
  History,
  Tags,
  Trash2,
} from "lucide-react";
import {
  Badge,
  EmptyState,
  Money,
  TableWrap,
  cx,
  formatDate,
  useConfirm,
} from "../ui";
import { Alert, useSnackbar } from "../components/Snackbar";
import {
  buildPreviewRows,
  bytesToBase64,
  csv,
  ofx,
  PreviewLineError,
  Row,
  decodeStatement,
  findDuplicates,
  validateImportFile,
} from "./parser";
import "./imports.css";
import Reconciliation from "./Reconciliation";
import CategorySuggestions from "./CategorySuggestions";
import Merchants from "./Merchants";
type Rule = { pattern: string; categoryId: string };
export default function Imports({
  state,
  execute,
  call,
}: {
  state: any;
  execute: (action: any) => Promise<void>;
  call?: (cmd: string, args?: Record<string, unknown>) => Promise<any>;
}) {
  const [table, setTable] = useState<string[][]>([]),
    [rows, setRows] = useState<Row[]>([]),
    [account, setAccount] = useState(""),
    [mapping, setMapping] = useState<[number, number, number]>([0, 1, 2]),
    [error, setError] = useState(""),
    [selected, setSelected] = useState<Record<number, boolean>>({}),
    [pattern, setPattern] = useState(""),
    [category, setCategory] = useState(""),
    [fileName, setFileName] = useState(""),
    [lineErrors, setLineErrors] = useState<PreviewLineError[]>([]),
    [sheetNames, setSheetNames] = useState<string[]>([]),
    [sheetName, setSheetName] = useState(""),
    [xlsxBase64, setXlsxBase64] = useState(""),
    [busy, setBusy] = useState(false);
  const { confirm, confirmDialog } = useConfirm();
  const snackbar = useSnackbar();
  const accounts = state.accounts || [],
    transactions = state.transactions || [],
    rules: Rule[] = state.importRules || [];
  async function loadXlsxSheet(base64: string, name: string, sheet: string) {
    if (!call) throw Error("A leitura de XLSX exige o aplicativo desktop.");
    const parsed = await call("import_parse_xlsx", {
      dataBase64: base64,
      fileName: name,
      sheetName: sheet,
    });
    const parsedRows: string[][] = Array.isArray(parsed?.rows) ? parsed.rows : [];
    if (!parsedRows.length)
      throw Error(`Nenhuma linha encontrada na planilha ${sheet}.`);
    setSheetName(typeof parsed?.sheetName === "string" ? parsed.sheetName : sheet);
    setTable(parsedRows);
    setRows([]);
    setLineErrors([]);
  }
  async function load(file: File) {
    try {
      setRows([]);
      setTable([]);
      setSelected({});
      setLineErrors([]);
      setSheetNames([]);
      setSheetName("");
      setXlsxBase64("");
      setMapping([0, 1, 2]);
      setError("");
      setFileName(file.name);
      // Fase 8.4: extensão/tamanho validados antes de ler qualquer
      // conteúdo — formato desconhecido, vazio ou acima de 20 MiB é
      // recusado sem tocar o cofre (vale para OFX, CSV e XLSX).
      const kind = validateImportFile(file.name, file.size);
      if (kind === "xlsx") {
        if (!call) throw Error("A leitura de XLSX exige o aplicativo desktop.");
        const base64 = bytesToBase64(new Uint8Array(await file.arrayBuffer()));
        const listed = await call("import_xlsx_sheets", {
          dataBase64: base64,
          fileName: file.name,
        });
        const sheets: string[] = Array.isArray(listed?.sheets) ? listed.sheets : [];
        if (!sheets.length)
          throw Error("Nenhuma planilha encontrada no arquivo .xlsx.");
        setXlsxBase64(base64);
        setSheetNames(sheets);
        await loadXlsxSheet(base64, file.name, sheets[0]);
        return;
      }
      const text = decodeStatement(await file.arrayBuffer());
      if (kind === "ofx") {
        const parsed = ofx(text);
        if (!parsed.length) throw Error("Nenhuma movimentação encontrada");
        setRows(parsed);
        setTable([]);
      } else {
        setTable(csv(text));
        setRows([]);
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }
  function preview() {
    setSelected({});
    const built = buildPreviewRows(table, mapping);
    setRows(built.rows);
    setLineErrors(built.errors);
    setError("");
  }
  const originalTransactions = (state.reconciliations || []).flatMap((r: any) =>
    [r.source, r.target].filter(Boolean),
  );
  const duplicates = findDuplicates(
    rows,
    [...transactions, ...originalTransactions],
    account,
  );
  const newCount = duplicates.filter((d) => !d).length;
  const possibleCount = duplicates.filter((d) => d === "possible").length;
  const idCount = duplicates.filter((d) => d === "id").length;
  const importableCount = rows.filter(
    (_row, i) =>
      !duplicates[i] || (duplicates[i] === "possible" && selected[i]),
  ).length;
  const accountCurrency =
    accounts.find((a: any) => a.id === account)?.currency || "BRL";
  const stepState = [
    account && (table.length > 0 || rows.length > 0)
      ? "done"
      : account || table.length > 0 || rows.length > 0
        ? "active"
        : "active",
    rows.length > 0 ? "done" : table.length > 0 ? "active" : "",
    rows.length > 0 ? "active" : "",
  ] as const;
  const commitDisabledReason = !account
    ? "Selecione uma conta para importar."
    : importableCount === 0
      ? "Nenhuma movimentação nova para importar."
      : "";
  async function commit() {
    setBusy(true);
    const token = snackbar.getSessionToken();
    let count = 0;
    try {
      const items = rows
        .map((r, i) => ({ r, i }))
        .filter(
          ({ i }) =>
            !duplicates[i] || (duplicates[i] === "possible" && selected[i]),
        )
        .map(({ r, i }) => ({
          allowDuplicate: !!selected[i],
          date: r.date,
          description: r.description,
          amount: Math.abs(r.amount),
          kind: r.amount < 0 ? "expense" : "income",
          externalId: r.externalId || null,
          categoryId:
            rules.find((rule) =>
              r.description
                .toLocaleLowerCase()
                .includes(rule.pattern.toLocaleLowerCase()),
            )?.categoryId || null,
        }));
      if (!items.length) throw Error("Nenhuma movimentação nova para importar");
      count = items.length;
      await execute({ type: "import_batch", accountId: account, rows: items });
      setRows([]);
      setSelected({});
      setError("");
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success(`${count} movimentação(ões) importada(s).`, {
          key: "imports.batch.import",
        });
      }
    } catch (e) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(String(e), { key: "imports.batch.import" });
      }
    } finally {
      setBusy(false);
    }
  }
  async function undo(id: string) {
    const ok = await confirm({
      title: "Desfazer lote?",
      message: "Desfazer este lote e remover suas movimentações?",
      confirmLabel: "Desfazer lote",
      tone: "danger",
    });
    if (!ok) {
      snackbar.info("Desfazer lote cancelado.", {
        key: "imports.batch.undo",
      });
      return;
    }
    setBusy(true);
    const token = snackbar.getSessionToken();
    try {
      await execute({ type: "undo_import", batchId: id });
      setError("");
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Lote desfeito.", { key: "imports.batch.undo" });
      }
    } catch (e) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(String(e), { key: "imports.batch.undo" });
      }
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="imports-stack">
      <section className="card imports-enter" style={{ animationDelay: "0ms" }}>
        <div className="panel-head">
          <div>
            <h2>Importar extrato</h2>
            <p className="subtitle">
              Selecione um arquivo OFX, CSV ou XLSX e revise as movimentações
              antes de salvar.
            </p>
          </div>
          <span className="metric-icon" aria-hidden="true">
            <FileUp size={17} />
          </span>
        </div>
        <ol className="imports-steps" aria-label="Etapas da importação">
          {["Conta e arquivo", "Mapeamento", "Prévia e importação"].map(
            (label, i) => (
              <li
                key={label}
                className={cx(
                  "imports-step-item",
                  stepState[i] === "active" && "is-active",
                  stepState[i] === "done" && "is-done",
                )}
                aria-current={stepState[i] === "active" ? "step" : undefined}
              >
                <span className="imports-step-num" aria-hidden="true">
                  {stepState[i] === "done" ? <Check size={12} /> : i + 1}
                </span>
                {label}
              </li>
            ),
          )}
        </ol>
        {error && <Alert variant="error" message={error} />}
        <div className="form-grid">
          <label className="field">
            <span>Conta</span>
            <select
              value={account}
              onChange={(e) => {
                setAccount(e.target.value);
                setSelected({});
              }}
            >
              <option value="">Selecione</option>
              {accounts.map((a: any) => (
                <option key={a.id} value={a.id}>
                  {a.name}
                </option>
              ))}
            </select>
          </label>
          <div className="field">
            <span>Arquivo do extrato</span>
            <div className="imports-dropzone">
              <FileUp size={20} aria-hidden="true" />
              <input
                type="file"
                accept=".csv,.ofx,.xlsx"
                aria-label="Arquivo do extrato"
                onChange={(e) => e.target.files?.[0] && void load(e.target.files[0])}
              />
              <p className="field-hint">
                Arquivo CSV, OFX ou XLSX exportado pelo seu banco (os
                demais formatos são recusados). A primeira linha é o
                cabeçalho; depois mapeie data, descrição e valor
                (negativo = despesa). Colunas extras são ignoradas.
                Limites para todos os formatos: máximo 20 MiB e 50.000
                linhas. No XLSX, somente valores são lidos (fórmulas não
                são recalculadas).
              </p>
            </div>
            {fileName && (
              <span className="imports-file-name">
                <FileText size={14} aria-hidden="true" />
                <span>
                  {fileName}
                  {sheetName ? ` · planilha ${sheetName}` : ""}
                </span>
              </span>
            )}
          </div>
          {sheetNames.length > 0 && (
            <label className="field">
              <span>Planilha</span>
              <select
                aria-label="Planilha"
                value={sheetName}
                onChange={(e) => {
                  const sheet = e.target.value;
                  setSheetName(sheet);
                  setError("");
                  void loadXlsxSheet(xlsxBase64, fileName, sheet).catch((caught) =>
                    setError(
                      caught instanceof Error ? caught.message : String(caught),
                    ),
                  );
                }}
              >
                {sheetNames.map((name) => (
                  <option key={name} value={name}>
                    {name}
                  </option>
                ))}
              </select>
            </label>
          )}
        </div>
        {table.length > 0 && (
          <div className="form-section imports-enter">
            <div className="panel-head">
              <div>
                <h3>Colunas do arquivo</h3>
                <p className="subtitle">
                  Indique qual coluna corresponde a cada campo e monte a prévia.
                </p>
              </div>
            </div>
            <div className="imports-mapping-grid">
              {["Data", "Descrição", "Valor"].map((label, i) => (
                <label key={label} className="field">
                  <span>{label}</span>
                  <select
                    value={mapping[i]}
                    onChange={(e) => {
                      setMapping(
                        mapping.map((v, j) =>
                          j === i ? Number(e.target.value) : v,
                        ) as [number, number, number],
                      );
                      setRows([]);
                      setLineErrors([]);
                      setSelected({});
                    }}
                  >
                    {table[0].map((v, j) => (
                      <option value={j} key={j}>
                        {v}
                      </option>
                    ))}
                  </select>
                </label>
              ))}
            </div>
            <div className="imports-actions">
              <span className="imports-disabled-reason">
                Confira o mapeamento antes de continuar.
              </span>
              <button type="button" className="button" onClick={preview}>
                <span>Gerar prévia</span>
              </button>
            </div>
            {lineErrors.length > 0 && (
              <Alert
                variant="error"
                message={
                  <>
                    {lineErrors.length} linha(s) com erro foram ignoradas:
                    <ul>
                      {lineErrors.map((lineError) => (
                        <li key={lineError.line}>
                          Linha {lineError.line}: {lineError.message}
                        </li>
                      ))}
                    </ul>
                  </>
                }
              />
            )}
          </div>
        )}
      </section>

      <section
        className="card imports-enter"
        style={{ animationDelay: "50ms" }}
        aria-label="Regras de categoria"
      >
        <div className="panel-head">
          <div>
            <h2>Regras de categoria</h2>
            <p className="subtitle">
              Aplicadas durante esta importação quando a descrição contém o
              texto indicado.
            </p>
          </div>
          <span className="metric-icon" aria-hidden="true">
            <Tags size={17} />
          </span>
        </div>
        <div className="form-grid form-grid--three">
          <label className="field">
            <span>Texto da descrição</span>
            <input
              placeholder="Texto da descrição"
              value={pattern}
              onChange={(e) => setPattern(e.target.value)}
            />
          </label>
          <label className="field">
            <span>Categoria</span>
            <select
              value={category}
              onChange={(e) => setCategory(e.target.value)}
            >
              <option value="">Selecione uma categoria</option>
              {(state.categories || []).map((c: any) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                </option>
              ))}
            </select>
          </label>
          <div className="field">
            <span aria-hidden="true">&nbsp;</span>
            <button
              type="button"
              className="button secondary"
              disabled={!pattern.trim() || !category}
              onClick={async () => {
                const token = snackbar.getSessionToken();
                try {
                  await execute({
                    type: "put",
                    collection: "importRules",
                    item: { pattern: pattern.trim(), categoryId: category },
                  });
                  setPattern("");
                  if (snackbar.isSessionCurrent(token)) {
                    snackbar.success("Regra de categoria adicionada.", {
                      key: "imports.rules.add",
                    });
                  }
                } catch (e) {
                  if (snackbar.isSessionCurrent(token)) {
                    snackbar.error(String(e), { key: "imports.rules.add" });
                  }
                }
              }}
            >
              Adicionar regra
            </button>
            {(!pattern.trim() || !category) && (
              <p className="field-hint">
                Informe o texto e a categoria para adicionar.
              </p>
            )}
          </div>
        </div>
        {rules.length > 0 ? (
          <ul className="imports-rules">
            {rules.map((r, i) => (
              <li key={i} className="imports-rule">
                <span className="imports-rule-pattern">{r.pattern}</span>
                <span aria-hidden="true">→</span>
                <Badge tone="lime">
                  {
                    (state.categories || []).find(
                      (c: any) => c.id === r.categoryId,
                    )?.name
                  }
                </Badge>
                <button
                  type="button"
                  className="icon-button danger"
                  aria-label={`Remover regra ${r.pattern}`}
                  title="Remover"
                  onClick={async () => {
                    const token = snackbar.getSessionToken();
                    try {
                      await execute({
                        type: "delete",
                        collection: "importRules",
                        id: (r as any).id,
                      });
                      if (snackbar.isSessionCurrent(token)) {
                        snackbar.success("Regra de categoria removida.", {
                          key: "imports.rules.remove",
                        });
                      }
                    } catch (e) {
                      if (snackbar.isSessionCurrent(token)) {
                        snackbar.error(String(e), {
                          key: "imports.rules.remove",
                        });
                      }
                    }
                  }}
                >
                  <Trash2 size={15} aria-hidden="true" /> Remover
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <p className="muted">
            Nenhuma regra cadastrada. As movimentações importadas ficarão sem
            categoria até você classificá-las.
          </p>
        )}
      </section>

      <Merchants state={state} execute={execute} />

      {rows.length > 0 && (
        <section
          className="card imports-enter"
          style={{ animationDelay: "80ms" }}
          aria-label="Prévia da importação"
        >
          <div className="panel-head">
            <div>
              <h2>Prévia</h2>
              <p className="subtitle">
                Revise cada linha antes de salvar no seu espaço.
              </p>
            </div>
          </div>
          <div className="imports-summary">
            <Badge tone="positive">{newCount} nova(s)</Badge>
            {possibleCount > 0 && (
              <Badge tone="warning">
                {possibleCount} possível(is) duplicata(s)
              </Badge>
            )}
            {idCount > 0 && (
              <Badge tone="negative">
                {idCount} já importada(s) pelo identificador
              </Badge>
            )}
            <Badge tone="info">{importableCount} serão importadas</Badge>
          </div>
          <TableWrap>
            <table className="list">
              <thead>
                <tr>
                  <th scope="col">Data</th>
                  <th scope="col">Descrição</th>
                  <th scope="col" className="num">
                    Valor
                  </th>
                  <th scope="col">Situação</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((r, i) => (
                  <tr key={i}>
                    <td>
                      <time dateTime={r.date}>{formatDate(r.date)}</time>
                    </td>
                    <td>
                      <span className="cell-primary">{r.description}</span>
                    </td>
                    <td
                      className={cx(
                        "num",
                        r.amount < 0 ? "money-neg" : "money-pos",
                      )}
                    >
                      <Money value={r.amount} currency={accountCurrency} sign />
                    </td>
                    <td>
                      {duplicates[i] === "id" ? (
                        <Badge tone="negative">
                          Identificador já importado
                        </Badge>
                      ) : duplicates[i] === "possible" ? (
                        <label className="checkbox-field">
                          <input
                            type="checkbox"
                            checked={!!selected[i]}
                            onChange={(e) =>
                              setSelected({
                                ...selected,
                                [i]: e.target.checked,
                              })
                            }
                          />
                          <Badge tone="warning">Possível duplicata</Badge>
                          Importar mesmo assim
                        </label>
                      ) : (
                        <Badge tone="positive">Nova</Badge>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableWrap>
          <div className="imports-actions">
            {commitDisabledReason && (
              <span className="imports-disabled-reason">
                {commitDisabledReason}
              </span>
            )}
            <button
              type="button"
              className="button"
              disabled={!account || busy || importableCount === 0}
              onClick={commit}
            >
              <span>Importar novas movimentações</span>
            </button>
          </div>
        </section>
      )}

      <Reconciliation state={state} execute={execute} />

      {call && (
        <CategorySuggestions state={state} execute={execute} call={call} />
      )}

      <section
        className="card imports-enter"
        style={{ animationDelay: "110ms" }}
        aria-label="Importações anteriores"
      >
        <div className="panel-head">
          <div>
            <h2>Importações anteriores</h2>
            <p className="subtitle">
              Lotes já importados. Desfazer remove as movimentações do lote.
            </p>
          </div>
          <span className="metric-icon" aria-hidden="true">
            <History size={17} />
          </span>
        </div>
        {(state.importBatches || []).length > 0 ? (
          <div className="imports-history-list">
            {(state.importBatches || []).map((batch: any) => (
              <div key={batch.id} className="imports-history-row">
                <span>
                  <span className="cell-primary">
                    {formatDate(batch.createdAt)}
                  </span>
                  <span className="cell-sub">{batch.count} movimentações</span>
                </span>
                <button
                  type="button"
                  className="button secondary small"
                  disabled={busy}
                  onClick={() => undo(batch.id)}
                >
                  Desfazer lote
                </button>
              </div>
            ))}
          </div>
        ) : (
          <EmptyState
            icon={<History size={22} aria-hidden="true" />}
            title="Nenhuma importação anterior"
          >
            Os lotes importados aparecerão aqui.
          </EmptyState>
        )}
      </section>
      {confirmDialog}
    </div>
  );
}
