import { useRef, useState } from "react";
import { Eye, FileText, FileUp, History } from "lucide-react";
import { Badge, EmptyState, Money, TableWrap, useConfirm } from "../ui";
import { Alert, useSnackbar } from "../components/Snackbar";
import { localDate } from "../values";
import { csv, date, decodeStatement } from "./parser";
import "./imports.css";

const fields = [
  "name",
  "accountId",
  "memberId",
  "symbol",
  "custodian",
  "assetClass",
  "currency",
  "quantity",
  "price",
  "averageCost",
  "amount",
  "date",
] as const;
const labels: Record<string, string> = {
  name: "Nome",
  accountId: "ID da conta",
  memberId: "ID do titular",
  symbol: "Identificador",
  custodian: "Custodiante",
  assetClass: "Classe",
  currency: "Moeda",
  quantity: "Quantidade",
  price: "Preço",
  averageCost: "Custo médio",
  amount: "Valor total",
  date: "Data",
};
type Position = Record<string, string | number>;
export function previewPositions(
  table: string[][],
  mapping: Record<string, number>,
  investments: any[],
  decimal: string,
  accounts: any[] = [],
  members: any[] = [],
) {
  const seen = new Set<string>();
  return table.slice(1).map((line, index) => {
    try {
      const get = (key: string) => (line[mapping[key]] || "").trim();
      const row: Position = {};
      for (const f of fields) row[f] = get(f);
      for (const f of [
        "name",
        "accountId",
        "memberId",
        "symbol",
        "custodian",
        "assetClass",
        "currency",
        "date",
      ])
        if (!row[f]) throw Error(`${labels[f]} obrigatório`);
      const resolve = (input: string, choices: any[], label: string) => {
        const exact = choices.find((v) => String(v.id) === input);
        if (exact) return String(exact.id);
        const matches = choices.filter(
          (v) =>
            String(v.name || "")
              .trim()
              .toLocaleLowerCase() === input.toLocaleLowerCase(),
        );
        if (matches.length !== 1)
          throw Error(`${label} não encontrado ou ambíguo`);
        return String(matches[0].id);
      };
      row.accountId = resolve(String(row.accountId), accounts, "Conta");
      row.memberId = resolve(String(row.memberId), members, "Titular");
      row.date = date(String(row.date));
      if (String(row.date) > localDate()) throw Error("Data futura inválida");
      row.currency = String(row.currency).toUpperCase();
      if (!["BRL", "USD", "EUR"].includes(String(row.currency)))
        throw Error("Moeda inválida");
      const normalize = (value: string) => {
        if (
          !new RegExp(
            decimal === "," ? "^\\d+(,\\d+)?$" : "^\\d+(\\.\\d+)?$",
          ).test(value)
        )
          throw Error(`Decimal inválido: ${value}`);
        return value.replace(",", ".");
      };
      const scaled = (value: string) => {
        const normalized = normalize(value);
        const [whole, fraction = ""] = normalized.split(".");
        if (fraction.length > 8) throw Error("Decimal deve ter até 8 casas");
        const result =
          BigInt(whole) * 100000000n + BigInt(fraction.padEnd(8, "0"));
        if (result > 1000000000000000000000n)
          throw Error("Decimal fora do limite");
        return { normalized, result };
      };
      for (const f of ["quantity", "price", "averageCost"])
        if (row[f]) row[f] = scaled(String(row[f])).normalized;
        else delete row[f];
      if (!!row.quantity !== !!row.price)
        throw Error("Informe quantidade e preço juntos");
      let cents: bigint;
      if (row.quantity && row.price) {
        const q = scaled(String(row.quantity).replace(".", decimal)).result;
        const p = scaled(String(row.price).replace(".", decimal)).result;
        if (p === 0n) throw Error("Preço deve ser positivo");
        const divisor = 100000000000000n;
        cents = (q * p + divisor / 2n) / divisor;
      } else {
        const amount = normalize(String(row.amount));
        if (!/^\d+(\.\d{1,2})?$/.test(amount))
          throw Error("Valor total deve ter até duas casas decimais");
        const [whole, fraction = ""] = amount.split(".");
        cents = BigInt(whole) * 100n + BigInt(fraction.padEnd(2, "0"));
      }
      if (row.quantity && row.price && row.amount) {
        const amount = normalize(String(row.amount));
        if (!/^\d+(\.\d{1,2})?$/.test(amount))
          throw Error("Valor total deve ter até duas casas decimais");
        const [whole, fraction = ""] = amount.split(".");
        if (BigInt(whole) * 100n + BigInt(fraction.padEnd(2, "0")) !== cents)
          throw Error("Valor total diverge de quantidade vezes preço");
      }
      if (cents > BigInt(Number.MAX_SAFE_INTEGER))
        throw Error("Valor excede o limite");
      row.amount = Number(cents);
      const keyOf = (v: any) =>
        JSON.stringify(
          [v.memberId, v.accountId, v.custodian, v.symbol].map((x) =>
            String(x || "")
              .trim()
              .toUpperCase(),
          ),
        );
      const key = keyOf(row);
      if (seen.has(key)) throw Error("Posição repetida no arquivo");
      seen.add(key);
      const existing = investments.find((v: any) => keyOf(v) === key);
      if (existing && existing.currency && existing.currency !== row.currency)
        throw Error("Moeda da posição não pode ser alterada");
      if (existing?.date && existing.date > row.date)
        throw Error("Data anterior à última avaliação");
      if (existing?.quantity && !row.quantity)
        throw Error("Posição por quantidade exige quantidade e preço");
      const identical =
        existing &&
        fields.every((f) => {
          if (
            ["quantity", "price", "averageCost"].includes(f) &&
            existing[f] != null &&
            row[f] != null
          )
            return (
              scaled(String(existing[f]).replace(".", decimal)).result ===
              scaled(String(row[f]).replace(".", decimal)).result
            );
          return String(existing[f] ?? "") === String(row[f] ?? "");
        });
      return {
        line: index + 2,
        row,
        existing,
        status: existing ? (identical ? "Idêntica" : "Divergente") : "Nova",
        error: "",
      };
    } catch (e) {
      return {
        line: index + 2,
        row: null,
        existing: null,
        status: "Inválida",
        error: e instanceof Error ? e.message : String(e),
      };
    }
  });
}

