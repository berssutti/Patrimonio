// @vitest-environment jsdom
import React from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

vi.mock("../../api", () => ({
  call: vi.fn(async () => undefined),
}));

import { EducationPlansSection, SuccessionPlansSection } from "./FamilyPlanning";
import { SnackbarProvider } from "../../components/Snackbar";

function renderSuccession(props: React.ComponentProps<typeof SuccessionPlansSection>) {
  return render(
    <SnackbarProvider>
      <SuccessionPlansSection {...props} />
    </SnackbarProvider>,
  );
}

function renderEducation(props: React.ComponentProps<typeof EducationPlansSection>) {
  return render(
    <SnackbarProvider>
      <EducationPlansSection {...props} />
    </SnackbarProvider>,
  );
}

afterEach(cleanup);

function makeState(overrides: Record<string, any> = {}): Record<string, any> {
  return {
    asOf: "2026-12-22",
    privacy: {
      legacy: false,
      restricted: true,
      userId: "u1",
      name: "Ana",
      role: "owner",
      memberId: "m1",
      readOnly: false,
      modules: {
        overview: true,
        accounts: true,
        transactions: true,
        cards: true,
        budgets: true,
        investments: true,
        portfolio: true,
        goals: true,
        simulations: true,
        reports: true,
        imports: true,
        openFinance: true,
        ai: true,
        family: true,
        sync: true,
      },
      permissions: {
        manageUsers: true,
        viewAggregates: true,
        exportData: true,
        manageIntegrations: true,
        readOnly: false,
      },
      hidden: {},
      aggregate: null,
    },
    members: [
      { id: "m1", name: "Ana", relationship: "cônjuge", isDependent: false, guardianIds: [] },
      { id: "m2", name: "Bruno", relationship: "cônjuge", isDependent: false, guardianIds: [] },
      { id: "m3", name: "Clara", relationship: "filha", birthDate: "2015-05-20", isDependent: true, guardianIds: ["m1"] },
    ],
    accounts: [{ id: "a1", name: "Conta", currency: "BRL" }],
    investments: [{ id: "inv1", name: "Tesouro Selic", symbol: "T1" }],
    assets: [{ id: "house1", kind: "asset", name: "Casa" }],
    goals: [{ id: "g1", name: "Escola", target: 1200000, current: 0, visibility: "joint" }],
    successionPlans: [
      {
        id: "sp1",
        name: "Plano da família",
        memberId: "m1",
        visibility: "joint",
        distributions: [
          { assetKind: "investment", assetId: "inv1", beneficiaryMemberId: "m2", percentBps: 6000 },
        ],
        insurances: [
          {
            name: "Seguro de vida",
            kind: "life",
            beneficiaryMemberId: "m1",
            percentBps: 5000,
            coverageCents: 10000000,
            monthlyPremiumCents: 10000,
          },
        ],
      },
    ],
    successionSummary: {
      disclaimer: "Plano sucessório básico apenas para organização familiar: não é orientação jurídica, testamento nem substituto da orientação de profissional habilitado.",
      plans: [
        {
          planId: "sp1",
          name: "Plano da família",
          memberId: "m1",
          distributions: [
            {
              assetKind: "investment",
              assetId: "inv1",
              assetName: "Tesouro Selic",
              beneficiaryMemberId: "m2",
              beneficiaryName: "Bruno",
              percentBps: 6000,
              valueBrl: 1000000,
              estimatedValueCents: 600000,
            },
          ],
          byAsset: [
            {
              assetKind: "investment",
              assetId: "inv1",
              assetName: "Tesouro Selic",
              valueBrl: 1000000,
              assignedPercentBps: 6000,
              remainingPercentBps: 4000,
              estimatedAssignedCents: 600000,
              unvaluedDistributions: 0,
            },
          ],
          byBeneficiary: [
            {
              memberId: "m2",
              name: "Bruno",
              distributions: 1,
              estimatedValueCents: 600000,
              unvaluedDistributions: 0,
            },
          ],
          insurances: [
            {
              name: "Seguro de vida",
              kind: "life",
              beneficiaryMemberId: "m1",
              beneficiaryName: "Ana",
              percentBps: 5000,
              coverageCents: 10000000,
              monthlyPremiumCents: 10000,
              expectedCoverageCents: 5000000,
            },
          ],
        },
      ],
      totals: {
        plans: 1,
        estimatedAssetsCents: 600000,
        unvaluedDistributions: 0,
        totalCoverageCents: 10000000,
        totalExpectedCoverageCents: 5000000,
        totalMonthlyPremiumCents: 10000,
      },
    },
    educationPlans: [
      {
        id: "ed1",
        memberId: "m3",
        institution: "Escola Exemplo",
        startDate: "2030-01-01",
        endDate: "2031-12-31",
        monthlyCostCents: 100000,
        annualAdjustmentBps: 1000,
        expectedAnnualReturnBps: 0,
        goalId: "g1",
        visibility: "joint",
        projection: {
          months: 24,
          totalTodayCents: 2520000,
          firstMonthlyCostCents: 100000,
          lastMonthlyCostCents: 110000,
          requiredMonthlyCents: 105000,
          expectedAnnualReturnBps: 0,
          annualAdjustmentBps: 1000,
          goalImpact: {
            goalId: "g1",
            goalName: "Escola",
            goalVisible: true,
            plannedMonthlyCents: 50000,
            requiredMonthlyCents: 105000,
            gapMonthlyCents: 55000,
            goalCurrentBrl: 0,
            goalTargetBrl: 1200000,
            goalBasisPoints: 0,
          },
          budgetImpact: {
            avgMonthlyExpenseCents: 500000,
            firstMonthlyCostPercentBps: 2000,
            requiredMonthlyPercentBps: 2100,
          },
        },
      },
    ],
    educationSummary: {
      plans: [
        {
          planId: "ed1",
          memberId: "m3",
          goalId: "g1",
          months: 24,
          totalTodayCents: 2520000,
          firstMonthlyCostCents: 100000,
          requiredMonthlyCents: 105000,
        },
      ],
      totals: {
        plans: 1,
        totalTodayCents: 2520000,
        requiredMonthlyCents: 105000,
        firstMonthlyCostsCents: 100000,
      },
      assumptions: ["Custo mensal em reais de hoje no mês inicial; o reajuste anual incide a cada 12 meses."],
      limitations: ["Projeção educacional determinística: não prevê reajustes reais de mensalidades."],
    },
    ...overrides,
  };
}

