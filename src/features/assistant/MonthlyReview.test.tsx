// @vitest-environment jsdom
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

afterEach(cleanup);
import MonthlyReview from "./MonthlyReview";
import { SnackbarProvider } from "../../components/Snackbar";

function renderReview(call: any) {
  return render(
    <SnackbarProvider>
      <MonthlyReview call={call} />
    </SnackbarProvider>,
  );
}

const report = {
  month: "2026-02",
  partial: false,
  hasData: true,
  incomeCents: 950000,
  expenseCents: 650000,
  netCents: 300000,
  savingsRatePercent: 31.6,
  previousSavingsRatePercent: 35,
  savingsRateChangePoints: -3.4,
  incomeVariation: { deltaPercent: 3.2, deltaCents: 20000 },
  expenseVariation: { deltaPercent: 8.5, deltaCents: 50000 },
  netVariation: { deltaPercent: -6.1, deltaCents: -20000 },
  highlights: ["A taxa de poupança ficou em 31,6% (antes 35,0%)."],
  categoryChanges: [
    { category: "Alimentação", currentCents: 120000, deltaCents: 32000, partial: false },
  ],
  budgetsOver: [
    { category: "Lazer", plannedCents: 20000, actualCents: 25000, overCents: 5000 },
  ],
  openInvoicesCount: 1,
  openInvoicesCents: 80000,
  goalsWithAlerts: 1,
  goalsBelowProjection: 2,
};

describe("MonthlyReview", () => {
  it("gera a revisão ao abrir e mostra os fatos determinísticos", async () => {
    const call = vi.fn().mockResolvedValue(report);
    renderReview(call);
    expect(screen.getByText("Revisão mensal automática")).toBeTruthy();
    await waitFor(() => expect(screen.getByText("A taxa de poupança ficou em 31,6% (antes 35,0%).")).toBeTruthy());
    expect(call).toHaveBeenCalledWith("ai_monthly_review", { month: expect.stringMatching(/^\d{4}-\d{2}$/) });
    expect(screen.getByText("Alimentação")).toBeTruthy();
    expect(screen.getByText("Lazer:")).toBeTruthy();
    expect(screen.getByText("Metas abaixo da projeção atual").parentElement?.textContent).toContain("2");
  });

  it("exibe erro sem derrubar a página", async () => {
    const call = vi.fn().mockRejectedValue(new Error("cofre bloqueado"));
    renderReview(call);
    expect((await screen.findByRole("alert")).textContent).toContain("cofre bloqueado");
  });

  it("atualizar explícito confirma com Snackbar global, sem notificar a leitura inicial", async () => {
    const call = vi.fn().mockResolvedValue(report);
    renderReview(call);
    await waitFor(() =>
      expect(screen.getByText("A taxa de poupança ficou em 31,6% (antes 35,0%).")).toBeTruthy(),
    );
    expect(screen.queryByText("Revisão mensal atualizada.")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Atualizar" }));
    const text = await screen.findByText("Revisão mensal atualizada.");
    expect(text.closest(".snackbar--global")).toBeTruthy();
  });
});
