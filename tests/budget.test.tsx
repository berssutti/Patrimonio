// @vitest-environment jsdom
import React from "react";
import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { SnackbarProvider } from "../src/components/Snackbar";
const renderWithSnackbar = (ui: React.ReactElement) =>
  render(<SnackbarProvider>{ui}</SnackbarProvider>);
import Budget from "../src/features/Budget";

afterEach(cleanup);

const categories = [
  { id: "sal", name: "Salário", kind: "income" },
  { id: "mer", name: "Mercado", kind: "expense" },
];
const budgets = [
  { id: "b-sal", month: "2025-01", categoryId: "sal", amount: 500000 },
  { id: "b-mer", month: "2025-01", categoryId: "mer", amount: 100000 },
];

it("shows planned vs realized from snapshot budgetReport only", () => {
  renderWithSnackbar(
    <Budget
      state={{
        categories,
        budgets,
        // Transações não devem ser somadas aqui: pagamento de fatura (transfer)
        // e aporte são excluídos pelo backend, não pela UI.
        transactions: [
          {
            id: "t1",
            kind: "expense",
            categoryId: "mer",
            amount: 999999,
            amountBrl: 999999,
            date: "2025-01-10",
          },
          { id: "t2", kind: "transfer", amount: 50000, date: "2025-01-11" },
          {
            id: "t3",
            kind: "investment_contribution",
            amount: 70000,
            date: "2025-01-12",
          },
        ],
        budgetReport: {
          month: "2025-01",
          partial: false,
          totals: {
            plannedIncome: 500000,
            plannedExpense: 100000,
            actualIncome: 400000,
            actualExpense: 25000,
          },
          rows: [
            {
              categoryId: "sal",
              kind: "income",
              planned: 500000,
              actual: 400000,
            },
            {
              categoryId: "mer",
              kind: "expense",
              planned: 100000,
              actual: 25000,
            },
          ],
        },
      }}
      execute={vi.fn()}
    />,
  );
  expect(screen.getAllByText(/1\.000,00/).length).toBeGreaterThan(0);
  expect(screen.getAllByText(/250,00/).length).toBeGreaterThan(0);
  expect(screen.getAllByText(/4\.000,00/).length).toBeGreaterThan(0);
  expect(screen.getByText("80%")).toBeTruthy();
  expect(screen.getByText("25%")).toBeTruthy();
  expect(screen.queryByText(/9\.999,99/)).toBeNull();
  expect(screen.queryByText(/indisponível/i)).toBeNull();
});

it("shows absence instead of computing realized when budgetReport is missing", () => {
  renderWithSnackbar(
    <Budget
      state={{
        categories,
        budgets,
        transactions: [
          {
            id: "t1",
            kind: "expense",
            categoryId: "mer",
            amount: 999999,
            amountBrl: 999999,
            date: "2025-01-10",
          },
        ],
      }}
      execute={vi.fn()}
    />,
  );
  expect(
    screen.getByText(/budgetReport.*indisponível|indisponível.*budgetReport/i),
  ).toBeTruthy();
  // Planejado (budgets) continua visível; realizado não é derivado das transações.
  expect(screen.getAllByText(/1\.000,00/).length).toBeGreaterThan(0);
  expect(screen.queryByText(/9\.999,99/)).toBeNull();
  expect(screen.getAllByText("—").length).toBeGreaterThan(0);
  expect(screen.getAllByText("Sem realizado").length).toBeGreaterThan(0);
});

it("warns about partial data coming from the report", () => {
  renderWithSnackbar(
    <Budget
      state={{
        categories,
        budgets,
        budgetReport: {
          month: "2025-01",
          partial: true,
          warnings: ["Falta câmbio em janeiro"],
          rows: [
            {
              categoryId: "mer",
              kind: "expense",
              planned: 100000,
              actual: 25000,
              partial: true,
            },
          ],
        },
      }}
      execute={vi.fn()}
    />,
  );
  expect(screen.getByText(/Totais parciais/)).toBeTruthy();
  expect(
    screen.getAllByRole("alert").some((el) =>
      el.textContent?.includes("Totais parciais"),
    ),
  ).toBeTruthy();
  expect(screen.getByText("Falta câmbio em janeiro")).toBeTruthy();
  expect(screen.queryByText("25%")).toBeNull();
});

it("usa totais e parcialidade apenas do mês selecionado", () => {
  renderWithSnackbar(
    <Budget
      state={{
        categories,
        budgets,
        budgetReport: {
          partial: true,
          actualExpense: 999999,
          totalsByMonth: {
            "2025-01": {
              plannedIncome: 500000,
              plannedExpense: 100000,
              actualIncome: 400000,
              actualExpense: 25000,
              partial: false,
            },
            "2025-02": {
              actualExpense: 974999,
              partial: true,
            },
          },
          rows: [
            {
              month: "2025-01",
              categoryId: "mer",
              kind: "expense",
              planned: 100000,
              actual: 25000,
            },
          ],
        },
      }}
      execute={vi.fn()}
    />,
  );
  fireEvent.change(screen.getByLabelText("Filtrar por mês"), {
    target: { value: "2025-01" },
  });
  expect(screen.queryByText(/Totais parciais/)).toBeNull();
  expect(screen.queryByText(/9\.999,99/)).toBeNull();
  expect(screen.getAllByText(/250,00/).length).toBeGreaterThan(0);
});

