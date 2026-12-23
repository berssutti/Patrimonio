import "./family.css";
import React, { useMemo, useState } from "react";
import {
  Calculator,
  LogOut,
  Pencil,
  PiggyBank,
  Plus,
  Scale,
  ShieldCheck,
  Target,
  Trash2,
  UserPlus,
  Users,
  X,
} from "lucide-react";
import { cents } from "../../values";
import { Alert, useSnackbar } from "../../components/Snackbar";
import { NumericInput } from "../../numeric";
import {
  Badge,
  EmptyState,
  Money,
  TableWrap,
  cx,
  formatDate,
  formatMoney,
  formatMonth,
  todayIso,
  useConfirm,
} from "../../ui";
import { EducationPlansSection, SuccessionPlansSection } from "./FamilyPlanning";
import IncomeLossSimulation from "../planning/IncomeLossSimulation";

export type FamilyPageProps = {
  state: Record<string, any>;
  execute: (action: any) => Promise<any>;
  simulate: (action: any) => Promise<any>;
  call: (cmd: string, args?: Record<string, unknown>) => Promise<any>;
  refreshState: () => Promise<void>;
  onSessionExit: () => void;
};

type Item = Record<string, any>;

const MODULES: Array<{ key: string; label: string }> = [
  { key: "overview", label: "Visão geral" },
  { key: "accounts", label: "Contas" },
  { key: "transactions", label: "Transações" },
  { key: "cards", label: "Cartões" },
  { key: "budgets", label: "Orçamento" },
  { key: "investments", label: "Investimentos" },
  { key: "portfolio", label: "Patrimônio" },
  { key: "goals", label: "Objetivos" },
  { key: "simulations", label: "Simulações" },
  { key: "reports", label: "Relatórios" },
  { key: "imports", label: "Importações" },
  { key: "openFinance", label: "Open Finance" },
  { key: "ai", label: "Assistente IA" },
  { key: "family", label: "Família" },
  { key: "sync", label: "Sincronização" },
];

const VISIBILITIES: Array<{ value: string; label: string }> = [
  { value: "private", label: "Privado" },
  { value: "aggregate", label: "Apenas totais" },
  { value: "shared", label: "Compartilhado (somente leitura)" },
  { value: "joint", label: "Conjunto" },
];

type PermissionFlags = {
  readOnly: boolean;
  manageUsers: boolean;
  viewAggregates: boolean;
  exportData: boolean;
  manageIntegrations: boolean;
};

type ProfileDraft = {
  name: string;
  role: string;
  memberId: string;
  active: boolean;
  pin: string;
  clearPin: boolean;
  modules: Record<string, boolean>;
  flags: PermissionFlags;
};

function roleLabel(role: string): string {
  if (role === "owner") return "Proprietário";
  if (role === "adult") return "Adulto";
  if (role === "dependent") return "Dependente";
  return role || "—";
}

function visibilityLabel(value: string): string {
  return VISIBILITIES.find((item) => item.value === value)?.label || value;
}

function defaultModules(role: string): Record<string, boolean> {
  const modules: Record<string, boolean> = {};
  for (const { key } of MODULES) modules[key] = true;
  if (role === "adult") {
    modules.imports = false;
    modules.openFinance = false;
    modules.sync = false;
  } else if (role === "dependent") {
    const allowed = new Set([
      "overview",
      "accounts",
      "transactions",
      "cards",
      "budgets",
      "goals",
      "simulations",
      "portfolio",
      "family",
    ]);
    for (const { key } of MODULES) modules[key] = allowed.has(key);
  }
  return modules;
}

function defaultFlags(role: string): PermissionFlags {
  if (role === "owner") {
    return {
      readOnly: false,
      manageUsers: true,
      viewAggregates: true,
      exportData: true,
      manageIntegrations: true,
    };
  }
  if (role === "dependent") {
    return {
      readOnly: true,
      manageUsers: false,
      viewAggregates: false,
      exportData: false,
      manageIntegrations: false,
    };
  }
  return {
    readOnly: false,
    manageUsers: false,
    viewAggregates: true,
    exportData: true,
    manageIntegrations: false,
  };
}

function permissionsFor(role: string, modules: Record<string, boolean>, flags: PermissionFlags) {
  if (role === "owner") {
    return { modules: defaultModules("owner"), ...defaultFlags("owner") };
  }
  return { modules: { ...modules }, ...flags };
}

function draftForRole(role: string): ProfileDraft {
  return {
    name: "",
    role,
    memberId: "",
    active: true,
    pin: "",
    clearPin: false,
    modules: defaultModules(role),
    flags: defaultFlags(role),
  };
}