describe("SuccessionPlansSection (7.2)", () => {
  it("mostra o aviso jurídico, a lista e o resumo consolidado do snapshot", () => {
    renderSuccession({ state: makeState(), execute: vi.fn(async () => ({})) });
    expect(screen.getByText(/não é orientação jurídica/)).toBeTruthy();
    expect(screen.getAllByText("Plano da família").length).toBeGreaterThan(0);
    expect(screen.getByText(/Bruno: 60% de Tesouro Selic/)).toBeTruthy();
    expect(screen.getByText(/Resumo consolidado/)).toBeTruthy();
    expect(screen.getByText(/40% não distribuído/)).toBeTruthy();
    expect(screen.getAllByText(/R\$ 6\.000,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/R\$ 50\.000,00/).length).toBeGreaterThan(0);
  });

  it("cria plano com distribuição e seguro via execute em successionPlans", async () => {
    const execute = vi.fn(async () => ({}));
    renderSuccession({ state: makeState({ successionPlans: [], successionSummary: undefined }), execute });

    fireEvent.click(screen.getByRole("button", { name: "Novo plano sucessório" }));
    fireEvent.change(screen.getByLabelText("Nome do plano sucessório"), {
      target: { value: "Plano novo" },
    });
    fireEvent.change(screen.getByLabelText("Ativo da distribuição 1"), {
      target: { value: "inv1" },
    });
    fireEvent.change(screen.getByLabelText("Beneficiário da distribuição 1"), {
      target: { value: "m2" },
    });
    fireEvent.change(screen.getByLabelText("Percentual da distribuição 1 (%)"), {
      target: { value: "60" },
    });
    fireEvent.change(screen.getByLabelText("Nome do seguro/previdência 1"), {
      target: { value: "Vida família" },
    });
    fireEvent.change(screen.getByLabelText("Beneficiário do seguro/previdência 1"), {
      target: { value: "m1" },
    });
    fireEvent.change(screen.getByLabelText("Cobertura do seguro/previdência 1 (R$, opcional)"), {
      target: { value: "100000,00" },
    });
    fireEvent.change(screen.getByLabelText("Prêmio mensal 1 (R$, opcional)"), {
      target: { value: "100,00" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Criar plano sucessório" }));

    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "successionPlans",
      item: expect.objectContaining({
        name: "Plano novo",
        distributions: [
          { assetKind: "investment", assetId: "inv1", beneficiaryMemberId: "m2", percentBps: 6000 },
        ],
        insurances: [
          expect.objectContaining({
            name: "Vida família",
            beneficiaryMemberId: "m1",
            coverageCents: 10000000,
            monthlyPremiumCents: 10000,
          }),
        ],
      }),
    });
    expect(await screen.findByText("Plano sucessório criado.")).toBeTruthy();
  });

  it("bloqueia soma por ativo acima de 100% antes de chamar o backend", async () => {
    const execute = vi.fn(async () => ({}));
    renderSuccession({ state: makeState({ successionPlans: [], successionSummary: undefined }), execute });
    fireEvent.click(screen.getByRole("button", { name: "Novo plano sucessório" }));
    fireEvent.change(screen.getByLabelText("Nome do plano sucessório"), {
      target: { value: "Plano soma" },
    });
    fireEvent.change(screen.getByLabelText("Ativo da distribuição 1"), { target: { value: "inv1" } });
    fireEvent.change(screen.getByLabelText("Beneficiário da distribuição 1"), { target: { value: "m2" } });
    fireEvent.change(screen.getByLabelText("Percentual da distribuição 1 (%)"), { target: { value: "60" } });
    fireEvent.click(screen.getByRole("button", { name: "Adicionar distribuição" }));
    fireEvent.change(screen.getByLabelText("Ativo da distribuição 2"), { target: { value: "inv1" } });
    fireEvent.change(screen.getByLabelText("Beneficiário da distribuição 2"), { target: { value: "m3" } });
    fireEvent.change(screen.getByLabelText("Percentual da distribuição 2 (%)"), { target: { value: "50" } });
    fireEvent.click(screen.getByRole("button", { name: "Criar plano sucessório" }));

    expect(await screen.findByText(/soma dos percentuais deste ativo excede 100%/)).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();
  });

  it("exclui plano somente após confirmar", async () => {
    const execute = vi.fn(async () => ({}));
    renderSuccession({ state: makeState(), execute });
    fireEvent.click(screen.getByRole("button", { name: "Excluir plano sucessório Plano da família" }));
    expect(await screen.findByRole("button", { name: "Confirmar exclusão" })).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Confirmar exclusão" }));
    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "delete",
      collection: "successionPlans",
      id: "sp1",
    });
  });

  it("sem o módulo family, mostra indisponibilidade e nenhum formulário", () => {
    const state = makeState();
    state.privacy.modules.family = false;
    renderSuccession({ state, execute: vi.fn(async () => ({})) });
    expect(screen.getByText(/módulo Família está desligado/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Novo plano sucessório" })).toBeNull();
  });
});

describe("EducationPlansSection (7.3)", () => {
  it("mostra projeção do snapshot e impacto no objetivo", () => {
    renderEducation({ state: makeState(), execute: vi.fn(async () => ({})) });
    expect(screen.getByText("Escola Exemplo")).toBeTruthy();
    expect(screen.getAllByText(/R\$ 1\.000,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/R\$ 25\.200,00/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/R\$ 1\.050,00/).length).toBeGreaterThan(0);
    expect(screen.getByText(/faltam R\$ 550,00\/mês/)).toBeTruthy();
    expect(screen.getByText(/Custo mensal em reais de hoje/)).toBeTruthy();
  });

  it("cria plano de educação via execute em educationPlans", async () => {
    const execute = vi.fn(async () => ({}));
    renderEducation({ state: makeState({ educationPlans: [], educationSummary: undefined }), execute });

    fireEvent.click(screen.getByRole("button", { name: "Novo plano de educação" }));
    fireEvent.change(screen.getByLabelText("Filho/integrante"), { target: { value: "m3" } });
    fireEvent.change(screen.getByLabelText("Instituição (opcional)"), { target: { value: "Escola Nova" } });
    fireEvent.change(screen.getByLabelText("Início do plano de educação"), { target: { value: "2030-01-01" } });
    fireEvent.change(screen.getByLabelText("Fim do plano de educação"), { target: { value: "2031-12-31" } });
    fireEvent.change(screen.getByLabelText("Custo mensal (R$, em reais de hoje)"), { target: { value: "1000,00" } });
    fireEvent.change(screen.getByLabelText("Reajuste anual (% ao ano)"), { target: { value: "10" } });
    fireEvent.change(screen.getByLabelText("Objetivo vinculado (opcional)"), { target: { value: "g1" } });
    fireEvent.click(screen.getByRole("button", { name: "Criar plano de educação" }));

    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "educationPlans",
      item: expect.objectContaining({
        memberId: "m3",
        institution: "Escola Nova",
        startDate: "2030-01-01",
        endDate: "2031-12-31",
        monthlyCostCents: 100000,
        annualAdjustmentBps: 1000,
        expectedAnnualReturnBps: 0,
        goalId: "g1",
      }),
    });
    expect(await screen.findByText("Plano de educação criado.")).toBeTruthy();
  });

  it("bloqueia fim anterior ao início antes do backend", async () => {
    const execute = vi.fn(async () => ({}));
    renderEducation({ state: makeState({ educationPlans: [], educationSummary: undefined }), execute });
    fireEvent.click(screen.getByRole("button", { name: "Novo plano de educação" }));
    fireEvent.change(screen.getByLabelText("Início do plano de educação"), { target: { value: "2031-01-01" } });
    fireEvent.change(screen.getByLabelText("Fim do plano de educação"), { target: { value: "2030-01-01" } });
    fireEvent.change(screen.getByLabelText("Custo mensal (R$, em reais de hoje)"), { target: { value: "100,00" } });
    fireEvent.click(screen.getByRole("button", { name: "Criar plano de educação" }));
    expect(await screen.findByText(/fim não pode ser anterior ao início/)).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();
  });

  it("sem o módulo family, mostra indisponibilidade", () => {
    const state = makeState();
    state.privacy.modules.family = false;
    renderEducation({ state, execute: vi.fn(async () => ({})) });
    expect(screen.getByText(/módulo Família está desligado/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Novo plano de educação" })).toBeNull();
  });
});
