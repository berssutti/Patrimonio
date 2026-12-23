import { expect, it } from "vitest";
import { reportTotals } from "./reportTotals";
it("reduz a despesa na data do estorno sem alterar o mês da compra", () => {
  const movement = {
    kind: "expense",
    date: "2025-01-31",
    amountBrl: 10000,
    categoryId: "x",
  };
  const result = reportTotals(
    [
      movement,
      { ...movement, kind: "refund", date: "2025-02-01", amountBrl: 4000 },
      { ...movement, status: "cancelled" },
      { ...movement, kind: "transfer" },
      { ...movement, kind: "investment_contribution" },
      { ...movement, amountBrl: null },
    ],
    [{ id: "x", name: "Mercado" }],
  );
  expect(result).toMatchObject({
    partial: true,
    income: 0,
    expense: 6000,
    months: { "2025-01": { expense: 10000 }, "2025-02": { expense: -4000 } },
    sums: { Mercado: 6000 },
  });
});
