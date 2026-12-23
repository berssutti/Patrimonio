import {
  LayoutDashboard,
  Wallet,
  ArrowLeftRight,
  CreditCard,
  Tags as TagsIcon,
  Repeat,
  TrendingUp,
  Target,
  Calculator,
  ChartPie,
  ChartNoAxesCombined,
  Settings,
  LockKeyhole,
  Plus,
  X,
  Landmark,
  Trash2,
  Users,
  LogOut,
  FileUp,
  CalendarDays,
  CalendarClock,
  ChevronLeft,
  ChevronRight,
  Search,
  Eye,
  EyeOff,
  ShieldCheck,
  LoaderCircle,
  ArrowDownLeft,
  ArrowUpRight,
  PiggyBank,
  Pencil,
  Bot,
  Building2,
  RefreshCw,
  Bell,
} from "lucide-react";
import React, { useEffect, useState } from "react";
import { prepareRecord, recordLabel, specs } from "./features/recordForms";
import { CurrencyField, normalizeCurrencyCode } from "./currency";
import { NumericInput } from "./numeric";
import { call } from "./api";
import Positions from "./imports/Positions";
import Portfolio from "./features/Portfolio";
import Imports from "./imports/Imports";
import Reports from "./imports/Reports";
import Cards from "./features/Cards";
import Evolution from "./features/Evolution";
import Investments from "./features/Investments";
import Goals from "./features/Goals";
import Budget from "./features/Budget";
import Simulations from "./features/Simulations";
import Credentials from "./Credentials";
import AssistantPage from "./features/assistant/Assistant";
import { AssistantDrawer } from "./features/assistant/AssistantDrawer";
import {
  AiReports,
  type AiReportExplainRequest,
  type EvidenceDestination,
} from "./features/assistant/AiReports";
import { useAiReports } from "./features/assistant/useAiReports";
import { AiSettings } from "./features/assistant/AiSettings";
import MonthlyReview from "./features/assistant/MonthlyReview";
import OpenFinancePage from "./features/openfinance/OpenFinance";
import AdvancedPlanning from "./features/planning/AdvancedPlanning";
import ExtendedSimulators from "./features/planning/ExtendedSimulators";
import FamilyPage from "./features/family/Family";
import { ProfileGate } from "./features/family/ProfileGate";
import {
  SpaceManagerDialog,
  SpaceSelector,
  parseSpacesPayload,
} from "./features/spaces/Spaces";
import type { SpaceEntry } from "./contract";
import DeviceSyncPage from "./features/sync/DeviceSync";
import { AuditHistory } from "./features/AuditHistory";
import { BackupSettings } from "./features/Backup";
import { IntegrityCheck } from "./features/Integrity";
import { TrashBin } from "./features/Trash";
import { Updates } from "./features/Updates";
import DashboardDetails, {
  dashboardDetails,
} from "./features/DashboardDetails";
import Diagnosis, { DiagnosisSettingsForm } from "./features/Diagnosis";
import {
  NotificationCenter,
  alertDestination,
  unreadAlertCount,
} from "./features/Alerts";
import TagsManager from "./features/Tags";
import {
  SnackbarProvider,
  useSnackbar,
} from "./components/Snackbar";
import { Alert } from "./components/Alert";
import {
  Badge,
  EmptyState,
  Money,
  Modal,
  ProgressBar,
  TableWrap,
  cx,
  formatDate,
  formatMonth,
  shiftMonth,
  todayIso,
  useConfirm,
} from "./ui";

type Item = Record<string, any>;
const navGroups: {
  label: string;
  items: readonly [string, React.ComponentType<{ size?: number | string }>][];
}[] = [
  {
    label: "Principal",
    items: [["Visão geral", LayoutDashboard]],
  },
  {
    label: "Finanças",
    items: [
      ["Contas", Wallet],
      ["Transações", ArrowLeftRight],
      ["Cartões", CreditCard],
      ["Categorias", TagsIcon],
      ["Recorrências", Repeat],
    ],
  },
  {
    label: "Patrimônio",
    items: [
      ["Investimentos", TrendingUp],
      ["Patrimônio", Landmark],
      ["Objetivos", Target],
      ["Simulações", Calculator],
      ["Orçamento", ChartPie],
    ],
  },
  {
    label: "Análises",
    items: [
      ["Assistente IA", Bot],
      ["Relatórios", ChartNoAxesCombined],
      ["Importações", FileUp],
      ["Open Finance", Building2],
    ],
  },
  {
    label: "Espaço familiar",
    items: [
      ["Família", Users],
      ["Sincronização", RefreshCw],
      ["Configurações", Settings],
    ],
  },
];

const navModules: Record<string, string> = {
  "Visão geral": "overview",
  Contas: "accounts",
  Transações: "transactions",
  Cartões: "cards",
  Categorias: "transactions",
  Recorrências: "transactions",
  Investimentos: "investments",
  Patrimônio: "portfolio",
  Objetivos: "goals",
  Simulações: "simulations",
  Orçamento: "budgets",
  "Assistente IA": "ai",
  Relatórios: "reports",
  Importações: "imports",
  "Open Finance": "openFinance",
  Família: "family",
  Sincronização: "sync",
};

const pageDescriptions: Record<string, string> = {
  "Visão geral": "Acompanhe suas finanças e planeje seus próximos passos.",
  Contas: "Cadastre contas e acompanhe os saldos atuais.",
  Transações: "Registre e encontre receitas, despesas e transferências.",
  Cartões: "Controle compras, faturas e pagamentos dos cartões.",
  Categorias: "Organize receitas e despesas por categoria.",
  Recorrências: "Planeje lançamentos que se repetem ao longo do tempo.",
  Investimentos: "Acompanhe a carteira, cotações e movimentações.",
  Patrimônio: "Veja a composição do patrimônio e dos passivos por data.",
  Objetivos: "Defina metas, distribua recursos e acompanhe o progresso.",
  Simulações: "Compare cenários de longo prazo sem alterar seus dados reais.",
  Orçamento: "Planeje o mês e compare o previsto com o realizado.",
  "Assistente IA":
    "Converse sobre suas finanças com ferramentas locais e envio sob seu controle.",
  Relatórios: "Analise movimentações, categorias e evolução mensal.",
  Importações: "Importe extratos e posições e concilie lançamentos.",
  "Open Finance":
    "Conecte instituições, gerencie consentimentos e sincronize contas, cartões e investimentos.",
  Família:
    "Perfis, permissões, objetivos compartilhados e divisão de despesas.",
  Sincronização:
    "Opcional: troque pacotes criptografados com outros dispositivos.",
  Configurações: "Cuide da aparência, segurança e dados do seu espaço.",
};

const monthsShort = [
  "JAN",
  "FEV",
  "MAR",
  "ABR",
  "MAI",
  "JUN",
  "JUL",
  "AGO",
  "SET",
  "OUT",
  "NOV",
  "DEZ",
];

function dateBadge(value: string | undefined) {
  const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(value || "");
  return {
    day: match ? match[3] : "—",
    month: match ? monthsShort[Number(match[2]) - 1] || "" : "",
  };
}

function frequencyLabel(value: string | undefined) {
  return (
    { weekly: "semanal", monthly: "mensal", annual: "anual" }[value || ""] || ""
  );
}

function badgeToneFor(key: string, value: any, page: string) {
  if (key === "kind") {
    if (value === "income") return "positive" as const;
    if (value === "expense") return "negative" as const;
    if (value === "transfer") return "info" as const;
    if (value === "refund") return "warning" as const;
    if (value === "investment_contribution") return "info" as const;
    if (value === "investment_redemption" || value === "investment_dividend")
      return "positive" as const;
  }
  if (key === "status") {
    if (value === "realized") return "positive" as const;
    if (value === "planned") return "warning" as const;
  }
  if (page === "Contas" && key === "type") {
    if (value === "credit" || value === "loan") return "warning" as const;
    if (value === "international") return "info" as const;
  }
  return "neutral" as const;
}

// A consulta por data pertence à tela. Não substitua a carteira corrente
// quando uma resposta histórica chegar após outra consulta ou navegação.
function PortfolioView({
  state,
  execute,
}: {
  state: Item;
  execute: (a: Item) => Promise<void>;
}) {
  const [query, setQuery] = useState<{ source: Item; portfolio: Item }>();
  const [error, setError] = useState("");
  const request = React.useRef(0);
  async function refresh(date: string) {
    const token = ++request.current;
    setError("");
    try {
      const result = await call("execute", {
        action: { type: "snapshot", date },
      });
      if (token === request.current)
        setQuery({ source: state, portfolio: result.portfolio });
    } catch (e) {
      if (token === request.current) setError(String(e));
    }
  }
  return (
    <>
      {error && <Alert variant="error" message={error} />}
      <Portfolio
        state={
          query?.source === state
            ? { ...state, portfolio: query.portfolio }
            : state
        }
        execute={execute}
        refresh={refresh}
      />
    </>
  );
}

function investmentLabel(t: Item) {
  if (t.kind === "refund") return "Estorno / reembolso";
  if (t.dividend) return "Provento";
  if (t.kind === "investment_redemption") return "Resgate";
  if (t.kind === "investment_contribution") return "Aporte";
  return "";
}

function isCredit(t: Item) {
  return (
    t.kind === "income" ||
    t.kind === "investment_redemption" ||
    t.kind === "refund"
  );
}

