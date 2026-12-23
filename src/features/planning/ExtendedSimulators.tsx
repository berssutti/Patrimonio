import "./planning.css";
import "./extended-simulators.css";
import { useState, type FormEvent, type ReactNode } from "react";
import {
  AlertCircle,
  Bookmark,
  Briefcase,
  Calculator,
  Dices,
  PiggyBank,
  Play,
  Scale,
  Target,
  TrendingUp,
  Users,
  Wallet,
} from "lucide-react";
import { Badge, Money, ProgressBar, TableWrap, cx } from "../../ui";
import { Alert } from "../../components/Snackbar";
import EmploymentProfilesManager from "./EmploymentProfilesManager";
import IncomeLossSimulation from "./IncomeLossSimulation";
import SavedScenarios from "./SavedScenarios";
import {
  AssumptionsBlock,
  ErrorAlert,
  Field,
  MetaItem,
  MetricCard,
  SaveScenarioForm,
  asRecord,
  errMessage,
  formatBps,
  formatInt,
  moneyInput,
  parseInteger,
  parseMoney,
  parsePercentBps,
  percentInput,
  pickNumber,
  unwrapResult,
  type Item,
} from "./simulatorShared";

/**
 * Simuladores específicos da Fase 5 (5B): amortização de dívida, fluxo de
 * caixa com choques, comparação de carreira, Monte Carlo estendido com
 * desemprego, Monte Carlo de aposentadoria com retiradas, cenários salvos e
 * vínculos empregatícios. Tudo somente leitura no backend (`simulate_*`):
 * esta tela só converte unidades, valida, sugere valores do snapshot
 * redigido (carteira/renda visíveis) e exibe o resultado — simular não grava
 * nada; somente “Salvar cenário” grava (coleção `scenarios`, via `put`).
 */
export type ExtendedSimulatorsProps = {
  state: Item;
  simulate: (action: any) => Promise<any>;
  execute?: (action: any) => Promise<any>;
};

type TabId =
  | "debt"
  | "cashFlow"
  | "career"
  | "monteCarloExtended"
  | "retirementMc"
  | "incomeLoss"
  | "saved"
  | "employment";

/* ------------------------------------------------------------------ */
/* Sugestões do snapshot redigido                                      */
/* ------------------------------------------------------------------ */

function suggestedMoney(state: Item, field: string): string {
  const value = Number(state?.summary?.[field]);
  return Number.isFinite(value) && value > 0 ? (value / 100).toFixed(2) : "0";
}

/** Média dos últimos 3 meses fechados do histórico visível (fallback textual). */
function derivedMonthlyAvg(state: Item, field: "income" | "expense"): string {
  const history: Item[] = Array.isArray(state.monthlyHistory)
    ? [...state.monthlyHistory].filter((h) => typeof h.month === "string")
    : [];
  history.sort((a, b) => String(a.month).localeCompare(String(b.month)));
  const asOfMonth = String(state.asOf || "").slice(0, 7);
  const completed = asOfMonth
    ? history.filter((h) => String(h.month) < asOfMonth)
    : history;
  const pool = (completed.length ? completed : history).slice(-3);
  if (!pool.length) return "0";
  const total = pool.reduce(
    (sum, h) => sum + (Number(h[field]) || 0),
    0,
  );
  return (Math.round(total / pool.length) / 100).toFixed(2);
}

function foreignInvestmentsBrl(state: Item): number {
  const rows: Item[] = Array.isArray(state?.portfolio?.rows)
    ? state.portfolio.rows
    : [];
  return rows
    .filter(
      (row) =>
        row.kind === "investment" &&
        String(row.currency || "BRL") !== "BRL" &&
        Number(row.brl) > 0,
    )
    .reduce((sum, row) => sum + Number(row.brl), 0);
}

function loanAccounts(state: Item): Item[] {
  const accounts: Item[] = Array.isArray(state.accounts) ? state.accounts : [];
  return accounts.filter((a) => a.type === "loan");
}

function visibleProfiles(state: Item): Item[] {
  if (state.privacy?.modules?.family === false) return [];
  return Array.isArray(state.employmentProfiles)
    ? state.employmentProfiles
    : [];
}

/* ------------------------------------------------------------------ */
/* Drafts                                                              */
/* ------------------------------------------------------------------ */

type DebtDraft = {
  accountId: string;
  principal: string;
  annualRatePct: string;
  months: string;
  system: "price" | "sac";
  extraMonthly: string;
  extraAnnual: string;
  extraOnce: string;
  extraOnceMonth: string;
};

type CashFlowDraft = {
  months: string;
  memberId: string;
  monthlyIncome: string;
  monthlyExpense: string;
  initialCash: string;
  initialInvestments: string;
  annualReturnPct: string;
  annualInflationPct: string;
  annualIncomeGrowthPct: string;
  salaryIncreasePct: string;
  salaryIncreaseMonth: string;
  expenseReductionPct: string;
  expenseChangeMonth: string;
  incomeLossEnabled: boolean;
  lossStartMonth: string;
  lossDurationMonths: string;
  lossReplacementPct: string;
  childEnabled: boolean;
  childStartMonth: string;
  childOneTimeCost: string;
  childMonthlyCost: string;
  childEducationMonthlyCost: string;
  childEducationStartMonth: string;
  childEducationEndMonth: string;
  fxEnabled: boolean;
  fxMonth: string;
  fxVariationPct: string;
  fxForeignAmount: string;
  marketEnabled: boolean;
  marketDropPct: string;
  marketStartMonth: string;
  marketDurationMonths: string;
  marketRecoveryMonths: string;
};

type ProposalDraft = {
  label: string;
  monthlySalary: string;
  weeklyHours: string;
  benefitsMonthly: string;
  pensionMatchPct: string;
  pensionMatchMonthly: string;
  commutingMonthly: string;
  expectedRaisePct: string;
  promotionEnabled: boolean;
  promotionRaisePct: string;
  promotionYear: string;
};

type CareerDraft = {
  memberId: string;
  employmentProfileId: string;
  years: string;
  annualReturnPct: string;
  annualInflationPct: string;
  current: ProposalDraft;
  alternative: ProposalDraft;
};

type MonteCarloExtendedDraft = {
  initialAmount: string;
  monthlyContribution: string;
  months: string;
  targetAmount: string;
  annualReturnPct: string;
  annualVolatilityPct: string;
  simulations: string;
  seed: string;
  unemploymentEnabled: boolean;
  unemploymentProbabilityPct: string;
  unemploymentMaxDuration: string;
  unemploymentReplacementPct: string;
};

type RetirementMcDraft = {
  currentAge: string;
  retirementAge: string;
  lifeExpectancy: string;
  currentAmount: string;
  monthlyContribution: string;
  monthlyExpense: string;
  otherIncome: string;
  annualReturnPct: string;
  retirementReturnPct: string;
  annualVolatilityPct: string;
  retirementVolatilityPct: string;
  annualInflationPct: string;
  simulations: string;
  seed: string;
  unemploymentEnabled: boolean;
  unemploymentProbabilityPct: string;
  unemploymentMaxDuration: string;
  unemploymentReplacementPct: string;
};

function emptyProposal(label: string): ProposalDraft {
  return {
    label,
    monthlySalary: "",
    weeklyHours: "40",
    benefitsMonthly: "0",
    pensionMatchPct: "0",
    pensionMatchMonthly: "",
    commutingMonthly: "0",
    expectedRaisePct: "0",
    promotionEnabled: false,
    promotionRaisePct: "",
    promotionYear: "",
  };
}

function proposalFromProfile(profile: Item): ProposalDraft {
  return {
    ...emptyProposal(String(profile.employer || "Atual")),
    label: String(profile.employer || "Atual"),
    monthlySalary: moneyInput(profile.monthlySalary),
    weeklyHours: String(Number(profile.weeklyHoursX10 || 400) / 10),
    benefitsMonthly: moneyInput(profile.benefitsMonthly),
    pensionMatchPct: percentInput(profile.pensionMatchBps),
    pensionMatchMonthly:
      profile.pensionMatchMonthly != null
        ? moneyInput(profile.pensionMatchMonthly)
        : "",
    expectedRaisePct: percentInput(profile.expectedAnnualRaiseBps),
    promotionEnabled:
      profile.promotionRaiseBps != null && profile.promotionYear != null,
    promotionRaisePct:
      profile.promotionRaiseBps != null
        ? percentInput(profile.promotionRaiseBps)
        : "",
    promotionYear:
      profile.promotionYear != null ? String(profile.promotionYear) : "",
  };
}

/* ------------------------------------------------------------------ */
/* Builders de parâmetros (validação local antes de chamar o backend)  */
/* ------------------------------------------------------------------ */

function buildDebtParams(draft: DebtDraft): Item {
  const months = parseInteger(draft.months, "Prazo (meses)", 1, 600);
  const extraOnce = parseMoney(draft.extraOnce || "0", "Amortização extra única (R$)");
  const extraOnceMonth = parseInteger(
    draft.extraOnceMonth || "1",
    "Mês da amortização extra única",
    1,
    600,
  );
  if (extraOnce > 0 && extraOnceMonth > months) {
    throw new Error(
      "Mês da amortização extra única: informe um mês dentro do prazo.",
    );
  }
  const params: Item = {
    principal: parseMoney(draft.principal, "Saldo devedor (R$)", 1),
    annualRateBps: parsePercentBps(
      draft.annualRatePct,
      "Taxa de juros anual (% ao ano)",
      0,
      100000,
    ),
    months,
    system: draft.system,
    extraMonthly: parseMoney(
      draft.extraMonthly || "0",
      "Amortização extra mensal (R$)",
    ),
    extraAnnual: parseMoney(
      draft.extraAnnual || "0",
      "Amortização extra anual (R$)",
    ),
    extraOnce,
    extraOnceMonth,
  };
  if (draft.accountId) params.accountId = draft.accountId;
  return params;
}

function buildCashFlowParams(draft: CashFlowDraft): Item {
  const months = parseInteger(draft.months, "Horizonte (meses)", 1, 600);
  const params: Item = {
    months,
    monthlyIncome: parseMoney(draft.monthlyIncome, "Renda mensal atual (R$)"),
    monthlyExpense: parseMoney(
      draft.monthlyExpense,
      "Despesa mensal atual (R$)",
    ),
    initialCash: parseMoney(
      draft.initialCash,
      "Caixa inicial (R$)",
    ),
    initialInvestments: parseMoney(
      draft.initialInvestments,
      "Investimentos iniciais (R$)",
    ),
    annualReturnBps: parsePercentBps(
      draft.annualReturnPct,
      "Retorno real anual (% ao ano)",
      -9999,
      100000,
    ),
    annualInflationBps: parsePercentBps(
      draft.annualInflationPct,
      "Inflação anual (% ao ano)",
      0,
      100000,
    ),
    annualIncomeGrowthBps: parsePercentBps(
      draft.annualIncomeGrowthPct || "0",
      "Crescimento anual da renda (% ao ano)",
      -9999,
      100000,
    ),
    salaryIncreaseBps: parsePercentBps(
      draft.salaryIncreasePct || "0",
      "Aumento salarial permanente (% a partir do mês)",
      -9999,
      100000,
    ),
    salaryIncreaseMonth: parseInteger(
      draft.salaryIncreaseMonth || "1",
      "Mês do aumento salarial",
      1,
      600,
    ),
    expenseReductionBps: parsePercentBps(
      draft.expenseReductionPct || "0",
      "Redução permanente de despesas (%)",
      0,
      10000,
    ),
    expenseChangeMonth: parseInteger(
      draft.expenseChangeMonth || "1",
      "Mês da redução de despesas",
      1,
      600,
    ),
  };
  if (draft.memberId) params.memberId = draft.memberId;
  if (draft.incomeLossEnabled) {
    const startMonth = parseInteger(
      draft.lossStartMonth,
      "Perda de renda — mês de início",
      1,
      600,
    );
    if (startMonth > months)
      throw new Error("Perda de renda — mês de início: informe um mês dentro do horizonte.");
    params.incomeLoss = {
      startMonth,
      durationMonths: parseInteger(
        draft.lossDurationMonths,
        "Perda de renda — duração (meses)",
        1,
        600,
      ),
      replacementBps: parsePercentBps(
        draft.lossReplacementPct || "0",
        "Perda de renda — reposição durante a perda (%)",
        0,
        10000,
      ),
    };
  }
  if (draft.childEnabled) {
    const startMonth = parseInteger(
      draft.childStartMonth,
      "Filho — mês de nascimento",
      1,
      600,
    );
    if (startMonth > months)
      throw new Error("Filho — mês de nascimento: informe um mês dentro do horizonte.");
    const educationStart = parseInteger(
      draft.childEducationStartMonth || String(startMonth),
      "Filho — início da educação (mês)",
      1,
      600,
    );
    let educationEnd: number | null = null;
    if (draft.childEducationEndMonth.trim() !== "") {
      educationEnd = parseInteger(
        draft.childEducationEndMonth,
        "Filho — fim da educação (mês, opcional)",
        1,
        600,
      );
      if (educationEnd < educationStart) {
        throw new Error("Filho — fim da educação: informe um mês posterior ao início.");
      }
    }
    params.children = [
      {
        startMonth,
        oneTimeCost: parseMoney(
          draft.childOneTimeCost || "0",
          "Filho — custo único (R$)",
        ),
        monthlyCost: parseMoney(
          draft.childMonthlyCost || "0",
          "Filho — custo mensal (R$)",
        ),
        educationMonthlyCost: parseMoney(
          draft.childEducationMonthlyCost || "0",
          "Filho — custo mensal de educação (R$)",
        ),
        educationStartMonth: educationStart,
        educationEndMonth: educationEnd,
      },
    ];
  }
  if (draft.fxEnabled) {
    const month = parseInteger(draft.fxMonth, "Câmbio — mês do choque", 1, 600);
    if (month > months)
      throw new Error("Câmbio — mês do choque: informe um mês dentro do horizonte.");
    params.fxShock = {
      month,
      variationBps: parsePercentBps(
        draft.fxVariationPct,
        "Câmbio — variação única (%)",
        -10000,
        100000,
      ),
    };
    if (draft.fxForeignAmount.trim() !== "") {
      params.foreignInvestmentsAmount = parseMoney(
        draft.fxForeignAmount,
        "Câmbio — investimentos no exterior em reais (R$)",
      );
    }
  }
  if (draft.marketEnabled) {
    const startMonth = parseInteger(
      draft.marketStartMonth,
      "Mercado — mês do choque",
      1,
      600,
    );
    if (startMonth > months)
      throw new Error("Mercado — mês do choque: informe um mês dentro do horizonte.");
    params.marketShock = {
      dropBps: parsePercentBps(
        draft.marketDropPct,
        "Mercado — queda única (%)",
        0,
        10000,
      ),
      startMonth,
      durationMonths: parseInteger(
        draft.marketDurationMonths,
        "Mercado — duração da queda (meses)",
        1,
        600,
      ),
      recoveryMonths: parseInteger(
        draft.marketRecoveryMonths || "0",
        "Mercado — recuperação (meses)",
        0,
        600,
      ),
    };
  }
  return params;
}

