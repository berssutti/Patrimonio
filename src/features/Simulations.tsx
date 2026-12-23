import "./simulations.css";
import React, { useState } from "react";
import {
  CalendarClock,
  Calculator,
  Play,
  Scale,
  Target,
  TrendingUp,
} from "lucide-react";
import type { Snapshot } from "../contract";
import { cents, localDate } from "../values";
import { NumericInput } from "../numeric";
import { Badge, EmptyState, Money, TableWrap, cx } from "../ui";
import { Alert } from "../components/Snackbar";
import {
  type Item,
  asRecord,
  parseMoney,
  pickNumber,
  SaveScenarioForm,
  stringArray,
  stringsFrom,
} from "./planning/simulatorShared";

/**
 * Contrato esperado com o backend (somente leitura):
 *
 * Entrada enviada por esta tela:
 * {
 *   type: "simulate",
 *   parameters: {
 *     initialAmount: number,       // centavos, inteiro >= 0
 *     monthlyContribution: number, // centavos, inteiro >= 0
 *     months: number,              // inteiro >= 1
 *     annualReturnBps: number,     // pontos-base ao ano (10000 = 100%)
 *     annualInflationBps: number   // pontos-base ao ano (10000 = 100%)
 *   }
 * }
 *
 * Resposta preferencial:
 * {
 *   parameters?: SimulationParameters,
 *   finalNominalBalance?: number,  // centavos
 *   finalRealBalance?: number,     // centavos, poder de compra atual
 *   totalContributions?: number,   // centavos acumulados
 *   totalEarnings?: number,        // centavos acumulados
 *   yearly: Array<{
 *     year: number,
 *     nominalBalance: number,      // centavos
 *     realBalance: number,         // centavos
 *     totalContributions?: number,
 *     totalEarnings?: number
 *   }>,
 *   assumptions?: string[],
 *   limitations?: string[]
 * }
 *
 * A normalização abaixo tolera embrulhos `simulation`/`result`/`data` e
 * aliases usuais de série (`years`, `series`, `points`, `monthly`...) e de
 * campos (`balance`, `nominal`, `real`...). Nenhum valor financeiro é
 * calculado aqui: montantes, taxas e inflação já vêm resolvidos do backend;
 * esta tela apenas converte unidades de entrada/saída e escala o gráfico.
 */
export type SimulationParameters = {
  initialAmount: number;
  monthlyContribution: number;
  months: number;
  annualReturnBps: number;
  annualInflationBps: number;
};

export type SimulationPoint = {
  year: number;
  label: string;
  nominal?: number;
  real?: number;
  contributions?: number;
  earnings?: number;
};

export type SimulationResult = {
  parameters: SimulationParameters;
  finalNominal?: number;
  finalReal?: number;
  totalContributions?: number;
  totalEarnings?: number;
  points: SimulationPoint[];
  assumptions: string[];
  limitations: string[];
};

export type SimulationsProps = {
  /** Snapshot completo (contract.ts), lido apenas para objetivos/sugestões. */
  state: Snapshot | Record<string, any>;
  /** Callback read-only: envia a action e devolve a resposta do backend. */
  simulate: (action: any) => Promise<any>;
  /**
   * Gravação opcional (Fase 5.3): quando presente, o resultado do cenário
   * base pode ser salvo em `scenarios` pelo formulário “Salvar cenário”.
   * Sem ela (testes isolados), a tela continua apenas simulando.
   */
  execute?: (action: any) => Promise<any>;
};


type ScenarioDraft = {
  initialAmount: string;
  monthlyContribution: string;
  years: string;
  extraMonths: string;
  annualReturn: string;
  annualInflation: string;
};
type ScenarioKey = keyof ScenarioDraft;

const money = (v: number | null | undefined) =>
  v == null || !Number.isFinite(v)
    ? "—"
    : new Intl.NumberFormat("pt-BR", {
        style: "currency",
        currency: "BRL",
      }).format(v / 100);

const percent = (bps: number) =>
  new Intl.NumberFormat("pt-BR", {
    style: "percent",
    maximumFractionDigits: 2,
  }).format(bps / 10000);

function parsePercentToBps(value: string, label: string): number {
  let bps: number;
  try {
    // cents() lê "10,5"/"10.5" como 1050; para percentuais, 1050 = 10,50%.
    bps = cents(value);
  } catch {
    throw new Error(
      `${label}: informe um percentual com até duas casas decimais.`,
    );
  }
  if (bps < -10000 || bps > 100000)
    throw new Error(`${label}: informe um percentual entre -100% e 1000%.`);
  return bps;
}

function parseInteger(
  value: string,
  label: string,
  min: number,
  max: number,
): number {
  const n = Number(String(value).trim());
  if (String(value).trim() === "" || !Number.isInteger(n) || n < min || n > max)
    throw new Error(`${label}: informe um inteiro entre ${min} e ${max}.`);
  return n;
}

