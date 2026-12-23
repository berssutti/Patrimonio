export type RecordItem = { id: string; [key: string]: unknown };
export type Transaction = RecordItem & {
  kind:
    | "income"
    | "expense"
    | "transfer"
    | "refund"
    | "investment_contribution"
    | "investment_redemption";
  amount: number;
  date: string;
  accountId: string;
  destinationAccountId?: string;
  refundOf?: string;
  importBatchId?: string;
  reconciliationId?: string;
  amountBrl?: number | null;
  description?: string;
  categoryId?: string;
  purchaseId?: string;
  installmentNumber?: number;
  invoiceKey?: string;
  /** Responsável atribuído (exigido em conta multi-titular; ver Fase 3.2). */
  memberId?: string;
  /** Tags do lançamento (Fase 3.4); o snapshot sempre expõe a lista. */
  tagIds?: string[];
};
export type Summary = {
  balances: Record<string, number>;
  projectedBalances: Record<string, number>;
  income: number;
  expense: number;
  net: number;
  cash: number;
  investments: number;
  netWorth: number;
  flowPartial?: boolean;
};

/** Tipo do objetivo para vincular o diagnóstico (Fase 1). */
export type GoalKind = "emergency" | "home" | "retirement" | "other";

/** Campos novos do objetivo (Fase 3.1). Valores canônicos gravados no Rust. */
export type RiskTolerance = "baixa" | "média" | "alta";
export type LiquidityNeed = "imediata" | "curta" | "média" | "longa";
export type GoalFlexibility = "flexível" | "rígida";
export type CorrectionIndex = "none" | "ipca" | "custom";
export type GoalOwnerKind = "member" | "family";

/**
 * Correção aplicada à meta (Fase 3.1). Série de índice (`index_series`)
 * quando `state.indexSeries` tem pontos utilizáveis; senão premissa anual
 * em bps (`annual_premise` para IPCA, `custom_bps` para personalizado).
 */
export type GoalCorrection = {
  index: string;
  annualBps: number;
  source: "index_series" | "annual_premise" | "custom_bps" | "none";
  baseDate: string;
  months: number;
  premise?: string;
  seriesName?: string | null;
  seriesLatestDate?: string | null;
  seriesPoints?: number;
};

/** Moeda (ISO 4217) e campos estruturados de um objetivo no snapshot. */
export type Goal = RecordItem & {
  name?: string;
  target: number;
  /** Na moeda do objetivo (`currency`), exceto quando `partial` sem cotação. */
  current: number | null;
  currentBrl?: number;
  currency: string;
  goalKind?: GoalKind;
  riskTolerance?: RiskTolerance;
  liquidityNeed?: LiquidityNeed;
  flexibility?: GoalFlexibility;
  correctionIndex?: CorrectionIndex;
  customIndexBps?: number | null;
  ownerKind?: GoalOwnerKind;
  deadline?: string;
  correctedTarget?: number;
  correction?: GoalCorrection;
  exchangeRateDate?: string | null;
  partial?: boolean;
  [key: string]: unknown;
};

/** Limiares configuráveis do diagnóstico (meses em décimos; percentuais em bps). */
export type DiagnosisSettings = RecordItem & {
  liquidityGoodMonthsX10?: number;
  liquidityAttentionMonthsX10?: number;
  emergencyGoodMonthsX10?: number;
  emergencyAttentionMonthsX10?: number;
  debtGoodBps?: number;
  debtAttentionBps?: number;
  installmentsGoodBps?: number;
  installmentsAttentionBps?: number;
  diversificationGoodHhiBps?: number;
  diversificationAttentionHhiBps?: number;
  savingsGoodBps?: number;
  savingsAttentionBps?: number;
  retirementGoodBps?: number;
  retirementAttentionBps?: number;
  homeGoodBps?: number;
  homeAttentionBps?: number;
  /** Concentração de investimentos (Fase 4A), em bps da carteira. */
  concentrationTop1GoodBps?: number;
  concentrationTop1AttentionBps?: number;
  concentrationTop3GoodBps?: number;
  concentrationTop3AttentionBps?: number;
  /**
   * Premissa manual de inflação anual (bps a.a.) para deflacionar retornos
   * quando não há série IPCA utilizável. Ausente = sem premissa.
   */
  manualInflationAnnualBps?: number | null;
  retirementAssumptions?: Record<string, number> | null;
};

/** Tag de lançamentos (Fase 3.4): rótulo da família, cor opcional em #RRGGBB. */
export type Tag = RecordItem & {
  name: string;
  color?: string;
  createdAt?: string;
  updatedAt?: string;
};

/** Estabelecimento conhecido lembrado pelo usuário (Fase 2). */
export type MerchantKind = "expense" | "income";
export type Merchant = RecordItem & {
  name: string;
  aliases: string[];
  categoryId: string;
  kind: MerchantKind;
  createdAt?: string;
  updatedAt?: string;
};

/** Ponto de série de índice/benchmark (Fase 4A). `value` é o nível do índice. */
export type IndexSeriesKind = "cdi" | "ipca" | "other";
export type IndexSeriesPoint = RecordItem & {
  name: string;
  kind: IndexSeriesKind;
  date: string;
  /** Nível do índice (texto decimal canônico; legado pode vir numérico). */
  value: string | number;
  source?: string;
  createdAt?: string;
  updatedAt?: string;
};

/** Regime de tributação estruturado do investimento (Fase 4.4). */
export type TaxRegime = "exempt" | "taxable" | "unknown";

/**
 * Taxonomia sugerida de classes de ativo (Fase 4.5). O backend aceita
 * estes valores e texto livre não vazio (opção “Outro” na interface).
 */
export const ASSET_CLASS_SUGGESTIONS: string[] = [
  "Renda fixa pública",
  "Renda fixa privada",
  "Ações BR",
  "FIIs",
  "ETFs BR",
  "ETFs internacionais",
  "Previdência",
  "Cripto",
  "Imóveis",
  "Outros",
];

/** Posição de investimento no snapshot, com os campos estruturados 4.4/4.5. */
export type InvestmentTaxFields = {
  taxRegime?: TaxRegime;
  /** Alíquota de referência em bps; 0 para isento, ausente quando desconhecida. */
  taxRateBps?: number | null;
  taxationNotes?: string;
  /** País/região declarada; ausente em legado ⇒ “Não informado”. */
  geography?: string;
  assetClass?: string;
  source?: string;
  updatedAt?: string;
};

/** Ativo dentro de uma composição de fundo (Fase 4.6). */
export type FundHolding = {
  ticker: string;
  name: string;
  /** Peso em pontos-base (10000 = 100%); a soma do fundo não passa de 10000. */
  weightBps: number;
  country: string;
  currency: string;
  sector: string;
};

/** Composição cadastrada de um fundo/ETF para o look-through (Fase 4.6). */
export type FundComposition = RecordItem & {
  symbol: string;
  asOf: string;
  source: string;
  holdings: FundHolding[];
  createdAt?: string;
  updatedAt?: string;
};

/**
 * Vínculo empregatício de um integrante (Fase 5.2). Valores monetários em
 * centavos; horas em décimos (`weeklyHoursX10`, 400 = 40 h); contrapartida
 * de previdência em bps do salário (`pensionMatchBps`) ou valor mensal
 * absoluto (`pensionMatchMonthly`, prevalece quando informado).
 * `expectedAnnualRaiseBps` é a expectativa anual de reajuste/promocao;
 * `promotionRaiseBps`/`promotionYear` são a promoção pontual opcional.
 * Módulo `family`, com `visibility`/`memberId`/`createdBy` como os demais
 * recursos por integrante.
 */
export type EmploymentProfile = RecordItem & {
  memberId: string;
  employer: string;
  role?: string;
  monthlySalary: number;
  weeklyHoursX10: number;
  benefitsMonthly: number;
  pensionMatchBps: number;
  pensionMatchMonthly?: number | null;
  expectedAnnualRaiseBps: number;
  promotionRaiseBps?: number | null;
  promotionYear?: number | null;
  visibility?: Visibility;
  createdBy?: string;
  createdAt?: string;
  updatedAt?: string;
  updatedBy?: string;
};