function hoursX10(value: string, label: string): number {
  const trimmed = value.trim().replace(",", ".");
  if (!/^\d+(\.\d)?$/.test(trimmed)) {
    throw new Error(`${label}: informe as horas semanais com uma casa decimal.`);
  }
  const x10 = Math.round(Number(trimmed) * 10);
  if (x10 < 1 || x10 > 1680) {
    throw new Error(`${label}: informe entre 0,1 e 168 horas semanais.`);
  }
  return x10;
}

function buildProposal(
  draft: ProposalDraft,
  prefix: string,
  salaryRequired: boolean,
): Item {
  const proposal: Item = {};
  const label = draft.label.trim();
  if (label) proposal.label = label.slice(0, 60);
  if (draft.monthlySalary.trim() !== "") {
    proposal.monthlySalary = parseMoney(
      draft.monthlySalary,
      `${prefix} — Salário mensal bruto (R$)`,
      salaryRequired ? 1 : 0,
    );
  } else if (salaryRequired) {
    throw new Error(`${prefix} — Salário mensal bruto (R$): informe um valor maior que zero.`);
  }
  if (draft.weeklyHours.trim() !== "") {
    proposal.weeklyHoursX10 = hoursX10(
      draft.weeklyHours,
      `${prefix} — Horas semanais`,
    );
  }
  proposal.benefitsMonthly = parseMoney(
    draft.benefitsMonthly || "0",
    `${prefix} — Benefícios mensais (R$)`,
  );
  proposal.pensionMatchBps = parsePercentBps(
    draft.pensionMatchPct || "0",
    `${prefix} — Contrapartida de previdência (% do salário)`,
    0,
    10000,
  );
  if (draft.pensionMatchMonthly.trim() !== "") {
    proposal.pensionMatchMonthly = parseMoney(
      draft.pensionMatchMonthly,
      `${prefix} — Contrapartida mensal absoluta (R$)`,
    );
  }
  proposal.commutingMonthlyCost = parseMoney(
    draft.commutingMonthly || "0",
    `${prefix} — Custo mensal de deslocamento (R$)`,
  );
  proposal.expectedAnnualRaiseBps = parsePercentBps(
    draft.expectedRaisePct || "0",
    `${prefix} — Reajuste anual esperado (% ao ano)`,
    -9999,
    100000,
  );
  if (draft.promotionEnabled) {
    proposal.promotionRaiseBps = parsePercentBps(
      draft.promotionRaisePct,
      `${prefix} — Promoção pontual (% a partir do ano)`,
      -9999,
      100000,
    );
    proposal.promotionYear = parseInteger(
      draft.promotionYear,
      `${prefix} — Ano da promoção`,
      1,
      40,
    );
  }
  return proposal;
}

function buildCareerParams(draft: CareerDraft): Item {
  const params: Item = {
    years: parseInteger(draft.years, "Horizonte (anos)", 1, 40),
    annualReturnBps: parsePercentBps(
      draft.annualReturnPct || "0",
      "Retorno real anual do impacto patrimonial (% ao ano)",
      -9999,
      100000,
    ),
    annualInflationBps: parsePercentBps(
      draft.annualInflationPct || "0",
      "Inflação anual (% ao ano)",
      0,
      100000,
    ),
    current: buildProposal(
      draft.current,
      "Proposta atual",
      !draft.employmentProfileId && !draft.memberId,
    ),
    alternative: buildProposal(draft.alternative, "Proposta alternativa", true),
  };
  if (draft.memberId) params.memberId = draft.memberId;
  if (draft.employmentProfileId) {
    params.employmentProfileId = draft.employmentProfileId;
    params.current.employmentProfileId = draft.employmentProfileId;
  }
  if (draft.memberId && !params.current.memberId) {
    params.current.memberId = draft.memberId;
  }
  return params;
}

function unemploymentParams(
  enabled: boolean,
  probabilityPct: string,
  maxDuration: string,
  replacementPct: string,
): Item | undefined {
  if (!enabled) return undefined;
  return {
    probabilityBpsPerMonth: parsePercentBps(
      probabilityPct,
      "Desemprego — probabilidade mensal de perda (%)",
      0,
      10000,
    ),
    maxDurationMonths: parseInteger(
      maxDuration,
      "Desemprego — duração máxima (meses)",
      1,
      120,
    ),
    replacementBps: parsePercentBps(
      replacementPct || "0",
      "Desemprego — reposição do aporte (%)",
      0,
      10000,
    ),
  };
}

function buildMonteCarloExtendedParams(draft: MonteCarloExtendedDraft): Item {
  const params: Item = {
    initialAmount: parseMoney(draft.initialAmount, "Capital inicial (R$)"),
    monthlyContribution: parseMoney(
      draft.monthlyContribution,
      "Aporte mensal (R$)",
    ),
    months: parseInteger(draft.months, "Horizonte (meses)", 1, 1200),
    annualReturnBps: parsePercentBps(
      draft.annualReturnPct,
      "Retorno anual real (% ao ano)",
      -9999,
      100000,
    ),
    annualVolatilityBps: parsePercentBps(
      draft.annualVolatilityPct,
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
    seed: parseInteger(draft.seed, "Semente (seed)", 0, Number.MAX_SAFE_INTEGER),
  };
  if (draft.targetAmount.trim() !== "") {
    params.targetAmount = parseMoney(draft.targetAmount, "Meta final (R$)", 1);
  }
  const unemployment = unemploymentParams(
    draft.unemploymentEnabled,
    draft.unemploymentProbabilityPct,
    draft.unemploymentMaxDuration,
    draft.unemploymentReplacementPct,
  );
  if (unemployment) params.unemployment = unemployment;
  return params;
}

function buildRetirementMcParams(draft: RetirementMcDraft): Item {
  const currentAge = parseInteger(draft.currentAge, "Idade atual (anos)", 0, 120);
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
  const params: Item = {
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
      draft.annualReturnPct,
      "Retorno real anual na acumulação (% ao ano)",
      -9999,
      100000,
    ),
    retirementReturnBps: parsePercentBps(
      draft.retirementReturnPct,
      "Retorno real anual na aposentadoria (% ao ano)",
      -9999,
      100000,
    ),
    annualVolatilityBps: parsePercentBps(
      draft.annualVolatilityPct,
      "Volatilidade anual na acumulação (% ao ano)",
      0,
      10000,
    ),
    retirementVolatilityBps: parsePercentBps(
      draft.retirementVolatilityPct,
      "Volatilidade anual na aposentadoria (% ao ano)",
      0,
      10000,
    ),
    annualInflationBps: parsePercentBps(
      draft.annualInflationPct,
      "Inflação anual (% ao ano)",
      0,
      100000,
    ),
    simulations: parseInteger(
      draft.simulations,
      "Número de simulações",
      100,
      20000,
    ),
    seed: parseInteger(draft.seed, "Semente (seed)", 0, Number.MAX_SAFE_INTEGER),
  };
  const unemployment = unemploymentParams(
    draft.unemploymentEnabled,
    draft.unemploymentProbabilityPct,
    draft.unemploymentMaxDuration,
    draft.unemploymentReplacementPct,
  );
  if (unemployment) params.unemployment = unemployment;
  return params;
}

/* ------------------------------------------------------------------ */
/* Restauração de drafts a partir de parâmetros salvos                 */
/* ------------------------------------------------------------------ */

function debtDraftFromParams(p: Item, fallback: DebtDraft): DebtDraft {
  const principal = p.principal ?? p.balance ?? p.outstandingBalance;
  return {
    accountId: String(p.accountId || ""),
    principal: principal != null ? moneyInput(principal) : fallback.principal,
    annualRatePct: percentInput(p.annualRateBps ?? p.loanAnnualRateBps ?? 0),
    months: String(p.months ?? p.termMonths ?? fallback.months),
    system: p.system === "sac" ? "sac" : "price",
    extraMonthly: moneyInput(p.extraMonthly ?? 0),
    extraAnnual: moneyInput(p.extraAnnual ?? 0),
    extraOnce: moneyInput(p.extraOnce ?? 0),
    extraOnceMonth: String(p.extraOnceMonth ?? 1),
  };
}

function cashFlowDraftFromParams(p: Item, fallback: CashFlowDraft): CashFlowDraft {
  const loss = asRecord(p.incomeLoss);
  const child = Array.isArray(p.children) ? asRecord(p.children[0]) : null;
  const fx = asRecord(p.fxShock);
  const market = asRecord(p.marketShock);
  return {
    ...fallback,
    months: String(p.months ?? fallback.months),
    memberId: String(p.memberId || fallback.memberId),
    monthlyIncome: p.monthlyIncome != null ? moneyInput(p.monthlyIncome) : fallback.monthlyIncome,
    monthlyExpense: p.monthlyExpense != null ? moneyInput(p.monthlyExpense) : fallback.monthlyExpense,
    initialCash: p.initialCash != null ? moneyInput(p.initialCash) : fallback.initialCash,
    initialInvestments:
      p.initialInvestments != null ? moneyInput(p.initialInvestments) : fallback.initialInvestments,
    annualReturnPct: percentInput(p.annualReturnBps ?? 0),
    annualInflationPct: percentInput(p.annualInflationBps ?? 0),
    annualIncomeGrowthPct: percentInput(p.annualIncomeGrowthBps ?? 0),
    salaryIncreasePct: percentInput(p.salaryIncreaseBps ?? 0),
    salaryIncreaseMonth: String(p.salaryIncreaseMonth ?? 1),
    expenseReductionPct: percentInput(p.expenseReductionBps ?? 0),
    expenseChangeMonth: String(p.expenseChangeMonth ?? 1),
    incomeLossEnabled: Boolean(loss),
    lossStartMonth: String(loss?.startMonth ?? 1),
    lossDurationMonths: String(loss?.durationMonths ?? 6),
    lossReplacementPct: percentInput(loss?.replacementBps ?? 0),
    childEnabled: Boolean(child),
    childStartMonth: String(child?.startMonth ?? 1),
    childOneTimeCost: moneyInput(child?.oneTimeCost ?? 0),
    childMonthlyCost: moneyInput(child?.monthlyCost ?? 0),
    childEducationMonthlyCost: moneyInput(child?.educationMonthlyCost ?? 0),
    childEducationStartMonth: String(child?.educationStartMonth ?? child?.startMonth ?? 1),
    childEducationEndMonth: child?.educationEndMonth != null ? String(child.educationEndMonth) : "",
    fxEnabled: Boolean(fx),
    fxMonth: String(fx?.month ?? 1),
    fxVariationPct: percentInput(fx?.variationBps ?? 0),
    fxForeignAmount: p.foreignInvestmentsAmount != null ? moneyInput(p.foreignInvestmentsAmount) : fx?.foreignInvestmentsAmount != null ? moneyInput(fx.foreignInvestmentsAmount) : "",
    marketEnabled: Boolean(market),
    marketDropPct: percentInput(market?.dropBps ?? 0),
    marketStartMonth: String(market?.startMonth ?? 1),
    marketDurationMonths: String(market?.durationMonths ?? 1),
    marketRecoveryMonths: String(market?.recoveryMonths ?? 0),
  };
}

function proposalFromParams(raw: Item | null, fallbackLabel: string): ProposalDraft {
  if (!raw) return emptyProposal(fallbackLabel);
  const x10 = raw.weeklyHoursX10;
  const weekly =
    x10 != null
      ? String(Number(x10) / 10)
      : raw.weeklyHours != null
        ? String(raw.weeklyHours)
        : "40";
  return {
    label: String(raw.label || fallbackLabel),
    monthlySalary: raw.monthlySalary != null ? moneyInput(raw.monthlySalary) : "",
    weeklyHours: weekly,
    benefitsMonthly: moneyInput(raw.benefitsMonthly ?? 0),
    pensionMatchPct: percentInput(raw.pensionMatchBps ?? 0),
    pensionMatchMonthly:
      raw.pensionMatchMonthly != null ? moneyInput(raw.pensionMatchMonthly) : "",
    commutingMonthly: moneyInput(raw.commutingMonthlyCost ?? raw.commutingMonthly ?? 0),
    expectedRaisePct: percentInput(
      raw.expectedAnnualRaiseBps ?? raw.promotionExpectationBps ?? 0,
    ),
    promotionEnabled: raw.promotionRaiseBps != null && raw.promotionYear != null,
    promotionRaisePct: percentInput(raw.promotionRaiseBps ?? 0),
    promotionYear: raw.promotionYear != null ? String(raw.promotionYear) : "",
  };
}

