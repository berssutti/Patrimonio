// @vitest-environment jsdom
import React from "react";
import { afterEach, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render as rtlRender,
  screen,
} from "@testing-library/react";
import Portfolio from "../src/features/Portfolio";
import Investments from "../src/features/Investments";
import Cards from "../src/features/Cards";
import { SnackbarProvider } from "../src/components/Snackbar";
afterEach(cleanup);

/** Render direto sempre sob o provedor global de notificações. */
function render(ui: React.ReactElement) {
  return rtlRender(<SnackbarProvider>{ui}</SnackbarProvider>);
}
it("shows incomplete values without percentages", () => {
  render(
    <Portfolio
      state={{
        portfolio: {
          partial: true,
          rows: [
            {
              id: "1",
              name: "ETF",
              kind: "investment",
              currency: "USD",
              brl: null,
            },
          ],
        },
      }}
      execute={vi.fn()}
    />,
  );
  expect(screen.getByText(/Total parcial/)).toBeTruthy();
  expect(screen.getByText(/Percentuais indisponíveis/)).toBeTruthy();
  // Avisos permanentes de parcialidade: Alert warning preservando role="alert".
  expect(screen.getAllByRole("alert")).toHaveLength(2);
  expect(screen.getAllByText("Pendente").length).toBeGreaterThan(0);
});
it("sends a dated exchange rate", () => {
  const execute = vi.fn().mockResolvedValue(undefined);
  render(
    <Investments
      state={{ investments: [], accounts: [], members: [] }}
      execute={execute}
    />,
  );
  fireEvent.change(screen.getByLabelText("Série"), {
    target: { value: "rates" },
  });
  fireEvent.change(screen.getByLabelText("Valor decimal"), {
    target: { value: "5.20" },
  });
  fireEvent.click(screen.getByText("Salvar cotação"));
  expect(execute).toHaveBeenCalledWith(
    expect.objectContaining({
      type: "put",
      collection: "rates",
      item: expect.objectContaining({ rate: "5.20" }),
    }),
  );
});
it("sends a precise unit price when valuing a fractional position", () => {
  const execute = vi.fn().mockResolvedValue(undefined);
  render(
    <Investments
      state={{
        investments: [{ id: "i", name: "ETF", quantity: "1.2" }],
        accounts: [],
        members: [],
      }}
      execute={execute}
    />,
  );
  fireEvent.change(screen.getByLabelText("Investimento"), {
    target: { value: "i" },
  });
  fireEvent.change(screen.getByLabelText("Operação"), {
    target: { value: "valuation" },
  });
  fireEvent.change(screen.getByLabelText("Preço por unidade"), {
    target: { value: "1.12345678" },
  });
  fireEvent.click(screen.getByText("Registrar"));
  expect(execute).toHaveBeenCalledWith(
    expect.objectContaining({
      type: "investment_valuation",
      price: "1.12345678",
    }),
  );
});
it("isolates investment registration, quote and transfer fields", () => {
  const execute = vi.fn().mockResolvedValue(undefined);
  render(
    <Investments
      state={{
        accounts: [{ id: "a", name: "Conta" }],
        investments: [{ id: "i", name: "Fundo" }],
      }}
      execute={execute}
    />,
  );
  const dates = screen.getAllByLabelText("Data");
  fireEvent.change(dates[0], { target: { value: "2024-01-01" } });
  fireEvent.change(dates[1], { target: { value: "2024-02-02" } });
  fireEvent.change(dates[2], { target: { value: "2024-03-03" } });
  fireEvent.change(screen.getByLabelText("Nome"), {
    target: { value: "Fundo novo" },
  });
  fireEvent.change(screen.getAllByLabelText("Identificador")[0], {
    target: { value: "ABC" },
  });
  fireEvent.change(screen.getAllByLabelText("Identificador")[1], {
    target: { value: "XYZ" },
  });
  fireEvent.change(screen.getAllByLabelText("Conta")[0], {
    target: { value: "a" },
  });
  expect(
    (screen.getAllByLabelText("Conta")[1] as HTMLSelectElement).value,
  ).toBe("");
  fireEvent.click(screen.getByText("Cadastrar"));
  expect(execute).toHaveBeenCalledWith(
    expect.objectContaining({
      collection: "investments",
      item: expect.objectContaining({
        symbol: "ABC",
        accountId: "a",
        date: "2024-01-01",
      }),
    }),
  );
  fireEvent.change(screen.getByLabelText("Valor decimal"), {
    target: { value: "12.3" },
  });
  fireEvent.click(screen.getByText("Salvar cotação"));
  expect(execute).toHaveBeenCalledWith(
    expect.objectContaining({
      collection: "prices",
      item: expect.objectContaining({ symbol: "XYZ", date: "2024-02-02" }),
    }),
  );
  fireEvent.change(screen.getByLabelText("Investimento"), {
    target: { value: "i" },
  });
  fireEvent.change(screen.getAllByLabelText("Conta")[1], {
    target: { value: "a" },
  });
  fireEvent.change(screen.getByLabelText("Valor na moeda"), {
    target: { value: "10" },
  });
  fireEvent.click(screen.getByText("Registrar"));
  expect(execute).toHaveBeenCalledWith(
    expect.objectContaining({
      type: "investment_transfer",
      amount: 1000,
      date: "2024-03-03",
    }),
  );
});
it("queries separately and edits the latest asset valuation", async () => {
  const execute = vi.fn().mockResolvedValue(undefined),
    refresh = vi.fn();
  render(
    <Portfolio
      state={{
        assets: [
          {
            id: "x",
            name: "Casa",
            kind: "asset",
            currency: "BRL",
            date: "2023-01-01",
            amount: 10000,
          },
          {
            id: "x",
            name: "Casa",
            kind: "asset",
            currency: "BRL",
            date: "2024-01-01",
            amount: 25000,
          },
        ],
      }}
      execute={execute}
      refresh={refresh}
    />,
  );
  fireEvent.change(screen.getByLabelText("Data de consulta"), {
    target: { value: "2022-01-01" },
  });
  fireEvent.click(screen.getByText("Consultar"));
  expect(refresh).toHaveBeenCalledWith("2022-01-01");
  fireEvent.change(screen.getByLabelText("Atualizar item existente"), {
    target: { value: "x" },
  });
  expect(screen.getAllByRole("option", { name: "Casa" })).toHaveLength(1);
  expect(
    (screen.getByLabelText("Valor na moeda") as HTMLInputElement).value,
  ).toBe("250,00");
  fireEvent.change(screen.getByLabelText("Data da avaliação"), {
    target: { value: "2025-01-01" },
  });
  fireEvent.click(screen.getByText("Salvar"));
  expect(execute).toHaveBeenCalledWith(
    expect.objectContaining({
      item: expect.objectContaining({
        id: "x",
        amount: 25000,
        date: "2025-01-01",
      }),
    }),
  );
  expect(
    await screen.findByText("Avaliação patrimonial atualizada."),
  ).toBeTruthy();
});
it("does not offer the edited item as its own linked asset", () => {
  render(
    <Portfolio
      state={{
        assets: [
          {
            id: "x",
            name: "Casa",
            kind: "asset",
            currency: "BRL",
            date: "2024-01-01",
            amount: 10000,
          },
        ],
      }}
      execute={vi.fn()}
    />,
  );
  fireEvent.change(screen.getByLabelText("Atualizar item existente"), {
    target: { value: "x" },
  });
  expect((screen.getByLabelText("Tipo") as HTMLSelectElement).disabled).toBe(
    true,
  );
});
it("confirms investment registration on the global snackbar", async () => {
  const execute = vi.fn().mockResolvedValue(undefined);
  render(
    <Investments
      state={{ investments: [], accounts: [], members: [] }}
      execute={execute}
    />,
  );
  fireEvent.change(screen.getByLabelText("Nome"), {
    target: { value: "Fundo novo" },
  });
  fireEvent.click(screen.getByText("Cadastrar"));
  expect(
    await screen.findByText("Investimento cadastrado."),
  ).toBeTruthy();
});
it("confirms an investment transfer on the global snackbar", async () => {
  const execute = vi.fn().mockResolvedValue(undefined);
  render(
    <Investments
      state={{
        investments: [{ id: "i", name: "Fundo" }],
        accounts: [{ id: "a", name: "Conta" }],
        members: [],
      }}
      execute={execute}
    />,
  );
  fireEvent.change(screen.getByLabelText("Investimento"), {
    target: { value: "i" },
  });
  fireEvent.change(screen.getAllByLabelText("Conta")[1], {
    target: { value: "a" },
  });
  fireEvent.change(screen.getByLabelText("Valor na moeda"), {
    target: { value: "10" },
  });
  fireEvent.click(screen.getByText("Registrar"));
  expect(execute).toHaveBeenCalledWith(
    expect.objectContaining({ type: "investment_transfer", amount: 1000 }),
  );
  expect(await screen.findByText("Aporte registrado.")).toBeTruthy();
});
it("reports an operational failure on the global snackbar", async () => {
  const execute = vi
    .fn()
    .mockRejectedValue(new Error("Saldo insuficiente para o aporte"));
  render(
    <Investments
      state={{
        investments: [{ id: "i", name: "Fundo" }],
        accounts: [{ id: "a", name: "Conta" }],
        members: [],
      }}
      execute={execute}
    />,
  );
  fireEvent.change(screen.getByLabelText("Investimento"), {
    target: { value: "i" },
  });
  fireEvent.change(screen.getAllByLabelText("Conta")[1], {
    target: { value: "a" },
  });
  fireEvent.change(screen.getByLabelText("Valor na moeda"), {
    target: { value: "10" },
  });
  fireEvent.click(screen.getByText("Registrar"));
  expect(
    await screen.findByText("Saldo insuficiente para o aporte"),
  ).toBeTruthy();
  expect(screen.getByRole("alert").textContent).toContain(
    "Saldo insuficiente para o aporte",
  );
});
function cardsState() {
  return {
    cards: [
      {
        id: "c1",
        name: "Cartão X",
        accountId: "credit-1",
        closingDay: 1,
        dueDay: 10,
      },
    ],
    accounts: [
      { id: "credit-1", name: "Fatura", type: "credit", currency: "BRL" },
      { id: "a1", name: "Conta corrente", type: "checking", currency: "BRL" },
    ],
    transactions: [],
    invoices: [
      {
        key: "f1",
        cardId: "c1",
        closingDate: "2024-01-01",
        dueDate: "2024-01-10",
        total: 10000,
        paid: 0,
        remaining: 10000,
        credit: 0,
      },
    ],
  } as any;
}
it("confirms a card purchase and an invoice payment on the global snackbar", async () => {
  const execute = vi.fn().mockResolvedValue(undefined);
  render(<Cards state={cardsState()} execute={execute} />);
  fireEvent.change(screen.getByLabelText("Cartão"), {
    target: { value: "c1" },
  });
  fireEvent.change(screen.getByLabelText("Descrição"), {
    target: { value: "Compra teste" },
  });
  fireEvent.change(screen.getByLabelText("Valor total (BRL)"), {
    target: { value: "10" },
  });
  fireEvent.click(screen.getByText("Registrar compra"));
  expect(
    await screen.findByText("Compra registrada."),
  ).toBeTruthy();

  fireEvent.change(screen.getByLabelText("Conta de origem"), {
    target: { value: "a1" },
  });
  fireEvent.change(screen.getByLabelText("Fatura"), {
    target: { value: "f1" },
  });
  fireEvent.change(screen.getByLabelText("Valor (BRL)"), {
    target: { value: "10" },
  });
  fireEvent.click(screen.getByText("Registrar pagamento"));
  // Pagamento enfileira atrás do sucesso anterior (uma visível por vez):
  // fecha a atual para a confirmação do pagamento aparecer.
  fireEvent.click(screen.getByRole("button", { name: "Fechar notificação" }));
  expect(
    await screen.findByText("Pagamento da fatura registrado."),
  ).toBeTruthy();
});
