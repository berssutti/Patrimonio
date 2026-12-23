type Movement = {
  kind: string;
  amountBrl?: number | null;
  categoryId?: string;
  date: string;
  status?: string;
};
export function reportTotals(
  rows: Movement[],
  categories: { id: string; name: string }[],
) {
  const labels = new Map(categories.map((c) => [c.id, c.name]));
  const byCategory = new Map<string, number>();
  const months: Record<string, { income: number; expense: number }> = {};
  let income = 0,
    expense = 0,
    partial = false;
  for (const t of rows) {
    if (
      !["income", "expense", "refund"].includes(t.kind) ||
      ["cancelled", "planned"].includes(t.status ?? "")
    )
      continue;
    if (t.amountBrl == null) {
      partial = true;
      continue;
    }
    const m = t.date.slice(0, 7);
    const month = (months[m] ??= { income: 0, expense: 0 });
    if (t.kind === "income") {
      income += t.amountBrl;
      month.income += t.amountBrl;
      continue;
    }
    const value = t.kind === "refund" ? -t.amountBrl : t.amountBrl;
    const name = labels.get(t.categoryId ?? "") ?? "Sem categoria";
    expense += value;
    month.expense += value;
    byCategory.set(name, (byCategory.get(name) ?? 0) + value);
  }
  return {
    income,
    expense,
    partial,
    months,
    sums: Object.fromEntries(byCategory),
  };
}
