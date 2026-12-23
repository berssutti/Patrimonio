// @vitest-environment jsdom
import React from "react";
import {
  cleanup,
  render,
  screen,
} from "@testing-library/react";
import { SnackbarProvider } from "../components/Snackbar";
const renderWithSnackbar = (ui: React.ReactElement) =>
  render(<SnackbarProvider>{ui}</SnackbarProvider>);
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import Diagnosis, { DiagnosisSettingsForm } from "./Diagnosis";
import DashboardDetails from "./DashboardDetails";

afterEach(() => cleanup());

function dimension(overrides: Record<string, unknown>) {
  return {
    id: "liquidity",
    label: "Liquidez",
    status: "good",
    value: 4.5,
    unit: "meses de despesas",
    threshold: { good: 3, attention: 1 },
    explanation: "Recursos imediatos equivalem a 4,5 meses de despesas.",
    criterion: "Caixa + liquidez imediata ÷ despesa mensal média.",
    details: { cashBrl: 450000, avgMonthlyExpenseBrl: 100000 },
    ...overrides,
  };
}

function diagnosisFixture() {
  return {
    asOf: "2026-12-22",
    settings: {
      liquidityGoodMonthsX10: 30,
      liquidityAttentionMonthsX10: 10,
    },
    dimensions: [
      dimension({}),
      dimension({
        id: "emergency",
        label: "Reserva de emergência",
        status: "attention",
        value: 4.0,
        explanation: "Reserva de 4 meses de despesas.",
      }),
      dimension({
        id: "debt",
        label: "Endividamento",
        status: "critical",
        value: 55.0,
        unit: "% da renda anual",
        threshold: { good: 20, attention: 40 },
        explanation: "Dívidas acima do limiar de atenção.",
      }),
      dimension({
        id: "diversification",
        label: "Diversificação",
        status: "no_data",
        value: null,
        unit: "HHI (0–10000)",
        threshold: { good: 2500, attention: 5000 },
        explanation: "Nenhum investimento com valor em BRL.",
      }),
      dimension({
        id: "savings_capacity",
        label: "Capacidade de poupança",
        status: "good",
        value: 25.0,
        unit: "%",
        threshold: { good: 20, attention: 5 },
        explanation: "Taxa média de 25%.",
      }),
      dimension({
        id: "retirement",
        label: "Aposentadoria",
        status: "no_data",
        value: null,
        unit: "% financiado",
        threshold: { good: 80, attention: 50 },
        explanation: "Sem premissas de aposentadoria configuradas.",
      }),
      dimension({
        id: "home",
        label: "Compra de imóvel",
        status: "no_data",
        value: null,
        unit: "% do aporte necessário",
        threshold: { good: 100, attention: 70 },
        explanation: "Nenhum objetivo marcado como imóvel.",
      }),
    ],
    summary: { good: 2, attention: 1, critical: 1, noData: 3, overall: "critical" },
  } as any;
}

describe("Diagnosis", () => {
  it("renderiza as sete dimensões com status e detalhe expansível", async () => {
    const u = userEvent.setup();
    renderWithSnackbar(<Diagnosis diagnosis={diagnosisFixture()} />);
    expect(screen.getByText("Diagnóstico financeiro")).toBeTruthy();
    for (const label of [
      "Liquidez",
      "Reserva de emergência",
      "Endividamento",
      "Diversificação",
      "Capacidade de poupança",
      "Aposentadoria",
      "Compra de imóvel",
    ]) {
      expect(screen.getByText(label)).toBeTruthy();
    }
    expect(screen.getAllByText("Sem dados").length).toBeGreaterThan(0);

    await u.click(screen.getByRole("button", { name: /Liquidez/ }));
    expect(
      screen.getByText("Recursos imediatos equivalem a 4,5 meses de despesas."),
    ).toBeTruthy();
    expect(screen.getByText(/Critério:/)).toBeTruthy();
    expect(screen.getByText(/Limiares:/)).toBeTruthy();
  });

  it("abre o modal de critérios com limiares de todas as dimensões", async () => {
    const u = userEvent.setup();
    renderWithSnackbar(<Diagnosis diagnosis={diagnosisFixture()} />);
    await u.click(
      screen.getByRole("button", { name: /Ver critérios e limiares/ }),
    );
    expect(screen.getByText("Critérios e limiares do diagnóstico")).toBeTruthy();
    expect(screen.getAllByText(/Critério:/).length).toBeGreaterThanOrEqual(7);
    expect(screen.getAllByText(/Limiares:/).length).toBeGreaterThanOrEqual(7);
  });

  it("mostra estado vazio sem diagnóstico e dimensões sem dados", () => {
    const { unmount } = renderWithSnackbar(<Diagnosis diagnosis={undefined} />);
    expect(screen.getByText("Sem dados para o diagnóstico")).toBeTruthy();
    unmount();

    renderWithSnackbar(<Diagnosis diagnosis={diagnosisFixture()} />);
    // Diversificação sem dados: valor aparece como "Sem dados", nunca número.
    expect(screen.getAllByText("Sem dados").length).toBeGreaterThan(0);
  });
});

