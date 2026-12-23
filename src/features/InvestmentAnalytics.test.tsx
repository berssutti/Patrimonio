// @vitest-environment jsdom
import React from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render as rtlRender,
  screen,
} from "@testing-library/react";
import { SnackbarProvider } from "../components/Snackbar";

/** Render direto sempre sob o provedor global de notificações. */
function render(ui: React.ReactElement) {
  return rtlRender(<SnackbarProvider>{ui}</SnackbarProvider>);
}
import InvestmentAnalytics, {
  parseFundCompositionCsv,
  parseFundHoldingsText,
  parseIndexSeriesCsv,
} from "./InvestmentAnalytics";

afterEach(() => cleanup());

function bench(overrides: Record<string, unknown> = {}) {
  return {
    kind: "cdi",
    label: "CDI",
    available: true,
    reason: null,
    returnRatio: 0.05,
    returnBps: 500,
    from: "2024-01-01",
    to: "2026-12-22",
    baselineDate: "2024-01-01",
    baselineValue: "100",
    baselineName: "CDI",
    endDate: "2024-12-01",
    endValue: "105",
    points: 12,
    pointsUsed: 12,
    portfolioReturnRatio: 0.08,
    portfolioReturnBps: 800,
    excessRatio: 0.03,
    excessBps: 300,
    ...overrides,
  };
}