const statusTone: Record<string, "positive" | "warning" | "info" | "negative"> =
  {
    Nova: "positive",
    Divergente: "warning",
    Idêntica: "info",
    Inválida: "negative",
  };

export default function Positions({
  state,
  execute,
}: {
  state: any;
  execute: (action: any) => Promise<void>;
}) {
  const [table, setTable] = useState<string[][]>([]),
    [mapping, setMapping] = useState<Record<string, number>>({}),
    [decimal, setDecimal] = useState(","),
    [review, setReview] = useState<ReturnType<typeof previewPositions>>([]),
    [reviewVersion, setReviewVersion] = useState(""),
    [error, setError] = useState(""),
    [fileName, setFileName] = useState(""),
    [busy, setBusy] = useState(false);
  const selection = useRef(0);
  const { confirm, confirmDialog } = useConfirm();
  const snackbar = useSnackbar();
  async function load(file: File) {
    const current = ++selection.current;
    setReview([]);
    setTable([]);
    setError("");
    setFileName(file.name);
    try {
      const t = csv(decodeStatement(await file.arrayBuffer()));
      if (current !== selection.current) return;
      if (t.length < 2) throw Error("Arquivo sem linhas de dados");
      setTable(t);
      setMapping(
        Object.fromEntries(
          fields.map((f) => [
            f,
            t[0].findIndex((h) => h.trim().toLowerCase() === f.toLowerCase()),
          ]),
        ),
      );
      setReview([]);
      setError("");
    } catch (e) {
      if (current === selection.current) setError(String(e));
    }
  }
  async function run(action: any) {
    setBusy(true);
    const token = snackbar.getSessionToken();
    const isUndo = action.type === "undo_positions";
    const key = isUndo ? "imports.positions.undo" : "imports.positions.import";
    try {
      await execute(action);
      setError("");
      if (action.type === "import_positions") {
        setReview([]);
        setTable([]);
        setFileName("");
      }
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success(
          isUndo ? "Lote de posições desfeito." : "Posições importadas.",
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
  async function undo(batchId: string) {
    const ok = await confirm({
      title: "Desfazer lote?",
      message: "Desfazer este lote de posições?",
      confirmLabel: "Desfazer lote",
      tone: "danger",
    });
    if (!ok) {
      snackbar.info("Desfazer lote cancelado.", {
        key: "imports.positions.undo",
      });
      return;
    }
    void run({ type: "undo_positions", batchId });
  }
  const currentVersion = JSON.stringify([
    state.investments,
    state.accounts,
    state.members,
  ]);
  const stale = review.length > 0 && reviewVersion !== currentVersion;
  const hasInvalid = review.some((r) => !r.row);
  const confirmDisabledReason = stale
    ? "Os dados mudaram; gere a prévia novamente antes de importar."
    : hasInvalid
      ? "Corrija as linhas inválidas para importar."
      : "";
  const statusCounts = review.reduce<Record<string, number>>((acc, r) => {
    acc[r.status] = (acc[r.status] || 0) + 1;
    return acc;
  }, {});
  return (
    <section
      className="card positions-root imports-enter"
      aria-label="Importar posições"
    >
      <div className="panel-head">
        <div>
          <h2>Importar posições</h2>
          <p className="subtitle">
            Atualize suas posições a partir de um CSV com cabeçalho. Revise a
            prévia antes de confirmar.
          </p>
        </div>
        <span className="metric-icon" aria-hidden="true">
          <FileUp size={17} />
        </span>
      </div>
      {error && <Alert variant="error" message={error} />}
      <div className="form-grid">
        <label className="field">
          <span>Separador decimal</span>
          <select
            value={decimal}
            onChange={(e) => {
              setDecimal(e.target.value);
              setReview([]);
            }}
          >
            <option value=",">Vírgula</option>
            <option value=".">Ponto</option>
          </select>
        </label>
        <div className="field">
          <span>Arquivo CSV de posições</span>
          <div className="positions-dropzone">
            <FileUp size={20} aria-hidden="true" />
            <input
              type="file"
              accept=".csv,text/csv"
              aria-label="Arquivo CSV de posições"
              disabled={busy}
              onChange={(e) => {
                const file = e.target.files?.[0];
                e.target.value = "";
                if (file) void load(file);
              }}
            />
          </div>
          {fileName && (
            <span className="imports-file-name">
              <FileText size={14} aria-hidden="true" />
              <span>{fileName}</span>
            </span>
          )}
        </div>
      </div>
      <details className="imports-help">
        <summary>Formato do arquivo e exemplos</summary>
        <div className="imports-help-body">
          <p>
            O CSV precisa de cabeçalho com os nomes dos campos (em inglês, como
            no exemplo). Contas e titulares podem ser o ID ou o nome exato.
          </p>
          <code>
            name;accountId;memberId;symbol;custodian;assetClass;currency;amount;date
          </code>
          <code>
            ETF;conta1;titular1;ETF1;Corretora;ETF;BRL;1000,00;2026-01-31
          </code>
          <div>
            <p className="field-hint">Contas disponíveis:</p>
            <div className="positions-meta">
              {(state.accounts || []).length > 0 ? (
                (state.accounts || []).map((v: any) => (
                  <Badge key={v.id} tone="neutral">
                    {v.name} ({v.id})
                  </Badge>
                ))
              ) : (
                <span className="muted">nenhuma</span>
              )}
            </div>
          </div>
          <div>
            <p className="field-hint">Titulares disponíveis:</p>
            <div className="positions-meta">
              {(state.members || []).length > 0 ? (
                (state.members || []).map((v: any) => (
                  <Badge key={v.id} tone="neutral">
                    {v.name} ({v.id})
                  </Badge>
                ))
              ) : (
                <span className="muted">nenhum</span>
              )}
            </div>
          </div>
        </div>
      </details>
      {table.length > 0 && (
        <div className="form-section imports-enter">
          <div className="panel-head">
            <div>
              <h3>Mapear colunas</h3>
              <p className="subtitle">
                Associe cada campo da posição a uma coluna do arquivo.
              </p>
            </div>
          </div>
          <div className="positions-mapping-grid">
            {fields.map((f) => (
              <label key={f} className="field">
                <span>{labels[f]}</span>
                <select
                  value={mapping[f] ?? -1}
                  onChange={(e) => {
                    setMapping({ ...mapping, [f]: Number(e.target.value) });
                    setReview([]);
                  }}
                >
                  <option value={-1}>Não informada</option>
                  {table[0].map((h, i) => (
                    <option key={i} value={i}>
                      {h}
                    </option>
                  ))}
                </select>
              </label>
            ))}
          </div>
          <div className="imports-actions">
            <span className="imports-disabled-reason">
              Campos sem coluna correspondente ficam vazios.
            </span>
            <button
              type="button"
              className="button"
              onClick={() => {
                setReviewVersion(currentVersion);
                setReview(
                  previewPositions(
                    table,
                    mapping,
                    state.investments || [],
                    decimal,
                    state.accounts || [],
                    state.members || [],
                  ),
                );
              }}
            >
              <Eye size={16} aria-hidden="true" />
              <span>Gerar prévia</span>
            </button>
          </div>
        </div>
      )}
      {review.length > 0 && (
        <div className="form-section imports-enter">
          <div className="panel-head">
            <div>
              <h3>Prévia</h3>
              <p className="subtitle">
                Compare o valor novo com o último registrado antes de confirmar.
              </p>
            </div>
          </div>
          <div className="imports-summary">
            {Object.entries(statusCounts).map(([status, count]) => (
              <Badge key={status} tone={statusTone[status] || "neutral"}>
                {count} {status.toLowerCase()}(s)
              </Badge>
            ))}
          </div>
          <TableWrap>
            <table className="list">
              <thead>
                <tr>
                  <th scope="col">Linha</th>
                  <th scope="col">Identificador</th>
                  <th scope="col">Moeda</th>
                  <th scope="col" className="num">
                    Último valor registrado
                  </th>
                  <th scope="col" className="num">
                    Valor novo
                  </th>
                  <th scope="col">Situação</th>
                </tr>
              </thead>
              <tbody>
                {review.map((r) => (
                  <tr key={r.line}>
                    <td>{r.line}</td>
                    <td>
                      <span className="cell-primary">{r.row?.symbol}</span>
                    </td>
                    <td>{r.row?.currency}</td>
                    <td className="num">
                      {r.existing ? (
                        <Money
                          value={Number(r.existing.amount)}
                          currency={String(
                            r.existing.currency || r.row?.currency || "BRL",
                          )}
                        />
                      ) : (
                        "—"
                      )}
                    </td>
                    <td className="num">
                      {r.row ? (
                        <Money
                          value={Number(r.row.amount)}
                          currency={String(r.row.currency || "BRL")}
                        />
                      ) : (
                        "—"
                      )}
                    </td>
                    <td>
                      <Badge tone={statusTone[r.status] || "neutral"}>
                        {r.status}
                      </Badge>
                      {r.error && (
                        <span className="positions-status-error">
                          {r.error}
                        </span>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableWrap>
          {stale && (
            <Alert
              variant="warning"
              message="Os dados mudaram; gere a prévia novamente."
            />
          )}
          <div className="imports-actions">
            {confirmDisabledReason ? (
              <span className="imports-disabled-reason">
                {confirmDisabledReason}
              </span>
            ) : (
              <span className="imports-disabled-reason">
                {review.filter((r) => r.row).length} posição(ões) pronta(s) para
                importar.
              </span>
            )}
            <button
              type="button"
              className="button"
              disabled={busy || hasInvalid || stale}
              onClick={() =>
                run({
                  type: "import_positions",
                  rows: review.map((r) => r.row),
                })
              }
            >
              <span>Confirmar importação</span>
            </button>
          </div>
        </div>
      )}
      <div className="form-section">
        <div className="panel-head">
          <div>
            <h3>Lotes anteriores</h3>
            <p className="subtitle">
              Importações de posições já aplicadas. Desfazer restaura o lote
              anterior.
            </p>
          </div>
          <span className="metric-icon" aria-hidden="true">
            <History size={17} />
          </span>
        </div>
        {(state.positionBatches || []).length > 0 ? (
          <div className="imports-history-list">
            {(state.positionBatches || []).map((b: any) => (
              <div key={b.id} className="imports-history-row">
                <span>
                  <span className="cell-primary">{b.date}</span>
                  <span className="cell-sub">{b.count} posições</span>
                </span>
                <button
                  type="button"
                  className="button secondary small"
                  disabled={busy}
                  onClick={() => undo(b.id)}
                >
                  Desfazer lote
                </button>
              </div>
            ))}
          </div>
        ) : (
          <EmptyState
            icon={<History size={22} aria-hidden="true" />}
            title="Nenhum lote importado"
          >
            As importações de posições aparecerão aqui.
          </EmptyState>
        )}
      </div>
      {confirmDialog}
    </section>
  );
}