function toParameters(
  draft: ScenarioDraft,
  label: string,
): SimulationParameters {
  const years = parseInteger(draft.years, `${label} — Horizonte (anos)`, 0, 50);
  const extraMonths = parseInteger(
    draft.extraMonths,
    `${label} — Meses adicionais`,
    0,
    11,
  );
  const months = years * 12 + extraMonths;
  if (months < 1 || months > 600)
    throw new Error(`${label}: o horizonte deve ficar entre 1 mês e 50 anos.`);
  return {
    initialAmount: parseMoney(
      draft.initialAmount,
      `${label} — Capital inicial (R$)`,
    ),
    monthlyContribution: parseMoney(
      draft.monthlyContribution,
      `${label} — Aporte mensal (R$)`,
    ),
    months,
    annualReturnBps: parsePercentToBps(
      draft.annualReturn,
      `${label} — Retorno anual (% ao ano)`,
    ),
    annualInflationBps: parsePercentToBps(
      draft.annualInflation,
      `${label} — Inflação anual (% ao ano)`,
    ),
  };
}

const NOMINAL_KEYS = [
  "nominalBalance",
  "balanceNominal",
  "nominal",
  "balance",
  "endingBalance",
  "totalBalance",
  "value",
  "amount",
];
const REAL_KEYS = [
  "realBalance",
  "balanceReal",
  "real",
  "inflationAdjustedBalance",
  "adjustedBalance",
  "balanceAdjusted",
];
const CONTRIBUTION_KEYS = [
  "totalContributions",
  "contributedAmount",
  "accumulatedContributions",
  "contributions",
  "totalContributed",
  "contributionsTotal",
  "totalInvested",
  "investedAmount",
];
const EARNINGS_KEYS = [
  "totalEarnings",
  "earnings",
  "accumulatedEarnings",
  "totalGain",
  "gain",
  "gains",
  "interestEarned",
];

export function normalizeSimulationResult(
  raw: any,
  requested: SimulationParameters,
): SimulationResult {
  let root: Item = {};
  if (Array.isArray(raw)) {
    root = { yearly: raw };
  } else {
    const source = asRecord(raw) ?? {};
    root =
      asRecord(source.simulation) ??
      asRecord(source.simulationResult) ??
      asRecord(source.result) ??
      asRecord(source.data) ??
      source;
  }

  const echoed = asRecord(root.parameters) ?? {};
  const parameters: SimulationParameters = {
    initialAmount:
      pickNumber(echoed, ["initialAmount"]) ?? requested.initialAmount,
    monthlyContribution:
      pickNumber(echoed, ["monthlyContribution"]) ??
      requested.monthlyContribution,
    months: pickNumber(echoed, ["months"]) ?? requested.months,
    annualReturnBps:
      pickNumber(echoed, ["annualReturnBps"]) ?? requested.annualReturnBps,
    annualInflationBps:
      pickNumber(echoed, ["annualInflationBps"]) ??
      requested.annualInflationBps,
  };

  const seriesRaw = [
    "yearly",
    "years",
    "annualSeries",
    "yearlySeries",
    "annual",
    "series",
    "points",
    "projections",
    "projection",
    "monthlySeries",
    "monthly",
    "rows",
    "simulation",
    "data",
  ]
    .map((key) => root[key])
    .find(Array.isArray);

  const byYear = new Map<number, SimulationPoint>();
  if (seriesRaw) {
    seriesRaw.forEach((item: any, index: number) => {
      const point = asRecord(item);
      if (!point) return;
      const periodMonths = pickNumber(point, [
        "month",
        "months",
        "monthIndex",
        "periodMonths",
        "monthsElapsed",
      ]);
      const yearValue = pickNumber(point, [
        "year",
        "yearIndex",
        "periodYears",
        "yearsElapsed",
        "elapsedYears",
        "period",
      ]);
      let year: number;
      if (periodMonths != null) {
        // Série mensal: a tabela/gráfico anual usa os fechamentos de 12 em 12 meses.
        if (periodMonths % 12 !== 0 && index !== seriesRaw.length - 1) return;
        year = periodMonths / 12;
      } else if (yearValue != null) {
        year = yearValue;
      } else {
        year = index;
      }
      const labelValue =
        point.date ?? point.calendarYear ?? point.yearLabel ?? point.label;
      const label =
        labelValue != null && String(labelValue).trim() !== ""
          ? String(labelValue)
          : `Ano ${new Intl.NumberFormat("pt-BR", {
              maximumFractionDigits: Number.isInteger(year) ? 0 : 1,
            }).format(year)}`;
      byYear.set(year, {
        year,
        label,
        nominal: pickNumber(point, NOMINAL_KEYS),
        real: pickNumber(point, REAL_KEYS),
        contributions: pickNumber(point, CONTRIBUTION_KEYS),
        earnings: pickNumber(point, EARNINGS_KEYS),
      });
    });
  }
  const points = [...byYear.values()].sort((a, b) => a.year - b.year);
  const last = points[points.length - 1];

  return {
    parameters,
    finalNominal:
      pickNumber(root, [
        "finalNominalBalance",
        "finalBalanceNominal",
        "finalNominal",
        "endingNominalBalance",
        "finalBalance",
        "nominalBalance",
      ]) ?? last?.nominal,
    finalReal:
      pickNumber(root, [
        "finalRealBalance",
        "finalBalanceReal",
        "finalReal",
        "endingRealBalance",
        "realBalance",
      ]) ?? last?.real,
    totalContributions:
      pickNumber(root, CONTRIBUTION_KEYS) ?? last?.contributions,
    totalEarnings: pickNumber(root, EARNINGS_KEYS) ?? last?.earnings,
    points,
    assumptions: stringsFrom(root, ["assumptions", "premises", "premissas"]),
    limitations: [
      ...stringsFrom(root, [
        "limitations",
        "limitation",
        "warnings",
        "limitacoes",
        "limitações",
      ]),
      ...stringArray(root.disclaimer),
    ],
  };
}

