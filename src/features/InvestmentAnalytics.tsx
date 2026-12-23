import "./portfolio.css";
import React, { useState } from "react";
import { Badge, EmptyState, Money, TableWrap } from "../ui";
import { Alert } from "../components/Alert";
import { useSnackbar } from "../components/Snackbar";
import { localDate } from "../values";
import { NumericInput } from "../numeric";
import { csv, date as parseCsvDate, decodeStatement } from "../imports/parser";
import type {
  BenchmarkComparison,
  FundComposition,
  FundHolding,
  IndexSeriesPoint,
} from "../contract";

type Item = Record<string, any>;

export const MAX_INDEX_CSV_ROWS = 50_000;
export const MAX_INDEX_CSV_BYTES = 20 * 1024 * 1024;

export type IndexCsvRow = {
  name: string;
  date: string;
  value: string;
  kind?: string;
  source?: string;
};

/**
 * Converte a tabela do CSV de índices (cabeçalho + linhas) em pontos
 * validados, coletando erros por linha (cabeçalho = linha 1), sem importar
 * nada. Colunas aceitas (caixa/acentos ignorados): nome/name, data/date,
 * valor/value (nível do índice), tipo/kind e origem/source opcionais.
 */
export function parseIndexSeriesCsv(table: string[][]): {
  rows: IndexCsvRow[];
  errors: { line: number; message: string }[];
} {
  const rows: IndexCsvRow[] = [];
  const errors: { line: number; message: string }[] = [];
  if (!table.length) {
    return { rows, errors: [{ line: 1, message: "Arquivo vazio" }] };
  }
  const fold = (h: string) =>
    h
      .trim()
      .toLowerCase()
      .normalize("NFD")
      .replace(/[\u0300-\u036f]/g, "");
  const header = table[0].map(fold);
  const find = (...names: string[]) => header.findIndex((h) => names.includes(h));
  const colName = find("name", "nome", "indice", "serie");
  const colDate = find("date", "data");
  const colValue = find("value", "valor", "nivel");
  const colKind = find("kind", "tipo");
  const colSource = find("source", "origem", "fonte");
  if (colName < 0 || colDate < 0 || colValue < 0) {
    return {
      rows,
      errors: [
        {
          line: 1,
          message:
            "Cabeçalho precisa de colunas de nome, data e valor (ex.: name;date;value;kind;source)",
        },
      ],
    };
  }
  const dataRows = table.slice(1);
  if (dataRows.length > MAX_INDEX_CSV_ROWS) {
    return {
      rows,
      errors: [
        {
          line: 1,
          message: `Arquivo excede o limite de ${MAX_INDEX_CSV_ROWS.toLocaleString("pt-BR")} linhas`,
        },
      ],
    };
  }
  dataRows.forEach((line, index) => {
    const lineNo = index + 2;
    if (line.every((cell) => !String(cell ?? "").trim())) return;
    try {
      const get = (col: number) => (col >= 0 ? String(line[col] ?? "").trim() : "");
      const name = get(colName).replace(/\s+/g, " ");
      if (!name || name.length > 40) throw Error("Nome da série inválido (1 a 40 caracteres)");
      const date = parseCsvDate(get(colDate));
      const rawValue = get(colValue);
      if (rawValue.includes(",") && rawValue.includes(".")) {
        throw Error(`Valor do índice inválido: ${rawValue}`);
      }
      const value = rawValue.replace(",", ".");
      if (!/^\d+(\.\d{1,8})?$/.test(value) || !(Number(value) > 0)) {
        throw Error(`Valor do índice inválido: ${rawValue}`);
      }
      const rawKind = get(colKind).toLowerCase();
      let kind: string | undefined;
      if (rawKind) {
        if (rawKind === "cdi" || rawKind === "ipca") kind = rawKind;
        else if (["other", "outro", "custom", "personalizado"].includes(rawKind)) kind = "other";
        else throw Error(`Tipo de índice inválido: ${rawKind}`);
      }
      const row: IndexCsvRow = { name, date, value };
      if (kind) row.kind = kind;
      const src = get(colSource);
      if (src) row.source = src;
      rows.push(row);
    } catch (e) {
      errors.push({ line: lineNo, message: e instanceof Error ? e.message : String(e) });
    }
  });
  return { rows, errors };
}

export type FundCompositionCsvRow = {
  symbol: string;
  asOf: string;
  source?: string;
  holdings: FundHolding[];
};

const SYMBOL_PATTERN = /^[A-Za-z0-9._-]{1,20}$/;

/**
 * Converte linhas manuais de composição em posições validadas, coletando
 * erros por linha. Formato por linha (separado por `;`):
 * `ticker;nome;peso%;país;moeda;setor` (nome/país/moeda/setor opcionais).
 */
export function parseFundHoldingsText(text: string): {
  holdings: FundHolding[];
  errors: { line: number; message: string }[];
} {
  const holdings: FundHolding[] = [];
  const errors: { line: number; message: string }[] = [];
  const seen = new Set<string>();
  let totalBps = 0;
  text.split(/\r?\n/).forEach((rawLine, index) => {
    const line = index + 1;
    if (!rawLine.trim()) return;
    try {
      const parts = rawLine.split(";").map((p) => p.trim());
      const ticker = (parts[0] || "").toUpperCase();
      if (!SYMBOL_PATTERN.test(ticker))
        throw Error("Ativo inválido (ticker de 1 a 20 caracteres)");
      if (seen.has(ticker)) throw Error(`Ativo duplicado: ${ticker}`);
      const pctRaw = (parts[2] || "").replace(",", ".");
      const pct = Number(pctRaw);
      if (!pctRaw || !Number.isFinite(pct) || pct <= 0 || pct > 100)
        throw Error(`Peso inválido: ${parts[2] || ""}`);
      const weightBps = Math.round(pct * 100);
      if (weightBps < 1 || weightBps > 10000)
        throw Error(`Peso inválido: ${parts[2] || ""}`);
      totalBps += weightBps;
      if (totalBps > 10000)
        throw Error("A soma dos pesos excede 100% (10000 bps)");
      seen.add(ticker);
      holdings.push({
        ticker,
        name: parts[1] || "",
        weightBps,
        country: parts[3] || "",
        currency: (parts[4] || "").toUpperCase(),
        sector: parts[5] || "",
      });
    } catch (e) {
      errors.push({ line, message: e instanceof Error ? e.message : String(e) });
    }
  });
  return { holdings, errors };
}

/**
 * Converte a tabela do CSV de composições em composições agrupadas por
 * símbolo+data-base, coletando erros por linha (cabeçalho = linha 1),
 * sem importar nada. Colunas (caixa/acentos ignorados): `symbol`, `asOf`,
 * `ticker`, `weightBps` (inteiro em bps; a coluna `weight`/`peso` é lida
 * como percentual) e opcionais `source`, `name`, `country`, `currency`,
 * `sector`. Limites reaproveitam os de índices (50.000 linhas).
 */
