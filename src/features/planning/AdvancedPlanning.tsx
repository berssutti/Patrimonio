import "./planning.css";
import { useState, type FormEvent, type ReactNode } from "react";
import {
  Calculator,
  Dices,
  Home,
  PiggyBank,
  Play,
  Target,
  TrendingUp,
} from "lucide-react";
import {
  Badge,
  EmptyState,
  Money,
  ProgressBar,
  TableWrap,
  cx,
} from "../../ui";
import {
  type Item,
  asRecord,
  AssumptionsBlock,
  errMessage,
  ErrorAlert,
  Field as PlanningField,
  formatBps,
  formatInt,
  MetaItem,
  MetricCard,
  parseInteger,
  parseMoney,
  parsePercentBps,
  pickNumber,
  unwrapResult,
} from "./simulatorShared";

/**
 * Planejamento avançado (MVP06): Monte Carlo, aposentadoria e comprar x alugar.
 *
 * O cálculo é feito pelo backend (`simulate`, somente leitura). Esta tela só
 * converte unidades de entrada (R$ -> centavos via `cents`, % a.a. -> bps,
 * anos -> meses), valida os campos localmente e exibe o resultado retornado
 * no snapshot (`result.monteCarlo`, `result.retirement`, `result.realEstate`),
 * tolerando também embrulhos `result`/`simulation`/`data` ou o objeto do
 * resultado na raiz da resposta.
 */
export type AdvancedPlanningProps = {
  state: Record<string, any>;
  simulate: (action: any) => Promise<any>;
};

type TabId = "monteCarlo" | "retirement" | "realEstate";

const DEFAULT_LIMITATION =
  "Simulação com as premissas informadas: não é previsão de mercado nem recomendação de investimento.";

type MonteCarloDraft = {
  initialAmount: string;
  monthlyContribution: string;
  years: string;
  targetAmount: string;
  annualReturn: string;
  annualVolatility: string;
  simulations: string;
  seed: string;
};

type RetirementDraft = {
  currentAge: string;
  retirementAge: string;
  lifeExpectancy: string;
  currentAmount: string;
  monthlyContribution: string;
  monthlyExpense: string;
  otherIncome: string;
  annualReturn: string;
  retirementReturn: string;
  annualInflation: string;
};

type RealEstateDraft = {
  propertyPrice: string;
  downPayment: string;
  financingYears: string;
  financingRate: string;
  system: "price" | "sac";
  monthlyRent: string;
  annualInflation: string;
  annualInvestmentReturn: string;
  annualAppreciation: string;
  annualRentAdjustment: string;
  upfrontCosts: string;
  ownershipAnnualCosts: string;
  sellingCosts: string;
  horizonYears: string;
};

function buildMonteCarloParameters(draft: MonteCarloDraft): Item {
  const years = parseInteger(draft.years, "Horizonte (anos)", 1, 100);
  const parameters: Item = {
    initialAmount: parseMoney(
      draft.initialAmount,
      "Capital inicial (R$)",
    ),
    monthlyContribution: parseMoney(
      draft.monthlyContribution,
      "Aporte mensal (R$)",
    ),
    months: years * 12,
    annualReturnBps: parsePercentBps(
      draft.annualReturn,
      "Retorno anual real (% ao ano)",
      -9999,
      100000,
    ),
    annualVolatilityBps: parsePercentBps(
      draft.annualVolatility,
      "Volatilidade anual (% ao ano)",
      0,
      10000,
    ),
    simulations: parseInteger(
      draft.simulations,
      "Número de simulações",
      100,
      20000,
    ),
    seed: parseInteger(
      draft.seed,
      "Semente (seed)",
      0,
      Number.MAX_SAFE_INTEGER,
    ),
  };
  if (draft.targetAmount.trim() !== "") {
    parameters.targetAmount = parseMoney(
      draft.targetAmount,
      "Meta final (R$)",
      1,
    );
  }
  return parameters;
}

function buildRetirementParameters(draft: RetirementDraft): Item {
  const currentAge = parseInteger(
    draft.currentAge,
    "Idade atual (anos)",
    0,
    120,
  );
  const retirementAge = parseInteger(
    draft.retirementAge,
    "Idade de aposentadoria (anos)",
    0,
    120,
  );
  const lifeExpectancy = parseInteger(
    draft.lifeExpectancy,
    "Expectativa de vida (anos)",
    0,
    120,
  );
  if (retirementAge <= currentAge) {
    throw new Error(
      "Idade de aposentadoria (anos): informe uma idade maior que a idade atual.",
    );
  }
  if (lifeExpectancy <= retirementAge) {
    throw new Error(
      "Expectativa de vida (anos): informe uma idade maior que a idade de aposentadoria.",
    );
  }
  return {
    currentAge,
    retirementAge,
    lifeExpectancy,
    currentAmount: parseMoney(draft.currentAmount, "Patrimônio atual (R$)"),
    monthlyContribution: parseMoney(
      draft.monthlyContribution,
      "Aporte mensal (R$)",
    ),
    monthlyExpense: parseMoney(
      draft.monthlyExpense,
      "Gasto mensal desejado na aposentadoria (R$)",
    ),
    otherIncome: parseMoney(
      draft.otherIncome,
      "Renda mensal na aposentadoria (R$)",
    ),
    annualReturnBps: parsePercentBps(
      draft.annualReturn,
      "Retorno real anual na acumulação (% ao ano)",
      -9999,
      100000,
    ),
    retirementReturnBps: parsePercentBps(
      draft.retirementReturn,
      "Retorno real anual na aposentadoria (% ao ano)",
      -9999,
      100000,
    ),
    annualInflationBps: parsePercentBps(
      draft.annualInflation,
      "Inflação anual (% ao ano)",
      0,
      100000,
    ),
  };
}

