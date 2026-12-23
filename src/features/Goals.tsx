import "./goals.css";
import { cents as toCents } from "../values";
import React, { useState } from "react";
import {
  Layers,
  Pencil,
  Plus,
  Target,
  Trash2,
  TrendingUp,
  X,
} from "lucide-react";
import { CurrencyField, normalizeCurrencyCode } from "../currency";
import { Alert, useSnackbar } from "../components/Snackbar";
import { NumericInput } from "../numeric";
import {
  Badge,
  EmptyState,
  Money,
  ProgressBar,
  TableWrap,
  formatDate,
  useConfirm,
} from "../ui";

type Item = Record<string, any>;
type SourceType = "account" | "investment";
type Allocation = {
  sourceType: SourceType;
  refId: string;
  amount: number | null;
  raw: Item;
};
type AllocationDraft = {
  sourceType: SourceType;
  refId: string;
  amount: string;
};
type AlertItem = { severity: "error" | "warning" | "info"; message: string };
type DateParts = { year: number; month: number; day: number };

// Financial calculations belong to the Rust engine; the UI only displays
// values sent in the snapshot and shows this when they are absent.
const UNAVAILABLE = "Indisponível até cálculo do motor";

const money = (v: number | null | undefined) =>
  v == null
    ? "—"
    : new Intl.NumberFormat("pt-BR", {
        style: "currency",
        currency: "BRL",
      }).format(v / 100);
const RISK_TOLERANCE_LABELS: Record<string, string> = {
  baixa: "Baixa",
  media: "Média",
  média: "Média",
  alta: "Alta",
};
const LIQUIDITY_NEED_LABELS: Record<string, string> = {
  imediata: "Imediata",
  curta: "Curta",
  media: "Média",
  média: "Média",
  longa: "Longa",
};
const CORRECTION_LABELS: Record<string, string> = {
  none: "Sem correção",
  nenhum: "Sem correção",
  ipca: "IPCA",
  custom: "Personalizado",
};
const moneyInput = (v: number | null | undefined) =>
  v == null ? "" : (v / 100).toFixed(2);
export const percentInput = (bps: number | null | undefined) =>
  bps == null ? "" : (bps / 100).toFixed(2);
const formatPercent = (value: number | null | undefined) =>
  value == null
    ? "—"
    : new Intl.NumberFormat("pt-BR", {
        style: "percent",
        maximumFractionDigits: 1,
      }).format(value);
const formatAnnualPercent = (bps: number | null | undefined) =>
  bps == null ? "—" : `${formatPercent(bps / 10000)} ao ano`;

function firstValue(item: Item, keys: string[]) {
  for (const key of keys)
    if (item?.[key] !== undefined && item[key] !== null && item[key] !== "")
      return item[key];
  return undefined;
}
function firstNumber(item: Item, keys: string[]): number | null {
  const value = firstValue(item, keys);
  const n = typeof value === "string" ? Number(value) : value;
  return typeof n === "number" && Number.isFinite(n) ? n : null;
}

/**
 * Annual-rate aliases accepted from a future backend snapshot.
 * Keys ending in Bps/BasisPoints are basis points, Percent/Pct are percent
 * numbers, and a bare rate is read as a fraction when |value| <= 1.
 * The UI writes only the canonical *Bps fields documented by this feature.
 */
export function annualBpsFromValue(value: unknown, key = ""): number | null {
  if (value === null || value === undefined || value === "") return null;
  const n = typeof value === "string" ? Number(value) : value;
  if (typeof n !== "number" || !Number.isFinite(n)) return null;
  const lower = key.toLowerCase();
  if (
    lower.includes("bps") ||
    lower.includes("basispoint") ||
    lower.includes("basispontos")
  )
    return Math.round(n);
  if (
    lower.includes("percent") ||
    lower.includes("pct") ||
    lower.includes("porcent")
  )
    return Math.round(n * 100);
  if (Math.abs(n) <= 1) return Math.round(n * 10000);
  if (Math.abs(n) <= 100) return Math.round(n * 100);
  return Math.round(n);
}
function annualBps(item: Item, keys: string[]): number | null {
  for (const key of keys) {
    const bps = annualBpsFromValue(item?.[key], key);
    if (bps != null) return bps;
  }
  return null;
}
export function parsePercentToBps(input: string): number {
  // cents("6.5") === 650, which is exactly 6.50% expressed in basis points.
  return toCents(input);
}

export function parseDateParts(value: unknown): DateParts | null {
  if (typeof value !== "string") return null;
  const match = value.trim().match(/^(\d{4})-(\d{2})-(\d{2})$/);
  if (!match) return null;
  const year = Number(match[1]),
    month = Number(match[2]),
    day = Number(match[3]);
  const date = new Date(Date.UTC(year, month - 1, day));
  return date.getUTCFullYear() === year &&
    date.getUTCMonth() === month - 1 &&
    date.getUTCDate() === day
    ? { year, month, day }
    : null;
}
const RETURN_KEYS = [
  "expectedAnnualReturnBps",
  "expectedReturnBps",
  "annualReturnBps",
  "returnBps",
  "expectedAnnualReturnPercent",
  "expectedReturnPercent",
  "annualReturnPercent",
  "returnPercent",
  "expectedReturnRate",
  "expectedReturn",
  "annualReturnRate",
  "returnRate",
];
const INFLATION_KEYS = [
  "expectedAnnualInflationBps",
  "expectedInflationBps",
  "annualInflationBps",
  "inflationBps",
  "expectedAnnualInflationPercent",
  "expectedInflationPercent",
  "annualInflationPercent",
  "inflationPercent",
  "expectedInflationRate",
  "expectedInflation",
  "annualInflationRate",
  "inflationRate",
  "inflation",
];
const PLANNED_KEYS = [
  "plannedMonthlyContribution",
  "monthlyContributionPlanned",
  "plannedMonthly",
  "monthlyPlannedContribution",
  "plannedMonthlyAmount",
  "monthlyContribution",
];

function normalizeAllocation(raw: Item): Allocation | null {
  if (!raw || typeof raw !== "object") return null;
  const refId = String(
    firstValue(raw, ["investmentId", "accountId", "sourceId", "refId"]) || "",
  );
  const explicitType = String(
    firstValue(raw, ["sourceType", "sourceKind", "kind", "type"]) || "",
  ).toLowerCase();
  const sourceType: SourceType = explicitType.includes("invest")
    ? "investment"
    : explicitType.includes("account") || explicitType.includes("conta")
      ? "account"
      : raw.investmentId
        ? "investment"
        : "account";
  return {
    sourceType,
    refId,
    amount: firstNumber(raw, [
      "amountBrl",
      "brlAmount",
      "amount",
      "allocatedAmount",
      "amountCents",
      "value",
    ]),
    raw,
  };
}

function allocationListsFromState(state: Item, goalId: string, progress: Item) {
  const candidates: Item[] = [];
  for (const key of ["goalAllocations", "goalAllocs", "allocations"]) {
    const list = state?.[key];
    if (Array.isArray(list))
      candidates.push(
        ...list.filter((x: Item) => String(x?.goalId) === String(goalId)),
      );
  }
  if (Array.isArray(progress?.allocations))
    candidates.push(...progress.allocations);
  return candidates;
}

/**
 * Allocation sources, in priority order (never merged, to avoid double counting):
 * goal.allocations -> separate snapshot collection filtered by goalId ->
 * goalProgress.allocations -> legacy goal.accountId + goal.current.
 */