it("filters by month and saves an adjustment as budgets put in cents", async () => {
  const execute = vi.fn().mockResolvedValue(undefined);
  renderWithSnackbar(
    <Budget
      state={{
        categories,
        budgets: [
          ...budgets,
          { id: "b-fev", month: "2025-02", categoryId: "mer", amount: 120000 },
        ],
      }}
      execute={execute}
    />,
  );
  fireEvent.change(screen.getByLabelText("Filtrar por mês"), {
    target: { value: "2025-01" },
  });
  await screen.findByText(/Janeiro de 2025/);
  fireEvent.change(screen.getByLabelText("Categoria"), {
    target: { value: "mer" },
  });
  fireEvent.change(screen.getByLabelText("Valor planejado (R$)"), {
    target: { value: "1234.56" },
  });
  fireEvent.click(screen.getByText("Salvar ajuste"));
  expect(execute).toHaveBeenCalledWith({
    type: "put",
    collection: "budgets",
    item: { id: "b-mer", month: "2025-01", categoryId: "mer", amount: 123456 },
  });
  expect(await screen.findByText("Orçamento atualizado.")).toBeTruthy();
});

it("exclui após confirmação e avisa no Snackbar global", async () => {
  const execute = vi.fn().mockResolvedValue(undefined);
  renderWithSnackbar(<Budget state={{ categories, budgets }} execute={execute} />);
  fireEvent.click(
    screen.getByRole("button", { name: "Excluir orçamento de Mercado" }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Excluir" }));
  expect(await screen.findByText("Orçamento excluído.")).toBeTruthy();
  expect(execute).toHaveBeenCalledWith({
    type: "delete",
    collection: "budgets",
    id: "b-mer",
  });
});

it("falha operacional ao salvar vai para o Snackbar global genérico", async () => {
  const execute = vi.fn().mockRejectedValue(new Error("backend indisponível"));
  renderWithSnackbar(<Budget state={{ categories, budgets }} execute={execute} />);
  fireEvent.change(screen.getByLabelText("Categoria"), {
    target: { value: "sal" },
  });
  fireEvent.change(screen.getByLabelText("Valor planejado (R$)"), {
    target: { value: "1100" },
  });
  fireEvent.click(screen.getByText("Salvar ajuste"));
  expect(
    await screen.findByText("Não foi possível salvar o orçamento."),
  ).toBeTruthy();
  expect(screen.queryByText(/backend indisponível/)).toBeNull();
});

it("erro de validação local fica como Alert junto ao formulário", async () => {
  const execute = vi.fn().mockResolvedValue(undefined);
  renderWithSnackbar(<Budget state={{ categories, budgets }} execute={execute} />);
  const form = screen.getByText("Salvar ajuste").closest("form")!;
  fireEvent.submit(form);
  const message = await screen.findByText("Selecione uma categoria.");
  expect(message.closest('[role="alert"]')).toBeTruthy();
  expect(execute).not.toHaveBeenCalled();
});

it("salvar orçamento novo avisa no Snackbar global", async () => {
  const execute = vi.fn().mockResolvedValue(undefined);
  renderWithSnackbar(
    <Budget state={{ categories, budgets: [] }} execute={execute} />,
  );
  fireEvent.change(screen.getByLabelText("Categoria"), {
    target: { value: "mer" },
  });
  fireEvent.change(screen.getByLabelText("Valor planejado (R$)"), {
    target: { value: "500" },
  });
  fireEvent.click(screen.getByText("Salvar ajuste"));
  expect(await screen.findByText("Orçamento salvo.")).toBeTruthy();
});

it("editing a row reuses its budget id", () => {
  const execute = vi.fn().mockResolvedValue(undefined);
  renderWithSnackbar(<Budget state={{ categories, budgets }} execute={execute} />);
  const row = screen
    .getAllByText("Mercado")
    .find((el) => el.closest("tr"))!
    .closest("tr")!;
  fireEvent.click(row.querySelectorAll("button")[0]);
  expect(
    (screen.getByLabelText("Valor planejado (R$)") as HTMLInputElement).value,
  ).toBe("1.000,00");
  fireEvent.change(screen.getByLabelText("Valor planejado (R$)"), {
    target: { value: "1100" },
  });
  fireEvent.click(screen.getByText("Salvar ajuste"));
  expect(execute).toHaveBeenCalledWith(
    expect.objectContaining({
      type: "put",
      collection: "budgets",
      item: expect.objectContaining({ id: "b-mer", amount: 110000 }),
    }),
  );
});