/**
 * Integrante com dados familiares (Fase 7A): `relationship` (texto livre),
 * `birthDate` (`YYYY-MM-DD`), `isDependent` e `guardianIds[]` (responsáveis,
 * sem ciclos). Ausentes em registros legados ⇒ snapshot exibe `null`/`false`/`[]`.
 */
export type FamilyMember = RecordItem & {
  name?: string;
  relationship?: string | null;
  birthDate?: string | null;
  isDependent?: boolean;
  guardianIds?: string[];
  [key: string]: unknown;
};

/** Distribuição sucessória (Fase 7A): percentual em bps (10000 = 100%). */
export type SuccessionDistribution = {
  assetKind: "investment" | "asset" | "account";
  assetId: string;
  beneficiaryMemberId: string;
  percentBps: number;
};

/** Seguro/previdência com beneficiário (Fase 7A); valores em centavos. */
export type SuccessionInsurance = {
  name: string;
  kind: "life" | "pension" | "other";
  provider?: string;
  beneficiaryMemberId: string;
  percentBps?: number;
  coverageCents?: number;
  monthlyPremiumCents?: number;
};

/**
 * Plano sucessório básico (Fase 7A, módulo `family`). A soma dos
 * percentuais por ativo é validada ≤ 100% no backend. Não é orientação
 * jurídica (ver `successionSummary.disclaimer`).
 */
export type SuccessionPlan = RecordItem & {
  name: string;
  notes?: string;
  memberId?: string;
  visibility?: Visibility;
  distributions: SuccessionDistribution[];
  insurances: SuccessionInsurance[];
  createdBy?: string;
  createdAt?: string;
  updatedAt?: string;
  updatedBy?: string;
};

/** Resumo consolidado calculado no snapshot (`successionSummary`). */
export type SuccessionSummary = {
  disclaimer: string;
  plans: Array<{
    planId: string;
    name: string;
    memberId?: string | null;
    distributions: Array<SuccessionDistribution & {
      assetName?: string | null;
      beneficiaryName: string;
      valueBrl?: number | null;
      estimatedValueCents?: number | null;
    }>;
    byAsset: Array<{
      assetKind: string;
      assetId: string;
      assetName?: string | null;
      valueBrl?: number | null;
      assignedPercentBps: number;
      remainingPercentBps: number;
      estimatedAssignedCents: number;
      unvaluedDistributions: number;
    }>;
    byBeneficiary: Array<{
      memberId: string;
      name: string;
      distributions: number;
      estimatedValueCents: number;
      unvaluedDistributions: number;
    }>;
    insurances: Array<SuccessionInsurance & {
      beneficiaryName: string;
      expectedCoverageCents?: number | null;
    }>;
  }>;
  totals: {
    plans: number;
    estimatedAssetsCents: number;
    unvaluedDistributions: number;
    totalCoverageCents: number;
    totalExpectedCoverageCents: number;
    totalMonthlyPremiumCents: number;
  };
};

/**
 * Plano de educação de um filho/integrante (Fase 7A, módulo `family`):
 * custo mensal em centavos de hoje, reajuste anual em bps (variação real,
 * a cada 12 meses), retorno real anual opcional em bps (padrão 0) e
 * vínculo opcional a objetivo.
 */
export type EducationPlan = RecordItem & {
  memberId: string;
  institution?: string;
  startDate: string;
  endDate: string;
  monthlyCostCents: number;
  annualAdjustmentBps: number;
  expectedAnnualReturnBps?: number;
  goalId?: string;
  visibility?: Visibility;
  createdBy?: string;
  createdAt?: string;
  updatedAt?: string;
  updatedBy?: string;
  projection?: EducationProjection;
};

/** Projeção derivada no snapshot (`educationPlans[].projection`). */
export type EducationProjection = {
  months: number;
  totalTodayCents: number;
  firstMonthlyCostCents: number;
  lastMonthlyCostCents: number;
  requiredMonthlyCents: number;
  expectedAnnualReturnBps: number;
  annualAdjustmentBps: number;
  goalImpact: {
    goalId: string;
    goalName?: string;
    goalVisible: boolean;
    plannedMonthlyCents?: number | null;
    requiredMonthlyCents: number;
    gapMonthlyCents?: number | null;
    goalCurrentBrl?: number | null;
    goalTargetBrl?: number | null;
    goalBasisPoints?: number | null;
  } | null;
  budgetImpact: {
    avgMonthlyExpenseCents?: number | null;
    firstMonthlyCostPercentBps?: number | null;
    requiredMonthlyPercentBps?: number | null;
  } | null;
};

/** Resumo de educação calculado no snapshot (`educationSummary`). */
export type EducationSummary = {
  plans: Array<{
    planId: string;
    memberId: string;
    goalId?: string | null;
    months: number;
    totalTodayCents: number;
    firstMonthlyCostCents: number;
    requiredMonthlyCents: number;
  }>;
  totals: {
    plans: number;
    totalTodayCents: number;
    requiredMonthlyCents: number;
    firstMonthlyCostsCents: number;
  };
  assumptions: string[];
  limitations: string[];
};

/** Parâmetros de `simulate_income_loss` (Fase 7A); omitidos derivam do snapshot. */
export type IncomeLossSimulationParams = {
  memberId: string;
  monthlyIncome?: number;
  householdIncome?: number;
  monthlyExpense?: number;
  emergencyReserveCents?: number;
  durationMonths?: number;
  startMonth?: number;
  replacementBps?: number;
  expenseReductionBps?: number;
};

/** Resultado de `simulate_income_loss` (`incomeLossSimulation`), centavos BRL. */
export type IncomeLossSimulationResult = {
  parameters: Record<string, unknown>;
  basis: Record<string, unknown> & {
    memberIncomeSource?: string;
    emergencyReserveSource?: string;
  };
  loss: {
    monthlyIncome: number;
    monthlyIncomeDuringLoss: number;
    monthlyLostIncome: number;
    householdIncomeDuringLoss: number;
    monthlyExpenseDuringLoss: number;
    monthlyShortfall: number;
    monthlySurplus: number;
    totalLostIncome: number;
    totalShortfall: number;
    durationMonths: number;
    startMonth: number;
  };
  reserve: {
    availableCents: number;
    source: string;
    partial?: boolean;
    coveredMonths: number | null;
    coversDuration: boolean;
    remainingAfterDurationCents: number;
    uncoveredAfterReserveCents: number;
  };
  goals: Array<{
    goalId: string;
    name?: string | null;
    plannedMonthlyCents: number;
    currentBrl?: number | null;
    targetBrl?: number | null;
    monthsRemaining?: number | null;
    baselineProjectedCents?: number | null;
    scenarioProjectedCents?: number | null;
    projectedGapCents?: number | null;
    delayMonths?: number | null;
    requiredMonthlyAfterLossCents?: number | null;
    affected: boolean;
  }>;
  assumptions: string[];
  limitations: string[];
};

export type BenchmarkComparison = {
  kind: string;
  label: string;
  available: boolean;
  reason: string | null;
  returnRatio: number | null;
  returnBps: number | null;
  from: string | null;
  to: string | null;
  baselineDate: string | null;
  baselineValue: string | null;
  baselineName?: string | null;
  endDate: string | null;
  endValue: string | null;
  points: number;
  pointsUsed: number;
  portfolioReturnRatio: number | null;
  portfolioReturnBps: number | null;
  excessRatio: number | null;
  excessBps: number | null;
};