function buildRealEstateParameters(draft: RealEstateDraft): Item {
  const propertyPrice = parseMoney(
    draft.propertyPrice,
    "Preço do imóvel (R$)",
    1,
  );
  const downPayment = parseMoney(draft.downPayment, "Entrada (R$)");
  if (downPayment > propertyPrice) {
    throw new Error(
      "Entrada (R$): informe um valor menor ou igual ao preço do imóvel.",
    );
  }
  const financingYears = parseInteger(
    draft.financingYears,
    "Prazo do financiamento (anos)",
    1,
    50,
  );
  const horizonYears = parseInteger(
    draft.horizonYears,
    "Horizonte da comparação (anos)",
    1,
    50,
  );
  return {
    propertyPrice,
    downPayment,
    financingMonths: financingYears * 12,
    financingAnnualRateBps: parsePercentBps(
      draft.financingRate,
      "Taxa de juros do financiamento (% ao ano)",
      0,
      100000,
    ),
    system: draft.system,
    monthlyRent: parseMoney(draft.monthlyRent, "Aluguel mensal atual (R$)"),
    annualInflationBps: parsePercentBps(
      draft.annualInflation,
      "Inflação anual (% ao ano)",
      0,
      100000,
    ),
    annualInvestmentReturnBps: parsePercentBps(
      draft.annualInvestmentReturn,
      "Retorno anual do investimento alternativo (% ao ano)",
      -9999,
      100000,
    ),
    annualAppreciationBps: parsePercentBps(
      draft.annualAppreciation,
      "Valorização anual do imóvel (% ao ano)",
      -9999,
      100000,
    ),
    annualRentAdjustmentBps: parsePercentBps(
      draft.annualRentAdjustment,
      "Reajuste anual do aluguel (% ao ano)",
      -9999,
      100000,
    ),
    upfrontCostsBps: parsePercentBps(
      draft.upfrontCosts,
      "Custos iniciais (% do preço do imóvel)",
      0,
      10000,
    ),
    ownershipAnnualCostsBps: parsePercentBps(
      draft.ownershipAnnualCosts,
      "Custos anuais de propriedade (% do valor do imóvel)",
      0,
      10000,
    ),
    sellingCostsBps: parsePercentBps(
      draft.sellingCosts,
      "Custos de venda (% do valor de venda)",
      0,
      10000,
    ),
    horizonMonths: horizonYears * 12,
  };
}

/* ------------------------------------------------------------------ */
/* Leitura tolerante da resposta                                       */
/* ------------------------------------------------------------------ */

function yearlyArray(result: Item): Item[] {
  if (!Array.isArray(result.yearly)) return [];
  return result.yearly.flatMap((item: any) => {
    const record = asRecord(item);
    return record ? [record] : [];
  });
}

const looksLikeMonteCarlo = (obj: Item) =>
  "percentiles" in obj || "successBps" in obj || "meanFinal" in obj;
const looksLikeRetirement = (obj: Item) =>
  "targetToday" in obj || "projectedToday" in obj || "fundedRatioBps" in obj;
const looksLikeRealEstate = (obj: Item) =>
  "financing" in obj ||
  "buyNetWorthToday" in obj ||
  "betterOption" in obj;

/* ------------------------------------------------------------------ */
/* Resultados                                                          */
/* ------------------------------------------------------------------ */

