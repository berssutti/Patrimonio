// @vitest-environment jsdom
import React from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { SnackbarProvider } from "../../components/Snackbar";
const renderWithSnackbar = (ui: React.ReactElement) =>
  render(<SnackbarProvider>{ui}</SnackbarProvider>);
import AdvancedPlanning from "./AdvancedPlanning";

afterEach(cleanup);

const monteCarloResult = {
  parameters: {
    initialAmount: 2_000_000,
    monthlyContribution: 75_050,
    months: 180,
    annualReturnBps: 650,
    annualVolatilityBps: 1250,
    simulations: 2000,
    seed: 7,
    targetAmount: 100_000_000,
  },
  successBps: 7500,
  successCount: 1500,
  shortfallProbabilityBps: 2500,
  medianShortfall: 250_000,
  percentiles: {
    p5: 100_000,
    p10: 200_000,
    p25: 350_000,
    p50: 500_000,
    p75: 650_000,
    p90: 800_000,
    p95: 900_000,
  },
  meanFinal: 520_000,
  minFinal: 50_000,
  maxFinal: 1_200_000,
  yearly: [
    { year: 0, month: 0, p10: 2_000_000, p50: 2_000_000, p90: 2_000_000 },
    { year: 5, month: 60, p10: 300_000, p50: 450_000, p90: 600_000 },
    { year: 10, month: 120, p10: 200_000, p50: 500_000, p90: 800_000 },
  ],
  assumptions: ["Retornos mensais independentes com distribuição normal."],
  limitations: ["Não representa previsão de mercado."],
};

const retirementResult = {
  parameters: {
    currentAge: 35,
    retirementAge: 60,
    lifeExpectancy: 85,
    currentAmount: 5_000_000,
    monthlyContribution: 80_000,
    monthlyExpense: 400_000,
    otherIncome: 150_000,
    annualReturnBps: 450,
    retirementReturnBps: 350,
    annualInflationBps: 300,
  },
  monthsToRetirement: 300,
  monthsInRetirement: 300,
  monthlyWithdrawalToday: 250_000,
  targetToday: 60_000_000,
  targetNominal: 90_000_000,
  projectedToday: 40_000_000,
  projectedNominal: 60_000_000,
  gapToday: 20_000_000,
  surplusToday: 0,
  requiredMonthlyContribution: 150_000,
  fundedRatioBps: 6667,
  initialWithdrawalRateBps: 750,
  totalContributions: 24_000_000,
  lastsThroughLifeExpectancy: false,
  depletionMonths: 180,
  depletionAge: 75,
  yearly: [
    {
      age: 35,
      year: 0,
      phase: "accumulation",
      balanceReal: 5_000_000,
      balanceNominal: 5_000_000,
      depleted: false,
    },
    {
      age: 60,
      year: 25,
      phase: "accumulation",
      balanceReal: 40_000_000,
      balanceNominal: 60_000_000,
      depleted: false,
    },
    {
      age: 75,
      year: 40,
      phase: "retirement",
      balanceReal: 0,
      balanceNominal: 0,
      depleted: true,
    },
  ],
  assumptions: ["Aportes constantes em termos reais até a aposentadoria."],
  limitations: ["Não considera mudanças nos gastos ao longo da vida."],
};