describe("DiagnosisSettingsForm", () => {
  it("bloqueia a edição para quem não gerencia a família", () => {
    renderWithSnackbar(
      <DiagnosisSettingsForm canManage={false} onSave={vi.fn()} />,
    );
    expect(screen.getByText(/Somente o proprietário/)).toBeTruthy();
    expect(screen.queryByLabelText(/Liquidez — bom/)).toBeNull();
  });

  it("valida pares bom/atenção e salva valores convertidos", async () => {
    const u = userEvent.setup();
    const onSave = vi.fn().mockResolvedValue(undefined);
    renderWithSnackbar(
      <DiagnosisSettingsForm
        canManage
        resolved={diagnosisFixture().settings}
        onSave={onSave}
      />,
    );
    const liquidityGood = screen.getByLabelText(/Liquidez — bom/);
    await u.clear(liquidityGood);
    await u.type(liquidityGood, "0.5");
    await u.click(screen.getByRole("button", { name: "Salvar limiares" }));
    expect(onSave).not.toHaveBeenCalled();
    expect(screen.getByRole("alert").textContent).toContain("limiar");

    await u.clear(liquidityGood);
    await u.type(liquidityGood, "3");
    await u.click(screen.getByRole("button", { name: "Salvar limiares" }));
    expect(onSave).toHaveBeenCalledTimes(1);
    const item = onSave.mock.calls[0][0];
    expect(item.id).toBe("diagnosis-default");
    expect(item.liquidityGoodMonthsX10).toBe(30);
    expect(item.liquidityAttentionMonthsX10).toBe(10);
    expect(item.emergencyGoodMonthsX10).toBe(60);
    expect(item.debtGoodBps).toBe(2000);
    expect(await screen.findByText("Limiares salvos.")).toBeTruthy();
  });

  it("falha operacional ao salvar limiares vai para o Snackbar global", async () => {
    const u = userEvent.setup();
    const onSave = vi.fn().mockRejectedValue(new Error("backend indisponível"));
    renderWithSnackbar(
      <DiagnosisSettingsForm
        canManage
        resolved={diagnosisFixture().settings}
        onSave={onSave}
      />,
    );
    await u.click(screen.getByRole("button", { name: "Salvar limiares" }));
    expect(
      await screen.findByText("Não foi possível salvar os limiares."),
    ).toBeTruthy();
    expect(screen.queryByText(/backend indisponível/)).toBeNull();
  });
});

describe("DashboardDetails (Fase 1)", () => {
  it("exibe variação mensal, distribuição por classe e alertas", () => {
    const state: any = {
      asOf: "2026-12-22",
      accounts: [{ id: "a", currency: "BRL" }],
      categories: [],
      transactions: [],
      recurrences: [],
      invoices: [],
      investmentDistributionByClass: [
        { assetClass: "Renda fixa", amountBrl: 7500_00, shareBps: 7500, count: 1, partial: false },
        { assetClass: "Ações", amountBrl: 2500_00, shareBps: 2500, count: 1, partial: false },
      ],
      dashboardAlerts: [
        {
          id: "diagnosis:debt",
          kind: "diagnosis",
          severity: "critical",
          title: "Endividamento",
          message: "Dívidas acima do limiar de atenção.",
        },
      ],
      dashboardMetrics: {
        month: "2026-12",
        variation: null,
        metrics: {
          availableBalance: {
            value: 100000,
            previousValue: 50000,
            variation: { kind: "percent", percentBps: 10000, percent: 100, deltaCents: 50000 },
            available: true,
            reason: null,
          },
          investments: {
            value: 200000,
            previousValue: 100000,
            variation: { kind: "percent", percentBps: 10000, percent: 100, deltaCents: 100000 },
            available: true,
            reason: null,
          },
        },
      },
    };
    renderWithSnackbar(
      <DashboardDetails
        state={state}
        month="2026-12"
        history={{ month: "2026-12", cash: 100000, investments: 200000, partial: false }}
        income={0}
      />,
    );
    expect(screen.getByText("Investimentos por classe")).toBeTruthy();
    expect(screen.getByText("Renda fixa")).toBeTruthy();
    expect(screen.getByText("Alertas e análises")).toBeTruthy();
    expect(screen.getByText(/Dívidas acima do limiar/)).toBeTruthy();
    expect(screen.getAllByText(/vs\. mês anterior/).length).toBeGreaterThan(0);
  });
});