function analyticsFixture() {
  return {
    asOf: "2026-12-22",
    currency: "BRL",
    available: true,
    reason: null,
    notes: [],
    benchmarks: {
      portfolio: {
        cdi: bench(),
        ipca: bench({
          kind: "ipca",
          label: "IPCA",
          available: false,
          reason: "Série IPCA não cadastrada: cadastre pontos em Investimentos.",
          returnRatio: null,
          returnBps: null,
          excessRatio: null,
          excessBps: null,
        }),
      },
      positions: [
        {
          investmentId: "i1",
          name: "Fundo A",
          symbol: "FA1",
          currency: "BRL",
          start: "2024-01-01",
          twr: 0.08,
          xirr: 0.07,
          gain: 8000,
          benchmarks: {
            cdi: bench(),
            ipca: bench({ kind: "ipca", label: "IPCA", available: false, reason: "sem série", returnRatio: null, returnBps: null, excessBps: null, excessRatio: null }),
          },
        },
      ],
      series: [{ kind: "cdi", name: "CDI", points: 12, firstDate: "2024-01-01", lastDate: "2024-12-01", firstValue: "100", lastValue: "105" }],
      criterion: "Retorno do benchmark = nível no fim ÷ nível na base − 1.",
    },
    realReturn: {
      available: false,
      reason: "Retorno real indisponível: sem série IPCA utilizável nem premissa manual.",
      start: "2024-01-01",
      end: "2026-12-22",
      nominal: { twr: 0.08, xirr: 0.07 },
      twrReal: null,
      twrRealBps: null,
      xirrReal: null,
      xirrRealBps: null,
      premiseAnnualBps: null,
      inflation: {
        available: false,
        source: null,
        reason: "Série IPCA não cadastrada.",
        annualBps: null,
        annualRatio: null,
        periodRatio: null,
        periodBps: null,
        premiseAnnualBps: null,
        from: "2024-01-01",
        to: "2026-12-22",
        baselineDate: null,
        endDate: null,
      },
    },
    risk: {
      available: false,
      reason: "Série mensal insuficiente: são necessárias ao menos 12 observações mensais consecutivas (atual: 3).",
      minObservations: 12,
      observations: 3,
      annualizedVolatility: null,
      annualizedVolatilityBps: null,
      maxDrawdown: null,
      maxDrawdownBps: null,
      peakMonth: null,
      troughMonth: null,
      from: "2024-02",
      to: "2024-04",
      monthlyReturns: [],
      criterion: "Volatilidade anualizada = desvio-padrão × √12.",
    },
    concentration: {
      available: true,
      reason: null,
      totalBrl: 1000000,
      partial: false,
      excludedWithoutQuote: 0,
      thresholds: { hhiGoodBps: 2500, hhiAttentionBps: 5000, top1GoodBps: 3000, top1AttentionBps: 6000, top3GoodBps: 6000, top3AttentionBps: 8000 },
      dimensions: {
        issuer: {
          dimension: "issuer", label: "Emissor", available: true, reason: null, status: "attention",
          hhiBps: 3800, top1Bps: 5000, top1Key: "Emissor A", top3Bps: 10000, top3Keys: ["Emissor A", "Emissor B", "Emissor C"],
          groups: [
            { key: "Emissor A", amountBrl: 500000, shareBps: 5000, count: 1 },
            { key: "Emissor B", amountBrl: 300000, shareBps: 3000, count: 1 },
          ],
          missingKeyBrl: 0, explanation: "Maior concentração em Emissor A: 50.0% da carteira em BRL.",
        },
        custodian: { dimension: "custodian", label: "Custodiante", available: false, reason: "sem custódia", status: "no_data", hhiBps: null, top1Bps: null, top1Key: null, top3Bps: null, top3Keys: [], groups: [], missingKeyBrl: 0 },
        assetClass: { dimension: "assetClass", label: "Classe", available: false, reason: "sem classe", status: "no_data", hhiBps: null, top1Bps: null, top1Key: null, top3Bps: null, top3Keys: [], groups: [], missingKeyBrl: 0 },
        currency: { dimension: "currency", label: "Moeda", available: false, reason: "sem moeda", status: "no_data", hhiBps: null, top1Bps: null, top1Key: null, top3Bps: null, top3Keys: [], groups: [], missingKeyBrl: 0 },
        geography: {
          dimension: "geography", label: "Geografia", available: true, reason: null, status: "attention",
          hhiBps: 5200, top1Bps: 6000, top1Key: "Brasil", top3Bps: 10000, top3Keys: ["Brasil", "Não informado"],
          groups: [
            { key: "Brasil", amountBrl: 600000, shareBps: 6000, count: 1 },
            { key: "Não informado", amountBrl: 400000, shareBps: 4000, count: 1 },
          ],
          missingKeyBrl: 400000, explanation: "Maior concentração em Brasil: 60.0% da carteira em BRL.",
        },
      },
      alerts: [
        { id: "concentration:issuer:top3", dimension: "issuer", metric: "top3", severity: "critical", valueBps: 10000, thresholdBps: 8000, key: "Emissor A", message: "Concentração (Emissor): Top 3 de 100.0% acima do limiar de atenção (80.0%)." },
      ],
      criterion: "HHI = soma dos quadrados das participações × 10000.",
    },
    liquidity: {
      available: true,
      reason: null,
      asOf: "2026-12-22",
      buckets: {
        immediate: { label: "Imediata", amountBrl: 100000, count: 1 },
        upTo30: { label: "Até 30 dias", amountBrl: 200000, count: 1 },
        upTo90: { label: "Até 90 dias", amountBrl: 300000, count: 1 },
        atMaturity: { label: "No vencimento", amountBrl: 400000, count: 1 },
        unknown: { label: "Sem classificação", amountBrl: 50000, count: 1 },
      },
      classifiedBrl: 1000000,
      immediateBrl: 100000,
      liquidTotalBrl: 1000000,
      unknownBrl: 50000,
      unknownCount: 1,
      partial: false,
      excludedWithoutQuote: 0,
      cashBrl: 250000,
      totalInvestmentsBrl: 1050000,
      criterion: "Classificação documentada no módulo.",
    },
    calendar: {
      available: true,
      reason: null,
      asOf: "2026-12-22",
      startMonth: "2026-12",
      monthsCount: 24,
      partial: false,
      totals: { investmentMaturitiesBrl: 100000, liabilitiesBrl: 50000, loanInstallmentsBrl: 300000, totalBrl: 450000, items: 3 },
      months: [
        {
          month: "2027-01", label: "2027-01",
          investmentMaturitiesBrl: 100000, liabilitiesBrl: 50000, loanInstallmentsBrl: 0, totalBrl: 150000,
          partial: false, count: 2,
          items: [
            { kind: "investment_maturity", date: "2027-01-15", title: "CDB", amountCents: 100000, amountBrl: 100000, currency: "BRL", partial: false, overdue: false, investmentId: "i1" },
            { kind: "liability", date: "2027-01-20", title: "Dívida", amountCents: 50000, amountBrl: 50000, currency: "BRL", partial: false, overdue: false },
          ],
        },
        { month: "after", label: "Depois dos próximos 24 meses", investmentMaturitiesBrl: 200000, liabilitiesBrl: 0, loanInstallmentsBrl: 300000, totalBrl: 500000, partial: false, count: 1, items: [{ kind: "investment_maturity", date: "2030-01-01", title: "Tesouro", amountCents: 200000, amountBrl: 200000, currency: "BRL", partial: false, overdue: false, investmentId: "i2" }] },
      ],
      criterion: "24 meses a partir do mês corrente + depois.",
    },
    taxation: {
      available: true,
      reason: "Rentabilidade líquida consolidada não estimada: há posição(ões) com tributação desconhecida.",
      isEstimate: true,
      label: "Estimativa de rentabilidade líquida — não é valor garantido nem cálculo fiscal.",
      asOf: "2026-12-22",
      portfolio: {
        isEstimate: true,
        available: false,
        reason: "Rentabilidade líquida consolidada não estimada: há posição(ões) com tributação desconhecida ou sem alíquota (1 desconhecida(s)).",
        grossTwr: 0.08, grossTwrBps: 800, grossXirr: 0.07, grossXirrBps: 700,
        grossGainCents: 16000, sumGrossGainCents: null, sumEstimatedTaxCents: null, sumNetGainCents: null,
        estimatedTaxCents: null, netTwr: null, netTwrBps: null, netXirr: null, netXirrBps: null, netGainCents: null,
      },
      positions: [
        {
          investmentId: "i1", name: "Fundo A", symbol: "FA1", currency: "BRL",
          taxRegime: "taxable", taxRateBps: 1500, taxationNotes: "alíquota de referência", geography: "Brasil",
          grossTwr: 0.08, grossTwrBps: 800, grossXirr: 0.07, grossXirrBps: 700, grossGainCents: 8000,
          estimatedTaxCents: 1200, netTwr: 0.068, netTwrBps: 680, netXirr: 0.0595, netXirrBps: 595, netGainCents: 6800,
          isEstimate: true, available: true, reason: null,
          lastUpdateDate: "2026-12-01", lastUpdateSource: "corretora-x", lastUpdateUpdatedAt: "2026-12-01T10:00:00Z",
        },
        {
          investmentId: "i2", name: "Fundo B", symbol: "FB1", currency: "BRL",
          taxRegime: "unknown", taxRateBps: null, taxationNotes: null, geography: "Não informado",
          grossTwr: 0.08, grossTwrBps: 800, grossXirr: null, grossXirrBps: null, grossGainCents: 8000,
          estimatedTaxCents: null, netTwr: null, netTwrBps: null, netXirr: null, netXirrBps: null, netGainCents: null,
          isEstimate: true, available: false, reason: "Tributação desconhecida para esta posição: rentabilidade líquida não estimada (nenhum regime foi presumido).",
          lastUpdateDate: "2026-11-15", lastUpdateSource: null, lastUpdateUpdatedAt: null,
        },
      ],
      warnings: [
        { investmentId: "i2", name: "Fundo B", symbol: "FB1", taxRegime: "unknown", message: "Tributação desconhecida para esta posição: rentabilidade líquida não estimada (nenhum regime foi presumido)." },
      ],
      counts: { exempt: 0, taxableWithRate: 1, taxableWithoutRate: 0, unknown: 1, total: 2 },
      criterion: "Estimativa simplificada: imposto somente sobre ganho positivo.",
    },
    lookThrough: {
      available: true,
      reason: null,
      asOf: "2026-12-22",
      partial: true,
      totalInvestmentsBrl: 350000,
      excludedWithoutQuote: 0,
      matchedBrl: 300000,
      coveredBrl: 300000,
      uncoveredBrl: 50000,
      unmatchedBrl: 50000,
      coverageBpsOfInvestments: 8571,
      funds: [
        { investmentId: "i1", name: "Fundo A", symbol: "FUND_A", amountBrl: 100000, compositionFound: true, reason: null, compositionId: "c1", compositionAsOf: "2024-06-01", compositionSource: "gestora-a", holdingsCount: 2, coveredBps: 10000, uncoveredBps: 0, coveredBrl: 100000, uncoveredBrl: 0 },
        { investmentId: "i3", name: "Fundo C", symbol: "SEMCOMP", amountBrl: 50000, compositionFound: false, reason: "Nenhuma composição cadastrada para este símbolo: exposição econômica indisponível para a posição.", compositionId: null, compositionAsOf: null, compositionSource: null, holdingsCount: 0, coveredBps: 0, uncoveredBps: null, coveredBrl: 0, uncoveredBrl: 50000 },
      ],
      topHoldings: [
        { ticker: "AAA", name: "Alfa", country: "Estados Unidos", currency: "USD", sector: "Tecnologia", amountBrl: 160000, shareOfCoveredBps: 5333, shareOfInvestmentsBps: 4571 },
        { ticker: "BBB", name: "Beta", country: "Brasil", currency: "BRL", sector: "Bancos", amountBrl: 40000, shareOfCoveredBps: 1333, shareOfInvestmentsBps: 1143 },
      ],
      byCountry: [
        { key: "Estados Unidos", amountBrl: 160000, shareOfCoveredBps: 5333, shareOfInvestmentsBps: 4571 },
        { key: "Brasil", amountBrl: 40000, shareOfCoveredBps: 1333, shareOfInvestmentsBps: 1143 },
      ],
      byCurrency: [
        { key: "USD", amountBrl: 160000, shareOfCoveredBps: 5333, shareOfInvestmentsBps: 4571 },
        { key: "BRL", amountBrl: 40000, shareOfCoveredBps: 1333, shareOfInvestmentsBps: 1143 },
      ],
      bySector: [
        { key: "Tecnologia", amountBrl: 160000, shareOfCoveredBps: 5333, shareOfInvestmentsBps: 4571 },
        { key: "Bancos", amountBrl: 40000, shareOfCoveredBps: 1333, shareOfInvestmentsBps: 1143 },
      ],
      overlapMatrix: {
        available: true, fundsCount: 2,
        pairs: [{ aInvestmentId: "i1", aSymbol: "FUND_A", bInvestmentId: "i4", bSymbol: "FUND_B", overlapBps: 5000, commonHoldings: 1 }],
        criterion: "Sobreposição = Σ min(pesoA, pesoB) por ticker comum (bps).",
      },
      diversification: {
        available: true, reason: null, basis: "covered", holdingsCount: 3,
        hhiBps: 4133, top1Bps: 5333, top3Bps: 10000, top10Bps: 10000, effectiveHoldings: 2.42,
        criterion: "HHI da parcela coberta; efetivos = 10000 ÷ HHI.",
      },
      criterion: "Exposição = Σ valor da posição × peso ÷ 10000.",
      limitations: ["Composições são as cadastradas pelo usuário (data-base e origem por fundo)."],
    },
    income: {
      available: true,
      reason: null,
      totalBrl: 6000,
      count: 3,
      partial: false,
      excludedWithoutQuote: 0,
      byInvestment: [
        { investmentId: "i1", name: "FII", symbol: "FII1", currency: "BRL", totalBrl: 4000, count: 2, excludedWithoutQuote: 0, firstDate: "2024-02-10", lastDate: "2025-01-15", costBrl: 100000, yieldOnCostBps: 400, yieldReason: null },
        { investmentId: "i2", name: "Sem custo", symbol: "S1", currency: "BRL", totalBrl: 2000, count: 1, excludedWithoutQuote: 0, firstDate: "2024-02-20", lastDate: "2024-02-20", costBrl: null, yieldOnCostBps: null, yieldReason: "Custo médio/quantidade atuais não informados: nenhum custo foi presumido." },
      ],
      byMonth: [{ month: "2024-02", totalBrl: 3000, count: 2, excludedWithoutQuote: 0 }],
      byYear: [{ year: "2024", totalBrl: 3000, count: 2, excludedWithoutQuote: 0 }],
      criterion: "Somente lançamentos dividend=true.",
    },
  } as any;
}