export function allocationsForGoal(goal: Item, state: Item): Allocation[] {
  const progress = state?.goalProgress?.[goal.id] || {};
  const embedded = Array.isArray(goal.allocations)
    ? goal.allocations
    : Array.isArray(goal.goalAllocations)
      ? goal.goalAllocations
      : [];
  const source = embedded.length
    ? embedded
    : allocationListsFromState(state, String(goal.id), progress);
  const normalized = source
    .map(normalizeAllocation)
    .filter((x): x is Allocation => x != null);
  if (normalized.length) return normalized;
  if (goal.accountId) {
    return [
      {
        sourceType: "account",
        refId: String(goal.accountId),
        amount:
          firstNumber(goal, ["current", "currentAmount", "allocated"]) ?? 0,
        raw: { accountId: goal.accountId },
      },
    ];
  }
  return [];
}

function linkedInvestments(goal: Item, state: Item, allocations: Allocation[]) {
  const allocatedInvestmentIds = new Set(
    allocations
      .filter((a) => a.sourceType === "investment")
      .map((a) => a.refId),
  );
  const goalInvestmentIds = [
    ...(goal.investmentId ? [String(goal.investmentId)] : []),
    ...(Array.isArray(goal.investmentIds)
      ? goal.investmentIds.map(String)
      : []),
  ];
  return (state.investments || []).filter((inv: Item) => {
    if (allocatedInvestmentIds.has(String(inv.id))) return false;
    return (
      String(inv.goalId || "") === String(goal.id) ||
      (Array.isArray(inv.goalIds) &&
        inv.goalIds.map(String).includes(String(goal.id))) ||
      goalInvestmentIds.includes(String(inv.id))
    );
  });
}

function investmentBrlValue(investment: Item, state: Item): number | null {
  const row = (state.portfolio?.rows || []).find(
    (r: Item) =>
      String(r.id) === String(investment.id) && r.kind === "investment",
  );
  if (row) {
    const brl = firstNumber(row, ["brl", "brlAmount", "amountBrl"]);
    if (brl != null) return brl;
    if ((row.currency || investment.currency || "BRL") === "BRL")
      return (
        firstNumber(row, ["amount"]) ?? firstNumber(investment, ["amount"])
      );
    return null;
  }
  return (investment.currency || "BRL") === "BRL"
    ? firstNumber(investment, ["amount"])
    : firstNumber(investment, ["amountBrl", "brlAmount", "brl"]);
}

function backendAlerts(goal: Item, progress: Item): AlertItem[] {
  const raw = [
    ...(Array.isArray(progress.alerts) ? progress.alerts : []),
    ...(Array.isArray(progress.warnings) ? progress.warnings : []),
    ...(Array.isArray(goal.alerts) ? goal.alerts : []),
    ...(Array.isArray(goal.warnings) ? goal.warnings : []),
  ];
  return raw.flatMap((item: any) => {
    if (typeof item === "string")
      return [{ severity: "warning" as const, message: item }];
    if (item && typeof item === "object") {
      const severityRaw = String(
        item.severity || item.level || "",
      ).toLowerCase();
      const severity: AlertItem["severity"] =
        severityRaw.includes("error") ||
        severityRaw.includes("danger") ||
        severityRaw.includes("crit")
          ? "error"
          : severityRaw.includes("info") ||
              severityRaw.includes("success") ||
              severityRaw.includes("ok")
            ? "info"
            : "warning";
      const message = String(
        item.message || item.text || item.description || "",
      );
      return message ? [{ severity, message }] : [];
    }
    return [];
  });
}

const STATUS_LABELS: Record<string, string> = {
  on_track: "no prazo",
  ontrack: "no prazo",
  behind: "atrasado",
  at_risk: "em risco",
  risk: "em risco",
  achieved: "atingido",
  completed: "atingido",
  complete: "atingido",
  overdue: "vencido",
  expired: "vencido",
};
const priorityInfo = (raw: unknown) => {
  const value = String(raw ?? "")
    .trim()
    .toLowerCase();
  if (["high", "alta", "alto", "1", "p1"].includes(value))
    return { rank: 0, label: "Alta" };
  if (["medium", "media", "média", "2", "p2", ""].includes(value))
    return { rank: 1, label: "Média" };
  if (["low", "baixa", "baixo", "3", "p3"].includes(value))
    return { rank: 2, label: "Baixa" };
  return { rank: 3, label: String(raw) };
};

