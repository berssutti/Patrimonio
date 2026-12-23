export type Transaction = {
  id: string;
  date: string;
  description?: string;
  amount: number;
  kind: string;
  accountId: string;
  destinationAccountId?: string;
  invoiceKey?: string;
  installmentNumber?: number;
  importBatchId?: string;
  reconciliationId?: string;
  status?: string;
  refundOf?: string;
};
export type Candidate = {
  transaction: Transaction;
  confidence: "Alta" | "Média" | "Baixa";
  signals: string[];
};
export function candidates(
  source: Transaction | undefined,
  transactions: Transaction[],
  kind: string,
  accounts: { id: string; currency?: string }[] = [],
): Candidate[] {
  if (!source) return [];
  const accountCurrency = new Map(
    accounts.map((a) => [a.id, a.currency || "BRL"]),
  );
  const refunded = new Map<string, number>();
  for (const t of transactions)
    if (t.refundOf && t.status !== "cancelled")
      refunded.set(t.refundOf, (refunded.get(t.refundOf) || 0) + t.amount);
  return transactions
    .filter(
      (t) =>
        t.id !== source.id &&
        (!t.reconciliationId || kind === "refund") &&
        t.status !== "cancelled",
    )
    .map((t) => {
      const sameAmount = t.amount === source.amount;
      const sameAccount =
        t.kind === "transfer"
          ? source.kind === "expense"
            ? t.accountId === source.accountId
            : t.destinationAccountId === source.accountId
          : t.accountId === source.accountId;
      const sameCurrency =
        (accountCurrency.get(source.accountId) || "BRL") ===
        (accountCurrency.get(t.accountId) || "BRL");
      const compatible =
        kind === "refund"
          ? source.kind === "income" &&
            t.kind === "expense" &&
            t.status !== "planned" &&
            source.accountId === t.accountId &&
            source.amount <= t.amount - (refunded.get(t.id) || 0) &&
            source.date >= t.date
          : kind === "transfer"
            ? sameCurrency &&
              sameAmount &&
              t.accountId !== source.accountId &&
              ((source.kind === "income" && t.kind === "expense") ||
                (source.kind === "expense" && t.kind === "income"))
            : sameAccount &&
              sameAmount &&
              sameCurrency &&
              (source.kind === t.kind ||
                (source.kind === "expense" &&
                  ["transfer", "investment_contribution"].includes(t.kind)) ||
                (source.kind === "income" &&
                  ["transfer", "investment_redemption"].includes(t.kind)));
      if (!compatible) return null;
      const days =
        Math.abs(Date.parse(source.date) - Date.parse(t.date)) / 86400000;
      const signals: string[] = [];
      if (sameAmount) signals.push("mesmo valor");
      if (kind === "refund" && compatible)
        signals.push("crédito e despesa compatíveis");
      if (Number.isFinite(days) && days <= 3) signals.push("datas próximas");
      if (kind === "transfer" && compatible)
        signals.push("entrada e saída em contas diferentes");
      if (t.invoiceKey) signals.push("pagamento de fatura");
      if (t.installmentNumber) signals.push("parcela");
      if (t.kind === "investment_contribution") signals.push("aporte");
      if (t.kind === "investment_redemption") signals.push("resgate");
      const score =
        (compatible ? 2 : 0) + (sameAmount ? 2 : 0) + (days <= 3 ? 1 : 0);
      return {
        transaction: t,
        confidence: (score >= 5
          ? "Alta"
          : score >= 4
            ? "Média"
            : "Baixa") as Candidate["confidence"],
        signals,
        score,
      };
    })
    .filter((x): x is NonNullable<typeof x> => x !== null)
    .sort(
      (a, b) =>
        b.score - a.score ||
        a.transaction.date.localeCompare(b.transaction.date),
    );
}