function stateFixture(overrides: Record<string, unknown> = {}) {
  return {
    investmentAnalytics: analyticsFixture(),
    indexSeries: [
      { id: "p1", name: "CDI", kind: "cdi", date: "2024-01-01", value: "100", source: "manual" },
    ],
    fundCompositions: [
      {
        id: "c1", symbol: "FUND_A", asOf: "2024-06-01", source: "gestora-a",
        holdings: [
          { ticker: "AAA", name: "Alfa", weightBps: 6000, country: "Estados Unidos", currency: "USD", sector: "Tecnologia" },
          { ticker: "BBB", name: "Beta", weightBps: 4000, country: "Brasil", currency: "BRL", sector: "Bancos" },
        ],
      },
    ],
    investmentDistributionByGeography: [
      { geography: "Brasil", amountBrl: 600000, shareBps: 6000, count: 1, partial: false },
      { geography: "Não informado", amountBrl: 400000, shareBps: 4000, count: 1, partial: false },
    ],
    diagnosisSettings: [],
    privacy: { legacy: true, permissions: { manageUsers: true } },
    ...overrides,
  } as any;
}

describe("InvestmentAnalytics (Fase 4A)", () => {
  it("renderiza benchmarks, retorno real indisponível, risco mínimo e concentrações com alertas", () => {
    render(<InvestmentAnalytics state={stateFixture()} execute={vi.fn()} />);
    expect(screen.getByText("Analíticos de investimentos")).toBeTruthy();
    expect(screen.getAllByText(/5\.00%/).length).toBeGreaterThan(0); // CDI (e 15,00% da tributação também casa a regex)
    expect(screen.getByText(/Série IPCA não cadastrada/)).toBeTruthy();
    expect(screen.getByText(/Retorno real indisponível/)).toBeTruthy();
    expect(screen.getByText(/ao menos 12 observações/)).toBeTruthy();
    expect(screen.getByText(/Top 3 de 100\.0% acima do limiar de atenção/)).toBeTruthy();
    expect(screen.getByText("Emissor A")).toBeTruthy();
    expect(screen.getByText(/Total classificado:/)).toBeTruthy();
    expect(screen.getByText("2027-01")).toBeTruthy();
    expect(screen.getByText(/Depois dos próximos 24 meses/)).toBeTruthy();
    expect(screen.getByText(/4\.00%/)).toBeTruthy(); // yield sobre custo
    expect(screen.getByText(/Custo médio\/quantidade atuais não informados/)).toBeTruthy();
  });

  it("mostra estado vazio/indisponível com motivo sem analíticos", () => {
    render(<InvestmentAnalytics state={{}} execute={vi.fn()} />);
    expect(screen.getByText("Analíticos indisponíveis para este perfil.")).toBeTruthy();
    expect(screen.getByText("Nenhum ponto de índice cadastrado.")).toBeTruthy();
  });

  it("cadastra um ponto de índice pela UI", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    render(<InvestmentAnalytics state={stateFixture()} execute={execute} />);
    fireEvent.change(screen.getByLabelText("Tipo da série"), { target: { value: "ipca" } });
    fireEvent.change(screen.getByLabelText("Data do ponto"), { target: { value: "2024-03-01" } });
    fireEvent.change(screen.getByLabelText("Valor do índice (nível)"), { target: { value: "104,50" } });
    fireEvent.click(screen.getByText("Cadastrar ponto do índice"));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "indexSeries",
      item: { name: "IPCA", kind: "ipca", date: "2024-03-01", value: "104.50", source: "manual" },
    });
    expect(await screen.findByText("Ponto do índice cadastrado.")).toBeTruthy();
  });

  it("apaga um ponto de índice", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    render(<InvestmentAnalytics state={stateFixture()} execute={execute} />);
    fireEvent.click(screen.getByLabelText("Apagar ponto CDI em 2024-01-01"));
    expect(execute).toHaveBeenCalledWith({ type: "delete", collection: "indexSeries", id: "p1" });
    expect(await screen.findByText("Ponto do índice excluído.")).toBeTruthy();
  });

  it("salva a premissa manual de inflação (manageUsers) em diagnosisSettings", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    render(<InvestmentAnalytics state={stateFixture()} execute={execute} />);
    fireEvent.change(screen.getByLabelText("Premissa manual de inflação (% ao ano)"), { target: { value: "4,5" } });
    fireEvent.click(screen.getByText("Salvar premissa de inflação"));
    expect(execute).toHaveBeenCalledWith(
      expect.objectContaining({
        type: "put",
        collection: "diagnosisSettings",
        item: expect.objectContaining({ id: "diagnosis-default", manualInflationAnnualBps: 450 }),
      }),
    );
    // Sucesso da operação vai para o Snackbar global, não mais notice inline.
    const message = await screen.findByText("Premissa de inflação salva.");
    const snack = message.closest('[role="status"]');
    expect(snack?.className).toContain("snackbar--global");
    expect(snack?.className).toContain("snackbar--success");
  });

  it("falha operacional ao salvar a premissa vai para o Snackbar global", async () => {
    const execute = vi
      .fn()
      .mockRejectedValue(new Error("Não foi possível gravar a premissa"));
    render(<InvestmentAnalytics state={stateFixture()} execute={execute} />);
    fireEvent.change(screen.getByLabelText("Premissa manual de inflação (% ao ano)"), { target: { value: "4,5" } });
    fireEvent.click(screen.getByText("Salvar premissa de inflação"));
    expect(
      await screen.findByText("Não foi possível gravar a premissa"),
    ).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain(
      "Não foi possível gravar a premissa",
    );
  });

  it("parseia CSV de índices com erros por linha e importa via ação em lote", async () => {
    const parsed = parseIndexSeriesCsv([
      ["name", "date", "value", "kind", "source"],
      ["CDI", "2024-01-01", "100", "cdi", "manual"],
      ["IPCA", "01/02/2024", "101,5", "ipca", "fonte-x"],
      ["CDI", "2024-03-01", "abc", "cdi", "manual"],
    ]);
    expect(parsed.rows).toHaveLength(2);
    expect(parsed.rows[1]).toMatchObject({ name: "IPCA", date: "2024-02-01", value: "101.5" });
    expect(parsed.errors).toEqual([{ line: 4, message: expect.stringContaining("Valor do índice inválido") }]);

    const execute = vi.fn().mockResolvedValue(undefined);
    render(<InvestmentAnalytics state={stateFixture()} execute={execute} />);
    const file = new File(
      ["name;date;value;kind;source\nCDI;2024-01-01;100;cdi;manual\nCDI;2024-02-01;101,5;cdi;manual\n"],
      "indices.csv",
      { type: "text/csv" },
    );
    fireEvent.change(screen.getByLabelText("Arquivo CSV de séries de índices"), { target: { files: [file] } });
    expect(await screen.findByText(/2 pontos válidos/)).toBeTruthy();
    fireEvent.click(screen.getByText("Importar séries do CSV"));
    expect(
      await screen.findByText("Séries de índices importadas do CSV."),
    ).toBeTruthy();
    expect(execute).toHaveBeenCalledWith(
      expect.objectContaining({
        type: "import_index_series",
        rows: expect.arrayContaining([
          expect.objectContaining({ name: "CDI", date: "2024-01-01", value: "100" }),
          expect.objectContaining({ name: "CDI", date: "2024-02-01", value: "101.5" }),
        ]),
      }),
    );
  });

  it("renderiza tributação estimada com alerta, geografia e look-through com sobreposição", () => {
    render(<InvestmentAnalytics state={stateFixture()} execute={vi.fn()} />);
    expect(screen.getByText(/Estimativa de rentabilidade líquida — não é valor garantido/)).toBeTruthy();
    expect(screen.getAllByText(/Tributação desconhecida para esta posição/).length).toBeGreaterThan(0);
    expect(screen.getByText(/Rentabilidade líquida consolidada não estimada/)).toBeTruthy();
    expect(screen.getByText(/corretora-x/)).toBeTruthy(); // origem da última atualização
    expect(screen.getByText(/15\.00%/)).toBeTruthy(); // alíquota da posição tributável
    expect(screen.getByText("Exposição geográfica")).toBeTruthy();
    expect(screen.getAllByText("Brasil").length).toBeGreaterThan(0);
    expect(screen.getByText("Análise de sobreposição (look-through)")).toBeTruthy();
    expect(screen.getByText(/FUND_A × FUND_B/)).toBeTruthy();
    expect(screen.getAllByText("50.00%").length).toBeGreaterThan(0); // sobreposição 5000 bps
    expect(screen.getAllByText(/gestora-a/).length).toBeGreaterThan(0);
    expect(screen.getByText(/2,42/)).toBeTruthy(); // ativos efetivos
  });

  it("look-through indisponível mostra o motivo e o estado vazio de composições", () => {
    const analytics = analyticsFixture() as any;
    analytics.lookThrough = {
      available: false,
      reason: "Nenhuma composição de fundo cadastrada (fundCompositions): cadastre manualmente ou importe um CSV.",
      asOf: "2026-12-22", partial: false, totalInvestmentsBrl: 100000, excludedWithoutQuote: 0,
      matchedBrl: 0, coveredBrl: 0, uncoveredBrl: 100000, unmatchedBrl: 100000, coverageBpsOfInvestments: 0,
      funds: [{ investmentId: "i1", name: "Fundo A", symbol: "VT", amountBrl: 100000, compositionFound: false, reason: "Nenhuma composição cadastrada para este símbolo.", compositionId: null, compositionAsOf: null, compositionSource: null, holdingsCount: 0, coveredBps: 0, uncoveredBps: null, coveredBrl: 0, uncoveredBrl: 100000 }],
      topHoldings: [], byCountry: [], byCurrency: [], bySector: [],
      overlapMatrix: { available: false, pairs: [], fundsCount: 0 },
      diversification: { available: false, reason: "Diversificação efetiva indisponível sem parcela coberta.", holdingsCount: 0, hhiBps: null, top1Bps: null, top3Bps: null, effectiveHoldings: null },
    };
    render(
      <InvestmentAnalytics
        state={stateFixture({ investmentAnalytics: analytics, fundCompositions: [] })}
        execute={vi.fn()}
      />,
    );
    expect(screen.getByText(/Nenhuma composição de fundo cadastrada/)).toBeTruthy();
    expect(screen.getByText("Nenhuma composição cadastrada.")).toBeTruthy();
  });

  it("estado sem analíticos também mostra composições vazias", () => {
    render(<InvestmentAnalytics state={{}} execute={vi.fn()} />);
    expect(screen.getByText("Analíticos indisponíveis para este perfil.")).toBeTruthy();
    expect(screen.getByText("Nenhuma composição cadastrada.")).toBeTruthy();
  });

  it("cadastra composição manual convertendo percentuais para bps", async () => {
    const parsed = parseFundHoldingsText(
      "AAA;Alfa;60;Estados Unidos;USD;Tecnologia\nBBB;Beta;40;Brasil;BRL;Bancos\n",
    );
    expect(parsed.errors).toEqual([]);
    expect(parsed.holdings.map((h) => h.weightBps)).toEqual([6000, 4000]);

    const execute = vi.fn().mockResolvedValue(undefined);
    render(<InvestmentAnalytics state={stateFixture()} execute={execute} />);
    fireEvent.change(screen.getByLabelText("Símbolo do fundo"), { target: { value: "wrld11" } });
    fireEvent.change(screen.getByLabelText("Data-base da composição"), { target: { value: "2024-06-01" } });
    fireEvent.change(screen.getByLabelText("Posições (uma por linha)"), {
      target: { value: "AAA;Alfa;60;Estados Unidos;USD;Tecnologia\nBBB;Beta;40;Brasil;BRL;Bancos" },
    });
    fireEvent.click(screen.getByText("Cadastrar composição"));
    expect(execute).toHaveBeenCalledWith(
      expect.objectContaining({
        type: "put",
        collection: "fundCompositions",
        item: expect.objectContaining({
          symbol: "WRLD11",
          asOf: "2024-06-01",
          holdings: expect.arrayContaining([
            expect.objectContaining({ ticker: "AAA", weightBps: 6000, country: "Estados Unidos" }),
            expect.objectContaining({ ticker: "BBB", weightBps: 4000 }),
          ]),
        }),
      }),
    );
    expect(await screen.findByText("Composição cadastrada.")).toBeTruthy();
  });

  it("apaga uma composição cadastrada", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    render(<InvestmentAnalytics state={stateFixture()} execute={execute} />);
    fireEvent.click(screen.getByLabelText("Apagar composição FUND_A em 2024-06-01"));
    expect(execute).toHaveBeenCalledWith({ type: "delete", collection: "fundCompositions", id: "c1" });
    expect(await screen.findByText("Composição excluída.")).toBeTruthy();
  });

  it("parseia e importa CSV de composições agrupado por símbolo+data", async () => {
    const parsed = parseFundCompositionCsv([
      ["symbol", "asOf", "source", "ticker", "name", "weightBps", "country", "currency", "sector"],
      ["VT", "2024-06-01", "gestora", "AAPL", "Apple", "5000", "Estados Unidos", "USD", "Tecnologia"],
      ["VT", "2024-06-01", "gestora", "MSFT", "Microsoft", "3000", "Estados Unidos", "USD", "Tecnologia"],
      ["AVUV", "01/06/2024", "", "X", "", "abc", "", "", ""],
    ]);
    expect(parsed.compositions).toHaveLength(1);
    expect(parsed.compositions[0].holdings.map((h) => h.ticker)).toEqual(["AAPL", "MSFT"]);
    expect(parsed.errors).toEqual([{ line: 4, message: expect.stringContaining("Peso inválido") }]);

    const execute = vi.fn().mockResolvedValue(undefined);
    render(<InvestmentAnalytics state={stateFixture()} execute={execute} />);
    const file = new File(
      ["symbol;asOf;source;ticker;name;weightBps;country;currency;sector\nVT;2024-06-01;gestora;AAPL;Apple;5000;Estados Unidos;USD;Tecnologia\nVT;2024-06-01;gestora;MSFT;Microsoft;5000;Estados Unidos;USD;Tecnologia\n"],
      "composicoes.csv",
      { type: "text/csv" },
    );
    fireEvent.change(screen.getByLabelText("Arquivo CSV de composições"), { target: { files: [file] } });
    expect(await screen.findByText(/1 composição\(ões\) válida/)).toBeTruthy();
    fireEvent.click(screen.getByText("Importar composições do CSV"));
    expect(await screen.findByText("Composições importadas do CSV.")).toBeTruthy();
    expect(execute).toHaveBeenCalledWith(
      expect.objectContaining({
        type: "import_fund_compositions",
        rows: [
          expect.objectContaining({
            symbol: "VT",
            asOf: "2024-06-01",
            holdings: expect.arrayContaining([
              expect.objectContaining({ ticker: "AAPL", weightBps: 5000 }),
            ]),
          }),
        ],
      }),
    );
  });

  it("validação de composição fica junto ao campo, sem executar", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    render(<InvestmentAnalytics state={stateFixture()} execute={execute} />);
    fireEvent.change(screen.getByLabelText("Símbolo do fundo"), {
      target: { value: "!!" },
    });
    fireEvent.change(screen.getByLabelText("Posições (uma por linha)"), {
      target: { value: "AAA;Alfa;60" },
    });
    fireEvent.click(screen.getByText("Cadastrar composição"));
    expect(
      await screen.findByText("Símbolo do fundo inválido (1 a 20 caracteres)."),
    ).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();

    fireEvent.change(screen.getByLabelText("Símbolo do fundo"), {
      target: { value: "VT" },
    });
    fireEvent.change(screen.getByLabelText("Posições (uma por linha)"), {
      target: { value: "AAA;Alfa;abc" },
    });
    fireEvent.click(screen.getByText("Cadastrar composição"));
    expect(await screen.findByText(/Peso inválido/)).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();
  });

  it("falha ao excluir composição oferece retry no Snackbar global", async () => {
    const execute = vi
      .fn()
      .mockRejectedValueOnce(new Error("Falha ao apagar a composição"))
      .mockResolvedValue(undefined);
    render(<InvestmentAnalytics state={stateFixture()} execute={execute} />);
    fireEvent.click(screen.getByLabelText("Apagar composição FUND_A em 2024-06-01"));
    expect(
      await screen.findByText("Falha ao apagar a composição"),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Tentar novamente" }));
    expect(execute).toHaveBeenCalledTimes(2);
    expect(await screen.findByText("Composição excluída.")).toBeTruthy();
  });

  it("lacunas permanentes de analíticos são Alert warning com role status", () => {
    render(<InvestmentAnalytics state={stateFixture()} execute={vi.fn()} />);
    const warnings = screen.getAllByRole("status");
    expect(
      warnings.some((el) =>
        el.textContent?.includes("Série IPCA não cadastrada"),
      ),
    ).toBe(true);
  });
});