const realEstateResult = {
  parameters: {
    propertyPrice: 60_000_000,
    downPayment: 12_000_000,
    financingMonths: 240,
    financingAnnualRateBps: 950,
    system: "sac",
    monthlyRent: 300_000,
    annualInflationBps: 400,
    annualInvestmentReturnBps: 700,
    annualAppreciationBps: 500,
    annualRentAdjustmentBps: 450,
    upfrontCostsBps: 300,
    ownershipAnnualCostsBps: 150,
    sellingCostsBps: 600,
    horizonMonths: 300,
  },
  financing: {
    system: "sac",
    financedAmount: 48_000_000,
    monthlyPaymentFirst: 456_789,
    monthlyPaymentLast: 123_456,
    totalPaid: 70_000_000,
    totalInterest: 22_000_000,
    totalAmortized: 48_000_000,
    upfrontCosts: 1_800_000,
    loanToValueBps: 8000,
  },
  buyNetWorthToday: 75_000_000,
  rentNetWorthToday: 55_000_000,
  differenceToday: 20_000_000,
  betterOption: "buy",
  breakevenMonth: 61,
  breakevenYear: 6,
  totalRentPaidToday: 8_000_000,
  totalOwnershipCostsToday: 5_000_000,
  totalUpfrontCosts: 1_800_000,
  yearly: [
    {
      month: 0,
      year: 0,
      buyNetWorth: 10_200_000,
      rentNetWorth: 13_800_000,
      difference: -3_600_000,
      propertyValue: 60_000_000,
      debtBalance: 48_000_000,
    },
    {
      month: 120,
      year: 10,
      buyNetWorth: 30_000_000,
      rentNetWorth: 25_000_000,
      difference: 5_000_000,
      propertyValue: 75_000_000,
      debtBalance: 24_000_000,
    },
    {
      month: 300,
      year: 25,
      buyNetWorth: 75_000_000,
      rentNetWorth: 55_000_000,
      difference: 20_000_000,
      propertyValue: 90_000_000,
      debtBalance: 0,
    },
  ],
  assumptions: ["Aluguel e imóvel reajustados pelas taxas informadas."],
  limitations: ["Não considera mudança de renda ou de cidade."],
};

function change(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}