function firstReachYear(
  result: SimulationResult | undefined,
  target: number | null,
): number | undefined {
  if (!result || target == null) return undefined;
  return result.points.find(
    (point) => point.nominal != null && point.nominal >= target,
  )?.year;
}

const scenarioFields: Array<{
  key: ScenarioKey;
  label: string;
  group: string;
  format: "money" | "percent" | "integer";
  min: string;
  step: string;
  max?: string;
  hint?: string;
}> = [
  {
    key: "initialAmount",
    label: "Capital inicial (R$)",
    group: "Capital e aportes",
    format: "money",
    min: "0",
    step: "0.01",
  },
  {
    key: "monthlyContribution",
    label: "Aporte mensal (R$)",
    group: "Capital e aportes",
    format: "money",
    min: "0",
    step: "0.01",
  },
  {
    key: "annualReturn",
    label: "Retorno anual (% ao ano)",
    group: "Retorno e inflação",
    format: "percent",
    min: "-100",
    step: "0.01",
    hint: "% ao ano",
  },
  {
    key: "annualInflation",
    label: "Inflação anual (% ao ano)",
    group: "Retorno e inflação",
    format: "percent",
    min: "-100",
    step: "0.01",
    hint: "% ao ano",
  },
  {
    key: "years",
    label: "Horizonte (anos)",
    group: "Horizonte",
    format: "integer",
    min: "0",
    max: "50",
    step: "1",
    hint: "anos",
  },
  {
    key: "extraMonths",
    label: "Meses adicionais",
    group: "Horizonte",
    format: "integer",
    min: "0",
    max: "11",
    step: "1",
    hint: "meses",
  },
];

function ScenarioFields({
  title,
  draft,
  onChange,
  hint,
}: {
  title: string;
  draft: ScenarioDraft;
  onChange: (key: ScenarioKey, value: string) => void;
  hint?: string;
}) {
  const groups = [...new Set(scenarioFields.map((field) => field.group))];
  return (
    <section className="simulations-scenario" aria-label={title}>
      <h3>{title}</h3>
      {hint && <p className="muted simulations-scenario-hint">{hint}</p>}
      {groups.map((group) => (
        <fieldset className="simulations-group" key={group}>
          <legend>{group}</legend>
          <div className="simulations-fields">
            {scenarioFields
              .filter((field) => field.group === group)
              .map((field) => (
                <div className="simulations-field" key={field.key}>
                  <label className="field">
                    <span>{field.label}</span>
                    <NumericInput
                      aria-label={`${title} — ${field.label}`}
                      format={field.format}
                      currency="BRL"
                      min={field.min}
                      max={field.max}
                      step={field.step}
                      required
                      value={draft[field.key]}
                      onChange={(value) => onChange(field.key, value)}
                    />
                  </label>
                  {field.hint && (
                    <p className="field-hint simulations-field-hint">
                      Unidade: {field.hint}
                    </p>
                  )}
                </div>
              ))}
          </div>
        </fieldset>
      ))}
    </section>
  );
}