export type InvestmentAnalytics = {
  asOf: string;
  currency: string;
  available: boolean;
  reason: string | null;
  notes?: string[];
  benchmarks: {
    portfolio: { cdi: BenchmarkComparison; ipca: BenchmarkComparison };
    positions: {
      investmentId: string;
      name: string | null;
      symbol: string | null;
      currency: string;
      start: string | null;
      twr: number | null;
      xirr: number | null;
      gain: number | null;
      lastUpdateDate?: string | null;
      lastUpdateSource?: string | null;
      lastUpdateUpdatedAt?: string | null;
      benchmarks: { cdi: BenchmarkComparison; ipca: BenchmarkComparison };
    }[];
    series: {
      kind: string;
      name: string;
      points: number;
      firstDate: string | null;
      lastDate: string | null;
      firstValue: string | null;
      lastValue: string | null;
    }[];
    criterion?: string;
  };
  realReturn: {
    available: boolean;
    reason: string | null;
    start: string | null;
    end: string;
    nominal: { twr: number | null; xirr: number | null };
    twrReal: number | null;
    twrRealBps: number | null;
    xirrReal: number | null;
    xirrRealBps: number | null;
    premiseAnnualBps: number | null;
    inflation: {
      available: boolean;
      source: string | null;
      reason: string | null;
      annualBps: number | null;
      annualRatio: number | null;
      periodRatio: number | null;
      periodBps: number | null;
      premiseAnnualBps: number | null;
      from: string | null;
      to: string | null;
      baselineDate: string | null;
      endDate: string | null;
      seriesName?: string | null;
      seriesReason?: string;
    };
    criterion?: string;
  };
  risk: {
    available: boolean;
    reason: string | null;
    minObservations: number;
    observations: number;
    skippedMonths?: number;
    annualizedVolatility: number | null;
    annualizedVolatilityBps: number | null;
    maxDrawdown: number | null;
    maxDrawdownBps: number | null;
    peakMonth: string | null;
    troughMonth: string | null;
    from: string | null;
    to: string | null;
    monthlyReturns: {
      month: string;
      returnRatio: number;
      returnBps: number;
      valueBrl: number;
      netFlowBrl: number;
    }[];
    criterion?: string;
  };
  concentration: {
    available: boolean;
    reason: string | null;
    totalBrl: number;
    partial: boolean;
    excludedWithoutQuote: number;
    thresholds: Record<string, number>;
    dimensions: Record<
      string,
      {
        dimension: string;
        label: string;
        available: boolean;
        reason: string | null;
        status: string;
        hhiBps: number | null;
        top1Bps: number | null;
        top1Key: string | null;
        top3Bps: number | null;
        top3Keys: string[];
        groups: { key: string; amountBrl: number; shareBps: number; count: number }[];
        missingKeyBrl: number;
        explanation?: string;
      }
    >;
    alerts: {
      id: string;
      dimension: string;
      metric: string;
      severity: string;
      valueBps: number;
      thresholdBps: number;
      key: string | null;
      message: string;
    }[];
    criterion?: string;
  };
  liquidity: {
    available: boolean;
    reason: string | null;
    asOf: string;
    buckets: Record<string, { label: string; amountBrl: number; count: number }>;
    classifiedBrl: number;
    immediateBrl: number;
    liquidTotalBrl: number;
    unknownBrl: number;
    unknownCount: number;
    partial: boolean;
    excludedWithoutQuote: number;
    cashBrl: number;
    totalInvestmentsBrl: number;
    criterion?: string;
  };
  calendar: {
    available: boolean;
    reason: string | null;
    asOf: string;
    startMonth: string;
    monthsCount: number;
    partial: boolean;
    totals: {
      investmentMaturitiesBrl: number;
      liabilitiesBrl: number;
      loanInstallmentsBrl: number;
      totalBrl: number;
      items: number;
    };
    months: {
      month: string;
      label: string;
      investmentMaturitiesBrl: number;
      liabilitiesBrl: number;
      loanInstallmentsBrl: number;
      totalBrl: number;
      partial: boolean;
      count: number;
      items: {
        kind: string;
        date: string;
        title: string;
        amountCents: number | null;
        amountBrl: number | null;
        currency: string;
        partial: boolean;
        overdue: boolean;
        [key: string]: unknown;
      }[];
    }[];
    criterion?: string;
  };
  income: {
    available: boolean;
    reason: string | null;
    totalBrl: number | null;
    count: number;
    partial: boolean;
    excludedWithoutQuote: number;
    byInvestment: {
      investmentId: string;
      name: string | null;
      symbol: string | null;
      currency: string;
      totalBrl: number;
      count: number;
      excludedWithoutQuote: number;
      firstDate: string | null;
      lastDate: string | null;
      costBrl: number | null;
      yieldOnCostBps: number | null;
      yieldReason: string | null;
    }[];
    byMonth: { month: string; totalBrl: number; count: number; excludedWithoutQuote: number }[];
    byYear: { year: string; totalBrl: number; count: number; excludedWithoutQuote: number }[];
    criterion?: string;
  };
  /** Estimativa de rentabilidade líquida de imposto (Fase 4.4). */
  taxation?: {
    available: boolean;
    reason: string | null;
    isEstimate: boolean;
    label?: string;
    asOf?: string;
    portfolio: {
      isEstimate?: boolean;
      available: boolean;
      reason: string | null;
      grossTwr: number | null;
      grossTwrBps: number | null;
      grossXirr: number | null;
      grossXirrBps: number | null;
      grossGainCents: number | null;
      sumGrossGainCents?: number | null;
      sumEstimatedTaxCents?: number | null;
      sumNetGainCents?: number | null;
      estimatedTaxCents: number | null;
      estimatedTaxRatio?: number | null;
      netTwr: number | null;
      netTwrBps: number | null;
      netXirr: number | null;
      netXirrBps: number | null;
      netGainCents: number | null;
      [key: string]: unknown;
    };
    positions: {
      investmentId: string;
      name: string | null;
      symbol: string | null;
      currency: string;
      taxRegime: TaxRegime | string;
      taxRateBps: number | null;
      taxationNotes: string | null;
      geography: string;
      grossTwr: number | null;
      grossTwrBps: number | null;
      grossXirr: number | null;
      grossXirrBps: number | null;
      grossGainCents: number | null;
      estimatedTaxCents: number | null;
      netTwr: number | null;
      netTwrBps: number | null;
      netXirr: number | null;
      netXirrBps: number | null;
      netGainCents: number | null;
      isEstimate: boolean;
      available: boolean;
      reason: string | null;
      lastUpdateDate: string | null;
      lastUpdateSource: string | null;
      lastUpdateUpdatedAt: string | null;
      lastUpdate?: {
        date: string | null;
        source: string | null;
        updatedAt: string | null;
        kind: string;
      };
      [key: string]: unknown;
    }[];
    warnings: {
      investmentId: string;
      name: string | null;
      symbol: string | null;
      taxRegime: string;
      message: string;
    }[];
    counts: {
      exempt: number;
      taxableWithRate: number;
      taxableWithoutRate: number;
      unknown: number;
      total: number;
    };
    criterion?: string;
  };
  /** Exposição econômica consolidada (look-through, Fase 4.6). */
  lookThrough?: {
    available: boolean;
    reason: string | null;
    asOf: string;
    partial: boolean;
    totalInvestmentsBrl: number;
    excludedWithoutQuote: number;
    matchedBrl: number;
    coveredBrl: number;
    uncoveredBrl: number;
    unmatchedBrl: number;
    coverageBpsOfInvestments: number;
    funds: {
      investmentId: string;
      name: string | null;
      symbol: string | null;
      amountBrl: number | null;
      compositionFound: boolean;
      reason: string | null;
      compositionId: string | null;
      compositionAsOf: string | null;
      compositionSource: string | null;
      holdingsCount: number;
      coveredBps: number;
      uncoveredBps: number | null;
      coveredBrl: number;
      uncoveredBrl: number | null;
      [key: string]: unknown;
    }[];
    topHoldings: {
      ticker: string;
      name: string | null;
      country: string;
      currency: string;
      sector: string;
      amountBrl: number;
      shareOfCoveredBps: number;
      shareOfInvestmentsBps: number;
    }[];
    byCountry: {
      key: string;
      amountBrl: number;
      shareOfCoveredBps: number;
      shareOfInvestmentsBps: number;
    }[];
    byCurrency: {
      key: string;
      amountBrl: number;
      shareOfCoveredBps: number;
      shareOfInvestmentsBps: number;
    }[];
    bySector: {
      key: string;
      amountBrl: number;
      shareOfCoveredBps: number;
      shareOfInvestmentsBps: number;
    }[];
    overlapMatrix: {
      available: boolean;
      pairs: {
        aInvestmentId: string;
        aSymbol: string;
        bInvestmentId: string;
        bSymbol: string;
        overlapBps: number;
        commonHoldings: number;
      }[];
      fundsCount: number;
      criterion?: string;
    };
    diversification: {
      available: boolean;
      reason: string | null;
      basis?: string;
      holdingsCount: number;
      hhiBps: number | null;
      top1Bps: number | null;
      top3Bps: number | null;
      top10Bps?: number | null;
      effectiveHoldings: number | null;
      criterion?: string;
      [key: string]: unknown;
    };
    criterion?: string;
    limitations?: string[];
  };
  [key: string]: unknown;
};