export function parseFundCompositionCsv(table: string[][]): {
  compositions: FundCompositionCsvRow[];
  errors: { line: number; message: string }[];
} {
  const compositions: FundCompositionCsvRow[] = [];
  const errors: { line: number; message: string }[] = [];
  if (!table.length) {
    return { compositions, errors: [{ line: 1, message: "Arquivo vazio" }] };
  }
  const fold = (h: string) =>
    h
      .trim()
      .toLowerCase()
      .normalize("NFD")
      .replace(/[\u0300-\u036f]/g, "");
  const header = table[0].map(fold);
  const find = (...names: string[]) => header.findIndex((h) => names.includes(h));
  const colSymbol = find("symbol", "fundo", "fundsymbol");
  const colAsOf = find("asof", "data", "database", "data-base");
  const colTicker = find("ticker", "ativo", "holding");
  const colWeightBps = find("weightbps", "pesobps");
  const colWeightPct = colWeightBps >= 0 ? -1 : find("weight", "peso", "percentual");
  const colWeight = colWeightBps >= 0 ? colWeightBps : colWeightPct;
  const colName = find("name", "nome");
  const colCountry = find("country", "pais");
  const colCurrency = find("currency", "moeda");
  const colSector = find("sector", "setor");
  const colSource = find("source", "origem", "fonte");
  if (colSymbol < 0 || colAsOf < 0 || colTicker < 0 || colWeight < 0) {
    return {
      compositions,
      errors: [
        {
          line: 1,
          message:
            "Cabeçalho precisa de colunas symbol, asOf, ticker e weightBps (ex.: symbol;asOf;source;ticker;name;weightBps;country;currency;sector)",
        },
      ],
    };
  }
  const dataRows = table.slice(1);
  if (dataRows.length > MAX_INDEX_CSV_ROWS) {
    return {
      compositions,
      errors: [
        {
          line: 1,
          message: `Arquivo excede o limite de ${MAX_INDEX_CSV_ROWS.toLocaleString("pt-BR")} linhas`,
        },
      ],
    };
  }
  const groups = new Map<string, FundCompositionCsvRow>();
  const seenTickers = new Map<string, Set<string>>();
  const totals = new Map<string, number>();
  dataRows.forEach((line, index) => {
    const lineNo = index + 2;
    if (line.every((cell) => !String(cell ?? "").trim())) return;
    try {
      const get = (col: number) => (col >= 0 ? String(line[col] ?? "").trim() : "");
      const symbol = get(colSymbol).toUpperCase();
      if (!SYMBOL_PATTERN.test(symbol))
        throw Error(`Símbolo do fundo inválido: ${get(colSymbol)}`);
      const asOf = parseCsvDate(get(colAsOf));
      const ticker = get(colTicker).toUpperCase();
      if (!SYMBOL_PATTERN.test(ticker))
        throw Error(`Ativo inválido: ${get(colTicker)}`);
      let weightBps: number;
      if (colWeightBps >= 0) {
        const raw = get(colWeight);
        weightBps = Number(raw);
        if (!Number.isInteger(weightBps) || weightBps < 1 || weightBps > 10000)
          throw Error(`Peso inválido (weightBps inteiro de 1 a 10000): ${raw}`);
      } else {
        const raw = get(colWeight).replace(",", ".");
        const pct = Number(raw);
        if (!raw || !Number.isFinite(pct) || pct <= 0 || pct > 100)
          throw Error(`Peso inválido (percentual): ${get(colWeight)}`);
        weightBps = Math.round(pct * 100);
        if (weightBps < 1 || weightBps > 10000)
          throw Error(`Peso inválido (percentual): ${get(colWeight)}`);
      }
      const currency = get(colCurrency).toUpperCase();
      if (currency && !/^[A-Z]{3}$/.test(currency))
        throw Error(`Moeda inválida: ${get(colCurrency)}`);
      const key = `${symbol}|${asOf}`;
      const seen = seenTickers.get(key) || new Set<string>();
      if (seen.has(ticker)) throw Error(`Ativo duplicado na composição: ${ticker}`);
      seen.add(ticker);
      seenTickers.set(key, seen);
      const total = (totals.get(key) || 0) + weightBps;
      if (total > 10000)
        throw Error(`A soma dos pesos de ${symbol} em ${asOf} excede 10000 bps`);
      totals.set(key, total);
      let group = groups.get(key);
      if (!group) {
        group = { symbol, asOf, holdings: [] };
        const src = get(colSource);
        if (src) group.source = src;
        groups.set(key, group);
      } else if (!group.source) {
        const src = get(colSource);
        if (src) group.source = src;
      }
      group.holdings.push({
        ticker,
        name: get(colName),
        weightBps,
        country: get(colCountry),
        currency,
        sector: get(colSector),
      });
    } catch (e) {
      errors.push({ line: lineNo, message: e instanceof Error ? e.message : String(e) });
    }
  });
  return { compositions: [...groups.values()], errors };
}

function pct(ratio: number | null | undefined): string {
  if (ratio == null || !Number.isFinite(Number(ratio))) return "Indisponível";
  return `${(Number(ratio) * 100).toFixed(2)}%`;
}

function bpsPct(bps: number | null | undefined): string {
  if (bps == null || !Number.isFinite(Number(bps))) return "Indisponível";
  return `${(Number(bps) / 100).toFixed(2)}%`;
}

/** Erro de validação exibido junto ao campo que precisa ser corrigido. */
function FieldError({ message }: { message: string }) {
  if (!message) return null;
  return (
    <p className="portfolio-field-error" role="alert">
      {message}
    </p>
  );
}

function Unavailable({ reason }: { reason?: string | null }) {
  return (
    <Alert
      variant="warning"
      role="status"
      message={`Indisponível: ${reason || "dados insuficientes na visão do perfil ativo."}`}
    />
  );
}

function BenchmarkCard({ bench }: { bench?: BenchmarkComparison | null }) {
  if (!bench) return <Unavailable reason="benchmark não calculado." />;
  return (
    <div className="portfolio-indicator">
      <dt>
        {bench.label}
        {bench.kind === "cdi" ? " (carteira)" : " (carteira)"}
      </dt>
      <dd>
        {bench.available ? (
          <>
            {pct(bench.returnRatio)}
            <span className="cell-sub">
              {bench.baselineDate || bench.from || "—"} → {bench.endDate || bench.to || "—"}
              {bench.portfolioReturnRatio != null &&
                ` · carteira ${pct(bench.portfolioReturnRatio)} · excesso ${bpsPct(bench.excessBps)}`}
            </span>
          </>
        ) : (
          <Unavailable reason={bench.reason} />
        )}
      </dd>
    </div>
  );
}

