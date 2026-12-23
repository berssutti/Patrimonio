// @vitest-environment jsdom
import React from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { SnackbarProvider } from "../../components/Snackbar";
const renderWithSnackbar = (ui: React.ReactElement) =>
  render(<SnackbarProvider>{ui}</SnackbarProvider>);
import ExtendedSimulators from "./ExtendedSimulators";

afterEach(cleanup);

function baseState(extra: Record<string, any> = {}): Record<string, any> {
  return {
    members: [
      { id: "m1", name: "Ana" },
      { id: "m2", name: "Beto" },
    ],
    summary: { cash: 500000, investments: 200000, netWorth: 700000 },
    monthlyHistory: [
      { month: "2026-01", income: 600000, expense: 400000 },
      { month: "2026-02", income: 600000, expense: 400000 },
    ],
    asOf: "2026-03-15",
    accounts: [
      {
        id: "loan1",
        name: "Financiamento imobiliário",
        type: "loan",
        outstandingBalance: 300000,
        loanPrincipal: 600000,
        loanAnnualRateBps: 1200,
        loanTermMonths: 24,
        paidInstallments: 12,
        totalInstallments: 24,
        loanSystem: "sac",
      },
    ],
    employmentProfiles: [
      {
        id: "ep1",
        memberId: "m1",
        employer: "Empresa X",
        role: "Analista",
        monthlySalary: 800000,
        weeklyHoursX10: 400,
        benefitsMonthly: 100000,
        pensionMatchBps: 1000,
        expectedAnnualRaiseBps: 0,
        visibility: "joint",
      },
    ],
    scenarios: [],
    ...extra,
  };
}

const debtResult = {
  debtSimulation: {
    parameters: {},
    baseline: {
      monthsToPayoff: 12,
      totalInterest: 200000,
      totalPaid: 500000,
      totalExtraPaid: 0,
      firstPayment: 27000,
      lastPayment: 26000,
    },
    scenario: {
      monthsToPayoff: 9,
      totalInterest: 110000,
      totalPaid: 410000,
      totalExtraPaid: 90000,
      firstPayment: 27000,
      lastPayment: 20000,
    },
    savings: { interestSaved: 90000, monthsSaved: 3, totalPaidDifference: 90000 },
    schedule: [
      { month: 1, payment: 77000, interest: 3000, principal: 74000, scheduledPrincipal: 25000, extraPrincipal: 49000, balanceAfter: 226000 },
    ],
    assumptions: ["Premissa de teste da dívida."],
    limitations: ["Limitação de teste da dívida."],
  },
};

function clickTab(name: RegExp) {
  fireEvent.click(screen.getByRole("tab", { name }));
}