function AppShell() {
  const snackbar = useSnackbar();
  const [offset, setOffset] = useState(0);
  const [dashboardMonth, setDashboardMonth] = useState(() =>
    todayIso().slice(0, 7),
  );
  const [historicalPosition, setHistoricalPosition] = useState<Item | null>(
    null,
  );
  const [status, setStatus] = useState<Item | null>(null);
  const [statusError, setStatusError] = useState("");
  const [state, setState] = useState<Item>({});
  const [page, setPage] = useState("Visão geral");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [modal, setModal] = useState(false);
  const [form, setForm] = useState<Item>({});
  const [search, setSearch] = useState("");
  const [month, setMonth] = useState("");
  const [accountFilter, setAccountFilter] = useState("");
  const [categoryFilter, setCategoryFilter] = useState("");
  const [memberFilter, setMemberFilter] = useState("");
  const [tagFilter, setTagFilter] = useState("");
  const [theme, setTheme] = useState(
    () => localStorage.getItem("theme") || "light",
  );
  const [motion, setMotion] = useState(
    () => localStorage.getItem("motion") || "system",
  );
  const [hidden, setHidden] = useState(
    () => localStorage.getItem("hidden") === "true",
  );
  const [lockMinutes, setLockMinutes] = useState(() =>
    Number(localStorage.getItem("lockMinutes") || 15),
  );
  const [restoreOpen, setRestoreOpen] = useState(false);
  const [restorePassword, setRestorePassword] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [gate, setGate] = useState<{
    profiles: any[];
    familyName?: string;
    error?: string;
  } | null>(null);
  const [gateBusy, setGateBusy] = useState(false);
  // Fase 7B: índice de espaços financeiros (metadados públicos, sem dados).
  const [spaces, setSpaces] = useState<SpaceEntry[]>([]);
  const [activeSpaceId, setActiveSpaceId] = useState<string | null>(null);
  const [selectedSpaceId, setSelectedSpaceId] = useState("");
  const [spaceManagerOpen, setSpaceManagerOpen] = useState(false);
  // Fase 6D: foco vindo de evidências de relatório + explicação com IA.
  const [budgetFocusMonth, setBudgetFocusMonth] = useState("");
  const [goalFocusId, setGoalFocusId] = useState("");
  const [cardFocusInvoiceKey, setCardFocusInvoiceKey] = useState("");
  const [assistantDrawerOpen, setAssistantDrawerOpen] = useState(false);
  // Fase 8B: central de notificações (alertas) no cabeçalho.
  const [alertsOpen, setAlertsOpen] = useState(false);
  const [explainRequest, setExplainRequest] = useState<
    (AiReportExplainRequest & { nonce: number }) | null
  >(null);
  const explainNonceRef = React.useRef(0);
  const { confirm, confirmDialog } = useConfirm();

  // Fase 6D: relatórios proativos do perfil ativo. O hook chama
  // `ai_ensure_due_reports` ao desbloquear/trocar de perfil e a cada
  // minuto enquanto o shell está aberto; sem o módulo `ai` (ou com o
  // cofre bloqueado/sem perfil) ele não consulta nada.
  const privacyModules: Item | undefined = (state as Item).privacy?.modules;
  const aiModuleEnabled = !privacyModules || privacyModules.ai !== false;
  const aiProfileKey =
    (state as Item).privacy?.userId ||
    (state as Item).privacy?.name ||
    (state as Item).privacy?.role ||
    "perfil-atual";
  const aiReportsEnabled = Boolean(
    status?.exists && !status.locked && !gate && aiModuleEnabled,
  );
  const aiReports = useAiReports({
    call,
    enabled: aiReportsEnabled,
    profileKey: aiProfileKey,
  });

  function loadStatus() {
    setStatusError("");
    call("status")
      .then(setStatus)
      .catch((e) => setStatusError(String(e)));
  }

  async function refreshSpaces() {
    try {
      const parsed = parseSpacesPayload(await call("spaces_list"));
      setSpaces(parsed.spaces);
      setActiveSpaceId(parsed.activeId);
      setSelectedSpaceId((current) =>
        current && parsed.spaces.some((space) => space.id === current)
          ? current
          : (parsed.activeId ?? ""),
      );
      return parsed;
    } catch {
      // Mocks antigos/sem o comando: a tela segue no fluxo de espaço único.
      return { spaces: [] as SpaceEntry[], activeId: null };
    }
  }

  useEffect(() => {
    loadStatus();
    void refreshSpaces();
  }, []);

  useEffect(() => {
    const root = document.documentElement;
    root.dataset.theme = theme === "dark" ? "dark" : "light";
    root.dataset.motion = motion === "reduced" ? "reduced" : "system";
    root.style.colorScheme = theme === "dark" ? "dark" : "light";
    localStorage.setItem("theme", theme);
    localStorage.setItem("motion", motion);
  }, [theme, motion]);

  function applyLocked() {
    snackbar.invalidateSession();
    setState({});
    setForm({});
    setModal(false);
    setRestoreOpen(false);
    setRestorePassword("");
    setShowPassword(false);
    setGate(null);
    setGateBusy(false);
    setSpaceManagerOpen(false);
    setPage("Visão geral");
    setStatus({ exists: true, locked: true });
    void refreshSpaces();
  }

  useEffect(() => {
    if (!status || status.locked || !status.exists) return;
    let timer: ReturnType<typeof setTimeout>;
    const reset = () => {
      clearTimeout(timer);
      timer = setTimeout(
        () => {
          call("lock")
            .then(() => {
              applyLocked();
            })
            .catch((e) => setError(String(e)));
        },
        Math.max(1, lockMinutes) * 60 * 1000,
      );
    };
    const events = ["pointerdown", "keydown", "scroll", "touchstart"];
    events.forEach((e) => window.addEventListener(e, reset, { passive: true }));
    reset();
    return () => {
      clearTimeout(timer);
      events.forEach((e) => window.removeEventListener(e, reset));
    };
  }, [status, lockMinutes]);

  useEffect(() => {
    if (
      !status?.exists ||
      status.locked ||
      page !== "Visão geral" ||
      !/^\d{4}-\d{2}$/.test(dashboardMonth)
    ) {
      setHistoricalPosition(null);
      return;
    }
    let active = true;
    const today = state.asOf || todayIso();
    if (dashboardMonth >= today.slice(0, 7)) {
      setHistoricalPosition({
        month: dashboardMonth,
        netWorth: state.summary?.netWorth,
        cash: state.summary?.partial ? null : state.summary?.cash,
        investments: state.summary?.partial ? null : state.summary?.investments,
        partial: state.summary?.partial,
        metrics: state.dashboardMetrics,
      });
      return;
    }
    const [year, monthNumber] = dashboardMonth.split("-").map(Number);
    const end = new Date(Date.UTC(year, monthNumber, 0))
      .toISOString()
      .slice(0, 10);
    const date = end > today ? today : end;
    setHistoricalPosition(null);
    call("execute", { action: { type: "snapshot", date } })
      .then((result) => {
        if (active && result?.portfolio)
          setHistoricalPosition({
            month: dashboardMonth,
            netWorth: result.portfolio.netWorth,
            cash: result.portfolio.partial ? null : result.portfolio.cash,
            investments: result.portfolio.partial
              ? null
              : result.portfolio.investments,
            partial: result.portfolio.partial,
            metrics: result.dashboardMetrics,
          });
      })
      .catch(() => {
        if (active) setHistoricalPosition(null);
      });
    return () => {
      active = false;
    };
  }, [dashboardMonth, state, status, page]);

  // 0.12.0: backup automático enquanto o shell está aberto (sem segundo plano
  // com o app fechado). O backend confere se está vencido; chamadas repetidas
  // são baratas. Só administradores executam; falhas viram estado no backend.
  const backupProfileKey = `${(state as Item).privacy?.userId || ""}:${(state as Item).privacy?.legacy === true}:${Boolean((state as Item).privacy?.permissions?.manageUsers)}`;
  useEffect(() => {
    if (!status?.exists || status.locked || gate) return;
    const privacy = (state as Item).privacy;
    const canManage =
      !privacy ||
      privacy.legacy === true ||
      Boolean(privacy?.permissions?.manageUsers);
    if (!canManage) return;
    let active = true;
    const attempt = async () => {
      const token = snackbar.getSessionToken();
      try {
        const result = await call("backup_run_due");
        if (!active || !snackbar.isSessionCurrent(token) || !result?.ran)
          return;
        if (result.ok) {
          snackbar.success("Backup automático criado.", { key: "backup.auto" });
        } else if (result.error) {
          snackbar.error(String(result.error), { key: "backup.auto" });
        }
      } catch {
        // Sem comando (mocks/versões antigas) ou falha local: o status em
        // Configurações continua sendo a fonte de verdade.
      }
    };
    void attempt();
    const timer = window.setInterval(() => void attempt(), 5 * 60 * 1000);
    const onVisibility = () => {
      if (document.visibilityState === "visible") void attempt();
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      active = false;
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [status?.exists, status?.locked, gate, backupProfileKey]);

  // Responsável único pelo feedback: run/execute/simulate/refreshState
  // apenas propagam a falha ao chamador — quem chama (feature com Alert
  // contextual, modal do shell ou erro global do App) apresenta o erro
  // uma única vez. Nenhum sucesso automático é disparado aqui.
  async function run(cmd: string, args?: Item) {
    setBusy(true);
    setError("");
    try {
      return await call(cmd, args);
    } finally {
      setBusy(false);
    }
  }
  async function execute(action: Item) {
    const data = await run("execute", { action });
    setState(data);
  }
  async function refreshState() {
    const data = await call("execute", { action: { type: "snapshot" } });
    setState(data);
  }
  async function simulate(action: Item) {
    return run("execute", { action });
  }
  async function auth(e: React.FormEvent) {
    e.preventDefault();
    setError("");
    try {
      const data =
        status?.exists && selectedSpaceId
          ? await run("space_unlock", {
              id: selectedSpaceId,
              password: form.password,
            })
          : await run(
              status?.exists ? "unlock" : "create",
              status?.exists
                ? { password: form.password }
                : { name: form.name, password: form.password },
            );
      // Nova sessão (espaço/perfil): nada da sessão anterior pode aparecer.
      snackbar.invalidateSession();
      if (data?.profilesRequired) {
        setState({});
        setGate({
          profiles: Array.isArray(data.profiles) ? data.profiles : [],
          familyName: data.familyName,
        });
      } else {
        setGate(null);
        setState(data);
      }
      setStatus({ exists: true, locked: false });
      setForm({});
      setShowPassword(false);
      // Migração de esquema ao desbloquear pode trocar o id do diretório:
      // ressincroniza o índice para o seletor não apontar para o antigo.
      void refreshSpaces();
    } catch (e) {
      setError(String(e));
    }
  }

  async function lockVault() {
    try {
      await run("lock");
      applyLocked();
    } catch (e) {
      setError(String(e));
    }
  }

  function goToPage(name: string) {
    setOffset(0);
    setPage(name);
    setSearch("");
    setMonth("");
    setAccountFilter("");
    setCategoryFilter("");
    setMemberFilter("");
    setBudgetFocusMonth("");
    setGoalFocusId("");
    setCardFocusInvoiceKey("");
    setError("");
  }

  async function selectProfile(userId: string, pin?: string) {
    setGateBusy(true);
    setError("");
    setGate((current) =>
      current ? { ...current, error: undefined } : current,
    );
    try {
      const data = await call(
        "family_select_user",
        pin ? { userId, pin } : { userId },
      );
      snackbar.invalidateSession();
      setState(data);
      setPage("Visão geral");
      setGate(null);
    } catch (caught) {
      const message =
        caught instanceof Error ? caught.message : String(caught);
      setGate((current) =>
        current ? { ...current, error: message } : current,
      );
      throw caught;
    } finally {
      setGateBusy(false);
    }
  }

  function exitProfile() {
    const currentName = state.name || "Seu espaço familiar";
    setBusy(true);
    call("family_logout")
      .then(() => call("family_profiles"))
      .then((profiles) => {
        snackbar.invalidateSession();
        setState({});
        setForm({});
        setModal(false);
        setPage("Visão geral");
        setGate({
          profiles: Array.isArray(profiles) ? profiles : [],
          familyName: currentName,
        });
      })
      .catch((caught) => setError(String(caught)))
      .finally(() => setBusy(false));
  }

  async function restoreBackup() {
    if (!restorePassword) {
      setError("Informe a senha do backup.");
      return;
    }
    const ok = await confirm({
      title: "Restaurar backup?",
      message:
        "A restauração substituirá os dados atuais do espaço. Esta ação não pode ser desfeita sem um backup anterior.",
      confirmLabel: "Restaurar backup",
      tone: "danger",
    });
    if (!ok) return;
    try {
      const restored = await run("restore", { password: restorePassword });
      if (restored) {
        snackbar.invalidateSession();
        setState({});
        setForm({});
        setModal(false);
        setRestorePassword("");
        setRestoreOpen(false);
        setStatus({ exists: true, locked: true });
        void refreshSpaces();
      }
    } catch (e) {
      setError(String(e));
    }
  }

  function closeRestoreModal() {
    setRestorePassword("");
    setRestoreOpen(false);
    setError("");
  }

  // Fase 7B: ações do gerenciador de espaços. Trocar/criar/importar/excluir
  // o ativo encerram a sessão no backend (perfil + runtimes de IA/Open
  // Finance) e aqui limpam todo o estado visual do espaço anterior.
  function applySpaceLocked(existsNow: boolean) {
    snackbar.invalidateSession();
    setState({});
    setForm({});
    setModal(false);
    setGate(null);
    setPage("Visão geral");
    setStatus({ exists: existsNow, locked: true });
  }

  const spaceActions = {
    onCreate: async (name: string, password: string) => {
      const data = await call("space_create", { name, password });
      snackbar.invalidateSession();
      if (data?.profilesRequired) {
        setState({});
        setGate({
          profiles: Array.isArray(data.profiles) ? data.profiles : [],
          familyName: data.familyName,
        });
      } else {
        setGate(null);
        setState(data);
      }
      setPage("Visão geral");
      setStatus({ exists: true, locked: false });
      setSpaceManagerOpen(false);
      await refreshSpaces();
    },
    onSelect: async (id: string) => {
      const payload = await call("space_select", { id });
      const parsed = parseSpacesPayload(payload);
      setSpaces(parsed.spaces);
      setActiveSpaceId(parsed.activeId);
      setSelectedSpaceId(parsed.activeId ?? id);
      applySpaceLocked(true);
    },
    onRename: async (id: string, name: string) => {
      await call("space_rename", { id, name });
      await refreshSpaces();
    },
    onDelete: async (id: string, password: string, confirmation: string) => {
      const result = await call("space_delete", { id, password, confirmation });
      const parsed = await refreshSpaces();
      if (result?.wasActive) {
        setSelectedSpaceId(parsed.activeId ?? "");
        applySpaceLocked(parsed.spaces.length > 0);
      }
    },
    onExport: async (id: string) => {
      const exported = await call("space_export_backup", { id });
      return exported !== false;
    },
    onImport: async (name: string, password: string) => {
      const result = await call("space_import_backup", { name, password });
      if (result?.cancelled) return false;
      const parsed = await refreshSpaces();
      setSelectedSpaceId(
        typeof result?.id === "string" ? result.id : (parsed.activeId ?? ""),
      );
      applySpaceLocked(true);
      return true;
    },
  };

  if (!status)
    return (
      <div className={`splash ${theme === "dark" ? "dark" : ""}`}>
        <div className="splash-card">
          <div className="brand">
            <span>✳</span> Patrimônio
          </div>
          {statusError ? (
            <>
              <h1>Não foi possível abrir o espaço</h1>
              <Alert variant="error" message={statusError} />
              <button className="button" type="button" onClick={loadStatus}>
                Tentar novamente
              </button>
            </>
          ) : (
            <>
              <LoaderCircle
                className="icon-spin"
                size={22}
                aria-hidden="true"
              />
              <p role="status">Preparando seu espaço…</p>
            </>
          )}
        </div>
      </div>
    );

  if (status.locked || !status.exists)
    return (
      <div
        className={`auth ${theme === "dark" ? "dark" : ""} ${hidden ? "private" : ""}`}
      >
        <div className="auth-shell">
          <aside className="auth-showcase" aria-hidden="true">
            <div className="brand">
              <span>✳</span> Patrimônio
            </div>
            <div className="auth-showcase-copy">
              <span className="eyebrow">Gestão financeira familiar</span>
              <h2>
                Clareza para decidir hoje. Tranquilidade para os próximos anos.
              </h2>
              <p>
                Contas, investimentos, objetivos e orçamento em um só lugar.
                Seus dados ficam neste computador.
              </p>
            </div>
            <ul className="auth-points">
              <li>
                <ShieldCheck size={15} aria-hidden="true" /> Dados locais e
                protegidos por criptografia
              </li>
              <li>
                <LockKeyhole size={15} aria-hidden="true" /> Bloqueio automático
                por inatividade
              </li>
              <li>
                <PiggyBank size={15} aria-hidden="true" /> Visão completa do
                patrimônio em reais
              </li>
            </ul>
          </aside>
          <div className="auth-card">
            <div className="brand">
              <span>✳</span> Patrimônio
            </div>
            <h1>
              {status.exists
                ? "Bem-vindo de volta"
                : "Suas finanças, com clareza."}
            </h1>
            <p className="subtitle">
              {status.exists
                ? "Desbloqueie seu espaço financeiro para continuar."
                : "Crie seu espaço familiar e comece a organizar seu patrimônio."}
            </p>
            {status.exists && spaces.length > 0 && (
              <SpaceSelector
                spaces={spaces}
                value={selectedSpaceId || activeSpaceId || spaces[0].id}
                disabled={busy}
                onChange={setSelectedSpaceId}
              />
            )}
            <form onSubmit={auth}>
              {!status.exists && (
                <label className="field">
                  <span>Nome da família</span>
                  <input
                    required
                    autoComplete="organization"
                    value={form.name || ""}
                    onChange={(e) => setForm({ ...form, name: e.target.value })}
                    placeholder="Ex.: Família Silva"
                  />
                </label>
              )}
              <div className="field">
                <label className="field-label" htmlFor="auth-password">
                  Senha mestra
                </label>
                <div className="password-wrap">
                  <input
                    id="auth-password"
                    type={showPassword ? "text" : "password"}
                    required
                    autoComplete={
                      status.exists ? "current-password" : "new-password"
                    }
                    minLength={status.exists ? undefined : 10}
                    value={form.password || ""}
                    onChange={(e) =>
                      setForm({ ...form, password: e.target.value })
                    }
                    placeholder="Senha ou chave de recuperação"
                  />
                  <button
                    type="button"
                    className="password-toggle"
                    aria-label={
                      showPassword ? "Ocultar senha" : "Mostrar senha"
                    }
                    title={showPassword ? "Ocultar senha" : "Mostrar senha"}
                    onClick={() => setShowPassword((v) => !v)}
                  >
                    {showPassword ? (
                      <EyeOff size={17} aria-hidden="true" />
                    ) : (
                      <Eye size={17} aria-hidden="true" />
                    )}
                  </button>
                </div>
                <p className="field-hint">
                  {status.exists
                    ? "Digite sua senha ou use uma chave de recuperação."
                    : "Use pelo menos 10 caracteres. Guarde a senha e uma chave de recuperação."}
                </p>
              </div>
              {error && <Alert variant="error" message={error} />}
              <button className="button" disabled={busy}>
                {busy && (
                  <LoaderCircle
                    className="icon-spin"
                    size={16}
                    aria-hidden="true"
                  />
                )}
                {status.exists ? "Desbloquear" : "Criar meu espaço"}
              </button>
            </form>
            {status.exists && spaces.length > 0 && (
              <div className="auth-restore">
                <p>
                  Crie outro espaço, importe um backup ou exclua um espaço
                  (com confirmação e senha dele) sem abrir nenhum deles.
                </p>
                <button
                  type="button"
                  className="button secondary"
                  disabled={busy}
                  aria-label="Gerenciar espaços financeiros"
                  onClick={() => setSpaceManagerOpen(true)}
                >
                  Gerenciar espaços
                </button>
              </div>
            )}
            {!status.exists && (
              <div className="auth-restore">
                <p>
                  Já tem um backup? Informe a senha do backup no campo acima e
                  restaure seus dados.
                </p>
                <button
                  type="button"
                  className="button secondary"
                  disabled={busy}
                  onClick={async () => {
                    setError("");
                    try {
                      if (!form.password)
                        throw new Error(
                          "Informe a senha do backup no campo acima.",
                        );
                      const restored = await run("restore", {
                        password: form.password,
                      });
                      if (restored) {
                        snackbar.invalidateSession();
                        setStatus({ exists: true, locked: true });
                        void refreshSpaces();
                      }
                    } catch (e) {
                      setError(String(e));
                    }
                  }}
                >
                  <FileUp size={16} aria-hidden="true" /> Restaurar backup
                </button>
              </div>
            )}
          </div>
        </div>
        {spaceManagerOpen && (
          <SpaceManagerDialog
            spaces={spaces}
            activeId={selectedSpaceId || activeSpaceId}
            actions={spaceActions}
            onClose={() => setSpaceManagerOpen(false)}
          />
        )}
      </div>
    );

  if (gate) {
    return (
      <ProfileGate
        profiles={gate.profiles}
        familyName={gate.familyName}
        busy={gateBusy}
        error={gate.error}
        onSelect={selectProfile}
        onLock={lockVault}
      />
    );
  }

  const spec = specs[page];
  const privacy: Item | undefined = state.privacy;
  const modules: Item | undefined = privacy?.modules;
  const canSeePage = (name: string) =>
    !modules || !navModules[name] || modules[navModules[name]] !== false;
  const canManageFamily =
    !privacy ||
    privacy.legacy === true ||
    Boolean(privacy.permissions?.manageUsers);
  const hiddenTotal = privacy?.hidden
    ? Object.values(privacy.hidden).reduce(
        (total: number, value: any) => total + Number(value || 0),
        0,
      )
    : 0;
  const list: Item[] = spec ? state[spec.collection] || [] : [];
  const filtered = list.filter(
    (x: Item) =>
      (page !== "Transações" || x.status !== "cancelled") &&
      (!search ||
        JSON.stringify(x).toLowerCase().includes(search.toLowerCase()) ||
        investmentLabel(x).toLowerCase().includes(search.toLowerCase())) &&
      (!month || String(x.date || "").startsWith(month)) &&
      (!accountFilter ||
        x.accountId === accountFilter ||
        x.destinationAccountId === accountFilter) &&
      (!categoryFilter || x.categoryId === categoryFilter) &&
      (!tagFilter ||
        (Array.isArray(x.tagIds) && x.tagIds.includes(tagFilter))) &&
      (!memberFilter ||
        x.memberId === memberFilter ||
        (Array.isArray(x.memberIds) && x.memberIds.includes(memberFilter)) ||
        (state.accounts || []).some(
          (a: Item) =>
            a.id === x.accountId &&
            (a.memberId === memberFilter ||
              (Array.isArray(a.memberIds) && a.memberIds.includes(memberFilter))),
        )),
  );
  const limit = 100;
  const firstRow = Math.min(
    offset,
    Math.max(0, Math.floor((filtered.length - 1) / limit) * limit),
  );
  const hasFilters = Boolean(
    search ||
      month ||
      accountFilter ||
      categoryFilter ||
      memberFilter ||
      tagFilter,
  );
  function clearFilters() {
    setOffset(0);
    setSearch("");
    setMonth("");
    setAccountFilter("");
    setCategoryFilter("");
    setMemberFilter("");
    setTagFilter("");
  }

  async function save(e: React.FormEvent) {
    e.preventDefault();
    if (!spec) return;
    const token = snackbar.getSessionToken();
    const isUpdate = Boolean(form.id);
    try {
      const item = prepareRecord(spec, form);
      item.id ||= crypto.randomUUID();
      await execute({ type: "put", collection: spec.collection, item });
      if (!snackbar.isSessionCurrent(token)) return;
      setModal(false);
      setForm({});
      setError("");
      snackbar.success(
        isUpdate
          ? `${recordLabel(spec)} ${spec.feminine ? "atualizada" : "atualizado"}.`
          : `${recordLabel(spec)} ${spec.feminine ? "cadastrada" : "cadastrado"}.`,
        { key: `record.save:${spec.collection}:${item.id}` },
      );
    } catch (e) {
      if (!snackbar.isSessionCurrent(token)) return;
      setError(String(e));
    }
  }

  const tx: Item[] = state.transactions || [];
  const accounts: Item[] = state.accounts || [];
  const investments: Item[] = state.investments || [];
  const categories: Item[] = state.categories || [];
  const goals: Item[] = state.goals || [];
  const nativeCurrency = (t: Item) =>
    t.currency || accounts.find((a) => a.id === t.accountId)?.currency || "BRL";
  const history = state.monthlyHistory || [];
  const selectedMonth = history.find((h: Item) => h.month === dashboardMonth);
  const previousDate = new Date(
    Number(dashboardMonth.slice(0, 4)),
    Number(dashboardMonth.slice(5, 7)) - 2,
    1,
  );
  const previousKey =
    previousDate.getFullYear() +
    "-" +
    String(previousDate.getMonth() + 1).padStart(2, "0");
  const previousMonth = history.find((h: Item) => h.month === previousKey);
  const monthPartial = dashboardDetails(state, dashboardMonth).partial;
  const income = Number(selectedMonth?.income || 0);
  const expenses = Number(selectedMonth?.expense || 0);
  const change = (current: number, previous: number | undefined) =>
    previous == null
      ? "Sem dados anteriores"
      : previous === 0
        ? "Sem base para comparação"
        : (((current - previous) / Math.abs(previous)) * 100).toFixed(1) +
          "% em relação ao mês anterior";
  // Fase 1: métricas calculadas no backend para o mês exibido (o snapshot
  // histórico solicitado ao trocar de mês traz as métricas daquele mês).
  const monthMetrics =
    historicalPosition?.month === dashboardMonth &&
    historicalPosition?.metrics?.month === dashboardMonth
      ? historicalPosition.metrics
      : state.dashboardMetrics?.month === dashboardMonth
        ? state.dashboardMetrics
        : undefined;
  const metricVariation = (metric: any): string => {
    const variation = metric?.variation;
    if (variation?.kind === "percent" && variation.percentBps != null) {
      const bps = Number(variation.percentBps);
      return `${bps > 0 ? "+" : ""}${(bps / 100).toFixed(1).replace(".", ",")}% vs. mês anterior`;
    }
    if (variation?.kind === "percentage_points" && variation.changeBps != null) {
      const bps = Number(variation.changeBps);
      return `${bps > 0 ? "+" : ""}${(bps / 100).toFixed(1).replace(".", ",")} p.p. vs. mês anterior`;
    }
    return metric?.reason || "Variação indisponível";
  };
  const position =
    historicalPosition?.month === dashboardMonth
      ? historicalPosition
      : selectedMonth;
  const balance = position?.netWorth;
  const currentMonth = todayIso().slice(0, 7);
  const familyName = state.name || "Seu espaço familiar";
  const familyInitial =
    String(familyName).trim().charAt(0).toUpperCase() || "P";

  const recentTransactions = tx
    .filter((t) => t.status !== "cancelled")
    .slice(-5)
    .reverse();
  const upcomingKindLabels: Record<string, string> = {
    planned_expense: "Despesa planejada",
    installment: "Parcela futura",
    invoice: "Fatura em aberto",
    recurrence: "Recorrência projetada",
    liability: "Dívida",
    loan_installment: "Parcela de financiamento",
  };
  const backendUpcoming: Item[] | null = Array.isArray(state.upcomingBills)
    ? state.upcomingBills
    : null;
  const upcomingItems = backendUpcoming
    ? backendUpcoming.map((item: Item) => ({
        id: String(item.id),
        date: String(item.date || ""),
        title: item.title || "Vencimento",
        meta: `${upcomingKindLabels[String(item.kind)] || "Vencimento"}${item.overdue ? " · vencida" : ""}${item.partial ? " · parcial" : ""}`,
        amount: item.amountBrl ?? item.amountCents,
        currency: item.currency || "BRL",
        tone: (item.overdue ? "warning" : "info") as "warning" | "info",
      })).slice(0, 5)
    : [
    ...(state.recurrences || []).map((r: Item) => ({
      id: `recurrence-${r.id}`,
      date: String(r.date || ""),
      title: r.description || "Recorrência",
      meta: `Recorrência${frequencyLabel(r.frequency) ? ` ${frequencyLabel(r.frequency)}` : ""}`,
      amount: r.amount,
      currency: nativeCurrency(r),
      tone: "info" as const,
    })),
    ...(state.invoices || [])
      .filter((i: Item) => i.remaining > 0)
      .map((i: Item) => ({
        id: `invoice-${i.key}`,
        date: String(i.dueDate || ""),
        title:
          (state.cards || []).find((c: Item) => c.id === i.cardId)?.name ||
          "Fatura do cartão",
        meta: "Fatura em aberto",
        amount: i.remaining,
        currency: nativeCurrency(i),
        tone: "warning" as const,
      })),
  ]
    .filter((item) => /^\d{4}-\d{2}-\d{2}/.test(item.date))
    .sort((a, b) => a.date.localeCompare(b.date))
    .slice(0, 5);

  const savingsRate =
    income > 0 && !monthPartial ? ((income - expenses) / income) * 100 : null;

  // Fase 6.5: contexto do assistente contextual — apenas rótulos da tela
  // (página, mês de referência e nomes dos filtros das listas do shell).
  // Meses mantidos dentro de telas específicas (ex.: Relatórios) não são
  // levantados aqui; o backend limpa estes rótulos e aplica a
  // pseudonimização dos modos de privacidade antes de qualquer envio.
  const assistantContext = (() => {
    const nameOf = (items: Item[], id: string) => {
      const found = items.find((item) => item.id === id);
      return typeof found?.name === "string" && found.name.trim()
        ? found.name
        : undefined;
    };
    const contextFilters: Record<string, string> = {};
    if (accountFilter) {
      const label = nameOf(accounts, accountFilter);
      if (label) contextFilters.account = label;
    }
    if (categoryFilter) {
      const label = nameOf(categories, categoryFilter);
      if (label) contextFilters.category = label;
    }
    if (memberFilter) {
      const label = nameOf(state.members || [], memberFilter);
      if (label) contextFilters.member = label;
    }
    if (tagFilter) {
      const label = nameOf(state.tags || [], tagFilter);
      if (label) contextFilters.tag = label;
    }
    const contextMonth =
      month || (page === "Visão geral" ? dashboardMonth : "");
    return {
      page,
      ...(contextMonth ? { month: contextMonth } : {}),
      ...(Object.keys(contextFilters).length
        ? { filters: contextFilters }
        : {}),
    };
  })();

  // Fase 6D: módulo `ai` do perfil governa badge, central e drawer.
  const canUseAiModule = !modules || modules.ai !== false;

  function navigateToEvidence(destination: EvidenceDestination) {
    if (!canSeePage(destination.page)) {
      setError(
        `Você não tem acesso à tela ${destination.page} neste perfil, então a evidência não pode ser aberta.`,
      );
      return;
    }
    setError("");
    setOffset(0);
    setSearch("");
    setAccountFilter("");
    setMemberFilter("");
    setTagFilter("");
    switch (destination.page) {
      case "Visão geral":
        if (destination.month) setDashboardMonth(destination.month);
        setMonth("");
        setCategoryFilter("");
        setPage("Visão geral");
        break;
      case "Transações":
        setMonth(destination.month || "");
        setCategoryFilter(destination.categoryId || "");
        setPage("Transações");
        break;
      case "Orçamento":
        setBudgetFocusMonth(destination.month || "");
        setMonth("");
        setCategoryFilter("");
        setPage("Orçamento");
        break;
      case "Cartões":
        setCardFocusInvoiceKey(destination.invoiceKey || "");
        setMonth("");
        setCategoryFilter("");
        setPage("Cartões");
        break;
      case "Objetivos":
        setGoalFocusId(destination.goalId || "");
        setMonth("");
        setCategoryFilter("");
        setPage("Objetivos");
        break;
      default:
        setMonth("");
        setCategoryFilter("");
        setPage(destination.page);
        break;
    }
  }

  function handleExplainWithAi(request: AiReportExplainRequest) {
    explainNonceRef.current += 1;
    const withNonce = { ...request, nonce: explainNonceRef.current };
    setExplainRequest(withNonce);
    // Na página Assistente IA quem recebe é o composer da página;
    // nas demais telas, o drawer contextual (mesmas regras de envio).
    if (page !== "Assistente IA") setAssistantDrawerOpen(true);
  }

  const aiReportsSection = canUseAiModule ? (
    <AiReports
      controller={aiReports}
      call={call}
      onEvidenceNavigate={navigateToEvidence}
      onExplain={handleExplainWithAi}
    />
  ) : null;

  return (
    <div
      className={`shell ${theme === "dark" ? "dark" : ""} ${hidden ? "private" : ""}`}
    >
      <aside className="sidebar">
        <div className="brand">
          <span>✳</span> Patrimônio
        </div>
        <nav className="nav-scroll" aria-label="Navegação principal">
          {navGroups
            .map((group) => ({
              ...group,
              items: group.items.filter(([name]) => canSeePage(name)),
            }))
            .filter((group) => group.items.length > 0)
            .map((group) => (
              <div className="nav-group" key={group.label}>
                <div className="nav-label">{group.label}</div>
                {group.items.map(([name, Icon]) => {
                  const showReportsBadge =
                    name === "Assistente IA" &&
                    canUseAiModule &&
                    aiReports.unreadCount > 0;
                  return (
                    <button
                      key={name}
                      type="button"
                      aria-label={
                        showReportsBadge
                          ? `${name}, ${aiReports.unreadCount} relatório(s) proativo(s) não lido(s)`
                          : name
                      }
                      aria-current={page === name ? "page" : undefined}
                      title={name}
                      className={"nav " + (page === name ? "active" : "")}
                      onClick={() => goToPage(name)}
                    >
                      <Icon size={18} aria-hidden="true" />
                      <span>{name}</span>
                      {showReportsBadge && (
                        <span className="nav-badge" aria-hidden="true">
                          {aiReports.unreadCount > 99
                            ? "99+"
                            : aiReports.unreadCount}
                        </span>
                      )}
                    </button>
                  );
                })}
              </div>
            ))}
        </nav>
        <div className="sidebar-bottom">
          <button
            type="button"
            className="nav"
            aria-label="Bloquear espaço"
            title="Bloquear espaço"
            onClick={lockVault}
          >
            <LogOut size={18} aria-hidden="true" />
            <span>Bloquear espaço</span>
          </button>
        </div>
      </aside>
      <main className="main">
        <header className="top">
          <div className="crumb">
            Seu espaço <span>/</span> <strong>{page}</strong>
          </div>
          <div className="top-actions">
            {(privacy as Item | undefined)?.modules?.overview !== false && (
              <button
                type="button"
                className="button secondary small"
                aria-label={
                  unreadAlertCount(state as Item) > 0
                    ? `Notificações, ${unreadAlertCount(state as Item)} alerta(s) não lido(s)`
                    : "Notificações"
                }
                aria-haspopup="dialog"
                aria-expanded={alertsOpen}
                title="Notificações"
                onClick={() => setAlertsOpen(true)}
              >
                <Bell size={15} aria-hidden="true" /> Notificações
                {unreadAlertCount(state as Item) > 0 && (
                  <span className="nav-badge" aria-hidden="true">
                    {unreadAlertCount(state as Item) > 99
                      ? "99+"
                      : unreadAlertCount(state as Item)}
                  </span>
                )}
              </button>
            )}
            <button
              type="button"
              className="button secondary small"
              aria-label="Gerenciar espaços financeiros"
              onClick={() => setSpaceManagerOpen(true)}
            >
              {spaces.find((space) => space.id === activeSpaceId)
                ? `Espaço: ${spaces.find((space) => space.id === activeSpaceId)?.name}`
                : "Espaços"}
            </button>
            {privacy && !privacy.legacy && (
              <button
                type="button"
                className="button secondary small"
                onClick={exitProfile}
              >
                Trocar perfil
              </button>
            )}
            <div className="family-chip">
              <span className="family-name">{familyName}</span>
              <div className="avatar" aria-hidden="true">
                {familyInitial}
              </div>
            </div>
          </div>
        </header>
        <div className="content">
          <div className="page" key={page}>
            <div className="heading">
              <div className="heading-copy">
                <h1>{page}</h1>
                <p className="subtitle">
                  {pageDescriptions[page] ||
                    `Organize e acompanhe ${page.toLowerCase()} em um só lugar.`}
                </p>
              </div>
              {spec && !privacy?.readOnly && (
                <div className="heading-actions">
                  <button
                    type="button"
                    className="button"
                    onClick={() => {
                      setError("");
                      setForm(
                        page === "Transações"
                          ? { status: "realized" }
                          : page === "Recorrências"
                            ? { frequency: "monthly" }
                            : {},
                      );
                      setModal(true);
                    }}
                  >
                    <Plus size={17} aria-hidden="true" />{" "}
                    {`${spec.feminine ? "Nova" : "Novo"} ${spec.singular}`}
                  </button>
                </div>
              )}
            </div>

            {error && !modal && !restoreOpen && !spaceManagerOpen && (
              <Alert
                variant="error"
                message={error}
                onDismiss={() => setError("")}
                dismissLabel="Fechar mensagem de erro"
              />
            )}

            {privacy && !privacy.legacy && (
              <Alert
                variant="info"
                role="note"
                className="privacy-banner"
                message={
                  <>
                    Perfil ativo: <strong>{privacy.name}</strong>
                    {privacy.readOnly ? " · somente leitura" : ""}.
                    {hiddenTotal > 0
                      ? ` ${hiddenTotal} registro(s) fora do seu acesso não aparecem nesta visão.`
                      : ""}
                  </>
                }
              />
            )}
            {privacy?.aggregate?.present && page === "Visão geral" && (
              <Alert
                variant="info"
                role="note"
                className="privacy-aggregate"
                message={
                  <>
                    Outros integrantes (agregado): patrimônio líquido{" "}
                    <strong>
                      <Money value={privacy.aggregate.netWorth} />
                    </strong>{" "}
                    · investimentos{" "}
                    <strong>
                      <Money value={privacy.aggregate.investments} />
                    </strong>
                    . Somente totais; detalhes não são exibidos.
                  </>
                }
              />
            )}

            {page === "Visão geral" && (
              <>
                <div className="dashboard-toolbar">
                  <div className="month-nav">
                    <button
                      type="button"
                      className="button secondary icon-only small"
                      aria-label="Mês anterior"
                      title="Mês anterior"
                      onClick={() =>
                        setDashboardMonth(shiftMonth(dashboardMonth, -1))
                      }
                    >
                      <ChevronLeft size={16} aria-hidden="true" />
                    </button>
                    <label className="month-field">
                      <CalendarDays size={15} aria-hidden="true" />
                      <span className="sr-only">Mês de referência</span>
                      <input
                        type="month"
                        aria-label="Mês de referência"
                        value={dashboardMonth}
                        onChange={(e) => {
                          if (e.target.value) setDashboardMonth(e.target.value);
                        }}
                      />
                    </label>
                    <button
                      type="button"
                      className="button secondary icon-only small"
                      aria-label="Próximo mês"
                      title="Próximo mês"
                      onClick={() =>
                        setDashboardMonth(shiftMonth(dashboardMonth, 1))
                      }
                    >
                      <ChevronRight size={16} aria-hidden="true" />
                    </button>
                    {dashboardMonth !== currentMonth && (
                      <button
                        type="button"
                        className="button ghost small"
                        onClick={() => setDashboardMonth(currentMonth)}
                      >
                        Mês atual
                      </button>
                    )}
                  </div>
                  <span className="dashboard-period">
                    {formatMonth(dashboardMonth)}
                  </span>
                </div>

                {monthPartial && (
                  <Alert
                    variant="warning"
                    role="status"
                    message="Receitas e despesas do mês são parciais por falta de câmbio."
                  />
                )}
                {state.summary?.flowPartial && (
                  <Alert
                    variant="warning"
                    role="status"
                    message="Receitas e despesas parciais. Cadastre o câmbio histórico em Investimentos."
                  />
                )}

                {canUseAiModule && aiReports.unreadCount > 0 && (
                  <Alert
                    variant="info"
                    role="status"
                    className="ai-reports-dashboard-alert"
                    action={{
                      label: "Ver relatórios",
                      onClick: () => goToPage("Assistente IA"),
                    }}
                    message={
                      <>
                        <strong>
                          {aiReports.unreadCount}{" "}
                          {aiReports.unreadCount === 1
                            ? "relatório proativo não lido"
                            : "relatórios proativos não lidos"}
                          .
                        </strong>{" "}
                        A revisão mensal determinística está na central de
                        relatórios, com as evidências de origem.
                      </>
                    }
                  />
                )}

                <div className="cards">
                  <div className="card hero">
                    <div className="metric-label">
                      <span className="metric-icon">
                        <Landmark size={16} aria-hidden="true" />
                      </span>
                      Patrimônio estimado
                    </div>
                    <div className="metric-value">
                      {balance == null ? (
                        "Indisponível"
                      ) : (
                        <Money value={balance} />
                      )}
                    </div>
                    <div className="metric-note">
                      {position?.partial
                        ? "Parcial · faltam cotações"
                        : monthMetrics
                          ? metricVariation(monthMetrics.metrics.netWorth)
                          : "Ativos menos passivos"}
                    </div>
                  </div>
                  <div className="card">
                    <div className="metric-label">
                      <span className="metric-icon">
                        <Wallet size={16} aria-hidden="true" />
                      </span>
                      Saldo disponível
                    </div>
                    <div className="metric-value">
                      {monthMetrics?.metrics.availableBalance?.available ? (
                        <Money value={monthMetrics.metrics.availableBalance.value} />
                      ) : position?.cash == null ? (
                        "Indisponível"
                      ) : (
                        <Money value={position.cash} />
                      )}
                    </div>
                    <div className="metric-note">
                      {monthMetrics
                        ? metricVariation(monthMetrics.metrics.availableBalance)
                        : "Saldo em contas na posição do mês"}
                    </div>
                  </div>
                  <div className="card">
                    <div className="metric-label">
                      <span className="metric-icon">
                        <TrendingUp size={16} aria-hidden="true" />
                      </span>
                      Investimentos
                    </div>
                    <div className="metric-value">
                      {monthMetrics?.metrics.investments?.available ? (
                        <Money value={monthMetrics.metrics.investments.value} />
                      ) : position?.investments == null ? (
                        "Indisponível"
                      ) : (
                        <Money value={position.investments} />
                      )}
                    </div>
                    <div className="metric-note">
                      {monthMetrics
                        ? metricVariation(monthMetrics.metrics.investments)
                        : "Posição em investimentos do mês"}
                    </div>
                  </div>
                  <div className="card">
                    <div className="metric-label">
                      <span className="metric-icon">
                        <ArrowDownLeft size={16} aria-hidden="true" />
                      </span>
                      Receitas do mês
                    </div>
                    <div className="metric-value">
                      <Money value={income} />
                    </div>
                    <div className="metric-note">
                      {monthMetrics
                        ? metricVariation(monthMetrics.metrics.income)
                        : change(income, previousMonth?.income)}
                    </div>
                  </div>
                  <div className="card">
                    <div className="metric-label">
                      <span className="metric-icon">
                        <ArrowUpRight size={16} aria-hidden="true" />
                      </span>
                      Despesas do mês
                    </div>
                    <div className="metric-value">
                      <Money value={expenses} />
                    </div>
                    <div className="metric-note">
                      {monthMetrics
                        ? metricVariation(monthMetrics.metrics.expense)
                        : change(expenses, previousMonth?.expense)}
                    </div>
                  </div>
                  <div
                    className={cx(
                      "card",
                      income - expenses >= 0
                        ? "metric-card--positive"
                        : "metric-card--negative",
                    )}
                  >
                    <div className="metric-label">
                      <span className="metric-icon">
                        <PiggyBank size={16} aria-hidden="true" />
                      </span>
                      Resultado
                    </div>
                    <div className="metric-value">
                      <Money value={income - expenses} sign />
                    </div>
                    <div className="metric-note">
                      Economia do mês ·{" "}
                      {monthMetrics
                        ? metricVariation(monthMetrics.metrics.savings)
                        : "Receitas menos despesas"}
                    </div>
                  </div>
                </div>

                <Diagnosis diagnosis={state.diagnosis} />

                <div className="grid">
                  <div className="card">
                    <div className="panel-head">
                      <div>
                        <h2>Movimentações recentes</h2>
                        <p className="subtitle">
                          Suas últimas atividades financeiras
                        </p>
                      </div>
                      <button
                        type="button"
                        className="button secondary small"
                        onClick={() => goToPage("Transações")}
                      >
                        Ver todas
                      </button>
                    </div>
                    {recentTransactions.length ? (
                      <TableWrap>
                        <table className="list list--compact">
                          <thead>
                            <tr>
                              <th scope="col">Descrição</th>
                              <th scope="col">Data</th>
                              <th scope="col" className="num">
                                Valor
                              </th>
                            </tr>
                          </thead>
                          <tbody>
                            {recentTransactions.map((t) => (
                              <tr key={t.id}>
                                <td>
                                  <span className="cell-primary">
                                    {t.description ||
                                      investmentLabel(t) ||
                                      "Movimentação"}
                                  </span>
                                  {t.investmentId && t.description && (
                                    <span className="cell-sub">
                                      {investmentLabel(t) || "Investimento"}
                                    </span>
                                  )}
                                </td>
                                <td className="muted">
                                  <time dateTime={t.date}>
                                    {formatDate(t.date)}
                                  </time>
                                </td>
                                <td
                                  className={cx(
                                    "num",
                                    isCredit(t) ? "money-pos" : "money-neg",
                                  )}
                                >
                                  <Money
                                    value={
                                      isCredit(t)
                                        ? Math.abs(Number(t.amount) || 0)
                                        : -Math.abs(Number(t.amount) || 0)
                                    }
                                    currency={nativeCurrency(t)}
                                    sign
                                  />
                                </td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </TableWrap>
                    ) : (
                      <EmptyState
                        icon={<Landmark size={22} aria-hidden="true" />}
                        title="Nenhuma movimentação ainda"
                      >
                        Adicione uma transação para começar.
                      </EmptyState>
                    )}
                  </div>

                  <div className="card">
                    <div className="panel-head">
                      <div>
                        <h2>Seus objetivos</h2>
                        <p className="subtitle">O futuro começa hoje</p>
                      </div>
                      <button
                        type="button"
                        className="icon-button"
                        aria-label="Ir para objetivos"
                        title="Ir para objetivos"
                        onClick={() => goToPage("Objetivos")}
                      >
                        <Plus size={19} aria-hidden="true" />
                      </button>
                    </div>
                    {goals.length ? (
                      <div className="goal-mini-list">
                        {goals.map((g) => {
                          const progress = state.goalProgress?.[g.id];
                          const current = Number(
                            progress?.current ?? g.current ?? 0,
                          );
                          const target = Number(g.target || 0);
                          const planned =
                            progress?.plannedMonthlyContribution ??
                            progress?.monthlyContribution;
                          return (
                            <div className="goal-mini" key={g.id}>
                              <div className="goal-mini-head">
                                <strong>{g.name}</strong>
                                <span className="muted">
                                  Meta: <Money value={g.target} />
                                </span>
                              </div>
                              <ProgressBar
                                value={current}
                                max={target || 1}
                                label={`Progresso de ${g.name || "objetivo"}`}
                              />
                              <p className="muted">
                                <Money value={current} /> de{" "}
                                <Money value={g.target} />
                                {planned != null && (
                                  <>
                                    {" "}
                                    · Aporte necessário:{" "}
                                    <Money value={planned} />
                                  </>
                                )}
                              </p>
                            </div>
                          );
                        })}
                      </div>
                    ) : (
                      <EmptyState
                        icon={<Target size={22} aria-hidden="true" />}
                        title="Planeje suas conquistas"
                      >
                        Crie um objetivo para acompanhar seu progresso.
                      </EmptyState>
                    )}
                  </div>
                </div>

                <div className="grid">
                  <div className="card">
                    <div className="panel-head">
                      <div>
                        <h2>Taxa de poupança</h2>
                        <p className="subtitle">
                          Resultado dividido pelas receitas do mês selecionado.
                        </p>
                      </div>
                      <span className="metric-icon">
                        <PiggyBank size={16} aria-hidden="true" />
                      </span>
                    </div>
                    <div className="metric-value sensitive">
                      {monthMetrics?.metrics.savingsRate?.valueBps != null
                        ? `${(Number(monthMetrics.metrics.savingsRate.valueBps) / 100).toFixed(1).replace(".", ",")}%`
                        : savingsRate == null
                          ? "—"
                          : `${savingsRate.toFixed(1)}%`}
                    </div>
                    {savingsRate != null && (
                      <ProgressBar
                        className="section-space"
                        value={Math.max(0, Math.min(100, savingsRate))}
                        label="Taxa de poupança"
                        tone={savingsRate >= 0 ? "positive" : "negative"}
                      />
                    )}
                    <p className="subtitle">
                      {income > 0 && !monthPartial
                        ? `Quanto das receitas do mês sobrou após as despesas. ${monthMetrics ? metricVariation(monthMetrics.metrics.savingsRate) : ""}`
                        : "Indisponível sem receitas realizadas no mês."}
                    </p>
                  </div>
                  <div className="card">
                    <div className="panel-head">
                      <div>
                        <h2>Próximos vencimentos</h2>
                        <p className="subtitle">
                          Despesas planejadas, parcelas, faturas, recorrências
                          e dívidas
                        </p>
                      </div>
                    </div>
                    {upcomingItems.length ? (
                      <div className="upcoming-list">
                        {upcomingItems.map((item) => {
                          const badge = dateBadge(item.date);
                          return (
                            <div className="upcoming-item" key={item.id}>
                              <div className="upcoming-date" aria-hidden="true">
                                <span>
                                  <strong>{badge.day}</strong>
                                  {badge.month}
                                </span>
                              </div>
                              <div className="upcoming-main">
                                <strong>{item.title}</strong>
                                <span>
                                  <time dateTime={item.date}>
                                    {formatDate(item.date)}
                                  </time>{" "}
                                  · {item.meta}
                                </span>
                              </div>
                              <div className="event-value">
                                <Money
                                  value={item.amount}
                                  currency={item.currency}
                                />
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    ) : (
                      <EmptyState
                        icon={<CalendarClock size={22} aria-hidden="true" />}
                        title="Nenhum vencimento próximo"
                      >
                        Sem despesas planejadas, parcelas, faturas,
                        recorrências ou dívidas próximas.
                      </EmptyState>
                    )}
                  </div>
                </div>

                <DashboardDetails
                  state={state}
                  month={dashboardMonth}
                  history={
                    historicalPosition?.month === dashboardMonth
                      ? historicalPosition
                      : selectedMonth
                  }
                  income={income}
                  metrics={monthMetrics}
                  execute={execute}
                  readOnly={Boolean(privacy?.readOnly)}
                  onNavigateAlert={(alert) => {
                    const destination = alertDestination(alert as any);
                    if (destination) navigateToEvidence(destination);
                  }}
                />
                <Evolution
                  transactions={tx
                    .map((t: Item) => ({
                      ...t,
                      amount:
                        t.amountBrl === undefined ? t.amount : t.amountBrl,
                    }))
                    .filter(
                      (t: Item) =>
                        !["cancelled", "planned"].includes(t.status) &&
                        (!state.asOf || t.date <= state.asOf),
                    )}
                  history={state.monthlyHistory || []}
                />
              </>
            )}

            {spec && (
              <div className="card">
                <div className="panel-head spec-head">
                  <div>
                    <h2>
                      {page} <span className="count-pill">{list.length}</span>
                    </h2>
                    {list.length !== filtered.length && (
                      <p className="subtitle">
                        {filtered.length} de {list.length} registros
                      </p>
                    )}
                  </div>
                  <div className="filter-bar">
                    <div className="search-field">
                      <Search size={15} aria-hidden="true" />
                      <input
                        className="search"
                        type="search"
                        placeholder="Buscar..."
                        aria-label="Buscar"
                        value={search}
                        onChange={(e) => {
                          setOffset(0);
                          setSearch(e.target.value);
                        }}
                      />
                      {search && (
                        <button
                          type="button"
                          className="search-clear"
                          aria-label="Limpar busca"
                          onClick={() => {
                            setOffset(0);
                            setSearch("");
                          }}
                        >
                          <X size={14} aria-hidden="true" />
                        </button>
                      )}
                    </div>
                    {page === "Transações" && (
                      <>
                        <input
                          className="search"
                          type="month"
                          aria-label="Filtrar por mês"
                          value={month}
                          onChange={(e) => {
                            setOffset(0);
                            setMonth(e.target.value);
                          }}
                        />
                        <select
                          className="search"
                          aria-label="Filtrar por conta"
                          value={accountFilter}
                          onChange={(e) => {
                            setOffset(0);
                            setAccountFilter(e.target.value);
                          }}
                        >
                          <option value="">Todas as contas</option>
                          {accounts.map((a) => (
                            <option key={a.id} value={a.id}>
                              {a.name}
                            </option>
                          ))}
                        </select>
                        <select
                          className="search"
                          aria-label="Filtrar por categoria"
                          value={categoryFilter}
                          onChange={(e) => {
                            setOffset(0);
                            setCategoryFilter(e.target.value);
                          }}
                        >
                          <option value="">Todas as categorias</option>
                          {categories.map((a) => (
                            <option key={a.id} value={a.id}>
                              {a.name}
                            </option>
                          ))}
                        </select>
                        <select
                          className="search"
                          aria-label="Filtrar por tag"
                          value={tagFilter}
                          onChange={(e) => {
                            setOffset(0);
                            setTagFilter(e.target.value);
                          }}
                        >
                          <option value="">Todas as tags</option>
                          {(state.tags || []).map((a: Item) => (
                            <option key={a.id} value={a.id}>
                              {a.name}
                            </option>
                          ))}
                        </select>
                        <select
                          className="search"
                          aria-label="Filtrar por integrante"
                          value={memberFilter}
                          onChange={(e) => {
                            setOffset(0);
                            setMemberFilter(e.target.value);
                          }}
                        >
                          <option value="">Todos os integrantes</option>
                          {(state.members || []).map((m: Item) => (
                            <option key={m.id} value={m.id}>
                              {m.name}
                            </option>
                          ))}
                        </select>
                      </>
                    )}
                    {hasFilters && (
                      <button
                        type="button"
                        className="button ghost small"
                        onClick={clearFilters}
                      >
                        Limpar filtros
                      </button>
                    )}
                  </div>
                </div>
                {filtered.length ? (
                  <>
                    <TableWrap>
                      <table className="list">
                        <thead>
                          <tr>
                            {spec.fields.slice(0, 4).map((f) => (
                              <th
                                scope="col"
                                key={f.key}
                                className={
                                  f.type === "money" ? "num" : undefined
                                }
                              >
                                {f.label}
                              </th>
                            ))}
                            {page === "Contas" && (
                              <th scope="col" className="num">
                                Saldo atual
                              </th>
                            )}
                            {page === "Contas" && (
                              <th scope="col">Titulares</th>
                            )}
                            <th scope="col" className="table-actions-head">
                              <span className="sr-only">Ações</span>
                            </th>
                          </tr>
                        </thead>
                        <tbody>
                          {filtered
                            .slice(firstRow, firstRow + limit)
                            .map((item: Item) => (
                              <tr key={item.id}>
                                {spec.fields.slice(0, 4).map((f) => {
                                  const isMoney = f.type === "money";
                                  let content: React.ReactNode;
                                  if (
                                    f.key === "kind" &&
                                    investmentLabel(item)
                                  ) {
                                    content = investmentLabel(item);
                                  } else if (
                                    f.key === "description" &&
                                    item.investmentId
                                  ) {
                                    content =
                                      investments.find(
                                        (i) => i.id === item.investmentId,
                                      )?.name || "Investimento";
                                  } else if (isMoney) {
                                    content = (
                                      <Money
                                        value={item[f.key]}
                                        currency={
                                          page === "Objetivos"
                                            ? "BRL"
                                            : nativeCurrency(item)
                                        }
                                      />
                                    );
                                  } else if (f.collection) {
                                    content =
                                      (state[f.collection] || []).find(
                                        (x: Item) => x.id === item[f.key],
                                      )?.name || "—";
                                  } else {
                                    content =
                                      f.options?.find(
                                        (o) => o[0] === item[f.key],
                                      )?.[1] ||
                                      item[f.key] ||
                                      "—";
                                  }
                                  const showBadge =
                                    f.key === "kind" ||
                                    f.key === "status" ||
                                    (page === "Contas" && f.key === "type");
                                  const empty = content === "—";
                                  return (
                                    <td
                                      key={f.key}
                                      className={cx(
                                        isMoney && "num",
                                        empty && "cell-empty",
                                      )}
                                    >
                                      {f.key === "description" ? (
                                        <>
                                          <span className="cell-primary">
                                            {content}
                                          </span>
                                          {item.categoryId && (
                                            <span className="cell-sub">
                                              {categories.find(
                                                (c) => c.id === item.categoryId,
                                              )?.name || ""}
                                            </span>
                                          )}
                                          {Array.isArray(item.tagIds) &&
                                            item.tagIds.length > 0 && (
                                              <span className="cell-sub">
                                                {item.tagIds
                                                  .map(
                                                    (tagId: string) =>
                                                      (state.tags || []).find(
                                                        (t: Item) =>
                                                          t.id === tagId,
                                                      )?.name,
                                                  )
                                                  .filter(Boolean)
                                                  .join(" · ")}
                                              </span>
                                            )}
                                        </>
                                      ) : showBadge && !empty ? (
                                        <Badge
                                          tone={badgeToneFor(
                                            f.key,
                                            item[f.key],
                                            page,
                                          )}
                                        >
                                          {content}
                                        </Badge>
                                      ) : (
                                        content
                                      )}
                                    </td>
                                  );
                                })}
                                {page === "Contas" && (
                                  <td className="num">
                                    {item.type === "loan" ? (
                                      <>
                                        <Money
                                          value={item.outstandingBalance ?? 0}
                                          currency={item.currency}
                                        />
                                        <span className="cell-sub">
                                          Saldo devedor
                                          {item.nextDueDate
                                            ? ` · vence ${formatDate(item.nextDueDate)}`
                                            : ""}
                                        </span>
                                      </>
                                    ) : (
                                      <Money
                                        value={
                                          state.summary?.balances?.[item.id] || 0
                                        }
                                        currency={item.currency}
                                      />
                                    )}
                                  </td>
                                )}
                                {page === "Contas" && (
                                  <td>
                                    {(() => {
                                      const holderIds: string[] =
                                        Array.isArray(item.memberIds) &&
                                        item.memberIds.length
                                          ? item.memberIds
                                          : item.memberId
                                            ? [item.memberId]
                                            : [];
                                      const names = holderIds
                                        .map(
                                          (id: string) =>
                                            (state.members || []).find(
                                              (m: Item) => m.id === id,
                                            )?.name,
                                        )
                                        .filter(Boolean);
                                      return names.length ? names.join(", ") : "—";
                                    })()}
                                  </td>
                                )}
                                <td>
                                  {page === "Transações" &&
                                  item.reconciliationId ? (
                                    <div className="reconciled-note">
                                      <Badge tone="info">Conciliado</Badge>
                                      <span className="cell-sub">
                                        Desfaça em Importações
                                      </span>
                                    </div>
                                  ) : page === "Transações" &&
                                    investmentLabel(item) &&
                                    item.kind !== "refund" ? (
                                    <div className="table-actions">
                                      <button
                                        type="button"
                                        className="button secondary small"
                                        onClick={() =>
                                          goToPage("Investimentos")
                                        }
                                      >
                                        Ver carteira
                                      </button>
                                    </div>
                                  ) : (
                                    <div className="table-actions">
                                      {page === "Recorrências" && (
                                        <button
                                          type="button"
                                          className="button secondary small"
                                          onClick={async () => {
                                            const ok = await confirm({
                                              title: "Registrar lançamento?",
                                              message: `Registrar ${
                                                item.description ||
                                                "esta recorrência"
                                              } em ${formatDate(item.date)} e avançar para o próximo vencimento?`,
                                              confirmLabel: "Registrar",
                                            });
                                            if (!ok) return;
                                            const token =
                                              snackbar.getSessionToken();
                                            try {
                                              await execute({
                                                type: "generate_recurrence",
                                                id: item.id,
                                                date: item.date,
                                              });
                                              if (
                                                snackbar.isSessionCurrent(token)
                                              )
                                                snackbar.success(
                                                  "Lançamento gerado a partir da recorrência.",
                                                  {
                                                    key: `recurrence.generate:${item.id}`,
                                                  },
                                                );
                                            } catch (e) {
                                              if (
                                                snackbar.isSessionCurrent(token)
                                              )
                                                setError(String(e));
                                            }
                                          }}
                                        >
                                          <Repeat
                                            size={14}
                                            aria-hidden="true"
                                          />
                                          Gerar lançamento
                                        </button>
                                      )}
                                      <button
                                        type="button"
                                        className="icon-button"
                                        title="Editar registro"
                                        onClick={() => {
                                          const data = { ...item };
                                          spec.fields.forEach((f) => {
                                            if (f.type === "money")
                                              data[f.key] =
                                                Number(data[f.key] || 0) / 100;
                                          });
                                          if (page === "Transações") {
                                            data.tagIds = [
                                              ...(Array.isArray(item.tagIds)
                                                ? item.tagIds
                                                : []),
                                            ];
                                          }
                                          if (page === "Contas") {
                                            data.memberIds = [
                                              ...(Array.isArray(item.memberIds) &&
                                              item.memberIds.length
                                                ? item.memberIds
                                                : item.memberId
                                                  ? [item.memberId]
                                                  : []),
                                            ];
                                            if (item.type === "loan") {
                                              data.loanAnnualRatePercent =
                                                Number(
                                                  item.loanAnnualRateBps || 0,
                                                ) / 100;
                                              data.loanLiabilityId =
                                                item.loanLiabilityId || "";
                                            }
                                          }
                                          setError("");
                                          setForm(data);
                                          setModal(true);
                                        }}
                                      >
                                        <Pencil size={14} aria-hidden="true" />
                                        Editar
                                      </button>
                                      <button
                                        type="button"
                                        className="icon-button danger"
                                        aria-label="Excluir"
                                        title="Excluir registro"
                                        onClick={async () => {
                                          const ok = await confirm({
                                            title: "Excluir registro?",
                                            message:
                                              "Esta ação remove o registro do seu espaço e não pode ser desfeita.",
                                            confirmLabel: "Excluir",
                                            tone: "danger",
                                          });
                                          if (!ok) return;
                                          const token =
                                            snackbar.getSessionToken();
                                          try {
                                            await execute({
                                              type: "delete",
                                              collection: spec.collection,
                                              id: item.id,
                                            });
                                            if (
                                              snackbar.isSessionCurrent(token)
                                            )
                                              snackbar.success(
                                                `${recordLabel(spec)} ${spec.feminine ? "excluída" : "excluído"}.`,
                                                {
                                                  key: `record.delete:${spec.collection}:${item.id}`,
                                                },
                                              );
                                          } catch (e) {
                                            if (
                                              snackbar.isSessionCurrent(token)
                                            )
                                              setError(String(e));
                                          }
                                        }}
                                      >
                                        <Trash2 size={15} aria-hidden="true" />
                                      </button>
                                    </div>
                                  )}
                                </td>
                              </tr>
                            ))}
                        </tbody>
                      </table>
                    </TableWrap>
                    {filtered.length > limit && (
                      <div className="pagination">
                        <span>
                          Exibindo{" "}
                          <strong>
                            {firstRow + 1}–
                            {Math.min(firstRow + limit, filtered.length)}
                          </strong>{" "}
                          de <strong>{filtered.length}</strong> registros
                        </span>
                        <div className="pagination-controls">
                          <button
                            type="button"
                            className="button secondary small"
                            disabled={!firstRow}
                            onClick={() => setOffset(firstRow - limit)}
                          >
                            Anterior
                          </button>
                          <button
                            type="button"
                            className="button secondary small"
                            disabled={firstRow + limit >= filtered.length}
                            onClick={() => setOffset(firstRow + limit)}
                          >
                            Próxima
                          </button>
                        </div>
                      </div>
                    )}
                  </>
                ) : list.length ? (
                  <EmptyState
                    icon={<Search size={22} aria-hidden="true" />}
                    title="Nenhum resultado encontrado"
                  >
                    Tente ajustar a busca ou limpar os filtros ativos.
                  </EmptyState>
                ) : (
                  <EmptyState
                    icon={<Landmark size={22} aria-hidden="true" />}
                    title={spec.emptyTitle}
                  >
                    {spec.emptyCopy}
                  </EmptyState>
                )}
              </div>
            )}

            {page === "Categorias" && (
              <TagsManager state={state} execute={execute} />
            )}
            {page === "Patrimônio" && (
              <PortfolioView state={state} execute={execute} />
            )}
            {page === "Investimentos" && (
              <Investments state={state} execute={execute} />
            )}
            {page === "Objetivos" && (
              <Goals
                state={state}
                execute={execute}
                focusGoalId={goalFocusId || undefined}
              />
            )}
            {page === "Orçamento" && (
              <Budget
                key={
                  budgetFocusMonth
                    ? `budget-focus-${budgetFocusMonth}`
                    : "budget-default"
                }
                state={state}
                execute={execute}
                initialMonth={budgetFocusMonth || undefined}
              />
            )}
            {page === "Simulações" && (
              <>
                <Simulations state={state} simulate={simulate} execute={execute} />
                <ExtendedSimulators
                  state={state}
                  simulate={simulate}
                  execute={execute}
                />
                <AdvancedPlanning state={state} simulate={simulate} />
              </>
            )}
            {page === "Cartões" && (
              <Cards
                key={
                  cardFocusInvoiceKey
                    ? `cards-focus-${cardFocusInvoiceKey}`
                    : "cards-default"
                }
                state={state}
                execute={execute}
                focusInvoiceKey={cardFocusInvoiceKey || undefined}
              />
            )}
            {page === "Importações" && (
              <>
                <Imports state={state} execute={execute} call={call} />
                <Positions state={state} execute={execute} />
              </>
            )}
            {page === "Open Finance" && (
              // Retorno de ações via Snackbar global; condições visíveis via Alert.
              <OpenFinancePage
                call={call}
                state={state}
                refreshState={refreshState}
              />
            )}
            {page === "Assistente IA" && (
              <AssistantPage
                call={call}
                reportsSection={aiReportsSection}
                explainRequest={explainRequest}
              />
            )}
            {page === "Relatórios" && (
              <>
                {aiReportsSection}
                {canUseAiModule && <MonthlyReview call={call} />}
                <Reports state={state} execute={execute} />
              </>
            )}
            {page === "Família" && (
              <FamilyPage
                state={state}
                execute={execute}
                simulate={simulate}
                call={call}
                refreshState={refreshState}
                onSessionExit={exitProfile}
              />
            )}
            {page === "Sincronização" && (
              // Retorno de ações via Snackbar global; condições visíveis via Alert.
              <DeviceSyncPage call={call} />
            )}
            {page === "Configurações" && (
              <div className="settings-stack">
                <div className="settings-layout">
                  <section className="card settings-card">
                    <div className="panel-head">
                      <div>
                        <h2>Preferências</h2>
                        <p className="subtitle">
                          Aparência, privacidade e bloqueio automático deste
                          computador.
                        </p>
                      </div>
                    </div>
                    <div className="settings-grid">
                      <label className="field">
                        <span>Tema</span>
                        <select
                          value={theme}
                          onChange={(e) => {
                            setTheme(e.target.value);
                            localStorage.setItem("theme", e.target.value);
                          }}
                        >
                          <option value="light">Claro</option>
                          <option value="dark">Escuro</option>
                        </select>
                      </label>
                      <label className="field">
                        <span>Valores financeiros</span>
                        <select
                          value={String(hidden)}
                          onChange={(e) => {
                            setHidden(e.target.value === "true");
                            localStorage.setItem("hidden", e.target.value);
                          }}
                        >
                          <option value="false">Visíveis</option>
                          <option value="true">Ocultos</option>
                        </select>
                      </label>
                      <label className="field">
                        <span>Movimento</span>
                        <select
                          value={motion}
                          onChange={(e) => {
                            setMotion(e.target.value);
                            localStorage.setItem("motion", e.target.value);
                          }}
                        >
                          <option value="system">Seguir o sistema</option>
                          <option value="reduced">Reduzido</option>
                        </select>
                      </label>
                      <label className="field">
                        <span>Bloquear após (minutos)</span>
                        <NumericInput
                          format="integer"
                          min={1}
                          max={1440}
                          value={lockMinutes}
                          onChange={(value) => {
                            const n = Number(value);
                            if (n >= 1 && n <= 1440) {
                              setLockMinutes(n);
                              localStorage.setItem("lockMinutes", String(n));
                            }
                          }}
                        />
                      </label>
                    </div>
                    <div className="settings-note">
                      <Eye size={16} aria-hidden="true" />
                      <span>
                        A ocultação visual de valores não substitui o bloqueio
                        do espaço. O tema e a preferência de movimento também
                        valem na tela de acesso.
                      </span>
                    </div>
                  </section>

                  {canManageFamily && <Credentials />}
                </div>

                {/* Salvar e testar conexão já usam o Snackbar contextual da seção. */}
                {canManageFamily && <AiSettings call={call} />}

                <DiagnosisSettingsForm
                  settings={
                    Array.isArray(state.diagnosisSettings)
                      ? state.diagnosisSettings[0] || null
                      : null
                  }
                  resolved={state.diagnosis?.settings || null}
                  canManage={canManageFamily}
                  onSave={async (item) => {
                    await execute({
                      type: "put",
                      collection: "diagnosisSettings",
                      item,
                    });
                  }}
                />

                {canManageFamily && (
                  <IntegrityCheck call={call} canManage={canManageFamily} />
                )}

                {canManageFamily && (
                  <AuditHistory
                    call={call}
                    users={(state.users || []).map((user: Item) => ({
                      id: user.id,
                      name: user.name,
                    }))}
                  />
                )}

                {canManageFamily && (
                  <TrashBin
                    call={call}
                    canManage={canManageFamily}
                    onRestored={(snapshot) => setState(snapshot)}
                  />
                )}

                <Updates call={call} canManage={canManageFamily} />

                <section className="card settings-card">
                  <div className="panel-head">
                    <div>
                      <h2>Dados e backup</h2>
                      <p className="subtitle">
                        Salve uma cópia do seu espaço ou restaure um backup
                        existente.
                      </p>
                    </div>
                  </div>
                  <BackupSettings
                    call={call}
                    canManage={canManageFamily}
                    onRestore={() => {
                      setError("");
                      setRestoreOpen(true);
                    }}
                  />
                  <div className="settings-actions">
                    <button
                      type="button"
                      className="button secondary"
                      onClick={() => setSpaceManagerOpen(true)}
                    >
                      Gerenciar espaços financeiros
                    </button>
                    <button
                      type="button"
                      className="button secondary"
                      onClick={lockVault}
                    >
                      <LockKeyhole size={16} aria-hidden="true" /> Bloquear
                      agora
                    </button>
                  </div>
                  <div className="settings-note">
                    <ShieldCheck size={16} aria-hidden="true" />
                    <span>
                      O backup inclui os dados do espaço protegidos pelas
                      credenciais vigentes. Guarde o arquivo em local seguro.
                    </span>
                  </div>
                </section>
              </div>
            )}
          </div>
        </div>
      </main>

      {restoreOpen && (
        <Modal title="Restaurar backup" onClose={closeRestoreModal}>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void restoreBackup();
            }}
          >
            <p className="subtitle" style={{ marginTop: 0, marginBottom: 16 }}>
              A restauração substitui os dados atuais do espaço após a
              confirmação. Informe a senha do arquivo de backup.
            </p>
            <label className="field">
              <span>Senha do backup</span>
              <input
                type="password"
                required
                autoComplete="off"
                value={restorePassword}
                onChange={(e) => setRestorePassword(e.target.value)}
              />
            </label>
            {error && <Alert variant="error" message={error} />}
            <div className="modal-actions">
              <button
                type="button"
                className="button secondary"
                onClick={closeRestoreModal}
              >
                Cancelar
              </button>
              <button className="button" disabled={busy}>
                {busy ? (
                  <LoaderCircle
                    className="icon-spin"
                    size={16}
                    aria-hidden="true"
                  />
                ) : (
                  <FileUp size={16} aria-hidden="true" />
                )}
                {busy ? "Restaurando..." : "Restaurar backup"}
              </button>
            </div>
          </form>
        </Modal>
      )}

      {modal && spec && (
        <Modal
          title={`${form.id ? "Editar" : "Adicionar"} ${spec.singular}`}
          onClose={() => {
            setModal(false);
            setForm({});
            setError("");
          }}
          size={spec.fields.length > 5 ? "lg" : "md"}
        >
          <form onSubmit={save}>
            <div className="form-grid">
              {spec.fields
                .filter((f) => {
                  if (f.key === "destinationAccountId")
                    return form.kind === "transfer";
                  if (page === "Contas") {
                    const loanOnly = [
                      "loanPrincipal",
                      "loanAnnualRatePercent",
                      "loanTermMonths",
                      "loanSystem",
                      "loanStartDate",
                      "loanDueDay",
                      "loanLiabilityId",
                    ];
                    if (loanOnly.includes(f.key)) return form.type === "loan";
                    if (f.key === "initialBalance") return form.type !== "loan";
                  }
                  return true;
                })
                .map((f) =>
                  f.type === "multiMembers" || f.type === "multiTags" ? (
                    <div className="field" key={f.key}>
                      <span>{f.label}</span>
                      <div role="group" aria-label={f.label}>
                        {(state[f.collection!] || []).length ? (
                          (state[f.collection!] || []).map((m: Item) => (
                            <label key={m.id} className="checkbox-field">
                              <input
                                type="checkbox"
                                checked={
                                  Array.isArray(form[f.key]) &&
                                  form[f.key].includes(m.id)
                                }
                                onChange={(e) => {
                                  const current: string[] = Array.isArray(
                                    form[f.key],
                                  )
                                    ? form[f.key]
                                    : [];
                                  setForm({
                                    ...form,
                                    [f.key]: e.target.checked
                                      ? [...current, m.id]
                                      : current.filter(
                                          (id: string) => id !== m.id,
                                        ),
                                  });
                                }}
                              />
                              {m.name}
                            </label>
                          ))
                        ) : (
                          <span className="subtitle">
                            {f.type === "multiTags"
                              ? "Nenhuma tag cadastrada"
                              : "Nenhum integrante cadastrado"}
                          </span>
                        )}
                      </div>
                    </div>
                  ) : f.key === "currency" ? (
                    <CurrencyField
                      key={f.key}
                      label={f.label}
                      value={String(form[f.key] || "BRL")}
                      disabled={Boolean(form.id)}
                      onChange={(v) => setForm({ ...form, [f.key]: v })}
                    />
                  ) : (
                  <label
                    className={cx(
                      "field",
                      ["name", "description", "externalAccountId"].includes(
                        f.key,
                      ) && "field--full",
                    )}
                    key={f.key}
                  >
                    <span>{f.label}</span>
                    {f.options || f.collection ? (
                      <select
                        disabled={f.key === "currency" && Boolean(form.id)}
                        required={
                          ![
                            "memberId",
                            "loanLiabilityId",
                            "parentCategoryId",
                            "categoryId",
                            "institution",
                            "externalAccountId",
                          ].includes(f.key) &&
                          !(
                            f.key === "accountId" &&
                            ["Investimentos", "Objetivos"].includes(page)
                          ) &&
                          !(
                            f.key === "destinationAccountId" &&
                            form.kind !== "transfer"
                          )
                        }
                        value={
                          form[f.key] ||
                          (f.key === "currency"
                            ? "BRL"
                            : f.key === "visibility"
                              ? "joint"
                              : "")
                        }
                        onChange={(e) =>
                          setForm({ ...form, [f.key]: e.target.value })
                        }
                      >
                        <option value="">Selecione</option>
                        {(
                          f.options ||
                          (state[f.collection!] || [])
                            .filter(
                              (x: Item, index: number, list: Item[]) => {
                                if (f.key === "loanLiabilityId")
                                  return (
                                    x.kind === "liability" &&
                                    list.findIndex(
                                      (y: Item) => y.id === x.id,
                                    ) === index
                                  );
                                return (
                                  page !== "Objetivos" ||
                                  f.key !== "accountId" ||
                                  (x.currency || "BRL") === "BRL"
                                );
                              },
                            )
                            .map((x: Item) => [x.id, x.name])
                        ).map(([v, l]: string[]) => (
                          <option value={v} key={v}>
                            {l}
                          </option>
                        ))}
                      </select>
                    ) : f.type === "money" ||
                      f.type === "percent" ||
                      f.type === "number" ? (
                      <NumericInput
                        disabled={
                          page === "Investimentos" &&
                          Boolean(form.id) &&
                          f.key === "amount"
                        }
                        required={
                          ![
                            "deadline",
                            "institution",
                            "externalAccountId",
                            "institution",
                          ].includes(f.key)
                        }
                        format={
                          f.type === "money"
                            ? "money"
                            : f.type === "percent"
                              ? "percent"
                              : "integer"
                        }
                        currency={
                          page === "Contas"
                            ? normalizeCurrencyCode(form.currency) || "BRL"
                            : normalizeCurrencyCode(
                                (
                                  state.accounts || []
                                ).find(
                                  (account: Item) =>
                                    account.id === form.accountId,
                                )?.currency,
                              ) || "BRL"
                        }
                        step={f.type === "number" ? "1" : "0.01"}
                        value={form[f.key] ?? ""}
                        onChange={(value) =>
                          setForm({ ...form, [f.key]: value })
                        }
                      />
                    ) : (
                      <input
                        disabled={
                          page === "Investimentos" &&
                          Boolean(form.id) &&
                          f.key === "amount"
                        }
                        required={
                          ![
                            "deadline",
                            "institution",
                            "externalAccountId",
                            "institution",
                          ].includes(f.key)
                        }
                        type={f.type || "text"}
                        value={form[f.key] ?? ""}
                        onChange={(e) =>
                          setForm({ ...form, [f.key]: e.target.value })
                        }
                      />
                    )}
                  </label>
                ))}
            </div>
            {error && <Alert variant="error" message={error} />}
            <div className="modal-actions">
              <button
                type="button"
                className="button secondary"
                onClick={() => {
                  setModal(false);
                  setForm({});
                  setError("");
                }}
              >
                Cancelar
              </button>
              <button className="button" disabled={busy}>
                {busy && (
                  <LoaderCircle
                    className="icon-spin"
                    size={16}
                    aria-hidden="true"
                  />
                )}
                {busy ? "Salvando..." : "Salvar"}
              </button>
            </div>
          </form>
        </Modal>
      )}
      {spaceManagerOpen && (
        <SpaceManagerDialog
          spaces={spaces}
          activeId={activeSpaceId}
          actions={spaceActions}
          onClose={() => setSpaceManagerOpen(false)}
        />
      )}
      {confirmDialog}

      {alertsOpen && (
        <NotificationCenter
          state={state as Item}
          execute={execute}
          readOnly={Boolean(privacy?.readOnly)}
          onClose={() => setAlertsOpen(false)}
          onNavigate={(alert) => {
            const destination = alertDestination(alert);
            setAlertsOpen(false);
            if (destination) navigateToEvidence(destination);
          }}
        />
      )}

      <AssistantDrawer
        call={call}
        context={explainRequest?.context ?? assistantContext}
        canUseAi={canUseAiModule}
        hiddenOnCurrentPage={page === "Assistente IA"}
        open={assistantDrawerOpen}
        onOpenChange={(drawerOpen) => {
          setAssistantDrawerOpen(drawerOpen);
          if (!drawerOpen) setExplainRequest(null);
        }}
        initialDraft={explainRequest?.question}
        initialDraftNonce={explainRequest?.nonce}
      />
    </div>
  );
}
export default function App() {
  return (
    <SnackbarProvider>
      <AppShell />
    </SnackbarProvider>
  );
}
