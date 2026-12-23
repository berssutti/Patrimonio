import Papa from "papaparse";
export type Row = {
  date: string;
  description: string;
  amount: number;
  externalId?: string;
};
export function money(input: string): number {
  let s = input.trim().replace(/\s/g, "").replace(/^R\$/i, "");
  const parentheses = /^\(.*\)$/.test(s);
  if (parentheses) s = s.slice(1, -1);
  if (
    !/^[+-]?(?:\d{1,3}(?:\.\d{3})+|\d+)(?:,\d{1,2})?$/.test(s) &&
    !/^[+-]?\d+(?:\.\d{1,2})?$/.test(s)
  )
    throw Error(`Valor inválido: ${input}`);
  if (s.includes(",")) s = s.replace(/\./g, "").replace(",", ".");
  else if (/^[+-]?\d{1,3}(\.\d{3})+$/.test(s)) s = s.replace(/\./g, "");
  const negative = s.startsWith("-") || parentheses;
  s = s.replace(/^[+-]/, "");
  const [whole, decimal = ""] = s.split(".");
  const result = Number(whole) * 100 + Number(decimal.padEnd(2, "0"));
  if (!Number.isSafeInteger(result) || result === 0)
    throw Error(`Valor inválido: ${input}`);
  return negative ? -result : result;
}
export function date(input: string): string {
  const x = input.trim();
  let out = "";
  if (/^\d{4}-\d\d-\d\d/.test(x)) out = x.slice(0, 10);
  else if (/^\d{8}/.test(x))
    out = `${x.slice(0, 4)}-${x.slice(4, 6)}-${x.slice(6, 8)}`;
  else {
    const m = x.match(/^(\d{1,2})[/-](\d{1,2})[/-](\d{4})$/);
    if (m) out = `${m[3]}-${m[2].padStart(2, "0")}-${m[1].padStart(2, "0")}`;
  }
  const d = new Date(out + "T00:00:00Z");
  if (!out || Number.isNaN(d.valueOf()) || d.toISOString().slice(0, 10) !== out)
    throw Error("Data inválida: " + input);
  return out;
}
/** Fase 8.4: limites consistentes de importação para CSV/OFX/XLSX
 * (paridade com o backend): 20 MiB e 50.000 linhas, validados por
 * extensão e conteúdo antes de qualquer parse/gravação. */
export const MAX_IMPORT_BYTES = 20 * 1024 * 1024;
export const MAX_IMPORT_ROWS = 50_000;

export type ImportKind = "csv" | "ofx" | "xlsx";

/**
 * Valida nome/tamanho de um arquivo a importar **antes** de lê-lo:
 * extensão conhecida (`.csv`, `.ofx`, `.xlsx`, caixa ignorada), não
 * vazio e até 20 MiB. Lança erro claro; nada é alterado no cofre.
 */
export function validateImportFile(name: string, size: number): ImportKind {
  const lower = name.toLowerCase();
  const kind: ImportKind | null = lower.endsWith(".xlsx")
    ? "xlsx"
    : lower.endsWith(".ofx")
      ? "ofx"
      : lower.endsWith(".csv")
        ? "csv"
        : null;
  if (!kind)
    throw Error(
      "Formato não suportado. Envie um arquivo .csv, .ofx ou .xlsx válido.",
    );
  if (!Number.isFinite(size) || size <= 0)
    throw Error("O arquivo está vazio. Envie um arquivo válido.");
  if (size > MAX_IMPORT_BYTES)
    throw Error("Arquivo excede o limite de 20 MiB.");
  return kind;
}

function assertTextWithinLimits(text: string, kindLabel: string): void {
  if (!text.trim()) throw Error(`O arquivo ${kindLabel} está vazio.`);
  // bytes UTF-8 aproximados pelo comprimento em caracteres com folga:
  // acima de 20 MiB de caracteres certamente excede o limite em bytes.
  if (text.length > MAX_IMPORT_BYTES)
    throw Error("Arquivo excede o limite de 20 MiB.");
}