export type DiagnosisStatus = "good" | "attention" | "critical" | "no_data";

export type DiagnosisDimension = {
  id: string;
  label: string;
  status: DiagnosisStatus;
  /** Valor na unidade de exibição (meses, %, HHI 0–10000); null em no_data. */
  value: number | null;
  unit: string;
  threshold: { good: number; attention: number; [key: string]: number };
  explanation: string;
  criterion: string;
  details?: Record<string, unknown>;
};

export type Diagnosis = {
  asOf: string;
  settings: DiagnosisSettings;
  dimensions: DiagnosisDimension[];
  summary: {
    good: number;
    attention: number;
    critical: number;
    noData: number;
    overall: DiagnosisStatus;
  };
};

export type MetricVariation =
  | {
      kind: "percent";
      percentBps: number | null;
      percent: number | null;
      deltaCents: number;
    }
  | {
      kind: "percentage_points";
      changeBps: number;
      changePoints: number;
    };

export type MoneyMetric = {
  value: number | null;
  previousValue: number | null;
  variation: MetricVariation | null;
  available: boolean;
  reason: string | null;
};

export type RateMetric = {
  valueBps: number | null;
  previousValueBps: number | null;
  variation: MetricVariation | null;
  available: boolean;
  reason: string | null;
};

export type DashboardMetrics = {
  month: string;
  previousMonth: string;
  partial: boolean;
  rounding: string;
  metrics: {
    netWorth: MoneyMetric;
    investments: MoneyMetric;
    availableBalance: MoneyMetric;
    income: MoneyMetric;
    expense: MoneyMetric;
    savings: MoneyMetric;
    savingsRate: RateMetric;
  };
};

export type UpcomingBill = {
  id: string;
  date: string;
  kind:
    | "planned_expense"
    | "installment"
    | "invoice"
    | "recurrence"
    | "liability"
    | "loan_installment";
  title: string;
  amountCents: number;
  amountBrl: number | null;
  currency: string;
  partial: boolean;
  overdue: boolean;
};

export type InvestmentDistributionByClass = {
  assetClass: string;
  amountBrl: number | null;
  shareBps: number;
  count: number;
  partial: boolean;
};

export type InvestmentDistributionByGeography = {
  geography: string;
  amountBrl: number | null;
  shareBps: number;
  count: number;
  partial: boolean;
};

export type DashboardAlert = {
  id: string;
  /** Chave estável de deduplicação (Fase 8B; igual ao `id`). */
  key?: string;
  kind:
    | "diagnosis"
    | "budget_over"
    | "goal_attention"
    | "invoice_open"
    | "sync_failure"
    | "report_new"
    | "backup_missing"
    | string;
  severity: "critical" | "warning";
  title: string;
  message: string;
  /** Estado persistido mesclado no snapshot (Fase 8B). */
  status?: "unread" | "read" | "dismissed";
  entityKind?: string;
  entityId?: string;
  dimensionId?: string;
  categoryId?: string;
  goalId?: string;
  budgetId?: string | null;
  month?: string;
  invoiceKey?: string;
  invoiceKeys?: string[];
  reportId?: string;
  period?: string;
  count?: number;
  amountCents?: number;
  date?: string;
  runStatus?: string;
  firstSeenAt?: string | null;
  readAt?: string | null;
  dismissedAt?: string | null;
  createdAt?: string | null;
  updatedAt?: string | null;
  [key: string]: unknown;
};

/** Resumo dos alertas do snapshot (Fase 8B), usado pelo selo da central. */
export type AlertSummary = {
  total: number;
  unread: number;
  read: number;
  dismissed: number;
  critical: number;
  warning: number;
  activeUnreadCritical: number;
};
/** Alocação parcial de um objetivo (valores em centavos BRL). */
export type GoalAllocation = RecordItem & {
  goalId: string;
  sourceKind: "account" | "investment";
  sourceType: "account" | "investment";
  sourceId: string;
  accountId?: string;
  investmentId?: string;
  amount: number;
  origin?: "manual" | "legacy";
};
export type YearlyPoint = {
  index: number;
  year: number;
  month: number;
  nominalBalance: number;
  finalNominalBalance: number;
  balance: number;
  realBalance: number;
  finalRealBalance: number;
  contributions: number;
  totalContributions: number;
  interest: number;
  totalInterest: number;
};
export type GoalProjection = {
  initialAmount: number;
  monthlyContribution: number;
  months: number;
  annualReturnBps: number;
  expectedAnnualReturnBps: number;
  annualInflationBps: number;
  expectedAnnualInflationBps: number;
  finalBalance: number;
  finalNominalBalance: number;
  /** Saldo final deflacionado pela inflação manual (poder de compra atual). */
  finalRealBalance: number;
  yearly: YearlyPoint[];
  totalContributions: number;
  totalInterest: number;
  targetAmount: number | null;
  targetAdjusted: number | null;
  shortfall: number | null;
  surplus: number | null;
  reachesTarget: boolean | null;
  requiredMonthlyContribution: number | null;
  correctionAnnualBps?: number;
  targetCorrectionAnnualBps?: number;
  correction?: GoalCorrection;
  currency?: string;
  series?: SimulationSeriesPoint[];
};
export type GoalProgress = {
  /** Progresso basis points contra a meta corrigida; null sem cotação. */
  basisPoints: number | null;
  remaining: number | null;
  monthlyContribution: number | null;
  /** Na moeda do objetivo; null quando falta cotação para BRL. */
  current: number | null;
  currentBrl: number;
  target: number;
  targetBrl: number | null;
  correctedTarget: number;
  correctedTargetBrl: number | null;
  currency: string;
  partial: boolean;
  exchangeRateDate: string | null;
  riskTolerance?: RiskTolerance;
  liquidityNeed?: LiquidityNeed;
  flexibility?: GoalFlexibility;
  correctionIndex?: CorrectionIndex;
  customIndexBps?: number | null;
  ownerKind?: GoalOwnerKind;
  correction?: GoalCorrection;
  requiredReturnBps?: number | null;
  compatibility?: GoalCompatibility;
  plannedMonthlyContribution: number | null;
  plannedMonthlyBrl?: number | null;
  requiredMonthlyContribution: number | null;
  requiredMonthlyBrl?: number | null;
  unassignedLegacyCurrent: number;
  unallocatedCurrent: number;
  allocations: GoalAllocation[];
  projection: GoalProjection | null;
};
export type GoalAllocationCapacity = {
  sourceKind: "account" | "investment";
  sourceId: string;
  /** Capacidade em centavos BRL (saldo/valor convertido pela cotação da data). */
  capacity: number;
  capacityBrl: number;
  capacityKnown: boolean;
  allocated: number;
  deficit: number;
  exceedsCapacity: boolean;
};
export type CompatibilityReason = {
  code: string;
  severity: "blocking" | "warning";
  message: string;
};
export type GoalInvestmentCompatibility = {
  goalId: string;
  investmentId: string;
  level: "compatible" | "attention" | "incompatible";
  compatible: boolean;
  allocatedAmount: number;
  allocatedAmountBrl: number;
  investmentAmountBrl: number | null;
  currency: string;
  goalCurrency: string;
  maturity: string;
  liquidity: string;
  risk: string;
  taxRegime?: string | null;
  concentrationShareBps?: number | null;
  reasons: CompatibilityReason[];
};