function MonteCarloResult({ result }: { result: Item }) {
  const percentiles = asRecord(result.percentiles) ?? {};
  const successBps = pickNumber(result, ["successBps"]);
  const shortfallBps = pickNumber(result, ["shortfallProbabilityBps"]);
  const successCount = pickNumber(result, ["successCount"]);
  const simulations = pickNumber(asRecord(result.parameters), [
    "simulations",
  ]);
  const yearly = yearlyArray(result);
  const percentileRows: Array<{ label: string; key: string }> = [
    { label: "Percentil 5 (p5)", key: "p5" },
    { label: "Percentil 10 (p10)", key: "p10" },
    { label: "Percentil 25 (p25)", key: "p25" },
    { label: "Percentil 50 (p50)", key: "p50" },
    { label: "Percentil 75 (p75)", key: "p75" },
    { label: "Percentil 90 (p90)", key: "p90" },
    { label: "Percentil 95 (p95)", key: "p95" },
  ];
  return (
    <>
      <div className="cards section-space planning-cards">
        <MetricCard
          label="Probabilidade de sucesso"
          icon={<Target size={15} aria-hidden="true" />}
          note={
            successCount != null && simulations != null
              ? `${formatInt(successCount)} de ${formatInt(simulations)} simulações atingiram a meta.`
              : "Probabilidade de o saldo final atingir a meta informada."
          }
        >
          {successBps != null ? (
            <span className="planning-metric-text">
              {formatBps(successBps)}
            </span>
          ) : (
            <span className="planning-metric-text">Sem meta definida</span>
          )}
        </MetricCard>
        <MetricCard
          label="Percentil 50 (mediana)"
          icon={<TrendingUp size={15} aria-hidden="true" />}
          note="Metade das simulações termina abaixo deste valor."
        >
          <Money value={pickNumber(percentiles, ["p50"])} />
        </MetricCard>
        <MetricCard
          label="Média final"
          icon={<TrendingUp size={15} aria-hidden="true" />}
          note="Média dos saldos finais de todas as simulações."
        >
          <Money value={pickNumber(result, ["meanFinal"])} />
        </MetricCard>
        <MetricCard
          label="Percentil 90 (p90)"
          icon={<TrendingUp size={15} aria-hidden="true" />}
          note="90% das simulações terminam abaixo deste valor."
        >
          <Money value={pickNumber(percentiles, ["p90"])} />
        </MetricCard>
      </div>
      {successBps != null && (
        <div className="card section-space">
          <ProgressBar
            value={Math.max(0, Math.min(100, successBps / 100))}
            label="Probabilidade de sucesso"
          />
          <p className="subtitle planning-progress-note">
            Probabilidade de sucesso: {formatBps(successBps)}
            {shortfallBps != null &&
              ` · Probabilidade de falta: ${formatBps(shortfallBps)}`}
            {pickNumber(result, ["medianShortfall"]) != null && (
              <>
                {" · "}Déficit mediano:{" "}
                <Money value={pickNumber(result, ["medianShortfall"])} />
              </>
            )}
          </p>
        </div>
      )}
      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h3>Percentis finais e extremos</h3>
            <p className="subtitle">
              Distribuição dos saldos finais em reais de hoje (poder de compra
              atual), conforme retornada pelo backend.
            </p>
          </div>
        </div>
        <dl className="meta-grid planning-meta-grid">
          {percentileRows.map((row) => (
            <MetaItem key={row.key} label={row.label}>
              <Money value={pickNumber(percentiles, [row.key])} />
            </MetaItem>
          ))}
          <MetaItem label="Média final">
            <Money value={pickNumber(result, ["meanFinal"])} />
          </MetaItem>
          <MetaItem label="Mínimo final">
            <Money value={pickNumber(result, ["minFinal"])} />
          </MetaItem>
          <MetaItem label="Máximo final">
            <Money value={pickNumber(result, ["maxFinal"])} />
          </MetaItem>
          {shortfallBps != null && (
            <MetaItem label="Probabilidade de falta">
              {formatBps(shortfallBps)}
            </MetaItem>
          )}
          {pickNumber(result, ["medianShortfall"]) != null && (
            <MetaItem label="Déficit mediano">
              <Money value={pickNumber(result, ["medianShortfall"])} />
            </MetaItem>
          )}
        </dl>
      </div>
      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h3>Evolução anual (percentis)</h3>
            <p className="subtitle">
              Percentis 10, 50 e 90 do saldo a cada ano, em reais de hoje.
            </p>
          </div>
        </div>
        {yearly.length ? (
          <div className="planning-table-scroll">
            <TableWrap className="planning-table-wrap">
              <table className="list planning-table">
                <thead>
                  <tr>
                    <th>Ano</th>
                    <th className="num">Percentil 10 (p10)</th>
                    <th className="num">Percentil 50 (p50)</th>
                    <th className="num">Percentil 90 (p90)</th>
                  </tr>
                </thead>
                <tbody>
                  {yearly.map((point, index) => {
                    const year = pickNumber(point, ["year"]);
                    const month = pickNumber(point, ["month"]);
                    return (
                      <tr key={`${year ?? index}-${month ?? ""}`}>
                        <td className="planning-year-cell">
                          Ano {formatInt(year)}
                          {month != null &&
                            ` · mês ${formatInt(month)}`}
                        </td>
                        <td className="num">
                          <Money value={pickNumber(point, ["p10"])} />
                        </td>
                        <td className="num">
                          <Money value={pickNumber(point, ["p50"])} />
                        </td>
                        <td className="num">
                          <Money value={pickNumber(point, ["p90"])} />
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </TableWrap>
          </div>
        ) : (
          <p className="muted">Nenhuma série anual retornada.</p>
        )}
      </div>
      <AssumptionsBlock
        result={result}
        heading="h3"
        defaultLimitation={DEFAULT_LIMITATION}
      />
    </>
  );
}

function RetirementResult({ result }: { result: Item }) {
  const gapToday = pickNumber(result, ["gapToday"]);
  const surplusToday = pickNumber(result, ["surplusToday"]);
  const fundedRatioBps = pickNumber(result, ["fundedRatioBps"]);
  const required = pickNumber(result, ["requiredMonthlyContribution"]);
  const lasts = result.lastsThroughLifeExpectancy === true;
  const depletionAge = pickNumber(result, ["depletionAge"]);
  const depletionMonths = pickNumber(result, ["depletionMonths"]);
  const yearly = yearlyArray(result);
  const hasNominal = yearly.some(
    (point) => pickNumber(point, ["balanceNominal"]) != null,
  );
  const gapLabel =
    gapToday != null && gapToday > 0
      ? "Lacuna hoje"
      : surplusToday != null && surplusToday > 0
        ? "Superávit hoje"
        : "Lacuna hoje";
  const gapValue =
    gapToday != null && gapToday > 0
      ? gapToday
      : surplusToday != null && surplusToday > 0
        ? surplusToday
        : gapToday;
  return (
    <>
      <div className="cards section-space planning-cards">
        <MetricCard
          label="Patrimônio necessário hoje"
          icon={<Target size={15} aria-hidden="true" />}
          note="Valor atual necessário na aposentadoria, em reais de hoje."
        >
          <Money value={pickNumber(result, ["targetToday"])} />
        </MetricCard>
        <MetricCard
          label="Patrimônio projetado hoje"
          icon={<TrendingUp size={15} aria-hidden="true" />}
          note="Patrimônio projetado na aposentadoria, em reais de hoje."
        >
          <Money value={pickNumber(result, ["projectedToday"])} />
        </MetricCard>
        <MetricCard
          label={gapLabel}
          icon={<Target size={15} aria-hidden="true" />}
          tone={
            gapValue != null && gapValue > 0 && gapLabel === "Lacuna hoje"
              ? "negative"
              : "positive"
          }
          note={
            gapLabel === "Superávit hoje"
              ? "Patrimônio projetado acima do necessário."
              : "Falta para atingir o patrimônio necessário hoje."
          }
        >
          <Money value={gapValue} />
        </MetricCard>
        <MetricCard
          label="Aporte mensal necessário"
          icon={<PiggyBank size={15} aria-hidden="true" />}
          note="Aporte mensal, em reais de hoje, para atingir a meta."
        >
          {required != null ? <Money value={required} /> : "—"}
        </MetricCard>
      </div>
      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h3>Resumo da aposentadoria</h3>
            <p className="subtitle">
              Valores em reais de hoje, salvo indicação de valor nominal.
            </p>
          </div>
        </div>
        <p className="planning-duration">
          {lasts ? (
            <Badge tone="positive">Recursos duram até o fim</Badge>
          ) : (
            <Badge tone="negative">
              {depletionAge != null
                ? `Recursos acabam aos ${formatInt(depletionAge)} anos`
                : "Recursos acabam antes do fim da expectativa de vida"}
            </Badge>
          )}
        </p>
        {fundedRatioBps != null && (
          <>
            <ProgressBar
              value={Math.max(0, Math.min(100, fundedRatioBps / 100))}
              label="Taxa de financiamento"
            />
            <p className="subtitle planning-progress-note">
              Taxa de financiamento: {formatBps(fundedRatioBps)}
            </p>
          </>
        )}
        <dl className="meta-grid planning-meta-grid">
          <MetaItem label="Patrimônio necessário (nominal)">
            <Money value={pickNumber(result, ["targetNominal"])} />
          </MetaItem>
          <MetaItem label="Patrimônio projetado (nominal)">
            <Money value={pickNumber(result, ["projectedNominal"])} />
          </MetaItem>
          <MetaItem label="Taxa de financiamento">
            {formatBps(fundedRatioBps)}
          </MetaItem>
          <MetaItem label="Lacuna hoje">
            <Money value={gapToday} />
          </MetaItem>
          <MetaItem label="Superávit hoje">
            <Money value={surplusToday} />
          </MetaItem>
          <MetaItem label="Retirada mensal necessária (reais de hoje)">
            <Money value={pickNumber(result, ["monthlyWithdrawalToday"])} />
          </MetaItem>
          <MetaItem label="Aporte mensal necessário">
            {required != null ? <Money value={required} /> : "—"}
          </MetaItem>
          <MetaItem label="Total de aportes">
            <Money value={pickNumber(result, ["totalContributions"])} />
          </MetaItem>
          <MetaItem label="Taxa de retirada inicial">
            {formatBps(pickNumber(result, ["initialWithdrawalRateBps"]))}
          </MetaItem>
          <MetaItem label="Meses até a aposentadoria">
            {formatInt(pickNumber(result, ["monthsToRetirement"]))}
          </MetaItem>
          <MetaItem label="Meses na aposentadoria">
            {formatInt(pickNumber(result, ["monthsInRetirement"]))}
          </MetaItem>
          {depletionMonths != null && (
            <MetaItem label="Meses até esgotar os recursos">
              {formatInt(depletionMonths)}
            </MetaItem>
          )}
          {depletionAge != null && (
            <MetaItem label="Idade ao esgotar os recursos">
              {`${formatInt(depletionAge)} anos`}
            </MetaItem>
          )}
          <MetaItem label="Duração dos recursos">
            {lasts
              ? "Recursos duram até o fim"
              : depletionAge != null
                ? `Recursos acabam aos ${formatInt(depletionAge)} anos`
                : "Recursos acabam antes do fim"}
          </MetaItem>
        </dl>
      </div>
      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h3>Série anual</h3>
            <p className="subtitle">
              Saldo a cada ano, da idade atual até a expectativa de vida.
            </p>
          </div>
        </div>
        {yearly.length ? (
          <div className="planning-table-scroll">
            <TableWrap className="planning-table-wrap">
              <table className="list planning-table">
                <thead>
                  <tr>
                    <th>Idade</th>
                    <th>Fase</th>
                    <th className="num">Saldo (reais de hoje)</th>
                    {hasNominal && (
                      <th className="num">Saldo nominal</th>
                    )}
                  </tr>
                </thead>
                <tbody>
                  {yearly.map((point, index) => {
                    const age = pickNumber(point, ["age"]);
                    const phase =
                      point.phase === "accumulation"
                        ? "Acumulação"
                        : point.phase === "retirement"
                          ? "Aposentadoria"
                          : point.phase != null
                            ? String(point.phase)
                            : "—";
                    return (
                      <tr key={`${age ?? index}-${String(point.phase ?? "")}`}>
                        <td className="planning-year-cell">
                          {formatInt(age)} anos
                          {point.depleted === true && (
                            <>
                              {" "}
                              <Badge tone="negative">Esgotado</Badge>
                            </>
                          )}
                        </td>
                        <td>{phase}</td>
                        <td className="num">
                          <Money
                            value={pickNumber(point, [
                              "balanceReal",
                              "realBalance",
                            ])}
                          />
                        </td>
                        {hasNominal && (
                          <td className="num">
                            <Money
                              value={pickNumber(point, [
                                "balanceNominal",
                                "nominalBalance",
                              ])}
                            />
                          </td>
                        )}
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </TableWrap>
          </div>
        ) : (
          <p className="muted">Nenhuma série anual retornada.</p>
        )}
      </div>
      <AssumptionsBlock
        result={result}
        heading="h3"
        defaultLimitation={DEFAULT_LIMITATION}
      />
    </>
  );
}

function RealEstateResult({ result }: { result: Item }) {
  const financing = asRecord(result.financing) ?? {};
  const parameters = asRecord(result.parameters) ?? {};
  const difference = pickNumber(result, ["differenceToday"]);
  const betterRaw =
    typeof result.betterOption === "string"
      ? result.betterOption
      : difference != null && difference > 0
        ? "buy"
        : difference != null && difference < 0
          ? "rent"
          : "tie";
  const betterLabel =
    betterRaw === "buy"
      ? "Comprar"
      : betterRaw === "rent"
        ? "Alugar"
        : "Empate";
  const betterTone =
    betterRaw === "buy"
      ? "positive"
      : betterRaw === "rent"
        ? "info"
        : "neutral";
  const breakevenMonth = pickNumber(result, ["breakevenMonth"]);
  const breakevenYear = pickNumber(result, ["breakevenYear"]);
  const system =
    typeof financing.system === "string"
      ? financing.system
      : typeof parameters.system === "string"
        ? parameters.system
        : null;
  const systemLabel =
    system === "sac"
      ? "SAC"
      : system === "price"
        ? "Tabela PRICE"
        : system != null
          ? system
          : "—";
  const yearly = yearlyArray(result);
  return (
    <>
      <div className="cards section-space planning-cards">
        <MetricCard
          label="Melhor opção ao final do horizonte"
          icon={<Home size={15} aria-hidden="true" />}
          note="Comparação em reais de hoje ao final do horizonte simulado."
        >
          <Badge tone={betterTone}>
            <span className="planning-metric-text">{betterLabel}</span>
          </Badge>
        </MetricCard>
        <MetricCard
          label="Patrimônio comprando ao final"
          icon={<Home size={15} aria-hidden="true" />}
          note="Patrimônio líquido de quem comprou, em reais de hoje."
        >
          <Money value={pickNumber(result, ["buyNetWorthToday"])} />
        </MetricCard>
        <MetricCard
          label="Patrimônio alugando ao final"
          icon={<TrendingUp size={15} aria-hidden="true" />}
          note="Patrimônio de quem alugou e investiu a diferença, em reais de hoje."
        >
          <Money value={pickNumber(result, ["rentNetWorthToday"])} />
        </MetricCard>
        <MetricCard
          label="Diferença (comprar − alugar)"
          icon={<Target size={15} aria-hidden="true" />}
          tone={
            difference != null && difference < 0 ? "negative" : "positive"
          }
          note="Positiva favorece comprar; negativa favorece alugar."
        >
          <Money value={difference} />
        </MetricCard>
      </div>
      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h3>Resumo do financiamento</h3>
            <p className="subtitle">
              Valores nominais do contrato, conforme retornados pelo backend.
            </p>
          </div>
        </div>
        <p className="planning-duration">
          {breakevenMonth != null ? (
            <span>
              Ponto de equilíbrio: mês {formatInt(breakevenMonth)}
              {breakevenYear != null &&
                ` (ano ${formatInt(breakevenYear)})`}
              .
            </span>
          ) : (
            <span>
              Sem ponto de equilíbrio no horizonte simulado: comprar e alugar
              não se empatam no período.
            </span>
          )}
        </p>
        <dl className="meta-grid planning-meta-grid">
          <MetaItem label="Sistema de amortização">{systemLabel}</MetaItem>
          <MetaItem label="Valor financiado">
            <Money value={pickNumber(financing, ["financedAmount"])} />
          </MetaItem>
          <MetaItem label="Primeira parcela">
            <Money
              value={pickNumber(financing, ["monthlyPaymentFirst"])}
            />
          </MetaItem>
          <MetaItem label="Última parcela">
            <Money value={pickNumber(financing, ["monthlyPaymentLast"])} />
          </MetaItem>
          <MetaItem label="Total pago">
            <Money value={pickNumber(financing, ["totalPaid"])} />
          </MetaItem>
          <MetaItem label="Total de juros">
            <Money value={pickNumber(financing, ["totalInterest"])} />
          </MetaItem>
          <MetaItem label="Total amortizado">
            <Money value={pickNumber(financing, ["totalAmortized"])} />
          </MetaItem>
          <MetaItem label="Custos iniciais">
            <Money value={pickNumber(financing, ["upfrontCosts"])} />
          </MetaItem>
          <MetaItem label="Relação empréstimo/valor (LTV)">
            {formatBps(pickNumber(financing, ["loanToValueBps"]))}
          </MetaItem>
          <MetaItem label="Total de aluguel pago (reais de hoje)">
            <Money value={pickNumber(result, ["totalRentPaidToday"])} />
          </MetaItem>
          <MetaItem label="Custos de propriedade (reais de hoje)">
            <Money
              value={pickNumber(result, ["totalOwnershipCostsToday"])}
            />
          </MetaItem>
          <MetaItem label="Custos iniciais totais">
            <Money value={pickNumber(result, ["totalUpfrontCosts"])} />
          </MetaItem>
          <MetaItem label="Diferença ao final (comprar − alugar)">
            <Money value={difference} />
          </MetaItem>
          <MetaItem label="Melhor opção">
            <Badge tone={betterTone}>{betterLabel}</Badge>
          </MetaItem>
        </dl>
      </div>
      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h3>Comparação ano a ano</h3>
            <p className="subtitle">
              Patrimônio de quem comprou e de quem alugou, em reais de hoje.
            </p>
          </div>
        </div>
        {yearly.length ? (
          <div className="planning-table-scroll">
            <TableWrap className="planning-table-wrap">
              <table className="list planning-table">
                <thead>
                  <tr>
                    <th>Ano</th>
                    <th className="num">Comprar</th>
                    <th className="num">Alugar</th>
                    <th className="num">Diferença</th>
                    <th className="num">Valor do imóvel</th>
                    <th className="num">Saldo devedor</th>
                  </tr>
                </thead>
                <tbody>
                  {yearly.map((point, index) => {
                    const year = pickNumber(point, ["year"]);
                    const month = pickNumber(point, ["month"]);
                    return (
                      <tr key={`${month ?? index}-${year ?? ""}`}>
                        <td className="planning-year-cell">
                          Ano {formatInt(year)}
                          {month != null &&
                            ` · mês ${formatInt(month)}`}
                        </td>
                        <td className="num">
                          <Money
                            value={pickNumber(point, ["buyNetWorth"])}
                          />
                        </td>
                        <td className="num">
                          <Money
                            value={pickNumber(point, ["rentNetWorth"])}
                          />
                        </td>
                        <td className="num">
                          <Money value={pickNumber(point, ["difference"])} />
                        </td>
                        <td className="num">
                          <Money
                            value={pickNumber(point, ["propertyValue"])}
                          />
                        </td>
                        <td className="num">
                          <Money value={pickNumber(point, ["debtBalance"])} />
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </TableWrap>
          </div>
        ) : (
          <p className="muted">Nenhuma série anual retornada.</p>
        )}
      </div>
      <AssumptionsBlock
        result={result}
        heading="h3"
        defaultLimitation={DEFAULT_LIMITATION}
      />
    </>
  );
}

/* ------------------------------------------------------------------ */
/* Componente principal                                                */
/* ------------------------------------------------------------------ */

const defaultMonteCarloDraft = (state: Record<string, any>): MonteCarloDraft => {
  const investments = Number(state?.summary?.investments);
  const suggested =
    Number.isFinite(investments) && investments > 0
      ? (investments / 100).toFixed(2)
      : "10000";
  return {
    initialAmount: suggested,
    monthlyContribution: "500",
    years: "10",
    targetAmount: "",
    annualReturn: "5",
    annualVolatility: "10",
    simulations: "1000",
    seed: "42",
  };
};

const defaultRetirementDraft: RetirementDraft = {
  currentAge: "30",
  retirementAge: "65",
  lifeExpectancy: "90",
  currentAmount: "0",
  monthlyContribution: "500",
  monthlyExpense: "3000",
  otherIncome: "0",
  annualReturn: "4",
  retirementReturn: "4",
  annualInflation: "3",
};

const defaultRealEstateDraft: RealEstateDraft = {
  propertyPrice: "500000",
  downPayment: "100000",
  financingYears: "30",
  financingRate: "10",
  system: "price",
  monthlyRent: "2500",
  annualInflation: "4",
  annualInvestmentReturn: "6",
  annualAppreciation: "4",
  annualRentAdjustment: "4",
  upfrontCosts: "2",
  ownershipAnnualCosts: "1",
  sellingCosts: "5",
  horizonYears: "30",
};

const TABS: Array<{ id: TabId; label: string; icon: ReactNode }> = [
  {
    id: "monteCarlo",
    label: "Monte Carlo",
    icon: <Dices size={16} aria-hidden="true" />,
  },
  {
    id: "retirement",
    label: "Aposentadoria",
    icon: <PiggyBank size={16} aria-hidden="true" />,
  },
  {
    id: "realEstate",
    label: "Imobiliário",
    icon: <Home size={16} aria-hidden="true" />,
  },
];

export default function AdvancedPlanning({
  state,
  simulate,
}: AdvancedPlanningProps) {
  const [tab, setTab] = useState<TabId>("monteCarlo");
  const [monteCarlo, setMonteCarlo] = useState<MonteCarloDraft>(() =>
    defaultMonteCarloDraft(state ?? {}),
  );
  const [retirement, setRetirement] = useState<RetirementDraft>(
    defaultRetirementDraft,
  );
  const [realEstate, setRealEstate] = useState<RealEstateDraft>(
    defaultRealEstateDraft,
  );
  const [monteCarloResult, setMonteCarloResult] = useState<Item | null>(null);
  const [retirementResult, setRetirementResult] = useState<Item | null>(null);
  const [realEstateResult, setRealEstateResult] = useState<Item | null>(null);
  const [errors, setErrors] = useState<Record<TabId, string>>({
    monteCarlo: "",
    retirement: "",
    realEstate: "",
  });
  const [busyTab, setBusyTab] = useState<TabId | null>(null);

  const setMonteCarloField =
    (key: keyof MonteCarloDraft) => (value: string) =>
      setMonteCarlo((draft) => ({ ...draft, [key]: value }));
  const setRetirementField =
    (key: keyof RetirementDraft) => (value: string) =>
      setRetirement((draft) => ({ ...draft, [key]: value }));
  const setRealEstateField =
    (key: keyof RealEstateDraft) => (value: string) =>
      setRealEstate((draft) => ({ ...draft, [key]: value }));

  const simulations = {
    monteCarlo: {
      type: "monte_carlo",
      description: "de Monte Carlo",
      parameters: () => buildMonteCarloParameters(monteCarlo),
      matches: looksLikeMonteCarlo,
      setResult: setMonteCarloResult,
    },
    retirement: {
      type: "retirement_plan",
      description: "de aposentadoria",
      parameters: () => buildRetirementParameters(retirement),
      matches: looksLikeRetirement,
      setResult: setRetirementResult,
    },
    realEstate: {
      type: "real_estate_plan",
      description: "imobiliário",
      parameters: () => buildRealEstateParameters(realEstate),
      matches: looksLikeRealEstate,
      setResult: setRealEstateResult,
    },
  };

  async function runSimulation(event: FormEvent, id: TabId) {
    event.preventDefault();
    const simulation = simulations[id];
    const setError = (message: string) =>
      setErrors((current) => ({ ...current, [id]: message }));
    let parameters: Item;
    try {
      parameters = simulation.parameters();
    } catch (error) {
      setError(errMessage(error));
      return;
    }
    setError("");
    setBusyTab(id);
    try {
      const raw = await simulate({ type: simulation.type, parameters });
      const result = unwrapResult(raw, id, simulation.matches);
      if (!result) {
        throw new Error(
          `Resposta inesperada do backend: nenhum resultado ${simulation.description} foi retornado. Verifique a resposta do backend e tente novamente.`,
        );
      }
      simulation.setResult(result);
    } catch (error) {
      setError(errMessage(error));
    } finally {
      setBusyTab(null);
    }
  }

  const monteCarloBusy = busyTab === "monteCarlo";
  const retirementBusy = busyTab === "retirement";
  const realEstateBusy = busyTab === "realEstate";

  return (
    <section
      className="planning-advanced"
      aria-labelledby="planning-advanced-title"
    >
      <div className="card section-space">
        <div className="panel-head planning-head">
          <div>
            <h2 id="planning-advanced-title">Planejamento avançado</h2>
            <p className="subtitle">
              Monte Carlo, aposentadoria e comprar x alugar a partir das suas
              premissas. É uma simulação — não uma previsão de mercado nem
              recomendação de investimento: o cálculo é feito pelo backend e
              os valores são exibidos em reais de hoje quando o modelo é real.
            </p>
          </div>
        </div>
        <div
          className="planning-tabs"
          role="tablist"
          aria-label="Tipos de planejamento avançado"
        >
          {TABS.map((item) => {
            const selected = tab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                role="tab"
                id={`planning-tab-${item.id}`}
                aria-selected={selected}
                aria-controls={`planning-panel-${item.id}`}
                className={cx(
                  "planning-tab-button",
                  selected && "planning-tab-button--active",
                )}
                onClick={() => setTab(item.id)}
              >
                {item.icon}
                <span>{item.label}</span>
              </button>
            );
          })}
        </div>
      </div>

      {tab === "monteCarlo" && (
        <div
          role="tabpanel"
          id="planning-panel-monteCarlo"
          aria-labelledby="planning-tab-monteCarlo"
        >
          <div className="card section-space">
            <div className="panel-head">
              <div>
                <h3>Monte Carlo</h3>
                <p className="subtitle">
                  Milhares de trajetórias com retorno real e volatilidade
                  informados, aportes constantes em poder de compra de hoje.
                </p>
              </div>
            </div>
            <form onSubmit={(event) => runSimulation(event, "monteCarlo")} noValidate>
              <fieldset className="planning-fieldset" disabled={monteCarloBusy}>
                <fieldset className="planning-group">
                  <legend>Capital, aportes e horizonte</legend>
                  <div className="planning-fields">
                    <PlanningField
                      id="mc-initialAmount"
                      label="Capital inicial (R$)"
                      min="0"
                      value={monteCarlo.initialAmount}
                      onChange={setMonteCarloField("initialAmount")}
                    />
                    <PlanningField
                      id="mc-monthlyContribution"
                      label="Aporte mensal (R$)"
                      min="0"
                      value={monteCarlo.monthlyContribution}
                      onChange={setMonteCarloField("monthlyContribution")}
                    />
                    <PlanningField
                      id="mc-years"
                      label="Horizonte (anos)"
                      hint="Enviado ao backend em meses (anos × 12)."
                      min="1"
                      max="100"
                      step="1"
                      value={monteCarlo.years}
                      onChange={setMonteCarloField("years")}
                    />
                    <PlanningField
                      id="mc-targetAmount"
                      label="Meta final (R$)"
                      hint="Opcional. Deixe em branco para simular sem meta."
                      min="0"
                      required={false}
                      value={monteCarlo.targetAmount}
                      onChange={setMonteCarloField("targetAmount")}
                    />
                  </div>
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Retorno, volatilidade e simulações</legend>
                  <div className="planning-fields">
                    <PlanningField
                      id="mc-annualReturn"
                      label="Retorno anual real (% ao ano)"
                      min="-99.99"
                      value={monteCarlo.annualReturn}
                      onChange={setMonteCarloField("annualReturn")}
                    />
                    <PlanningField
                      id="mc-annualVolatility"
                      label="Volatilidade anual (% ao ano)"
                      min="0"
                      max="100"
                      value={monteCarlo.annualVolatility}
                      onChange={setMonteCarloField("annualVolatility")}
                    />
                    <PlanningField
                      id="mc-simulations"
                      label="Número de simulações"
                      hint="Entre 100 e 20.000."
                      min="100"
                      max="20000"
                      step="1"
                      value={monteCarlo.simulations}
                      onChange={setMonteCarloField("simulations")}
                    />
                    <PlanningField
                      id="mc-seed"
                      label="Semente (seed)"
                      hint="Mesma semente reproduz a mesma simulação."
                      min="0"
                      step="1"
                      value={monteCarlo.seed}
                      onChange={setMonteCarloField("seed")}
                    />
                  </div>
                </fieldset>
                {errors.monteCarlo && <ErrorAlert message={errors.monteCarlo} />}
                <div className="actions planning-submit-row">
                  <button
                    type="submit"
                    className="button"
                    disabled={monteCarloBusy}
                  >
                    <Play size={16} aria-hidden="true" />
                    <span>
                      {monteCarloBusy
                        ? "Simulando..."
                        : "Simular Monte Carlo"}
                    </span>
                  </button>
                </div>
              </fieldset>
            </form>
            {!monteCarloResult && (
              <EmptyState
                icon={<Calculator size={22} aria-hidden="true" />}
                title="Nenhuma simulação de Monte Carlo executada ainda"
              >
                Informe capital, aportes e retorno/volatilidade para ver a
                probabilidade de sucesso e os percentis.
              </EmptyState>
            )}
          </div>
          {monteCarloResult && (
            <MonteCarloResult result={monteCarloResult} />
          )}
        </div>
      )}

      {tab === "retirement" && (
        <div
          role="tabpanel"
          id="planning-panel-retirement"
          aria-labelledby="planning-tab-retirement"
        >
          <div className="card section-space">
            <div className="panel-head">
              <div>
                <h3>Aposentadoria</h3>
                <p className="subtitle">
                  Quanto acumular até aposentar e quanto será preciso manter
                  o padrão de gasto desejado, em reais de hoje.
                </p>
              </div>
            </div>
            <form onSubmit={(event) => runSimulation(event, "retirement")} noValidate>
              <fieldset
                className="planning-fieldset"
                disabled={retirementBusy}
              >
                <fieldset className="planning-group">
                  <legend>Idades e patrimônio</legend>
                  <div className="planning-fields">
                    <PlanningField
                      id="ret-currentAge"
                      label="Idade atual (anos)"
                      min="0"
                      max="120"
                      step="1"
                      value={retirement.currentAge}
                      onChange={setRetirementField("currentAge")}
                    />
                    <PlanningField
                      id="ret-retirementAge"
                      label="Idade de aposentadoria (anos)"
                      min="0"
                      max="120"
                      step="1"
                      value={retirement.retirementAge}
                      onChange={setRetirementField("retirementAge")}
                    />
                    <PlanningField
                      id="ret-lifeExpectancy"
                      label="Expectativa de vida (anos)"
                      min="0"
                      max="120"
                      step="1"
                      value={retirement.lifeExpectancy}
                      onChange={setRetirementField("lifeExpectancy")}
                    />
                    <PlanningField
                      id="ret-currentAmount"
                      label="Patrimônio atual (R$)"
                      min="0"
                      value={retirement.currentAmount}
                      onChange={setRetirementField("currentAmount")}
                    />
                  </div>
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Aportes, gastos e outras rendas</legend>
                  <div className="planning-fields">
                    <PlanningField
                      id="ret-monthlyContribution"
                      label="Aporte mensal (R$)"
                      min="0"
                      value={retirement.monthlyContribution}
                      onChange={setRetirementField("monthlyContribution")}
                    />
                    <PlanningField
                      id="ret-monthlyExpense"
                      label="Gasto mensal desejado na aposentadoria (R$)"
                      min="0"
                      value={retirement.monthlyExpense}
                      onChange={setRetirementField("monthlyExpense")}
                    />
                    <PlanningField
                      id="ret-otherIncome"
                      label="Renda mensal na aposentadoria (R$)"
                      hint="Ex.: INSS ou previdência, em reais de hoje."
                      min="0"
                      value={retirement.otherIncome}
                      onChange={setRetirementField("otherIncome")}
                    />
                  </div>
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Retornos e inflação</legend>
                  <div className="planning-fields">
                    <PlanningField
                      id="ret-annualReturn"
                      label="Retorno real anual na acumulação (% ao ano)"
                      min="-99.99"
                      value={retirement.annualReturn}
                      onChange={setRetirementField("annualReturn")}
                    />
                    <PlanningField
                      id="ret-retirementReturn"
                      label="Retorno real anual na aposentadoria (% ao ano)"
                      min="-99.99"
                      value={retirement.retirementReturn}
                      onChange={setRetirementField("retirementReturn")}
                    />
                    <PlanningField
                      id="ret-annualInflation"
                      label="Inflação anual (% ao ano)"
                      hint="Usada apenas nos valores nominais."
                      min="0"
                      value={retirement.annualInflation}
                      onChange={setRetirementField("annualInflation")}
                    />
                  </div>
                </fieldset>
                {errors.retirement && (
                  <ErrorAlert message={errors.retirement} />
                )}
                <div className="actions planning-submit-row">
                  <button
                    type="submit"
                    className="button"
                    disabled={retirementBusy}
                  >
                    <Play size={16} aria-hidden="true" />
                    <span>
                      {retirementBusy
                        ? "Simulando..."
                        : "Simular aposentadoria"}
                    </span>
                  </button>
                </div>
              </fieldset>
            </form>
            {!retirementResult && (
              <EmptyState
                icon={<PiggyBank size={22} aria-hidden="true" />}
                title="Nenhum plano de aposentadoria simulado ainda"
              >
                Informe idades, patrimônio e gasto mensal desejado para ver a
                meta, a lacuna e o aporte necessário.
              </EmptyState>
            )}
          </div>
          {retirementResult && (
            <RetirementResult result={retirementResult} />
          )}
        </div>
      )}

      {tab === "realEstate" && (
        <div
          role="tabpanel"
          id="planning-panel-realEstate"
          aria-labelledby="planning-tab-realEstate"
        >
          <div className="card section-space">
            <div className="panel-head">
              <div>
                <h3>Imobiliário</h3>
                <p className="subtitle">
                  Comprar com financiamento x alugar e investir a diferença,
                  comparado ao longo do horizonte em reais de hoje.
                </p>
              </div>
            </div>
            <form onSubmit={(event) => runSimulation(event, "realEstate")} noValidate>
              <fieldset
                className="planning-fieldset"
                disabled={realEstateBusy}
              >
                <fieldset className="planning-group">
                  <legend>Imóvel e financiamento</legend>
                  <div className="planning-fields">
                    <PlanningField
                      id="re-propertyPrice"
                      label="Preço do imóvel (R$)"
                      min="0"
                      value={realEstate.propertyPrice}
                      onChange={setRealEstateField("propertyPrice")}
                    />
                    <PlanningField
                      id="re-downPayment"
                      label="Entrada (R$)"
                      min="0"
                      value={realEstate.downPayment}
                      onChange={setRealEstateField("downPayment")}
                    />
                    <PlanningField
                      id="re-financingYears"
                      label="Prazo do financiamento (anos)"
                      hint="Enviado ao backend em meses (anos × 12)."
                      min="1"
                      max="50"
                      step="1"
                      value={realEstate.financingYears}
                      onChange={setRealEstateField("financingYears")}
                    />
                    <PlanningField
                      id="re-financingRate"
                      label="Taxa de juros do financiamento (% ao ano)"
                      min="0"
                      value={realEstate.financingRate}
                      onChange={setRealEstateField("financingRate")}
                    />
                    <div className="planning-field">
                      <label
                        className="field"
                        htmlFor="re-system"
                      >
                        <span>Sistema de amortização</span>
                        <select
                          id="re-system"
                          value={realEstate.system}
                          onChange={(e) =>
                            setRealEstate((draft) => ({
                              ...draft,
                              system: e.target.value as "price" | "sac",
                            }))
                          }
                        >
                          <option value="price">Tabela PRICE</option>
                          <option value="sac">SAC</option>
                        </select>
                      </label>
                    </div>
                    <PlanningField
                      id="re-horizonYears"
                      label="Horizonte da comparação (anos)"
                      hint="Enviado ao backend em meses (anos × 12)."
                      min="1"
                      max="50"
                      step="1"
                      value={realEstate.horizonYears}
                      onChange={setRealEstateField("horizonYears")}
                    />
                  </div>
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Aluguel, inflação e investimento alternativo</legend>
                  <div className="planning-fields">
                    <PlanningField
                      id="re-monthlyRent"
                      label="Aluguel mensal atual (R$)"
                      min="0"
                      value={realEstate.monthlyRent}
                      onChange={setRealEstateField("monthlyRent")}
                    />
                    <PlanningField
                      id="re-annualInflation"
                      label="Inflação anual (% ao ano)"
                      min="0"
                      value={realEstate.annualInflation}
                      onChange={setRealEstateField("annualInflation")}
                    />
                    <PlanningField
                      id="re-annualInvestmentReturn"
                      label="Retorno anual do investimento alternativo (% ao ano)"
                      min="-99.99"
                      value={realEstate.annualInvestmentReturn}
                      onChange={setRealEstateField(
                        "annualInvestmentReturn",
                      )}
                    />
                    <PlanningField
                      id="re-annualAppreciation"
                      label="Valorização anual do imóvel (% ao ano)"
                      min="-99.99"
                      value={realEstate.annualAppreciation}
                      onChange={setRealEstateField("annualAppreciation")}
                    />
                    <PlanningField
                      id="re-annualRentAdjustment"
                      label="Reajuste anual do aluguel (% ao ano)"
                      min="-99.99"
                      value={realEstate.annualRentAdjustment}
                      onChange={setRealEstateField("annualRentAdjustment")}
                    />
                  </div>
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Custos (% sobre os valores indicados)</legend>
                  <div className="planning-fields">
                    <PlanningField
                      id="re-upfrontCosts"
                      label="Custos iniciais (% do preço do imóvel)"
                      hint="Ex.: ITBI e registro, pagos à vista na compra."
                      min="0"
                      max="100"
                      value={realEstate.upfrontCosts}
                      onChange={setRealEstateField("upfrontCosts")}
                    />
                    <PlanningField
                      id="re-ownershipAnnualCosts"
                      label="Custos anuais de propriedade (% do valor do imóvel)"
                      hint="Ex.: IPTU e manutenção ao longo do ano."
                      min="0"
                      max="100"
                      value={realEstate.ownershipAnnualCosts}
                      onChange={setRealEstateField("ownershipAnnualCosts")}
                    />
                    <PlanningField
                      id="re-sellingCosts"
                      label="Custos de venda (% do valor de venda)"
                      min="0"
                      max="100"
                      value={realEstate.sellingCosts}
                      onChange={setRealEstateField("sellingCosts")}
                    />
                  </div>
                </fieldset>
                {errors.realEstate && (
                  <ErrorAlert message={errors.realEstate} />
                )}
                <div className="actions planning-submit-row">
                  <button
                    type="submit"
                    className="button"
                    disabled={realEstateBusy}
                  >
                    <Play size={16} aria-hidden="true" />
                    <span>
                      {realEstateBusy
                        ? "Simulando..."
                        : "Comparar comprar e alugar"}
                    </span>
                  </button>
                </div>
              </fieldset>
            </form>
            {!realEstateResult && (
              <EmptyState
                icon={<Home size={22} aria-hidden="true" />}
                title="Nenhuma comparação comprar x alugar executada ainda"
              >
                Informe preço, entrada e aluguel para ver o financiamento, o
                patrimônio final de cada alternativa e o ponto de equilíbrio.
              </EmptyState>
            )}
          </div>
          {realEstateResult && <RealEstateResult result={realEstateResult} />}
        </div>
      )}
    </section>
  );
}