describe("Planejamento avançado", () => {
  it("renderiza o cabeçalho e as três abas, com Monte Carlo selecionada", () => {
    const simulate = vi.fn().mockResolvedValue({});
    renderWithSnackbar(<AdvancedPlanning state={{}} simulate={simulate as any} />);

    expect(screen.getByText("Planejamento avançado")).toBeTruthy();
    const monteCarloTab = screen.getByRole("tab", { name: "Monte Carlo" });
    const retirementTab = screen.getByRole("tab", {
      name: "Aposentadoria",
    });
    const realEstateTab = screen.getByRole("tab", { name: "Imobiliário" });
    expect(monteCarloTab.getAttribute("aria-selected")).toBe("true");
    expect(retirementTab.getAttribute("aria-selected")).toBe("false");
    expect(screen.getByLabelText("Capital inicial (R$)")).toBeTruthy();

    fireEvent.click(retirementTab);
    expect(retirementTab.getAttribute("aria-selected")).toBe("true");
    expect(screen.getByLabelText("Idade atual (anos)")).toBeTruthy();

    fireEvent.click(realEstateTab);
    expect(realEstateTab.getAttribute("aria-selected")).toBe("true");
    expect(screen.getByLabelText("Preço do imóvel (R$)")).toBeTruthy();
  });

  it("Monte Carlo: envia parâmetros exatos (R$, % a.a., anos→meses) e exibe o resultado", async () => {
    const simulate = vi
      .fn()
      .mockResolvedValue({ monteCarlo: monteCarloResult });
    renderWithSnackbar(<AdvancedPlanning state={{}} simulate={simulate as any} />);

    change("Capital inicial (R$)", "20000.00");
    change("Aporte mensal (R$)", "750.50");
    change("Horizonte (anos)", "15");
    change("Meta final (R$)", "1000000.00");
    change("Retorno anual real (% ao ano)", "6.5");
    change("Volatilidade anual (% ao ano)", "12.5");
    change("Número de simulações", "2000");
    change("Semente (seed)", "7");
    fireEvent.click(
      screen.getByRole("button", { name: "Simular Monte Carlo" }),
    );

    expect((await screen.findAllByText(/75,0%/)).length).toBeGreaterThan(0);
    expect(simulate).toHaveBeenCalledTimes(1);
    expect(simulate).toHaveBeenCalledWith({
      type: "monte_carlo",
      parameters: {
        initialAmount: 2_000_000,
        monthlyContribution: 75_050,
        months: 180,
        annualReturnBps: 650,
        annualVolatilityBps: 1250,
        simulations: 2000,
        seed: 7,
        targetAmount: 100_000_000,
      },
    });
    // Percentis, extremos e premissas.
    expect((await screen.findAllByText(/5\.000,00/)).length).toBeGreaterThan(
      0,
    );
    expect(screen.getAllByText(/8\.000,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/5\.200,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/500,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/12\.000,00/).length).toBeGreaterThan(0);
    const row = screen
      .getAllByText("Ano 5 · mês 60")
      .find((el) => el.tagName === "TD")
      ?.closest("tr");
    expect(row?.textContent).toContain("3.000,00");
    expect(row?.textContent).toContain("4.500,00");
    expect(row?.textContent).toContain("6.000,00");
    expect(
      screen.getByText(/Retornos mensais independentes/),
    ).toBeTruthy();
    expect(screen.getByText(/Não representa previsão de mercado/)).toBeTruthy();
  });

  it("Monte Carlo sem meta: omite targetAmount e mostra 'Sem meta definida'", async () => {
    const simulate = vi.fn().mockResolvedValue({
      monteCarlo: {
        ...monteCarloResult,
        successBps: null,
        successCount: null,
        shortfallProbabilityBps: null,
        medianShortfall: null,
      },
    });
    renderWithSnackbar(<AdvancedPlanning state={{}} simulate={simulate as any} />);
    fireEvent.click(
      screen.getByRole("button", { name: "Simular Monte Carlo" }),
    );

    expect(await screen.findByText("Sem meta definida")).toBeTruthy();
    expect(simulate).toHaveBeenCalledTimes(1);
    expect(simulate.mock.calls[0][0].parameters).not.toHaveProperty(
      "targetAmount",
    );
  });

  it("Aposentadoria: envia parâmetros exatos e exibe meta, lacuna, aporte e duração", async () => {
    const simulate = vi
      .fn()
      .mockResolvedValue({ retirement: retirementResult });
    renderWithSnackbar(<AdvancedPlanning state={{}} simulate={simulate as any} />);
    fireEvent.click(screen.getByRole("tab", { name: "Aposentadoria" }));

    change("Idade atual (anos)", "35");
    change("Idade de aposentadoria (anos)", "60");
    change("Expectativa de vida (anos)", "85");
    change("Patrimônio atual (R$)", "50000.00");
    change("Aporte mensal (R$)", "800.00");
    change("Gasto mensal desejado na aposentadoria (R$)", "4000.00");
    change("Renda mensal na aposentadoria (R$)", "1500.00");
    change("Retorno real anual na acumulação (% ao ano)", "4.5");
    change("Retorno real anual na aposentadoria (% ao ano)", "3.5");
    change("Inflação anual (% ao ano)", "3");
    fireEvent.click(
      screen.getByRole("button", { name: "Simular aposentadoria" }),
    );

    expect(
      await screen.findAllByText(/Recursos acabam aos 75 anos/),
    ).toBeTruthy();
    expect(simulate).toHaveBeenCalledTimes(1);
    expect(simulate).toHaveBeenCalledWith({
      type: "retirement_plan",
      parameters: {
        currentAge: 35,
        retirementAge: 60,
        lifeExpectancy: 85,
        currentAmount: 5_000_000,
        monthlyContribution: 80_000,
        monthlyExpense: 400_000,
        otherIncome: 150_000,
        annualReturnBps: 450,
        retirementReturnBps: 350,
        annualInflationBps: 300,
      },
    });
    expect(screen.getAllByText(/600\.000,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/400\.000,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/200\.000,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/1\.500,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/66,7%/).length).toBeGreaterThan(0);
    const row = screen
      .getAllByText("60 anos")
      .find((el) => el.tagName === "TD")
      ?.closest("tr");
    expect(row?.textContent).toContain("Acumulação");
    expect(row?.textContent).toContain("400.000,00");
    expect(
      screen.getByText(/Aportes constantes em termos reais/),
    ).toBeTruthy();
    expect(screen.getByText(/mudanças nos gastos/)).toBeTruthy();
  });

  it("Imobiliário: envia parâmetros exatos e exibe financiamento, comparação e equilíbrio", async () => {
    const simulate = vi
      .fn()
      .mockResolvedValue({ realEstate: realEstateResult });
    renderWithSnackbar(<AdvancedPlanning state={{}} simulate={simulate as any} />);
    fireEvent.click(screen.getByRole("tab", { name: "Imobiliário" }));

    change("Preço do imóvel (R$)", "600000.00");
    change("Entrada (R$)", "120000.00");
    change("Prazo do financiamento (anos)", "20");
    change("Taxa de juros do financiamento (% ao ano)", "9.5");
    change("Sistema de amortização", "sac");
    change("Aluguel mensal atual (R$)", "3000.00");
    change("Inflação anual (% ao ano)", "4");
    change("Retorno anual do investimento alternativo (% ao ano)", "7");
    change("Valorização anual do imóvel (% ao ano)", "5");
    change("Reajuste anual do aluguel (% ao ano)", "4.5");
    change("Custos iniciais (% do preço do imóvel)", "3");
    change(
      "Custos anuais de propriedade (% do valor do imóvel)",
      "1.5",
    );
    change("Custos de venda (% do valor de venda)", "6");
    change("Horizonte da comparação (anos)", "25");
    fireEvent.click(
      screen.getByRole("button", { name: "Comparar comprar e alugar" }),
    );

    expect(await screen.findByText(/mês 61/)).toBeTruthy();
    expect(simulate).toHaveBeenCalledTimes(1);
    expect(simulate).toHaveBeenCalledWith({
      type: "real_estate_plan",
      parameters: {
        propertyPrice: 60_000_000,
        downPayment: 12_000_000,
        financingMonths: 240,
        financingAnnualRateBps: 950,
        system: "sac",
        monthlyRent: 300_000,
        annualInflationBps: 400,
        annualInvestmentReturnBps: 700,
        annualAppreciationBps: 500,
        annualRentAdjustmentBps: 450,
        upfrontCostsBps: 300,
        ownershipAnnualCostsBps: 150,
        sellingCostsBps: 600,
        horizonMonths: 300,
      },
    });
    // Financiamento e comparação.
    expect(screen.getAllByText(/4\.567,89/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/1\.234,56/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/700\.000,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/220\.000,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/80,0%/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/750\.000,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/550\.000,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/^Comprar$/).length).toBeGreaterThan(0);
    expect(screen.getByText(/ano 6/)).toBeTruthy();
    const row = screen
      .getAllByText("Ano 10 · mês 120")
      .find((el) => el.tagName === "TD")
      ?.closest("tr");
    expect(row?.textContent).toContain("300.000,00");
    expect(row?.textContent).toContain("250.000,00");
    expect(row?.textContent).toContain("750.000,00");
    expect(screen.getByText(/Aluguel e imóvel reajustados/)).toBeTruthy();
    expect(screen.getByText(/mudança de renda ou de cidade/)).toBeTruthy();
  });

  it("mostra o erro quando simulate rejeita", async () => {
    const simulate = vi
      .fn()
      .mockRejectedValue(
        new Error("Parâmetro de Monte Carlo inválido: months"),
      );
    renderWithSnackbar(<AdvancedPlanning state={{}} simulate={simulate as any} />);
    fireEvent.click(
      screen.getByRole("button", { name: "Simular Monte Carlo" }),
    );

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain(
      "Parâmetro de Monte Carlo inválido: months",
    );
    expect(simulate).toHaveBeenCalledTimes(1);
  });

  it("não chama simulate com campos inválidos (Monte Carlo)", async () => {
    const simulate = vi.fn().mockResolvedValue({});
    renderWithSnackbar(<AdvancedPlanning state={{}} simulate={simulate as any} />);
    change("Número de simulações", "50");
    fireEvent.click(
      screen.getByRole("button", { name: "Simular Monte Carlo" }),
    );

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("Número de simulações");
    expect(simulate).not.toHaveBeenCalled();
  });

  it("não chama simulate com idades incoerentes (Aposentadoria)", async () => {
    const simulate = vi.fn().mockResolvedValue({});
    renderWithSnackbar(<AdvancedPlanning state={{}} simulate={simulate as any} />);
    fireEvent.click(screen.getByRole("tab", { name: "Aposentadoria" }));
    change("Idade de aposentadoria (anos)", "30");
    fireEvent.click(
      screen.getByRole("button", { name: "Simular aposentadoria" }),
    );

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("Idade de aposentadoria");
    expect(simulate).not.toHaveBeenCalled();
  });

  it("não chama simulate com entrada maior que o preço (Imobiliário)", async () => {
    const simulate = vi.fn().mockResolvedValue({});
    renderWithSnackbar(<AdvancedPlanning state={{}} simulate={simulate as any} />);
    fireEvent.click(screen.getByRole("tab", { name: "Imobiliário" }));
    change("Entrada (R$)", "600000.00");
    fireEvent.click(
      screen.getByRole("button", { name: "Comparar comprar e alugar" }),
    );

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("Entrada (R$)");
    expect(simulate).not.toHaveBeenCalled();
  });
});