function careerDraftFromParams(p: Item, fallback: CareerDraft): CareerDraft {
  return {
    memberId: String(p.memberId || fallback.memberId),
    employmentProfileId: String(p.employmentProfileId || ""),
    years: String(p.years ?? fallback.years),
    annualReturnPct: percentInput(p.annualReturnBps ?? 0),
    annualInflationPct: percentInput(p.annualInflationBps ?? 0),
    current: proposalFromParams(asRecord(p.current), "Atual"),
    alternative: proposalFromParams(asRecord(p.alternative), "Alternativa"),
  };
}

function unemploymentDraftFrom(p: Item) {
  const u = asRecord(p.unemployment);
  return {
    unemploymentEnabled: Boolean(u),
    unemploymentProbabilityPct: percentInput(u?.probabilityBpsPerMonth ?? 0),
    unemploymentMaxDuration: String(u?.maxDurationMonths ?? 6),
    unemploymentReplacementPct: percentInput(u?.replacementBps ?? 0),
  };
}

function monteCarloDraftFromParams(p: Item, fallback: MonteCarloExtendedDraft): MonteCarloExtendedDraft {
  return {
    initialAmount: moneyInput(p.initialAmount ?? 0),
    monthlyContribution: moneyInput(p.monthlyContribution ?? 0),
    months: String(p.months ?? (p.years != null ? Number(p.years) * 12 : fallback.months)),
    targetAmount: p.targetAmount != null ? moneyInput(p.targetAmount) : "",
    annualReturnPct: percentInput(p.annualReturnBps ?? 0),
    annualVolatilityPct: percentInput(p.annualVolatilityBps ?? 1000),
    simulations: String(p.simulations ?? 1000),
    seed: String(p.seed ?? 42),
    ...unemploymentDraftFrom(p),
  };
}

function retirementMcDraftFromParams(p: Item, fallback: RetirementMcDraft): RetirementMcDraft {
  return {
    currentAge: String(p.currentAge ?? fallback.currentAge),
    retirementAge: String(p.retirementAge ?? fallback.retirementAge),
    lifeExpectancy: String(p.lifeExpectancy ?? fallback.lifeExpectancy),
    currentAmount: moneyInput(p.currentAmount ?? 0),
    monthlyContribution: moneyInput(p.monthlyContribution ?? 0),
    monthlyExpense: moneyInput(p.monthlyExpense ?? 0),
    otherIncome: moneyInput(p.otherIncome ?? 0),
    annualReturnPct: percentInput(p.annualReturnBps ?? 400),
    retirementReturnPct: percentInput(p.retirementReturnBps ?? p.annualReturnBps ?? 400),
    annualVolatilityPct: percentInput(p.annualVolatilityBps ?? 1000),
    retirementVolatilityPct: percentInput(p.retirementVolatilityBps ?? p.annualVolatilityBps ?? 1000),
    annualInflationPct: percentInput(p.annualInflationBps ?? 0),
    simulations: String(p.simulations ?? 1000),
    seed: String(p.seed ?? 42),
    ...unemploymentDraftFrom(p),
  };
}

function canonicalScenarioType(raw: unknown): string {
  const key = String(raw || "").trim().toLowerCase().replace(/-/g, "_");
  const map: Record<string, string> = {
    simulate_debt: "debt",
    amortizacao: "debt",
    simulate_cash_flow: "cash_flow",
    cashflow: "cash_flow",
    simulate_career: "career",
    simulate_monte_carlo: "monte_carlo",
    montecarlo: "monte_carlo",
    simulate_retirement_mc: "retirement_mc",
    retirement_monte_carlo: "retirement_mc",
    retirement_plan: "retirement",
    real_estate_plan: "real_estate",
  };
  return map[key] || key;
}

/* ------------------------------------------------------------------ */
/* Resultados                                                          */
/* ------------------------------------------------------------------ */

const looksLikeDebt = (o: Item) => "baseline" in o && "savings" in o;
const looksLikeCashFlow = (o: Item) => "scenario" in o && "yearly" in o;
const looksLikeCareer = (o: Item) => "comparison" in o && "current" in o;
const looksLikeMc = (o: Item) =>
  "percentiles" in o || "successBps" in o || "meanFinal" in o;
const looksLikeRetirementMc = (o: Item) =>
  "lastsBps" in o || "depletionAgePercentiles" in o;