function ProjectionChart({
  base,
  alternative,
}: {
  base?: SimulationResult;
  alternative?: SimulationResult;
}) {
  const series = [
    base && {
      label: "Base nominal",
      className: "sim-series--base-nominal",
      dashed: false,
      points: base.points.filter((p) => p.nominal != null),
      value: (p: SimulationPoint) => p.nominal as number,
    },
    base && {
      label: "Base real",
      className: "sim-series--base-real",
      dashed: true,
      points: base.points.filter((p) => p.real != null),
      value: (p: SimulationPoint) => p.real as number,
    },
    alternative && {
      label: "Alternativo nominal",
      className: "sim-series--alt-nominal",
      dashed: false,
      points: alternative.points.filter((p) => p.nominal != null),
      value: (p: SimulationPoint) => p.nominal as number,
    },
    alternative && {
      label: "Alternativo real",
      className: "sim-series--alt-real",
      dashed: true,
      points: alternative.points.filter((p) => p.real != null),
      value: (p: SimulationPoint) => p.real as number,
    },
  ].filter(Boolean) as Array<{
    label: string;
    className: string;
    dashed: boolean;
    points: SimulationPoint[];
    value: (p: SimulationPoint) => number;
  }>;
  const allPoints = series.flatMap((item) => item.points);
  if (!allPoints.length) return null;
  const maxValue = Math.max(
    1,
    ...series.flatMap((item) =>
      item.points.map((p) => Math.max(0, item.value(p))),
    ),
  );
  const minYear = Math.min(...allPoints.map((p) => p.year));
  const maxYear = Math.max(...allPoints.map((p) => p.year));
  const padLeft = 96,
    padRight = 16,
    padTop = 18,
    padBottom = 30,
    width = 720,
    height = 280;
  const x = (year: number) =>
    minYear === maxYear
      ? padLeft + (width - padLeft - padRight) / 2
      : padLeft +
        ((year - minYear) / (maxYear - minYear)) * (width - padLeft - padRight);
  const y = (value: number) =>
    padTop +
    (1 - Math.max(0, Math.min(value, maxValue)) / maxValue) *
      (height - padTop - padBottom);
  const summary = series
    .map((item) => {
      const lastPoint = item.points[item.points.length - 1];
      return lastPoint
        ? `${item.label}: ${money(item.value(lastPoint))} no ano ${lastPoint.year}`
        : "";
    })
    .filter(Boolean)
    .join(". ");
  const yTicks = [0, 0.25, 0.5, 0.75, 1].map((fraction) => ({
    fraction,
    value: maxValue * fraction,
    yPos: y(maxValue * fraction),
  }));
  const distinctYears = [...new Set(allPoints.map((p) => p.year))].sort(
    (a, b) => a - b,
  );
  const xTicks =
    distinctYears.length <= 7
      ? distinctYears
      : distinctYears.filter(
          (_, index) =>
            index % Math.ceil(distinctYears.length / 6) === 0 ||
            index === distinctYears.length - 1,
        );
  return (
    <div className="card section-space simulations-results-enter">
      <div className="panel-head">
        <div>
          <h2>Projeção ano a ano</h2>
          <p className="subtitle">
            Valores nominais e reais retornados pelo backend para cada cenário.
          </p>
        </div>
      </div>
      <div className="simulations-chart-wrap">
        <svg
          className="simulations-chart chart-sensitive simulations-network"
          viewBox={`0 0 ${width} ${height}`}
          preserveAspectRatio="xMidYMid meet"
          role="img"
          aria-label={`Gráfico de projeção. ${summary}`}
        >
          <title>{`Projeção ano a ano. ${summary}`}</title>
          {yTicks.map((tick) => (
            <g key={tick.fraction}>
              <line
                className="simulations-chart-grid"
                x1={padLeft}
                y1={tick.yPos}
                x2={width - padRight}
                y2={tick.yPos}
              />
              <text
                className="simulations-chart-axis"
                x={padLeft - 8}
                y={tick.yPos + 4}
                fontSize="11"
                textAnchor="end"
              >
                {tick.fraction === 0 ? "R$ 0,00" : money(tick.value)}
              </text>
            </g>
          ))}
          <line
            className="simulations-chart-axis-line"
            x1={padLeft}
            y1={height - padBottom}
            x2={width - padRight}
            y2={height - padBottom}
          />
          {series.map((item) => (
            <g
              key={item.label}
              className={cx("simulations-series", item.className)}
            >
              {item.points.length > 1 && (
                <polyline
                  className="simulations-series-line"
                  fill="none"
                  strokeDasharray={item.dashed ? "6 4" : undefined}
                  points={item.points
                    .map(
                      (p) =>
                        `${x(p.year).toFixed(1)},${y(item.value(p)).toFixed(1)}`,
                    )
                    .join(" ")}
                />
              )}
              {item.points.map((p) => (
                <circle
                  className="simulations-series-point"
                  key={`${item.label}-${p.year}-${p.label}`}
                  cx={x(p.year)}
                  cy={y(item.value(p))}
                  r="3.5"
                >
                  <title>{`${item.label} — ${p.label}: ${money(item.value(p))}`}</title>
                </circle>
              ))}
            </g>
          ))}
          {xTicks.map((year) => (
            <text
              key={year}
              className="simulations-chart-axis"
              x={x(year)}
              y={height - 8}
              fontSize="11"
              textAnchor="middle"
            >
              Ano {year}
            </text>
          ))}
        </svg>
      </div>
      <div className="simulations-legend" aria-label="Legenda do gráfico">
        {series.map((item) => (
          <span key={item.label}>
            <i
              aria-hidden="true"
              className={cx(
                "simulations-swatch",
                item.className,
                item.dashed && "simulations-swatch-dashed",
              )}
            />
            {item.label}
          </span>
        ))}
      </div>
      <p className="muted section-space">
        Linha contínua: valor nominal · Linha tracejada: valor real (poder de
        compra atual, conforme retornado pelo backend).
      </p>
    </div>
  );
}