describe("Simuladores específicos (Fase 5B)", () => {
  it("aba de dívida sugere o financiamento da carteira e roda simulate_debt", async () => {
    const simulate = vi.fn().mockResolvedValue(debtResult);
    renderWithSnackbar(<ExtendedSimulators state={baseState()} simulate={simulate as any} />);

    // Sugestão da conta loan: saldo devedor 300000, prazo restante 12, SAC.
    expect(
      (screen.getByLabelText("Saldo devedor (R$)") as HTMLInputElement).value,
    ).toBe("3.000,00");
    expect(
      (screen.getByLabelText("Prazo (meses)") as HTMLInputElement).value,
    ).toBe("12");

    fireEvent.change(screen.getByLabelText("Extra mensal (R$)"), {
      target: { value: "500" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Simular amortização" }));

    expect((await screen.findAllByText(/900,00/)).length).toBeGreaterThan(0);
    expect(simulate).toHaveBeenCalledWith({
      type: "simulate_debt",
      parameters: expect.objectContaining({
        accountId: "loan1",
        principal: 300000,
        months: 12,
        system: "sac",
        extraMonthly: 50000,
      }),
    });
    expect(screen.getByText(/Premissa de teste da dívida/)).toBeTruthy();
  });

  it("valida o saldo devedor antes de chamar o backend", async () => {
    const simulate = vi.fn().mockResolvedValue(debtResult);
    renderWithSnackbar(<ExtendedSimulators state={baseState()} simulate={simulate as any} />);
    fireEvent.change(screen.getByLabelText("Saldo devedor (R$)"), {
      target: { value: "0" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Simular amortização" }));
    expect(
      await screen.findByText(/Saldo devedor \(R\$\): informe um valor maior que zero/),
    ).toBeTruthy();
    expect(simulate).not.toHaveBeenCalled();
  });

  it("mostra o erro do backend na aba de dívida", async () => {
    const simulate = vi.fn().mockRejectedValue(new Error("Parâmetro de dívida inválido: principal"));
    renderWithSnackbar(<ExtendedSimulators state={baseState()} simulate={simulate as any} />);
    fireEvent.click(screen.getByRole("button", { name: "Simular amortização" }));
    expect(
      await screen.findByText(/Parâmetro de dívida inválido: principal/),
    ).toBeTruthy();
  });

  it("fluxo de caixa sugere renda/despesa do histórico e combina choques", async () => {
    const simulate = vi.fn().mockResolvedValue({
      cashFlowScenario: {
        parameters: {},
        basis: { monthlyIncomeSource: "derived_history", monthlyExpenseSource: "derived_history" },
        scenario: {
          finalReal: 123456,
          finalNominal: 150000,
          totalIncome: 7200000,
          totalExpense: 4800000,
          childOneTimeTotal: 100000,
          childMonthlyTotal: 600000,
          childEducationTotal: 0,
          minBalanceReal: 50000,
          negativeMonths: 0,
        },
        baseline: { finalReal: 200000, finalNominal: 210000 },
        difference: { finalReal: -76544, finalNominal: -60000 },
        yearly: [
          { month: 12, year: 1, balanceReal: 123456, baselineReal: 200000, differenceReal: -76544, balanceNominal: 150000 },
        ],
        assumptions: ["Premissa de teste do fluxo."],
        limitations: ["Limitação de teste do fluxo."],
      },
    });
    renderWithSnackbar(<ExtendedSimulators state={baseState()} simulate={simulate as any} />);
    clickTab(/Fluxo de caixa/);

    expect(
      (screen.getByLabelText("Renda mensal atual (R$)") as HTMLInputElement).value,
    ).toBe("6.000,00");
    expect(
      (screen.getByLabelText("Despesa mensal atual (R$)") as HTMLInputElement).value,
    ).toBe("4.000,00");
    expect(
      (screen.getByLabelText("Caixa inicial (R$)") as HTMLInputElement).value,
    ).toBe("5.000,00");

    fireEvent.click(screen.getByLabelText(/Simular perda temporária de renda/));
    fireEvent.change(screen.getByLabelText("Mês de início da perda"), {
      target: { value: "2" },
    });
    fireEvent.change(screen.getByLabelText("Duração da perda (meses)"), {
      target: { value: "3" },
    });
    fireEvent.change(screen.getByLabelText(/Reposição da renda durante a perda/), {
      target: { value: "25" },
    });

    fireEvent.click(screen.getByLabelText(/Incluir nascimento de um filho/));
    fireEvent.change(screen.getByLabelText("Custo mensal (R$)"), {
      target: { value: "1500" },
    });

    fireEvent.click(screen.getByLabelText(/Simular variação cambial única/));
    fireEvent.change(screen.getByLabelText("Câmbio — variação única (%)"), {
      target: { value: "10" },
    });

    fireEvent.click(screen.getByLabelText(/Simular choque de mercado/));
    fireEvent.change(screen.getByLabelText("Mercado — queda única (%)"), {
      target: { value: "20" },
    });

    fireEvent.click(screen.getByRole("button", { name: "Simular fluxo de caixa" }));

    expect((await screen.findAllByText(/1\.234,56/)).length).toBeGreaterThan(0);
    const call = simulate.mock.calls.at(-1)?.[0];
    expect(call.type).toBe("simulate_cash_flow");
    expect(call.parameters.incomeLoss).toEqual({
      startMonth: 2,
      durationMonths: 3,
      replacementBps: 2500,
    });
    expect(call.parameters.children[0].monthlyCost).toBe(150000);
    expect(call.parameters.fxShock.variationBps).toBe(1000);
    expect(call.parameters.marketShock.dropBps).toBe(2000);
    expect(screen.getByText(/Premissa de teste do fluxo/)).toBeTruthy();
  });

  it("carreira usa o vínculo visível como proposta atual", async () => {
    const simulate = vi.fn().mockResolvedValue({
      careerComparison: {
        parameters: {},
        current: {
          source: "employment_profile",
          hourlySalaryCents: 4615,
          hourlyTotalCompCents: 5654,
          annualCashCents: 10800000,
          annualTotalCompCents: 11760000,
          monthlyPensionMatchYear1: 80000,
          wealthImpactCents: 117600000,
          wealthImpactNominalCents: 172000000,
        },
        alternative: {
          source: "parameters",
          hourlySalaryCents: 5192,
          hourlyTotalCompCents: 6000,
          annualCashCents: 11400000,
          annualTotalCompCents: 12480000,
          monthlyPensionMatchYear1: 90000,
          wealthImpactCents: 124800000,
          wealthImpactNominalCents: 182000000,
        },
        comparison: {
          betterOption: "alternative",
          wealthImpactDifferenceCents: 7200000,
          wealthImpactDifferenceNominalCents: 10000000,
          annualCashDifferenceCents: 600000,
          annualTotalCompDifferenceCents: 720000,
          hourlySalaryDifferenceCents: 577,
          hourlyTotalCompDifferenceCents: 346,
        },
        goalImpact: { available: false, reason: "Sem objetivos visíveis no teste." },
        assumptions: ["Premissa de teste de carreira."],
        limitations: ["Limitação de teste de carreira."],
      },
    });
    renderWithSnackbar(<ExtendedSimulators state={baseState()} simulate={simulate as any} />);
    clickTab(/Carreira/);

    expect(
      (screen.getByLabelText("Atual — Salário mensal bruto (R$)") as HTMLInputElement).value,
    ).toBe("8.000,00");
    fireEvent.change(screen.getByLabelText("Alternativa — Salário mensal bruto (R$)"), {
      target: { value: "9000" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Comparar propostas" }));

    expect((await screen.findAllByText(/72\.000,00/)).length).toBeGreaterThan(0);
    const call = simulate.mock.calls.at(-1)?.[0];
    expect(call.type).toBe("simulate_career");
    expect(call.parameters.current.employmentProfileId).toBe("ep1");
    expect(call.parameters.alternative.monthlySalary).toBe(900000);
    expect(screen.getByText(/Sem objetivos visíveis no teste/)).toBeTruthy();
  });

  it("sem o módulo Família, carreira avisa o fallback e roda manual", async () => {
    const simulate = vi.fn().mockResolvedValue({
      careerComparison: {
        parameters: {},
        current: { source: "derived_transactions", hourlySalaryCents: 1, hourlyTotalCompCents: 1, annualCashCents: 1, annualTotalCompCents: 1, monthlyPensionMatchYear1: 0, wealthImpactCents: 1, wealthImpactNominalCents: 1 },
        alternative: { source: "parameters", hourlySalaryCents: 2, hourlyTotalCompCents: 2, annualCashCents: 2, annualTotalCompCents: 2, monthlyPensionMatchYear1: 0, wealthImpactCents: 2, wealthImpactNominalCents: 2 },
        comparison: { betterOption: "alternative", wealthImpactDifferenceCents: 100, wealthImpactDifferenceNominalCents: 100, annualCashDifferenceCents: 100, annualTotalCompDifferenceCents: 100, hourlySalaryDifferenceCents: 1, hourlyTotalCompDifferenceCents: 1 },
        goalImpact: { available: false, reason: "Sem objetivos." },
        assumptions: [],
        limitations: [],
      },
    });
    const state = baseState({
      privacy: { modules: { family: false, simulations: true } },
    });
    renderWithSnackbar(<ExtendedSimulators state={state} simulate={simulate as any} />);
    clickTab(/Carreira/);
    expect(screen.getByText(/módulo Família está desligado/)).toBeTruthy();

    fireEvent.change(screen.getByLabelText("Atual — Salário mensal bruto (R$)"), {
      target: { value: "7000" },
    });
    fireEvent.change(screen.getByLabelText("Alternativa — Salário mensal bruto (R$)"), {
      target: { value: "8000" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Comparar propostas" }));
    await waitFor(() => expect(simulate).toHaveBeenCalled());
    const call = simulate.mock.calls.at(-1)?.[0];
    expect(call.parameters.employmentProfileId).toBeUndefined();
    expect(call.parameters.current.monthlySalary).toBe(700000);
  });

  it("Monte Carlo estendido com desemprego compara com a mesma semente sem ele", async () => {
    const simulate = vi.fn(async (action: any) => {
      const withUnemployment = Boolean(action.parameters.unemployment);
      return {
        monteCarloExtended: {
          parameters: action.parameters,
          unemployment: withUnemployment
            ? { ...action.parameters.unemployment, episodes: 3, unemployedMonths: 14 }
            : null,
          successBps: withUnemployment ? 8000 : 9000,
          successCount: withUnemployment ? 800 : 900,
          shortfallProbabilityBps: withUnemployment ? 2000 : 1000,
          medianShortfall: 0,
          percentiles: { p5: 100000, p10: 150000, p25: 200000, p50: withUnemployment ? 300000 : 350000, p75: 400000, p90: 500000, p95: 600000 },
          meanFinal: 320000,
          minFinal: 0,
          maxFinal: 900000,
          yearly: [{ year: 1, month: 12, p10: 150000, p50: 300000, p90: 450000 }],
          assumptions: ["Premissa de teste do MC."],
          limitations: [],
        },
      };
    });
    renderWithSnackbar(<ExtendedSimulators state={baseState()} simulate={simulate as any} />);
    clickTab(/Monte Carlo estendido/);

    // Sugestão do capital inicial a partir dos investimentos atuais.
    expect(
      (screen.getByLabelText("Capital inicial (R$)") as HTMLInputElement).value,
    ).toBe("2.000,00");

    fireEvent.click(screen.getByLabelText(/Considerar desemprego na acumulação/));
    fireEvent.change(screen.getByLabelText("Probabilidade mensal de perda (%)"), {
      target: { value: "1" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "Simular Monte Carlo estendido" }),
    );

    expect(
      await screen.findByText(/Com desemprego × sem desemprego/),
    ).toBeTruthy();
    expect(simulate).toHaveBeenCalledTimes(2);
    expect(simulate.mock.calls[0][0].parameters.unemployment).toEqual({
      probabilityBpsPerMonth: 100,
      maxDurationMonths: 6,
      replacementBps: 0,
    });
    expect(simulate.mock.calls[1][0].parameters.unemployment).toBeUndefined();
    expect(screen.getAllByText(/80,0%/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/90,0%/).length).toBeGreaterThan(0);
  });

  it("Monte Carlo de aposentadoria exibe a probabilidade de durar", async () => {
    const simulate = vi.fn().mockResolvedValue({
      retirementMonteCarlo: {
        parameters: {},
        unemployment: null,
        lastsBps: 7500,
        depletedBps: 2500,
        lastsCount: 750,
        depletedCount: 250,
        percentiles: { p5: 0, p10: 0, p25: 100000, p50: 4200000, p75: 6000000, p90: 8000000, p95: 9000000 },
        percentilesNominal: { p50: 9000000 },
        meanFinal: 4000000,
        minFinal: 0,
        maxFinal: 12000000,
        depletionAgePercentiles: { p10: 72, p50: 78, p90: 84 },
        medianDepletionAge: 78,
        assumptions: ["Premissa de teste da aposentadoria MC."],
        limitations: [],
      },
    });
    renderWithSnackbar(<ExtendedSimulators state={baseState()} simulate={simulate as any} />);
    clickTab(/Aposentadoria \(Monte Carlo\)/);

    expect(
      (screen.getByLabelText("Patrimônio atual (R$)") as HTMLInputElement).value,
    ).toBe("2.000,00");

    fireEvent.click(
      screen.getByRole("button", { name: "Simular aposentadoria (Monte Carlo)" }),
    );
    expect((await screen.findAllByText(/75,0%/)).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/78 anos/).length).toBeGreaterThan(0);
    expect(simulate.mock.calls.at(-1)?.[0].type).toBe("simulate_retirement_mc");
  });

  it("salva, carrega e exclui um cenário persistido", async () => {
    const simulate = vi.fn().mockResolvedValue(debtResult);
    const execute = vi.fn().mockResolvedValue({});
    const { rerender } = renderWithSnackbar(
      <ExtendedSimulators
        state={baseState()}
        simulate={simulate as any}
        execute={execute as any}
      />,
    );

    fireEvent.change(screen.getByLabelText("Extra mensal (R$)"), {
      target: { value: "500" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Simular amortização" }));
    await screen.findByLabelText("Nome do cenário");

    fireEvent.change(screen.getByLabelText("Nome do cenário"), {
      target: { value: "Dívida acelerada" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Salvar cenário" }));

    await waitFor(() => expect(execute).toHaveBeenCalled());
    const saveCall = execute.mock.calls.find(
      (call: any[]) => call[0].collection === "scenarios",
    )?.[0];
    expect(saveCall).toMatchObject({
      type: "put",
      collection: "scenarios",
      item: {
        name: "Dívida acelerada",
        type: "debt",
        memberId: "m1",
        visibility: "joint",
        parameters: expect.objectContaining({ principal: 300000, extraMonthly: 50000 }),
        summary: expect.objectContaining({ interestSaved: 90000, monthsSaved: 3 }),
      },
    });
    expect(
      await screen.findByText(/Cenário salvo\. Ele aparece na aba/),
    ).toBeTruthy();

    // Recarrega com o cenário no snapshot: carregar restaura e reexecuta.
    const savedItem = saveCall.item;
    simulate.mockClear();
    rerender(
      <SnackbarProvider>
        <ExtendedSimulators
          state={baseState({
            scenarios: [
              {
                id: "sc1",
                ...savedItem,
                createdAt: "2026-03-15T00:00:00Z",
              },
            ],
          })}
          simulate={simulate as any}
          execute={execute as any}
        />
      </SnackbarProvider>,
    );
    clickTab(/Cenários salvos/);
    expect(screen.getByText("Dívida acelerada")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /Carregar cenário Dívida acelerada/ }));

    expect(
      await screen.findByText(/Cenário carregado: Dívida acelerada/),
    ).toBeTruthy();
    await waitFor(() => expect(simulate).toHaveBeenCalled());
    expect(simulate.mock.calls.at(-1)?.[0]).toMatchObject({
      type: "simulate_debt",
      parameters: expect.objectContaining({ principal: 300000, extraMonthly: 50000 }),
    });
    // Draft restaurado na aba de dívida.
    expect(
      (screen.getByLabelText("Extra mensal (R$)") as HTMLInputElement).value,
    ).toBe("500,00");

    // Excluir com confirmação chama delete na coleção.
    clickTab(/Cenários salvos/);
    fireEvent.click(screen.getByRole("button", { name: /Excluir cenário Dívida acelerada/ }));
    fireEvent.click(
      await screen.findByRole("button", { name: "Confirmar exclusão" }),
    );
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith({
        type: "delete",
        collection: "scenarios",
        id: "sc1",
      }),
    );
    // O sucesso do salvamento pode estar visível na fila; o de exclusão o
    // substitui na sequência (timeout maior que a duração padrão de 4s).
    expect(
      await screen.findByText("Cenário excluído.", undefined, {
        timeout: 8000,
      }),
    ).toBeTruthy();
  });

  it("gerencia vínculos empregatícios (criar e editar)", async () => {
    const execute = vi.fn().mockResolvedValue({});
    const simulate = vi.fn().mockResolvedValue({});
    renderWithSnackbar(
      <ExtendedSimulators
        state={baseState()}
        simulate={simulate as any}
        execute={execute as any}
      />,
    );
    clickTab(/Vínculos empregatícios/);
    expect(screen.getByText("Empresa X")).toBeTruthy();

    fireEvent.change(screen.getByLabelText("Empregador"), {
      target: { value: "Nova Empresa" },
    });
    fireEvent.change(screen.getByLabelText("Salário mensal bruto (R$)"), {
      target: { value: "5000" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Adicionar vínculo" }));
    await waitFor(() => expect(execute).toHaveBeenCalled());
    expect(execute.mock.calls.at(-1)?.[0]).toMatchObject({
      type: "put",
      collection: "employmentProfiles",
      item: {
        memberId: "m1",
        employer: "Nova Empresa",
        monthlySalary: 500000,
        weeklyHoursX10: 400,
      },
    });
    expect(
      await screen.findByText("Vínculo empregatício salvo."),
    ).toBeTruthy();

    // Editar o vínculo existente reaproveita o formulário com o id.
    fireEvent.click(screen.getByRole("button", { name: /Editar vínculo Empresa X/ }));
    expect(
      (screen.getByLabelText("Empregador") as HTMLInputElement).value,
    ).toBe("Empresa X");
    fireEvent.change(screen.getByLabelText("Empregador"), {
      target: { value: "Empresa X Editada" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Salvar alterações" }));
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith(
        expect.objectContaining({
          type: "put",
          collection: "employmentProfiles",
          item: expect.objectContaining({ id: "ep1", employer: "Empresa X Editada" }),
        }),
      ),
    );
    expect(
      await screen.findByText("Vínculo empregatício atualizado."),
    ).toBeTruthy();
  });

  it("valida o formulário de vínculo sem titular empregador", async () => {
    const execute = vi.fn().mockResolvedValue({});
    renderWithSnackbar(
      <ExtendedSimulators
        state={baseState()}
        simulate={vi.fn().mockResolvedValue({}) as any}
        execute={execute as any}
      />,
    );
    clickTab(/Vínculos empregatícios/);
    fireEvent.change(screen.getByLabelText("Empregador"), {
      target: { value: "   " },
    });
    fireEvent.change(screen.getByLabelText("Salário mensal bruto (R$)"), {
      target: { value: "5000" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Adicionar vínculo" }));
    expect(
      await screen.findByText(/Empregador: informe o nome do empregador/),
    ).toBeTruthy();
    expect(
      screen.getByText(/Empregador: informe o nome do empregador/)
        .closest('[role="alert"]'),
    ).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();
  });
});