/** Avaliação consolidada do objetivo (Fase 3.1), explicada na UI e na IA. */
export type GoalCompatibility = {
  goalId: string;
  level: "compatible" | "attention" | "incompatible";
  compatible: boolean;
  currency: string;
  riskTolerance: RiskTolerance;
  liquidityNeed: LiquidityNeed;
  flexibility: GoalFlexibility;
  correctionIndex: CorrectionIndex;
  customIndexBps: number | null;
  ownerKind: GoalOwnerKind;
  correction: GoalCorrection;
  expectedAnnualReturnBps: number;
  requiredReturnBps: number | null;
  partial: boolean;
  allocatedInvestments: number;
  reasons: CompatibilityReason[];
};
/** Orçamento mensal (amount em centavos BRL) com comparativo realizado. */
export type Budget = RecordItem & {
  month: string; // YYYY-MM
  categoryId: string;
  amount: number;
  kind?: "income" | "expense";
  currency?: "BRL";
  planned?: number;
  actual?: number;
  realized?: number;
  remaining?: number;
  basisPoints?: number | null;
  overBudget?: boolean;
  partial?: boolean;
};
export type BudgetReportRow = {
  budgetId: string | null;
  month: string;
  categoryId: string;
  kind: "income" | "expense";
  planned: number;
  actual: number;
  amount: number;
  realized: number;
  remaining: number;
  basisPoints: number | null;
  overBudget: boolean;
  partial: boolean;
};
export type SimulationParameters = {
  initialAmount?: number;
  monthlyContribution?: number;
  months?: number;
  annualReturnBps?: number;
  expectedAnnualReturnBps?: number;
  annualInflationBps?: number;
  expectedAnnualInflationBps?: number;
  goalId?: string;
  targetAmount?: number;
};
/** Formato aceito em `goals[].allocations` ao gravar um objetivo. */
export type GoalAllocationInput =
  | { sourceType: "account"; accountId: string; amount: number; id?: string }
  | {
      sourceType: "investment";
      investmentId: string;
      amount: number;
      id?: string;
    };
export type SimulationSeriesPoint = {
  index: number;
  month: string; // YYYY-MM
  interest: number;
  contribution: number;
  balance: number;
};
export type Simulation = GoalProjection & {
  goalId: string | null;
  parameters: {
    initialAmount: number;
    monthlyContribution: number;
    months: number;
    annualReturnBps: number;
    expectedAnnualReturnBps: number;
    annualInflationBps: number;
    expectedAnnualInflationBps: number;
    goalId: string | null;
    targetAmount: number | null;
    correctionAnnualBps?: number;
    correction?: GoalCorrection;
    currency?: string;
    partial?: boolean;
  };
  goals: (GoalProjection & { goalId: string })[];
};
export type PerformanceMetrics = {
  gain: number | null;
  twr: number | null;
  xirr: number | null;
  reason: string | null;
  fxGain?: number;
  priceGain?: number;
};
/** Sistema de amortização de um financiamento/empréstimo (Fase 3.3). */
export type LoanSystem = "price" | "sac";

/** Parcela datada do cronograma de um financiamento (valores na moeda da conta). */
export type LoanInstallment = {
  number: number;
  dueDate: string;
  amount: number;
  interest: number;
  principal: number;
  balanceAfter: number;
};

/**
 * Conta no snapshot. Fase 3.2: `memberIds` lista todos os titulares e
 * `memberId` é o primeiro deles (legado). Fase 3.3: contas `type: "loan"`
 * trazem os termos `loan*` e os derivados calculados pelo backend
 * (`outstandingBalance`, `loanSchedule`, próxima parcela etc.).
 */
export type Account = RecordItem & {
  type?: string;
  currency?: string;
  memberId?: string;
  memberIds?: string[];
  loanPrincipal?: number;
  loanAnnualRateBps?: number;
  loanTermMonths?: number;
  loanSystem?: LoanSystem;
  loanStartDate?: string;
  loanDueDay?: number;
  loanLiabilityId?: string | null;
  outstandingBalance?: number;
  outstandingBrl?: number | null;
  paidInstallments?: number;
  totalInstallments?: number;
  nextDueDate?: string | null;
  nextPaymentAmount?: number | null;
  nextPaymentNumber?: number | null;
  finalDueDate?: string | null;
  settled?: boolean;
  loanSchedule?: LoanInstallment[];
};

export type Portfolio = {
  date: string;
  assets: number;
  liabilities: number;
  netWorth: number;
  partial: boolean;
  performance: PerformanceMetrics;
  rows: (RecordItem & {
    kind?: string;
    currency: string;
    amount: number;
    brl: number | null;
    /** Saldo devedor de linhas `loan` na moeda da conta. */
    outstandingBalance?: number;
    /** Passivo manual vinculado a um `loan`: fora dos totais (sem duplicar). */
    excludedFromTotals?: boolean;
    linkedLoanAccountId?: string;
    performance?: PerformanceMetrics;
  })[];
};
export type Snapshot = {
  portfolio: Portfolio;
  prices: RecordItem[];
  rates: RecordItem[];
  assets: RecordItem[];
  positionBatches: RecordItem[];
  accounts: Account[];
  transactions: Transaction[];
  categories: RecordItem[];
  members: FamilyMember[];
  goals: Goal[];
  goalAllocations: GoalAllocation[];
  budgets: Budget[];
  investments: RecordItem[];
  cards: RecordItem[];
  recurrences: RecordItem[];
  importBatches: RecordItem[];
  reconciliations: RecordItem[];
  importRules: RecordItem[];
  summary: Summary;
  invoices: {
    key: string;
    cardId: string;
    accountId: string;
    closingDate: string;
    dueDate: string;
    total: number;
    paid: number;
    credit?: number;
    remaining: number;
  }[];
  monthlyHistory: {
    cash: number | null;
    investments: number | null;
    partial: boolean;
    month: string;
    income: number;
    expense: number;
    net: number;
    netWorth: number | null;
  }[];
  postings: RecordItem[];
  /** Verificação do livro-razão persistido (Fase 8A), restrita no backend
   * a perfis administradores; o documento continua fonte dos saldos. */
  ledger?: LedgerStatus;
  goalProgress: Record<string, GoalProgress>;
  goalAllocationCapacity: GoalAllocationCapacity[];
  goalAllocationAlerts: GoalAllocationCapacity[];
  goalInvestmentCompatibility: Record<string, GoalInvestmentCompatibility[]>;
  goalCompatibility?: Record<string, GoalCompatibility>;
  budgetReport: {
    partial: boolean;
    rows: BudgetReportRow[];
    /** Totais por mês (YYYY-MM) para filtros; globais abaixo são de todos os meses. */
    totalsByMonth: Record<
      string,
      {
        plannedIncome: number;
        plannedExpense: number;
        actualIncome: number;
        actualExpense: number;
        partial: boolean;
      }
    >;
    plannedIncome: number;
    plannedExpense: number;
    actualIncome: number;
    actualExpense: number;
  };
  scenario?: Simulation;
  simulation?: Simulation;
  diagnosisSettings?: DiagnosisSettings[];
  merchants?: Merchant[];
  tags?: Tag[];
  indexSeries?: IndexSeriesPoint[];
  fundCompositions?: FundComposition[];
  investmentAnalytics?: InvestmentAnalytics;
  diagnosis?: Diagnosis;
  dashboardMetrics?: DashboardMetrics;
  upcomingBills?: UpcomingBill[];
  investmentDistributionByClass?: InvestmentDistributionByClass[];
  investmentDistributionByGeography?: InvestmentDistributionByGeography[];
  dashboardAlerts?: DashboardAlert[];
  /** Alertas determinísticos mesclados com o estado persistido (8B). */
  alerts?: DashboardAlert[];
  alertSummary?: AlertSummary;
  privacy?: PrivacyInfo;
  users?: UserProfile[];
  goalContributions?: GoalContribution[];
  goalContributionSummary?: Record<string, GoalContributionSummary>;
  expenseSplit?: ExpenseSplitReport;
  expenseSplitPreview?: ExpenseSplitPreview;
  monteCarlo?: MonteCarloResult;
  monteCarloExtended?: MonteCarloResult;
  retirement?: RetirementResult;
  realEstate?: RealEstateResult;
  employmentProfiles?: EmploymentProfile[];
  scenarios?: ScenarioRecord[];
  successionPlans?: SuccessionPlan[];
  educationPlans?: EducationPlan[];
  successionSummary?: SuccessionSummary;
  educationSummary?: EducationSummary;
  incomeLossSimulation?: IncomeLossSimulationResult;
  debtSimulation?: DebtSimulationResult;
  cashFlowScenario?: CashFlowScenarioResult;
  careerComparison?: CareerComparisonResult;
  retirementMonteCarlo?: RetirementMonteCarloResult;
  [key: string]: unknown;
};
/**
 * Espaço financeiro (Fase 7B): metadado público do índice `spaces.json`
 * (`id`/`name`/`createdAt`/`updatedAt`, na ordem do índice). Cada espaço tem
 * banco SQLCipher e senha mestra próprios; o nome aqui é só o rótulo do
 * seletor — o nome da família vive dentro do documento cifrado.
 */