const STATIC_ASSUMPTIONS = [
  "Retorno anual e inflação anual são premissas constantes durante todo o horizonte de cada cenário.",
  "Real e nominal são exibidos conforme retornados pelo backend: o real já está descontado pela inflação premissada, sem recálculo nesta tela.",
  "Capital inicial, aporte mensal e horizonte são os informados em cada cenário ao executar a simulação.",
];
const STATIC_LIMITATIONS = [
  "Projeção hipotética: não é recomendação de investimento nem garante rentabilidade futura.",
  "Não considera impostos, taxas de administração ou corretagem, custos de transação, volatilidade, saques, aportes extraordinários nem mudanças futuras de retorno, inflação ou aportes.",
  "Revise as premissas periodicamente: pequenas mudanças no retorno e na inflação alteram bastante o resultado em horizontes longos.",
];

export default function Simulations({ state, simulate, execute }: SimulationsProps) {
  const snapshot = state as Item;
  const goals: Item[] = Array.isArray(snapshot.goals) ? snapshot.goals : [];
  const suggestedInvestments = Number(snapshot.summary?.investments);
  const hasSuggestedInitial =
    Number.isFinite(suggestedInvestments) && suggestedInvestments > 0;
  const initialDefault = hasSuggestedInitial
    ? (suggestedInvestments / 100).toFixed(2)
    : "10000";

  const makeDraft = (
    annualReturn: string,
    annualInflation: string,
  ): ScenarioDraft => ({
    initialAmount: initialDefault,
    monthlyContribution: "500",
    years: "20",
    extraMonths: "0",
    annualReturn,
    annualInflation,
  });

  const [base, setBase] = useState<ScenarioDraft>(() => makeDraft("10", "4"));
  const [alternative, setAlternative] = useState<ScenarioDraft>(() =>
    makeDraft("7", "5"),
  );
  const [compareAlternative, setCompareAlternative] = useState(true);
  const [goalId, setGoalId] = useState("");
  const [busy, setBusy] = useState(false);
  const [validationError, setValidationError] = useState("");
  const [scenarioErrors, setScenarioErrors] = useState<{
    base?: string;
    alternative?: string;
  }>({});
  const [results, setResults] = useState<{
    base?: SimulationResult;
    alternative?: SimulationResult;
  }>({});

  const selectedGoal = goals.find((goal) => String(goal.id) === goalId);
  const goalTargetRaw = selectedGoal ? Number(selectedGoal.target) : NaN;
  const goalTarget = Number.isFinite(goalTargetRaw) ? goalTargetRaw : null;

  const update =
    (setter: React.Dispatch<React.SetStateAction<ScenarioDraft>>) =>
    (key: ScenarioKey, value: string) =>
      setter((draft) => ({ ...draft, [key]: value }));

  function applyGoalPeriod() {
    const deadline = String(selectedGoal?.deadline || "");
    const match = deadline.match(/^(\d{4})-(\d{2})-(\d{2})$/);
    if (!match) return;
    const [todayYear, todayMonth] = localDate().split("-").map(Number);
    const months = Math.min(
      600,
      Math.max(
        1,
        (Number(match[1]) - todayYear) * 12 + (Number(match[2]) - todayMonth),
      ),
    );
    setBase((draft) => ({
      ...draft,
      years: String(Math.floor(months / 12)),
      extraMonths: String(months % 12),
    }));
  }

  async function run(e: React.FormEvent) {
    e.preventDefault();
    setValidationError("");
    let baseParameters: SimulationParameters;
    let alternativeParameters: SimulationParameters | undefined;
    try {
      baseParameters = toParameters(base, "Cenário base");
      if (compareAlternative)
        alternativeParameters = toParameters(
          alternative,
          "Cenário alternativo",
        );
    } catch (error) {
      setValidationError(
        error instanceof Error ? error.message : String(error),
      );
      return;
    }

    setBusy(true);
    setScenarioErrors({});
    const requests: Array<{
      key: "base" | "alternative";
      parameters: SimulationParameters;
    }> = [{ key: "base", parameters: baseParameters }];
    if (alternativeParameters)
      requests.push({ key: "alternative", parameters: alternativeParameters });
    const settled = await Promise.allSettled(
      requests.map((request) =>
        simulate({ type: "simulate", parameters: request.parameters }),
      ),
    );
    const nextResults: typeof results = {};
    const nextErrors: typeof scenarioErrors = {};
    settled.forEach((outcome, index) => {
      const request = requests[index];
      if (outcome.status === "rejected") {
        nextErrors[request.key] =
          outcome.reason instanceof Error
            ? outcome.reason.message
            : String(outcome.reason);
        return;
      }
      const normalized = normalizeSimulationResult(
        outcome.value,
        request.parameters,
      );
      if (
        !normalized.points.length &&
        normalized.finalNominal == null &&
        normalized.finalReal == null
      ) {
        nextErrors[request.key] =
          "Resposta inesperada do backend: nenhuma série anual ou valor final foi retornado. Verifique a resposta do backend e tente novamente.";
        return;
      }
      nextResults[request.key] = normalized;
    });
    setResults(nextResults);
    setScenarioErrors(nextErrors);
    setBusy(false);
  }

  const { base: baseResult, alternative: alternativeResult } = results;
  const years = [
    ...new Set([
      ...(baseResult?.points.map((p) => p.year) ?? []),
      ...(alternativeResult?.points.map((p) => p.year) ?? []),
    ]),
  ].sort((a, b) => a - b);
  const pointAt = (result: SimulationResult | undefined, year: number) =>
    result?.points.find((point) => point.year === year);
  const baseReach = firstReachYear(baseResult, goalTarget);
  const alternativeReach = firstReachYear(alternativeResult, goalTarget);
  const hasBaseContributions = baseResult?.points.some(
    (p) => p.contributions != null,
  );
  const hasBaseEarnings = baseResult?.points.some((p) => p.earnings != null);
  const hasAlternativeContributions = alternativeResult?.points.some(
    (p) => p.contributions != null,
  );
  const hasAlternativeEarnings = alternativeResult?.points.some(
    (p) => p.earnings != null,
  );

  const summaryCards: Array<{
    label: string;
    value: number | null | undefined;
  }> = [];
  if (baseResult) {
    summaryCards.push(
      { label: "Base — valor final nominal", value: baseResult.finalNominal },
      { label: "Base — valor final real", value: baseResult.finalReal },
    );
  }
  if (alternativeResult) {
    summaryCards.push(
      {
        label: "Alternativo — valor final nominal",
        value: alternativeResult.finalNominal,
      },
      {
        label: "Alternativo — valor final real",
        value: alternativeResult.finalReal,
      },
    );
  }

  const mergedAssumptions = [
    ...new Set([
      ...STATIC_ASSUMPTIONS,
      ...(baseResult?.assumptions ?? []),
      ...(alternativeResult?.assumptions ?? []),
    ]),
  ];
  const mergedLimitations = [
    ...new Set([
      ...STATIC_LIMITATIONS,
      ...(baseResult?.limitations ?? []),
      ...(alternativeResult?.limitations ?? []),
    ]),
  ];

  const scenarioSummary = (
    result: SimulationResult | undefined,
    label: string,
  ) =>
    result ? (
      <div className="simulations-premise-block" key={label}>
        <h3>{label}</h3>
        <dl className="meta-grid simulations-meta-grid">
          <div>
            <dt>Capital inicial</dt>
            <dd>
              <Money value={result.parameters.initialAmount} />
            </dd>
          </div>
          <div>
            <dt>Aporte mensal</dt>
            <dd>
              <Money value={result.parameters.monthlyContribution} />
            </dd>
          </div>
          <div>
            <dt>Horizonte</dt>
            <dd>{result.parameters.months} meses</dd>
          </div>
          <div>
            <dt>Retorno anual</dt>
            <dd>{percent(result.parameters.annualReturnBps)} a.a.</dd>
          </div>
          <div>
            <dt>Inflação anual</dt>
            <dd>{percent(result.parameters.annualInflationBps)} a.a.</dd>
          </div>
          {result.totalContributions != null && (
            <div>
              <dt>Aportes acumulados</dt>
              <dd>
                <Money value={result.totalContributions} />
              </dd>
            </div>
          )}
          {result.totalEarnings != null && (
            <div>
              <dt>Rendimentos acumulados</dt>
              <dd>
                <Money value={result.totalEarnings} />
              </dd>
            </div>
          )}
        </dl>
      </div>
    ) : null;

  return (
    <>
      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h2>Monte seus cenários</h2>
            <p className="subtitle">
              Compare um cenário base com um alternativo e veja como capital,
              aportes, retorno e inflação se traduzem ao longo do tempo. O
              cálculo é feito pelo backend; aqui você informa as premissas e
              interpreta o resultado.
            </p>
          </div>
        </div>
        <form onSubmit={run} noValidate>
          <fieldset className="simulations-fieldset" disabled={busy}>
            <div className="toolbar simulations-goal-toolbar">
              <label className="field">
                <span>Objetivo (opcional)</span>
                <select
                  value={goalId}
                  onChange={(e) => setGoalId(e.target.value)}
                >
                  <option value="">Nenhum objetivo</option>
                  {goals.map((goal) => (
                    <option key={String(goal.id)} value={String(goal.id)}>
                      {goal.name || "Objetivo sem nome"}
                    </option>
                  ))}
                </select>
              </label>
              {selectedGoal?.deadline &&
                /^\d{4}-\d{2}-\d{2}$/.test(String(selectedGoal.deadline)) && (
                  <button
                    type="button"
                    className="button secondary"
                    onClick={applyGoalPeriod}
                  >
                    <CalendarClock size={16} aria-hidden="true" />
                    <span>Usar prazo do objetivo como horizonte</span>
                  </button>
                )}
            </div>
            {selectedGoal && (
              <p className="subtitle simulations-goal-note">
                <Target
                  size={15}
                  className="simulations-goal-note-icon"
                  aria-hidden="true"
                />
                <span>
                  Meta: <Money value={goalTarget} /> · Período objetivo: prazo
                  em {selectedGoal.deadline || "sem prazo cadastrado"}
                  {selectedGoal.current != null &&
                    ` · reservado: ${money(Number(selectedGoal.current))}`}
                </span>
              </p>
            )}
            {!goals.length && (
              <p className="muted">
                Nenhum objetivo cadastrado. A simulação é independente de
                objetivos.
              </p>
            )}
            <div className="simulations-toggle-row">
              <label className="simulations-toggle checkbox-field">
                <input
                  type="checkbox"
                  checked={compareAlternative}
                  onChange={(e) => setCompareAlternative(e.target.checked)}
                />
                <Scale size={16} aria-hidden="true" />
                <span>Comparar com cenário alternativo</span>
              </label>
              <p className="muted simulations-toggle-hint">
                Desmarque para simular apenas o cenário base.
              </p>
            </div>
            <div
              className={
                "simulations-grid" +
                (compareAlternative ? "" : " simulations-grid-single")
              }
            >
              <ScenarioFields
                title="Cenário base"
                draft={base}
                onChange={update(setBase)}
                hint={
                  hasSuggestedInitial
                    ? "Capital inicial sugerido a partir do total atual em investimentos do espaço."
                    : undefined
                }
              />
              {compareAlternative && (
                <ScenarioFields
                  title="Cenário alternativo"
                  draft={alternative}
                  onChange={update(setAlternative)}
                />
              )}
            </div>
            {validationError && (
              <Alert variant="error" message={validationError} />
            )}
            <div className="actions simulations-submit-row">
              <button className="button" disabled={busy}>
                {busy ? (
                  <Calculator
                    size={16}
                    className="icon-spin"
                    aria-hidden="true"
                  />
                ) : (
                  <Play size={16} aria-hidden="true" />
                )}
                <span>{busy ? "Simulando..." : "Simular cenários"}</span>
              </button>
            </div>
          </fieldset>
        </form>
        {scenarioErrors.base && (
          <Alert
            variant="error"
            message={`Cenário base: ${scenarioErrors.base}`}
          />
        )}
        {scenarioErrors.alternative && (
          <Alert
            variant="error"
            message={`Cenário alternativo: ${scenarioErrors.alternative}`}
          />
        )}
      </div>

      {(baseResult || alternativeResult) && (
        <>
          {summaryCards.length > 0 && (
            <div className="cards section-space simulations-summary-cards">
              {summaryCards.map((card) => (
                <div className="card simulations-summary-card" key={card.label}>
                  <div className="metric-label">
                    <TrendingUp size={15} aria-hidden="true" />
                    {card.label}
                  </div>
                  <div className="metric-value">
                    <Money value={card.value} />
                  </div>
                </div>
              ))}
            </div>
          )}
          <div className="card section-space simulations-results-enter">
            <div className="panel-head">
              <div>
                <h2>Resumo das premissas executadas</h2>
                <p className="subtitle">
                  Parâmetros enviados ao backend para cada cenário exibido.
                </p>
              </div>
            </div>
            <div className="simulations-premises-grid">
              {scenarioSummary(baseResult, "Base")}
              {scenarioSummary(alternativeResult, "Alternativo")}
            </div>
            {baseResult?.finalNominal != null &&
              alternativeResult?.finalNominal != null && (
                <p className="subtitle simulations-difference">
                  Diferença nominal (alternativo − base) no valor final:{" "}
                  <Money
                    value={
                      alternativeResult.finalNominal - baseResult.finalNominal
                    }
                  />
                </p>
              )}
            {goalTarget != null && (
              <p className="subtitle">
                {baseReach == null && alternativeReach == null
                  ? "Meta não atingida no horizonte projetado pelos cenários exibidos."
                  : [
                      baseReach != null &&
                        `Meta atingida no ano ${baseReach} pelo cenário base`,
                      alternativeReach != null &&
                        `Meta atingida no ano ${alternativeReach} pelo cenário alternativo`,
                    ]
                      .filter(Boolean)
                      .join(" · ")}
              </p>
            )}
          </div>
          {baseResult && (
            <SaveScenarioForm
              state={snapshot}
              execute={execute}
              type="simulate"
              parameters={{ ...baseResult.parameters }}
              summary={{
                finalNominal: baseResult.finalNominal ?? null,
                finalReal: baseResult.finalReal ?? null,
                months: baseResult.parameters.months,
                totalContributions: baseResult.totalContributions ?? null,
                totalEarnings: baseResult.totalEarnings ?? null,
              }}
              idPrefix="save-classic"
            />
          )}
          <ProjectionChart base={baseResult} alternative={alternativeResult} />
          <div className="card section-space">
            <div className="panel-head">
              <div>
                <h2>Projeção ano a ano</h2>
                <p className="subtitle">
                  Nominal: moeda da época · Real: poder de compra atual,
                  conforme retornado pelo backend.
                </p>
              </div>
            </div>
            <TableWrap className="simulations-table-wrap">
              <table className="list simulations-table">
                <thead>
                  <tr className="simulations-head-group">
                    <th rowSpan={2}>Ano</th>
                    {baseResult && (
                      <th
                        colSpan={
                          2 +
                          (hasBaseContributions ? 1 : 0) +
                          (hasBaseEarnings ? 1 : 0)
                        }
                        className="simulations-head-center"
                      >
                        Base
                      </th>
                    )}
                    {alternativeResult && (
                      <th
                        colSpan={
                          2 +
                          (hasAlternativeContributions ? 1 : 0) +
                          (hasAlternativeEarnings ? 1 : 0)
                        }
                        className="simulations-head-center"
                      >
                        Alternativo
                      </th>
                    )}
                    {goalTarget != null && <th rowSpan={2}>Objetivo</th>}
                  </tr>
                  <tr>
                    {baseResult && <th className="num">Base nominal</th>}
                    {baseResult && <th className="num">Base real</th>}
                    {hasBaseContributions && (
                      <th className="num">Base — aportes acumulados</th>
                    )}
                    {hasBaseEarnings && (
                      <th className="num">Base — rendimentos acumulados</th>
                    )}
                    {alternativeResult && (
                      <th className="num">Alternativo nominal</th>
                    )}
                    {alternativeResult && (
                      <th className="num">Alternativo real</th>
                    )}
                    {hasAlternativeContributions && (
                      <th className="num">Alternativo — aportes acumulados</th>
                    )}
                    {hasAlternativeEarnings && (
                      <th className="num">
                        Alternativo — rendimentos acumulados
                      </th>
                    )}
                  </tr>
                </thead>
                <tbody>
                  {years.map((year) => {
                    const basePoint = pointAt(baseResult, year);
                    const alternativePoint = pointAt(alternativeResult, year);
                    const goalParts = [
                      baseReach === year && "Base atingida",
                      alternativeReach === year && "Alternativo atingido",
                    ].filter(Boolean);
                    return (
                      <tr key={year}>
                        <td className="simulations-year-cell">
                          {basePoint?.label ??
                            alternativePoint?.label ??
                            `Ano ${year}`}
                        </td>
                        {baseResult && (
                          <td className="num">
                            <Money value={basePoint?.nominal} />
                          </td>
                        )}
                        {baseResult && (
                          <td className="num">
                            <Money value={basePoint?.real} />
                          </td>
                        )}
                        {hasBaseContributions && (
                          <td className="num">
                            <Money value={basePoint?.contributions} />
                          </td>
                        )}
                        {hasBaseEarnings && (
                          <td className="num">
                            <Money value={basePoint?.earnings} />
                          </td>
                        )}
                        {alternativeResult && (
                          <td className="num">
                            <Money value={alternativePoint?.nominal} />
                          </td>
                        )}
                        {alternativeResult && (
                          <td className="num">
                            <Money value={alternativePoint?.real} />
                          </td>
                        )}
                        {hasAlternativeContributions && (
                          <td className="num">
                            <Money value={alternativePoint?.contributions} />
                          </td>
                        )}
                        {hasAlternativeEarnings && (
                          <td className="num">
                            <Money value={alternativePoint?.earnings} />
                          </td>
                        )}
                        {goalTarget != null && (
                          <td>
                            {goalParts.length ? (
                              <Badge tone="positive">
                                Meta atingida ({goalParts.join(" · ")})
                              </Badge>
                            ) : (
                              "—"
                            )}
                          </td>
                        )}
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </TableWrap>
          </div>
        </>
      )}

      {!baseResult && !alternativeResult && (
        <div className="card section-space">
          <EmptyState
            icon={<Calculator size={22} aria-hidden="true" />}
            title="Nenhuma simulação executada ainda"
          >
            Informe os cenários e execute a simulação para ver o gráfico e a
            tabela ano a ano.
          </EmptyState>
        </div>
      )}

      <section
        className="card section-space simulations-assumptions"
        aria-label="Premissas e limitações"
      >
        <div className="panel-head">
          <div>
            <h2>Premissas e limitações</h2>
            <p className="subtitle">
              O que foi mantido constante — e o que a projeção não considera —
              antes de usar o resultado para decidir.
            </p>
          </div>
        </div>
        <div className="simulations-assumptions-grid">
          <div className="simulations-assumption-panel">
            <h3>Premissas</h3>
            <ul className="simulations-list">
              {mergedAssumptions.map((item) => (
                <li key={item}>{item}</li>
              ))}
            </ul>
          </div>
          <div className="simulations-assumption-panel simulations-assumption-panel--limitations">
            <h3>Limitações</h3>
            <ul className="simulations-list">
              {mergedLimitations.map((item) => (
                <li key={item}>{item}</li>
              ))}
            </ul>
          </div>
        </div>
      </section>
    </>
  );
}
