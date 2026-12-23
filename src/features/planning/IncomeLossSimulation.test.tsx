// @vitest-environment jsdom
import React from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { SnackbarProvider } from "../../components/Snackbar";
const renderWithSnackbar = (ui: React.ReactElement) =>
  render(<SnackbarProvider>{ui}</SnackbarProvider>);

vi.mock("../../api", () => ({
  call: vi.fn(async () => undefined),
}));

import IncomeLossSimulation from "./IncomeLossSimulation";
import ExtendedSimulators from "./ExtendedSimulators";
import FamilyPage from "../family/Family";

afterEach(cleanup);

const modules = {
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
};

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
      modules: { ...modules },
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
    users: [{ id: "u1", name: "Ana", role: "owner", memberId: "m1", active: true, hasPin: false }],
    members: [
      { id: "m1", name: "Ana" },
      { id: "m2", name: "Bruno" },
    ],
    employmentProfiles: [
      {
        id: "ep1",
        memberId: "m1",
        employer: "Empresa",
        monthlySalary: 600000,
        weeklyHoursX10: 400,
        benefitsMonthly: 0,
        visibility: "joint",
      },
    ],
    accounts: [{ id: "a1", name: "Conta", currency: "BRL" }],
    transactions: [],
    goals: [],
    goalContributions: [],
    goalContributionSummary: {},
    expenseSplit: null,
    monthlyHistory: [],
    summary: { cash: 1200000, investments: 0, netWorth: 1200000 },
    portfolio: { rows: [] },
    ...overrides,
  };
}

const incomeLossResult = {
  parameters: { memberId: "m1", durationMonths: 6, replacementBps: 0 },
  basis: {
    memberIncomeSource: "employment_profile",
    householdIncomeSource: "derived_history",
    householdExpenseSource: "derived_history",
    emergencyReserveSource: "liquid_funds",
  },
  loss: {
    monthlyIncome: 600000,
    monthlyIncomeDuringLoss: 0,
    monthlyLostIncome: 600000,
    householdIncomeDuringLoss: 300000,
    monthlyExpenseDuringLoss: 500000,
    monthlyShortfall: 200000,
    monthlySurplus: -200000,
    totalLostIncome: 3600000,
    totalShortfall: 1200000,
    durationMonths: 6,
    startMonth: 1,
  },
  reserve: {
    availableCents: 1200000,
    source: "liquid_funds",
    coveredMonths: 6,
    coversDuration: true,
    remainingAfterDurationCents: 0,
    uncoveredAfterReserveCents: 0,
  },
  goals: [
    {
      goalId: "g1",
      name: "Reserva",
      plannedMonthlyCents: 100000,
      currentBrl: 0,
      targetBrl: 1200000,
      monthsRemaining: 12,
      baselineProjectedCents: 1200000,
      scenarioProjectedCents: 600000,
      projectedGapCents: 600000,
      delayMonths: 6,
      requiredMonthlyAfterLossCents: 100000,
      affected: true,
    },
  ],
  assumptions: ["A renda dos demais integrantes permanece constante durante a perda."],
  limitations: ["Modelo educacional determinístico sobre a visão redigida do perfil."],
};

