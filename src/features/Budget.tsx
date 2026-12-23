import "./budget.css";
import React, { useState } from "react";
import {
  ChevronLeft,
  ChevronRight,
  ClipboardList,
  Pencil,
  Save,
  Trash2,
} from "lucide-react";
import { cents as toCents, localDate } from "../values";
import { NumericInput } from "../numeric";
import {
  Badge,
  EmptyState,
  Money,
  ProgressBar,
  TableWrap,
  formatMonth as formatMonthExt,
  useConfirm,
} from "../ui";
import { Alert, useSnackbar } from "../components/Snackbar";

/*
 * Contrato esperado do snapshot (leitura tolerante):
 * - snapshot.budgets: [{ id, month: "YYYY-MM", categoryId, amount }] (amount em centavos)
 * - snapshot.categories: [{ id, name, kind: "income" | "expense" }]
 * - snapshot.budgetReport: comparativo já calculado pelo backend —
 *   {
 *     month?: "YYYY-MM", partial?: boolean, warnings?: string[],
 *     totals?: { plannedIncome, plannedExpense, actualIncome, actualExpense },
 *     rows?: [{ month?, categoryId?, categoryName?, kind?, planned, actual, partial? }]
 *   }
 *   (valores em centavos; o realizado do backend exclui pagamentos de fatura
 *   e aportes de investimento. Sinônimos aceitos: plannedAmount/budgeted/forecast
 *   e realized/realizedAmount/actualAmount.)
 * - Sem budgetReport, o realizado não é calculado aqui: a UI exibe a ausência.
 * - Escrita: execute({ type: "put", collection: "budgets", item }) e
 *   execute({ type: "delete", collection: "budgets", id }).
 */
type Item = Record<string, any>;
type Kind = "income" | "expense";
export type BudgetItem = {
  id: string;
  month: string;
  categoryId: string;
  amount: number;
};
export type BudgetReportTotals = {
  plannedIncome?: number;
  plannedExpense?: number;
  actualIncome?: number;
  actualExpense?: number;
  partial?: boolean;
};
export type BudgetReportRow = {
  month: string;
  categoryId: string;
  categoryName?: string;
  kind?: Kind;
  planned: number;
  hasPlanned: boolean;
  actual: number;
  hasActual: boolean;
  partial: boolean;
};
type BudgetRow = {
  key: string;
  month: string;
  categoryId: string;
  categoryName: string;
  reportName?: string;
  kind: Kind;
  kindKnown: boolean;
  planned: number;
  actual: number | null;
  partial: boolean;
  budgetIds: string[];
};

