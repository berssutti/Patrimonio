import { describe, it, expect } from "vitest";
import { dashboardDetails } from "./DashboardDetails";
describe("indicadores do painel", () => {
  it("subtrai reembolso no mês do crédito e ignora fluxos não realizados", () => {
    const s = {
      asOf: "2025-03-15",
      accounts: [{ id: "a", currency: "BRL" }],
      categories: [{ id: "c", name: "Mercado" }],
      transactions: [
        {
          id: "a1",
          accountId: "a",
          date: "2025-02-01",
          kind: "expense",
          categoryId: "c",
          amountBrl: 10000,
        },
        {
          id: "r",
          accountId: "a",
          date: "2025-03-02",
          kind: "refund",
          refundOf: "a1",
          amountBrl: 2000,
        },
        {
          id: "a2",
          accountId: "a",
          date: "2025-03-03",
          kind: "expense",
          categoryId: "c",
          amountBrl: 5000,
        },
        {
          id: "a3",
          accountId: "a",
          date: "2025-03-16",
          kind: "expense",
          categoryId: "c",
          amountBrl: 3000,
        },
      ],
    };
    expect(dashboardDetails(s, "2025-03")).toMatchObject({
      categories: [["Mercado", 3000]],
      future: 3000,
      partial: false,
    });
  });
  it("não conta recorrência duas vezes e indica câmbio ausente", () => {
    const s = {
      asOf: "2025-03-01",
      accounts: [
        { id: "a", currency: "BRL" },
        { id: "b", currency: "USD" },
      ],
      recurrences: [
        {
          id: "r",
          kind: "expense",
          date: "2025-03-20",
          accountId: "a",
          amount: 1000,
        },
        {
          id: "r2",
          kind: "expense",
          date: "2025-03-22",
          accountId: "b",
          amount: 1000,
        },
      ],
      transactions: [
        {
          id: "p",
          date: "2025-03-20",
          kind: "expense",
          status: "planned",
          recurrenceId: "r",
          amountBrl: 1000,
        },
      ],
    };
    expect(dashboardDetails(s, "2025-03")).toMatchObject({
      future: 1000,
      futurePartial: true,
    });
  });

  it("projeta todas as semanas e preserva o dia âncora de meses curtos", () => {
    const s = {
      asOf: "2025-02-01",
      accounts: [{ id: "a", currency: "BRL" }],
      transactions: [
        {
          id: "existing",
          date: "2025-03-10",
          kind: "expense",
          status: "planned",
          recurrenceId: "r",
          amountBrl: 100,
        },
      ],
      recurrences: [
        {
          id: "r",
          kind: "expense",
          date: "2025-03-03",
          frequency: "weekly",
          accountId: "a",
          amount: 100,
        },
        {
          id: "m",
          kind: "expense",
          date: "2025-02-28",
          anchorDay: 31,
          frequency: "monthly",
          accountId: "a",
          amount: 500,
        },
        {
          id: "y",
          kind: "expense",
          date: "2024-03-31",
          anchorDay: 31,
          frequency: "annual",
          accountId: "a",
          amount: 900,
        },
      ],
    };
    expect(dashboardDetails(s, "2025-03").future).toBe(1900);
  });

  it("soma faturas do mês e dívidas com vencimento no mês (Fase 1)", () => {
    const s = {
      asOf: "2025-03-01",
      accounts: [
        { id: "a", currency: "BRL" },
        { id: "credit", currency: "BRL" },
      ],
      transactions: [],
      recurrences: [],
      invoices: [
        { key: "c:2025-02", cardId: "card", accountId: "credit", dueDate: "2025-03-25", remaining: 4000 },
      ],
      portfolio: {
        rows: [
          { id: "loan", kind: "liability", name: "Empréstimo", dueDate: "2025-03-20", brl: -6000, amount: 6000, currency: "BRL" },
        ],
      },
    };
    expect(dashboardDetails(s, "2025-03")).toMatchObject({
      future: 10000,
      futurePartial: false,
    });
  });
});