export type SpaceEntry = {
  id: string;
  name: string;
  createdAt?: string | null;
  updatedAt?: string | null;
};

/** Payload de `spaces_list`/`space_select` (e do campo novo de `status`). */
export type SpacesPayload = {
  spaces: SpaceEntry[];
  activeId: string | null;
};

/**
 * Atualizações assinadas (Fase 8C, item 8.5): status geral do updater.
 * `configured` é falso sem endpoint (variável `PATRIMONIO_UPDATER_ENDPOINT`
 * ou `plugins.updater.endpoints` do `tauri.conf.json`); nesse caso checar
 * devolve o estado `not_configured` sem erro e o app segue offline.
 */
export type UpdaterStatus = {
  currentVersion: string;
  configured: boolean;
  endpoint?: string | null;
  publicKeyConfigured: boolean;
};

/** Resultado de `updater_check` (falha de rede vira `offline`, nunca erro). */
export type UpdaterCheckResult = UpdaterStatus & {
  status: "not_configured" | "up_to_date" | "update_available" | "offline" | "invalid" | string;
  message: string;
  updateAvailable: boolean;
  latestVersion?: string;
  notes?: string;
  pubDate?: string;
  url?: string;
};

/** Resultado de `updater_download` (assinatura conferida antes de salvar). */
export type UpdaterDownloadResult = {
  cancelled: boolean;
  saved: boolean;
  version?: string;
  notes?: string;
  verified?: boolean;
  fileName?: string;
};

/** Resultado de `space_delete`; `wasActive` ⇒ a UI volta à tela de bloqueio. */
export type SpaceDeleteResult = {
  id: string;
  deleted: boolean;
  wasActive: boolean;
  activeId: string | null;
};

/** `status` estendido (7B): `locked`/`exists` seguem para compatibilidade. */
export type VaultStatus = {
  locked: boolean;
  exists: boolean;
  activeSpaceId?: string | null;
  spaceCount?: number;
};

export type PermissionModule =
  | "overview"
  | "accounts"
  | "transactions"
  | "cards"
  | "budgets"
  | "investments"
  | "portfolio"
  | "goals"
  | "simulations"
  | "reports"
  | "imports"
  | "openFinance"
  | "ai"
  | "family"
  | "sync";
export type UserPermissions = {
  modules: Record<PermissionModule, boolean>;
  readOnly: boolean;
  manageUsers: boolean;
  viewAggregates: boolean;
  exportData: boolean;
  manageIntegrations: boolean;
};
export type UserProfile = {
  id: string;
  name: string;
  role: "owner" | "adult" | "dependent";
  memberId?: string | null;
  active: boolean;
  hasPin?: boolean;
  permissions?: UserPermissions;
  createdAt?: string;
  updatedAt?: string;
};
export type PrivacyInfo = {
  legacy: boolean;
  restricted: boolean;
  userId: string | null;
  name: string;
  role: "owner" | "adult" | "dependent";
  memberId: string;
  readOnly: boolean;
  modules: Record<PermissionModule, boolean>;
  permissions: {
    manageUsers: boolean;
    viewAggregates: boolean;
    exportData: boolean;
    manageIntegrations: boolean;
  };
  hidden: Partial<Record<string, number>>;
  aggregate: {
    present: boolean;
    cash: number;
    investments: number;
    assets: number;
    liabilities: number;
    netWorth: number;
    partial: boolean;
  } | null;
};
export type Visibility = "private" | "aggregate" | "shared" | "joint";
export type GoalContribution = RecordItem & {
  goalId: string;
  memberId: string;
  amount: number;
  date: string;
  note?: string;
};
export type GoalContributionSummary = {
  total: number;
  byMember: Record<string, number>;
  count: number;
  lastDate: string | null;
};
export type ExpenseSplitAllocation = {
  memberId: string;
  amount: number;
  shareBps?: number;
  income?: number;
};
export type ExpenseSplitMemberSummary = {
  memberId: string;
  name: string;
  paid: number;
  share: number;
  balance: number;
};
export type ExpenseSplitMonth = {
  members: ExpenseSplitMemberSummary[];
  unassignedPaid: number;
  unassignedShare: number;
  totalExpense: number;
  splitExpense: number;
  unsplitExpense: number;
};
export type ExpenseSplitReport = ExpenseSplitMonth & {
  months: Record<string, ExpenseSplitMonth>;
};
export type ExpenseSplitPreview = {
  amount: number;
  method: "equal" | "proportional_income" | "custom";
  splits: ExpenseSplitAllocation[];
  incomeFrom: string | null;
  incomeTo: string | null;
  incomes: Record<string, number>;
  warnings: string[];
};
export type MonteCarloResult = {
  parameters: {
    initialAmount: number;
    monthlyContribution: number;
    months: number;
    annualReturnBps: number;
    annualVolatilityBps: number;
    simulations: number;
    seed: number;
    targetAmount: number | null;
    /** Desemprego mensal opcional (Fase 5.1); ausente = comportamento original. */
    unemployment?: UnemploymentParams | null;
  };
  unemployment?: (UnemploymentParams & { episodes: number; unemployedMonths: number }) | null;
  successBps: number | null;
  successCount: number | null;
  shortfallProbabilityBps: number | null;
  medianShortfall: number | null;
  percentiles: Record<
    "p5" | "p10" | "p25" | "p50" | "p75" | "p90" | "p95",
    number
  >;
  meanFinal: number;
  minFinal: number;
  maxFinal: number;
  yearly: { year: number; month: number; p10: number; p50: number; p90: number }[];
  assumptions: string[];
  limitations: string[];
};
export type RetirementResult = {
  parameters: {
    currentAge: number;
    retirementAge: number;
    lifeExpectancy: number;
    currentAmount: number;
    monthlyContribution: number;
    monthlyExpense: number;
    otherIncome: number;
    annualReturnBps: number;
    retirementReturnBps: number;
    annualInflationBps: number;
  };
  monthsToRetirement: number;
  monthsInRetirement: number;
  monthlyWithdrawalToday: number;
  targetToday: number;
  targetNominal: number;
  projectedToday: number;
  projectedNominal: number;
  gapToday: number;
  surplusToday: number;
  requiredMonthlyContribution: number | null;
  fundedRatioBps: number;
  initialWithdrawalRateBps: number | null;
  totalContributions: number;
  lastsThroughLifeExpectancy: boolean;
  depletionMonths: number | null;
  depletionAge: number | null;
  yearly: {
    age: number;
    year: number;
    phase: "accumulation" | "retirement";
    balanceReal: number;
    balanceNominal: number;
    depleted: boolean;
  }[];
  assumptions: string[];
  limitations: string[];
};
export type RealEstateResult = {
  parameters: Record<string, number | string>;
  financing: {
    system: "price" | "sac";
    financedAmount: number;
    monthlyPaymentFirst: number;
    monthlyPaymentLast: number;
    totalPaid: number;
    totalInterest: number;
    totalAmortized: number;
    upfrontCosts: number;
    loanToValueBps: number;
  };
  buyNetWorthToday: number;
  rentNetWorthToday: number;
  differenceToday: number;
  betterOption: "buy" | "rent" | "tie";
  breakevenMonth: number | null;
  breakevenYear: number | null;
  totalRentPaidToday: number;
  totalOwnershipCostsToday: number;
  totalUpfrontCosts: number;
  yearly: {
    month: number;
    year: number;
    buyNetWorth: number;
    rentNetWorth: number;
    difference: number;
    propertyValue: number;
    debtBalance: number;
  }[];
  assumptions: string[];
  limitations: string[];
};
/** Desemprego mensal do Monte Carlo (Fase 5.1): perda do emprego sorteada a cada mês ocupado. */
export type UnemploymentParams = {
  probabilityBpsPerMonth: number;
  maxDurationMonths: number;
  replacementBps: number;
};