function PercentileRows({ result }: { result: Item }) {
  const percentiles = asRecord(result.percentiles) ?? {};
  const rows: Array<[string, string]> = [
    ["p5", "Percentil 5 (p5)"],
    ["p10", "Percentil 10 (p10)"],
    ["p25", "Percentil 25 (p25)"],
    ["p50", "Percentil 50 (p50)"],
    ["p75", "Percentil 75 (p75)"],
    ["p90", "Percentil 90 (p90)"],
    ["p95", "Percentil 95 (p95)"],
  ];
  return (
    <dl className="meta-grid planning-meta-grid">
      {rows.map(([key, label]) => (
        <MetaItem key={key} label={label}>
          <Money value={pickNumber(percentiles, [key])} />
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
    </dl>
  );
}

function YearlyPercentileTable({ result }: { result: Item }) {
  const yearly: Item[] = Array.isArray(result.yearly)
    ? result.yearly.filter((row: any) => asRecord(row))
    : [];
  if (!yearly.length) return <p className="muted">Nenhuma série anual retornada.</p>;
  return (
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
          {yearly.map((point, index) => (
            <tr key={`${pickNumber(point, ["year"]) ?? index}-${pickNumber(point, ["month"]) ?? ""}`}>
              <td className="planning-year-cell">
                Ano {formatInt(pickNumber(point, ["year"]))}
                {pickNumber(point, ["month"]) != null &&
                  ` · mês ${formatInt(pickNumber(point, ["month"]))}`}
              </td>
              <td className="num"><Money value={pickNumber(point, ["p10"])} /></td>
              <td className="num"><Money value={pickNumber(point, ["p50"])} /></td>
              <td className="num"><Money value={pickNumber(point, ["p90"])} /></td>
            </tr>
          ))}
        </tbody>
      </table>
    </TableWrap>
  );
}

function UnemploymentFields({
  idPrefix,
  enabled,
  probability,
  maxDuration,
  replacement,
  onEnabled,
  onProbability,
  onMaxDuration,
  onReplacement,
}: {
  idPrefix: string;
  enabled: boolean;
  probability: string;
  maxDuration: string;
  replacement: string;
  onEnabled: (value: boolean) => void;
  onProbability: (value: string) => void;
  onMaxDuration: (value: string) => void;
  onReplacement: (value: string) => void;
}) {
  return (
    <>
      <label
        className="checkbox-field simulator-toggle"
        htmlFor={`${idPrefix}-unemployment-enabled`}
      >
        <input
          id={`${idPrefix}-unemployment-enabled`}
          type="checkbox"
          checked={enabled}
          onChange={(e) => onEnabled(e.target.checked)}
        />
        <span>
          Considerar desemprego na acumulação (probabilidade mensal de perder o
          emprego, com reposição parcial do aporte)
        </span>
      </label>
      {enabled && (
        <div className="planning-fields">
          <Field
            id={`${idPrefix}-unemployment-probability`}
            label="Probabilidade mensal de perda (%)"
            min="0"
            max="100"
            value={probability}
            onChange={onProbability}
          />
          <Field
            id={`${idPrefix}-unemployment-duration`}
            label="Duração máxima do desemprego (meses)"
            min="1"
            max="120"
            step="1"
            value={maxDuration}
            onChange={onMaxDuration}
          />
          <Field
            id={`${idPrefix}-unemployment-replacement`}
            label="Reposição do aporte no desemprego (%)"
            min="0"
            max="100"
            value={replacement}
            onChange={onReplacement}
          />
        </div>
      )}
    </>
  );
}

function ProposalFields({
  side,
  draft,
  prefix,
  onField,
}: {
  side: "current" | "alternative";
  draft: ProposalDraft;
  prefix: string;
  onField: (
    side: "current" | "alternative",
    key: keyof ProposalDraft,
    value: string | boolean,
  ) => void;
}) {
  const setField = (key: keyof ProposalDraft) => (value: string | boolean) =>
    onField(side, key, value);
  return (
    <div className="planning-fields">
      <Field
        id={`career-${side}-label`}
        label={`${prefix} — Rótulo`}
        type="text"
        value={draft.label}
        onChange={setField("label")}
      />
      <Field
        id={`career-${side}-salary`}
        label={`${prefix} — Salário mensal bruto (R$)`}
        min="0"
        value={draft.monthlySalary}
        onChange={setField("monthlySalary")}
      />
      <Field
        id={`career-${side}-hours`}
        label={`${prefix} — Horas semanais`}
        hint="Ex.: 40 ou 40,5 (uma casa decimal)."
        min="0"
        max="168"
        step="0.1"
        value={draft.weeklyHours}
        onChange={setField("weeklyHours")}
      />
      <Field
        id={`career-${side}-benefits`}
        label={`${prefix} — Benefícios mensais (R$)`}
        min="0"
        value={draft.benefitsMonthly}
        onChange={setField("benefitsMonthly")}
      />
      <Field
        id={`career-${side}-pension-pct`}
        label={`${prefix} — Contrapartida (% do salário)`}
        min="0"
        max="100"
        value={draft.pensionMatchPct}
        onChange={setField("pensionMatchPct")}
      />
      <Field
        id={`career-${side}-pension-monthly`}
        label={`${prefix} — Contrapartida mensal absoluta (R$, opcional)`}
        min="0"
        required={false}
        value={draft.pensionMatchMonthly}
        onChange={setField("pensionMatchMonthly")}
      />
      <Field
        id={`career-${side}-commuting`}
        label={`${prefix} — Deslocamento mensal (R$)`}
        min="0"
        value={draft.commutingMonthly}
        onChange={setField("commutingMonthly")}
      />
      <Field
        id={`career-${side}-raise`}
        label={`${prefix} — Reajuste anual esperado (% ao ano)`}
        value={draft.expectedRaisePct}
        onChange={setField("expectedRaisePct")}
      />
      <ToggleRow
        id={`career-${side}-promotion`}
        label={`${prefix} — Promoção pontual em um ano específico`}
        checked={draft.promotionEnabled}
        onChange={setField("promotionEnabled")}
      />
      {draft.promotionEnabled && (
        <>
          <Field
            id={`career-${side}-promotion-pct`}
            label={`${prefix} — Promoção pontual (% a partir do ano)`}
            value={draft.promotionRaisePct}
            onChange={setField("promotionRaisePct")}
          />
          <Field
            id={`career-${side}-promotion-year`}
            label={`${prefix} — Ano da promoção`}
            min="1"
            max="40"
            step="1"
            value={draft.promotionYear}
            onChange={setField("promotionYear")}
          />
        </>
      )}
    </div>
  );
}

function ToggleRow({
  id,
  label,
  checked,
  onChange,
}: {
  id: string;
  label: string;
  checked: boolean;
  onChange: (value: boolean) => void;
}) {
  return (
    <label className="checkbox-field simulator-toggle" htmlFor={id}>
      <input
        id={id}
        type="checkbox"
        checked={checked}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span>{label}</span>
    </label>
  );
}

/* ------------------------------------------------------------------ */
/* Componente principal                                                */
/* ------------------------------------------------------------------ */

const TABS: Array<{ id: TabId; label: string; icon: ReactNode }> = [
  { id: "debt", label: "Dívida", icon: <Scale size={16} aria-hidden="true" /> },
  { id: "cashFlow", label: "Fluxo de caixa", icon: <Wallet size={16} aria-hidden="true" /> },
  { id: "career", label: "Carreira", icon: <Briefcase size={16} aria-hidden="true" /> },
  { id: "monteCarloExtended", label: "Monte Carlo estendido", icon: <Dices size={16} aria-hidden="true" /> },
  { id: "retirementMc", label: "Aposentadoria (Monte Carlo)", icon: <PiggyBank size={16} aria-hidden="true" /> },
  { id: "incomeLoss", label: "Perda de renda", icon: <Users size={16} aria-hidden="true" /> },
  { id: "saved", label: "Cenários salvos", icon: <Bookmark size={16} aria-hidden="true" /> },
  { id: "employment", label: "Vínculos empregatícios", icon: <Users size={16} aria-hidden="true" /> },
];

export default function ExtendedSimulators({
  state,
  simulate,
  execute,
}: ExtendedSimulatorsProps) {
  const [tab, setTab] = useState<TabId>("debt");
  const members: Item[] = Array.isArray(state.members) ? state.members : [];
  const profiles = visibleProfiles(state);
  const loans = loanAccounts(state);
  const familyOff = state.privacy?.modules?.family === false;

  /* -- defaults com sugestões do snapshot -- */
  const [debt, setDebt] = useState<DebtDraft>(() => {
    const firstLoan = loans[0];
    if (firstLoan) {
      const remaining =
        firstLoan.totalInstallments != null && firstLoan.paidInstallments != null
          ? Number(firstLoan.totalInstallments) - Number(firstLoan.paidInstallments)
          : Number(firstLoan.loanTermMonths || 24);
      return {
        accountId: String(firstLoan.id || ""),
        principal: moneyInput(firstLoan.outstandingBalance ?? firstLoan.loanPrincipal ?? 0),
        annualRatePct: percentInput(firstLoan.loanAnnualRateBps ?? 0),
        months: String(remaining > 0 ? remaining : 24),
        system: firstLoan.loanSystem === "sac" ? "sac" : "price",
        extraMonthly: "0",
        extraAnnual: "0",
        extraOnce: "0",
        extraOnceMonth: "1",
      };
    }
    return {
      accountId: "",
      principal: "12000",
      annualRatePct: "12",
      months: "24",
      system: "price",
      extraMonthly: "0",
      extraAnnual: "0",
      extraOnce: "0",
      extraOnceMonth: "1",
    };
  });
  const [debtResult, setDebtResult] = useState<Item | null>(null);
  const [debtParams, setDebtParams] = useState<Item | null>(null);
  const [debtError, setDebtError] = useState("");
  const [debtBusy, setDebtBusy] = useState(false);

  const [cashFlow, setCashFlow] = useState<CashFlowDraft>(() => ({
    months: "120",
    memberId: String(state.privacy?.memberId || members[0]?.id || ""),
    monthlyIncome: derivedMonthlyAvg(state, "income"),
    monthlyExpense: derivedMonthlyAvg(state, "expense"),
    initialCash: suggestedMoney(state, "cash"),
    initialInvestments: suggestedMoney(state, "investments"),
    annualReturnPct: "4",
    annualInflationPct: "4",
    annualIncomeGrowthPct: "0",
    salaryIncreasePct: "0",
    salaryIncreaseMonth: "1",
    expenseReductionPct: "0",
    expenseChangeMonth: "1",
    incomeLossEnabled: false,
    lossStartMonth: "1",
    lossDurationMonths: "6",
    lossReplacementPct: "0",
    childEnabled: false,
    childStartMonth: "1",
    childOneTimeCost: "0",
    childMonthlyCost: "0",
    childEducationMonthlyCost: "0",
    childEducationStartMonth: "1",
    childEducationEndMonth: "",
    fxEnabled: false,
    fxMonth: "1",
    fxVariationPct: "0",
    fxForeignAmount:
      foreignInvestmentsBrl(state) > 0
        ? (foreignInvestmentsBrl(state) / 100).toFixed(2)
        : "",
    marketEnabled: false,
    marketDropPct: "20",
    marketStartMonth: "1",
    marketDurationMonths: "1",
    marketRecoveryMonths: "12",
  }));
  const [cashFlowResult, setCashFlowResult] = useState<Item | null>(null);
  const [cashFlowParams, setCashFlowParams] = useState<Item | null>(null);
  const [cashFlowError, setCashFlowError] = useState("");
  const [cashFlowBusy, setCashFlowBusy] = useState(false);

  const [career, setCareer] = useState<CareerDraft>(() => {
    const memberId = String(state.privacy?.memberId || members[0]?.id || "");
    const profile =
      profiles.find((p) => String(p.memberId) === memberId) || profiles[0];
    return {
      memberId,
      employmentProfileId: profile ? String(profile.id || "") : "",
      years: "10",
      annualReturnPct: "0",
      annualInflationPct: "4",
      current: profile
        ? proposalFromProfile(profile)
        : emptyProposal("Atual"),
      alternative: {
        ...emptyProposal("Alternativa"),
        monthlySalary: profile ? moneyInput(profile.monthlySalary) : "",
      },
    };
  });
  const [careerResult, setCareerResult] = useState<Item | null>(null);
  const [careerParams, setCareerParams] = useState<Item | null>(null);
  const [careerError, setCareerError] = useState("");
  const [careerBusy, setCareerBusy] = useState(false);

  const [mcExtended, setMcExtended] = useState<MonteCarloExtendedDraft>(() => ({
    initialAmount: suggestedMoney(state, "investments") || "10000",
    monthlyContribution: "500",
    months: "120",
    targetAmount: "",
    annualReturnPct: "5",
    annualVolatilityPct: "10",
    simulations: "1000",
    seed: "42",
    unemploymentEnabled: false,
    unemploymentProbabilityPct: "0.5",
    unemploymentMaxDuration: "6",
    unemploymentReplacementPct: "0",
  }));
  const [mcExtendedResult, setMcExtendedResult] = useState<Item | null>(null);
  const [mcExtendedBaseline, setMcExtendedBaseline] = useState<Item | null>(null);
  const [mcExtendedParams, setMcExtendedParams] = useState<Item | null>(null);
  const [mcExtendedError, setMcExtendedError] = useState("");
  const [mcExtendedBusy, setMcExtendedBusy] = useState(false);

  const [retirementMc, setRetirementMc] = useState<RetirementMcDraft>(() => ({
    currentAge: "30",
    retirementAge: "65",
    lifeExpectancy: "90",
    currentAmount: suggestedMoney(state, "investments"),
    monthlyContribution: "500",
    monthlyExpense: "3000",
    otherIncome: "0",
    annualReturnPct: "4",
    retirementReturnPct: "4",
    annualVolatilityPct: "10",
    retirementVolatilityPct: "8",
    annualInflationPct: "3",
    simulations: "1000",
    seed: "42",
    unemploymentEnabled: false,
    unemploymentProbabilityPct: "0.5",
    unemploymentMaxDuration: "6",
    unemploymentReplacementPct: "0",
  }));
  const [retirementMcResult, setRetirementMcResult] = useState<Item | null>(null);
  const [retirementMcParams, setRetirementMcParams] = useState<Item | null>(null);
  const [retirementMcError, setRetirementMcError] = useState("");
  const [retirementMcBusy, setRetirementMcBusy] = useState(false);

  const [loadedBanner, setLoadedBanner] = useState<{
    name: string;
    summary: Item;
  } | null>(null);

  const setDebtField = (key: keyof DebtDraft) => (value: string) =>
    setDebt((d) => ({ ...d, [key]: value }));
  const setCashFlowField = (key: keyof CashFlowDraft) => (value: string | boolean) =>
    setCashFlow((d) => ({ ...d, [key]: value }));
  const setMcField = (key: keyof MonteCarloExtendedDraft) => (value: string | boolean) =>
    setMcExtended((d) => ({ ...d, [key]: value }));
  const setRetirementMcField = (key: keyof RetirementMcDraft) => (value: string | boolean) =>
    setRetirementMc((d) => ({ ...d, [key]: value }));

  /* -- executores (formulário e carregamento compartilham) -- */

  async function executeDebt(params: Item) {
    setDebtBusy(true);
    setDebtError("");
    try {
      const raw = await simulate({ type: "simulate_debt", parameters: params });
      const result = unwrapResult(raw, "debtSimulation", looksLikeDebt);
      if (!result) {
        throw new Error(
          "Resposta inesperada do backend: nenhum resultado de amortização de dívida foi retornado. Verifique a resposta do backend e tente novamente.",
        );
      }
      setDebtResult(result);
      setDebtParams(params);
    } catch (caught) {
      setDebtError(errMessage(caught));
    } finally {
      setDebtBusy(false);
    }
  }

  async function executeCashFlow(params: Item) {
    setCashFlowBusy(true);
    setCashFlowError("");
    try {
      const raw = await simulate({ type: "simulate_cash_flow", parameters: params });
      const result = unwrapResult(raw, "cashFlowScenario", looksLikeCashFlow);
      if (!result) {
        throw new Error(
          "Resposta inesperada do backend: nenhum cenário de fluxo de caixa foi retornado. Verifique a resposta do backend e tente novamente.",
        );
      }
      setCashFlowResult(result);
      setCashFlowParams(params);
    } catch (caught) {
      setCashFlowError(errMessage(caught));
    } finally {
      setCashFlowBusy(false);
    }
  }

  async function executeCareer(params: Item) {
    setCareerBusy(true);
    setCareerError("");
    try {
      const raw = await simulate({ type: "simulate_career", parameters: params });
      const result = unwrapResult(raw, "careerComparison", looksLikeCareer);
      if (!result) {
        throw new Error(
          "Resposta inesperada do backend: nenhuma comparação de carreira foi retornada. Verifique a resposta do backend e tente novamente.",
        );
      }
      setCareerResult(result);
      setCareerParams(params);
    } catch (caught) {
      setCareerError(errMessage(caught));
    } finally {
      setCareerBusy(false);
    }
  }

  async function executeMonteCarloExtended(params: Item) {
    setMcExtendedBusy(true);
    setMcExtendedError("");
    setMcExtendedBaseline(null);
    try {
      const raw = await simulate({ type: "simulate_monte_carlo", parameters: params });
      const result = unwrapResult(raw, "monteCarloExtended", looksLikeMc);
      if (!result) {
        throw new Error(
          "Resposta inesperada do backend: nenhum resultado de Monte Carlo foi retornado. Verifique a resposta do backend e tente novamente.",
        );
      }
      setMcExtendedResult(result);
      setMcExtendedParams(params);
      // Com desemprego, roda a mesma semente sem ele para mostrar a diferença.
      if (params.unemployment) {
        const { unemployment: _omit, ...withoutParams } = params;
        try {
          const baseRaw = await simulate({
            type: "simulate_monte_carlo",
            parameters: withoutParams,
          });
          const baseline = unwrapResult(baseRaw, "monteCarloExtended", looksLikeMc);
          if (baseline) setMcExtendedBaseline(baseline);
        } catch {
          setMcExtendedBaseline(null);
        }
      }
    } catch (caught) {
      setMcExtendedError(errMessage(caught));
    } finally {
      setMcExtendedBusy(false);
    }
  }

  async function executeRetirementMc(params: Item) {
    setRetirementMcBusy(true);
    setRetirementMcError("");
    try {
      const raw = await simulate({ type: "simulate_retirement_mc", parameters: params });
      const result = unwrapResult(raw, "retirementMonteCarlo", looksLikeRetirementMc);
      if (!result) {
        throw new Error(
          "Resposta inesperada do backend: nenhum resultado de Monte Carlo de aposentadoria foi retornado. Verifique a resposta do backend e tente novamente.",
        );
      }
      setRetirementMcResult(result);
      setRetirementMcParams(params);
    } catch (caught) {
      setRetirementMcError(errMessage(caught));
    } finally {
      setRetirementMcBusy(false);
    }
  }

  /* -- submissões -- */

  async function runDebt(event: FormEvent) {
    event.preventDefault();
    let params: Item;
    try {
      params = buildDebtParams(debt);
    } catch (caught) {
      setDebtError(errMessage(caught));
      return;
    }
    setLoadedBanner(null);
    await executeDebt(params);
  }

  async function runCashFlow(event: FormEvent) {
    event.preventDefault();
    let params: Item;
    try {
      params = buildCashFlowParams(cashFlow);
    } catch (caught) {
      setCashFlowError(errMessage(caught));
      return;
    }
    setLoadedBanner(null);
    await executeCashFlow(params);
  }

  async function runCareer(event: FormEvent) {
    event.preventDefault();
    let params: Item;
    try {
      params = buildCareerParams(career);
    } catch (caught) {
      setCareerError(errMessage(caught));
      return;
    }
    setLoadedBanner(null);
    await executeCareer(params);
  }

  async function runMonteCarloExtended(event: FormEvent) {
    event.preventDefault();
    let params: Item;
    try {
      params = buildMonteCarloExtendedParams(mcExtended);
    } catch (caught) {
      setMcExtendedError(errMessage(caught));
      return;
    }
    setLoadedBanner(null);
    await executeMonteCarloExtended(params);
  }

  async function runRetirementMc(event: FormEvent) {
    event.preventDefault();
    let params: Item;
    try {
      params = buildRetirementMcParams(retirementMc);
    } catch (caught) {
      setRetirementMcError(errMessage(caught));
      return;
    }
    setLoadedBanner(null);
    await executeRetirementMc(params);
  }

  /* -- carregar cenário salvo -- */

  function loadScenario(scenario: Item) {
    const params = asRecord(scenario.parameters) ?? {};
    const summary = asRecord(scenario.summary) ?? {};
    const type = canonicalScenarioType(scenario.type);
    setLoadedBanner({ name: String(scenario.name || "Cenário salvo"), summary });
    setTab("saved");
    switch (type) {
      case "debt": {
        setDebt((current) => debtDraftFromParams(params, current));
        setTab("debt");
        void executeDebt(params);
        break;
      }
      case "cash_flow": {
        setCashFlow((current) => cashFlowDraftFromParams(params, current));
        setTab("cashFlow");
        void executeCashFlow(params);
        break;
      }
      case "career": {
        setCareer((current) => careerDraftFromParams(params, current));
        setTab("career");
        void executeCareer(params);
        break;
      }
      case "monte_carlo": {
        setMcExtended((current) => monteCarloDraftFromParams(params, current));
        setTab("monteCarloExtended");
        void executeMonteCarloExtended(params);
        break;
      }
      case "retirement_mc": {
        setRetirementMc((current) => retirementMcDraftFromParams(params, current));
        setTab("retirementMc");
        void executeRetirementMc(params);
        break;
      }
      default:
        // Cenários clássicos/planejamento avançado: o resumo salvo fica no
        // banner abaixo e os parâmetros podem ser reabertos nas seções
        // correspondentes desta página.
        break;
    }
  }

  /* -- carreira: helpers -- */

  function selectEmploymentProfile(profileId: string) {
    const profile = profiles.find((p) => String(p.id) === profileId);
    setCareer((current) => ({
      ...current,
      employmentProfileId: profileId,
      memberId: profile
        ? String(profile.memberId || current.memberId)
        : current.memberId,
      current: profile
        ? proposalFromProfile(profile)
        : current.current,
    }));
  }

  function setProposalField(
    side: "current" | "alternative",
    key: keyof ProposalDraft,
    value: string | boolean,
  ) {
    setCareer((current) => ({
      ...current,
      [side]: { ...current[side], [key]: value },
    }));
  }

  const debtBaseline = asRecord(debtResult?.baseline);
  const debtScenario = asRecord(debtResult?.scenario);
  const debtSavings = asRecord(debtResult?.savings);
  const debtSchedule: Item[] = Array.isArray(debtResult?.schedule)
    ? debtResult.schedule
    : [];
  const cashScenario = asRecord(cashFlowResult?.scenario);
  const cashBaseline = asRecord(cashFlowResult?.baseline);
  const cashDifference = asRecord(cashFlowResult?.difference);
  const cashBasis = asRecord(cashFlowResult?.basis);
  const cashYearly: Item[] = Array.isArray(cashFlowResult?.yearly)
    ? cashFlowResult.yearly
    : [];
  const careerComparison = asRecord(careerResult?.comparison);
  const careerCurrent = asRecord(careerResult?.current);
  const careerAlternative = asRecord(careerResult?.alternative);
  const careerGoalImpact = asRecord(careerResult?.goalImpact);
  const mcUnemployment = asRecord(mcExtendedResult?.unemployment);
  const retMcUnemployment = asRecord(retirementMcResult?.unemployment);
  const retMcDepletion = asRecord(retirementMcResult?.depletionAgePercentiles);

  return (
    <section
      className="planning-advanced simulator-extended"
      aria-labelledby="simulator-extended-title"
    >
      <div className="card section-space">
        <div className="panel-head planning-head">
          <div>
            <h2 id="simulator-extended-title">Simuladores específicos</h2>
            <p className="subtitle">
              Dívida, fluxo de caixa com choques, carreira e Monte Carlo com
              desemprego — sempre apenas simulações, sem alterar contas, metas
              ou lançamentos. Valores atuais da carteira e da renda visíveis
              são sugeridos nos campos; salvar um cenário é a única gravação.
            </p>
          </div>
          <Calculator size={20} aria-hidden="true" />
        </div>
        <div
          className="planning-tabs"
          role="tablist"
          aria-label="Tipos de simuladores"
        >
          {TABS.map((item) => {
            const selected = tab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                role="tab"
                id={`simulator-tab-${item.id}`}
                aria-selected={selected}
                aria-controls={`simulator-panel-${item.id}`}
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

      {loadedBanner && (
        <div className="card section-space simulator-loaded" role="status">
          <h3>Cenário carregado: {loadedBanner.name}</h3>
          <p className="subtitle">
            Parâmetros restaurados na aba correspondente; o resultado abaixo é
            o resumo salvo (reexecutado quando possível). Confira as premissas
            antes de decidir — nada foi aplicado aos seus dados.
          </p>
          {Object.keys(loadedBanner.summary).length > 0 && (
            <dl className="meta-grid planning-meta-grid">
              {Object.entries(loadedBanner.summary)
                .slice(0, 8)
                .map(([key, value]) => (
                  <MetaItem key={key} label={key}>
                    {typeof value === "number" ? (
                      /Cents|Real|Nominal|Final|Interest|Amount|Difference|Impact|Total|P50|Mean/i.test(
                        key,
                      ) ? (
                        <Money value={value} />
                      ) : (
                        formatInt(value)
                      )
                    ) : (
                      String(value)
                    )}
                  </MetaItem>
                ))}
            </dl>
          )}
        </div>
      )}

      {tab === "debt" && (
        <div role="tabpanel" id="simulator-panel-debt" aria-labelledby="simulator-tab-debt">
          <div className="card section-space">
            <div className="panel-head">
              <div>
                <h3>Amortização de dívida</h3>
                <p className="subtitle">
                  PRICE ou SAC com amortização extra mensal, anual e única:
                  juros totais, meses e valor economizados frente à linha de
                  base sem extras.
                </p>
              </div>
            </div>
            <form onSubmit={runDebt} noValidate>
              <fieldset className="planning-fieldset" disabled={debtBusy}>
                <fieldset className="planning-group">
                  <legend>Empréstimo</legend>
                  {loans.length > 0 && (
                    <div className="planning-fields">
                      <div className="planning-field">
                        <label className="field" htmlFor="debt-account">
                          <span>Conta de financiamento (sugestão da carteira)</span>
                          <select
                            id="debt-account"
                            value={debt.accountId}
                            onChange={(e) => {
                              const accountId = e.target.value;
                              const account = loans.find(
                                (a) => String(a.id) === accountId,
                              );
                              setDebtField("accountId")(accountId);
                              if (account) {
                                const remaining =
                                  account.totalInstallments != null &&
                                  account.paidInstallments != null
                                    ? Number(account.totalInstallments) -
                                      Number(account.paidInstallments)
                                    : Number(account.loanTermMonths || 24);
                                setDebt((d) => ({
                                  ...d,
                                  principal: moneyInput(
                                    account.outstandingBalance ??
                                      account.loanPrincipal ??
                                      0,
                                  ),
                                  annualRatePct: percentInput(
                                    account.loanAnnualRateBps ?? 0,
                                  ),
                                  months: String(remaining > 0 ? remaining : 24),
                                  system:
                                    account.loanSystem === "sac"
                                      ? "sac"
                                      : "price",
                                }));
                              }
                            }}
                          >
                            <option value="">Informar valores manualmente</option>
                            {loans.map((account) => (
                              <option key={String(account.id)} value={String(account.id)}>
                                {String(account.name || "Financiamento")}
                                {account.outstandingBalance != null &&
                                  ` · devedor ${new Intl.NumberFormat("pt-BR", { style: "currency", currency: "BRL" }).format(Number(account.outstandingBalance) / 100)}`}
                              </option>
                            ))}
                          </select>
                        </label>
                      </div>
                    </div>
                  )}
                  <div className="planning-fields">
                    <Field
                      id="debt-principal"
                      label="Saldo devedor (R$)"
                      hint="Principal atual da dívida, na moeda informada ao backend."
                      min="0"
                      value={debt.principal}
                      onChange={setDebtField("principal")}
                    />
                    <Field
                      id="debt-rate"
                      label="Taxa de juros anual (% ao ano)"
                      min="0"
                      max="1000"
                      value={debt.annualRatePct}
                      onChange={setDebtField("annualRatePct")}
                    />
                    <Field
                      id="debt-months"
                      label="Prazo (meses)"
                      min="1"
                      max="600"
                      step="1"
                      value={debt.months}
                      onChange={setDebtField("months")}
                    />
                    <div className="planning-field">
                      <label className="field" htmlFor="debt-system">
                        <span>Sistema de amortização</span>
                        <select
                          id="debt-system"
                          value={debt.system}
                          onChange={(e) =>
                            setDebtField("system")(
                              e.target.value as "price" | "sac",
                            )
                          }
                        >
                          <option value="price">PRICE (parcelas constantes)</option>
                          <option value="sac">SAC (amortização constante)</option>
                        </select>
                      </label>
                    </div>
                  </div>
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Amortizações extras</legend>
                  <div className="planning-fields">
                    <Field
                      id="debt-extra-monthly"
                      label="Extra mensal (R$)"
                      min="0"
                      value={debt.extraMonthly}
                      onChange={setDebtField("extraMonthly")}
                    />
                    <Field
                      id="debt-extra-annual"
                      label="Extra anual (R$, a cada 12 meses)"
                      min="0"
                      value={debt.extraAnnual}
                      onChange={setDebtField("extraAnnual")}
                    />
                    <Field
                      id="debt-extra-once"
                      label="Extra único (R$)"
                      min="0"
                      value={debt.extraOnce}
                      onChange={setDebtField("extraOnce")}
                    />
                    <Field
                      id="debt-extra-once-month"
                      label="Mês do extra único"
                      min="1"
                      max="600"
                      step="1"
                      value={debt.extraOnceMonth}
                      onChange={setDebtField("extraOnceMonth")}
                    />
                  </div>
                </fieldset>
                {debtError && <ErrorAlert message={debtError} />}
                <div className="actions">
                  <button type="submit" className="button" disabled={debtBusy}>
                    <Play size={16} aria-hidden="true" />
                    <span>{debtBusy ? "Simulando..." : "Simular amortização"}</span>
                  </button>
                </div>
              </fieldset>
            </form>
          </div>
          {debtResult && (
            <>
              <div className="cards section-space planning-cards">
                <MetricCard
                  label="Juros economizados"
                  icon={<Scale size={15} aria-hidden="true" />}
                  note="Total de juros do cenário com extras frente à linha de base."
                >
                  <Money value={pickNumber(debtSavings, ["interestSaved"])} />
                </MetricCard>
                <MetricCard
                  label="Meses economizados"
                  icon={<Target size={15} aria-hidden="true" />}
                  note="Antecipação da quitação graças às amortizações extras."
                >
                  {formatInt(pickNumber(debtSavings, ["monthsSaved"]))}
                </MetricCard>
                <MetricCard
                  label="Juros totais (cenário)"
                  icon={<TrendingUp size={15} aria-hidden="true" />}
                  note="Juros totais da simulação com as amortizações extras."
                >
                  <Money value={pickNumber(debtScenario, ["totalInterest"])} />
                </MetricCard>
                <MetricCard
                  label="Quitação no cenário"
                  icon={<Wallet size={15} aria-hidden="true" />}
                  note={`Base: ${formatInt(pickNumber(debtBaseline, ["monthsToPayoff"]))} meses`}
                >
                  {formatInt(pickNumber(debtScenario, ["monthsToPayoff"]))} meses
                </MetricCard>
              </div>
              <div className="card section-space">
                <h3>Base × cenário com extras</h3>
                <dl className="meta-grid planning-meta-grid">
                  <MetaItem label="Juros totais (base sem extras)">
                    <Money value={pickNumber(debtBaseline, ["totalInterest"])} />
                  </MetaItem>
                  <MetaItem label="Juros totais (cenário)">
                    <Money value={pickNumber(debtScenario, ["totalInterest"])} />
                  </MetaItem>
                  <MetaItem label="Total pago (base)">
                    <Money value={pickNumber(debtBaseline, ["totalPaid"])} />
                  </MetaItem>
                  <MetaItem label="Total pago (cenário)">
                    <Money value={pickNumber(debtScenario, ["totalPaid"])} />
                  </MetaItem>
                  <MetaItem label="Extras efetivamente pagos">
                    <Money value={pickNumber(debtScenario, ["totalExtraPaid"])} />
                  </MetaItem>
                  <MetaItem label="Primeira parcela (cenário)">
                    <Money value={pickNumber(debtScenario, ["firstPayment"])} />
                  </MetaItem>
                  <MetaItem label="Última parcela (cenário)">
                    <Money value={pickNumber(debtScenario, ["lastPayment"])} />
                  </MetaItem>
                  <MetaItem label="Diferença no total pago">
                    <Money value={pickNumber(debtSavings, ["totalPaidDifference"])} />
                  </MetaItem>
                </dl>
                {debtSchedule.length > 0 && (
                  <details className="simulator-details">
                    <summary>
                      Cronograma mês a mês do cenário ({debtSchedule.length}{" "}
                      meses até a quitação)
                    </summary>
                    <TableWrap className="planning-table-wrap">
                      <table className="list planning-table">
                        <thead>
                          <tr>
                            <th>Mês</th>
                            <th className="num">Pagamento</th>
                            <th className="num">Juros</th>
                            <th className="num">Principal</th>
                            <th className="num">Extra</th>
                            <th className="num">Saldo após</th>
                          </tr>
                        </thead>
                        <tbody>
                          {debtSchedule.map((row) => (
                            <tr key={String(row.month)}>
                              <td>{formatInt(pickNumber(row, ["month"]))}</td>
                              <td className="num"><Money value={pickNumber(row, ["payment"])} /></td>
                              <td className="num"><Money value={pickNumber(row, ["interest"])} /></td>
                              <td className="num"><Money value={pickNumber(row, ["principal"])} /></td>
                              <td className="num"><Money value={pickNumber(row, ["extraPrincipal"])} /></td>
                              <td className="num"><Money value={pickNumber(row, ["balanceAfter"])} /></td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </TableWrap>
                  </details>
                )}
              </div>
              <AssumptionsBlock result={debtResult} />
              {debtParams && (
                <SaveScenarioForm
                  state={state}
                  execute={execute}
                  type="debt"
                  parameters={debtParams}
                  summary={{
                    totalInterest: pickNumber(debtScenario, ["totalInterest"]) ?? null,
                    baselineTotalInterest: pickNumber(debtBaseline, ["totalInterest"]) ?? null,
                    interestSaved: pickNumber(debtSavings, ["interestSaved"]) ?? null,
                    monthsSaved: pickNumber(debtSavings, ["monthsSaved"]) ?? null,
                    monthsToPayoff: pickNumber(debtScenario, ["monthsToPayoff"]) ?? null,
                    totalExtraPaid: pickNumber(debtScenario, ["totalExtraPaid"]) ?? null,
                  }}
                  idPrefix="save-debt"
                />
              )}
            </>
          )}
        </div>
      )}

      {tab === "cashFlow" && (
        <div role="tabpanel" id="simulator-panel-cashFlow" aria-labelledby="simulator-tab-cashFlow">
          <div className="card section-space">
            <div className="panel-head">
              <div>
                <h3>Fluxo de caixa com choques</h3>
                <p className="subtitle">
                  Renda e despesas atuais sugeridas do histórico visível, com
                  aumento, corte, perda temporária de renda, filhos, câmbio e
                  choque de mercado combináveis — em reais de hoje e nominais.
                </p>
              </div>
            </div>
            <form onSubmit={runCashFlow} noValidate>
              <fieldset className="planning-fieldset" disabled={cashFlowBusy}>
                <fieldset className="planning-group">
                  <legend>Base atual (sugestões do snapshot)</legend>
                  <div className="planning-fields">
                    <div className="planning-field">
                      <label className="field" htmlFor="cashflow-member">
                        <span>Integrante (fallback de renda)</span>
                        <select
                          id="cashflow-member"
                          value={cashFlow.memberId}
                          onChange={(e) => setCashFlowField("memberId")(e.target.value)}
                        >
                          <option value="">Toda a família (histórico)</option>
                          {members.map((member) => (
                            <option key={String(member.id)} value={String(member.id)}>
                              {String(member.name || "Integrante sem nome")}
                            </option>
                          ))}
                        </select>
                      </label>
                    </div>
                    <Field id="cashflow-months" label="Horizonte (meses)" min="1" max="600" step="1" value={cashFlow.months} onChange={setCashFlowField("months")} />
                    <Field id="cashflow-income" label="Renda mensal atual (R$)" hint="Sugerida pela média dos últimos 3 meses fechados visíveis." min="0" value={cashFlow.monthlyIncome} onChange={setCashFlowField("monthlyIncome")} />
                    <Field id="cashflow-expense" label="Despesa mensal atual (R$)" hint="Sugerida pela média dos últimos 3 meses fechados visíveis." min="0" value={cashFlow.monthlyExpense} onChange={setCashFlowField("monthlyExpense")} />
                    <Field id="cashflow-initial-cash" label="Caixa inicial (R$)" hint="Sugerido do saldo disponível atual." min="0" value={cashFlow.initialCash} onChange={setCashFlowField("initialCash")} />
                    <Field id="cashflow-initial-investments" label="Investimentos iniciais (R$)" hint="Sugerido do total atual em investimentos." min="0" value={cashFlow.initialInvestments} onChange={setCashFlowField("initialInvestments")} />
                    <Field id="cashflow-return" label="Retorno real anual (% ao ano)" value={cashFlow.annualReturnPct} onChange={setCashFlowField("annualReturnPct")} />
                    <Field id="cashflow-inflation" label="Inflação anual (% ao ano)" value={cashFlow.annualInflationPct} onChange={setCashFlowField("annualInflationPct")} />
                    <Field id="cashflow-growth" label="Crescimento anual da renda (% ao ano)" value={cashFlow.annualIncomeGrowthPct} onChange={setCashFlowField("annualIncomeGrowthPct")} />
                  </div>
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Mudanças permanentes</legend>
                  <div className="planning-fields">
                    <Field id="cashflow-salary-increase" label="Aumento salarial permanente (%)" value={cashFlow.salaryIncreasePct} onChange={setCashFlowField("salaryIncreasePct")} />
                    <Field id="cashflow-salary-month" label="Mês do aumento salarial" min="1" max="600" step="1" value={cashFlow.salaryIncreaseMonth} onChange={setCashFlowField("salaryIncreaseMonth")} />
                    <Field id="cashflow-expense-reduction" label="Redução permanente de despesas (%)" min="0" max="100" value={cashFlow.expenseReductionPct} onChange={setCashFlowField("expenseReductionPct")} />
                    <Field id="cashflow-expense-month" label="Mês da redução de despesas" min="1" max="600" step="1" value={cashFlow.expenseChangeMonth} onChange={setCashFlowField("expenseChangeMonth")} />
                  </div>
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Perda temporária de renda</legend>
                  <ToggleRow id="cashflow-loss-enabled" label="Simular perda temporária de renda" checked={cashFlow.incomeLossEnabled} onChange={setCashFlowField("incomeLossEnabled")} />
                  {cashFlow.incomeLossEnabled && (
                    <div className="planning-fields">
                      <Field id="cashflow-loss-start" label="Mês de início da perda" min="1" max="600" step="1" value={cashFlow.lossStartMonth} onChange={setCashFlowField("lossStartMonth")} />
                      <Field id="cashflow-loss-duration" label="Duração da perda (meses)" min="1" max="600" step="1" value={cashFlow.lossDurationMonths} onChange={setCashFlowField("lossDurationMonths")} />
                      <Field id="cashflow-loss-replacement" label="Reposição da renda durante a perda (%)" min="0" max="100" value={cashFlow.lossReplacementPct} onChange={setCashFlowField("lossReplacementPct")} />
                    </div>
                  )}
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Filho</legend>
                  <ToggleRow id="cashflow-child-enabled" label="Incluir nascimento de um filho" checked={cashFlow.childEnabled} onChange={setCashFlowField("childEnabled")} />
                  {cashFlow.childEnabled && (
                    <div className="planning-fields">
                      <Field id="cashflow-child-start" label="Mês de nascimento" min="1" max="600" step="1" value={cashFlow.childStartMonth} onChange={setCashFlowField("childStartMonth")} />
                      <Field id="cashflow-child-once" label="Custo único (R$)" min="0" value={cashFlow.childOneTimeCost} onChange={setCashFlowField("childOneTimeCost")} />
                      <Field id="cashflow-child-monthly" label="Custo mensal (R$)" min="0" value={cashFlow.childMonthlyCost} onChange={setCashFlowField("childMonthlyCost")} />
                      <Field id="cashflow-child-education" label="Educação mensal (R$)" min="0" value={cashFlow.childEducationMonthlyCost} onChange={setCashFlowField("childEducationMonthlyCost")} />
                      <Field id="cashflow-child-education-start" label="Início da educação (mês)" min="1" max="600" step="1" value={cashFlow.childEducationStartMonth} onChange={setCashFlowField("childEducationStartMonth")} />
                      <Field id="cashflow-child-education-end" label="Fim da educação (mês, opcional)" min="1" max="600" step="1" required={false} value={cashFlow.childEducationEndMonth} onChange={setCashFlowField("childEducationEndMonth")} />
                    </div>
                  )}
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Câmbio e mercado</legend>
                  <ToggleRow id="cashflow-fx-enabled" label="Simular variação cambial única" checked={cashFlow.fxEnabled} onChange={setCashFlowField("fxEnabled")} />
                  {cashFlow.fxEnabled && (
                    <div className="planning-fields">
                      <Field id="cashflow-fx-month" label="Câmbio — mês do choque" min="1" max="600" step="1" value={cashFlow.fxMonth} onChange={setCashFlowField("fxMonth")} />
                      <Field id="cashflow-fx-variation" label="Câmbio — variação única (%)" value={cashFlow.fxVariationPct} onChange={setCashFlowField("fxVariationPct")} />
                      <Field id="cashflow-fx-amount" label="Investimentos no exterior em reais (R$, opcional)" hint="Vazio usa o valor da carteira visível em moeda estrangeira." min="0" required={false} value={cashFlow.fxForeignAmount} onChange={setCashFlowField("fxForeignAmount")} />
                    </div>
                  )}
                  <ToggleRow id="cashflow-market-enabled" label="Simular choque de mercado" checked={cashFlow.marketEnabled} onChange={setCashFlowField("marketEnabled")} />
                  {cashFlow.marketEnabled && (
                    <div className="planning-fields">
                      <Field id="cashflow-market-drop" label="Mercado — queda única (%)" min="0" max="100" value={cashFlow.marketDropPct} onChange={setCashFlowField("marketDropPct")} />
                      <Field id="cashflow-market-start" label="Mercado — mês do choque" min="1" max="600" step="1" value={cashFlow.marketStartMonth} onChange={setCashFlowField("marketStartMonth")} />
                      <Field id="cashflow-market-duration" label="Mercado — duração da queda (meses)" min="1" max="600" step="1" value={cashFlow.marketDurationMonths} onChange={setCashFlowField("marketDurationMonths")} />
                      <Field id="cashflow-market-recovery" label="Mercado — recuperação (meses)" min="0" max="600" step="1" value={cashFlow.marketRecoveryMonths} onChange={setCashFlowField("marketRecoveryMonths")} />
                    </div>
                  )}
                </fieldset>
                {cashFlowError && <ErrorAlert message={cashFlowError} />}
                <div className="actions">
                  <button type="submit" className="button" disabled={cashFlowBusy}>
                    <Play size={16} aria-hidden="true" />
                    <span>{cashFlowBusy ? "Simulando..." : "Simular fluxo de caixa"}</span>
                  </button>
                </div>
              </fieldset>
            </form>
          </div>
          {cashFlowResult && (
            <>
              <div className="cards section-space planning-cards">
                <MetricCard label="Saldo final do cenário (reais de hoje)" icon={<Wallet size={15} aria-hidden="true" />} note="Poder de compra atual ao fim do horizonte.">
                  <Money value={pickNumber(cashScenario, ["finalReal"])} />
                </MetricCard>
                <MetricCard label="Saldo final nominal" icon={<TrendingUp size={15} aria-hidden="true" />} note="Valor da época, corrigido pela inflação premissada.">
                  <Money value={pickNumber(cashScenario, ["finalNominal"])} />
                </MetricCard>
                <MetricCard label="Diferença vs. base (reais de hoje)" icon={<Target size={15} aria-hidden="true" />} tone={(pickNumber(cashDifference, ["finalReal"]) ?? 0) < 0 ? "negative" : "positive"} note="Cenário menos a base repetida sem nenhum choque.">
                  <Money value={pickNumber(cashDifference, ["finalReal"])} />
                </MetricCard>
                <MetricCard label="Meses com saldo negativo" icon={<AlertCircle size={15} aria-hidden="true" />} note="No cenário simulado (modelo educacional, sem juros de financiamento).">
                  {formatInt(pickNumber(cashScenario, ["negativeMonths"]))}
                </MetricCard>
              </div>
              <div className="card section-space">
                <h3>Cenário × base sem choques</h3>
                <dl className="meta-grid planning-meta-grid">
                  <MetaItem label="Saldo final da base (reais de hoje)">
                    <Money value={pickNumber(cashBaseline, ["finalReal"])} />
                  </MetaItem>
                  <MetaItem label="Saldo final da base (nominal)">
                    <Money value={pickNumber(cashBaseline, ["finalNominal"])} />
                  </MetaItem>
                  <MetaItem label="Diferença nominal final">
                    <Money value={pickNumber(cashDifference, ["finalNominal"])} />
                  </MetaItem>
                  <MetaItem label="Renda total do cenário">
                    <Money value={pickNumber(cashScenario, ["totalIncome"])} />
                  </MetaItem>
                  <MetaItem label="Despesa total do cenário">
                    <Money value={pickNumber(cashScenario, ["totalExpense"])} />
                  </MetaItem>
                  <MetaItem label="Filho — custo único total">
                    <Money value={pickNumber(cashScenario, ["childOneTimeTotal"])} />
                  </MetaItem>
                  <MetaItem label="Filho — custo mensal total">
                    <Money value={pickNumber(cashScenario, ["childMonthlyTotal"])} />
                  </MetaItem>
                  <MetaItem label="Filho — educação total">
                    <Money value={pickNumber(cashScenario, ["childEducationTotal"])} />
                  </MetaItem>
                  <MetaItem label="Menor saldo (reais de hoje)">
                    <Money value={pickNumber(cashScenario, ["minBalanceReal"])} />
                  </MetaItem>
                  <MetaItem label="Fonte da renda da base">
                    {String(cashBasis?.monthlyIncomeSource || "—")}
                  </MetaItem>
                  <MetaItem label="Fonte da despesa da base">
                    {String(cashBasis?.monthlyExpenseSource || "—")}
                  </MetaItem>
                </dl>
                {cashYearly.length > 0 && (
                  <TableWrap className="planning-table-wrap">
                    <table className="list planning-table">
                      <thead>
                        <tr>
                          <th>Ano</th>
                          <th className="num">Cenário (reais de hoje)</th>
                          <th className="num">Base (reais de hoje)</th>
                          <th className="num">Diferença</th>
                          <th className="num">Cenário (nominal)</th>
                        </tr>
                      </thead>
                      <tbody>
                        {cashYearly.map((row) => (
                          <tr key={String(row.month)}>
                            <td className="planning-year-cell">
                              Ano {formatInt(pickNumber(row, ["year"]))}
                            </td>
                            <td className="num"><Money value={pickNumber(row, ["balanceReal"])} /></td>
                            <td className="num"><Money value={pickNumber(row, ["baselineReal"])} /></td>
                            <td className="num"><Money value={pickNumber(row, ["differenceReal"])} /></td>
                            <td className="num"><Money value={pickNumber(row, ["balanceNominal"])} /></td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </TableWrap>
                )}
              </div>
              <AssumptionsBlock result={cashFlowResult} />
              {cashFlowParams && (
                <SaveScenarioForm
                  state={state}
                  execute={execute}
                  type="cash_flow"
                  parameters={cashFlowParams}
                  summary={{
                    finalReal: pickNumber(cashScenario, ["finalReal"]) ?? null,
                    finalNominal: pickNumber(cashScenario, ["finalNominal"]) ?? null,
                    baselineFinalReal: pickNumber(cashBaseline, ["finalReal"]) ?? null,
                    differenceFinalReal: pickNumber(cashDifference, ["finalReal"]) ?? null,
                    negativeMonths: pickNumber(cashScenario, ["negativeMonths"]) ?? null,
                    minBalanceReal: pickNumber(cashScenario, ["minBalanceReal"]) ?? null,
                  }}
                  defaultMemberId={cashFlow.memberId || undefined}
                  idPrefix="save-cashflow"
                />
              )}
            </>
          )}
        </div>
      )}

      {tab === "career" && (
        <div role="tabpanel" id="simulator-panel-career" aria-labelledby="simulator-tab-career">
          <div className="card section-space">
            <div className="panel-head">
              <div>
                <h3>Comparação de carreira</h3>
                <p className="subtitle">
                  Duas propostas com salário, horas, benefícios, contrapartida
                  de previdência, deslocamento e expectativa de promoção:
                  remuneração por hora, ganho anual e impacto patrimonial.
                </p>
              </div>
            </div>
            {familyOff ? (
              <Alert
                variant="warning"
                role="status"
                message="O módulo Família está desligado para este perfil: nenhum vínculo empregatício é visível aqui. A proposta atual usa a renda derivada dos lançamentos do titular selecionado (fallback do backend) — ou informe salário e horas manualmente."
              />
            ) : profiles.length === 0 ? (
              <p className="muted" role="status">
                Nenhum vínculo empregatício visível: a proposta atual pode
                derivar a renda dos lançamentos do titular (fallback) ou ser
                informada manualmente abaixo. Cadastre vínculos na aba
                “Vínculos empregatícios”.
              </p>
            ) : (
              <p className="muted" role="status">
                A proposta atual pode partir de um vínculo empregatício
                visível; sem vínculo, vale a renda derivada dos lançamentos do
                titular.
              </p>
            )}
            <form onSubmit={runCareer} noValidate>
              <fieldset className="planning-fieldset" disabled={careerBusy}>
                <fieldset className="planning-group">
                  <legend>Titular e horizonte</legend>
                  <div className="planning-fields">
                    <div className="planning-field">
                      <label className="field" htmlFor="career-member">
                        <span>Titular</span>
                        <select
                          id="career-member"
                          value={career.memberId}
                          onChange={(e) =>
                            setCareer((d) => ({ ...d, memberId: e.target.value }))
                          }
                        >
                          <option value="">Nenhum titular (manual)</option>
                          {members.map((member) => (
                            <option key={String(member.id)} value={String(member.id)}>
                              {String(member.name || "Integrante sem nome")}
                            </option>
                          ))}
                        </select>
                      </label>
                    </div>
                    <div className="planning-field">
                      <label className="field" htmlFor="career-profile">
                        <span>Vínculo atual (opcional)</span>
                        <select
                          id="career-profile"
                          value={career.employmentProfileId}
                          onChange={(e) => selectEmploymentProfile(e.target.value)}
                        >
                          <option value="">Sem vínculo selecionado</option>
                          {profiles.map((profile) => (
                            <option key={String(profile.id)} value={String(profile.id)}>
                              {String(profile.employer || "Empregador sem nome")}
                              {profile.role ? ` · ${String(profile.role)}` : ""}
                            </option>
                          ))}
                        </select>
                      </label>
                    </div>
                    <Field id="career-years" label="Horizonte (anos)" min="1" max="40" step="1" value={career.years} onChange={(v) => setCareer((d) => ({ ...d, years: v }))} />
                    <Field id="career-return" label="Retorno real anual do impacto (%)" value={career.annualReturnPct} onChange={(v) => setCareer((d) => ({ ...d, annualReturnPct: v }))} />
                    <Field id="career-inflation" label="Inflação anual (%)" value={career.annualInflationPct} onChange={(v) => setCareer((d) => ({ ...d, annualInflationPct: v }))} />
                  </div>
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Proposta atual</legend>
                  <ProposalFields side="current" draft={career.current} prefix="Atual" onField={setProposalField} />
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Proposta alternativa</legend>
                  <ProposalFields side="alternative" draft={career.alternative} prefix="Alternativa" onField={setProposalField} />
                </fieldset>
                {careerError && <ErrorAlert message={careerError} />}
                <div className="actions">
                  <button type="submit" className="button" disabled={careerBusy}>
                    <Play size={16} aria-hidden="true" />
                    <span>{careerBusy ? "Comparando..." : "Comparar propostas"}</span>
                  </button>
                </div>
              </fieldset>
            </form>
          </div>
          {careerResult && (
            <>
              <div className="cards section-space planning-cards">
                <MetricCard
                  label="Melhor opção pelo impacto patrimonial"
                  icon={<Briefcase size={15} aria-hidden="true" />}
                  note="Pela diferença acumulada no horizonte informado."
                >
                  <Badge tone={careerComparison?.betterOption === "alternative" ? "positive" : careerComparison?.betterOption === "current" ? "info" : "neutral"}>
                    {careerComparison?.betterOption === "alternative"
                      ? "Alternativa"
                      : careerComparison?.betterOption === "current"
                        ? "Atual"
                        : "Empate"}
                  </Badge>
                </MetricCard>
                <MetricCard label="Diferença patrimonial (reais de hoje)" icon={<TrendingUp size={15} aria-hidden="true" />} tone={(pickNumber(careerComparison, ["wealthImpactDifferenceCents"]) ?? 0) < 0 ? "negative" : "positive"}>
                  <Money value={pickNumber(careerComparison, ["wealthImpactDifferenceCents"])} />
                </MetricCard>
                <MetricCard label="Diferença patrimonial (nominal)" icon={<Wallet size={15} aria-hidden="true" />}>
                  <Money value={pickNumber(careerComparison, ["wealthImpactDifferenceNominalCents"])} />
                </MetricCard>
                <MetricCard label="Diferença de caixa anual (1º ano)" icon={<Target size={15} aria-hidden="true" />}>
                  <Money value={pickNumber(careerComparison, ["annualCashDifferenceCents"])} />
                </MetricCard>
              </div>
              <div className="card section-space">
                <h3>Atual × alternativa</h3>
                <TableWrap className="planning-table-wrap">
                  <table className="list planning-table">
                    <thead>
                      <tr>
                        <th>Indicador</th>
                        <th className="num">Atual</th>
                        <th className="num">Alternativa</th>
                        <th className="num">Diferença</th>
                      </tr>
                    </thead>
                    <tbody>
                      <tr>
                        <td>Remuneração por hora (salário)</td>
                        <td className="num"><Money value={pickNumber(careerCurrent, ["hourlySalaryCents"])} /></td>
                        <td className="num"><Money value={pickNumber(careerAlternative, ["hourlySalaryCents"])} /></td>
                        <td className="num"><Money value={pickNumber(careerComparison, ["hourlySalaryDifferenceCents"])} /></td>
                      </tr>
                      <tr>
                        <td>Remuneração por hora (total)</td>
                        <td className="num"><Money value={pickNumber(careerCurrent, ["hourlyTotalCompCents"])} /></td>
                        <td className="num"><Money value={pickNumber(careerAlternative, ["hourlyTotalCompCents"])} /></td>
                        <td className="num"><Money value={pickNumber(careerComparison, ["hourlyTotalCompDifferenceCents"])} /></td>
                      </tr>
                      <tr>
                        <td>Ganho anual de caixa (1º ano)</td>
                        <td className="num"><Money value={pickNumber(careerCurrent, ["annualCashCents"])} /></td>
                        <td className="num"><Money value={pickNumber(careerAlternative, ["annualCashCents"])} /></td>
                        <td className="num"><Money value={pickNumber(careerComparison, ["annualCashDifferenceCents"])} /></td>
                      </tr>
                      <tr>
                        <td>Remuneração total anual (1º ano)</td>
                        <td className="num"><Money value={pickNumber(careerCurrent, ["annualTotalCompCents"])} /></td>
                        <td className="num"><Money value={pickNumber(careerAlternative, ["annualTotalCompCents"])} /></td>
                        <td className="num"><Money value={pickNumber(careerComparison, ["annualTotalCompDifferenceCents"])} /></td>
                      </tr>
                      <tr>
                        <td>Impacto patrimonial acumulado (reais de hoje)</td>
                        <td className="num"><Money value={pickNumber(careerCurrent, ["wealthImpactCents"])} /></td>
                        <td className="num"><Money value={pickNumber(careerAlternative, ["wealthImpactCents"])} /></td>
                        <td className="num"><Money value={pickNumber(careerComparison, ["wealthImpactDifferenceCents"])} /></td>
                      </tr>
                      <tr>
                        <td>Impacto nominal acumulado</td>
                        <td className="num"><Money value={pickNumber(careerCurrent, ["wealthImpactNominalCents"])} /></td>
                        <td className="num"><Money value={pickNumber(careerAlternative, ["wealthImpactNominalCents"])} /></td>
                        <td className="num"><Money value={pickNumber(careerComparison, ["wealthImpactDifferenceNominalCents"])} /></td>
                      </tr>
                    </tbody>
                  </table>
                </TableWrap>
                <dl className="meta-grid planning-meta-grid">
                  <MetaItem label="Fonte da proposta atual">
                    {String(careerCurrent?.source || "—")}
                  </MetaItem>
                  <MetaItem label="Contrapartida mensal estimada (atual, 1º ano)">
                    <Money value={pickNumber(careerCurrent, ["monthlyPensionMatchYear1"])} />
                  </MetaItem>
                  <MetaItem label="Contrapartida mensal estimada (alternativa, 1º ano)">
                    <Money value={pickNumber(careerAlternative, ["monthlyPensionMatchYear1"])} />
                  </MetaItem>
                </dl>
                {careerGoalImpact?.available === true &&
                Array.isArray(careerGoalImpact.goals) &&
                careerGoalImpact.goals.length > 0 ? (
                  <>
                    <h3>Impacto estimado nos objetivos visíveis</h3>
                    <TableWrap className="planning-table-wrap">
                      <table className="list planning-table">
                        <thead>
                          <tr>
                            <th>Objetivo</th>
                            <th className="num">Aporte planejado/mês</th>
                            <th className="num">Com a alternativa</th>
                            <th>Atinge na data?</th>
                          </tr>
                        </thead>
                        <tbody>
                          {(careerGoalImpact.goals as Item[]).map((goal) => (
                            <tr key={String(goal.goalId)}>
                              <td>{String(goal.name || "Objetivo")}</td>
                              <td className="num"><Money value={pickNumber(goal, ["plannedMonthlyBrl"])} /></td>
                              <td className="num"><Money value={pickNumber(goal, ["plannedMonthlyWithAlternativeBrl"])} /></td>
                              <td>
                                {goal.reachesWithAlternative === true
                                  ? "Com a alternativa"
                                  : goal.reachesWithCurrent === true
                                    ? "Já com a atual"
                                    : "Nenhuma das duas"}
                              </td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </TableWrap>
                  </>
                ) : (
                  <p className="muted">
                    Impacto em objetivos indisponível:{" "}
                    {String(careerGoalImpact?.reason || "sem objetivos visíveis com valores em reais.")}
                  </p>
                )}
              </div>
              <AssumptionsBlock result={careerResult} />
              {careerParams && (
                <SaveScenarioForm
                  state={state}
                  execute={execute}
                  type="career"
                  parameters={careerParams}
                  summary={{
                    betterOption: String(careerComparison?.betterOption ?? ""),
                    wealthImpactDifferenceCents: pickNumber(careerComparison, ["wealthImpactDifferenceCents"]) ?? null,
                    wealthImpactDifferenceNominalCents: pickNumber(careerComparison, ["wealthImpactDifferenceNominalCents"]) ?? null,
                    annualCashDifferenceCents: pickNumber(careerComparison, ["annualCashDifferenceCents"]) ?? null,
                    hourlyTotalDifferenceCents: pickNumber(careerComparison, ["hourlyTotalCompDifferenceCents"]) ?? null,
                  }}
                  defaultMemberId={career.memberId || undefined}
                  idPrefix="save-career"
                />
              )}
            </>
          )}
        </div>
      )}

      {tab === "monteCarloExtended" && (
        <div role="tabpanel" id="simulator-panel-monteCarloExtended" aria-labelledby="simulator-tab-monteCarloExtended">
          <div className="card section-space">
            <div className="panel-head">
              <div>
                <h3>Monte Carlo estendido (com desemprego opcional)</h3>
                <p className="subtitle">
                  Trajetórias com retorno real e volatilidade informados; com
                  desemprego, a mesma semente roda também sem ele para mostrar
                  a diferença de probabilidade e de mediana.
                </p>
              </div>
            </div>
            <form onSubmit={runMonteCarloExtended} noValidate>
              <fieldset className="planning-fieldset" disabled={mcExtendedBusy}>
                <fieldset className="planning-group">
                  <legend>Capital, aportes e horizonte</legend>
                  <div className="planning-fields">
                    <Field id="mcx-initial" label="Capital inicial (R$)" hint="Sugerido do total atual em investimentos." min="0" value={mcExtended.initialAmount} onChange={setMcField("initialAmount")} />
                    <Field id="mcx-monthly" label="Aporte mensal (R$)" min="0" value={mcExtended.monthlyContribution} onChange={setMcField("monthlyContribution")} />
                    <Field id="mcx-months" label="Horizonte (meses)" min="1" max="1200" step="1" value={mcExtended.months} onChange={setMcField("months")} />
                    <Field id="mcx-target" label="Meta final (R$)" hint="Opcional. Deixe em branco para simular sem meta." min="0" required={false} value={mcExtended.targetAmount} onChange={setMcField("targetAmount")} />
                  </div>
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Retorno, volatilidade e simulações</legend>
                  <div className="planning-fields">
                    <Field id="mcx-return" label="Retorno anual real (% ao ano)" value={mcExtended.annualReturnPct} onChange={setMcField("annualReturnPct")} />
                    <Field id="mcx-volatility" label="Volatilidade anual (% ao ano)" min="0" max="100" value={mcExtended.annualVolatilityPct} onChange={setMcField("annualVolatilityPct")} />
                    <Field id="mcx-simulations" label="Número de simulações" min="100" max="20000" step="1" value={mcExtended.simulations} onChange={setMcField("simulations")} />
                    <Field id="mcx-seed" label="Semente (seed)" hint="Mesma semente = mesma simulação." min="0" step="1" value={mcExtended.seed} onChange={setMcField("seed")} />
                  </div>
                  <UnemploymentFields
                    idPrefix="mcx"
                    enabled={mcExtended.unemploymentEnabled}
                    probability={mcExtended.unemploymentProbabilityPct}
                    maxDuration={mcExtended.unemploymentMaxDuration}
                    replacement={mcExtended.unemploymentReplacementPct}
                    onEnabled={setMcField("unemploymentEnabled")}
                    onProbability={setMcField("unemploymentProbabilityPct")}
                    onMaxDuration={setMcField("unemploymentMaxDuration")}
                    onReplacement={setMcField("unemploymentReplacementPct")}
                  />
                </fieldset>
                {mcExtendedError && <ErrorAlert message={mcExtendedError} />}
                <div className="actions">
                  <button type="submit" className="button" disabled={mcExtendedBusy}>
                    <Play size={16} aria-hidden="true" />
                    <span>{mcExtendedBusy ? "Simulando..." : "Simular Monte Carlo estendido"}</span>
                  </button>
                </div>
              </fieldset>
            </form>
          </div>
          {mcExtendedResult && (
            <>
              <div className="cards section-space planning-cards">
                <MetricCard label="Probabilidade de sucesso" icon={<Target size={15} aria-hidden="true" />} note={mcUnemployment ? "Com o desemprego premissado na acumulação." : "Sem desemprego premissado."}>
                  {pickNumber(mcExtendedResult, ["successBps"]) != null ? (
                    <span className="planning-metric-text">{formatBps(pickNumber(mcExtendedResult, ["successBps"]))}</span>
                  ) : (
                    <span className="planning-metric-text">Sem meta definida</span>
                  )}
                </MetricCard>
                <MetricCard label="Percentil 50 (mediana)" icon={<TrendingUp size={15} aria-hidden="true" />}>
                  <Money value={pickNumber(asRecord(mcExtendedResult.percentiles), ["p50"])} />
                </MetricCard>
                <MetricCard label="Média final" icon={<Calculator size={15} aria-hidden="true" />}>
                  <Money value={pickNumber(mcExtendedResult, ["meanFinal"])} />
                </MetricCard>
                <MetricCard label="Episódios de desemprego" icon={<AlertCircle size={15} aria-hidden="true" />}>
                  {mcUnemployment ? (
                    <>
                      {formatInt(pickNumber(mcUnemployment, ["episodes"]))}
                      <span className="metric-note">
                        {formatInt(pickNumber(mcUnemployment, ["unemployedMonths"]))} meses desempregados no total simulado
                      </span>
                    </>
                  ) : (
                    "Não premissado"
                  )}
                </MetricCard>
              </div>
              {mcExtendedBaseline && (
                <div className="card section-space">
                  <h3>Com desemprego × sem desemprego (mesma semente)</h3>
                  <dl className="meta-grid planning-meta-grid">
                    <MetaItem label="Probabilidade de sucesso (com desemprego)">
                      {formatBps(pickNumber(mcExtendedResult, ["successBps"]))}
                    </MetaItem>
                    <MetaItem label="Probabilidade de sucesso (sem desemprego)">
                      {formatBps(pickNumber(mcExtendedBaseline, ["successBps"]))}
                    </MetaItem>
                    <MetaItem label="Diferença de probabilidade">
                      {pickNumber(mcExtendedResult, ["successBps"]) != null &&
                      pickNumber(mcExtendedBaseline, ["successBps"]) != null
                        ? formatBps(
                            (pickNumber(mcExtendedResult, ["successBps"]) as number) -
                              (pickNumber(mcExtendedBaseline, ["successBps"]) as number),
                          )
                        : "— (sem meta definida)"}
                    </MetaItem>
                    <MetaItem label="Mediana p50 (com desemprego)">
                      <Money value={pickNumber(asRecord(mcExtendedResult.percentiles), ["p50"])} />
                    </MetaItem>
                    <MetaItem label="Mediana p50 (sem desemprego)">
                      <Money value={pickNumber(asRecord(mcExtendedBaseline.percentiles), ["p50"])} />
                    </MetaItem>
                  </dl>
                </div>
              )}
              <div className="card section-space">
                <h3>Percentis finais e série anual</h3>
                <p className="subtitle">Saldos finais em reais de hoje (poder de compra atual).</p>
                <PercentileRows result={mcExtendedResult} />
                <YearlyPercentileTable result={mcExtendedResult} />
              </div>
              <AssumptionsBlock result={mcExtendedResult} />
              {mcExtendedParams && (
                <SaveScenarioForm
                  state={state}
                  execute={execute}
                  type="monte_carlo"
                  parameters={mcExtendedParams}
                  summary={{
                    successBps: pickNumber(mcExtendedResult, ["successBps"]) ?? null,
                    p50: pickNumber(asRecord(mcExtendedResult.percentiles), ["p50"]) ?? null,
                    p5: pickNumber(asRecord(mcExtendedResult.percentiles), ["p5"]) ?? null,
                    p95: pickNumber(asRecord(mcExtendedResult.percentiles), ["p95"]) ?? null,
                    meanFinal: pickNumber(mcExtendedResult, ["meanFinal"]) ?? null,
                    withUnemployment: Boolean(mcUnemployment),
                    episodes: mcUnemployment ? pickNumber(mcUnemployment, ["episodes"]) ?? null : null,
                    unemployedMonths: mcUnemployment ? pickNumber(mcUnemployment, ["unemployedMonths"]) ?? null : null,
                    baselineSuccessBps: mcExtendedBaseline ? pickNumber(mcExtendedBaseline, ["successBps"]) ?? null : null,
                  }}
                  idPrefix="save-mcx"
                />
              )}
            </>
          )}
        </div>
      )}

      {tab === "retirementMc" && (
        <div role="tabpanel" id="simulator-panel-retirementMc" aria-labelledby="simulator-tab-retirementMc">
          <div className="card section-space">
            <div className="panel-head">
              <div>
                <h3>Monte Carlo de aposentadoria com retiradas</h3>
                <p className="subtitle">
                  Acumula com aportes (e desemprego opcional) e depois retira o
                  gasto líquido até a expectativa de vida: probabilidade de os
                  recursos durarem e idade de esgotamento estimada.
                </p>
              </div>
            </div>
            <form onSubmit={runRetirementMc} noValidate>
              <fieldset className="planning-fieldset" disabled={retirementMcBusy}>
                <fieldset className="planning-group">
                  <legend>Idades, patrimônio e fluxos</legend>
                  <div className="planning-fields">
                    <Field id="retmc-current-age" label="Idade atual (anos)" min="0" max="120" step="1" value={retirementMc.currentAge} onChange={setRetirementMcField("currentAge")} />
                    <Field id="retmc-retirement-age" label="Idade de aposentadoria (anos)" min="0" max="120" step="1" value={retirementMc.retirementAge} onChange={setRetirementMcField("retirementAge")} />
                    <Field id="retmc-life" label="Expectativa de vida (anos)" min="0" max="120" step="1" value={retirementMc.lifeExpectancy} onChange={setRetirementMcField("lifeExpectancy")} />
                    <Field id="retmc-current" label="Patrimônio atual (R$)" hint="Sugerido do total atual em investimentos." min="0" value={retirementMc.currentAmount} onChange={setRetirementMcField("currentAmount")} />
                    <Field id="retmc-monthly" label="Aporte mensal (R$)" min="0" value={retirementMc.monthlyContribution} onChange={setRetirementMcField("monthlyContribution")} />
                    <Field id="retmc-expense" label="Gasto mensal desejado na aposentadoria (R$)" min="0" value={retirementMc.monthlyExpense} onChange={setRetirementMcField("monthlyExpense")} />
                    <Field id="retmc-other" label="Renda mensal na aposentadoria (R$)" min="0" value={retirementMc.otherIncome} onChange={setRetirementMcField("otherIncome")} />
                  </div>
                </fieldset>
                <fieldset className="planning-group">
                  <legend>Retornos, volatilidade e simulações</legend>
                  <div className="planning-fields">
                    <Field id="retmc-return" label="Retorno real na acumulação (% ao ano)" value={retirementMc.annualReturnPct} onChange={setRetirementMcField("annualReturnPct")} />
                    <Field id="retmc-retirement-return" label="Retorno real na aposentadoria (% ao ano)" value={retirementMc.retirementReturnPct} onChange={setRetirementMcField("retirementReturnPct")} />
                    <Field id="retmc-volatility" label="Volatilidade na acumulação (% ao ano)" min="0" max="100" value={retirementMc.annualVolatilityPct} onChange={setRetirementMcField("annualVolatilityPct")} />
                    <Field id="retmc-retirement-volatility" label="Volatilidade na aposentadoria (% ao ano)" min="0" max="100" value={retirementMc.retirementVolatilityPct} onChange={setRetirementMcField("retirementVolatilityPct")} />
                    <Field id="retmc-inflation" label="Inflação anual (% ao ano)" min="0" value={retirementMc.annualInflationPct} onChange={setRetirementMcField("annualInflationPct")} />
                    <Field id="retmc-simulations" label="Número de simulações" min="100" max="20000" step="1" value={retirementMc.simulations} onChange={setRetirementMcField("simulations")} />
                    <Field id="retmc-seed" label="Semente (seed)" min="0" step="1" value={retirementMc.seed} onChange={setRetirementMcField("seed")} />
                  </div>
                  <UnemploymentFields
                    idPrefix="retmc"
                    enabled={retirementMc.unemploymentEnabled}
                    probability={retirementMc.unemploymentProbabilityPct}
                    maxDuration={retirementMc.unemploymentMaxDuration}
                    replacement={retirementMc.unemploymentReplacementPct}
                    onEnabled={setRetirementMcField("unemploymentEnabled")}
                    onProbability={setRetirementMcField("unemploymentProbabilityPct")}
                    onMaxDuration={setRetirementMcField("unemploymentMaxDuration")}
                    onReplacement={setRetirementMcField("unemploymentReplacementPct")}
                  />
                </fieldset>
                {retirementMcError && <ErrorAlert message={retirementMcError} />}
                <div className="actions">
                  <button type="submit" className="button" disabled={retirementMcBusy}>
                    <Play size={16} aria-hidden="true" />
                    <span>{retirementMcBusy ? "Simulando..." : "Simular aposentadoria (Monte Carlo)"}</span>
                  </button>
                </div>
              </fieldset>
            </form>
          </div>
          {retirementMcResult && (
            <>
              <div className="cards section-space planning-cards">
                <MetricCard label="Probabilidade de os recursos durarem" icon={<PiggyBank size={15} aria-hidden="true" />} note={`${formatInt(pickNumber(retirementMcResult, ["lastsCount"]))} de ${formatInt(parseInt(retirementMc.simulations, 10))} simulações chegaram ao fim`}>
                  <span className="planning-metric-text">{formatBps(pickNumber(retirementMcResult, ["lastsBps"]))}</span>
                </MetricCard>
                <MetricCard label="Probabilidade de esgotar antes" icon={<AlertCircle size={15} aria-hidden="true" />}>
                  <span className="planning-metric-text">{formatBps(pickNumber(retirementMcResult, ["depletedBps"]))}</span>
                </MetricCard>
                <MetricCard label="Saldo final mediano (reais de hoje)" icon={<TrendingUp size={15} aria-hidden="true" />} note={`Mediana nominal: ${formatInt(pickNumber(asRecord(retirementMcResult.percentilesNominal), ["p50"]))} centavos`}>
                  <Money value={pickNumber(asRecord(retirementMcResult.percentiles), ["p50"])} />
                </MetricCard>
                <MetricCard label="Idade mediana de esgotamento" icon={<Target size={15} aria-hidden="true" />}>
                  {pickNumber(retirementMcResult, ["medianDepletionAge"]) != null
                    ? `${formatInt(pickNumber(retirementMcResult, ["medianDepletionAge"]))} anos`
                    : "Não esgota na mediana"}
                </MetricCard>
              </div>
              {pickNumber(retirementMcResult, ["lastsBps"]) != null && (
                <div className="card section-space">
                  <ProgressBar value={Math.max(0, Math.min(100, (pickNumber(retirementMcResult, ["lastsBps"]) as number) / 100))} label="Probabilidade de os recursos durarem" />
                </div>
              )}
              <div className="card section-space">
                <h3>Resumo e percentis</h3>
                <PercentileRows result={retirementMcResult} />
                <dl className="meta-grid planning-meta-grid">
                  <MetaItem label="Idade de esgotamento p10">
                    {pickNumber(retMcDepletion, ["p10"]) != null ? `${formatInt(pickNumber(retMcDepletion, ["p10"]))} anos` : "—"}
                  </MetaItem>
                  <MetaItem label="Idade de esgotamento p50">
                    {pickNumber(retMcDepletion, ["p50"]) != null ? `${formatInt(pickNumber(retMcDepletion, ["p50"]))} anos` : "—"}
                  </MetaItem>
                  <MetaItem label="Idade de esgotamento p90">
                    {pickNumber(retMcDepletion, ["p90"]) != null ? `${formatInt(pickNumber(retMcDepletion, ["p90"]))} anos` : "—"}
                  </MetaItem>
                  {retMcUnemployment && (
                    <>
                      <MetaItem label="Episódios de desemprego simulados">
                        {formatInt(pickNumber(retMcUnemployment, ["episodes"]))}
                      </MetaItem>
                      <MetaItem label="Meses desempregados simulados">
                        {formatInt(pickNumber(retMcUnemployment, ["unemployedMonths"]))}
                      </MetaItem>
                    </>
                  )}
                </dl>
              </div>
              <AssumptionsBlock result={retirementMcResult} />
              {retirementMcParams && (
                <SaveScenarioForm
                  state={state}
                  execute={execute}
                  type="retirement_mc"
                  parameters={retirementMcParams}
                  summary={{
                    lastsBps: pickNumber(retirementMcResult, ["lastsBps"]) ?? null,
                    depletedBps: pickNumber(retirementMcResult, ["depletedBps"]) ?? null,
                    p50: pickNumber(asRecord(retirementMcResult.percentiles), ["p50"]) ?? null,
                    meanFinal: pickNumber(retirementMcResult, ["meanFinal"]) ?? null,
                    medianDepletionAge: pickNumber(retirementMcResult, ["medianDepletionAge"]) ?? null,
                    withUnemployment: Boolean(retMcUnemployment),
                  }}
                  idPrefix="save-retmc"
                />
              )}
            </>
          )}
        </div>
      )}

      {tab === "incomeLoss" && (
        <div role="tabpanel" id="simulator-panel-incomeLoss" aria-labelledby="simulator-tab-incomeLoss">
          <div className="card section-space">
            <div className="panel-head">
              <div>
                <h3>Perda de renda de um integrante</h3>
                <p className="subtitle">
                  Meses cobertos pela reserva de emergência e impacto nos
                  objetivos se um integrante perder a renda — a mesma
                  simulação da tela Família, sem alterar dados reais.
                </p>
              </div>
            </div>
            <IncomeLossSimulation
              state={state}
              simulate={simulate}
              idPrefix="income-loss-simulations"
            />
          </div>
        </div>
      )}

      {tab === "saved" && (
        <SavedScenarios state={state} execute={execute} onLoad={loadScenario} />
      )}

      {tab === "employment" &&
        (execute ? (
          <EmploymentProfilesManager state={state} execute={execute} />
        ) : (
          <div className="card section-space">
            <p className="muted">
              O gerenciamento de vínculos empregatícios requer a ação de
              gravação do aplicativo.
            </p>
          </div>
        ))}
    </section>
  );
}