function monthOf(value: unknown): string {
  const match = String(value ?? "").match(/^\d{4}-(?:0[1-9]|1[0-2])/);
  return match ? match[0] : "";
}
function isRecord(v: unknown): v is Item {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}
function asArray(v: unknown): Item[] {
  return Array.isArray(v) ? v.filter(isRecord) : [];
}
function num(v: unknown): number | null {
  if (v == null || v === "") return null;
  const n = Number(v);
  return Number.isFinite(n) ? n : null;
}
function pickNum(obj: Item, keys: string[]): number | null {
  for (const key of keys) {
    const n = num(obj[key]);
    if (n != null) return n;
  }
  return null;
}
function normalizeKind(value: unknown): Kind | undefined {
  const v = String(value ?? "")
    .trim()
    .toLowerCase();
  if (v === "income" || v.includes("receita") || v.includes("income"))
    return "income";
  if (v === "expense" || v.includes("despesa") || v.includes("expense"))
    return "expense";
  return undefined;
}
function shiftMonth(month: string, delta: number): string {
  const base = monthOf(month) || localDate().slice(0, 7);
  const [y, m] = base.split("-").map(Number);
  const d = new Date(y, m - 1 + delta, 1);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
}
function newId(): string {
  const c = (globalThis as any).crypto;
  if (c?.randomUUID) return c.randomUUID();
  return `${Date.now()}-${Math.random().toString(36).slice(2)}`;
}
function errorMessage(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

function reportRaw(snapshot: Item): unknown {
  return (
    snapshot.budgetReport ??
    snapshot.budgetSummary ??
    snapshot.budgetsReport ??
    null
  );
}

function parseBudgets(snapshot: Item): BudgetItem[] {
  const report = reportRaw(snapshot);
  const sources: unknown[] = [snapshot.budgets, snapshot.budget];
  if (isRecord(report)) {
    sources.push(report.budgets);
    sources.push(
      asArray(report.items).filter(
        (i) => !("actual" in i) && !("realized" in i) && !("actualAmount" in i),
      ),
    );
  }
  const seen = new Set<string>();
  const budgets: BudgetItem[] = [];
  for (const source of sources) {
    for (const item of asArray(source)) {
      const month = monthOf(item.month ?? item.referenceMonth ?? item.date);
      if (!month) continue;
      const categoryId = String(
        item.categoryId ??
          item.category_id ??
          (isRecord(item.category) ? item.category.id : "") ??
          "",
      );
      const amount =
        pickNum(item, [
          "amount",
          "plannedAmount",
          "planned",
          "budgetAmount",
          "value",
        ]) ?? 0;
      const id = String(item.id ?? `${month}:${categoryId}`);
      const dedupeKey = `${id}|${month}|${categoryId}|${amount}`;
      if (seen.has(dedupeKey)) continue;
      seen.add(dedupeKey);
      budgets.push({ id, month, categoryId, amount });
    }
  }
  return budgets;
}

function totalsFrom(obj: Item): BudgetReportTotals {
  const income = isRecord(obj.income) ? obj.income : {};
  const expense = isRecord(obj.expense) ? obj.expense : {};
  const plannedIncome =
    pickNum(obj, [
      "plannedIncome",
      "incomePlanned",
      "plannedIncomes",
      "forecastIncome",
      "incomeForecast",
    ]) ?? pickNum(income, ["planned", "plannedAmount", "forecast", "budgeted"]);
  const actualIncome =
    pickNum(obj, [
      "actualIncome",
      "incomeActual",
      "realizedIncome",
      "incomeRealized",
      "receivedIncome",
    ]) ??
    pickNum(income, [
      "actual",
      "realized",
      "actualAmount",
      "realizedAmount",
      "received",
    ]);
  const plannedExpense =
    pickNum(obj, [
      "plannedExpense",
      "expensePlanned",
      "plannedExpenses",
      "forecastExpense",
      "expenseForecast",
    ]) ??
    pickNum(expense, ["planned", "plannedAmount", "forecast", "budgeted"]);
  const actualExpense =
    pickNum(obj, [
      "actualExpense",
      "expenseActual",
      "realizedExpense",
      "expenseRealized",
      "spentExpense",
    ]) ??
    pickNum(expense, [
      "actual",
      "realized",
      "actualAmount",
      "realizedAmount",
      "spent",
    ]);
  const totals: BudgetReportTotals = {};
  if (plannedIncome != null) totals.plannedIncome = plannedIncome;
  if (actualIncome != null) totals.actualIncome = actualIncome;
  if (plannedExpense != null) totals.plannedExpense = plannedExpense;
  if (actualExpense != null) totals.actualExpense = actualExpense;
  return totals;
}
function mergeTotals(
  primary: BudgetReportTotals,
  fallback: BudgetReportTotals,
): BudgetReportTotals {
  return {
    plannedIncome: primary.plannedIncome ?? fallback.plannedIncome,
    plannedExpense: primary.plannedExpense ?? fallback.plannedExpense,
    actualIncome: primary.actualIncome ?? fallback.actualIncome,
    actualExpense: primary.actualExpense ?? fallback.actualExpense,
  };
}
function hasTotals(t: BudgetReportTotals): boolean {
  return Object.values(t).some((v) => v != null);
}

function parseReportRow(
  row: Item,
  defaultMonth: string,
): BudgetReportRow | null {
  const nestedCategory = isRecord(row.category) ? row.category : {};
  let planned = pickNum(row, [
    "planned",
    "plannedAmount",
    "budgeted",
    "budget",
    "forecast",
    "plannedCents",
  ]);
  const actual = pickNum(row, [
    "actual",
    "actualAmount",
    "realized",
    "realizedAmount",
    "received",
    "spent",
  ]);
  if (planned == null)
    planned = pickNum(row, ["amount", "amountPlanned", "value"]);
  const categoryName =
    (typeof row.categoryName === "string" && row.categoryName) ||
    (typeof nestedCategory.name === "string" && nestedCategory.name) ||
    (typeof row.category === "string" && row.category) ||
    (typeof row.name === "string" && row.name) ||
    undefined;
  return {
    month: monthOf(row.month) || defaultMonth,
    categoryId: String(
      row.categoryId ?? row.category_id ?? nestedCategory.id ?? "",
    ),
    categoryName,
    kind: normalizeKind(row.kind ?? row.type ?? nestedCategory.kind),
    planned: planned ?? 0,
    hasPlanned: planned != null,
    actual: actual ?? 0,
    hasActual: actual != null,
    partial: row.partial === true,
  };
}

type ParsedReport = {
  present: boolean;
  rows: BudgetReportRow[];
  totals: BudgetReportTotals;
  totalsByMonth: Record<string, BudgetReportTotals>;
  month: string;
  partial?: boolean;
  warnings: string[];
};
function parseReport(snapshot: Item): ParsedReport {
  const raw = reportRaw(snapshot);
  const empty: ParsedReport = {
    present: raw != null,
    rows: [],
    totals: {},
    totalsByMonth: {},
    month: "",
    warnings: [],
  };
  if (Array.isArray(raw)) {
    const rows = asArray(raw)
      .map((r) => parseReportRow(r, ""))
      .filter((r): r is BudgetReportRow => r != null);
    const months = [...new Set(rows.map((r) => r.month).filter(Boolean))];
    return {
      ...empty,
      present: true,
      rows,
      month: months.length === 1 ? months[0] : "",
    };
  }
  if (!isRecord(raw)) return empty;

  const rows: BudgetReportRow[] = [];
  const totalsByMonth: Record<string, BudgetReportTotals> = {};
  const monthObjects = asArray(raw.months);
  for (const entry of monthObjects) {
    const m = monthOf(entry.month);
    if (m)
      totalsByMonth[m] = mergeTotals(
        totalsFrom(isRecord(entry.totals) ? entry.totals : entry),
        totalsFrom(entry),
      );
    for (const row of asArray(entry.categories ?? entry.rows ?? entry.items)) {
      const parsed = parseReportRow(row, m);
      if (parsed) rows.push(parsed);
    }
  }
  const rowsRaw = raw.rows ?? raw.categories ?? raw.items ?? raw.entries;
  if (Array.isArray(rowsRaw)) {
    for (const row of asArray(rowsRaw)) {
      const parsed = parseReportRow(row, monthOf(raw.month));
      if (parsed) rows.push(parsed);
    }
  }
  const byCategory = isRecord(raw.byCategory)
    ? raw.byCategory
    : isRecord(raw.byCategoryId)
      ? raw.byCategoryId
      : null;
  if (byCategory) {
    for (const [categoryId, value] of Object.entries(byCategory)) {
      if (!isRecord(value)) continue;
      const parsed = parseReportRow(
        { ...value, categoryId: value.categoryId ?? categoryId },
        monthOf(raw.month),
      );
      if (parsed) rows.push(parsed);
    }
  }
  if (isRecord(raw.totalsByMonth)) {
    for (const [m, value] of Object.entries(raw.totalsByMonth)) {
      const month = monthOf(m);
      if (month && isRecord(value))
        totalsByMonth[month] = {
          ...totalsFrom(value),
          partial: value.partial === true,
        };
    }
  }

  const totals = mergeTotals(
    totalsFrom(
      isRecord(raw.totals)
        ? raw.totals
        : isRecord(raw.summary)
          ? raw.summary
          : {},
    ),
    totalsFrom(raw),
  );
  const distinctMonths = [...new Set(rows.map((r) => r.month).filter(Boolean))];
  const warnings: string[] = [];
  if (Array.isArray(raw.warnings)) {
    for (const w of raw.warnings) {
      if (typeof w === "string" && w) warnings.push(w);
      else if (isRecord(w)) {
        const text = String(w.message ?? w.text ?? w.label ?? "");
        if (text) warnings.push(text);
      }
    }
  }
  if (typeof raw.warning === "string" && raw.warning)
    warnings.push(raw.warning);
  return {
    present: true,
    rows,
    totals,
    totalsByMonth,
    month:
      monthOf(raw.month) ||
      (Object.keys(totalsByMonth).length === 0 && distinctMonths.length === 1
        ? distinctMonths[0]
        : ""),
    partial:
      typeof raw.partial === "boolean"
        ? raw.partial
        : typeof raw.isPartial === "boolean"
          ? raw.isPartial
          : undefined,
    warnings,
  };
}

function statusFor(row: BudgetRow): {
  text: string;
  tone: "over" | "under" | "ok" | "none";
} {
  if (row.actual == null) return { text: "Sem realizado", tone: "none" };
  if (row.planned <= 0)
    return { text: row.actual > 0 ? "Sem plano" : "Sem dados", tone: "none" };
  if (row.actual === row.planned) return { text: "No plano", tone: "ok" };
  if (row.kind === "expense") {
    return row.actual > row.planned
      ? { text: "Acima do plano", tone: "over" }
      : { text: "Dentro do plano", tone: "ok" };
  }
  return row.actual > row.planned
    ? { text: "Acima do plano", tone: "ok" }
    : { text: "Abaixo do plano", tone: "under" };
}

export function Budget({
  state,
  snapshot: snapshotProp,
  execute,
  initialMonth: initialMonthProp,
}: {
  state?: Item;
  snapshot?: Item;
  execute: (action: any) => Promise<void>;
  /** Mês inicial do filtro (ex.: evidência de relatório proativo, 6D). */
  initialMonth?: string;
}) {
  const snapshot: Item = snapshotProp ?? state ?? {};
  const categories: Item[] = asArray(snapshot.categories);
  const categoryById = new Map(categories.map((c) => [String(c.id), c]));
  const budgets = parseBudgets(snapshot);
  const report = parseReport(snapshot);

  const currentMonth = localDate().slice(0, 7);
  const knownMonths = new Set<string>([
    ...budgets.map((b) => b.month),
    ...report.rows.map((r) => r.month).filter(Boolean),
  ]);
  const initialMonth =
    monthOf(initialMonthProp) ||
    monthOf(report.month) ||
    (knownMonths.has(currentMonth)
      ? currentMonth
      : knownMonths.size
        ? [...knownMonths].sort().pop()!
        : currentMonth);

  const [monthFilter, setMonthFilter] = useState(initialMonth);
  const [formMonth, setFormMonth] = useState(initialMonth);
  const [formCategory, setFormCategory] = useState("");
  const [formAmount, setFormAmount] = useState("");
  const [formVisibility, setFormVisibility] = useState("joint");
  const [editingId, setEditingId] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const { confirm, confirmDialog } = useConfirm();
  const snackbar = useSnackbar();

  // Planejado vem dos itens de `budgets`; realizado só do budgetReport do snapshot.
  const rowMap = new Map<string, BudgetRow>();
  const ensureRow = (
    month: string,
    categoryId: string,
    kind: Kind,
    kindKnown: boolean,
  ): BudgetRow => {
    const key = `${month}|${categoryId}|${kind}`;
    const existing = rowMap.get(key);
    if (existing) return existing;
    const row: BudgetRow = {
      key,
      month,
      categoryId,
      categoryName: "",
      kind,
      kindKnown,
      planned: 0,
      actual: null,
      partial: false,
      budgetIds: [],
    };
    rowMap.set(key, row);
    return row;
  };
  for (const budget of budgets) {
    if (monthFilter && budget.month !== monthFilter) continue;
    const categoryKind = normalizeKind(
      categoryById.get(budget.categoryId)?.kind,
    );
    const row = ensureRow(
      budget.month,
      budget.categoryId,
      categoryKind ?? "expense",
      Boolean(categoryKind),
    );
    row.planned += budget.amount;
    if (!row.budgetIds.includes(budget.id)) row.budgetIds.push(budget.id);
  }

  // Linhas do budgetReport (já sem pagamentos de fatura e aportes) são a fonte do realizado.
  for (const reportRow of report.rows) {
    if (monthFilter && reportRow.month && reportRow.month !== monthFilter)
      continue;
    const month = reportRow.month || monthFilter || currentMonth;
    let row: BudgetRow | undefined;
    if (reportRow.categoryId && reportRow.kind) {
      row = rowMap.get(`${month}|${reportRow.categoryId}|${reportRow.kind}`);
    }
    if (!row && reportRow.categoryId) {
      row = [...rowMap.values()].find(
        (r) => r.month === month && r.categoryId === reportRow.categoryId,
      );
    }
    if (!row && !reportRow.categoryId && reportRow.categoryName) {
      row = [...rowMap.values()].find(
        (r) =>
          r.month === month &&
          categoryById.get(r.categoryId)?.name === reportRow.categoryName,
      );
    }
    if (!row) {
      const categoryKind = normalizeKind(
        categoryById.get(reportRow.categoryId)?.kind,
      );
      const kind = reportRow.kind ?? categoryKind ?? "expense";
      row = ensureRow(
        month,
        reportRow.categoryId,
        kind,
        Boolean(reportRow.kind ?? categoryKind),
      );
    }
    if (reportRow.hasPlanned) row.planned = reportRow.planned;
    if (reportRow.hasActual) row.actual = reportRow.actual;
    if (reportRow.kind) {
      row.kind = reportRow.kind;
      row.kindKnown = true;
    }
    if (reportRow.categoryName) row.reportName = reportRow.categoryName;
    row.partial = row.partial || reportRow.partial;
  }

  const rows: BudgetRow[] = [...rowMap.values()]
    .map((row) => ({
      ...row,
      categoryName:
        String(categoryById.get(row.categoryId)?.name || "") ||
        row.reportName ||
        (row.categoryId ? "Categoria não cadastrada" : "Sem categoria"),
    }))
    .sort((a, b) =>
      a.month === b.month
        ? a.categoryName.localeCompare(b.categoryName) ||
          a.kind.localeCompare(b.kind)
        : b.month.localeCompare(a.month),
    );

  const plannedOf = (kind: Kind) =>
    rows.filter((r) => r.kind === kind).reduce((s, r) => s + r.planned, 0);
  const actualOf = (kind: Kind): number | null => {
    const known = rows.filter((r) => r.kind === kind && r.actual != null);
    return known.length
      ? known.reduce((s, r) => s + (r.actual as number), 0)
      : null;
  };
  const localTotals = {
    plannedIncome: plannedOf("income"),
    plannedExpense: plannedOf("expense"),
    actualIncome: actualOf("income"),
    actualExpense: actualOf("expense"),
  };

  let reportTotals: BudgetReportTotals | undefined;
  if (monthFilter) {
    reportTotals =
      report.totalsByMonth[monthFilter] ??
      (report.month === monthFilter && hasTotals(report.totals)
        ? report.totals
        : undefined);
  } else if (Object.keys(report.totalsByMonth).length) {
    const summed: BudgetReportTotals = {};
    (Object.keys(localTotals) as (keyof typeof localTotals)[]).forEach(
      (field) => {
        const values = Object.values(report.totalsByMonth)
          .map((t) => t[field])
          .filter((v): v is number => v != null);
        if (values.length) summed[field] = values.reduce((a, b) => a + b, 0);
      },
    );
    reportTotals = summed;
  }
  const totals = {
    plannedIncome: reportTotals?.plannedIncome ?? localTotals.plannedIncome,
    plannedExpense: reportTotals?.plannedExpense ?? localTotals.plannedExpense,
    actualIncome: reportTotals?.actualIncome ?? localTotals.actualIncome,
    actualExpense: reportTotals?.actualExpense ?? localTotals.actualExpense,
  };

  const warnings: string[] = [];
  const pushWarning = (text: string) => {
    if (text && !warnings.includes(text)) warnings.push(text);
  };
  const monthPartial = monthFilter
    ? (report.month === monthFilter && report.partial === true) ||
      report.totalsByMonth[monthFilter]?.partial === true
    : report.partial === true;
  const anyPartial = monthPartial || rows.some((r) => r.partial);
  if (anyPartial)
    pushWarning("Totais parciais: faltam cotações para algumas movimentações.");
  report.warnings.forEach(pushWarning);
  const hasActualData =
    totals.actualIncome != null || totals.actualExpense != null;
  if (!report.present) {
    pushWarning(
      "Relatório de orçamento (budgetReport) indisponível no snapshot; o realizado não é calculado aqui.",
    );
  } else if (!hasActualData) {
    pushWarning(
      "O relatório do orçamento não trouxe valores realizados para este período.",
    );
  }
  if (rows.some((r) => r.categoryId && !categoryById.has(r.categoryId))) {
    pushWarning(
      "Há lançamentos sem categoria cadastrada; eles aparecem como “Categoria não cadastrada”.",
    );
  }

  function applyMonth(value: string) {
    const month = monthOf(value);
    setMonthFilter(month);
    if (!editingId) setFormMonth(month || currentMonth);
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setError("");
    // Validação local: erro contextual junto ao formulário (não Snackbar).
    if (!monthOf(formMonth)) {
      setError("Informe o mês do orçamento.");
      return;
    }
    if (!formCategory) {
      setError("Selecione uma categoria.");
      return;
    }
    let amount: number;
    try {
      amount = toCents(formAmount);
    } catch (err) {
      setError(errorMessage(err));
      return;
    }
    if (amount < 0) {
      setError("O valor planejado não pode ser negativo.");
      return;
    }
    const existing = budgets.find(
      (b) => b.month === formMonth && b.categoryId === formCategory,
    );
    const id = existing?.id || editingId || newId();
    const previous = (budgets as Item[]).find((b) => b.id === id);
    const previousVisibility = String(previous?.visibility || "joint");
    const wasEditing = Boolean(editingId || existing);
    const token = snackbar.getSessionToken();
    setBusy(true);
    try {
      await execute({
        type: "put",
        collection: "budgets",
        item: {
          id,
          month: formMonth,
          categoryId: formCategory,
          amount,
          ...(formVisibility !== "joint" || previousVisibility !== "joint"
            ? { visibility: formVisibility }
            : {}),
        },
      });
      setFormAmount("");
      setFormVisibility("joint");
      setEditingId("");
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success(wasEditing ? "Orçamento atualizado." : "Orçamento salvo.", {
          key: "budget.save",
        });
      }
    } catch {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error("Não foi possível salvar o orçamento.", {
          key: "budget.save",
        });
      }
    } finally {
      setBusy(false);
    }
  }

  function startEdit(row: BudgetRow) {
    setError("");
    setEditingId(row.budgetIds[0] || "");
    setFormMonth(row.month);
    setFormCategory(row.categoryId);
    setFormAmount(String(row.planned / 100));
    const budget = (budgets as Item[]).find(
      (b) => b.id === (row.budgetIds[0] || ""),
    );
    setFormVisibility(String(budget?.visibility || "joint"));
  }
  function cancelEdit() {
    setEditingId("");
    setFormAmount("");
    setFormCategory("");
    setFormVisibility("joint");
    setError("");
  }
  async function remove(row: BudgetRow) {
    if (!row.budgetIds.length) return;
    const token = snackbar.getSessionToken();
    const accepted = await confirm({
      title: "Excluir orçamento",
      message: `Deseja excluir o orçamento de ${row.categoryName} em ${row.month}?`,
      confirmLabel: "Excluir",
      cancelLabel: "Cancelar",
      tone: "danger",
    });
    if (!accepted || !snackbar.isSessionCurrent(token)) return;
    try {
      setError("");
      setBusy(true);
      for (const id of row.budgetIds) {
        await execute({ type: "delete", collection: "budgets", id });
      }
      if (editingId && row.budgetIds.includes(editingId)) cancelEdit();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Orçamento excluído.", { key: "budget.delete" });
      }
    } catch {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error("Não foi possível excluir o orçamento.", {
          key: "budget.delete",
        });
      }
    } finally {
      setBusy(false);
    }
  }

  const plannedResult = totals.plannedIncome - totals.plannedExpense;
  const actualResult =
    totals.actualIncome != null && totals.actualExpense != null
      ? totals.actualIncome - totals.actualExpense
      : null;

  return (
    <>
      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h2>Orçamento mensal</h2>
            <p className="subtitle">
              Planejamento por mês e categoria, comparado ao realizado.
            </p>
          </div>
          <div className="budget-nav">
            <div className="toolbar budget-filters">
              <button
                type="button"
                className="icon-button budget-month-nav"
                aria-label="Mês anterior"
                title="Mês anterior"
                onClick={() => applyMonth(shiftMonth(monthFilter, -1))}
              >
                <ChevronLeft size={18} aria-hidden="true" />
              </button>
              <label className="field budget-month-field">
                <span>Mês</span>
                <input
                  type="month"
                  aria-label="Filtrar por mês"
                  value={monthFilter}
                  onChange={(e) => applyMonth(e.target.value)}
                />
              </label>
              <button
                type="button"
                className="icon-button budget-month-nav"
                aria-label="Mês seguinte"
                title="Mês seguinte"
                onClick={() => applyMonth(shiftMonth(monthFilter, 1))}
              >
                <ChevronRight size={18} aria-hidden="true" />
              </button>
            </div>
            {monthFilter && (
              <strong className="budget-current-month">
                {formatMonthExt(monthFilter)}
              </strong>
            )}
          </div>
        </div>
        {warnings.map((warning) => (
          <Alert
            variant="warning"
            role="alert"
            message={warning}
            key={warning}
          />
        ))}
        <div className="budget-summary-cards" aria-label="Resumo do mês">
          {[
            {
              label: "Receitas",
              planned: totals.plannedIncome,
              actual: totals.actualIncome,
            },
            {
              label: "Despesas",
              planned: totals.plannedExpense,
              actual: totals.actualExpense,
            },
            {
              label: "Resultado",
              planned: plannedResult,
              actual: actualResult,
              emphasis: true,
            },
          ].map((item) => (
            <section
              className={
                "card budget-summary-card" +
                (item.emphasis ? " budget-summary-card--result" : "")
              }
              key={item.label}
              aria-label={item.label}
            >
              <div className="metric-label">
                {item.emphasis ? <strong>{item.label}</strong> : item.label}
              </div>
              <dl className="budget-kpi-rows">
                <div>
                  <dt>Planejado</dt>
                  <dd>
                    <Money value={item.planned} />
                  </dd>
                </div>
                <div>
                  <dt>Realizado</dt>
                  <dd>
                    <Money value={item.actual} />
                  </dd>
                </div>
                <div>
                  <dt>Diferença (realizado − planejado)</dt>
                  <dd>
                    {item.actual == null ? (
                      <span className="money money--empty">—</span>
                    ) : (
                      <Money value={item.actual - item.planned} />
                    )}
                  </dd>
                </div>
              </dl>
            </section>
          ))}
        </div>
      </div>

      <div className="card section-space budget-form-card">
        <div className="panel-head">
          <div>
            <h2>{editingId ? "Editar ajuste" : "Novo ajuste"}</h2>
            <p className="subtitle">
              Defina ou ajuste o valor planejado para um mês e uma categoria.
            </p>
          </div>
        </div>
        <form onSubmit={submit} className="budget-form">
          <div className="form-grid budget-form-grid">
            <label className="field">
              <span>Mês do orçamento</span>
              <input
                type="month"
                required
                value={formMonth}
                onChange={(e) => setFormMonth(e.target.value)}
              />
            </label>
            <label className="field">
              <span>Categoria</span>
              <select
                required
                value={formCategory}
                onChange={(e) => setFormCategory(e.target.value)}
              >
                <option value="">Selecione uma categoria</option>
                {formCategory && !categoryById.has(formCategory) && (
                  <option value={formCategory}>Categoria não cadastrada</option>
                )}
                {categories.map((c) => (
                  <option key={String(c.id)} value={String(c.id)}>
                    {String(c.name || c.id)}
                  </option>
                ))}
              </select>
            </label>
            <label className="field">
              <span>Valor planejado (R$)</span>
              <NumericInput
                format="money"
                currency="BRL"
                required
                min={0}
                step="0.01"
                value={formAmount}
                onChange={setFormAmount}
              />
            </label>
            <label className="field">
              <span>Visibilidade</span>
              <select
                value={formVisibility}
                onChange={(e) => setFormVisibility(e.target.value)}
              >
                <option value="joint">Conjunta (todos gerenciam)</option>
                <option value="shared">Compartilhada (somente leitura)</option>
                <option value="aggregate">Agregada (somente totais)</option>
                <option value="private">Privada (somente titular)</option>
              </select>
            </label>
          </div>
          {!categories.length && (
            <p className="subtitle">
              Cadastre uma categoria para definir o orçamento.
            </p>
          )}
          {error && <Alert variant="error" message={error} />}
          <div className="actions budget-form-actions">
            <button className="button" disabled={busy || !categories.length}>
              <Save size={16} aria-hidden="true" />
              <span>Salvar ajuste</span>
            </button>
            {editingId && (
              <button
                type="button"
                className="button secondary"
                onClick={cancelEdit}
              >
                Cancelar edição
              </button>
            )}
          </div>
        </form>
      </div>

      <div className="card section-space">
        <div className="panel-head">
          <div>
            <h2>Planejado vs realizado</h2>
            <p className="subtitle">
              {monthFilter ? monthFilter : "Todos os meses"}
              {anyPartial ? " · dados parciais" : ""}
            </p>
          </div>
        </div>
        {rows.length ? (
          <TableWrap className="budget-table-wrap">
            <table className="list budget-table">
              <thead>
                <tr className="budget-head-group">
                  <th rowSpan={2}>Categoria</th>
                  {!monthFilter && <th rowSpan={2}>Mês</th>}
                  <th rowSpan={2}>Tipo</th>
                  <th colSpan={3} className="budget-head-center">
                    Valores
                  </th>
                  <th colSpan={2} className="budget-head-center">
                    Execução
                  </th>
                  <th rowSpan={2}>Ações</th>
                </tr>
                <tr>
                  <th className="budget-num">Planejado</th>
                  <th className="budget-num">Realizado</th>
                  <th className="budget-num">Diferença</th>
                  <th className="budget-num">% do planejado</th>
                  <th>Situação</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((row) => {
                  const status = statusFor(row);
                  const percent =
                    row.actual != null && row.planned > 0 && !row.partial
                      ? Math.round((row.actual / row.planned) * 100)
                      : null;
                  const barWidth =
                    row.actual == null || row.planned <= 0
                      ? row.actual && row.actual > 0
                        ? 100
                        : 0
                      : Math.min(
                          100,
                          Math.max(0, (row.actual / row.planned) * 100),
                        );
                  const badgeTone =
                    status.tone === "ok"
                      ? "positive"
                      : status.tone === "over"
                        ? "negative"
                        : status.tone === "under"
                          ? "warning"
                          : "neutral";
                  return (
                    <tr key={row.key}>
                      <td>
                        <span className="cell-primary">{row.categoryName}</span>
                        {row.partial && (
                          <span className="cell-sub">parcial</span>
                        )}
                      </td>
                      {!monthFilter && <td>{row.month}</td>}
                      <td>
                        {row.kindKnown
                          ? row.kind === "income"
                            ? "Receita"
                            : "Despesa"
                          : "Não informado"}
                      </td>
                      <td className="budget-num">
                        <Money value={row.planned} />
                      </td>
                      <td className="budget-num">
                        <Money value={row.actual} />
                      </td>
                      <td className="budget-num">
                        {row.actual == null ? (
                          <span className="money money--empty">—</span>
                        ) : (
                          <Money value={row.actual - row.planned} />
                        )}
                      </td>
                      <td className="budget-num">
                        {percent == null ? "—" : `${percent}%`}
                      </td>
                      <td>
                        <div className="budget-status-cell">
                          <Badge tone={badgeTone}>{status.text}</Badge>
                          {row.actual != null && !row.partial && (
                            <ProgressBar
                              className="chart-sensitive budget-progress"
                              value={barWidth}
                              max={100}
                              tone={
                                status.tone === "over"
                                  ? "negative"
                                  : status.tone === "under"
                                    ? "warning"
                                    : "positive"
                              }
                              label={
                                percent == null
                                  ? status.text
                                  : `${status.text}: ${percent}% do planejado`
                              }
                            />
                          )}
                        </div>
                      </td>
                      <td>
                        <div className="table-actions">
                          <button
                            type="button"
                            className="icon-button"
                            aria-label={`Ajustar orçamento de ${row.categoryName}`}
                            title="Ajustar"
                            onClick={() => startEdit(row)}
                          >
                            <Pencil size={15} aria-hidden="true" />
                            Ajustar
                          </button>
                          {row.budgetIds.length > 0 && (
                            <button
                              type="button"
                              className="icon-button danger"
                              aria-label={`Excluir orçamento de ${row.categoryName}`}
                              title="Excluir orçamento"
                              onClick={() => void remove(row)}
                            >
                              <Trash2 size={16} aria-hidden="true" />
                            </button>
                          )}
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </TableWrap>
        ) : (
          <EmptyState
            icon={<ClipboardList size={22} aria-hidden="true" />}
            title="Nenhum orçamento para este período"
          >
            Use o formulário de ajuste para planejar um mês e uma categoria.
          </EmptyState>
        )}
        {rows.some((r) => r.partial) && (
          <p className="muted section-space">
            Percentuais ocultos nos itens com dados parciais.
          </p>
        )}
      </div>
      {confirmDialog}
    </>
  );
}

export default Budget;