/** Parâmetros e resultado de `simulate_debt` (Fase 5.1), valores em centavos. */
export type DebtSimulationParams = {
  principal?: number;
  balance?: number;
  outstandingBalance?: number;
  accountId?: string;
  annualRateBps?: number;
  months?: number;
  termMonths?: number;
  system?: LoanSystem;
  extraMonthly?: number;
  extraAnnual?: number;
  extraOnce?: number;
  extraOnceMonth?: number;
};
export type DebtSimulationResult = {
  parameters: Record<string, unknown>;
  baseline: {
    monthsToPayoff: number;
    totalInterest: number;
    totalPaid: number;
    totalExtraPaid: number;
    firstPayment: number;
    lastPayment: number;
  };
  scenario: {
    monthsToPayoff: number;
    totalInterest: number;
    totalPaid: number;
    totalExtraPaid: number;
    firstPayment: number;
    lastPayment: number;
  };
  savings: { interestSaved: number; monthsSaved: number; totalPaidDifference: number };
  schedule: {
    month: number;
    payment: number;
    interest: number;
    principal: number;
    scheduledPrincipal: number;
    extraPrincipal: number;
    balanceAfter: number;
  }[];
  assumptions: string[];
  limitations: string[];
};

/** Parâmetros de `simulate_cash_flow` (Fase 5.1); omitidos derivam do snapshot. */
export type CashFlowScenarioParams = {
  months?: number;
  memberId?: string;
  monthlyIncome?: number;
  monthlyExpense?: number;
  initialCash?: number;
  initialInvestments?: number;
  foreignInvestmentsAmount?: number;
  annualReturnBps?: number;
  annualInflationBps?: number;
  annualIncomeGrowthBps?: number;
  salaryIncreaseBps?: number;
  salaryIncreaseMonth?: number;
  expenseReductionBps?: number;
  expenseChangeMonth?: number;
  incomeLoss?: { startMonth: number; durationMonths: number; replacementBps?: number };
  children?: {
    startMonth: number;
    oneTimeCost?: number;
    monthlyCost?: number;
    educationMonthlyCost?: number;
    educationStartMonth?: number;
    educationEndMonth?: number | null;
  }[];
  fxShock?: { month: number; variationBps: number };
  marketShock?: {
    dropBps: number;
    startMonth?: number;
    durationMonths?: number;
    recoveryMonths?: number;
  };
};
export type CashFlowScenarioResult = {
  parameters: Record<string, unknown>;
  basis: Record<string, unknown>;
  scenario: Record<string, number>;
  baseline: Record<string, number>;
  difference: Record<string, number>;
  yearly: Record<string, unknown>[];
  assumptions: string[];
  limitations: string[];
};

/** Proposta de comparação de carreira (`simulate_career`, Fase 5.1). */
export type CareerProposalParams = {
  label?: string;
  employmentProfileId?: string;
  memberId?: string;
  monthlySalary?: number;
  weeklyHoursX10?: number;
  weeklyHours?: number;
  benefitsMonthly?: number;
  pensionMatchBps?: number;
  pensionMatchMonthly?: number;
  commutingMonthlyCost?: number;
  expectedAnnualRaiseBps?: number;
  promotionExpectationBps?: number;
  promotionRaiseBps?: number;
  promotionYear?: number;
};
export type CareerComparisonParams = {
  memberId?: string;
  employmentProfileId?: string;
  years?: number;
  annualReturnBps?: number;
  annualInflationBps?: number;
  current?: CareerProposalParams;
  alternative?: CareerProposalParams;
};
export type CareerComparisonResult = {
  parameters: Record<string, unknown>;
  current: Record<string, unknown> & { yearly?: Record<string, unknown>[] };
  alternative: Record<string, unknown> & { yearly?: Record<string, unknown>[] };
  comparison: Record<string, unknown>;
  goalImpact: Record<string, unknown>;
  assumptions: string[];
  limitations: string[];
};

/** Parâmetros de `simulate_retirement_mc` (Fase 5.1). */
export type RetirementMonteCarloParams = {
  currentAge?: number;
  retirementAge?: number;
  lifeExpectancy?: number;
  currentAmount?: number;
  monthlyContribution?: number;
  monthlyExpense?: number;
  otherIncome?: number;
  annualReturnBps?: number;
  retirementReturnBps?: number;
  annualVolatilityBps?: number;
  retirementVolatilityBps?: number;
  annualInflationBps?: number;
  simulations?: number;
  seed?: number;
  unemployment?: UnemploymentParams;
};
/**
 * Cenário persistido (Fase 5.3): nome, tipo do simulador, parâmetros enviados
 * ao motor e resumo estruturado do resultado, com titular e visibilidade
 * como os demais recursos. Tipos canônicos gravados no Rust:
 * `debt`, `cash_flow`, `career`, `monte_carlo`, `retirement_mc`,
 * `simulate`, `retirement`, `real_estate` (aliases das ações aceitos).
 * Módulo `simulations`; gravar/excluir usa o fluxo normal de `put`/`delete`.
 */
export type ScenarioType =
  | "debt"
  | "cash_flow"
  | "career"
  | "monte_carlo"
  | "retirement_mc"
  | "simulate"
  | "retirement"
  | "real_estate";
export type ScenarioRecord = RecordItem & {
  name: string;
  type: ScenarioType | string;
  parameters: Record<string, unknown>;
  summary: Record<string, unknown>;
  memberId?: string;
  visibility?: Visibility;
  createdBy?: string;
  createdAt?: string;
  updatedAt?: string;
  updatedBy?: string;
};

export type RetirementMonteCarloResult = {
  parameters: Record<string, unknown>;
  unemployment?: (UnemploymentParams & { episodes: number; unemployedMonths: number }) | null;
  lastsBps: number;
  depletedBps: number;
  lastsCount: number;
  depletedCount: number;
  percentiles: Record<"p5" | "p10" | "p25" | "p50" | "p75" | "p90" | "p95", number>;
  percentilesNominal: { p50: number };
  meanFinal: number;
  minFinal: number;
  maxFinal: number;
  depletionAgePercentiles: { p10: number | null; p50: number | null; p90: number | null };
  medianDepletionAge: number | null;
  assumptions: string[];
  limitations: string[];
};

/**
 * Configuração de IA (Fase 6A). `activityModels` roteia provedor/modelo por
 * atividade; `fallback` só atua em falha transitória; `pricingOverrides`
 * complementa a tabela padrão de preços (USD por milhão de tokens).
 */
export type AiProtocol = "openai" | "openai_responses" | "anthropic" | "ollama";
export type AiActivityId =
  | "categorization"
  | "chat_simple"
  | "investment_analysis"
  | "complex_planning"
  | "sensitive_data";
export type AiActivityModelOverride = {
  provider?: string;
  protocol?: AiProtocol | string;
  baseUrl?: string;
  model?: string;
  temperature?: number;
  maxTokens?: number;
  privacyMode?: string;
  /** Quando true, a atividade exige endpoint em loopback. */
  localOnly?: boolean;
};
export type AiFallbackSettings = {
  provider: string;
  protocol: AiProtocol | string;
  baseUrl: string;
  model: string;
  temperature?: number | null;
  maxTokens?: number | null;
};
export type AiPriceOverride = {
  provider?: string | null;
  model: string;
  inputUsdPerMillion: number;
  outputUsdPerMillion: number;
};
/**
 * Agendamento dos relatórios proativos (Fase 6.6, backend 6B): somente
 * `monthly` é suportado; a revisão do mês M vence no dia `dayOfMonth`
 * (1–28) do mês M+1. Ausente em configurações antigas ⇒ desativado.
 */
export type AiReportSchedule = {
  enabled: boolean;
  frequency: "monthly" | string;
  dayOfMonth: number;
};
export type AiSettingsValues = {
  provider: string;
  protocol: AiProtocol | string;
  baseUrl: string;
  model: string;
  privacyMode: string;
  temperature: number;
  maxTokens: number;
  monthlyLimitUsd: number;
  allowedTools: string[] | null;
  activityModels?: Record<string, AiActivityModelOverride> | null;
  fallback?: AiFallbackSettings | null;
  pricingOverrides?: AiPriceOverride[] | null;
  reportSchedule?: AiReportSchedule | null;
};
/**
 * Evidência clicável de um relatório proativo (Fase 6.6). `kind`:
 * `monthly_summary`, `category_change`, `budget_over`, `invoice_open`,
 * `goal_attention` ou `diagnosis`. Campos `categoryId`/`goalId`/`id`
 * abrem os dados de origem na UI (6C); `valueCents` é em centavos BRL
 * quando aplicável, `detail` traz o conferível da afirmação.
 */