export default function Goals({
  state,
  execute,
  focusGoalId,
}: {
  state: Item;
  execute: (a: Item) => Promise<void>;
  /** Meta destacada a partir de uma evidência de relatório (6D). */
  focusGoalId?: string;
}) {
  const [showForm, setShowForm] = useState(false),
    [editingItem, setEditingItem] = useState<Item | null>(null),
    [name, setName] = useState(""),
    [target, setTarget] = useState(""),
    [deadline, setDeadline] = useState(""),
    [memberId, setMemberId] = useState(""),
    [priority, setPriority] = useState("medium"),
    [goalKind, setGoalKind] = useState("other"),
    [goalCurrency, setGoalCurrency] = useState("BRL"),
    [riskTolerance, setRiskTolerance] = useState("média"),
    [liquidityNeed, setLiquidityNeed] = useState("curta"),
    [flexibility, setFlexibility] = useState("flexível"),
    [correctionIndex, setCorrectionIndex] = useState("none"),
    [customIndexPercent, setCustomIndexPercent] = useState(""),
    [ownerKind, setOwnerKind] = useState("member"),
    [visibility, setVisibility] = useState("joint"),
    [plannedMonthly, setPlannedMonthly] = useState(""),
    [returnPercent, setReturnPercent] = useState(""),
    [inflationPercent, setInflationPercent] = useState(""),
    [undetailed, setUndetailed] = useState(""),
    [allocations, setAllocations] = useState<AllocationDraft[]>([]),
    [formErrors, setFormErrors] = useState<string[]>([]),
    [saving, setSaving] = useState(false);
  const { confirm, confirmDialog } = useConfirm();
  const snackbar = useSnackbar();

  const goals: Item[] = Array.isArray(state.goals) ? state.goals : [],
    accounts: Item[] = Array.isArray(state.accounts) ? state.accounts : [],
    investments: Item[] = Array.isArray(state.investments)
      ? state.investments
      : [],
    members: Item[] = Array.isArray(state.members) ? state.members : [];
  const sortedGoals = [...goals].sort((a, b) => {
    const pa = priorityInfo(firstValue(a, ["priority", "priorityLevel"])),
      pb = priorityInfo(firstValue(b, ["priority", "priorityLevel"]));
    if (pa.rank !== pb.rank) return pa.rank - pb.rank;
    const da = String(
        firstValue(a, ["deadline", "dueDate", "targetDate"]) || "9999-12-31",
      ),
      db = String(
        firstValue(b, ["deadline", "dueDate", "targetDate"]) || "9999-12-31",
      );
    return (
      da.localeCompare(db) ||
      String(a.name || "").localeCompare(String(b.name || ""))
    );
  });

  // Totals per account across all goals, for compatibility alerts only.
  const accountTotals = new Map<string, number>();
  for (const goal of goals) {
    for (const allocation of allocationsForGoal(goal, state)) {
      if (
        allocation.sourceType === "account" &&
        allocation.refId &&
        allocation.amount != null
      )
        accountTotals.set(
          allocation.refId,
          (accountTotals.get(allocation.refId) || 0) + allocation.amount,
        );
    }
  }

  function resetForm() {
    setEditingItem(null);
    setName("");
    setTarget("");
    setDeadline("");
    setMemberId("");
    setPriority("medium");
    setGoalKind("other");
    setGoalCurrency("BRL");
    setRiskTolerance("média");
    setLiquidityNeed("curta");
    setFlexibility("flexível");
    setCorrectionIndex("none");
    setCustomIndexPercent("");
    setOwnerKind("member");
    setVisibility("joint");
    setPlannedMonthly("");
    setReturnPercent("");
    setInflationPercent("");
    setUndetailed("");
    setAllocations([]);
    setFormErrors([]);
  }
  function startCreate() {
    resetForm();
    setAllocations([{ sourceType: "account", refId: "", amount: "" }]);
    setShowForm(true);
  }
  function startEdit(goal: Item) {
    const goalAllocations = allocationsForGoal(goal, state);
    const storedCurrent = firstNumber(goal, [
      "current",
      "currentAmount",
      "allocated",
    ]);
    const allocSum = goalAllocations.reduce(
      (sum, a) => sum + (a.amount ?? 0),
      0,
    );
    const undetailedInitial =
      firstNumber(goal, ["unallocatedCurrent", "undetailedCurrent"]) ??
      (storedCurrent != null ? Math.max(0, storedCurrent - allocSum) : null);
    setEditingItem(goal);
    setName(String(goal.name || ""));
    setTarget(
      moneyInput(firstNumber(goal, ["target", "targetAmount", "value"])),
    );
    setDeadline(
      String(firstValue(goal, ["deadline", "dueDate", "targetDate"]) || ""),
    );
    setMemberId(
      String(firstValue(goal, ["memberId", "ownerId", "titularId"]) || ""),
    );
    setGoalKind(
      ["emergency", "home", "retirement", "other"].includes(
        String(goal.goalKind || ""),
      )
        ? String(goal.goalKind)
        : "other",
    );
    setGoalCurrency(
      normalizeCurrencyCode(goal.currency) || "BRL",
    );
    setRiskTolerance(
      ["baixa", "média", "media", "alta"].includes(
        String(goal.riskTolerance || "").toLowerCase(),
      )
        ? String(goal.riskTolerance).toLowerCase() === "media"
          ? "média"
          : String(goal.riskTolerance).toLowerCase()
        : "média",
    );
    setLiquidityNeed(
      ["imediata", "curta", "média", "media", "longa"].includes(
        String(goal.liquidityNeed || "").toLowerCase(),
      )
        ? String(goal.liquidityNeed).toLowerCase() === "media"
          ? "média"
          : String(goal.liquidityNeed).toLowerCase()
        : "curta",
    );
    setFlexibility(
      String(goal.flexibility || "").toLowerCase().includes("rigid") ||
        String(goal.flexibility || "").toLowerCase().includes("rigida")
        ? "rígida"
        : "flexível",
    );
    setCorrectionIndex(
      ["none", "ipca", "custom"].includes(String(goal.correctionIndex || ""))
        ? String(goal.correctionIndex)
        : firstNumber(goal, INFLATION_KEYS) != null &&
            firstNumber(goal, INFLATION_KEYS) !== 0
          ? "ipca"
          : "none",
    );
    setCustomIndexPercent(
      percentInput(firstNumber(goal, ["customIndexBps"])),
    );
    setOwnerKind(
      String(goal.ownerKind || "").toLowerCase().includes("family") ||
        String(goal.ownerKind || "").toLowerCase().includes("familia")
        ? "family"
        : "member",
    );
    setVisibility(String(goal.visibility || "joint"));
    const rawPriority = String(
      firstValue(goal, ["priority", "priorityLevel"]) || "",
    ).toLowerCase();
    setPriority(
      ["high", "alta", "alto"].includes(rawPriority)
        ? "high"
        : ["low", "baixa", "baixo"].includes(rawPriority)
          ? "low"
          : "medium",
    );
    setPlannedMonthly(moneyInput(firstNumber(goal, PLANNED_KEYS)));
    setReturnPercent(percentInput(annualBps(goal, RETURN_KEYS)));
    setInflationPercent(percentInput(annualBps(goal, INFLATION_KEYS)));
    setUndetailed(moneyInput(undetailedInitial));
    setAllocations(
      goalAllocations.length
        ? goalAllocations.map((a) => ({
            sourceType: a.sourceType,
            refId: a.refId,
            amount: moneyInput(a.amount),
          }))
        : [{ sourceType: "account", refId: "", amount: "" }],
    );
    setFormErrors([]);
    setShowForm(true);
  }
  function updateAllocation(index: number, patch: Partial<AllocationDraft>) {
    setAllocations((rows) =>
      rows.map((row, i) => (i === index ? { ...row, ...patch } : row)),
    );
  }
  function allocationDraftSum() {
    return allocations.reduce((sum, row) => {
      if (!row.amount.trim()) return sum;
      try {
        const value = toCents(row.amount);
        return value > 0 ? sum + value : sum;
      } catch {
        return sum;
      }
    }, 0);
  }
  function undetailedCentsOrNull() {
    if (!undetailed.trim()) return 0;
    try {
      return toCents(undetailed);
    } catch {
      return null;
    }
  }

  async function save(e: React.FormEvent) {
    e.preventDefault();
    const errors: string[] = [];
    let targetCents: number | null = null,
      plannedCents: number | null = null,
      returnBps: number | null = null,
      inflationBps: number | null = null,
      customIndexBps: number | null = null;
    const resolvedCurrency = normalizeCurrencyCode(goalCurrency);
    if (!resolvedCurrency)
      errors.push(
        "Informe a moeda da meta como código ISO 4217 de três letras (ex.: BRL, USD, EUR, GBP).",
      );

    if (!name.trim()) errors.push("Informe o nome do objetivo.");
    if (!target.trim()) errors.push("Informe o valor da meta.");
    else {
      try {
        targetCents = toCents(target);
        if (targetCents <= 0)
          errors.push("O valor da meta deve ser maior que zero.");
      } catch (err) {
        errors.push(String(err));
      }
    }
    if (deadline.trim() && !parseDateParts(deadline))
      errors.push("Informe um prazo válido no formato AAAA-MM-DD.");

    const parseMoneyField = (label: string, value: string) => {
      if (!value.trim()) return null;
      try {
        const cents = toCents(value);
        if (cents < 0) errors.push(`${label} não pode ser negativo.`);
        return cents;
      } catch (err) {
        errors.push(String(err));
        return null;
      }
    };
    plannedCents = parseMoneyField("O aporte mensal planejado", plannedMonthly);
    const undetailedCents = parseMoneyField(
      "O valor reservado não detalhado",
      undetailed,
    );

    const parsePercentField = (label: string, value: string) => {
      if (!value.trim()) return null;
      try {
        const bps = parsePercentToBps(value);
        if (bps <= -10000 || bps > 100000)
          errors.push(`${label} deve estar entre -99,99% e 1.000% ao ano.`);
        return bps;
      } catch {
        errors.push(`${label} deve ter até duas casas decimais.`);
        return null;
      }
    };
    returnBps = parsePercentField("O retorno anual estimado", returnPercent);
    inflationBps = parsePercentField(
      "A inflação anual estimada",
      inflationPercent,
    );
    if (correctionIndex === "custom") {
      if (!customIndexPercent.trim())
        errors.push(
          "Informe o índice personalizado anual (custom) em % ao ano.",
        );
      else
        customIndexBps = parsePercentField(
          "O índice personalizado anual",
          customIndexPercent,
        );
    }

    const seen = new Set<string>();
    const cleanAllocations: Item[] = [];
    allocations.forEach((row, index) => {
      const empty = !row.refId && !row.amount.trim();
      if (empty) return;
      if (!row.refId) {
        errors.push(
          `Selecione a conta ou o investimento da alocação ${index + 1}.`,
        );
        return;
      }
      let amount: number | null = null;
      try {
        amount = toCents(row.amount);
        if (amount <= 0)
          errors.push(
            `O valor da alocação ${index + 1} deve ser maior que zero.`,
          );
      } catch (err) {
        errors.push(`Alocação ${index + 1}: ${String(err)}`);
      }
      const key = `${row.sourceType}:${row.refId}`;
      if (seen.has(key))
        errors.push(
          `A fonte da alocação ${index + 1} já foi usada; some os valores em uma única alocação por fonte.`,
        );
      seen.add(key);
      if (amount != null && amount > 0)
        cleanAllocations.push(
          row.sourceType === "account"
            ? { sourceType: "account", accountId: row.refId, amount }
            : { sourceType: "investment", investmentId: row.refId, amount },
        );
    });

    setFormErrors(errors);
    if (
      errors.length ||
      targetCents == null ||
      (undetailed.trim() && undetailedCents === null)
    )
      return;

    const allocSum = cleanAllocations.reduce(
      (sum, a) => sum + Number(a.amount || 0),
      0,
    );
    const current = allocSum + (undetailedCents ?? 0);
    const item: Item = {
      ...(editingItem || {}),
      id: editingItem?.id || crypto.randomUUID(),
      name: name.trim(),
      target: targetCents,
      current,
      priority,
      goalKind,
      currency: resolvedCurrency || goalCurrency,
      riskTolerance,
      liquidityNeed,
      flexibility,
      correctionIndex,
      ownerKind,
      visibility,
      unallocatedCurrent: undetailedCents ?? 0,
      allocations: cleanAllocations,
    };
    // Remove known aliases so a later read cannot resurrect stale values.
    for (const key of [
      "targetAmount",
      "currentAmount",
      "allocated",
      "dueDate",
      "targetDate",
      "ownerId",
      "titularId",
      "accountId",
      "goalAllocations",
      "undetailedCurrent",
      ...PLANNED_KEYS,
      ...RETURN_KEYS,
      ...INFLATION_KEYS,
    ])
      delete item[key];
    if (deadline.trim()) item.deadline = deadline.trim();
    if (memberId) item.memberId = memberId;
    if (plannedCents != null) item.plannedMonthlyContribution = plannedCents;
    if (returnBps != null) item.expectedAnnualReturnBps = returnBps;
    if (inflationBps != null) item.expectedAnnualInflationBps = inflationBps;
    if (correctionIndex === "custom" && customIndexBps != null)
      item.customIndexBps = customIndexBps;
    else delete item.customIndexBps;
    // Legacy compatibility: a single account allocation also fills accountId,
    // which older backends validate (BRL account, balance across goals).
    if (
      cleanAllocations.length === 1 &&
      cleanAllocations[0].sourceType === "account"
    )
      item.accountId = cleanAllocations[0].accountId;

    const wasEditing = Boolean(editingItem);
    const token = snackbar.getSessionToken();
    try {
      setSaving(true);
      setFormErrors([]);
      await execute({ type: "put", collection: "goals", item });
      resetForm();
      setShowForm(false);
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success(wasEditing ? "Meta atualizada." : "Meta salva.", {
          key: "goals.save",
        });
      }
    } catch {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error("Não foi possível salvar a meta.", {
          key: "goals.save",
        });
      }
    } finally {
      setSaving(false);
    }
  }

  async function removeGoal(goal: Item) {
    const token = snackbar.getSessionToken();
    const confirmed = await confirm({
      title: `Excluir ${goal.name || "objetivo"}`,
      message: `Deseja excluir o objetivo "${goal.name || ""}"? Esta ação não pode ser desfeita.`,
      confirmLabel: "Excluir",
      cancelLabel: "Cancelar",
      tone: "danger",
    });
    if (!confirmed || !snackbar.isSessionCurrent(token)) return;
    try {
      await execute({ type: "delete", collection: "goals", id: goal.id });
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Meta excluída.", { key: "goals.delete" });
      }
    } catch {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error("Não foi possível excluir a meta.", {
          key: "goals.delete",
        });
      }
    }
  }

  function viewForGoal(goal: Item) {
    const progress: Item = state.goalProgress?.[goal.id] || {};
    const goalAllocations = allocationsForGoal(goal, state);
    const linked = linkedInvestments(goal, state, goalAllocations);
    const target =
      firstNumber(goal, ["target", "targetAmount", "value"]) ??
      firstNumber(progress, ["target", "targetAmount"]) ??
      0;
    const storedCurrent = firstNumber(goal, [
      "current",
      "currentAmount",
      "allocated",
    ]);
    const allocSum = goalAllocations.reduce(
      (sum, a) => sum + (a.amount ?? 0),
      0,
    );
    const unallocated =
      firstNumber(goal, ["unallocatedCurrent", "undetailedCurrent"]) ?? 0;
    const backendCurrent = firstNumber(progress, [
      "current",
      "allocated",
      "currentAmount",
      "amountAllocated",
    ]);
    const current = backendCurrent ?? storedCurrent;
    const basisPoints = firstNumber(progress, [
      "basisPoints",
      "progressBps",
      "percentBps",
    ]);
    const remaining = firstNumber(progress, ["remaining", "remainingAmount"]);
    const deadlineValue = firstValue(goal, [
      "deadline",
      "dueDate",
      "targetDate",
    ]);
    const backendMonths = firstNumber(progress, [
      "monthsRemaining",
      "remainingMonths",
      "months",
    ]);
    const months =
      backendMonths != null ? Math.max(0, Math.round(backendMonths)) : null;
    const planned = firstNumber(goal, PLANNED_KEYS);
    const returnBps =
      annualBps(goal, RETURN_KEYS) ?? annualBps(progress, RETURN_KEYS);
    const inflationBps =
      annualBps(goal, INFLATION_KEYS) ?? annualBps(progress, INFLATION_KEYS);
    const requiredBackend = firstNumber(progress, [
      "requiredMonthlyContribution",
      "monthlyContribution",
      "requiredMonthly",
      "monthlyRequired",
    ]);
    const projection =
      progress.projection && typeof progress.projection === "object"
        ? progress.projection
        : {};
    const projectedBackend =
      firstNumber(progress, [
        "projectedAmount",
        "projectedBalance",
        "projectedValue",
      ]) ??
      firstNumber(projection, [
        "finalNominalBalance",
        "finalBalance",
        "amount",
        "balance",
        "value",
      ]);
    const adjustedBackend =
      firstNumber(progress, [
        "inflationAdjustedTarget",
        "adjustedTarget",
        "targetAdjusted",
        "realTarget",
      ]) ?? firstNumber(projection, ["targetAdjusted"]);
    const projectedDateBackend =
      firstValue(progress, [
        "projectedDate",
        "projectedCompletionDate",
        "expectedCompletionDate",
        "completionDate",
        "expectedDate",
      ]) ?? firstValue(projection, ["date", "completionDate"]);
    const projectedOutcome =
      projectedDateBackend ??
      (typeof projection.reachesTarget === "boolean"
        ? projection.reachesTarget
          ? "Sim, nas premissas informadas"
          : "Não, nas premissas informadas"
        : null);
    const statusRaw = firstValue(progress, ["status", "trackingStatus"]);
    const statusLabel = statusRaw
      ? STATUS_LABELS[String(statusRaw).toLowerCase()] || String(statusRaw)
      : progress.onTrack === true
        ? STATUS_LABELS.on_track
        : progress.onTrack === false
          ? STATUS_LABELS.behind
          : null;
    const memberIdValue = String(
      firstValue(goal, ["memberId", "ownerId", "titularId"]) || "",
    );
    const member = members.find((m) => String(m.id) === memberIdValue);
    const currency =
      normalizeCurrencyCode(
        firstValue(progress, ["currency"]) || firstValue(goal, ["currency"]),
      ) || "BRL";
    const currentBrl = firstNumber(progress, ["currentBrl"]);
    const correctedTarget =
      firstNumber(progress, ["correctedTarget"]) ??
      firstNumber(goal, ["correctedTarget", "targetCorrected"]) ??
      target;
    const correction =
      progress.correction && typeof progress.correction === "object"
        ? progress.correction
        : goal.correction && typeof goal.correction === "object"
          ? goal.correction
          : null;
    const assessment =
      state.goalCompatibility?.[String(goal.id)] ||
      progress.compatibility ||
      null;
    const partialCurrency = progress.partial === true;

    const alerts: AlertItem[] = [...backendAlerts(goal, progress)];
    const seenMessages = new Set(alerts.map((a) => a.message));
    const addAlert = (severity: AlertItem["severity"], message: string) => {
      if (!seenMessages.has(message)) {
        alerts.push({ severity, message });
        seenMessages.add(message);
      }
    };
    const compatibility = state.goalInvestmentCompatibility?.[String(goal.id)];
    if (Array.isArray(compatibility)) {
      for (const entry of compatibility) {
        if (!entry?.allocatedAmount || !Array.isArray(entry.reasons)) continue;
        const investment = investments.find(
          (i) => String(i.id) === String(entry.investmentId),
        );
        for (const reason of entry.reasons) {
          if (typeof reason?.message !== "string") continue;
          addAlert(
            reason.severity === "blocking"
              ? "error"
              : reason.severity === "warning"
                ? "warning"
                : "info",
            `${investment?.name || "Investimento"}: ${reason.message}`,
          );
        }
      }
    }
    if (Array.isArray(assessment?.reasons)) {
      for (const reason of assessment.reasons) {
        if (typeof reason?.message !== "string") continue;
        addAlert(
          reason.severity === "blocking"
            ? "error"
            : reason.severity === "warning"
              ? "warning"
              : "info",
          `Objetivo: ${reason.message}`,
        );
      }
    }
    if (partialCurrency)
      addAlert(
        "error",
        `Total parcial: falta cotação ${currency}/BRL atual para converter o progresso da meta.`,
      );
    if (target <= 0)
      addAlert("error", "Valor da meta inválido ou não informado.");
    if (
      goalAllocations.length &&
      storedCurrent != null &&
      allocSum + unallocated !== storedCurrent
    )
      addAlert(
        "warning",
        `A soma das alocações (${money(allocSum)}) difere do valor reservado (${money(storedCurrent)}). O restante pode ser reservado não detalhado.`,
      );
    const warnedAccounts = new Set<string>();
    for (const allocation of goalAllocations) {
      if (allocation.sourceType === "account") {
        const account = accounts.find((a) => String(a.id) === allocation.refId);
        if (!account) {
          addAlert(
            "warning",
            `Fonte não encontrada para uma alocação em conta.`,
          );
          continue;
        }
        if ((account.currency || "BRL") !== currency)
          addAlert(
            "warning",
            `Exposição cambial: a conta ${account.name} está em ${account.currency || "BRL"} e a meta em ${currency}; a alocação é convertida pela cotação BRL da data.`,
          );
        if (!warnedAccounts.has(allocation.refId)) {
          warnedAccounts.add(allocation.refId);
          const balance = firstNumber(state.summary?.balances || {}, [
            allocation.refId,
          ]);
          const total = accountTotals.get(allocation.refId);
          if (balance != null && total != null && total > Math.max(0, balance))
            addAlert(
              "error",
              `As alocações de todas as metas na conta ${account.name} (${money(total)}) excedem o saldo disponível (${money(balance)}).`,
            );
        }
        if (
          memberIdValue &&
          account.memberId &&
          String(account.memberId) !== memberIdValue
        )
          addAlert(
            "info",
            `A conta ${account.name} pertence a outro titular; confira se a alocação é intencional.`,
          );
      } else {
        const investment = investments.find(
          (i) => String(i.id) === allocation.refId,
        );
        if (!investment) {
          addAlert(
            "warning",
            "Fonte não encontrada para uma alocação em investimento.",
          );
          continue;
        }
        const value = investmentBrlValue(investment, state);
        if (
          allocation.amount != null &&
          value != null &&
          allocation.amount > value
        )
          addAlert(
            "warning",
            `A alocação no investimento ${investment.name} (${money(allocation.amount)}) excede o valor atual conhecido da posição (${money(value)}).`,
          );
        if (
          memberIdValue &&
          investment.memberId &&
          String(investment.memberId) !== memberIdValue
        )
          addAlert(
            "info",
            `O investimento ${investment.name} pertence a outro titular; confira se a alocação é intencional.`,
          );
      }
    }
    if (
      remaining != null &&
      remaining > 0 &&
      planned == null &&
      requiredBackend == null
    )
      addAlert(
        "info",
        "Defina um aporte mensal planejado para acompanhar o ritmo necessário.",
      );

    return {
      target,
      current,
      basisPoints,
      remaining,
      deadline: deadlineValue ? String(deadlineValue) : "",
      months,
      planned,
      required: requiredBackend,
      returnBps,
      inflationBps,
      projected: projectedBackend,
      projectedDate: projectedOutcome ? String(projectedOutcome) : null,
      adjustedTarget: adjustedBackend,
      statusLabel,
      member,
      memberId: memberIdValue,
      goalKind: String(goal.goalKind || "other"),
      currency,
      currentBrl,
      correctedTarget,
      correction,
      assessmentLevel: assessment?.level ? String(assessment.level) : null,
      partialCurrency,
      exchangeRateDate: progress.exchangeRateDate
        ? String(progress.exchangeRateDate)
        : null,
      riskTolerance: String(
        firstValue(progress, ["riskTolerance"]) ||
          firstValue(goal, ["riskTolerance"]) ||
          "média",
      ),
      liquidityNeed: String(
        firstValue(progress, ["liquidityNeed"]) ||
          firstValue(goal, ["liquidityNeed"]) ||
          "curta",
      ),
      flexibility: String(
        firstValue(progress, ["flexibility"]) ||
          firstValue(goal, ["flexibility"]) ||
          "flexível",
      ),
      correctionIndex: String(
        firstValue(progress, ["correctionIndex"]) ||
          firstValue(goal, ["correctionIndex"]) ||
          "none",
      ),
      customIndexBps: firstNumber(progress, ["customIndexBps"]) ?? firstNumber(goal, ["customIndexBps"]),
      requiredReturnBps: firstNumber(progress, ["requiredReturnBps"]),
      ownerKind: String(
        firstValue(progress, ["ownerKind"]) ||
          firstValue(goal, ["ownerKind"]) ||
          "member",
      ),
      allocations: goalAllocations,
      linked,
      alerts,
      priority: priorityInfo(firstValue(goal, ["priority", "priorityLevel"])),
    };
  }

  const sourceName = (allocation: Allocation) => {
    const list = allocation.sourceType === "account" ? accounts : investments;
    const found = list.find((x) => String(x.id) === allocation.refId);
    return found?.name || allocation.refId || "Fonte não encontrada";
  };
  const undetailedNow = undetailedCentsOrNull();

  return (
    <section className="goals">
      <div className="card">
        <div className="panel-head">
          <div>
            <h2>Suas metas</h2>
            <p className="subtitle">
              Metas, alocações parciais e projeção a partir do aporte planejado.
            </p>
          </div>
          <button type="button" className="button" onClick={startCreate}>
            <Plus size={17} /> Novo objetivo
          </button>
        </div>
        {focusGoalId &&
          !goals.some((goal: Item) => String(goal.id) === focusGoalId) && (
            <p className="subtitle goals-focus-note" role="status">
              A meta indicada pelo relatório não está visível neste perfil.
            </p>
          )}

        {showForm && (
          <form className="goals-form" onSubmit={save} noValidate>
            <div className="panel-head">
              <h3>{editingItem ? "Editar objetivo" : "Novo objetivo"}</h3>
              <button
                type="button"
                className="icon-button"
                aria-label="Fechar formulário"
                onClick={() => {
                  setShowForm(false);
                  resetForm();
                }}
              >
                <X size={18} />
              </button>
            </div>
            <fieldset className="form-section goals-fieldset">
              <legend className="form-section-title">Dados básicos</legend>
              <div className="form-grid form-grid--three">
                <label className="field field--full">
                  <span>Nome do objetivo</span>
                  <input
                    required
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                    placeholder="Ex. Reserva de emergência"
                  />
                </label>
                <label className="field">
                  <span>Valor da meta ({normalizeCurrencyCode(goalCurrency) || "BRL"})</span>
                  <NumericInput
                    format="money"
                    currency={normalizeCurrencyCode(goalCurrency) || "BRL"}
                    required
                    min="0.01"
                    step="0.01"
                    value={target}
                    onChange={setTarget}
                  />
                </label>
                <CurrencyField
                  label="Moeda da meta"
                  value={goalCurrency}
                  disabled={!!editingItem}
                  onChange={setGoalCurrency}
                  required
                />
                <label className="field">
                  <span>Prazo</span>
                  <input
                    type="date"
                    value={deadline}
                    onChange={(e) => setDeadline(e.target.value)}
                  />
                </label>
                <label className="field">
                  <span>Titular</span>
                  <select
                    value={memberId}
                    onChange={(e) => setMemberId(e.target.value)}
                  >
                    <option value="">Não informado</option>
                    {members.map((m) => (
                      <option key={m.id} value={m.id}>
                        {m.name}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="field">
                  <span>Prioridade</span>
                  <select
                    value={priority}
                    onChange={(e) => setPriority(e.target.value)}
                  >
                    <option value="high">Alta</option>
                    <option value="medium">Média</option>
                    <option value="low">Baixa</option>
                  </select>
                </label>
                <label className="field">
                  <span>Tipo do objetivo</span>
                  <select
                    value={goalKind}
                    onChange={(e) => setGoalKind(e.target.value)}
                  >
                    <option value="other">Outro</option>
                    <option value="emergency">Reserva de emergência</option>
                    <option value="home">Compra de imóvel</option>
                    <option value="retirement">Aposentadoria</option>
                  </select>
                </label>
                <label className="field">
                  <span>Visibilidade</span>
                  <select
                    value={visibility}
                    onChange={(e) => setVisibility(e.target.value)}
                  >
                    <option value="joint">Conjunta (todos gerenciam)</option>
                    <option value="shared">
                      Compartilhada (somente leitura)
                    </option>
                    <option value="aggregate">
                      Agregada (somente totais)
                    </option>
                    <option value="private">Privada (somente titular)</option>
                  </select>
                </label>
              </div>
            </fieldset>
            <fieldset className="form-section goals-fieldset">
              <legend className="form-section-title">
                Projeção e premissas
              </legend>
              <p className="subtitle goals-section-hint">
                Meta, aporte planejado, retorno e inflação são na moeda do
                objetivo; alocações e o valor não detalhado ficam em R$ e são
                convertidos pela cotação da data.
              </p>
              <div className="form-grid form-grid--three">
                <label className="field">
                  <span>Aporte mensal planejado ({normalizeCurrencyCode(goalCurrency) || "BRL"})</span>
                  <NumericInput
                    format="money"
                    currency={normalizeCurrencyCode(goalCurrency) || "BRL"}
                    min={0}
                    step="0.01"
                    value={plannedMonthly}
                    onChange={setPlannedMonthly}
                  />
                </label>
                <label className="field">
                  <span>Retorno anual estimado (%)</span>
                  <NumericInput
                    format="percent"
                    step="0.01"
                    value={returnPercent}
                    onChange={setReturnPercent}
                  />
                </label>
                <label className="field">
                  <span>Inflação anual estimada (%)</span>
                  <NumericInput
                    format="percent"
                    step="0.01"
                    value={inflationPercent}
                    onChange={setInflationPercent}
                  />
                </label>
              </div>
            </fieldset>

            <fieldset className="form-section goals-fieldset">
              <legend className="form-section-title">
                Perfil, correção e dono
              </legend>
              <div className="form-grid form-grid--three">
                <label className="field">
                  <span>Tolerância a risco</span>
                  <select
                    value={riskTolerance}
                    onChange={(e) => setRiskTolerance(e.target.value)}
                  >
                    <option value="baixa">Baixa</option>
                    <option value="média">Média</option>
                    <option value="alta">Alta</option>
                  </select>
                </label>
                <label className="field">
                  <span>Liquidez necessária</span>
                  <select
                    value={liquidityNeed}
                    onChange={(e) => setLiquidityNeed(e.target.value)}
                  >
                    <option value="imediata">Imediata</option>
                    <option value="curta">Curta</option>
                    <option value="média">Média</option>
                    <option value="longa">Longa</option>
                  </select>
                </label>
                <label className="field">
                  <span>Flexibilidade</span>
                  <select
                    value={flexibility}
                    onChange={(e) => setFlexibility(e.target.value)}
                  >
                    <option value="flexível">Flexível</option>
                    <option value="rígida">Rígida</option>
                  </select>
                </label>
                <label className="field">
                  <span>Dono do objetivo</span>
                  <select
                    value={ownerKind}
                    onChange={(e) => setOwnerKind(e.target.value)}
                  >
                    <option value="member">Membro</option>
                    <option value="family">Família</option>
                  </select>
                </label>
                <label className="field">
                  <span>Correção da meta</span>
                  <select
                    value={correctionIndex}
                    onChange={(e) => setCorrectionIndex(e.target.value)}
                  >
                    <option value="none">Nenhuma</option>
                    <option value="ipca">IPCA</option>
                    <option value="custom">Personalizada</option>
                  </select>
                </label>
                {correctionIndex === "custom" && (
                  <label className="field">
                    <span>Índice personalizado anual (%)</span>
                    <NumericInput
                      format="percent"
                      step="0.01"
                      value={customIndexPercent}
                      onChange={setCustomIndexPercent}
                      placeholder="Ex.: 5,00"
                    />
                  </label>
                )}
              </div>
              <p className="field-hint">
                Com IPCA, o motor usa a série de índice quando ela cobre o
                período; sem série, aplica a inflação anual informada acima
                como premissa. Personalizada usa o índice anual informado.
              </p>
            </fieldset>
            <div className="goals-subhead">
              <h3>Alocações parciais</h3>
              <button
                type="button"
                className="button secondary"
                onClick={() =>
                  setAllocations((rows) => [
                    ...rows,
                    { sourceType: "account", refId: "", amount: "" },
                  ])
                }
              >
                <Plus size={16} /> Adicionar alocação
              </button>
            </div>
            <p className="subtitle">
              Informe quanto de cada conta ou investimento compõe esta meta. Os
              valores são gravados em centavos de BRL.
            </p>
            <div className="goals-undetailed">
              <label className="field">
                <span>Valor reservado não detalhado nas alocações (R$)</span>
                <NumericInput
                  format="money"
                  currency="BRL"
                  min={0}
                  step="0.01"
                  value={undetailed}
                  onChange={setUndetailed}
                />
              </label>
              <p className="field-hint">
                Use quando parte do valor reservado não está em uma conta ou
                investimento específico.
              </p>
            </div>
            {allocations.map((row, index) => {
              const optionItems =
                row.sourceType === "account"
                  ? accounts.filter((a) => a.type !== "credit")
                  : investments;
              return (
                <div className="goals-allocation-row" key={index}>
                  <label className="field">
                    <span>Tipo da alocação {index + 1}</span>
                    <select
                      value={row.sourceType}
                      onChange={(e) =>
                        updateAllocation(index, {
                          sourceType: e.target.value as SourceType,
                          refId: "",
                        })
                      }
                    >
                      <option value="account">Conta</option>
                      <option value="investment">Investimento</option>
                    </select>
                  </label>
                  <label className="field">
                    <span>
                      {row.sourceType === "account"
                        ? index === 0
                          ? "Conta vinculada"
                          : `Conta vinculada ${index + 1}`
                        : index === 0
                          ? "Investimento vinculado"
                          : `Investimento vinculado ${index + 1}`}
                    </span>
                    <select
                      value={row.refId}
                      onChange={(e) =>
                        updateAllocation(index, { refId: e.target.value })
                      }
                    >
                      <option value="">Selecione</option>
                      {optionItems.map((item) => (
                        <option key={item.id} value={item.id}>
                          {item.name}
                          {row.sourceType === "investment" && item.symbol
                            ? ` (${item.symbol})`
                            : ""}
                          {row.sourceType === "account" &&
                          item.currency &&
                          item.currency !== "BRL"
                            ? ` (${item.currency})`
                            : ""}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label className="field">
                    <span>Valor da alocação {index + 1} (R$)</span>
                    <NumericInput
                      format="money"
                      currency="BRL"
                      min="0.01"
                      step="0.01"
                      value={row.amount}
                      onChange={(value) =>
                        updateAllocation(index, { amount: value })
                      }
                    />
                  </label>
                  <button
                    type="button"
                    className="icon-button danger"
                    aria-label={`Remover alocação ${index + 1}`}
                    onClick={() =>
                      setAllocations((rows) =>
                        rows.filter((_, i) => i !== index),
                      )
                    }
                  >
                    <Trash2 size={16} />
                  </button>
                </div>
              );
            })}
            {!allocations.length && (
              <p className="muted">
                Nenhuma alocação detalhada para esta meta.
              </p>
            )}
            <p className="subtitle goals-total">
              <span>
                Total nas alocações: <Money value={allocationDraftSum()} />
              </span>
              {undetailedNow != null && undetailedNow > 0 && (
                <span>
                  Não detalhado: <Money value={undetailedNow} />
                </span>
              )}
              <span>
                Total reservado:{" "}
                <Money
                  value={
                    allocationDraftSum() +
                    (undetailedNow != null && undetailedNow > 0
                      ? undetailedNow
                      : 0)
                  }
                />
              </span>
            </p>

            {formErrors.length > 0 && (
              <Alert variant="error">
                <ul className="goals-errors">
                  {formErrors.map((error, i) => (
                    <li key={i}>{error}</li>
                  ))}
                </ul>
              </Alert>
            )}
            <div className="modal-actions">
              <button
                type="button"
                className="button secondary"
                onClick={() => {
                  setShowForm(false);
                  resetForm();
                }}
              >
                Cancelar
              </button>
              <button type="submit" className="button" disabled={saving}>
                Salvar objetivo
              </button>
            </div>
          </form>
        )}

        {sortedGoals.length ? (
          <div className="goals-list">
            {sortedGoals.map((goal) => {
              const view = viewForGoal(goal);
              const percent =
                view.basisPoints != null ? view.basisPoints / 10000 : null;
              return (
                <article
                  className={
                    "goals-item" +
                    (focusGoalId && String(goal.id) === focusGoalId
                      ? " goals-item--focus"
                      : "")
                  }
                  key={goal.id}
                  data-goal-focus={
                    focusGoalId && String(goal.id) === focusGoalId
                      ? "true"
                      : undefined
                  }
                >
                  {focusGoalId && String(goal.id) === focusGoalId && (
                    <p className="subtitle goals-focus-note" role="status">
                      Meta destacada a partir do relatório proativo.
                    </p>
                  )}
                  <div className="goals-item-head">
                    <div>
                      <h3>{goal.name || "Objetivo sem nome"}</h3>
                      <p className="subtitle">
                        {view.member
                          ? `Titular: ${view.member.name}`
                          : "Titular não informado"}
                        {view.deadline
                          ? ` · Prazo: ${formatDate(view.deadline)}`
                          : " · Sem prazo"}
                        {view.months != null
                          ? ` · ${view.months} ${view.months === 1 ? "mês restante" : "meses restantes"}`
                          : ""}
                        {view.goalKind === "emergency"
                          ? " · Reserva de emergência"
                          : view.goalKind === "home"
                            ? " · Compra de imóvel"
                            : view.goalKind === "retirement"
                              ? " · Aposentadoria"
                              : ""}
                      </p>
                    </div>
                    <div className="goals-item-actions">
                      <Badge
                        tone={
                          view.priority.rank === 0
                            ? "negative"
                            : view.priority.rank === 2
                              ? "positive"
                              : "warning"
                        }
                      >
                        Prioridade {view.priority.label.toLowerCase()}
                      </Badge>
                      <button
                        type="button"
                        className="button secondary small"
                        onClick={() => startEdit(goal)}
                      >
                        <Pencil size={14} aria-hidden="true" /> Editar
                      </button>
                      <button
                        type="button"
                        className="icon-button danger"
                        aria-label={`Excluir ${goal.name || "objetivo"}`}
                        title="Excluir objetivo"
                        onClick={() => removeGoal(goal)}
                      >
                        <Trash2 size={16} />
                      </button>
                    </div>
                  </div>

                  <div className="goals-progress">
                    <div className="goals-progress-row">
                      <span className="goals-progress-amount">
                        {view.current != null ? (
                          <Money value={view.current} currency={view.currency} />
                        ) : (
                          UNAVAILABLE
                        )}{" "}
                        de <Money value={view.target} currency={view.currency} />
                        {view.currency !== "BRL" && view.currentBrl != null && (
                          <span className="muted">
                            {" "}
                            ({money(view.currentBrl)} em BRL)
                          </span>
                        )}
                      </span>
                      <strong className="goals-percent sensitive">
                        {percent != null ? formatPercent(percent) : UNAVAILABLE}
                      </strong>
                    </div>
                    {view.basisPoints != null && (
                      <ProgressBar
                        value={Math.min(view.basisPoints, 10000)}
                        max={10000}
                        tone={
                          view.statusLabel === "atrasado" ||
                          view.statusLabel === "vencido"
                            ? "warning"
                            : "positive"
                        }
                        label={`Progresso de ${goal.name || "objetivo"}`}
                      />
                    )}
                    <p className="muted">
                      {view.remaining != null ? (
                        <>
                          Restam{" "}
                          <Money value={view.remaining} currency={view.currency} />{" "}
                          para atingir a meta.
                        </>
                      ) : (
                        `Restam: ${UNAVAILABLE}.`
                      )}
                      {view.statusLabel
                        ? ` Situação: ${view.statusLabel}.`
                        : ""}
                    </p>
                  </div>

                  <dl className="meta-grid goals-meta">
                    <div>
                      <dt>Valor alvo</dt>
                      <dd>
                        <Money value={view.target} currency={view.currency} />
                      </dd>
                    </div>
                    <div>
                      <dt>Valor reservado</dt>
                      <dd>
                        {view.current != null ? (
                          <Money value={view.current} currency={view.currency} />
                        ) : (
                          UNAVAILABLE
                        )}
                        {view.currency !== "BRL" && view.currentBrl != null && (
                          <span className="cell-sub">
                            {" "}
                            ({money(view.currentBrl)} em BRL)
                          </span>
                        )}
                      </dd>
                    </div>
                    <div>
                      <dt>Moeda</dt>
                      <dd>{view.currency}</dd>
                    </div>
                    <div>
                      <dt>Tolerância a risco</dt>
                      <dd>
                        {RISK_TOLERANCE_LABELS[view.riskTolerance.toLowerCase()] ||
                          view.riskTolerance}
                      </dd>
                    </div>
                    <div>
                      <dt>Liquidez necessária</dt>
                      <dd>
                        {LIQUIDITY_NEED_LABELS[view.liquidityNeed.toLowerCase()] ||
                          view.liquidityNeed}
                      </dd>
                    </div>
                    <div>
                      <dt>Flexibilidade</dt>
                      <dd>{view.flexibility}</dd>
                    </div>
                    <div>
                      <dt>Dono</dt>
                      <dd>
                        {view.ownerKind.toLowerCase().includes("family")
                          ? "Família"
                          : "Membro"}
                      </dd>
                    </div>
                    <div>
                      <dt>Correção da meta</dt>
                      <dd>
                        {CORRECTION_LABELS[view.correctionIndex.toLowerCase()] ||
                          view.correctionIndex}
                        {view.correctionIndex === "custom" &&
                          view.customIndexBps != null &&
                          ` (${formatAnnualPercent(view.customIndexBps)})`}
                      </dd>
                    </div>
                    {view.correctedTarget != null &&
                      view.correctedTarget !== view.target && (
                        <div>
                          <dt>Meta corrigida</dt>
                          <dd>
                            <Money
                              value={view.correctedTarget}
                              currency={view.currency}
                            />
                          </dd>
                        </div>
                      )}
                    {view.requiredReturnBps != null && (
                      <div>
                        <dt>Rentabilidade anual necessária</dt>
                        <dd className="sensitive">
                          {formatAnnualPercent(view.requiredReturnBps)}
                        </dd>
                      </div>
                    )}
                    {view.planned != null && (
                      <div>
                        <dt>Aporte mensal planejado</dt>
                        <dd>
                          <Money value={view.planned} currency={view.currency} />
                        </dd>
                      </div>
                    )}
                    <div>
                      <dt>Aporte mensal necessário</dt>
                      <dd>
                        {view.required != null ? (
                          <Money value={view.required} currency={view.currency} />
                        ) : (
                          UNAVAILABLE
                        )}
                      </dd>
                    </div>
                    {view.returnBps != null && (
                      <div>
                        <dt>Retorno anual estimado</dt>
                        <dd className="sensitive">
                          {formatAnnualPercent(view.returnBps)}
                        </dd>
                      </div>
                    )}
                    {view.inflationBps != null && (
                      <div>
                        <dt>Inflação anual estimada</dt>
                        <dd className="sensitive">
                          {formatAnnualPercent(view.inflationBps)}
                        </dd>
                      </div>
                    )}
                  </dl>

                  <div className="goals-section">
                    <h4 className="goals-section-title">
                      <Layers size={15} aria-hidden="true" /> Alocações
                    </h4>
                    {view.allocations.length ? (
                      <TableWrap>
                        <table className="list list--compact">
                          <thead>
                            <tr>
                              <th>Fonte</th>
                              <th>Tipo</th>
                              <th className="num">Valor alocado</th>
                            </tr>
                          </thead>
                          <tbody>
                            {view.allocations.map((allocation, i) => (
                              <tr
                                key={`${allocation.sourceType}-${allocation.refId}-${i}`}
                              >
                                <td>{sourceName(allocation)}</td>
                                <td>
                                  <Badge tone="neutral">
                                    {allocation.sourceType === "account"
                                      ? "Conta"
                                      : "Investimento"}
                                  </Badge>
                                </td>
                                <td className="num">
                                  <Money value={allocation.amount} />
                                </td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </TableWrap>
                    ) : (
                      <p className="muted">
                        Sem alocações vinculadas a contas ou investimentos.
                      </p>
                    )}
                    {view.linked.length > 0 && (
                      <>
                        <h4 className="goals-section-title">
                          <Target size={15} aria-hidden="true" /> Investimentos
                          vinculados
                        </h4>
                        <ul className="goals-linked">
                          {view.linked.map((inv: Item) => {
                            const value = investmentBrlValue(inv, state);
                            return (
                              <li key={inv.id}>
                                <strong>{inv.name}</strong>
                                {" · "}
                                {value != null ? (
                                  <>
                                    posição atual de <Money value={value} />
                                  </>
                                ) : (
                                  "valor atual não informado em BRL"
                                )}
                                {" · parcela alocada não informada"}
                              </li>
                            );
                          })}
                        </ul>
                      </>
                    )}
                  </div>

                  <div className="goals-section">
                    <h4 className="goals-section-title">
                      <TrendingUp size={15} aria-hidden="true" /> Projeção
                    </h4>
                    <ul className="goals-projection">
                      <li>
                        Valor projetado:{" "}
                        <strong>
                          {view.projected != null ? (
                            <Money value={view.projected} currency={view.currency} />
                          ) : (
                            UNAVAILABLE
                          )}
                        </strong>
                        {view.projected != null && view.deadline
                          ? ` até ${view.deadline}`
                          : ""}
                      </li>
                      <li>
                        Meta atingida até o prazo:{" "}
                        <strong>{view.projectedDate ?? UNAVAILABLE}</strong>
                      </li>
                      <li>
                        Meta corrigida até o prazo:{" "}
                        <strong>
                          {view.adjustedTarget != null ? (
                            <Money
                              value={view.adjustedTarget}
                              currency={view.currency}
                            />
                          ) : (
                            UNAVAILABLE
                          )}
                        </strong>
                      </li>
                      {view.correction && (
                        <li>
                          Correção:{" "}
                          <strong>
                            {CORRECTION_LABELS[String(view.correction.index || "").toLowerCase()] ||
                              String(view.correction.index || "")}
                            {view.correction.annualBps != null &&
                              ` — ${formatAnnualPercent(view.correction.annualBps)} (base ${view.correction.baseDate || "—"})`}
                          </strong>
                          {view.correction.premise
                            ? `: ${view.correction.premise}`
                            : view.correction.source === "index_series"
                              ? ` — série ${view.correction.seriesName || ""} até ${view.correction.seriesLatestDate || "—"}`
                              : ""}
                        </li>
                      )}
                      {view.partialCurrency && (
                        <li>
                          <strong>
                            Total parcial: sem cotação {view.currency}/BRL
                            atual, a conversão para a moeda da meta está
                            indisponível.
                          </strong>
                        </li>
                      )}
                    </ul>
                  </div>

                  {view.alerts.length > 0 && (
                    <div className="goals-alerts">
                      <strong>Avisos de compatibilidade</strong>
                      <div className="goals-alerts-stack">
                        {view.alerts.map((alert, i) => (
                          <div
                            data-sensitive
                            key={`${alert.message}-${i}`}
                          >
                            <Alert
                              variant={
                                alert.severity === "error"
                                  ? "error"
                                  : alert.severity === "info"
                                    ? "info"
                                    : "warning"
                              }
                              message={alert.message}
                              className={`goals-alert goals-alert--${alert.severity}`}
                            />
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                </article>
              );
            })}
          </div>
        ) : (
          !showForm && (
            <EmptyState
              icon={<Target size={22} aria-hidden="true" />}
              title="Nenhum objetivo cadastrado"
            >
              Crie um objetivo para acompanhar seu progresso.
            </EmptyState>
          )
        )}
      </div>
      {confirmDialog}
    </section>
  );
}
