import { describe, it, expect } from "vitest";
import { candidates, Transaction } from "./candidates";
const source: Transaction = {
  id: "s",
  date: "2026-01-01",
  amount: 1000,
  kind: "expense",
  accountId: "a",
};
const tx = (x: Partial<Transaction>): Transaction => ({
  ...source,
  id: "t",
  ...x,
});
describe("sugestões de conciliação", () => {
  it("prioriza transferência compatível por valor e data", () => {
    const result = candidates(
      source,
      [
        tx({ id: "bad", amount: 2000 }),
        tx({ id: "good", kind: "income", accountId: "b", date: "2026-01-02" }),
      ],
      "transfer",
    );
    expect(result[0].transaction.id).toBe("good");
    expect(result[0].confidence).toBe("Alta");
  });
  it("apresenta sinais para fatura, parcela, aporte e resgate", () => {
    const result = candidates(
      source,
      [
        tx({ id: "f", kind: "transfer", invoiceKey: "f1" }),
        tx({ id: "p", installmentNumber: 2 }),
        tx({ id: "a", kind: "investment_contribution" }),
        tx({ id: "r", kind: "investment_redemption" }),
      ],
      "match",
    );
    expect(result.flatMap((c) => c.signals)).toEqual(
      expect.arrayContaining(["pagamento de fatura", "parcela", "aporte"]),
    );
  });
  it("sugere resgate para crédito", () => {
    expect(
      candidates(
        { ...source, kind: "income" },
        [tx({ kind: "investment_redemption" })],
        "match",
      )[0].signals,
    ).toContain("resgate");
  });
  it("descarta contas, moedas, valores e datas incompatíveis", () => {
    expect(
      candidates(
        source,
        [
          tx({ kind: "income", accountId: "b", amount: 999 }),
          tx({ id: "usd", kind: "income", accountId: "b" }),
        ],
        "transfer",
        [
          { id: "a", currency: "BRL" },
          { id: "b", currency: "USD" },
        ],
      ),
    ).toEqual([]);
    expect(
      candidates(
        { ...source, kind: "income", date: "2026-01-01" },
        [tx({ date: "2026-01-02" })],
        "refund",
      ),
    ).toEqual([]);
    expect(
      candidates(
        { ...source, kind: "income" },
        [tx({ kind: "transfer", accountId: "a", destinationAccountId: "b" })],
        "match",
      ),
    ).toEqual([]);
    expect(
      candidates(
        { ...source, kind: "income", accountId: "b" },
        [tx({ kind: "transfer", accountId: "a", destinationAccountId: "b" })],
        "match",
      ),
    ).toHaveLength(1);
  });
  it("exclui canceladas, vinculadas e a origem", () => {
    expect(
      candidates(
        source,
        [
          source,
          tx({ id: "a", status: "cancelled" }),
          tx({ id: "b", reconciliationId: "r" }),
        ],
        "match",
      ),
    ).toEqual([]);
  });
  it("identifica crédito parcial que corresponde a despesa", () => {
    const result = candidates(
      { ...source, kind: "income", amount: 200 },
      [tx({ amount: 1000 })],
      "refund",
    );
    expect(result[0].signals).toContain("crédito e despesa compatíveis");
  });
});