export function csv(text: string): string[][] {
  assertTextWithinLimits(text, "CSV");
  const r = Papa.parse<string[]>(text, { skipEmptyLines: "greedy" });
  if (r.errors.length) throw Error(r.errors[0].message);
  if (r.data.length > MAX_IMPORT_ROWS)
    throw Error(
      `O arquivo tem ${r.data.length} linhas; o limite é de ${MAX_IMPORT_ROWS.toLocaleString("pt-BR")} linhas (50.000).`,
    );
  return r.data;
}
export function ofx(text: string): Row[] {
  assertTextWithinLimits(text, "OFX");
  const blocks =
    text.match(
      /<STMTTRN>[\s\S]*?(?=<STMTTRN>|<\/BANKTRANLIST>|<\/STMTTRN>)/gi,
    ) || [];
  if (blocks.length > MAX_IMPORT_ROWS)
    throw Error(
      `O arquivo tem ${blocks.length} movimentações; o limite é de 50.000 linhas.`,
    );
  const field = (b: string, k: string) =>
    b.match(new RegExp("<" + k + ">([^<\\r\\n]+)", "i"))?.[1]?.trim() || "";
  return blocks.map((b) => ({
    date: date(field(b, "DTPOSTED")),
    description: field(b, "MEMO") || field(b, "NAME") || "Transação",
    amount: money(field(b, "TRNAMT")),
    externalId: field(b, "FITID"),
  }));
}

/** Limite de tamanho do `.xlsx` aceito pelo backend (20 MiB) — mesmo
 * valor de `MAX_IMPORT_BYTES`, mantido para compatibilidade. */
export const MAX_XLSX_BYTES = MAX_IMPORT_BYTES;

/** Converte bytes em base64 (em blocos, sem estourar a pilha) para enviar
 * o `.xlsx` ao comando Tauri de leitura, que devolve as linhas como texto. */
export function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

export type PreviewLineError = { line: number; message: string };

/**
 * Monta a prévia a partir da tabela mapeada (cabeçalho + linhas de texto,
 * de CSV ou XLSX). Linhas totalmente vazias são ignoradas; cada linha com
 * data ou valor inválido vira um erro com o número da linha na planilha
 * (cabeçalho = linha 1), sem impedir a prévia das demais linhas.
 */
export function buildPreviewRows(
  table: string[][],
  mapping: readonly [number, number, number],
): { rows: Row[]; errors: PreviewLineError[] } {
  if (table.length > MAX_IMPORT_ROWS)
    throw Error(
      `A planilha tem ${table.length} linhas; o limite é de 50.000 linhas.`,
    );
  const rows: Row[] = [];
  const errors: PreviewLineError[] = [];
  table.slice(1).forEach((r, index) => {
    if (r.every((cell) => !String(cell ?? "").trim())) return;
    try {
      const description = r[mapping[1]] || "";
      if (description.length > 1000)
        throw Error("Descrição excede 1.000 caracteres");
      rows.push({
        date: date(r[mapping[0]] || ""),
        description,
        amount: money(r[mapping[2]] || ""),
      });
    } catch (e) {
      errors.push({
        line: index + 2,
        message: e instanceof Error ? e.message : String(e),
      });
    }
  });
  return { rows, errors };
}

export function decodeStatement(bytes: ArrayBuffer): string {
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return new TextDecoder("windows-1252").decode(bytes);
  }
}
export type Duplicate = "id" | "possible" | null;
export function findDuplicates(
  rows: Row[],
  transactions: any[],
  account: string,
): Duplicate[] {
  const ids = new Set<string>(),
    keys = new Set<string>();
  const key = (
    date: string,
    description: string,
    amount: number,
    kind: string,
  ) => JSON.stringify([date, description, amount, kind]);
  for (const t of transactions) {
    if (t.accountId !== account) continue;
    if (t.externalId) ids.add(t.externalId);
    keys.add(key(t.date, t.description, t.amount, t.kind));
  }
  return rows.map((r) => {
    const k = key(
      r.date,
      r.description,
      Math.abs(r.amount),
      r.amount < 0 ? "expense" : "income",
    );
    const result: Duplicate =
      r.externalId && ids.has(r.externalId)
        ? "id"
        : keys.has(k)
          ? "possible"
          : null;
    if (r.externalId) ids.add(r.externalId);
    keys.add(k);
    return result;
  });
}