export default function InvestmentAnalytics({
  state,
  execute,
}: {
  state: Item;
  execute: (a: Item) => Promise<void>;
}) {
  const analytics = state.investmentAnalytics as Item | undefined;
  const points: IndexSeriesPoint[] = [...(state.indexSeries || [])].sort((a, b) =>
    `${a.name}-${b.date}`.localeCompare(`${b.name}-${a.date}`),
  );
  const canManage =
    !state.privacy ||
    state.privacy.legacy === true ||
    state.privacy.permissions?.manageUsers === true;

  const [kind, setKind] = useState("cdi");
  const [customName, setCustomName] = useState("");
  const [idxDate, setIdxDate] = useState(localDate());
  const [idxValue, setIdxValue] = useState("");
  const [idxSource, setIdxSource] = useState("manual");
  const [seriesNameError, setSeriesNameError] = useState("");
  const [csvRows, setCsvRows] = useState<IndexCsvRow[]>([]);
  const [csvErrors, setCsvErrors] = useState<{ line: number; message: string }[]>([]);
  const [csvName, setCsvName] = useState("");
  const [premise, setPremise] = useState("");
  const [premiseError, setPremiseError] = useState("");
  const snackbar = useSnackbar();
  const [premiseSynced, setPremiseSynced] = useState(false);

  const premiseBps: number | null =
    analytics?.realReturn?.premiseAnnualBps ??
    (state.diagnosisSettings || []).find((s: Item) => s.id === "diagnosis-default")
      ?.manualInflationAnnualBps ??
    null;
  const premiseDisplay = premiseBps != null ? String(premiseBps / 100) : "";
  if (!premiseSynced && premiseDisplay) {
    setPremiseSynced(true);
    setPremise(premiseDisplay);
  }

  async function savePoint(e: React.FormEvent) {
    e.preventDefault();
    const name = kind === "cdi" ? "CDI" : kind === "ipca" ? "IPCA" : customName.trim();
    if (!name) {
      setSeriesNameError("Informe o nome personalizado da série.");
      return;
    }
    setSeriesNameError("");
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "indexSeries",
        item: {
          name,
          kind,
          date: idxDate,
          value: idxValue.replace(",", "."),
          source: idxSource.trim() || "manual",
        },
      });
      setIdxValue("");
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.success("Ponto do índice cadastrado.", {
        key: "index-series.save",
      });
    } catch (err) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = err instanceof Error ? err.message : String(err);
      snackbar.error(
        detail.trim() || "Não foi possível cadastrar o ponto do índice.",
        { key: "index-series.save" },
      );
    }
  }

  async function loadCsv(file: File) {
    setCsvRows([]);
    setCsvErrors([]);
    setCsvName(file.name);
    const token = snackbar.getSessionToken();
    try {
      if (file.size > MAX_INDEX_CSV_BYTES) {
        throw Error("Arquivo CSV excede o limite de 20 MiB");
      }
      const table = csv(decodeStatement(await file.arrayBuffer()));
      if (!snackbar.isSessionCurrent(token)) return;
      const parsed = parseIndexSeriesCsv(table);
      setCsvRows(parsed.rows);
      setCsvErrors(parsed.errors);
    } catch (err) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = err instanceof Error ? err.message : String(err);
      snackbar.error(
        detail.trim() || "Não foi possível ler o CSV de séries de índices.",
        { key: "index-series.csv.load" },
      );
    }
  }

  async function importCsv() {
    const token = snackbar.getSessionToken();
    try {
      await execute({ type: "import_index_series", rows: csvRows });
      setCsvRows([]);
      setCsvErrors([]);
      setCsvName("");
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.success("Séries de índices importadas do CSV.", {
        key: "index-series.csv.import",
      });
    } catch (err) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = err instanceof Error ? err.message : String(err);
      snackbar.error(
        detail.trim() || "Não foi possível importar as séries do CSV.",
        {
          key: "index-series.csv.import",
          action: {
            label: "Tentar novamente",
            onClick: () => void importCsv(),
          },
        },
      );
    }
  }

  async function savePremise(e: React.FormEvent) {
    e.preventDefault();
    setPremiseError("");
    const raw = premise.trim();
    let bps: number | null = null;
    if (raw) {
      const n = Number(raw.replace(",", "."));
      if (!Number.isFinite(n)) {
        setPremiseError("Informe um percentual válido ao ano (ex.: 4,50).");
        return;
      }
      bps = Math.round(n * 100);
    }
    const current =
      (state.diagnosisSettings || []).find((s: Item) => s.id === "diagnosis-default") ||
      (state.diagnosisSettings || [])[0] ||
      {};
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "diagnosisSettings",
        item: { ...current, id: "diagnosis-default", manualInflationAnnualBps: bps },
      });
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.success("Premissa de inflação salva.", {
        key: "investment.premise.save",
      });
    } catch (err) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = err instanceof Error ? err.message : String(err);
      snackbar.error(
        detail.trim() || "Não foi possível salvar a premissa de inflação.",
        { key: "investment.premise.save" },
      );
    }
  }

  if (!analytics) {
    return (
      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h2>Analíticos de investimentos</h2>
            <p className="subtitle">
              Benchmarks, risco, concentração, liquidez, vencimentos e proventos
              sobre a sua visão.
            </p>
          </div>
        </div>
        <EmptyState title="Analíticos indisponíveis para este perfil.">
          Com o módulo de investimentos desligado, nada desta seção é calculado
          nem exibido. As séries de índices cadastradas aparecem abaixo quando
          o módulo está ativo.
        </EmptyState>
        <FundCompositionsManager
          compositions={state.fundCompositions || []}
          execute={execute}
        />
        <SeriesManager
          points={points}
          kind={kind}
          setKind={setKind}
          customName={customName}
          setCustomName={setCustomName}
          idxDate={idxDate}
          setIdxDate={setIdxDate}
          idxValue={idxValue}
          setIdxValue={setIdxValue}
          idxSource={idxSource}
          setIdxSource={setIdxSource}
          nameError={seriesNameError}
          savePoint={savePoint}
          csvName={csvName}
          csvRows={csvRows}
          csvErrors={csvErrors}
          loadCsv={loadCsv}
          importCsv={importCsv}
          execute={execute}
        />
      </div>
    );
  }

  const real = analytics.realReturn || {};
  const risk = analytics.risk || {};
  const concentration = analytics.concentration || {};
  const liquidity = analytics.liquidity || {};
  const calendar = analytics.calendar || {};
  const income = analytics.income || {};
  const taxation: Item = analytics.taxation || {};
  const lookThrough: Item = analytics.lookThrough || {};
  const geoDim: Item | undefined = concentration.dimensions?.geography;
  const geographyRows: Item[] = geoDim?.available
    ? (geoDim.groups || []).map((g: Item) => ({
        key: g.key,
        amountBrl: g.amountBrl,
        shareBps: g.shareBps,
      }))
    : Array.isArray(state.investmentDistributionByGeography)
      ? state.investmentDistributionByGeography.map((g: Item) => ({
          key: g.geography,
          amountBrl: g.amountBrl,
          shareBps: g.shareBps,
        }))
      : [];
  const concDims = concentration.dimensions || {};
  const concOrder: [string, string][] = [
    ["issuer", "Emissor"],
    ["custodian", "Custodiante"],
    ["assetClass", "Classe"],
    ["currency", "Moeda"],
  ];
  const calendarVisible: Item[] = (calendar.months || []).filter((m: Item) => m.count > 0);
  const bucketOrder = ["immediate", "upTo30", "upTo90", "atMaturity", "unknown"] as const;
  const inflationLabel =
    real.inflation?.source === "index_series"
      ? `Série IPCA (${real.inflation.baselineDate || "?"} → ${real.inflation.endDate || "?"})`
      : real.inflation?.source === "annual_premise"
        ? `Premissa manual de ${bpsPct(real.inflation.annualBps)} ao ano`
        : null;

  return (
    <div className="card section-space">
      <div className="panel-head">
        <div>
          <h2>Analíticos de investimentos</h2>
          <p className="subtitle">
            Benchmarks, retorno real, risco, concentração, liquidez,
            vencimentos, proventos, tributação estimada, geografia e
            sobreposição (look-through) — somente leitura, calculados sobre
            a sua visão em {String(analytics.asOf || "").split("-").reverse().join("/")} ·
            nada aqui altera saldos ou lançamentos.
          </p>
        </div>
        <Badge tone={analytics.available ? "positive" : "neutral"}>
          {analytics.available ? "Disponível" : "Sem dados"}
        </Badge>
      </div>

      <section aria-label="Benchmarks e retorno real">
        <h3>Benchmarks CDI/IPCA e retorno real</h3>
        <dl className="portfolio-indicator-grid">
          <BenchmarkCard bench={analytics.benchmarks?.portfolio?.cdi} />
          <BenchmarkCard bench={analytics.benchmarks?.portfolio?.ipca} />
          <div className="portfolio-indicator">
            <dt>Retorno real (IPCA)</dt>
            <dd>
              {real.available ? (
                <>
                  TWR {bpsPct(real.twrRealBps)}
                  <span className="cell-sub">
                    XIRR real {bpsPct(real.xirrRealBps)} · inflação:{" "}
                    {inflationLabel || "—"}
                  </span>
                </>
              ) : (
                <Unavailable reason={real.reason} />
              )}
            </dd>
          </div>
        </dl>
        {analytics.benchmarks?.criterion && (
          <p className="subtitle">{analytics.benchmarks.criterion}</p>
        )}
        {real.available && real.inflation?.source === "annual_premise" && real.inflation?.seriesReason && (
          <p className="subtitle">Série IPCA: {real.inflation.seriesReason}</p>
        )}
        {(analytics.benchmarks?.positions || []).length > 0 && (
          <TableWrap>
            <table className="list list--compact">
              <thead>
                <tr>
                  <th>Posição</th>
                  <th className="num">TWR</th>
                  <th className="num">Excesso vs CDI</th>
                  <th className="num">Excesso vs IPCA</th>
                </tr>
              </thead>
              <tbody>
                {analytics.benchmarks.positions.map((row: Item) => (
                  <tr key={row.investmentId}>
                    <td>
                      <span className="cell-primary">{row.name || row.investmentId}</span>
                      {row.symbol && <span className="cell-sub">{row.symbol}</span>}
                    </td>
                    <td className="num">{pct(row.twr)}</td>
                    <td className="num">
                      {row.benchmarks?.cdi?.available
                        ? bpsPct(row.benchmarks.cdi.excessBps)
                        : "Indisponível"}
                    </td>
                    <td className="num">
                      {row.benchmarks?.ipca?.available
                        ? bpsPct(row.benchmarks.ipca.excessBps)
                        : "Indisponível"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableWrap>
        )}
        {canManage && (
          <form onSubmit={savePremise}>
            <div className="form-grid">
              <div className="portfolio-field-group">
                <label className="field">
                  <span>Premissa manual de inflação (% ao ano)</span>
                  <NumericInput
                    format="percent"
                    value={premise}
                    onChange={(value) => {
                      setPremise(value);
                      setPremiseError("");
                    }}
                    placeholder="Sem premissa quando vazio"
                  />
                </label>
                <FieldError message={premiseError} />
              </div>
            </div>
            <p className="subtitle">
              Usada para deflacionar TWR/XIRR somente quando a série IPCA não
              cobre o período. Deixe vazio para remover a premissa.
            </p>
            <div className="portfolio-form-actions">
              <button type="submit" className="button secondary small">
                Salvar premissa de inflação
              </button>
            </div>
          </form>
        )}
      </section>

      <section aria-label="Risco volatilidade e drawdown">
        <h3>Risco: volatilidade e drawdown</h3>
        {risk.available ? (
          <>
            <dl className="portfolio-indicator-grid">
              <div className="portfolio-indicator">
                <dt>Volatilidade anualizada</dt>
                <dd>{bpsPct(risk.annualizedVolatilityBps)}</dd>
              </div>
              <div className="portfolio-indicator">
                <dt>Drawdown máximo</dt>
                <dd>
                  {bpsPct(risk.maxDrawdownBps)}
                  <span className="cell-sub">
                    pico {risk.peakMonth || "—"} → vale {risk.troughMonth || "—"}
                  </span>
                </dd>
              </div>
              <div className="portfolio-indicator">
                <dt>Observações mensais</dt>
                <dd>
                  {risk.observations}
                  <span className="cell-sub">mínimo de {risk.minObservations}</span>
                </dd>
              </div>
            </dl>
            <p className="subtitle">{risk.criterion}</p>
            {(risk.monthlyReturns || []).length > 0 && (
              <details>
                <summary>Retornos mensais ({risk.monthlyReturns.length})</summary>
                <TableWrap>
                  <table className="list list--compact">
                    <thead>
                      <tr>
                        <th>Mês</th>
                        <th className="num">Retorno</th>
                        <th className="num">Valor em BRL</th>
                      </tr>
                    </thead>
                    <tbody>
                      {risk.monthlyReturns.map((r: Item) => (
                        <tr key={r.month}>
                          <td>{r.month}</td>
                          <td className="num">{pct(r.returnRatio)}</td>
                          <td className="num">
                            <Money value={r.valueBrl} />
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </TableWrap>
              </details>
            )}
          </>
        ) : (
          <Unavailable reason={risk.reason} />
        )}
      </section>

      <section aria-label="Concentração">
        <h3>Concentração</h3>
        {concentration.available ? (
          <>
            {(concentration.alerts || []).length ? (
              <ul className="diagnosis-list" aria-label="Alertas de concentração">
                {concentration.alerts.map((alert: Item) => (
                  <li key={alert.id} className="diagnosis-dimension">
                    <span className="diagnosis-dimension-head">
                      <span className="diagnosis-dimension-label">{alert.message}</span>
                      <Badge tone={alert.severity === "critical" ? "negative" : "warning"}>
                        {alert.severity === "critical" ? "Crítico" : "Atenção"}
                      </Badge>
                    </span>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="subtitle">
                Nenhuma concentração acima dos limiares configurados.
              </p>
            )}
            <p className="subtitle">{concentration.criterion}</p>
            <div className="portfolio-distribution-grid">
              {concOrder.map(([key, fallbackLabel]) => {
                const dim = concDims[key];
                if (!dim) return null;
                return (
                  <section key={key}>
                    <h4>
                      {dim.label || fallbackLabel}
                      {dim.available ? (
                        <Badge
                          tone={
                            dim.status === "critical"
                              ? "negative"
                              : dim.status === "attention"
                                ? "warning"
                                : dim.status === "good"
                                  ? "positive"
                                  : "neutral"
                          }
                        >
                          HHI {dim.hhiBps ?? "—"} · top1 {bpsPct(dim.top1Bps)} · top3{" "}
                          {bpsPct(dim.top3Bps)}
                        </Badge>
                      ) : (
                        <Badge tone="neutral">Sem dados</Badge>
                      )}
                    </h4>
                    {dim.available ? (
                      <ul className="portfolio-distribution-list">
                        {dim.groups.map((g: Item) => (
                          <li key={g.key} className="portfolio-distribution-row">
                            <div className="portfolio-distribution-head">
                              <span>{g.key}</span>
                              <strong>
                                <Money value={g.amountBrl} /> ({bpsPct(g.shareBps)})
                              </strong>
                            </div>
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <Unavailable reason={dim.reason} />
                    )}
                  </section>
                );
              })}
            </div>
            {concentration.partial && (
              <Alert
                variant="warning"
                message={`Parcial: ${concentration.excludedWithoutQuote} posição(ões) sem cotação em BRL ficaram fora dos totais.`}
              />
            )}
          </>
        ) : (
          <Unavailable reason={concentration.reason} />
        )}
      </section>

      <section aria-label="Liquidez">
        <h3>Liquidez por prazo</h3>
        {liquidity.available ? (
          <>
            <TableWrap>
              <table className="list list--compact">
                <thead>
                  <tr>
                    <th>Prazo</th>
                    <th className="num">Quantidade</th>
                    <th className="num">Valor em BRL</th>
                  </tr>
                </thead>
                <tbody>
                  {bucketOrder.map((key) => {
                    const bucket = liquidity.buckets?.[key];
                    if (!bucket) return null;
                    return (
                      <tr key={key}>
                        <td>{bucket.label}</td>
                        <td className="num">{bucket.count}</td>
                        <td className="num">
                          <Money value={bucket.amountBrl} />
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </TableWrap>
            <p className="subtitle">
              Total classificado: <Money value={liquidity.liquidTotalBrl} /> ·
              imediato: <Money value={liquidity.immediateBrl} /> · sem
              classificação: <Money value={liquidity.unknownBrl} /> (
              {liquidity.unknownCount} posição(ões), fora do total) · caixa
              positivo (informativo): <Money value={liquidity.cashBrl} />
            </p>
            <p className="subtitle">{liquidity.criterion}</p>
          </>
        ) : (
          <Unavailable reason={liquidity.reason} />
        )}
      </section>

      <section aria-label="Calendário de vencimentos">
        <h3>Calendário de vencimentos (24 meses)</h3>
        {calendarVisible.length ? (
          <TableWrap>
            <table className="list list--compact">
              <thead>
                <tr>
                  <th>Mês</th>
                  <th className="num">Vencimentos de posições</th>
                  <th className="num">Dívidas</th>
                  <th className="num">Parcelas de financiamento</th>
                  <th className="num">Total</th>
                </tr>
              </thead>
              <tbody>
                {calendarVisible.map((m: Item) => (
                  <tr key={m.month}>
                    <td>
                      {m.label}
                      <details>
                        <summary>{m.count} item(ns)</summary>
                        <ul>
                          {m.items.map((item: Item, idx: number) => (
                            <li key={`${item.date}-${item.kind}-${idx}`}>
                              {item.date} · {item.title} ·{" "}
                              {item.amountBrl != null ? (
                                <Money value={item.amountBrl} />
                              ) : (
                                "valor pendente"
                              )}
                              {item.overdue ? " · vencido" : ""}
                            </li>
                          ))}
                        </ul>
                      </details>
                    </td>
                    <td className="num">
                      <Money value={m.investmentMaturitiesBrl} />
                    </td>
                    <td className="num">
                      <Money value={m.liabilitiesBrl} />
                    </td>
                    <td className="num">
                      <Money value={m.loanInstallmentsBrl} />
                    </td>
                    <td className="num">
                      <Money value={m.totalBrl} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableWrap>
        ) : (
          <EmptyState
            className="portfolio-empty--compact"
            title="Nenhum vencimento nos próximos 24 meses."
          >
            Vencimentos de posições, dívidas com data e parcelas de
            financiamento aparecerão aqui.
          </EmptyState>
        )}
        <p className="subtitle">{calendar.criterion}</p>
      </section>

      <section aria-label="Proventos recebidos">
        <h3>Proventos recebidos</h3>
        {income.available ? (
          <>
            <p className="subtitle">
              Total recebido: <Money value={income.totalBrl} /> em{" "}
              {income.count} lançamento(s)
              {income.partial
                ? ` · parcial: ${income.excludedWithoutQuote} sem conversão para BRL fora do total`
                : ""}
              .
            </p>
            <TableWrap>
              <table className="list list--compact">
                <thead>
                  <tr>
                    <th>Ativo</th>
                    <th className="num">Recebido</th>
                    <th className="num">Yield sobre custo</th>
                    <th>Período</th>
                  </tr>
                </thead>
                <tbody>
                  {(income.byInvestment || []).map((row: Item) => (
                    <tr key={row.investmentId}>
                      <td>
                        <span className="cell-primary">
                          {row.name || row.investmentId}
                        </span>
                        {row.symbol && <span className="cell-sub">{row.symbol}</span>}
                      </td>
                      <td className="num">
                        <Money value={row.totalBrl} />
                      </td>
                      <td className="num">
                        {row.yieldOnCostBps != null ? (
                          bpsPct(row.yieldOnCostBps)
                        ) : (
                          <span title={row.yieldReason || undefined}>
                            Indisponível
                          </span>
                        )}
                      </td>
                      <td>
                        {row.firstDate || "—"} → {row.lastDate || "—"}
                        {row.yieldReason && row.yieldOnCostBps == null
                          ? ` · ${row.yieldReason}`
                          : ""}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableWrap>
            <p className="subtitle">
              Por mês:{" "}
              {(income.byMonth || [])
                .map((r: Item) => `${r.month}: ${(r.totalBrl / 100).toLocaleString("pt-BR", { style: "currency", currency: "BRL" })} (${r.count})`)
                .join(" · ") || "—"}
            </p>
            <p className="subtitle">
              Por ano:{" "}
              {(income.byYear || [])
                .map((r: Item) => `${r.year}: ${(r.totalBrl / 100).toLocaleString("pt-BR", { style: "currency", currency: "BRL" })} (${r.count})`)
                .join(" · ") || "—"}
            </p>
            <p className="subtitle">{income.criterion}</p>
          </>
        ) : (
          <Unavailable reason={income.reason} />
        )}
      </section>

      <section aria-label="Tributação e rentabilidade líquida estimada">
        <h3>Tributação e rentabilidade líquida (estimativa)</h3>
        <p className="subtitle">
          {taxation.label ||
            "Estimativa de rentabilidade líquida — não é valor garantido nem cálculo fiscal."}
        </p>
        {(taxation.positions || []).length ? (
          <>
            {taxation.portfolio?.available ? (
              <p className="subtitle">
                Carteira (estimativa): ganho líquido{" "}
                <Money value={taxation.portfolio.netGainCents} /> · TWR
                líquido {bpsPct(taxation.portfolio.netTwrBps)} · imposto
                estimado <Money value={taxation.portfolio.estimatedTaxCents} />
                .
              </p>
            ) : (
              <Unavailable reason={taxation.portfolio?.reason || taxation.reason} />
            )}
            {(taxation.warnings || []).length > 0 && (
              <ul className="diagnosis-list" aria-label="Alertas de tributação">
                {taxation.warnings.map((w: Item) => (
                  <li key={w.investmentId} className="diagnosis-dimension">
                    <span className="diagnosis-dimension-head">
                      <span className="diagnosis-dimension-label">
                        {w.name || w.symbol || w.investmentId}: {w.message}
                      </span>
                      <Badge tone="warning">Tributação</Badge>
                    </span>
                  </li>
                ))}
              </ul>
            )}
            <TableWrap>
              <table className="list list--compact">
                <thead>
                  <tr>
                    <th>Posição</th>
                    <th>Regime</th>
                    <th className="num">Alíquota</th>
                    <th className="num">Ganho bruto</th>
                    <th className="num">Imposto estimado</th>
                    <th className="num">Ganho líquido estimado</th>
                    <th className="num">TWR líquido estimado</th>
                    <th>Última atualização</th>
                  </tr>
                </thead>
                <tbody>
                  {taxation.positions.map((row: Item) => (
                    <tr key={row.investmentId}>
                      <td>
                        <span className="cell-primary">
                          {row.name || row.investmentId}
                        </span>
                        {row.symbol && <span className="cell-sub">{row.symbol}</span>}
                        {!row.available && row.reason && (
                          <span className="cell-sub">{row.reason}</span>
                        )}
                      </td>
                      <td>
                        {row.taxRegime === "exempt"
                          ? "Isento"
                          : row.taxRegime === "taxable"
                            ? "Tributável"
                            : "Desconhecido"}
                        {row.taxationNotes && (
                          <span className="cell-sub">{row.taxationNotes}</span>
                        )}
                      </td>
                      <td className="num">{bpsPct(row.taxRateBps)}</td>
                      <td className="num">
                        {row.grossGainCents != null ? (
                          <Money value={row.grossGainCents} />
                        ) : (
                          "Indisponível"
                        )}
                      </td>
                      <td className="num">
                        {row.estimatedTaxCents != null ? (
                          <Money value={row.estimatedTaxCents} />
                        ) : (
                          "Indisponível"
                        )}
                      </td>
                      <td className="num">
                        {row.netGainCents != null ? (
                          <Money value={row.netGainCents} />
                        ) : (
                          "Indisponível"
                        )}
                      </td>
                      <td className="num">{bpsPct(row.netTwrBps)}</td>
                      <td>
                        {row.lastUpdateDate || "não informada"} · origem:{" "}
                        {row.lastUpdateSource || "não informada"}
                        {row.lastUpdateUpdatedAt && (
                          <span className="cell-sub">
                            registrado em{" "}
                            {String(row.lastUpdateUpdatedAt).slice(0, 10)}
                          </span>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableWrap>
            <p className="subtitle">{taxation.criterion}</p>
          </>
        ) : (
          <Unavailable reason={taxation.reason} />
        )}
      </section>

      <section aria-label="Exposição geográfica">
        <h3>Exposição geográfica</h3>
        {geographyRows.length ? (
          <ul className="portfolio-distribution-list">
            {geographyRows.map((g: Item) => (
              <li key={g.key} className="portfolio-distribution-row">
                <div className="portfolio-distribution-head">
                  <span>{g.key}</span>
                  <strong>
                    {g.amountBrl == null ? (
                      "Indisponível"
                    ) : (
                      <>
                        <Money value={g.amountBrl} /> ({bpsPct(g.shareBps)})
                      </>
                    )}
                  </strong>
                </div>
              </li>
            ))}
          </ul>
        ) : (
          <Unavailable reason="Nenhum investimento visível para distribuir por geografia." />
        )}
        <p className="subtitle">
          Campo `geography` declarado por posição; ausência vira o grupo
          explícito “Não informado” (nunca um país presumido).
        </p>
      </section>

      <section aria-label="Análise de sobreposição (look-through)">
        <h3>Análise de sobreposição (look-through)</h3>
        {lookThrough.available ? (
          <>
            <p className="subtitle">
              Parcela coberta por composições cadastradas:{" "}
              <Money value={lookThrough.coveredBrl} /> (
              {bpsPct(lookThrough.coverageBpsOfInvestments)} dos investimentos
              em BRL)
              {lookThrough.unmatchedBrl > 0 &&
                ` · sem composição: `}
              {lookThrough.unmatchedBrl > 0 && (
                <Money value={lookThrough.unmatchedBrl} />
              )}
              {lookThrough.partial ? " · parcial" : ""}. Data-base das
              composições e origem aparecem por fundo abaixo.
            </p>
            <TableWrap>
              <table className="list list--compact">
                <thead>
                  <tr>
                    <th>Fundo</th>
                    <th>Composição</th>
                    <th className="num">Cobertura</th>
                    <th className="num">Valor coberto</th>
                  </tr>
                </thead>
                <tbody>
                  {(lookThrough.funds || []).map((f: Item) => (
                    <tr key={f.investmentId}>
                      <td>
                        <span className="cell-primary">
                          {f.symbol || f.name || f.investmentId}
                        </span>
                        {f.symbol && f.name && (
                          <span className="cell-sub">{f.name}</span>
                        )}
                      </td>
                      <td>
                        {f.compositionFound
                          ? `${f.compositionAsOf || "—"} · ${f.compositionSource || "origem não informada"}`
                          : (f.reason || "Indisponível")}
                      </td>
                      <td className="num">
                        {f.compositionFound
                          ? bpsPct(f.coveredBps)
                          : "Indisponível"}
                      </td>
                      <td className="num">
                        <Money value={f.coveredBrl} emptyLabel="Indisponível" />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableWrap>

            <h4>Sobreposição entre fundos</h4>
            {(lookThrough.overlapMatrix?.pairs || []).length ? (
              <TableWrap>
                <table className="list list--compact">
                  <thead>
                    <tr>
                      <th>Par de fundos</th>
                      <th className="num">Sobreposição</th>
                      <th className="num">Ativos em comum</th>
                    </tr>
                  </thead>
                  <tbody>
                    {lookThrough.overlapMatrix.pairs.map((p: Item) => (
                      <tr
                        key={`${p.aInvestmentId}-${p.bInvestmentId}`}
                      >
                        <td>
                          {p.aSymbol} × {p.bSymbol}
                        </td>
                        <td className="num">{bpsPct(p.overlapBps)}</td>
                        <td className="num">{p.commonHoldings}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </TableWrap>
            ) : (
              <p className="subtitle">
                Sobreposição indisponível: menos de dois fundos cobertos por
                composições.
              </p>
            )}
            <p className="subtitle">
              {lookThrough.overlapMatrix?.criterion}
            </p>

            {lookThrough.diversification?.available ? (
              <dl className="portfolio-indicator-grid">
                <div className="portfolio-indicator">
                  <dt>HHI dos ativos (parcela coberta)</dt>
                  <dd>{lookThrough.diversification.hhiBps ?? "—"}</dd>
                </div>
                <div className="portfolio-indicator">
                  <dt>Ativos efetivos</dt>
                  <dd>
                    {lookThrough.diversification.effectiveHoldings != null
                      ? Number(
                          lookThrough.diversification.effectiveHoldings,
                        ).toFixed(2).replace(".", ",")
                      : "—"}
                    <span className="cell-sub">
                      de {lookThrough.diversification.holdingsCount}{" "}
                      ativo(s) consolidados
                    </span>
                  </dd>
                </div>
                <div className="portfolio-indicator">
                  <dt>Top 1 / Top 3 / Top 10 (coberto)</dt>
                  <dd>
                    {bpsPct(lookThrough.diversification.top1Bps)} /{" "}
                    {bpsPct(lookThrough.diversification.top3Bps)} /{" "}
                    {bpsPct(lookThrough.diversification.top10Bps)}
                  </dd>
                </div>
              </dl>
            ) : (
              <Unavailable reason={lookThrough.diversification?.reason} />
            )}

            <h4>Maiores exposições econômicas</h4>
            <TableWrap>
              <table className="list list--compact">
                <thead>
                  <tr>
                    <th>Ativo</th>
                    <th>País</th>
                    <th>Moeda</th>
                    <th>Setor</th>
                    <th className="num">Valor</th>
                    <th className="num">% da parcela coberta</th>
                  </tr>
                </thead>
                <tbody>
                  {(lookThrough.topHoldings || []).slice(0, 25).map((h: Item) => (
                    <tr key={h.ticker}>
                      <td>
                        <span className="cell-primary">{h.ticker}</span>
                        {h.name && <span className="cell-sub">{h.name}</span>}
                      </td>
                      <td>{h.country}</td>
                      <td>{h.currency}</td>
                      <td>{h.sector}</td>
                      <td className="num">
                        <Money value={h.amountBrl} />
                      </td>
                      <td className="num">{bpsPct(h.shareOfCoveredBps)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableWrap>

            <div className="portfolio-distribution-grid">
              {(
                [
                  ["byCountry", "Por país"],
                  ["byCurrency", "Por moeda"],
                  ["bySector", "Por setor"],
                ] as [string, string][]
              ).map(([key, label]) => (
                <section key={key}>
                  <h4>{label}</h4>
                  {(lookThrough[key] || []).length ? (
                    <ul className="portfolio-distribution-list">
                      {lookThrough[key].map((g: Item) => (
                        <li key={g.key} className="portfolio-distribution-row">
                          <div className="portfolio-distribution-head">
                            <span>{g.key}</span>
                            <strong>
                              <Money value={g.amountBrl} /> (
                              {bpsPct(g.shareOfCoveredBps)})
                            </strong>
                          </div>
                        </li>
                      ))}
                    </ul>
                  ) : (
                    <Unavailable reason="sem exposição coberta" />
                  )}
                </section>
              ))}
            </div>
            <p className="subtitle">{lookThrough.criterion}</p>
            {(lookThrough.limitations || []).length > 0 && (
              <ul className="subtitle">
                {lookThrough.limitations.map((lim: string) => (
                  <li key={lim}>{lim}</li>
                ))}
              </ul>
            )}
          </>
        ) : (
          <>
            <Unavailable reason={lookThrough.reason} />
            {(lookThrough.funds || []).length > 0 && (
              <ul className="subtitle">
                {lookThrough.funds.map((f: Item) => (
                  <li key={f.investmentId}>
                    {f.symbol || f.name || f.investmentId}: {f.reason}
                  </li>
                ))}
              </ul>
            )}
          </>
        )}
      </section>

      <FundCompositionsManager
        compositions={state.fundCompositions || []}
        execute={execute}
      />

      <SeriesManager
        points={points}
        kind={kind}
        setKind={setKind}
        customName={customName}
        setCustomName={setCustomName}
        idxDate={idxDate}
        setIdxDate={setIdxDate}
        idxValue={idxValue}
        setIdxValue={setIdxValue}
        idxSource={idxSource}
        setIdxSource={setIdxSource}
        nameError={seriesNameError}
        savePoint={savePoint}
        csvName={csvName}
        csvRows={csvRows}
        csvErrors={csvErrors}
        loadCsv={loadCsv}
        importCsv={importCsv}
        execute={execute}
      />
    </div>
  );
}

function FundCompositionsManager({
  compositions,
  execute,
}: {
  compositions: FundComposition[];
  execute: (a: Item) => Promise<void>;
}) {
  const [symbol, setSymbol] = useState("");
  const [asOf, setAsOf] = useState(localDate());
  const [compSource, setCompSource] = useState("manual");
  const [holdingsText, setHoldingsText] = useState("");
  const [symbolError, setSymbolError] = useState("");
  const [holdingsError, setHoldingsError] = useState("");
  const [csvComps, setCsvComps] = useState<FundCompositionCsvRow[]>([]);
  const [csvErrors, setCsvErrors] = useState<{ line: number; message: string }[]>([]);
  const [csvName, setCsvName] = useState("");
  const snackbar = useSnackbar();

  const sorted = [...compositions].sort((a, b) =>
    `${a.symbol || ""}|${b.asOf || ""}`.localeCompare(
      `${b.symbol || ""}|${a.asOf || ""}`,
    ),
  );

  async function saveManual(e: React.FormEvent) {
    e.preventDefault();
    setSymbolError("");
    setHoldingsError("");
    const cleanSymbol = symbol.trim().toUpperCase();
    if (!SYMBOL_PATTERN.test(cleanSymbol)) {
      setSymbolError("Símbolo do fundo inválido (1 a 20 caracteres).");
      return;
    }
    const parsed = parseFundHoldingsText(holdingsText);
    if (parsed.errors.length) {
      setHoldingsError(
        parsed.errors.map((err) => `Linha ${err.line}: ${err.message}`).join(" "),
      );
      return;
    }
    if (!parsed.holdings.length) {
      setHoldingsError("Informe ao menos uma posição na composição.");
      return;
    }
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "fundCompositions",
        item: {
          symbol: cleanSymbol,
          asOf,
          source: compSource.trim() || "manual",
          holdings: parsed.holdings,
        },
      });
      setHoldingsText("");
      setSymbol("");
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.success("Composição cadastrada.", {
        key: "fund-composition.save",
      });
    } catch (err) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = err instanceof Error ? err.message : String(err);
      snackbar.error(
        detail.trim() || "Não foi possível cadastrar a composição.",
        { key: "fund-composition.save" },
      );
    }
  }

  async function loadCsvFile(file: File) {
    setCsvComps([]);
    setCsvErrors([]);
    setCsvName(file.name);
    const token = snackbar.getSessionToken();
    try {
      if (file.size > MAX_INDEX_CSV_BYTES) {
        throw Error("Arquivo CSV excede o limite de 20 MiB");
      }
      const table = csv(decodeStatement(await file.arrayBuffer()));
      if (!snackbar.isSessionCurrent(token)) return;
      const parsed = parseFundCompositionCsv(table);
      setCsvComps(parsed.compositions);
      setCsvErrors(parsed.errors);
    } catch (err) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = err instanceof Error ? err.message : String(err);
      snackbar.error(
        detail.trim() || "Não foi possível ler o CSV de composições.",
        { key: "fund-composition.csv.load" },
      );
    }
  }

  async function importCsv() {
    const token = snackbar.getSessionToken();
    try {
      await execute({ type: "import_fund_compositions", rows: csvComps });
      setCsvComps([]);
      setCsvErrors([]);
      setCsvName("");
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.success("Composições importadas do CSV.", {
        key: "fund-composition.csv.import",
      });
    } catch (err) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = err instanceof Error ? err.message : String(err);
      snackbar.error(
        detail.trim() || "Não foi possível importar as composições do CSV.",
        {
          key: "fund-composition.csv.import",
          action: {
            label: "Tentar novamente",
            onClick: () => void importCsv(),
          },
        },
      );
    }
  }

  async function removeComposition(comp: FundComposition) {
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "delete",
        collection: "fundCompositions",
        id: comp.id,
      });
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.success("Composição excluída.", {
        key: "fund-composition.delete",
      });
    } catch (err) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = err instanceof Error ? err.message : String(err);
      snackbar.error(
        detail.trim() || "Não foi possível excluir a composição.",
        {
          key: "fund-composition.delete",
          action: {
            label: "Tentar novamente",
            onClick: () => void removeComposition(comp),
          },
        },
      );
    }
  }

  return (
    <section aria-label="Composições de fundos (look-through)">
      <h3>Composições de fundos (look-through)</h3>
      <p className="subtitle">
        Cadastre a composição de fundos e ETFs que você detém (ex.: WRLD11,
        VT, AVUV, AVDV e similares) para ativar a exposição econômica
        consolidada e a sobreposição acima. Sem composição cadastrada para
        o símbolo, o look-through fica indisponível com o motivo — nenhum
        número é presumido. A soma dos pesos não pode passar de 100%; o
        restante é tratado como parcela não detalhada.
      </p>
      <form onSubmit={saveManual}>
        <div className="form-grid form-grid--three">
          <div className="portfolio-field-group">
            <label className="field">
              <span>Símbolo do fundo</span>
              <input
                required
                value={symbol}
                onChange={(e) => {
                  setSymbol(e.target.value);
                  setSymbolError("");
                }}
                placeholder="Ex.: WRLD11"
              />
            </label>
            <FieldError message={symbolError} />
          </div>
          <label className="field">
            <span>Data-base da composição</span>
            <input
              required
              type="date"
              value={asOf}
              onChange={(e) => setAsOf(e.target.value)}
            />
          </label>
          <label className="field">
            <span>Origem da composição</span>
            <input
              value={compSource}
              onChange={(e) => setCompSource(e.target.value)}
            />
          </label>
          <div className="portfolio-field-group">
            <label className="field">
              <span>Posições (uma por linha)</span>
              <textarea
                aria-label="Posições (uma por linha)"
                value={holdingsText}
                onChange={(e) => {
                  setHoldingsText(e.target.value);
                  setHoldingsError("");
                }}
                placeholder={"AAPL;Apple;25,5;Estados Unidos;USD;Tecnologia\nMSFT;Microsoft;20;Estados Unidos;USD;Tecnologia"}
                rows={5}
              />
            </label>
            <FieldError message={holdingsError} />
          </div>
        </div>
        <p className="subtitle">
          Formato por linha: <code>ticker;nome;peso%;país;moeda;setor</code>{" "}
          (nome, país, moeda e setor são opcionais; separador `;`).
        </p>
        <div className="portfolio-form-actions">
          <button type="submit" className="button secondary small">
            Cadastrar composição
          </button>
        </div>
      </form>

      <div className="form-grid">
        <label className="field">
          <span>Arquivo CSV de composições</span>
          <input
            type="file"
            accept=".csv,text/csv"
            aria-label="Arquivo CSV de composições"
            onChange={(e) => {
              const file = e.target.files?.[0];
              e.target.value = "";
              if (file) void loadCsvFile(file);
            }}
          />
        </label>
      </div>
      <p className="subtitle">
        Formato: cabeçalho{" "}
        <code>symbol;asOf;source;ticker;name;weightBps;country;currency;sector</code>{" "}
        (uma linha por ativo; `weightBps` inteiro em bps — 250 = 2,5%). Mesmo
        símbolo+data-base atualiza a composição. Limite de{" "}
        {MAX_INDEX_CSV_ROWS.toLocaleString("pt-BR")} linhas e 20 MiB, sem rede.
      </p>
      {csvName && (
        <p className="subtitle">
          {csvName}: {csvComps.length} composição(ões) válida(s)
          {csvErrors.length ? ` · ${csvErrors.length} erro(s) por linha` : ""}
        </p>
      )}
      {csvErrors.length > 0 && (
        <ul className="subtitle" aria-label="Erros do CSV de composições">
          {csvErrors.slice(0, 20).map((err) => (
            <li key={`${err.line}-${err.message}`}>
              Linha {err.line}: {err.message}
            </li>
          ))}
        </ul>
      )}
      <div className="portfolio-form-actions">
        <button
          type="button"
          className="button secondary small"
          disabled={!csvComps.length || csvErrors.length > 0}
          onClick={() => void importCsv()}
        >
          Importar composições do CSV
        </button>
      </div>

      {sorted.length ? (
        <TableWrap>
          <table className="list list--compact">
            <thead>
              <tr>
                <th>Fundo</th>
                <th>Data-base</th>
                <th>Origem</th>
                <th className="num">Posições</th>
                <th className="num">Soma dos pesos</th>
                <th>Ação</th>
              </tr>
            </thead>
            <tbody>
              {sorted.map((comp) => {
                const sum = (comp.holdings || []).reduce(
                  (acc, h) => acc + Number(h.weightBps || 0),
                  0,
                );
                return (
                  <tr key={comp.id}>
                    <td>{comp.symbol}</td>
                    <td>{comp.asOf}</td>
                    <td>{comp.source || "manual"}</td>
                    <td className="num">{comp.holdings?.length ?? 0}</td>
                    <td className="num">{bpsPct(sum)}</td>
                    <td>
                      <button
                        type="button"
                        className="button secondary small"
                        aria-label={`Apagar composição ${comp.symbol} em ${comp.asOf}`}
                        onClick={() => void removeComposition(comp)}
                      >
                        Apagar
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableWrap>
      ) : (
        <EmptyState
          className="portfolio-empty--compact"
          title="Nenhuma composição cadastrada."
        >
          Cadastre manualmente ou importe um CSV para ativar a exposição
          econômica (look-through) das suas posições.
        </EmptyState>
      )}
    </section>
  );
}

function SeriesManager(props: {
  points: IndexSeriesPoint[];
  kind: string;
  setKind: (v: string) => void;
  customName: string;
  setCustomName: (v: string) => void;
  idxDate: string;
  setIdxDate: (v: string) => void;
  idxValue: string;
  setIdxValue: (v: string) => void;
  idxSource: string;
  setIdxSource: (v: string) => void;
  nameError: string;
  savePoint: (e: React.FormEvent) => Promise<void>;
  csvName: string;
  csvRows: IndexCsvRow[];
  csvErrors: { line: number; message: string }[];
  loadCsv: (f: File) => Promise<void>;
  importCsv: () => Promise<void>;
  execute: (a: Item) => Promise<void>;
}) {
  const snackbar = useSnackbar();
  async function removePoint(point: IndexSeriesPoint) {
    const token = snackbar.getSessionToken();
    try {
      await props.execute({
        type: "delete",
        collection: "indexSeries",
        id: point.id,
      });
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.success("Ponto do índice excluído.", {
        key: "index-series.delete",
      });
    } catch (err) {
      if (!snackbar.isSessionCurrent(token)) return;
      const detail = err instanceof Error ? err.message : String(err);
      snackbar.error(
        detail.trim() || "Não foi possível excluir o ponto do índice.",
        {
          key: "index-series.delete",
          action: {
            label: "Tentar novamente",
            onClick: () => void removePoint(point),
          },
        },
      );
    }
  }
  return (
    <section aria-label="Séries de índices">
      <h3>Séries de índices (CDI, IPCA e outros)</h3>
      <p className="subtitle">
        Cadastre o nível do índice em cada data (ex.: 100 em janeiro, 110 em
        dezembro = +10% no período). O retorno acumulado do benchmark é
        fim ÷ base − 1, conferível à mão.
      </p>
      <form onSubmit={props.savePoint}>
        <div className="form-grid form-grid--three">
          <label className="field">
            <span>Tipo da série</span>
            <select value={props.kind} onChange={(e) => props.setKind(e.target.value)}>
              <option value="cdi">CDI</option>
              <option value="ipca">IPCA</option>
              <option value="other">Outro índice</option>
            </select>
          </label>
          {props.kind === "other" && (
            <div className="portfolio-field-group">
              <label className="field">
                <span>Nome personalizado da série</span>
                <input
                  required
                  value={props.customName}
                  onChange={(e) => props.setCustomName(e.target.value)}
                />
              </label>
              <FieldError message={props.nameError} />
            </div>
          )}
          <label className="field">
            <span>Data do ponto</span>
            <input
              required
              type="date"
              value={props.idxDate}
              onChange={(e) => props.setIdxDate(e.target.value)}
            />
          </label>
          <label className="field">
            <span>Valor do índice (nível)</span>
            <NumericInput
              format="decimal"
              decimals={8}
              required
              value={props.idxValue}
              onChange={props.setIdxValue}
              placeholder="Ex.: 110,25"
            />
          </label>
          <label className="field">
            <span>Origem da série</span>
            <input
              value={props.idxSource}
              onChange={(e) => props.setIdxSource(e.target.value)}
            />
          </label>
        </div>
        <div className="portfolio-form-actions">
          <button type="submit" className="button secondary small">
            Cadastrar ponto do índice
          </button>
        </div>
      </form>

      <div className="form-grid">
        <label className="field">
          <span>Arquivo CSV de séries de índices</span>
          <input
            type="file"
            accept=".csv,text/csv"
            aria-label="Arquivo CSV de séries de índices"
            onChange={(e) => {
              const file = e.target.files?.[0];
              e.target.value = "";
              if (file) void props.loadCsv(file);
            }}
          />
        </label>
      </div>
      <p className="subtitle">
        Formato: cabeçalho <code>name;date;value;kind;source</code> (valor é o
        nível do índice; datas AAAA-MM-DD ou DD/MM/AAAA). Pontos já cadastrados
        com mesmo nome e data são atualizados. Limite de{" "}
        {MAX_INDEX_CSV_ROWS.toLocaleString("pt-BR")} linhas e 20 MiB, sem rede.
      </p>
      {props.csvName && (
        <p className="subtitle">
          {props.csvName}: {props.csvRows.length} pontos válidos
          {props.csvErrors.length
            ? ` · ${props.csvErrors.length} erro(s) por linha`
            : ""}
        </p>
      )}
      {props.csvErrors.length > 0 && (
        <ul className="subtitle" aria-label="Erros do CSV de índices">
          {props.csvErrors.slice(0, 20).map((err) => (
            <li key={`${err.line}-${err.message}`}>
              Linha {err.line}: {err.message}
            </li>
          ))}
        </ul>
      )}
      <div className="portfolio-form-actions">
        <button
          type="button"
          className="button secondary small"
          disabled={!props.csvRows.length || props.csvErrors.length > 0}
          onClick={() => void props.importCsv()}
        >
          Importar séries do CSV
        </button>
      </div>

      {props.points.length ? (
        <TableWrap>
          <table className="list list--compact">
            <thead>
              <tr>
                <th>Série</th>
                <th>Tipo</th>
                <th>Data</th>
                <th className="num">Nível</th>
                <th>Origem</th>
                <th>Ação</th>
              </tr>
            </thead>
            <tbody>
              {props.points.map((point) => (
                <tr key={point.id}>
                  <td>{point.name}</td>
                  <td>{point.kind}</td>
                  <td>{point.date}</td>
                  <td className="num">{String(point.value)}</td>
                  <td>{point.source || "manual"}</td>
                  <td>
                    <button
                      type="button"
                      className="button secondary small"
                      aria-label={`Apagar ponto ${point.name} em ${point.date}`}
                      onClick={() => void removePoint(point)}
                    >
                      Apagar
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableWrap>
      ) : (
        <EmptyState
          className="portfolio-empty--compact"
          title="Nenhum ponto de índice cadastrado."
        >
          Cadastre CDI/IPCA manualmente ou importe um CSV para comparar a
          carteira com os benchmarks.
        </EmptyState>
      )}
    </section>
  );
}