describe("IncomeLossSimulation (7.4)", () => {
  it("sugere o vínculo visível, envia a simulação e mostra meses cobertos e metas", async () => {
    const simulate = vi.fn(async () => ({ incomeLossSimulation: incomeLossResult }));
    renderWithSnackbar(<IncomeLossSimulation state={makeState()} simulate={simulate} idPrefix="test-loss" />);

    expect(screen.getByText(/Vínculo visível sugerido/)).toBeTruthy();
    expect(screen.getByLabelText("Integrante")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Duração da perda (meses)"), {
      target: { value: "6" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Simular perda de renda" }));

    await waitFor(() => expect(simulate).toHaveBeenCalledTimes(1));
    expect(simulate).toHaveBeenCalledWith({
      type: "simulate_income_loss",
      parameters: expect.objectContaining({
        memberId: "m1",
        durationMonths: 6,
        startMonth: 1,
        replacementBps: 0,
      }),
    });
    expect(await screen.findByText("Resultado da perda de renda")).toBeTruthy();
    expect(screen.getAllByText(/6 meses/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/Reserva/).length).toBeGreaterThan(0);
    expect(screen.getByText("afetado")).toBeTruthy();
    expect(screen.getByText(/A renda dos demais integrantes/)).toBeTruthy();
  });

  it("mostra o erro do backend sem Resultado", async () => {
    const simulate = vi.fn(async () => {
      throw new Error("Parâmetro de perda de renda inválido: memberId");
    });
    renderWithSnackbar(<IncomeLossSimulation state={makeState()} simulate={simulate} idPrefix="test-loss-err" />);
    fireEvent.click(screen.getByRole("button", { name: "Simular perda de renda" }));
    expect(await screen.findByText(/Parâmetro de perda de renda inválido/)).toBeTruthy();
    expect(screen.queryByText("Resultado da perda de renda")).toBeNull();
  });

  it("perfil sem o módulo simulations vê indisponível e nenhum botão", () => {
    const state = makeState();
    state.privacy.modules.simulations = false;
    renderWithSnackbar(<IncomeLossSimulation state={state} simulate={vi.fn(async () => ({}))} idPrefix="test-loss-off" />);
    expect(screen.getByText(/módulo Simulações está desligado/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Simular perda de renda" })).toBeNull();
  });

  it("valida localmente antes de chamar o backend", async () => {
    const simulate = vi.fn(async () => ({}));
    renderWithSnackbar(<IncomeLossSimulation state={makeState()} simulate={simulate} idPrefix="test-loss-val" />);
    fireEvent.change(screen.getByLabelText("Reposição durante a perda (% da renda)"), {
      target: { value: "150" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Simular perda de renda" }));
    expect(await screen.findByText(/Reposição durante a perda.*entre 0% e 100%/)).toBeTruthy();
    expect(simulate).not.toHaveBeenCalled();
  });

  it("aparece como aba própria nas Simulações estendidas", async () => {
    const simulate = vi.fn(async () => ({ incomeLossSimulation: incomeLossResult }));
    renderWithSnackbar(
      <ExtendedSimulators
        state={makeState()}
        simulate={simulate}
        execute={vi.fn(async () => ({}))}
      />,
    );
    fireEvent.click(screen.getByRole("tab", { name: "Perda de renda" }));
    expect(screen.getByRole("tabpanel", { name: "Perda de renda" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Simular perda de renda" }));
    await waitFor(() => expect(simulate).toHaveBeenCalledTimes(1));
    expect(simulate).toHaveBeenCalledWith(
      expect.objectContaining({ type: "simulate_income_loss" }),
    );
    expect(await screen.findByText("Resultado da perda de renda")).toBeTruthy();
  });

  it("aparece também na tela Família com envio ao backend", async () => {
    const simulate = vi.fn(async (action: any) =>
      action.type === "simulate_income_loss"
        ? { incomeLossSimulation: incomeLossResult }
        : {},
    );
    renderWithSnackbar(
      <FamilyPage
        state={makeState()}
        execute={vi.fn(async () => ({}))}
        simulate={simulate}
        call={vi.fn(async () => undefined)}
        refreshState={vi.fn(async () => undefined)}
        onSessionExit={vi.fn()}
      />,
    );
    expect(screen.getAllByText("Perda de renda de um integrante").length).toBeGreaterThan(0);
    fireEvent.click(screen.getAllByRole("button", { name: "Simular perda de renda" })[0]);
    await waitFor(() =>
      expect(simulate).toHaveBeenCalledWith(
        expect.objectContaining({ type: "simulate_income_loss" }),
      ),
    );
    expect(await screen.findByText("Resultado da perda de renda")).toBeTruthy();
  });
});