export type AiReportEvidence = {
  kind: string;
  month: string;
  label: string;
  valueCents: number | null;
  valueBrl: string | null;
  categoryId: string | null;
  goalId: string | null;
  id: string | null;
  detail: Record<string, unknown>;
};
/** Relatório proativo determinístico (`ai_reports`, escopo do perfil). */
export type AiReport = {
  id: string;
  type: "monthly_review" | string;
  period: string;
  content: string;
  evidence: AiReportEvidence[];
  createdAt: string;
  readAt: string | null;
};
/** Retorno de `ai_list_reports` / `ai_ensure_due_reports` (6B). */
export type AiReportsPayload = {
  reports?: AiReport[];
  generated?: AiReport[];
  generatedCount?: number;
  duePeriod?: string | null;
  unreadCount: number;
  schedule: AiReportSchedule;
};
/** Retorno de `ai_generate_report(period)` com período explícito (6B/6D). */
export type AiGenerateReportResult = {
  report: AiReport;
  created: boolean;
};
/**
 * Contexto opcional da tela atual (Fase 6.5), enviado como parâmetro
 * `context` retrocompatível de `ai_send_message`. Apenas rótulos da
 * interface: nome da página/seção, mês selecionado (`YYYY-MM`) e nomes
 * dos filtros ativos nas chaves fechadas do backend (`account`,
 * `category`, `tag`, `member`, `kind`, `status`). O backend limpa cada
 * rótulo, descarta o que não conhece e aplica a pseudonimização dos
 * modos Agregado/Pseudonimizado (e Personalizado externo) antes do
 * envio; o texto não é gravado como mensagem da conversa.
 */
export type AssistantScreenContext = {
  page?: string;
  section?: string;
  month?: string;
  filters?: Partial<
    Record<"account" | "category" | "tag" | "member" | "kind" | "status", string>
  > &
    Record<string, string>;
};
/**
 * Consumo do mês corrente devolvido em `settings_payload` (custo em
 * micros USD). `estimatedCalls` conta chamadas com tokens estimados ou
 * preço desconhecido (custo USD 0 nessas linhas — pode subestimar).
 */
export type AiMonthlyUsage = {
  month: string;
  calls: number;
  inputTokens: number;
  outputTokens: number;
  costUsdMicros: number;
  costUsd: number;
  estimatedCalls: number;
  limitUsd: number;
  blocked: boolean;
};
/** Estado do cofre do SO para as chaves de API (nunca contém segredo). */
export type AiKeyStoreInfo = {
  available: boolean;
  backend: string;
  persistent: boolean;
  warning: string | null;
};
export type AiSeedPriceDefault = {
  provider: string;
  model: string;
  inputUsdPerMillion: number;
  outputUsdPerMillion: number;
};

export type DeviceSyncPeer = {
  fileName: string;
  deviceId: string;
  deviceName: string;
  exportedAt: string;
};
export type DeviceSyncRun = {
  id: string;
  startedAt: string;
  finishedAt: string | null;
  status: "success" | "partial" | "error";
  direction: "folder" | "export" | "import";
  peers: number;
  added: number;
  updated: number;
  deleted: number;
  conflicts: number;
  errorMessage: string | null;
};
export type DeviceSyncConflict = {
  collection: string;
  recordId: string;
  winner: "local" | "remote";
  reason: "timestamp" | "tie";
  localUpdatedAt?: string;
  remoteUpdatedAt?: string;
};
export type DeviceSyncReport = {
  peers?: number;
  added: number;
  updated: number;
  deleted: number;
  conflictCount: number;
  conflicts: DeviceSyncConflict[];
  collections?: Record<
    string,
    { added: number; updated: number; deleted: number }
  >;
};
export type DeviceSyncOverview = {
  configured: boolean;
  deviceId: string;
  deviceName: string;
  folderPath: string;
  lastSyncAt: string | null;
  peers: DeviceSyncPeer[];
  runs: DeviceSyncRun[];
  lastReport: DeviceSyncReport | null;
};
export type Action =
  | {
      type: "reconcile";
      kind: "match" | "transfer" | "refund";
      sourceId: string;
      targetId: string;
    }
  | { type: "reconcile"; kind: "accept"; sourceId: string }
  | { type: "undo_reconciliation"; reconciliationId: string }
  | { type: "snapshot"; date?: string }
  | { type: "simulate"; parameters: SimulationParameters }
  | {
      type: "put";
      collection: string;
      item: Partial<RecordItem> & Record<string, unknown>;
    }
  | { type: "delete"; collection: string; id: string }
  | { type: "import_batch"; accountId: string; rows: Partial<Transaction>[] }
  | { type: "undo_import"; batchId: string }
  | { type: "generate_recurrence"; id: string; date: string }
  | {
      type: "installment_purchase";
      item: Partial<Transaction> & { cardId: string; installmentCount: number };
    }
  | {
      type: "investment_transfer";
      investmentId: string;
      accountId: string;
      kind: "contribution" | "redemption" | "dividend";
      quantity?: string;
      fee?: number;
      rate?: string;
      amount: number;
      date: string;
      /** Origem da atualização registrada na avaliação (Fase 4.4). */
      source?: string;
    }
  | {
      type: "investment_valuation";
      investmentId: string;
      amount?: number;
      price?: string;
      date: string;
      /** Origem da atualização registrada na avaliação (Fase 4.4). */
      source?: string;
    }
  | {
      type: "import_fund_compositions";
      rows: Partial<RecordItem>[];
    }
  | { type: "import_positions"; rows: Partial<RecordItem>[] }
  | { type: "undo_positions"; batchId: string }
  | {
      type: "import_index_series";
      rows: Partial<RecordItem>[];
    }
  | { type: "monte_carlo"; parameters: Record<string, unknown> }
  | { type: "retirement_plan"; parameters: Record<string, unknown> }
  | { type: "real_estate_plan"; parameters: Record<string, unknown> }
  | { type: "expense_split_preview"; parameters: Record<string, unknown> }
  | { type: "simulate_debt"; parameters: DebtSimulationParams }
  | { type: "simulate_cash_flow"; parameters: CashFlowScenarioParams }
  | { type: "simulate_career"; parameters: CareerComparisonParams }
  | { type: "simulate_monte_carlo"; parameters: Record<string, unknown> }
  | { type: "simulate_retirement_mc"; parameters: RetirementMonteCarloParams }
  | { type: "simulate_income_loss"; parameters: IncomeLossSimulationParams };

/**
 * Estado de verificação do livro-razão persistido (Fase 8A). O documento
 * continua sendo a fonte dos saldos do snapshot; o livro em partidas
 * dobradas é conferido contra ele em centavos a cada escrita/abertura.
 * Para perfis sem administração o backend devolve apenas
 * `{available: false, restricted: true}`.
 */
export type LedgerStatus = {
  available: boolean;
  restricted?: boolean;
  source?: string;
  entries?: number;
  postings?: number;
  balanced?: boolean;
  unbalancedEntries?: number;
  orphans?: number;
  accountsChecked?: number;
  accountsMatched?: number;
  mismatches?: {
    accountId: string;
    currency: string;
    ledgerCents: number;
    documentCents: number;
  }[];
  ok?: boolean;
  rebuilt?: boolean;
  error?: string;
};

/** Linha da auditoria detalhada (Fase 8A), com antes/depois redigidos. */
export type AuditEntry = {
  id: number;
  operation: string;
  collection: string | null;
  record: string | null;
  entityId: string | null;
  userId: string;
  createdAt: string | null;
  before: unknown;
  after: unknown;
};

/** Filtros da consulta paginada de auditoria (Fase 8A). */
export type AuditFilters = {
  from?: string;
  to?: string;
  operation?: string;
  collection?: string;
  userId?: string;
  entityId?: string;
  text?: string;
  page?: number;
  pageSize?: number;
};

export type AuditListResult = {
  items: AuditEntry[];
  total: number;
  page: number;
  pageSize: number;
  pages: number;
};