function draftFromUser(user: Item): ProfileDraft {
  const role = String(user.role || "adult");
  const modules = defaultModules(role);
  const sourceModules = user.permissions?.modules || {};
  for (const { key } of MODULES) {
    if (typeof sourceModules[key] === "boolean") modules[key] = sourceModules[key];
  }
  const flags = defaultFlags(role);
  const flagKeys = Object.keys(flags) as Array<keyof PermissionFlags>;
  for (const key of flagKeys) {
    if (typeof user.permissions?.[key] === "boolean") flags[key] = user.permissions[key];
  }
  if (role === "owner") {
    return {
      ...draftForRole("owner"),
      name: String(user.name || ""),
      memberId: String(user.memberId || ""),
      active: user.active !== false,
    };
  }
  return {
    name: String(user.name || ""),
    role,
    memberId: String(user.memberId || ""),
    active: user.active !== false,
    pin: "",
    clearPin: false,
    modules,
    flags,
  };
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function asArray(value: any): Item[] {
  return Array.isArray(value) ? value : [];
}

function numberOrNull(value: any): number | null {
  const n = typeof value === "string" ? Number(value) : value;
  return typeof n === "number" && Number.isFinite(n) ? n : null;
}

function bpsPercent(bps: number | null | undefined): string {
  if (bps == null || !Number.isFinite(bps)) return "—";
  return new Intl.NumberFormat("pt-BR", {
    style: "percent",
    maximumFractionDigits: 2,
  }).format(bps / 10000);
}

function extractExpenseSplitPreview(result: any): Item | null {
  if (!result || typeof result !== "object") return null;
  const direct = result.expenseSplitPreview || result.result?.expenseSplitPreview;
  if (direct && typeof direct === "object") return direct;
  if (Array.isArray(result.splits)) return result;
  if (result.result && Array.isArray(result.result.splits)) return result.result;
  return null;
}

export default function FamilyPage({
  state,
  execute,
  simulate,
  call,
  refreshState,
  onSessionExit,
}: FamilyPageProps) {
  const snackbar = useSnackbar();
  const { confirm, confirmDialog } = useConfirm();

  const users = asArray(state.users);
  const members = asArray(state.members);
  const goals = asArray(state.goals);
  const transactions = asArray(state.transactions);
  const accounts = asArray(state.accounts);
  const goalContributions = asArray(state.goalContributions);
  const goalContributionSummary: Item = state.goalContributionSummary || {};
  const expenseSplit: Item | null = state.expenseSplit || null;
  const privacy: Item = state.privacy || {};

  const asOf = useMemo(() => {
    const raw = String(state.asOf || "");
    return /^\d{4}-\d{2}-\d{2}/.test(raw) ? raw.slice(0, 10) : todayIso();
  }, [state.asOf]);

  const legacyNoUsers =
    users.length === 0 && (privacy.legacy === true || !privacy.userId);
  const permissionFlags = (privacy.permissions || {}) as Item;
  const manageUsers =
    permissionFlags.manageUsers === true || privacy.manageUsers === true;
  const canManageUsers = manageUsers || legacyNoUsers;
  const readOnly =
    privacy.readOnly === true || permissionFlags.readOnly === true;
  const canWrite = !readOnly;

  const memberById = useMemo(() => {
    const map = new Map<string, Item>();
    for (const member of members) map.set(String(member.id), member);
    return map;
  }, [members]);

  const memberName = (id: any): string => {
    const found = memberById.get(String(id || ""));
    return found ? String(found.name || "") : "";
  };

  const accountsById = useMemo(() => {
    const map = new Map<string, Item>();
    for (const account of accounts) map.set(String(account.id), account);
    return map;
  }, [accounts]);

  const activeUser = users.find((user) => String(user.id) === String(privacy.userId || ""));
  const activeProfileName = legacyNoUsers
    ? ""
    : String(privacy.name || activeUser?.name || "");
  const activeMemberName =
    privacy.memberId && memberName(privacy.memberId)
      ? memberName(privacy.memberId)
      : "";

  // ---------- Perfis ----------
  const [showProfileForm, setShowProfileForm] = useState(false);
  const [editingUser, setEditingUser] = useState<Item | null>(null);
  const [profileDraft, setProfileDraft] = useState<ProfileDraft>(() =>
    draftForRole("owner"),
  );
  const [profileError, setProfileError] = useState("");
  const [savingProfile, setSavingProfile] = useState(false);
  const [togglingUserId, setTogglingUserId] = useState("");
  const [switchingProfile, setSwitchingProfile] = useState(false);

  function openNewProfile() {
    setEditingUser(null);
    setProfileDraft(draftForRole(legacyNoUsers ? "owner" : "adult"));
    setProfileError("");
    setShowProfileForm(true);
  }

  function openEditProfile(user: Item) {
    setEditingUser(user);
    setProfileDraft(draftFromUser(user));
    setProfileError("");
    setShowProfileForm(true);
  }

  function closeProfileForm() {
    setShowProfileForm(false);
    setEditingUser(null);
    setProfileError("");
  }

  function changeProfileRole(role: string) {
    setProfileDraft((draft) => ({
      ...draftForRole(role),
      name: draft.name,
      memberId: draft.memberId,
      active: draft.active,
      pin: draft.pin,
      clearPin: draft.clearPin,
      role,
    }));
  }

  async function submitProfile(event: React.FormEvent) {
    event.preventDefault();
    setProfileError("");
    const name = profileDraft.name.trim();
    if (!name) {
      setProfileError("Informe o nome do perfil.");
      return;
    }
    if (name.length > 80) {
      setProfileError("O nome do perfil deve ter no máximo 80 caracteres.");
      return;
    }
    const pin = profileDraft.pin.trim();
    if (!profileDraft.clearPin && pin && !/^\d{4,12}$/.test(pin)) {
      setProfileError("PIN deve ter de 4 a 12 dígitos.");
      return;
    }

    const isFirstProfile = legacyNoUsers && !editingUser;
    const previousIds = users.map((user) => String(user.id));
    const item: Item = {
      name,
      role: profileDraft.role,
      memberId: profileDraft.memberId || undefined,
      active: profileDraft.active,
      permissions: permissionsFor(
        profileDraft.role,
        profileDraft.modules,
        profileDraft.flags,
      ),
    };
    if (editingUser?.id) item.id = editingUser.id;
    if (pin && !profileDraft.clearPin) item.pin = pin;
    if (profileDraft.clearPin && editingUser) item.clearPin = true;

    setSavingProfile(true);
    const token = snackbar.getSessionToken();
    const saveKey = editingUser ? "family.profile.update" : "family.profile.create";
    try {
      const result = await execute({ type: "put", collection: "users", item });
      if (isFirstProfile) {
        const resultUsers = asArray(result?.users);
        const candidates = resultUsers.filter(
          (user) => !previousIds.includes(String(user.id)),
        );
        let created: Item | null =
          candidates.find((user) => String(user.name || "") === name) ||
          candidates[candidates.length - 1] ||
          resultUsers.find((user) => String(user.name || "") === name) ||
          (result?.id && !previousIds.includes(String(result.id)) ? result : null);
        if (!created?.id) {
          // Alguns chamadores não devolvem o snapshot do execute; busca-o
          // em modo somente leitura apenas nesse caso.
          try {
            const snapshot = await simulate({ type: "snapshot" });
            const snapshotUsers = asArray(snapshot?.users);
            const fresh = snapshotUsers.filter(
              (user) => !previousIds.includes(String(user.id)),
            );
            created =
              fresh.find((user) => String(user.name || "") === name) ||
              fresh[fresh.length - 1] ||
              snapshotUsers.find((user) => String(user.name || "") === name) ||
              null;
          } catch {
            created = null;
          }
        }
        if (!created?.id) {
          throw new Error(
            "Perfil criado, mas não foi possível identificar o novo perfil para iniciar a sessão.",
          );
        }
        await call("family_select_user", {
          userId: String(created.id),
          pin: pin || undefined,
        });
        await refreshState();
        if (snackbar.isSessionCurrent(token)) {
          snackbar.success("Primeiro perfil criado. Sessão iniciada.", {
            key: saveKey,
          });
        }
      } else if (snackbar.isSessionCurrent(token)) {
        snackbar.success(editingUser ? "Perfil atualizado." : "Perfil criado.", {
          key: saveKey,
        });
      }
      closeProfileForm();
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(caught), { key: saveKey });
      }
    } finally {
      setSavingProfile(false);
    }
  }

  async function toggleUserActive(user: Item) {
    setProfileError("");
    setTogglingUserId(String(user.id));
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "users",
        item: { ...user, active: !user.active },
      });
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success(user.active ? "Perfil desativado." : "Perfil reativado.", {
          key: "family.profile.toggle",
        });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(caught), { key: "family.profile.toggle" });
      }
    } finally {
      setTogglingUserId("");
    }
  }

  async function switchProfile() {
    setProfileError("");
    setSwitchingProfile(true);
    try {
      await call("family_logout");
      onSessionExit();
    } catch (caught) {
      setProfileError(errorMessage(caught));
    } finally {
      setSwitchingProfile(false);
    }
  }

  // ---------- Integrantes ----------
  const [newMemberName, setNewMemberName] = useState("");
  const [memberError, setMemberError] = useState("");
  const [savingMember, setSavingMember] = useState(false);
  const [editingMember, setEditingMember] = useState<Item | null>(null);
  const [editingMemberName, setEditingMemberName] = useState("");
  // Fase 7A: relacionamento, nascimento, dependência e responsáveis.
  const [newMemberRelationship, setNewMemberRelationship] = useState("");
  const [newMemberBirthDate, setNewMemberBirthDate] = useState("");
  const [newMemberDependent, setNewMemberDependent] = useState(false);
  const [newMemberGuardians, setNewMemberGuardians] = useState<string[]>([]);
  const [editingMemberRelationship, setEditingMemberRelationship] = useState("");
  const [editingMemberBirthDate, setEditingMemberBirthDate] = useState("");
  const [editingMemberDependent, setEditingMemberDependent] = useState(false);
  const [editingMemberGuardians, setEditingMemberGuardians] = useState<string[]>([]);

  function toggleGuardian(list: string[], memberId: string, checked: boolean): string[] {
    return checked
      ? [...list, memberId]
      : list.filter((id) => id !== memberId);
  }

  async function submitNewMember(event: React.FormEvent) {
    event.preventDefault();
    setMemberError("");
    const name = newMemberName.trim();
    if (!name) {
      setMemberError("Informe o nome do integrante.");
      return;
    }
    const relationship = newMemberRelationship.trim();
    if (relationship.length > 60) {
      setMemberError("Relacionamento deve ter no máximo 60 caracteres.");
      return;
    }
    if (
      newMemberBirthDate &&
      (!/^\d{4}-\d{2}-\d{2}$/.test(newMemberBirthDate) || newMemberBirthDate > asOf)
    ) {
      setMemberError("Data de nascimento inválida.");
      return;
    }
    setSavingMember(true);
    const token = snackbar.getSessionToken();
    try {
      const item: Item = { name };
      if (relationship) item.relationship = relationship;
      if (newMemberBirthDate) item.birthDate = newMemberBirthDate;
      if (newMemberDependent) item.isDependent = true;
      if (newMemberGuardians.length) item.guardianIds = [...newMemberGuardians];
      await execute({ type: "put", collection: "members", item });
      setNewMemberName("");
      setNewMemberRelationship("");
      setNewMemberBirthDate("");
      setNewMemberDependent(false);
      setNewMemberGuardians([]);
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Integrante adicionado.", { key: "family.member.create" });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(caught), { key: "family.member.create" });
      }
    } finally {
      setSavingMember(false);
    }
  }

  async function submitRenameMember(event: React.FormEvent) {
    event.preventDefault();
    if (!editingMember) return;
    setMemberError("");
    const name = editingMemberName.trim();
    if (!name) {
      setMemberError("Informe o nome do integrante.");
      return;
    }
    if (editingMemberRelationship.trim().length > 60) {
      setMemberError("Relacionamento deve ter no máximo 60 caracteres.");
      return;
    }
    if (
      editingMemberBirthDate &&
      (!/^\d{4}-\d{2}-\d{2}$/.test(editingMemberBirthDate) ||
        editingMemberBirthDate > asOf)
    ) {
      setMemberError("Data de nascimento inválida.");
      return;
    }
    setSavingMember(true);
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "members",
        item: {
          ...editingMember,
          name,
          relationship: editingMemberRelationship.trim(),
          birthDate: editingMemberBirthDate,
          isDependent: editingMemberDependent,
          guardianIds: [...editingMemberGuardians],
        },
      });
      setEditingMember(null);
      setEditingMemberName("");
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Integrante atualizado.", { key: "family.member.update" });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(caught), { key: "family.member.update" });
      }
    } finally {
      setSavingMember(false);
    }
  }

  async function deleteMember(member: Item) {
    setMemberError("");
    const token = snackbar.getSessionToken();
    const dependents = members.filter((candidate) =>
      asArray(candidate.guardianIds).map(String).includes(String(member.id)),
    );
    const accepted = await confirm({
      title: "Excluir integrante",
      message: dependents.length
        ? `Excluir ${String(member.name || "este integrante")}? Ele é responsável por ${dependents
            .map((d) => String(d.name || "integrante"))
            .join(", ")} e a exclusão será bloqueada enquanto essa referência existir.`
        : `Excluir ${String(member.name || "este integrante")} da lista de integrantes?`,
      confirmLabel: "Confirmar exclusão",
      cancelLabel: "Cancelar",
      tone: "danger",
    });
    if (!accepted) return;
    try {
      await execute({ type: "delete", collection: "members", id: member.id });
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Integrante excluído.", { key: "family.member.delete" });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(caught), { key: "family.member.delete" });
      }
    }
  }

  // ---------- Objetivos compartilhados ----------
  const [goalError, setGoalError] = useState("");
  const [updatingGoalId, setUpdatingGoalId] = useState("");
  const [contributionGoalId, setContributionGoalId] = useState("");
  const [contributionMemberId, setContributionMemberId] = useState("");
  const [contributionAmount, setContributionAmount] = useState("");
  const [contributionDate, setContributionDate] = useState(asOf);
  const [contributionNote, setContributionNote] = useState("");
  const [savingContribution, setSavingContribution] = useState(false);

  const effectiveContributionGoalId =
    contributionGoalId || String(goals[0]?.id || "");
  const effectiveContributionMemberId =
    contributionMemberId || String(members[0]?.id || "");

  const goalById = useMemo(() => {
    const map = new Map<string, Item>();
    for (const goal of goals) map.set(String(goal.id), goal);
    return map;
  }, [goals]);

  async function changeGoalVisibility(goal: Item, visibility: string) {
    setGoalError("");
    setUpdatingGoalId(String(goal.id));
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "goals",
        item: { ...goal, visibility },
      });
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Visibilidade atualizada.", {
          key: "family.goal.visibility",
        });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(caught), { key: "family.goal.visibility" });
      }
    } finally {
      setUpdatingGoalId("");
    }
  }

  async function submitContribution(event: React.FormEvent) {
    event.preventDefault();
    setGoalError("");
    if (!effectiveContributionGoalId) {
      setGoalError("Selecione um objetivo para registrar o aporte.");
      return;
    }
    if (!effectiveContributionMemberId) {
      setGoalError("Selecione um integrante para registrar o aporte.");
      return;
    }
    let amount: number;
    try {
      amount = cents(contributionAmount);
    } catch {
      setGoalError(
        "Valor do aporte: informe um valor em reais com até duas casas decimais.",
      );
      return;
    }
    if (amount <= 0) {
      setGoalError("Valor do aporte: informe um valor maior que zero.");
      return;
    }
    if (!/^\d{4}-\d{2}-\d{2}$/.test(contributionDate)) {
      setGoalError("Data do aporte inválida.");
      return;
    }
    setSavingContribution(true);
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "goalContributions",
        item: {
          goalId: effectiveContributionGoalId,
          memberId: effectiveContributionMemberId,
          amount,
          date: contributionDate,
          note: contributionNote.trim() || undefined,
        },
      });
      setContributionAmount("");
      setContributionNote("");
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Aporte registrado.", { key: "family.contribution.create" });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(caught), { key: "family.contribution.create" });
      }
    } finally {
      setSavingContribution(false);
    }
  }

  async function deleteContribution(contribution: Item) {
    setGoalError("");
    const token = snackbar.getSessionToken();
    const accepted = await confirm({
      title: "Excluir aporte",
      message: "Excluir este aporte do objetivo?",
      confirmLabel: "Confirmar exclusão",
      cancelLabel: "Cancelar",
      tone: "danger",
    });
    if (!accepted) return;
    try {
      await execute({
        type: "delete",
        collection: "goalContributions",
        id: contribution.id,
      });
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Aporte excluído.", { key: "family.contribution.delete" });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(caught), { key: "family.contribution.delete" });
      }
    }
  }

  const recentContributions = [...goalContributions]
    .sort((a, b) =>
      String(b.date || b.createdAt || "").localeCompare(
        String(a.date || a.createdAt || ""),
      ),
    )
    .slice(0, 20);

  // ---------- Divisão de despesas ----------
  const expenseMonths: Item = expenseSplit?.months || {};
  const monthKeys = Object.keys(expenseMonths).sort();
  const [selectedMonth, setSelectedMonth] = useState<string>(() => {
    const initial = String(state.asOf || "").slice(0, 7);
    const keys = Object.keys(state.expenseSplit?.months || {}).sort();
    return initial && keys.includes(initial) ? initial : "all";
  });
  const currentSplit: Item | null =
    selectedMonth === "all"
      ? expenseSplit
      : expenseMonths[selectedMonth] || expenseSplit;

  const eligibleExpenses = useMemo(() => {
    return transactions
      .filter((tx) => {
        if (tx.kind !== "expense") return false;
        if (tx.status === "cancelled" || tx.status === "planned") return false;
        const date = String(tx.date || "").slice(0, 10);
        if (date && date > asOf) return false;
        const account = accountsById.get(String(tx.accountId || ""));
        if (account && account.currency && String(account.currency) !== "BRL")
          return false;
        return true;
      })
      .sort((a, b) => String(b.date || "").localeCompare(String(a.date || "")))
      .slice(0, 200);
  }, [transactions, accountsById, asOf]);

  const [expenseId, setExpenseId] = useState("");
  const effectiveExpenseId =
    expenseId || String(eligibleExpenses[0]?.id || "");
  const [splitMethod, setSplitMethod] = useState("equal");
  const [selectedParticipants, setSelectedParticipants] = useState<string[] | null>(
    null,
  );
  const effectiveParticipants =
    selectedParticipants ?? members.map((member) => String(member.id));
  const [customAmounts, setCustomAmounts] = useState<Record<string, string>>({});
  const [preview, setPreview] = useState<Item | null>(null);
  const [previewExpenseId, setPreviewExpenseId] = useState("");
  const [splitError, setSplitError] = useState("");
  const [calculatingSplit, setCalculatingSplit] = useState(false);
  const [applyingSplit, setApplyingSplit] = useState(false);
  const [removingSplitId, setRemovingSplitId] = useState("");

  function clearPreview() {
    setPreview(null);
    setPreviewExpenseId("");
  }

  function toggleParticipant(memberId: string, checked: boolean) {
    clearPreview();
    const next = checked
      ? [...effectiveParticipants, memberId]
      : effectiveParticipants.filter((id) => id !== memberId);
    // Mantém a ordem dos integrantes na lista.
    setSelectedParticipants(
      members.map((m) => String(m.id)).filter((id) => next.includes(id)),
    );
  }

  async function calculateSplit(event: React.FormEvent) {
    event.preventDefault();
    setSplitError("");
    clearPreview();
    const expense = eligibleExpenses.find(
      (tx) => String(tx.id) === effectiveExpenseId,
    );
    if (!expense) {
      setSplitError("Selecione uma despesa para dividir.");
      return;
    }
    if (!effectiveParticipants.length) {
      setSplitError("Selecione ao menos um integrante participante.");
      return;
    }

    const parameters: Item = {
      expenseId: effectiveExpenseId,
      method: splitMethod,
      memberIds: effectiveParticipants,
    };

    if (splitMethod === "custom") {
      const splits: Array<{ memberId: string; amount: number }> = [];
      for (const memberId of effectiveParticipants) {
        let amount: number;
        try {
          amount = cents(customAmounts[memberId] || "");
        } catch {
          setSplitError(
            `Valor para ${memberName(memberId) || "integrante"}: informe um valor em reais com até duas casas decimais.`,
          );
          return;
        }
        if (amount <= 0) {
          setSplitError(
            `Valor para ${memberName(memberId) || "integrante"}: informe um valor maior que zero.`,
          );
          return;
        }
        splits.push({ memberId, amount });
      }
      const total = splits.reduce((sum, split) => sum + split.amount, 0);
      if (total !== Number(expense.amount)) {
        setSplitError(
          `A soma dos valores personalizados deve ser igual ao valor da despesa (${formatMoney(numberOrNull(expense.amount))}).`,
        );
        return;
      }
      parameters.splits = splits;
    }

    setCalculatingSplit(true);
    try {
      const result = await simulate({
        type: "expense_split_preview",
        parameters,
      });
      const extracted = extractExpenseSplitPreview(result);
      if (!extracted || !Array.isArray(extracted.splits)) {
        throw new Error(
          "Resposta inesperada do cálculo de divisão: prévia não retornada.",
        );
      }
      setPreview(extracted);
      setPreviewExpenseId(effectiveExpenseId);
    } catch (caught) {
      setSplitError(errorMessage(caught));
    } finally {
      setCalculatingSplit(false);
    }
  }

  async function applySplit() {
    setSplitError("");
    const expense = transactions.find(
      (tx) => String(tx.id) === previewExpenseId,
    );
    if (!expense || !preview) {
      setSplitError("Calcule a divisão antes de aplicar.");
      return;
    }
    setApplyingSplit(true);
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "transactions",
        item: {
          ...expense,
          splits: (preview.splits as Item[]).map(
            ({ memberId, amount }: Item) => ({ memberId, amount }),
          ),
          splitMode: preview.method,
        },
      });
      clearPreview();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Divisão aplicada.", { key: "family.split.apply" });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(caught), { key: "family.split.apply" });
      }
    } finally {
      setApplyingSplit(false);
    }
  }

  async function removeSplit(tx: Item) {
    setSplitError("");
    setRemovingSplitId(String(tx.id));
    const token = snackbar.getSessionToken();
    try {
      await execute({
        type: "put",
        collection: "transactions",
        item: { ...tx, splits: [] },
      });
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Divisão removida.", { key: "family.split.remove" });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(caught), { key: "family.split.remove" });
      }
    } finally {
      setRemovingSplitId("");
    }
  }

  const dividedExpenses = transactions.filter(
    (tx) => Array.isArray(tx.splits) && tx.splits.length > 0,
  );

  const previewSplits: Item[] = Array.isArray(preview?.splits)
    ? preview.splits
    : [];
  const previewWarnings: string[] = Array.isArray(preview?.warnings)
    ? preview.warnings.filter((item: any) => typeof item === "string")
    : [];

  const isOwnerDraft = profileDraft.role === "owner";

  return (
    <div className="family-page">
      {/* ================= Perfis ================= */}
      <section className="card family-section" aria-labelledby="family-perfis-title">
        <div className="panel-head">
          <div>
            <h2 id="family-perfis-title">Perfis</h2>
            <p className="subtitle">
              Perfis controlam quem pode ver e editar os dados do espaço, com
              permissões por módulo.
            </p>
          </div>
          <div className="actions">
            {users.length > 0 && (
              <button
                type="button"
                className="button secondary"
                onClick={() => void switchProfile()}
                disabled={switchingProfile}
              >
                <LogOut size={16} aria-hidden="true" />
                <span>Trocar perfil</span>
              </button>
            )}
            {canManageUsers && canWrite && (
              <button
                type="button"
                className="button"
                onClick={openNewProfile}
                disabled={savingProfile}
              >
                <UserPlus size={16} aria-hidden="true" />
                <span>Novo perfil</span>
              </button>
            )}
          </div>
        </div>

        <div className="family-active-profile">
          {legacyNoUsers ? (
            <>
              <Badge tone="info">Sem perfis</Badge>
              <p className="muted">
                Modo legado: ainda não há perfis. Crie o primeiro perfil para
                ativar o controle de acesso.
              </p>
            </>
          ) : (
            <>
              <strong>{activeProfileName || "Perfil sem nome"}</strong>
              <Badge tone="info">{roleLabel(String(privacy.role || activeUser?.role || ""))}</Badge>
              <span className="muted">
                {activeMemberName
                  ? `Integrante vinculado: ${activeMemberName}`
                  : "Sem integrante vinculado"}
              </span>
              {readOnly && <Badge tone="warning">Somente leitura</Badge>}
              {manageUsers && <Badge tone="positive">Gerencia perfis</Badge>}
            </>
          )}
        </div>

        {profileError && <Alert variant="error" message={profileError} />}

        {showProfileForm && canManageUsers && canWrite && (
          <form className="family-profile-form" onSubmit={submitProfile} noValidate>
            <h3>{editingUser ? "Editar perfil" : "Novo perfil"}</h3>
            <div className="form-grid">
              <label className="field" htmlFor="family-profile-name">
                <span>Nome do perfil</span>
                <input
                  id="family-profile-name"
                  type="text"
                  value={profileDraft.name}
                  onChange={(e) =>
                    setProfileDraft((d) => ({ ...d, name: e.target.value }))
                  }
                  placeholder="Ex.: Ana"
                />
              </label>
              <label className="field" htmlFor="family-profile-role">
                <span>Papel do perfil</span>
                <select
                  id="family-profile-role"
                  value={profileDraft.role}
                  onChange={(e) => changeProfileRole(e.target.value)}
                >
                  <option value="owner">Proprietário</option>
                  <option value="adult">Adulto</option>
                  <option value="dependent">Dependente</option>
                </select>
              </label>
              <label className="field" htmlFor="family-profile-member">
                <span>Integrante vinculado ao perfil</span>
                <select
                  id="family-profile-member"
                  value={profileDraft.memberId}
                  onChange={(e) =>
                    setProfileDraft((d) => ({ ...d, memberId: e.target.value }))
                  }
                >
                  <option value="">Nenhum integrante</option>
                  {members.map((member) => (
                    <option key={String(member.id)} value={String(member.id)}>
                      {String(member.name || "Integrante sem nome")}
                    </option>
                  ))}
                </select>
              </label>
              <label className="field" htmlFor="family-profile-pin">
                <span>PIN do perfil (opcional, 4 a 12 dígitos)</span>
                <input
                  id="family-profile-pin"
                  type="password"
                  inputMode="numeric"
                  autoComplete="off"
                  value={profileDraft.pin}
                  disabled={profileDraft.clearPin}
                  onChange={(e) =>
                    setProfileDraft((d) => ({
                      ...d,
                      pin: e.target.value.replace(/\D/g, ""),
                    }))
                  }
                />
              </label>
            </div>

            {editingUser && editingUser.hasPin && (
              <label className="checkbox-field family-check-row" htmlFor="family-profile-clear-pin">
                <input
                  id="family-profile-clear-pin"
                  type="checkbox"
                  checked={profileDraft.clearPin}
                  onChange={(e) =>
                    setProfileDraft((d) => ({ ...d, clearPin: e.target.checked }))
                  }
                />
                <span>Remover PIN</span>
              </label>
            )}

            <fieldset className="family-permissions" disabled={isOwnerDraft}>
              <legend>Módulos permitidos</legend>
              {isOwnerDraft && (
                <p className="muted family-owner-note">
                  Perfis proprietários têm acesso completo a todos os módulos.
                </p>
              )}
              <div className="family-permission-grid">
                {MODULES.map((mod) => (
                  <label className="family-check" key={mod.key}>
                    <input
                      type="checkbox"
                      checked={isOwnerDraft ? true : !!profileDraft.modules[mod.key]}
                      onChange={(e) =>
                        setProfileDraft((d) => ({
                          ...d,
                          modules: { ...d.modules, [mod.key]: e.target.checked },
                        }))
                      }
                    />
                    <span>{mod.label}</span>
                  </label>
                ))}
              </div>
            </fieldset>

            <fieldset className="family-permissions" disabled={isOwnerDraft}>
              <legend>Permissões do perfil</legend>
              <div className="family-permission-grid">
                <label className="family-check">
                  <input
                    type="checkbox"
                    checked={isOwnerDraft ? false : profileDraft.flags.readOnly}
                    onChange={(e) =>
                      setProfileDraft((d) => ({
                        ...d,
                        flags: { ...d.flags, readOnly: e.target.checked },
                      }))
                    }
                  />
                  <span>Somente leitura</span>
                </label>
                <label className="family-check">
                  <input
                    type="checkbox"
                    checked={profileDraft.flags.viewAggregates}
                    onChange={(e) =>
                      setProfileDraft((d) => ({
                        ...d,
                        flags: { ...d.flags, viewAggregates: e.target.checked },
                      }))
                    }
                  />
                  <span>Ver totais agregados dos demais</span>
                </label>
                <label className="family-check">
                  <input
                    type="checkbox"
                    checked={profileDraft.flags.exportData}
                    onChange={(e) =>
                      setProfileDraft((d) => ({
                        ...d,
                        flags: { ...d.flags, exportData: e.target.checked },
                      }))
                    }
                  />
                  <span>Exportar dados</span>
                </label>
                <label className="family-check">
                  <input
                    type="checkbox"
                    checked={profileDraft.flags.manageIntegrations}
                    onChange={(e) =>
                      setProfileDraft((d) => ({
                        ...d,
                        flags: { ...d.flags, manageIntegrations: e.target.checked },
                      }))
                    }
                  />
                  <span>Gerenciar integrações</span>
                </label>
                <label className="family-check">
                  <input
                    type="checkbox"
                    checked={profileDraft.flags.manageUsers}
                    onChange={(e) =>
                      setProfileDraft((d) => ({
                        ...d,
                        flags: { ...d.flags, manageUsers: e.target.checked },
                      }))
                    }
                  />
                  <span>Gerenciar perfis</span>
                </label>
              </div>
            </fieldset>

            <label className="checkbox-field family-check-row" htmlFor="family-profile-active">
              <input
                id="family-profile-active"
                type="checkbox"
                checked={profileDraft.active}
                disabled={!!editingUser && String(editingUser.id) === String(privacy.userId || "")}
                onChange={(e) =>
                  setProfileDraft((d) => ({ ...d, active: e.target.checked }))
                }
              />
              <span>Perfil ativo</span>
            </label>
            {!!editingUser && String(editingUser.id) === String(privacy.userId || "") && (
              <p className="field-hint">Você não pode desativar o perfil em uso.</p>
            )}

            <div className="modal-actions family-form-actions">
              <button
                type="button"
                className="button secondary"
                onClick={closeProfileForm}
                disabled={savingProfile}
              >
                <X size={16} aria-hidden="true" />
                <span>Cancelar</span>
              </button>
              <button type="submit" className="button" disabled={savingProfile}>
                <ShieldCheck size={16} aria-hidden="true" />
                <span>{savingProfile ? "Salvando..." : editingUser ? "Salvar perfil" : "Criar perfil"}</span>
              </button>
            </div>
          </form>
        )}

        {users.length ? (
          <TableWrap className="family-table-wrap">
            <table className="list family-table">
              <thead>
                <tr>
                  <th>Perfil</th>
                  <th>Papel</th>
                  <th>Integrante</th>
                  <th>PIN</th>
                  <th>Status</th>
                  {canManageUsers && canWrite && <th>Ações</th>}
                </tr>
              </thead>
              <tbody>
                {users.map((user) => {
                  const isSelf =
                    String(user.id) === String(privacy.userId || "");
                  return (
                    <tr key={String(user.id)}>
                      <td>
                        <span className="cell-primary">{String(user.name || "Perfil sem nome")}</span>
                        {isSelf && <span className="cell-sub">Perfil ativo agora</span>}
                      </td>
                      <td>{roleLabel(String(user.role || ""))}</td>
                      <td>
                        {user.memberId
                          ? memberName(user.memberId) || "—"
                          : "—"}
                      </td>
                      <td>
                        {user.hasPin ? (
                          <Badge tone="info">PIN ativo</Badge>
                        ) : (
                          <Badge>Sem PIN</Badge>
                        )}
                      </td>
                      <td>
                        {user.active === false ? (
                          <Badge>Inativo</Badge>
                        ) : (
                          <Badge tone="positive">Ativo</Badge>
                        )}
                      </td>
                      {canManageUsers && canWrite && (
                        <td className="table-actions">
                          <button
                            type="button"
                            className="icon-button"
                            aria-label={`Editar perfil ${String(user.name || "")}`}
                            onClick={() => openEditProfile(user)}
                          >
                            <Pencil size={15} aria-hidden="true" />
                            Editar
                          </button>
                          <button
                            type="button"
                            className="button secondary small"
                            aria-label={`${user.active === false ? "Reativar" : "Desativar"} perfil ${String(user.name || "")}`}
                            disabled={
                              togglingUserId === String(user.id) ||
                              (isSelf && user.active !== false)
                            }
                            title={
                              isSelf && user.active !== false
                                ? "Você não pode desativar o perfil em uso."
                                : undefined
                            }
                            onClick={() => void toggleUserActive(user)}
                          >
                            {user.active === false ? "Reativar" : "Desativar"}
                          </button>
                        </td>
                      )}
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </TableWrap>
        ) : (
          <EmptyState
            icon={<Users size={22} aria-hidden="true" />}
            title="Nenhum perfil cadastrado"
          >
            Crie o primeiro perfil para ativar a seleção de usuário e as
            permissões por módulo.
          </EmptyState>
        )}

        {!canManageUsers && users.length > 0 && (
          <p className="muted family-note">
            Seu perfil não tem permissão para gerenciar perfis. Apenas perfis
            com “Gerenciar perfis” podem criar ou editar usuários.
          </p>
        )}
      </section>

      {/* ================= Integrantes ================= */}
      <section className="card family-section" aria-labelledby="family-integrantes-title">
        <div className="panel-head">
          <div>
            <h2 id="family-integrantes-title">Integrantes</h2>
            <p className="subtitle">
              Pessoas da família que podem ser vinculadas a perfis, objetivos e
              despesas.
            </p>
          </div>
        </div>

        {memberError && <Alert variant="error" message={memberError} />}

        {canManageUsers && canWrite && (
          <form className="family-inline-form" onSubmit={submitNewMember} noValidate>
            <label className="field family-inline-field" htmlFor="family-new-member-name">
              <span>Nome do novo integrante</span>
              <input
                id="family-new-member-name"
                type="text"
                value={newMemberName}
                onChange={(e) => setNewMemberName(e.target.value)}
                placeholder="Ex.: Ana"
              />
            </label>
            <label className="field family-inline-field" htmlFor="family-new-member-relationship">
              <span>Relacionamento do novo integrante</span>
              <input
                id="family-new-member-relationship"
                type="text"
                value={newMemberRelationship}
                onChange={(e) => setNewMemberRelationship(e.target.value)}
                placeholder="Ex.: filho(a), cônjuge"
                list="family-relationship-suggestions"
              />
              <datalist id="family-relationship-suggestions">
                <option value="cônjuge/companheiro(a)" />
                <option value="filho(a)" />
                <option value="pai/mãe" />
                <option value="irmão/irmã" />
                <option value="outro" />
              </datalist>
            </label>
            <label className="field family-inline-field" htmlFor="family-new-member-birthdate">
              <span>Data de nascimento do novo integrante</span>
              <input
                id="family-new-member-birthdate"
                type="date"
                value={newMemberBirthDate}
                onChange={(e) => setNewMemberBirthDate(e.target.value)}
              />
            </label>
            <label className="checkbox-field family-check-row" htmlFor="family-new-member-dependent">
              <input
                id="family-new-member-dependent"
                type="checkbox"
                checked={newMemberDependent}
                onChange={(e) => setNewMemberDependent(e.target.checked)}
              />
              <span>Novo integrante dependente</span>
            </label>
            {members.length > 0 && (
              <fieldset className="family-permissions family-inline-field">
                <legend>Responsáveis pelo novo integrante</legend>
                <div className="family-permission-grid">
                  {members.map((member) => (
                    <label className="family-check" key={String(member.id)}>
                      <input
                        type="checkbox"
                        checked={newMemberGuardians.includes(String(member.id))}
                        onChange={(e) =>
                          setNewMemberGuardians((prev) =>
                            toggleGuardian(prev, String(member.id), e.target.checked),
                          )
                        }
                      />
                      <span>{String(member.name || "Integrante sem nome")}</span>
                    </label>
                  ))}
                </div>
              </fieldset>
            )}
            <button type="submit" className="button" disabled={savingMember}>
              <Plus size={16} aria-hidden="true" />
              <span>Adicionar integrante</span>
            </button>
          </form>
        )}

        {members.length ? (
          <TableWrap className="family-table-wrap">
            <table className="list family-table">
              <thead>
                <tr>
                  <th>Integrante</th>
                  <th>Relacionamento</th>
                  <th>Nascimento</th>
                  <th>Dependente</th>
                  <th>Responsáveis</th>
                  {canManageUsers && canWrite && <th>Ações</th>}
                </tr>
              </thead>
              <tbody>
                {members.map((member) => (
                  <tr key={String(member.id)}>
                    <td>
                      {editingMember && String(editingMember.id) === String(member.id) ? (
                        <form
                          className="family-inline-form family-rename-form"
                          onSubmit={submitRenameMember}
                          noValidate
                        >
                          <label
                            className="field family-inline-field"
                            htmlFor={`family-rename-member-${String(member.id)}`}
                          >
                            <span>Novo nome do integrante</span>
                            <input
                              id={`family-rename-member-${String(member.id)}`}
                              type="text"
                              value={editingMemberName}
                              onChange={(e) => setEditingMemberName(e.target.value)}
                            />
                          </label>
                          <label
                            className="field family-inline-field"
                            htmlFor={`family-edit-member-relationship-${String(member.id)}`}
                          >
                            <span>Relacionamento do integrante</span>
                            <input
                              id={`family-edit-member-relationship-${String(member.id)}`}
                              type="text"
                              value={editingMemberRelationship}
                              onChange={(e) => setEditingMemberRelationship(e.target.value)}
                              placeholder="Ex.: filho(a), cônjuge"
                              list="family-relationship-suggestions"
                            />
                          </label>
                          <label
                            className="field family-inline-field"
                            htmlFor={`family-edit-member-birthdate-${String(member.id)}`}
                          >
                            <span>Data de nascimento do integrante</span>
                            <input
                              id={`family-edit-member-birthdate-${String(member.id)}`}
                              type="date"
                              value={editingMemberBirthDate}
                              onChange={(e) => setEditingMemberBirthDate(e.target.value)}
                            />
                          </label>
                          <label
                            className="checkbox-field family-check-row"
                            htmlFor={`family-edit-member-dependent-${String(member.id)}`}
                          >
                            <input
                              id={`family-edit-member-dependent-${String(member.id)}`}
                              type="checkbox"
                              checked={editingMemberDependent}
                              onChange={(e) => setEditingMemberDependent(e.target.checked)}
                            />
                            <span>Integrante dependente</span>
                          </label>
                          <fieldset className="family-permissions family-inline-field">
                            <legend>Responsáveis pelo integrante</legend>
                            <div className="family-permission-grid">
                              {members
                                .filter((candidate) => String(candidate.id) !== String(member.id))
                                .map((candidate) => (
                                  <label className="family-check" key={String(candidate.id)}>
                                    <input
                                      type="checkbox"
                                      checked={editingMemberGuardians.includes(String(candidate.id))}
                                      onChange={(e) =>
                                        setEditingMemberGuardians((prev) =>
                                          toggleGuardian(prev, String(candidate.id), e.target.checked),
                                        )
                                      }
                                    />
                                    <span>{String(candidate.name || "Integrante sem nome")}</span>
                                  </label>
                                ))}
                            </div>
                          </fieldset>
                          <button type="submit" className="button small" disabled={savingMember}>
                            Salvar
                          </button>
                          <button
                            type="button"
                            className="button secondary small"
                            onClick={() => setEditingMember(null)}
                          >
                            Cancelar
                          </button>
                        </form>
                      ) : (
                        <span className="cell-primary">
                          {String(member.name || "Integrante sem nome")}
                        </span>
                      )}
                    </td>
                    <td>{String(member.relationship || "—")}</td>
                    <td>{member.birthDate ? formatDate(String(member.birthDate)) : "—"}</td>
                    <td>
                      {member.isDependent ? (
                        <Badge tone="info">Dependente</Badge>
                      ) : (
                        "Não"
                      )}
                    </td>
                    <td>
                      {asArray(member.guardianIds).length
                        ? asArray(member.guardianIds)
                            .map((guardianId) => memberName(guardianId) || "Integrante")
                            .join(", ")
                        : "—"}
                    </td>
                    {canManageUsers && canWrite && (
                      <td className="table-actions">
                        <button
                          type="button"
                          className="icon-button"
                          aria-label={`Renomear integrante ${String(member.name || "")}`}
                          onClick={() => {
                            setEditingMember(member);
                            setEditingMemberName(String(member.name || ""));
                            setEditingMemberRelationship(String(member.relationship || ""));
                            setEditingMemberBirthDate(String(member.birthDate || ""));
                            setEditingMemberDependent(member.isDependent === true);
                            setEditingMemberGuardians(
                              asArray(member.guardianIds).map(String),
                            );
                            setMemberError("");
                          }}
                        >
                          <Pencil size={15} aria-hidden="true" />
                          Renomear
                        </button>
                        <button
                          type="button"
                          className="icon-button danger"
                          aria-label={`Excluir integrante ${String(member.name || "")}`}
                          onClick={() => void deleteMember(member)}
                        >
                          <Trash2 size={15} aria-hidden="true" />
                          Excluir
                        </button>
                      </td>
                    )}
                  </tr>
                ))}
              </tbody>
            </table>
          </TableWrap>
        ) : (
          <EmptyState
            icon={<Users size={22} aria-hidden="true" />}
            title="Nenhum integrante cadastrado"
          >
            Adicione integrantes para identificar titulares, responsáveis por
            objetivos e participantes de divisões.
          </EmptyState>
        )}
      </section>

      {/* ================= Objetivos compartilhados ================= */}
      <section className="card family-section" aria-labelledby="family-objetivos-title">
        <div className="panel-head">
          <div>
            <h2 id="family-objetivos-title">Objetivos compartilhados</h2>
            <p className="subtitle">
              Visibilidade de cada objetivo e aportes registrados por integrante.
            </p>
          </div>
          <Target size={20} className="family-section-icon" aria-hidden="true" />
        </div>

        {goalError && <Alert variant="error" message={goalError} />}

        {goals.length ? (
          <TableWrap className="family-table-wrap">
            <table className="list family-table">
              <thead>
                <tr>
                  <th>Objetivo</th>
                  <th>Responsável</th>
                  <th>Visibilidade</th>
                  <th className="num">Meta</th>
                  <th className="num">Acumulado</th>
                  <th className="num">Total aportado</th>
                </tr>
              </thead>
              <tbody>
                {goals.map((goal) => {
                  const summary = goalContributionSummary[String(goal.id)] || null;
                  const byMember: Item = summary?.byMember || {};
                  const byMemberEntries = Object.entries(byMember);
                  const accumulated =
                    numberOrNull(state.goalProgress?.[String(goal.id)]?.current) ??
                    numberOrNull(goal.current) ??
                    numberOrNull(goal.currentAmount);
                  const target =
                    numberOrNull(goal.target) ??
                    numberOrNull(goal.targetAmount) ??
                    numberOrNull(goal.amount);
                  const visibility = String(goal.visibility || "joint");
                  const goalCurrency =
                    String(goal.currency || state.goalProgress?.[String(goal.id)]?.currency || "BRL");
                  return (
                    <tr key={String(goal.id)}>
                      <td>
                        <span className="cell-primary">
                          {String(goal.name || "Objetivo sem nome")}
                        </span>
                        {!!byMemberEntries.length && (
                          <span className="cell-sub">
                            {byMemberEntries
                              .map(
                                ([memberId, total]) =>
                                  `${memberName(memberId) || "Integrante"}: ${formatMoney(numberOrNull(total))}`,
                              )
                              .join(" · ")}
                          </span>
                        )}
                      </td>
                      <td>
                        {String(goal.ownerKind || "").toLowerCase().includes("family")
                          ? "Família"
                          : goal.memberId
                            ? memberName(goal.memberId) || "—"
                            : "—"}
                      </td>
                      <td>
                        {canWrite ? (
                          <select
                            aria-label={`Visibilidade do objetivo ${String(goal.name || "sem nome")}`}
                            value={VISIBILITIES.some((v) => v.value === visibility) ? visibility : "joint"}
                            disabled={updatingGoalId === String(goal.id)}
                            onChange={(e) =>
                              void changeGoalVisibility(goal, e.target.value)
                            }
                          >
                            {VISIBILITIES.map((item) => (
                              <option key={item.value} value={item.value}>
                                {item.label}
                              </option>
                            ))}
                          </select>
                        ) : (
                          <Badge tone="info">{visibilityLabel(visibility)}</Badge>
                        )}
                      </td>
                      <td className="num">
                        <Money value={target} currency={goalCurrency} />
                      </td>
                      <td className="num">
                        <Money value={accumulated} currency={goalCurrency} />
                      </td>
                      <td className="num">
                        <Money value={numberOrNull(summary?.total)} />
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </TableWrap>
        ) : (
          <EmptyState
            icon={<Target size={22} aria-hidden="true" />}
            title="Nenhum objetivo cadastrado"
          >
            Objetivos compartilhados aparecerão aqui assim que forem criados.
          </EmptyState>
        )}

        {canWrite && goals.length > 0 && members.length > 0 && (
          <form className="family-subform" onSubmit={submitContribution} noValidate>
            <h3>Registrar aporte</h3>
            <div className="form-grid">
              <label className="field" htmlFor="family-contribution-goal">
                <span>Objetivo do aporte</span>
                <select
                  id="family-contribution-goal"
                  value={effectiveContributionGoalId}
                  onChange={(e) => setContributionGoalId(e.target.value)}
                >
                  {goals.map((goal) => (
                    <option key={String(goal.id)} value={String(goal.id)}>
                      {String(goal.name || "Objetivo sem nome")}
                    </option>
                  ))}
                </select>
              </label>
              <label className="field" htmlFor="family-contribution-member">
                <span>Integrante do aporte</span>
                <select
                  id="family-contribution-member"
                  value={effectiveContributionMemberId}
                  onChange={(e) => setContributionMemberId(e.target.value)}
                >
                  {members.map((member) => (
                    <option key={String(member.id)} value={String(member.id)}>
                      {String(member.name || "Integrante sem nome")}
                    </option>
                  ))}
                </select>
              </label>
              <label className="field" htmlFor="family-contribution-amount">
                <span>Valor do aporte (R$)</span>
                <NumericInput
                  id="family-contribution-amount"
                  format="money"
                  currency="BRL"
                  value={contributionAmount}
                  onChange={setContributionAmount}
                  placeholder="0,00"
                />
              </label>
              <label className="field" htmlFor="family-contribution-date">
                <span>Data do aporte</span>
                <input
                  id="family-contribution-date"
                  type="date"
                  value={contributionDate}
                  onChange={(e) => setContributionDate(e.target.value)}
                />
              </label>
              <label className="field field--full" htmlFor="family-contribution-note">
                <span>Observação do aporte (opcional)</span>
                <input
                  id="family-contribution-note"
                  type="text"
                  value={contributionNote}
                  onChange={(e) => setContributionNote(e.target.value)}
                  placeholder="Ex.: aporte mensal"
                />
              </label>
            </div>
            <div className="actions">
              <button type="submit" className="button" disabled={savingContribution}>
                <PiggyBank size={16} aria-hidden="true" />
                <span>{savingContribution ? "Registrando..." : "Registrar aporte"}</span>
              </button>
            </div>
          </form>
        )}
        {canWrite && (!goals.length || !members.length) && (
          <p className="muted family-note">
            Cadastre ao menos um objetivo e um integrante para registrar
            aportes.
          </p>
        )}

        <h3 className="family-subtitle">Aportes recentes</h3>
        {recentContributions.length ? (
          <TableWrap className="family-table-wrap">
            <table className="list family-table">
              <thead>
                <tr>
                  <th>Data</th>
                  <th>Objetivo</th>
                  <th>Integrante</th>
                  <th>Observação</th>
                  <th className="num">Valor</th>
                  {canWrite && <th>Ações</th>}
                </tr>
              </thead>
              <tbody>
                {recentContributions.map((contribution) => {
                  const goal = goalById.get(String(contribution.goalId || ""));
                  return (
                    <tr key={String(contribution.id)}>
                      <td>{formatDate(String(contribution.date || ""))}</td>
                      <td>{goal ? String(goal.name || "Objetivo sem nome") : "—"}</td>
                      <td>{memberName(contribution.memberId) || "—"}</td>
                      <td>{contribution.note ? String(contribution.note) : "—"}</td>
                      <td className="num">
                        <Money value={numberOrNull(contribution.amount)} />
                      </td>
                      {canWrite && (
                        <td className="table-actions">
                          <button
                            type="button"
                            className="icon-button danger"
                            aria-label="Excluir aporte"
                            onClick={() => void deleteContribution(contribution)}
                          >
                            <Trash2 size={15} aria-hidden="true" />
                            Excluir
                          </button>
                        </td>
                      )}
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </TableWrap>
        ) : (
          <p className="muted">Nenhum aporte registrado ainda.</p>
        )}
      </section>

      {/* ================= Divisão de despesas ================= */}
      <section className="card family-section" aria-labelledby="family-divisao-title">
        <div className="panel-head">
          <div>
            <h2 id="family-divisao-title">Divisão de despesas</h2>
            <p className="subtitle">
              Quem pagou, qual é a parte de cada integrante e quanto cada um
              deve receber ou pagar.
            </p>
          </div>
          <Scale size={20} className="family-section-icon" aria-hidden="true" />
        </div>

        {splitError && <Alert variant="error" message={splitError} />}

        <h3 className="family-subtitle">Resumo por mês</h3>
        <div className="family-month-row">
          <label className="field family-month-field" htmlFor="family-split-month">
            <span>Mês da divisão</span>
            <select
              id="family-split-month"
              value={monthKeys.includes(selectedMonth) ? selectedMonth : "all"}
              onChange={(e) => setSelectedMonth(e.target.value)}
            >
              <option value="all">Todos</option>
              {monthKeys.map((key) => (
                <option key={key} value={key}>
                  {formatMonth(key)}
                </option>
              ))}
            </select>
          </label>
        </div>

        {currentSplit && Array.isArray(currentSplit.members) && currentSplit.members.length ? (
          <>
            <TableWrap className="family-table-wrap">
              <table className="list family-table">
                <thead>
                  <tr>
                    <th>Integrante</th>
                    <th className="num">Pago</th>
                    <th className="num">Parte</th>
                    <th className="num">Saldo</th>
                  </tr>
                </thead>
                <tbody>
                  {(currentSplit.members as Item[]).map((row) => {
                    const balance = numberOrNull(row.balance) ?? 0;
                    return (
                      <tr key={String(row.memberId)}>
                        <td>
                          <span className="cell-primary">
                            {String(row.name || memberName(row.memberId) || "Integrante")}
                          </span>
                        </td>
                        <td className="num">
                          <Money value={numberOrNull(row.paid)} />
                        </td>
                        <td className="num">
                          <Money value={numberOrNull(row.share)} />
                        </td>
                        <td
                          className={cx(
                            "num",
                            balance > 0 && "family-balance-positive",
                            balance < 0 && "family-balance-negative",
                          )}
                        >
                          <Money value={numberOrNull(row.balance)} />
                          {balance > 0 && <span className="family-balance-label"> a receber</span>}
                          {balance < 0 && <span className="family-balance-label"> a pagar</span>}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </TableWrap>
            <div className="family-totals" aria-label="Totais da divisão">
              <div className="family-total-item">
                <span>Total de despesas</span>
                <strong><Money value={numberOrNull(currentSplit.totalExpense)} /></strong>
              </div>
              <div className="family-total-item">
                <span>Com divisão</span>
                <strong><Money value={numberOrNull(currentSplit.splitExpense)} /></strong>
              </div>
              <div className="family-total-item">
                <span>Sem divisão</span>
                <strong><Money value={numberOrNull(currentSplit.unsplitExpense)} /></strong>
              </div>
              <div className="family-total-item">
                <span>Pago não atribuído</span>
                <strong><Money value={numberOrNull(currentSplit.unassignedPaid)} /></strong>
              </div>
              <div className="family-total-item">
                <span>Parte não atribuída</span>
                <strong><Money value={numberOrNull(currentSplit.unassignedShare)} /></strong>
              </div>
            </div>
            <p className="muted family-note">
              Saldo positivo significa que o integrante pagou mais do que sua
              parte e deve receber dos demais; saldo negativo significa que
              deve pagar a diferença.
            </p>
          </>
        ) : (
          <EmptyState
            icon={<Scale size={22} aria-hidden="true" />}
            title="Nenhuma despesa para dividir ainda"
          >
            Despesas realizadas em contas em reais aparecerão no resumo assim
            que forem registradas.
          </EmptyState>
        )}

        <form className="family-subform" onSubmit={calculateSplit} noValidate>
          <h3>Dividir despesa</h3>
          {eligibleExpenses.length ? (
            <>
              <div className="form-grid">
                <label className="field field--full" htmlFor="family-split-expense">
                  <span>Despesa</span>
                  <select
                    id="family-split-expense"
                    value={effectiveExpenseId}
                    onChange={(e) => {
                      setExpenseId(e.target.value);
                      setSplitError("");
                      clearPreview();
                    }}
                  >
                    {eligibleExpenses.map((tx) => (
                      <option key={String(tx.id)} value={String(tx.id)}>
                        {`${formatDate(String(tx.date || ""))} — ${String(tx.description || tx.name || "Despesa sem descrição")} — ${formatMoney(numberOrNull(tx.amount))}`}
                      </option>
                    ))}
                  </select>
                </label>
              </div>

              <fieldset className="family-permissions">
                <legend>Método de divisão</legend>
                <div className="family-radio-row" role="radiogroup" aria-label="Método de divisão">
                  <label className="radio-field family-check">
                    <input
                      type="radio"
                      name="family-split-method"
                      value="equal"
                      checked={splitMethod === "equal"}
                      onChange={() => {
                        setSplitMethod("equal");
                        clearPreview();
                      }}
                    />
                    <span>Igual</span>
                  </label>
                  <label className="radio-field family-check">
                    <input
                      type="radio"
                      name="family-split-method"
                      value="proportional_income"
                      checked={splitMethod === "proportional_income"}
                      onChange={() => {
                        setSplitMethod("proportional_income");
                        clearPreview();
                      }}
                    />
                    <span>Proporcional à renda</span>
                  </label>
                  <label className="radio-field family-check">
                    <input
                      type="radio"
                      name="family-split-method"
                      value="custom"
                      checked={splitMethod === "custom"}
                      onChange={() => {
                        setSplitMethod("custom");
                        clearPreview();
                      }}
                    />
                    <span>Personalizado</span>
                  </label>
                </div>
              </fieldset>

              <fieldset className="family-permissions">
                <legend>Integrantes participantes</legend>
                <div className="family-permission-grid">
                  {members.map((member) => (
                    <label className="family-check" key={String(member.id)}>
                      <input
                        type="checkbox"
                        checked={effectiveParticipants.includes(String(member.id))}
                        onChange={(e) =>
                          toggleParticipant(String(member.id), e.target.checked)
                        }
                      />
                      <span>{String(member.name || "Integrante sem nome")}</span>
                    </label>
                  ))}
                </div>
              </fieldset>

              {splitMethod === "custom" && (
                <fieldset className="family-permissions">
                  <legend>Valores personalizados</legend>
                  <div className="family-custom-grid">
                    {members
                      .filter((member) => effectiveParticipants.includes(String(member.id)))
                      .map((member) => (
                        <label
                          className="field"
                          key={String(member.id)}
                          htmlFor={`family-custom-${String(member.id)}`}
                        >
                          <span>
                            Valor para {String(member.name || "integrante")} (R$)
                          </span>
                          <NumericInput
                            id={`family-custom-${String(member.id)}`}
                            format="money"
                            currency="BRL"
                            value={customAmounts[String(member.id)] || ""}
                            onChange={(value) => {
                              setCustomAmounts((prev) => ({
                                ...prev,
                                [String(member.id)]: value,
                              }));
                              clearPreview();
                            }}
                            placeholder="0,00"
                          />
                        </label>
                      ))}
                  </div>
                  <p className="field-hint">
                    A soma dos valores deve ser igual ao valor da despesa.
                  </p>
                </fieldset>
              )}

              <div className="actions family-form-actions">
                <button type="submit" className="button secondary" disabled={calculatingSplit}>
                  <Calculator size={16} aria-hidden="true" />
                  <span>{calculatingSplit ? "Calculando..." : "Calcular divisão"}</span>
                </button>
              </div>
            </>
          ) : (
            <p className="muted">
              Nenhuma despesa elegível para divisão (despesas realizadas em
              contas em reais).
            </p>
          )}
        </form>

        {preview && (
          <div className="family-split-preview" aria-labelledby="family-preview-title">
            <h3 id="family-preview-title">Prévia da divisão</h3>
            <TableWrap className="family-table-wrap">
              <table className="list family-table">
                <thead>
                  <tr>
                    <th>Integrante</th>
                    <th className="num">Valor</th>
                    <th className="num">Participação</th>
                    <th className="num">Renda (últimos 90 dias)</th>
                  </tr>
                </thead>
                <tbody>
                  {previewSplits.map((split) => {
                    const income =
                      numberOrNull(split.income) ??
                      numberOrNull(preview.incomes?.[String(split.memberId)]);
                    return (
                      <tr key={String(split.memberId)}>
                        <td>{memberName(split.memberId) || String(split.memberId)}</td>
                        <td className="num">
                          <Money value={numberOrNull(split.amount)} />
                        </td>
                        <td className="num">{bpsPercent(numberOrNull(split.shareBps))}</td>
                        <td className="num">
                          <Money value={income} />
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </TableWrap>
            {previewWarnings.length > 0 && (
              <div className="family-warnings">
                <strong>Avisos</strong>
                <ul className="family-list">
                  {previewWarnings.map((warning) => (
                    <li key={warning}>{warning}</li>
                  ))}
                </ul>
              </div>
            )}
            <div className="actions family-form-actions">
              <button
                type="button"
                className="button"
                onClick={() => void applySplit()}
                disabled={readOnly || applyingSplit || !previewSplits.length}
              >
                <Scale size={16} aria-hidden="true" />
                <span>{applyingSplit ? "Aplicando..." : "Aplicar divisão"}</span>
              </button>
              {readOnly && (
                <span className="muted">Este perfil é somente leitura.</span>
              )}
            </div>
          </div>
        )}

        <h3 className="family-subtitle">Despesas já divididas</h3>
        {dividedExpenses.length ? (
          <TableWrap className="family-table-wrap">
            <table className="list family-table">
              <thead>
                <tr>
                  <th>Despesa</th>
                  <th className="num">Valor</th>
                  <th>Divisão</th>
                  {canWrite && <th>Ações</th>}
                </tr>
              </thead>
              <tbody>
                {dividedExpenses.map((tx) => (
                  <tr key={String(tx.id)}>
                    <td>
                      <span className="cell-primary">
                        {String(tx.description || tx.name || "Despesa sem descrição")}
                      </span>
                      <span className="cell-sub">{formatDate(String(tx.date || ""))}</span>
                    </td>
                    <td className="num">
                      <Money value={numberOrNull(tx.amount)} />
                    </td>
                    <td>
                      {(tx.splits as Item[])
                        .map(
                          (split) =>
                            `${memberName(split.memberId) || "Integrante"}: ${formatMoney(numberOrNull(split.amount))}`,
                        )
                        .join(" · ")}
                    </td>
                    {canWrite && (
                      <td className="table-actions">
                        <button
                          type="button"
                          className="button secondary small"
                          aria-label={`Remover divisão de ${String(tx.description || "despesa")}`}
                          disabled={removingSplitId === String(tx.id)}
                          onClick={() => void removeSplit(tx)}
                        >
                          <X size={15} aria-hidden="true" />
                          Remover divisão
                        </button>
                      </td>
                    )}
                  </tr>
                ))}
              </tbody>
            </table>
          </TableWrap>
        ) : (
          <p className="muted">Nenhuma despesa com divisão registrada.</p>
        )}
      </section>

      <SuccessionPlansSection state={state} execute={execute} />

      <EducationPlansSection state={state} execute={execute} />

      <section className="card family-section" aria-labelledby="family-perda-renda-title">
        <div className="panel-head">
          <div>
            <h2 id="family-perda-renda-title">Perda de renda de um integrante</h2>
            <p className="subtitle">
              Meses cobertos pela reserva de emergência e impacto nos
              objetivos — a mesma simulação também está na aba “Perda de
              renda” de Simulações.
            </p>
          </div>
        </div>
        <IncomeLossSimulation state={state} simulate={simulate} idPrefix="family-income-loss" />
      </section>

      {confirmDialog}
    </div>
  );
}

// Reexporta para compatibilidade de importações que esperam o nome da página.
export { FamilyPage as Family };
