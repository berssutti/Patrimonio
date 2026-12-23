import "./openfinance.css";
import React, { useEffect, useId, useRef, useState } from "react";
import {
  Check,
  CheckCircle2,
  Copy,
  ExternalLink,
  History,
  Landmark,
  LoaderCircle,
  Plus,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import {
  Badge,
  EmptyState,
  Modal,
  formatDate,
  formatMoney,
  useConfirm,
} from "../../ui";
import { Alert, useSnackbar } from "../../components/Snackbar";

type PluggyConnectOptions = {
  connectToken: string;
  includeSandbox?: boolean;
  onSuccess?: (data: any) => void;
  onError?: (error: any) => void;
  onClose?: () => void;
};

type PluggyConnectWidget = {
  init?: () => void;
  show?: () => void;
  close?: () => void;
};

type PluggyConnectConstructor = new (
  options: PluggyConnectOptions,
) => PluggyConnectWidget;

declare global {
  interface Window {
    PluggyConnect?: PluggyConnectConstructor;
  }
}

const PLUGGY_CONNECT_SCRIPT_URL =
  "https://cdn.pluggy.ai/pluggy-connect/v2.5.0/pluggy-connect.js";

let pluggyScriptPromise: Promise<void> | null = null;

function loadPluggyConnectScript(): Promise<void> {
  if (typeof window === "undefined") {
    return Promise.reject(new Error("Ambiente sem navegador."));
  }
  if (window.PluggyConnect) return Promise.resolve();
  if (pluggyScriptPromise) return pluggyScriptPromise;
  pluggyScriptPromise = new Promise<void>((resolve, reject) => {
    if (typeof document === "undefined") {
      reject(new Error("Ambiente sem navegador."));
      return;
    }
    const existing = document.querySelector<HTMLScriptElement>(
      'script[data-pluggy-connect="true"]',
    );
    if (existing) {
      const loaded = () => {
        if (window.PluggyConnect) resolve();
        else reject(new Error("Assistente da Pluggy indisponível."));
      };
      existing.addEventListener("load", loaded);
      existing.addEventListener("error", () =>
        reject(new Error("Não foi possível carregar o assistente da Pluggy.")),
      );
      if (existing.dataset.loaded === "true") loaded();
      return;
    }
    const script = document.createElement("script");
    script.src = PLUGGY_CONNECT_SCRIPT_URL;
    script.async = true;
    script.dataset.pluggyConnect = "true";
    script.addEventListener("load", () => {
      script.dataset.loaded = "true";
      if (window.PluggyConnect) resolve();
      else reject(new Error("Assistente da Pluggy indisponível."));
    });
    script.addEventListener("error", () =>
      reject(new Error("Não foi possível carregar o assistente da Pluggy.")),
    );
    document.head.appendChild(script);
  }).catch((error) => {
    pluggyScriptPromise = null;
    throw error;
  });
  return pluggyScriptPromise;
}

function PluggyConnectHost({
  connectToken,
  includeSandbox,
  onSuccess,
}: {
  connectToken: string;
  includeSandbox: boolean;
  onSuccess: (itemId: string) => void;
}) {
  const [status, setStatus] = useState("Carregando assistente da Pluggy…");
  const [scriptError, setScriptError] = useState("");
  const onSuccessRef = useRef(onSuccess);
  const widgetRef = useRef<PluggyConnectWidget | null>(null);
  onSuccessRef.current = onSuccess;

  useEffect(() => {
    let cancelled = false;
    let widget: PluggyConnectWidget | null = null;
    widgetRef.current = null;
    setStatus("Carregando assistente da Pluggy…");
    setScriptError("");
    loadPluggyConnectScript()
      .then(() => {
        if (cancelled) return;
        const Ctor = window.PluggyConnect;
        if (!Ctor) {
          setScriptError("Assistente da Pluggy indisponível.");
          return;
        }
        try {
          widget = new Ctor({
            connectToken,
            includeSandbox,
            onSuccess: (data: any) => {
              const itemId = data?.item?.id || data?.id || data?.itemId;
              if (!itemId) {
                setScriptError(
                  "A Pluggy não retornou o identificador da autorização.",
                );
                return;
              }
              onSuccessRef.current(String(itemId));
            },
            onError: () =>
              setScriptError(
                "A conexão não foi concluída no assistente da Pluggy. Feche e tente novamente.",
              ),
            onClose: () =>
              setStatus(
                "Assistente fechado. Se a autorização não foi concluída, abra novamente.",
              ),
          });
          widgetRef.current = widget;
          setStatus(
            "Siga as instruções do assistente da Pluggy para autorizar a instituição.",
          );
          widget.init?.();
        } catch (error) {
          setScriptError(errText(error));
        }
      })
      .catch((error) => {
        if (!cancelled) setScriptError(errText(error));
      });
    return () => {
      cancelled = true;
      widgetRef.current = null;
      try {
        widget?.close?.();
      } catch {
        // Ignora falha ao fechar o widget de terceiros.
      }
    };
  }, [connectToken, includeSandbox]);

  function openWidget() {
    const widget = widgetRef.current;
    if (!widget) return;
    try {
      if (widget.show) widget.show();
      else widget.init?.();
    } catch (error) {
      setScriptError(errText(error));
    }
  }

  return (
    <div className="openfinance-pluggy-host">
      <p role="status">{status}</p>
      {scriptError && (
        <Alert
          variant="error"
          message={scriptError}
          onDismiss={() => setScriptError("")}
          dismissLabel="Fechar mensagem de erro"
        />
      )}
      <div className="openfinance-auth-actions">
        <button
          type="button"
          className="button secondary small"
          onClick={openWidget}
        >
          <ExternalLink size={14} aria-hidden="true" />
          Abrir janela da Pluggy
        </button>
      </div>
    </div>
  );
}

export interface OpenFinancePageProps {
  call: (cmd: string, args?: Record<string, unknown>) => Promise<any>;
  state?: any;
  refreshState?: () => Promise<void> | void;
}

type AnyRecord = Record<string, any>;

const PERMISSIONS = [
  { id: "accounts", label: "Contas" },
  { id: "transactions", label: "Transações" },
  { id: "cards", label: "Cartões e faturas" },
  { id: "loans", label: "Financiamentos e empréstimos" },
  { id: "investments", label: "Investimentos" },
] as const;

const ALL_PERMISSION_IDS = PERMISSIONS.map((permission) => permission.id);

const CONNECTION_STATUS: Record<
  string,
  {
    label: string;
    tone: "positive" | "negative" | "warning" | "neutral" | "info";
  }
> = {
  pending_authorization: { label: "Aguardando autorização", tone: "warning" },
  active: { label: "Ativa", tone: "positive" },
  syncing: { label: "Sincronizando", tone: "info" },
  error: { label: "Erro", tone: "negative" },
  reconnect_required: { label: "Precisa reconectar", tone: "warning" },
  revoked: { label: "Revogada", tone: "neutral" },
};

const RUN_STATUS: Record<
  string,
  {
    label: string;
    tone: "positive" | "negative" | "warning" | "neutral" | "info";
  }
> = {
  success: { label: "Sucesso", tone: "positive" },
  partial: { label: "Parcial", tone: "warning" },
  failed: { label: "Falha", tone: "negative" },
  blocked: { label: "Bloqueada", tone: "warning" },
};

function errText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

function isOverview(value: any): boolean {
  return Boolean(
    value &&
    typeof value === "object" &&
    ("connections" in value || "settings" in value || "runs" in value),
  );
}

function normalizeOverview(value: AnyRecord): AnyRecord {
  return {
    settings: value.settings || {},
    providers: Array.isArray(value.providers) ? value.providers : [],
    connections: Array.isArray(value.connections) ? value.connections : [],
    runs: Array.isArray(value.runs) ? value.runs : [],
    reviews: Array.isArray(value.reviews) ? value.reviews : [],
  };
}

function formatDateTime(value?: string | null): string {
  if (!value) return "—";
  const date = formatDate(value);
  const match = /T(\d{2}:\d{2})/.exec(value);
  return match ? `${date} ${match[1]}` : date;
}

function permissionLabel(id: string): string {
  return PERMISSIONS.find((permission) => permission.id === id)?.label || id;
}

function providerLabel(provider?: string): string {
  if (provider === "demo") return "Demo";
  if (provider === "gateway") return "Gateway";
  if (provider === "pluggy") return "Pluggy";
  return provider || "—";
}

function isFuture(value?: string | null): boolean {
  if (!value) return false;
  const time = Date.parse(value);
  return Number.isFinite(time) && time > Date.now();
}

function directionLabel(direction?: string): string {
  if (direction === "debit") return "Débito";
  if (direction === "credit") return "Crédito";
  return direction || "—";
}

function ReviewSnapshot({
  label,
  snapshot,
}: {
  label: string;
  snapshot: AnyRecord | null | undefined;
}) {
  const hasDetails = Boolean(
    snapshot &&
    (snapshot.description != null ||
      snapshot.amount != null ||
      snapshot.date != null ||
      snapshot.direction != null ||
      snapshot.principal != null ||
      snapshot.termMonths != null),
  );
  return (
    <div className="openfinance-review-snapshot">
      <h4>{label}</h4>
      {hasDetails ? (
        <dl>
          {snapshot?.description != null && (
            <div>
              <dt>Descrição</dt>
              <dd>{String(snapshot.description)}</dd>
            </div>
          )}
          {snapshot?.amount != null && (
            <div>
              <dt>Valor</dt>
              <dd>{formatMoney(Number(snapshot.amount))}</dd>
            </div>
          )}
          {snapshot?.date != null && (
            <div>
              <dt>Data</dt>
              <dd>{formatDate(String(snapshot.date))}</dd>
            </div>
          )}
          {snapshot?.direction != null && (
            <div>
              <dt>Sentido</dt>
              <dd>{directionLabel(String(snapshot.direction))}</dd>
            </div>
          )}
          {snapshot?.principal != null && (
            <div>
              <dt>Principal</dt>
              <dd>{formatMoney(Number(snapshot.principal))}</dd>
            </div>
          )}
          {snapshot?.outstandingBalance != null && (
            <div>
              <dt>Saldo devedor</dt>
              <dd>{formatMoney(Number(snapshot.outstandingBalance))}</dd>
            </div>
          )}
          {snapshot?.annualRateBps != null && (
            <div>
              <dt>Taxa anual</dt>
              <dd>{`${(Number(snapshot.annualRateBps) / 100).toFixed(2).replace(".", ",")}%`}</dd>
            </div>
          )}
          {snapshot?.termMonths != null && (
            <div>
              <dt>Prazo</dt>
              <dd>{`${snapshot.termMonths} meses`}</dd>
            </div>
          )}
          {snapshot?.currency != null && (
            <div>
              <dt>Moeda</dt>
              <dd>{String(snapshot.currency)}</dd>
            </div>
          )}
        </dl>
      ) : (
        <p className="muted">Sem detalhes</p>
      )}
    </div>
  );
}

export default function OpenFinancePage({
  call,
  refreshState,
}: OpenFinancePageProps) {
  const snackbar = useSnackbar();
  const uid = useId().replace(/[:]/g, "");
  const ids = {
    gatewayUrl: `${uid}-gateway-url`,
    gatewayToken: `${uid}-gateway-token`,
    pluggyClientId: `${uid}-pluggy-client-id`,
    pluggyClientSecret: `${uid}-pluggy-client-secret`,
    connectProvider: `${uid}-connect-provider`,
    connectInstitution: `${uid}-connect-institution`,
  };

  const { confirm, confirmDialog } = useConfirm();

  const [overview, setOverview] = useState<AnyRecord | null>(null);
  const [loading, setLoading] = useState(true);
  // `error` guarda só a falha de carregamento inicial (Alert com retry);
  // resultados de operação vão para a Snackbar global.
  const [error, setError] = useState("");
  const [pluggyFormError, setPluggyFormError] = useState("");

  const [gatewayUrl, setGatewayUrl] = useState("");
  const [gatewayToken, setGatewayToken] = useState("");
  const [savingGateway, setSavingGateway] = useState(false);
  const [clearingGatewayToken, setClearingGatewayToken] = useState(false);

  const [pluggyClientId, setPluggyClientId] = useState("");
  const [pluggyClientSecret, setPluggyClientSecret] = useState("");
  const [savingPluggy, setSavingPluggy] = useState(false);
  const [testingPluggy, setTestingPluggy] = useState(false);
  const [clearingPluggy, setClearingPluggy] = useState(false);
  const [pluggyAuth, setPluggyAuth] = useState<{
    connectionId: string;
    connectToken: string;
    includeSandbox: boolean;
    institutionName: string;
  } | null>(null);
  const [completingPluggy, setCompletingPluggy] = useState(false);

  const [busyKeys, setBusyKeys] = useState<Record<string, boolean>>({});
  const busyRef = useRef<Set<string>>(new Set());
  const syncInProgressRef = useRef<Set<string>>(new Set());
  const autoSyncAttemptedRef = useRef<Set<string>>(new Set());

  const [showAdd, setShowAdd] = useState(false);
  const [connectProvider, setConnectProvider] = useState("demo");
  const [institutions, setInstitutions] = useState<any[]>([]);
  const [selectedInstitutionId, setSelectedInstitutionId] = useState("");
  const [selectedPermissions, setSelectedPermissions] = useState<string[]>([
    ...ALL_PERMISSION_IDS,
  ]);
  const [catalogLoading, setCatalogLoading] = useState(false);
  const [catalogError, setCatalogError] = useState("");
  const [connecting, setConnecting] = useState(false);
  const [connectError, setConnectError] = useState("");
  const connectingRef = useRef(false);
  const catalogSequenceRef = useRef(0);

  const [authUrlOverrides, setAuthUrlOverrides] = useState<
    Record<string, string>
  >({});

  const connections: any[] = overview?.connections || [];
  const runs: any[] = overview?.runs || [];
  const reviews: any[] = overview?.reviews || [];
  const providers: any[] = overview?.providers || [];
  const hasGatewayToken = Boolean(overview?.settings?.hasGatewayToken);
  const gatewayProvider = providers.find(
    (provider) => provider.id === "gateway",
  );
  const gatewayConfigured = Boolean(
    gatewayProvider?.configured || overview?.settings?.gatewayUrl,
  );
  const hasPluggyCredentials = Boolean(
    overview?.settings?.hasPluggyCredentials,
  );
  const pluggyProvider = providers.find((provider) => provider.id === "pluggy");
  const pluggyConfigured = Boolean(
    pluggyProvider?.configured || hasPluggyCredentials,
  );
  const pluggyKeyStore = overview?.settings?.pluggyKeyStore;

  const activeCount = connections.filter(
    (connection) => connection.status === "active",
  ).length;
  const attentionCount = connections.filter((connection) =>
    ["pending_authorization", "error", "reconnect_required"].includes(
      connection.status,
    ),
  ).length;
  const transactionsSynced = connections.reduce(
    (sum, connection) => sum + Number(connection.counts?.transactions || 0),
    0,
  );
  const lastSyncAt = connections.reduce<string | null>((latest, connection) => {
    const value = connection.lastSyncedAt as string | null | undefined;
    if (!value) return latest;
    if (!latest) return value;
    return Date.parse(value) > Date.parse(latest) ? value : latest;
  }, null);

  const pendingReviews = reviews.filter(
    (review) => review.status === "pending",
  );
  const resolvedReviews = reviews.filter(
    (review) => review.status !== "pending",
  );

  function beginBusy(key: string): boolean {
    if (busyRef.current.has(key)) return false;
    busyRef.current.add(key);
    setBusyKeys((current) => ({ ...current, [key]: true }));
    return true;
  }

  function endBusy(key: string) {
    busyRef.current.delete(key);
    setBusyKeys((current) => {
      const next = { ...current };
      delete next[key];
      return next;
    });
  }

  function isConnectionBusy(connectionId: string): boolean {
    return Object.keys(busyKeys).some((key) =>
      key.startsWith(`${connectionId}:`),
    );
  }

  function notifySuccess(token: number, message: string, key: string) {
    if (snackbar.isSessionCurrent(token)) snackbar.success(message, { key });
  }

  function notifyInfo(token: number, message: string, key: string) {
    if (snackbar.isSessionCurrent(token)) snackbar.info(message, { key });
  }

  function notifyWarning(token: number, message: string, key: string) {
    if (snackbar.isSessionCurrent(token)) snackbar.warning(message, { key });
  }

  function notifyError(token: number, message: string, key: string) {
    if (snackbar.isSessionCurrent(token)) snackbar.error(message, { key });
  }

  function applyOverview(payload: any) {
    if (!isOverview(payload)) return;
    const normalized = normalizeOverview(payload);
    setOverview(normalized);
    setGatewayUrl(String(normalized.settings?.gatewayUrl || ""));
  }

  function mergeConnection(connection: AnyRecord, authUrl?: string | null) {
    if (!connection?.id) return;
    const effectiveAuthUrl = authUrl || connection.authorizationUrl;
    if (effectiveAuthUrl) {
      setAuthUrlOverrides((current) => ({
        ...current,
        [connection.id]: String(effectiveAuthUrl),
      }));
    }
    setOverview((current) => {
      if (!current) return current;
      const exists = current.connections.some(
        (item: any) => item.id === connection.id,
      );
      const nextConnections = exists
        ? current.connections.map((item: any) =>
            item.id === connection.id ? { ...item, ...connection } : item,
          )
        : [connection, ...current.connections];
      return { ...current, connections: nextConnections };
    });
  }

  async function reloadAndMerge(
    returnedConnection?: AnyRecord | null,
    authUrl?: string | null,
  ) {
    try {
      const payload = await call("open_finance_overview");
      if (isOverview(payload)) applyOverview(payload);
    } catch {
      // A operação principal já foi concluída; mantemos o estado atual.
    }
    if (returnedConnection) {
      mergeConnection(returnedConnection, authUrl);
    }
  }

  async function executeSync(
    connectionId: string,
    opts: {
      trigger?: "manual" | "auto" | "retry";
      force?: boolean;
      silentError?: boolean;
    } = {},
  ): Promise<string | null> {
    const trigger = opts.trigger || "manual";
    const busyKey = `${connectionId}:sync`;
    if (!beginBusy(busyKey)) return null;
    syncInProgressRef.current.add(connectionId);
    const token = snackbar.getSessionToken();
    const key = `openfinance.sync:${connectionId}`;
    try {
      const args: Record<string, unknown> = opts.force
        ? { connectionId, force: true, trigger }
        : { connectionId, trigger };
      const result = await call("open_finance_sync", args);
      if (isOverview(result)) applyOverview(result);
      await refreshState?.();
      // Sincronização automática é silenciosa no sucesso: o histórico e o
      // estado da conexão já refletem a execução, sem ruído a cada ciclo.
      if (trigger !== "auto") {
        notifySuccess(token, "Sincronização concluída.", key);
      }
      return null;
    } catch (e) {
      const message = errText(e);
      // Falha automática (silentError) é consolidada por runAutoSync com a
      // mesma key; não notificamos aqui para não duplicar.
      if (!opts.silentError) notifyError(token, message, key);
      try {
        const payload = await call("open_finance_overview");
        if (isOverview(payload)) applyOverview(payload);
      } catch {
        // Mantém a mensagem de erro da sincronização.
      }
      return message;
    } finally {
      syncInProgressRef.current.delete(connectionId);
      endBusy(busyKey);
    }
  }

  async function runAutoSync(
    payload: any,
    isCancelled: () => boolean = () => false,
  ) {
    const candidates: any[] = Array.isArray(payload?.connections)
      ? payload.connections
      : [];
    for (const connection of candidates) {
      if (isCancelled()) return;
      if (!connection?.id || autoSyncAttemptedRef.current.has(connection.id)) {
        continue;
      }
      const due =
        connection.status === "active" &&
        connection.autoSyncEnabled &&
        connection.nextAutoSyncAt &&
        Date.parse(connection.nextAutoSyncAt) <= Date.now() &&
        !isFuture(connection.nextRetryAt);
      if (!due) continue;
      if (syncInProgressRef.current.size > 0) continue;
      autoSyncAttemptedRef.current.add(connection.id);
      const token = snackbar.getSessionToken();
      const syncError = await executeSync(connection.id, {
        trigger: "auto",
        silentError: true,
      });
      if (syncError && !isCancelled()) {
        // Key por conexão: falhas repetidas da mesma conexão substituem a
        // notificação anterior em vez de empilhar avisos a cada ciclo.
        notifyWarning(
          token,
          `A sincronização automática de ${connection.institutionName || "uma conexão"} falhou: ${syncError}`,
          `openfinance.sync:${connection.id}`,
        );
      }
    }
  }

  async function loadInitial(
    isCancelled: () => boolean = () => false,
  ): Promise<void> {
    setLoading(true);
    setError("");
    try {
      const payload = await call("open_finance_overview");
      if (isCancelled()) return;
      if (!isOverview(payload)) {
        throw new Error("Resposta inesperada ao carregar o Open Finance.");
      }
      applyOverview(payload);
      setLoading(false);
      await runAutoSync(payload, isCancelled);
    } catch (e) {
      if (isCancelled()) return;
      setError(errText(e));
      setLoading(false);
    }
  }

  useEffect(() => {
    let cancelled = false;
    void loadInitial(() => cancelled);
    return () => {
      cancelled = true;
    };
    // Executa uma vez na montagem; as tentativas de auto-sync usam refs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function saveGateway(event: React.FormEvent) {
    event.preventDefault();
    if (savingGateway) return;
    setSavingGateway(true);
    const sessionToken = snackbar.getSessionToken();
    const token = gatewayToken;
    try {
      const result = await call("open_finance_configure_gateway", {
        gatewayUrl: gatewayUrl.trim(),
        ...(token ? { accessToken: token } : {}),
      });
      if (isOverview(result)) {
        applyOverview(result);
      } else {
        const payload = await call("open_finance_overview");
        if (isOverview(payload)) applyOverview(payload);
      }
      setGatewayToken("");
      notifySuccess(
        sessionToken,
        "Configurações do gateway salvas.",
        "openfinance.settings.save",
      );
    } catch (e) {
      notifyError(sessionToken, errText(e), "openfinance.settings.save");
    } finally {
      setSavingGateway(false);
    }
  }

  async function clearGatewayToken() {
    if (clearingGatewayToken) return;
    setClearingGatewayToken(true);
    const sessionToken = snackbar.getSessionToken();
    try {
      const result = await call("open_finance_clear_gateway_token");
      if (isOverview(result)) {
        applyOverview(result);
      } else {
        const payload = await call("open_finance_overview");
        if (isOverview(payload)) applyOverview(payload);
      }
      setGatewayToken("");
      notifySuccess(
        sessionToken,
        "Token do gateway removido da sessão.",
        "openfinance.settings.gateway.clear",
      );
    } catch (e) {
      notifyError(
        sessionToken,
        errText(e),
        "openfinance.settings.gateway.clear",
      );
    } finally {
      setClearingGatewayToken(false);
    }
  }

  async function savePluggyCredentials(event: React.FormEvent) {
    event.preventDefault();
    if (savingPluggy) return;
    const clientIdValue = pluggyClientId.trim();
    const clientSecretValue = pluggyClientSecret.trim();
    if (!clientIdValue && !clientSecretValue) {
      setPluggyFormError(
        hasPluggyCredentials
          ? "Informe um novo Client ID ou Client Secret da Pluggy."
          : "Informe o Client ID e o Client Secret da Pluggy.",
      );
      return;
    }
    setSavingPluggy(true);
    setPluggyFormError("");
    const sessionToken = snackbar.getSessionToken();
    try {
      const result = await call("open_finance_configure_pluggy", {
        ...(clientIdValue ? { clientId: clientIdValue } : {}),
        ...(clientSecretValue ? { clientSecret: clientSecretValue } : {}),
      });
      if (isOverview(result)) {
        applyOverview(result);
      } else {
        const payload = await call("open_finance_overview");
        if (isOverview(payload)) applyOverview(payload);
      }
      setPluggyClientId("");
      setPluggyClientSecret("");
      notifySuccess(
        sessionToken,
        "Credenciais da Pluggy salvas.",
        "openfinance.pluggy.credentials.save",
      );
    } catch (e) {
      notifyError(
        sessionToken,
        errText(e),
        "openfinance.pluggy.credentials.save",
      );
    } finally {
      setSavingPluggy(false);
    }
  }

  async function testPluggyConnection() {
    if (testingPluggy) return;
    setTestingPluggy(true);
    const sessionToken = snackbar.getSessionToken();
    try {
      await call("open_finance_test_pluggy");
      notifySuccess(
        sessionToken,
        "Conexão com a Pluggy validada.",
        "openfinance.connection.validate",
      );
    } catch (e) {
      notifyError(
        sessionToken,
        errText(e),
        "openfinance.connection.validate",
      );
    } finally {
      setTestingPluggy(false);
    }
  }

  async function clearPluggyCredentials() {
    if (clearingPluggy) return;
    setClearingPluggy(true);
    const sessionToken = snackbar.getSessionToken();
    try {
      const result = await call("open_finance_clear_pluggy_credentials");
      if (isOverview(result)) {
        applyOverview(result);
      } else {
        const payload = await call("open_finance_overview");
        if (isOverview(payload)) applyOverview(payload);
      }
      setPluggyClientId("");
      setPluggyClientSecret("");
      notifySuccess(
        sessionToken,
        "Credenciais da Pluggy removidas.",
        "openfinance.pluggy.credentials.clear",
      );
    } catch (e) {
      notifyError(
        sessionToken,
        errText(e),
        "openfinance.pluggy.credentials.clear",
      );
    } finally {
      setClearingPluggy(false);
    }
  }

  async function openPluggyAuthorization(connection: any) {
    if (!connection?.id) return;
    const busyKey = `${connection.id}:pluggy`;
    if (!beginBusy(busyKey)) return;
    const sessionToken = snackbar.getSessionToken();
    try {
      const result = await call("open_finance_pluggy_authorization", {
        connectionId: connection.id,
      });
      const token = result?.connectToken;
      if (!token) {
        throw new Error("Não foi possível iniciar o assistente da Pluggy.");
      }
      setPluggyAuth({
        connectionId: connection.id,
        connectToken: String(token),
        includeSandbox: Boolean(result?.includeSandbox),
        institutionName: String(
          result?.institutionName || connection.institutionName || "",
        ),
      });
    } catch (e) {
      notifyError(
        sessionToken,
        errText(e),
        `openfinance.pluggy.authorization:${connection.id}`,
      );
    } finally {
      endBusy(busyKey);
    }
  }

  async function completePluggyAuthorization(itemId: string) {
    if (completingPluggy || !pluggyAuth) return;
    const connectionId = pluggyAuth.connectionId;
    setCompletingPluggy(true);
    const sessionToken = snackbar.getSessionToken();
    try {
      const result = await call("open_finance_complete_pluggy_connection", {
        connectionId,
        itemId,
      });
      const returned = result?.connection as AnyRecord | undefined;
      setPluggyAuth(null);
      if (returned?.id) mergeConnection(returned);
      await reloadAndMerge(returned || null, null);
      notifySuccess(
        sessionToken,
        "Conexão Pluggy autorizada.",
        `openfinance.pluggy.authorize:${connectionId}`,
      );
      await executeSync(connectionId, { trigger: "manual" });
    } catch (e) {
      setPluggyAuth(null);
      notifyError(
        sessionToken,
        errText(e),
        `openfinance.pluggy.authorize:${connectionId}`,
      );
      try {
        const payload = await call("open_finance_overview");
        if (isOverview(payload)) applyOverview(payload);
      } catch {
        // Mantém a mensagem de erro da conclusão.
      }
    } finally {
      setCompletingPluggy(false);
    }
  }

  async function loadCatalog(provider: string) {
    const sequence = ++catalogSequenceRef.current;
    setCatalogLoading(true);
    setCatalogError("");
    setInstitutions([]);
    setSelectedInstitutionId("");
    try {
      const result = await call("open_finance_catalog", { provider });
      if (sequence !== catalogSequenceRef.current) return;
      const list = Array.isArray(result)
        ? result
        : Array.isArray(result?.institutions)
          ? result.institutions
          : [];
      setInstitutions(list);
      if (list[0]?.id) setSelectedInstitutionId(String(list[0].id));
    } catch (e) {
      if (sequence !== catalogSequenceRef.current) return;
      setCatalogError(errText(e));
    } finally {
      if (sequence === catalogSequenceRef.current) setCatalogLoading(false);
    }
  }

  function openAddModal() {
    setConnectProvider("demo");
    setSelectedPermissions([...ALL_PERMISSION_IDS]);
    setConnectError("");
    setCatalogError("");
    setInstitutions([]);
    setSelectedInstitutionId("");
    setShowAdd(true);
    void loadCatalog("demo");
  }

  async function copyAuthorizationUrl(url: string) {
    const sessionToken = snackbar.getSessionToken();
    try {
      if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(url);
        notifySuccess(
          sessionToken,
          "Link de autorização copiado.",
          "openfinance.link.copy",
        );
      } else {
        notifyWarning(
          sessionToken,
          "Não foi possível copiar automaticamente. Copie o link de autorização manualmente.",
          "openfinance.link.copy",
        );
      }
    } catch {
      notifyWarning(
        sessionToken,
        "Não foi possível copiar automaticamente. Copie o link de autorização manualmente.",
        "openfinance.link.copy",
      );
    }
  }

  async function verifyAuthorization(connection: any) {
    const busyKey = `${connection.id}:verify`;
    if (!beginBusy(busyKey)) return;
    const sessionToken = snackbar.getSessionToken();
    const key = `openfinance.authorization.verify:${connection.id}`;
    try {
      const result = await call("open_finance_authorization_status", {
        connectionId: connection.id,
      });
      const returned = result?.connection;
      if (returned?.status === "active") {
        mergeConnection(returned, result?.authorizationUrl);
        await executeSync(connection.id, { trigger: "manual" });
      } else {
        await reloadAndMerge(returned, result?.authorizationUrl);
        notifyWarning(
          sessionToken,
          "Autorização ainda pendente. Conclua a autorização no provedor e verifique novamente.",
          key,
        );
      }
    } catch (e) {
      notifyError(sessionToken, errText(e), key);
    } finally {
      endBusy(busyKey);
    }
  }

  async function reconnect(connection: any) {
    const busyKey = `${connection.id}:reconnect`;
    if (!beginBusy(busyKey)) return;
    const sessionToken = snackbar.getSessionToken();
    const key = `openfinance.connection.reconnect:${connection.id}`;
    try {
      const result = await call("open_finance_reconnect", {
        connectionId: connection.id,
      });
      const returned = result?.connection as AnyRecord | undefined;
      const authUrl =
        result?.authorizationUrl || returned?.authorizationUrl || null;
      if (returned?.status === "active") {
        mergeConnection(returned, authUrl);
        await executeSync(connection.id, { trigger: "manual" });
      } else if (returned || authUrl) {
        const pendingConnection = returned
          ? returned
          : {
              ...connection,
              status: "pending_authorization",
              authorizationUrl: authUrl,
            };
        await reloadAndMerge(pendingConnection, authUrl);
        notifyInfo(
          sessionToken,
          "Reconexão iniciada. Conclua a autorização para reativar a conexão.",
          key,
        );
        if (
          connection.provider === "pluggy" ||
          pendingConnection.provider === "pluggy"
        ) {
          await openPluggyAuthorization(pendingConnection);
        }
      } else {
        await reloadAndMerge(null, null);
      }
    } catch (e) {
      notifyError(sessionToken, errText(e), key);
    } finally {
      endBusy(busyKey);
    }
  }

  async function revoke(connection: any) {
    const ok = await confirm({
      title: "Revogar consentimento?",
      message: `Revogar o consentimento de ${connection.institutionName || "esta instituição"}? As sincronizações serão interrompidas, mas os dados já importados serão preservados.`,
      confirmLabel: "Confirmar revogação",
      cancelLabel: "Cancelar",
      tone: "danger",
    });
    if (!ok) {
      notifyInfo(
        snackbar.getSessionToken(),
        "Revogação cancelada.",
        `openfinance.consent.revoke:${connection.id}`,
      );
      return;
    }
    const busyKey = `${connection.id}:revoke`;
    if (!beginBusy(busyKey)) return;
    const sessionToken = snackbar.getSessionToken();
    try {
      const result = await call("open_finance_revoke", {
        connectionId: connection.id,
      });
      if (isOverview(result)) {
        applyOverview(result);
      } else {
        await reloadAndMerge({ ...connection, status: "revoked" }, null);
      }
      await refreshState?.();
      notifySuccess(
        sessionToken,
        "Consentimento revogado. Os dados já importados foram preservados.",
        `openfinance.consent.revoke:${connection.id}`,
      );
    } catch (e) {
      notifyError(
        sessionToken,
        errText(e),
        `openfinance.consent.revoke:${connection.id}`,
      );
    } finally {
      endBusy(busyKey);
    }
  }

  async function setSyncPolicy(
    connection: any,
    autoSyncEnabled: boolean,
    syncIntervalHours: number,
  ) {
    const busyKey = `${connection.id}:policy`;
    if (!beginBusy(busyKey)) return;
    const sessionToken = snackbar.getSessionToken();
    try {
      const result = await call("open_finance_set_sync_policy", {
        connectionId: connection.id,
        autoSyncEnabled,
        syncIntervalHours,
      });
      if (isOverview(result)) {
        applyOverview(result);
      } else {
        await reloadAndMerge(null, null);
      }
      notifySuccess(
        sessionToken,
        "Política de sincronização atualizada.",
        `openfinance.sync.policy:${connection.id}`,
      );
    } catch (e) {
      notifyError(
        sessionToken,
        errText(e),
        `openfinance.sync.policy:${connection.id}`,
      );
    } finally {
      endBusy(busyKey);
    }
  }

  async function resolveReview(review: any, decision: "approve" | "reject") {
    const busyKey = `${review.id}:resolve`;
    if (!beginBusy(busyKey)) return;
    const sessionToken = snackbar.getSessionToken();
    const key = `openfinance.review.resolve:${review.id}`;
    try {
      const result = await call("open_finance_review_resolve", {
        reviewId: review.id,
        decision,
      });
      if (isOverview(result)) {
        applyOverview(result);
      } else {
        await reloadAndMerge(null, null);
      }
      if (decision === "approve") {
        await refreshState?.();
        notifySuccess(sessionToken, "Alteração aprovada e aplicada.", key);
      } else {
        notifyInfo(
          sessionToken,
          "Alteração rejeitada. O dado local foi mantido.",
          key,
        );
      }
    } catch (e) {
      notifyError(sessionToken, errText(e), key);
    } finally {
      endBusy(busyKey);
    }
  }

  async function connectInstitution() {
    if (connectingRef.current) return;
    if (!selectedInstitutionId) {
      setConnectError("Selecione uma instituição para continuar.");
      return;
    }
    if (!selectedPermissions.length) {
      setConnectError("Selecione ao menos uma permissão.");
      return;
    }
    connectingRef.current = true;
    setConnecting(true);
    setConnectError("");
    const sessionToken = snackbar.getSessionToken();
    try {
      const permissions = ALL_PERMISSION_IDS.filter((id) =>
        selectedPermissions.includes(id),
      );
      const institutionName = institutions.find(
        (institution) => institution.id === selectedInstitutionId,
      )?.name;
      const result = await call("open_finance_connect", {
        provider: connectProvider,
        institutionId: selectedInstitutionId,
        ...(institutionName
          ? { institutionName: String(institutionName) }
          : {}),
        permissions,
      });
      const returned = result?.connection as AnyRecord | undefined;
      const authUrl =
        result?.authorizationUrl || returned?.authorizationUrl || null;
      setShowAdd(false);
      if (returned?.status === "active") {
        mergeConnection(returned, authUrl);
        await executeSync(returned.id, { trigger: "manual" });
      } else {
        await reloadAndMerge(returned || null, authUrl);
        if (authUrl) {
          notifyInfo(
            sessionToken,
            "Conexão criada. Conclua a autorização no provedor para ativá-la.",
            "openfinance.institution.add",
          );
        } else if (connectProvider === "pluggy") {
          notifyInfo(
            sessionToken,
            "Conexão criada. Conclua a autorização no assistente da Pluggy.",
            "openfinance.institution.add",
          );
        } else {
          notifySuccess(
            sessionToken,
            "Instituição adicionada.",
            "openfinance.institution.add",
          );
        }
        if (connectProvider === "pluggy" && returned?.id) {
          await openPluggyAuthorization(returned);
        }
      }
    } catch (e) {
      setConnectError(errText(e));
    } finally {
      connectingRef.current = false;
      setConnecting(false);
    }
  }

  if (loading && !overview) {
    return (
      <div className="openfinance-stack">
        <section className="card" aria-label="Open Finance">
          <p role="status">Carregando Open Finance…</p>
        </section>
      </div>
    );
  }

  if (!overview) {
    return (
      <div className="openfinance-stack">
        <section className="card" aria-label="Open Finance">
          <div className="panel-head">
            <div>
              <h2>Open Finance</h2>
              <p className="subtitle">
                Não foi possível carregar suas conexões.
              </p>
            </div>
          </div>
          {error && (
            <Alert
              variant="error"
              message={error}
              action={{
                label: "Tentar novamente",
                onClick: () => void loadInitial(),
              }}
            />
          )}
        </section>
      </div>
    );
  }

  return (
    <div className="openfinance-stack">
      <div className="openfinance-privacy" role="note">
        <ShieldCheck size={16} aria-hidden="true" />
        <span>
          <strong>Privacidade:</strong> no modo Gateway, os segredos do
          agregador ficam somente no servidor; no modo Pluggy direto, as
          credenciais ficam no cofre do sistema operacional e nunca entram no
          banco, no backup ou no cofre de dados. O token do gateway vale apenas
          para esta sessão.
        </span>
      </div>

      <section className="card" aria-label="Resumo do Open Finance">
        <div className="panel-head">
          <div>
            <h2>Resumo</h2>
            <p className="subtitle">
              Conexões bancárias, consentimentos e sincronizações locais.
            </p>
          </div>
          <span className="metric-icon" aria-hidden="true">
            <Landmark size={16} />
          </span>
        </div>
        <div className="openfinance-metrics">
          <div className="openfinance-metric">
            <span className="openfinance-metric-label">Conexões ativas</span>
            <strong>{activeCount}</strong>
          </div>
          <div className="openfinance-metric">
            <span className="openfinance-metric-label">
              Conexões que precisam de atenção
            </span>
            <strong>{attentionCount}</strong>
          </div>
          <div className="openfinance-metric">
            <span className="openfinance-metric-label">
              Transações sincronizadas
            </span>
            <strong>{transactionsSynced}</strong>
          </div>
          <div className="openfinance-metric">
            <span className="openfinance-metric-label">
              Última sincronização
            </span>
            <strong className="openfinance-metric-value-small">
              {lastSyncAt ? formatDateTime(lastSyncAt) : "—"}
            </strong>
          </div>
        </div>
        <p className="field-hint openfinance-summary-note">
          Não há sincronização em segundo plano com o aplicativo fechado. Ao
          abrir esta tela, sincronizamos automaticamente as conexões vencidas.
        </p>
      </section>

      <section className="card" aria-label="Configuração do gateway">
        <div className="panel-head">
          <div>
            <h2>Gateway Open Finance</h2>
            <p className="subtitle">
              URL opcional do serviço que guarda as credenciais do agregador
              fora do Patrimônio.
            </p>
          </div>
          <span className="metric-icon" aria-hidden="true">
            <ShieldCheck size={16} />
          </span>
        </div>

        <form onSubmit={saveGateway}>
          <div className="form-grid">
            <div className="field">
              <label htmlFor={ids.gatewayUrl}>
                <span>URL do gateway</span>
              </label>
              <input
                id={ids.gatewayUrl}
                type="text"
                inputMode="url"
                autoComplete="off"
                value={gatewayUrl}
                disabled={savingGateway || clearingGatewayToken}
                onChange={(e) => setGatewayUrl(e.target.value)}
                placeholder="https://gateway.exemplo.com"
              />
              <span className="field-hint">
                Use uma URL https:// ou http:// somente para localhost,
                127.0.0.1 ou [::1].
              </span>
            </div>
            <div className="field">
              <label htmlFor={ids.gatewayToken}>
                <span>Token do gateway</span>
              </label>
              <input
                id={ids.gatewayToken}
                type="password"
                autoComplete="off"
                value={gatewayToken}
                disabled={savingGateway || clearingGatewayToken}
                onChange={(e) => setGatewayToken(e.target.value)}
                placeholder={
                  hasGatewayToken
                    ? "Token já configurado nesta sessão"
                    : "Token opcional do gateway"
                }
              />
              <span className="field-hint">
                O token fica apenas na memória da sessão e não vai para o
                backup. Informe um novo token e salve para substituí-lo.
              </span>
            </div>
          </div>

          <div
            className="openfinance-token-status"
            aria-label="Estado do token"
          >
            {hasGatewayToken ? (
              <Badge tone="positive">Token nesta sessão</Badge>
            ) : (
              <Badge tone="neutral">Sem token nesta sessão</Badge>
            )}
          </div>

          <div className="openfinance-actions">
            <button
              type="submit"
              className="button"
              disabled={savingGateway || clearingGatewayToken}
            >
              {savingGateway && (
                <LoaderCircle
                  className="icon-spin"
                  size={16}
                  aria-hidden="true"
                />
              )}
              Salvar
            </button>
            <button
              type="button"
              className="button secondary"
              disabled={clearingGatewayToken || savingGateway}
              onClick={() => void clearGatewayToken()}
            >
              {clearingGatewayToken && (
                <LoaderCircle
                  className="icon-spin"
                  size={16}
                  aria-hidden="true"
                />
              )}
              Limpar token
            </button>
          </div>
        </form>
      </section>

      <section className="card" aria-label="Configuração da Pluggy">
        <div className="panel-head">
          <div>
            <h2>Pluggy (conexão direta)</h2>
            <p className="subtitle">
              Conecte instituições diretamente pela Pluggy, sem gateway
              externo. As credenciais ficam no cofre do sistema operacional e
              não entram no banco nem no backup.
            </p>
          </div>
          <span className="metric-icon" aria-hidden="true">
            <ShieldCheck size={16} />
          </span>
        </div>

        <form onSubmit={savePluggyCredentials}>
          <div className="form-grid">
            <div className="field">
              <label htmlFor={ids.pluggyClientId}>
                <span>Client ID da Pluggy</span>
              </label>
              <input
                id={ids.pluggyClientId}
                type="text"
                autoComplete="off"
                value={pluggyClientId}
                disabled={savingPluggy || clearingPluggy}
                onChange={(e) => setPluggyClientId(e.target.value)}
                placeholder={
                  hasPluggyCredentials
                    ? "Configurado — informe para substituir"
                    : "Client ID da sua aplicação Pluggy"
                }
              />
            </div>
            <div className="field">
              <label htmlFor={ids.pluggyClientSecret}>
                <span>Client Secret da Pluggy</span>
              </label>
              <input
                id={ids.pluggyClientSecret}
                type="password"
                autoComplete="off"
                value={pluggyClientSecret}
                disabled={savingPluggy || clearingPluggy}
                onChange={(e) => setPluggyClientSecret(e.target.value)}
                placeholder={
                  hasPluggyCredentials
                    ? "Configurado — informe para substituir"
                    : "Client Secret da sua aplicação Pluggy"
                }
              />
              <span className="field-hint">
                Obtenha Client ID e Client Secret no painel da Pluggy. Para uso
                pessoal, avalie o Meu Pluggy.
              </span>
            </div>
          </div>

          <div
            className="openfinance-token-status"
            aria-label="Estado das credenciais da Pluggy"
          >
            {hasPluggyCredentials ? (
              <Badge tone="positive">Credenciais Pluggy configuradas</Badge>
            ) : (
              <Badge tone="neutral">Sem credenciais Pluggy</Badge>
            )}
          </div>
          {pluggyKeyStore?.warning && (
            <Alert variant="warning" message={String(pluggyKeyStore.warning)} />
          )}
          {pluggyFormError && (
            <Alert variant="error" message={pluggyFormError} />
          )}

          <div className="openfinance-actions">
            <button
              type="submit"
              className="button"
              disabled={savingPluggy || clearingPluggy}
            >
              {savingPluggy && (
                <LoaderCircle
                  className="icon-spin"
                  size={16}
                  aria-hidden="true"
                />
              )}
              Salvar credenciais
            </button>
            <button
              type="button"
              className="button secondary"
              disabled={
                !hasPluggyCredentials || testingPluggy || clearingPluggy
              }
              onClick={() => void testPluggyConnection()}
            >
              {testingPluggy && (
                <LoaderCircle
                  className="icon-spin"
                  size={16}
                  aria-hidden="true"
                />
              )}
              Testar conexão com Pluggy
            </button>
            <button
              type="button"
              className="button secondary"
              disabled={
                !hasPluggyCredentials || clearingPluggy || savingPluggy
              }
              onClick={() => void clearPluggyCredentials()}
            >
              {clearingPluggy && (
                <LoaderCircle
                  className="icon-spin"
                  size={16}
                  aria-hidden="true"
                />
              )}
              Remover credenciais
            </button>
          </div>
        </form>
      </section>

      <section className="card" aria-label="Conexões Open Finance">
        <div className="panel-head">
          <div>
            <h2>Conexões</h2>
            <p className="subtitle">
              Instituições conectadas, consentimentos e sincronizações.
            </p>
          </div>
          <button type="button" className="button" onClick={openAddModal}>
            <Plus size={16} aria-hidden="true" />
            Adicionar instituição
          </button>
        </div>

        {connections.length ? (
          <ul className="openfinance-connections">
            {connections.map((connection) => {
              const status = CONNECTION_STATUS[connection.status] || {
                label: connection.status || "—",
                tone: "neutral" as const,
              };
              const permissions: string[] =
                connection.consent?.permissions || connection.permissions || [];
              const expiresAt =
                connection.consent?.expiresAt ||
                connection.consentExpiresAt ||
                null;
              const authUrl =
                authUrlOverrides[connection.id] ||
                connection.authorizationUrl ||
                null;
              const counts = connection.counts || {};
              const countsLabel = [
                counts.accounts != null ? `${counts.accounts} contas` : null,
                counts.cards != null ? `${counts.cards} cartões` : null,
                counts.loans != null ? `${counts.loans} créditos` : null,
                counts.investments != null
                  ? `${counts.investments} investimentos`
                  : null,
                counts.transactions != null
                  ? `${counts.transactions} transações`
                  : null,
              ]
                .filter(Boolean)
                .join(" · ");
              const busy = isConnectionBusy(connection.id);
              const autoId = `${uid}-${String(connection.id).replace(/[^a-zA-Z0-9_-]/g, "-")}-auto`;
              const intervalId = `${uid}-${String(connection.id).replace(/[^a-zA-Z0-9_-]/g, "-")}-interval`;
              const retryInFuture = isFuture(connection.nextRetryAt);

              return (
                <li key={connection.id} className="openfinance-connection">
                  <div className="openfinance-connection-head">
                    <div className="openfinance-connection-title">
                      <strong>
                        {connection.institutionName || "Instituição"}
                      </strong>
                      <span className="muted">
                        {providerLabel(connection.provider)}
                        {connection.institutionId
                          ? ` · ${connection.institutionId}`
                          : ""}
                      </span>
                    </div>
                    <div className="openfinance-badges">
                      <Badge tone="neutral">
                        {providerLabel(connection.provider)}
                      </Badge>
                      <Badge tone={status.tone}>{status.label}</Badge>
                    </div>
                  </div>

                  <dl className="openfinance-meta">
                    <div>
                      <dt>Consentimento</dt>
                      <dd>
                        {connection.consent?.status
                          ? `Status ${connection.consent.status}`
                          : "—"}
                        {permissions.length
                          ? ` · ${permissions.map(permissionLabel).join(", ")}`
                          : ""}
                      </dd>
                    </div>
                    <div>
                      <dt>Validade do consentimento</dt>
                      <dd>{expiresAt ? formatDateTime(expiresAt) : "—"}</dd>
                    </div>
                    <div>
                      <dt>Última sincronização</dt>
                      <dd>
                        {connection.lastSyncedAt
                          ? formatDateTime(connection.lastSyncedAt)
                          : "Nunca sincronizado"}
                      </dd>
                    </div>
                    <div>
                      <dt>Vínculos sincronizados</dt>
                      <dd>{countsLabel || "—"}</dd>
                    </div>
                    {connection.nextAutoSyncAt && (
                      <div>
                        <dt>Próxima sincronização automática</dt>
                        <dd>{formatDateTime(connection.nextAutoSyncAt)}</dd>
                      </div>
                    )}
                  </dl>

                  {connection.statusReason && (
                    <p className="muted">{String(connection.statusReason)}</p>
                  )}

                  {(connection.lastErrorMessage ||
                    connection.lastErrorCode) && (
                    <Alert
                      variant="error"
                      message={
                        connection.lastErrorMessage ||
                        connection.lastErrorCode
                      }
                    />
                  )}

                  {connection.nextRetryAt && (
                    <p className="field-hint">
                      Nova tentativa a partir de{" "}
                      {formatDateTime(connection.nextRetryAt)}
                    </p>
                  )}

                  {connection.status === "pending_authorization" && (
                    <div className="openfinance-auth-box">
                      {connection.provider === "pluggy" ? (
                        <>
                          <p>
                            Conclua a autorização no assistente da Pluggy para
                            ativar esta conexão.
                          </p>
                          <div className="openfinance-auth-actions">
                            <button
                              type="button"
                              className="button small"
                              disabled={busy}
                              onClick={() =>
                                void openPluggyAuthorization(connection)
                              }
                            >
                              {busyKeys[`${connection.id}:pluggy`] ? (
                                <LoaderCircle
                                  className="icon-spin"
                                  size={15}
                                  aria-hidden="true"
                                />
                              ) : (
                                <ExternalLink
                                  size={14}
                                  aria-hidden="true"
                                />
                              )}
                              Abrir assistente Pluggy
                            </button>
                          </div>
                        </>
                      ) : (
                        <>
                          <p>
                            Conclua a autorização no provedor para ativar esta
                            conexão. Depois volte aqui e verifique o estado.
                          </p>
                          {authUrl ? (
                            <div className="openfinance-auth-actions">
                              <a
                                className="button secondary small"
                                href={authUrl}
                                target="_blank"
                                rel="noreferrer"
                              >
                                <ExternalLink
                                  size={14}
                                  aria-hidden="true"
                                />
                                Abrir link de autorização
                              </a>
                              <button
                                type="button"
                                className="button secondary small"
                                disabled={busy}
                                onClick={() =>
                                  void copyAuthorizationUrl(authUrl)
                                }
                              >
                                <Copy size={14} aria-hidden="true" />
                                Copiar link
                              </button>
                            </div>
                          ) : (
                            <p className="muted">
                              Link de autorização indisponível no momento.
                            </p>
                          )}
                          <button
                            type="button"
                            className="button small"
                            disabled={
                              busy ||
                              Boolean(busyKeys[`${connection.id}:verify`])
                            }
                            onClick={() =>
                              void verifyAuthorization(connection)
                            }
                          >
                            {busyKeys[`${connection.id}:verify`] && (
                              <LoaderCircle
                                className="icon-spin"
                                size={15}
                                aria-hidden="true"
                              />
                            )}
                            Já autorizei, verificar
                          </button>
                        </>
                      )}
                    </div>
                  )}

                  <div className="openfinance-policy">
                    <label className="checkbox-field" htmlFor={autoId}>
                      <input
                        id={autoId}
                        type="checkbox"
                        checked={Boolean(connection.autoSyncEnabled)}
                        disabled={busy || connection.status === "revoked"}
                        onChange={(e) =>
                          void setSyncPolicy(
                            connection,
                            e.target.checked,
                            Number(connection.syncIntervalHours || 24),
                          )
                        }
                      />
                      <span>Sincronização automática</span>
                    </label>
                    <label
                      className="field openfinance-policy-field"
                      htmlFor={intervalId}
                    >
                      <span>Intervalo de sincronização</span>
                      <select
                        id={intervalId}
                        value={String(connection.syncIntervalHours || 24)}
                        disabled={busy || connection.status === "revoked"}
                        onChange={(e) =>
                          void setSyncPolicy(
                            connection,
                            Boolean(connection.autoSyncEnabled),
                            Number(e.target.value),
                          )
                        }
                      >
                        <option value="6">A cada 6 horas</option>
                        <option value="12">A cada 12 horas</option>
                        <option value="24">A cada 24 horas</option>
                      </select>
                    </label>
                  </div>

                  <div className="openfinance-actions">
                    {(connection.status === "active" ||
                      (connection.status === "error" && !retryInFuture)) && (
                      <button
                        type="button"
                        className="button secondary small"
                        disabled={busy}
                        onClick={() =>
                          void executeSync(connection.id, { trigger: "manual" })
                        }
                      >
                        {busyKeys[`${connection.id}:sync`] ? (
                          <LoaderCircle
                            className="icon-spin"
                            size={15}
                            aria-hidden="true"
                          />
                        ) : (
                          <RefreshCw size={14} aria-hidden="true" />
                        )}
                        Sincronizar agora
                      </button>
                    )}

                    {connection.status === "error" && retryInFuture && (
                      <button
                        type="button"
                        className="button small"
                        disabled={busy}
                        onClick={() =>
                          void executeSync(connection.id, {
                            trigger: "retry",
                            force: true,
                          })
                        }
                      >
                        {busyKeys[`${connection.id}:sync`] ? (
                          <LoaderCircle
                            className="icon-spin"
                            size={15}
                            aria-hidden="true"
                          />
                        ) : (
                          <RefreshCw size={14} aria-hidden="true" />
                        )}
                        Tentar novamente
                      </button>
                    )}

                    {(connection.status === "reconnect_required" ||
                      connection.status === "revoked" ||
                      connection.status === "error") && (
                      <button
                        type="button"
                        className="button secondary small"
                        disabled={busy}
                        onClick={() => void reconnect(connection)}
                      >
                        {busyKeys[`${connection.id}:reconnect`] ? (
                          <LoaderCircle
                            className="icon-spin"
                            size={15}
                            aria-hidden="true"
                          />
                        ) : (
                          <RefreshCw size={14} aria-hidden="true" />
                        )}
                        Reconectar
                      </button>
                    )}

                    {connection.status !== "revoked" && (
                      <button
                        type="button"
                        className="button secondary small"
                        disabled={busy}
                        onClick={() => void revoke(connection)}
                      >
                        Revogar consentimento
                      </button>
                    )}
                  </div>
                </li>
              );
            })}
          </ul>
        ) : (
          <EmptyState
            icon={<Landmark size={22} aria-hidden="true" />}
            title="Nenhuma conexão ainda"
          >
            Adicione uma instituição para sincronizar contas, transações,
            cartões e investimentos neste espaço.
          </EmptyState>
        )}
      </section>

      <section className="card" aria-label="Revisões pendentes">
        <div className="panel-head">
          <div>
            <h2>Revisões pendentes</h2>
            <p className="subtitle">
              Alterações vindas do banco que ainda não substituíram os dados
              locais.
            </p>
          </div>
        </div>

        {pendingReviews.length ? (
          <div className="openfinance-reviews">
            {pendingReviews.map((review) => (
              <article key={review.id} className="openfinance-review">
                <div className="openfinance-review-head">
                  <div>
                    <strong>{review.title || "Transação alterada"}</strong>
                    {review.summary && (
                      <p className="muted">{String(review.summary)}</p>
                    )}
                  </div>
                  <span className="muted">
                    {formatDateTime(review.createdAt)}
                  </span>
                </div>
                <div className="openfinance-review-grid">
                  <ReviewSnapshot label="Antes" snapshot={review.before} />
                  <ReviewSnapshot label="Depois" snapshot={review.after} />
                </div>
                <div className="openfinance-actions">
                  <button
                    type="button"
                    className="button small"
                    disabled={Boolean(busyKeys[`${review.id}:resolve`])}
                    onClick={() => void resolveReview(review, "approve")}
                  >
                    {busyKeys[`${review.id}:resolve`] ? (
                      <LoaderCircle
                        className="icon-spin"
                        size={15}
                        aria-hidden="true"
                      />
                    ) : (
                      <Check size={14} aria-hidden="true" />
                    )}
                    Aprovar alteração
                  </button>
                  <button
                    type="button"
                    className="button secondary small"
                    disabled={Boolean(busyKeys[`${review.id}:resolve`])}
                    onClick={() => void resolveReview(review, "reject")}
                  >
                    Rejeitar
                  </button>
                </div>
              </article>
            ))}
          </div>
        ) : (
          <EmptyState
            icon={<CheckCircle2 size={22} aria-hidden="true" />}
            title="Nenhuma revisão pendente"
          >
            Alterações detectadas em transações já importadas aparecerão aqui
            para sua decisão.
          </EmptyState>
        )}

        {resolvedReviews.length > 0 && (
          <div className="openfinance-resolved">
            <h3>Decisões recentes</h3>
            <ul>
              {resolvedReviews.slice(0, 5).map((review) => (
                <li key={review.id}>
                  <span>
                    <strong>{review.title || "Transação alterada"}</strong>
                    {review.summary && (
                      <span className="muted"> · {String(review.summary)}</span>
                    )}
                    {review.resolvedAt && (
                      <span className="muted">
                        {" "}
                        · {formatDateTime(review.resolvedAt)}
                      </span>
                    )}
                  </span>
                  <Badge
                    tone={review.status === "approved" ? "positive" : "neutral"}
                  >
                    {review.status === "approved" ? "Aprovada" : "Rejeitada"}
                  </Badge>
                </li>
              ))}
            </ul>
          </div>
        )}
      </section>

      <section className="card" aria-label="Histórico de sincronizações">
        <div className="panel-head">
          <div>
            <h2>Histórico de sincronizações</h2>
            <p className="subtitle">Execuções recentes desta integração.</p>
          </div>
          <span className="metric-icon" aria-hidden="true">
            <History size={16} />
          </span>
        </div>

        {runs.length ? (
          <ul className="openfinance-runs">
            {runs.map((run) => {
              const runStatus = RUN_STATUS[run.status] || {
                label: run.status || "—",
                tone: "neutral" as const,
              };
              const connection = connections.find(
                (item) => item.id === run.connectionId,
              );
              const counts = run.counts || {};
              const countParts = [
                counts.transactionsImported
                  ? `${counts.transactionsImported} transações importadas`
                  : null,
                counts.accountsCreated || counts.accountsUpdated
                  ? `${(counts.accountsCreated || 0) + (counts.accountsUpdated || 0)} contas`
                  : null,
                counts.cardsCreated || counts.cardsUpdated
                  ? `${(counts.cardsCreated || 0) + (counts.cardsUpdated || 0)} cartões`
                  : null,
                counts.loansCreated || counts.loansUpdated
                  ? `${(counts.loansCreated || 0) + (counts.loansUpdated || 0)} operações de crédito`
                  : null,
                counts.investmentsCreated || counts.investmentsUpdated
                  ? `${(counts.investmentsCreated || 0) + (counts.investmentsUpdated || 0)} investimentos`
                  : null,
                counts.transactionsChanged
                  ? `${counts.transactionsChanged} alterações detectadas`
                  : null,
                counts.reviewsCreated
                  ? `${counts.reviewsCreated} revisões criadas`
                  : null,
                counts.warnings ? `${counts.warnings} avisos` : null,
              ].filter(Boolean);
              const triggerLabel =
                run.trigger === "manual"
                  ? "Manual"
                  : run.trigger === "auto"
                    ? "Automática"
                    : run.trigger === "retry"
                      ? "Nova tentativa"
                      : run.trigger || "—";
              return (
                <li key={run.id} className="openfinance-run">
                  <div className="openfinance-run-main">
                    <strong>{formatDateTime(run.startedAt)}</strong>
                    <span className="muted">
                      {triggerLabel}
                      {connection?.institutionName
                        ? ` · ${connection.institutionName}`
                        : ""}
                    </span>
                    <span className="muted">
                      {countParts.length
                        ? countParts.join(" · ")
                        : "Sem movimentações importadas"}
                    </span>
                    {run.errorMessage && (
                      <span className="openfinance-run-error">
                        {String(run.errorMessage)}
                      </span>
                    )}
                  </div>
                  <Badge tone={runStatus.tone}>{runStatus.label}</Badge>
                </li>
              );
            })}
          </ul>
        ) : (
          <EmptyState
            icon={<History size={22} aria-hidden="true" />}
            title="Nenhuma sincronização ainda"
          >
            As execuções de sincronização aparecerão aqui.
          </EmptyState>
        )}
      </section>

      {showAdd && (
        <Modal
          title="Adicionar instituição"
          size="lg"
          onClose={() => {
            if (!connectingRef.current) setShowAdd(false);
          }}
        >
          <div className="openfinance-modal-stack">
            <div className="field">
              <label htmlFor={ids.connectProvider}>
                <span>Provedor</span>
              </label>
              <select
                id={ids.connectProvider}
                value={connectProvider}
                disabled={connecting}
                onChange={(e) => {
                  setConnectProvider(e.target.value);
                  void loadCatalog(e.target.value);
                }}
              >
                <option value="demo">Demo offline</option>
                <option value="gateway" disabled={!gatewayConfigured}>
                  Gateway
                </option>
                <option value="pluggy" disabled={!pluggyConfigured}>
                  Pluggy (direto)
                </option>
              </select>
              {!gatewayConfigured && (
                <span className="field-hint">
                  Configure a URL do gateway para usar este provedor.
                </span>
              )}
              {!pluggyConfigured && (
                <span className="field-hint">
                  Salve Client ID e Client Secret da Pluggy para usar a conexão
                  direta.
                </span>
              )}
              {connectProvider === "demo" && (
                <span className="field-hint">
                  Dados sintéticos offline, sem rede e sem conta real.
                </span>
              )}
              {connectProvider === "pluggy" && (
                <span className="field-hint">
                  Conexão direta pela Pluggy usando as credenciais salvas no
                  cofre do sistema operacional.
                </span>
              )}
            </div>

            <div className="field">
              <label htmlFor={ids.connectInstitution}>
                <span>Instituição</span>
              </label>
              {catalogLoading ? (
                <p role="status">Carregando catálogo…</p>
              ) : catalogError ? (
                <>
                  <Alert variant="error" message={catalogError} />
                  <button
                    type="button"
                    className="button secondary small"
                    onClick={() => void loadCatalog(connectProvider)}
                  >
                    Recarregar catálogo
                  </button>
                </>
              ) : institutions.length ? (
                <select
                  id={ids.connectInstitution}
                  value={selectedInstitutionId}
                  disabled={connecting}
                  onChange={(e) => setSelectedInstitutionId(e.target.value)}
                >
                  {institutions.map((institution) => (
                    <option key={institution.id} value={institution.id}>
                      {institution.name}
                      {institution.isSandbox ? " (sandbox)" : ""}
                    </option>
                  ))}
                </select>
              ) : (
                <p className="muted">
                  Nenhuma instituição disponível para este provedor.
                </p>
              )}
              {institutions.find(
                (institution) => institution.id === selectedInstitutionId,
              )?.note && (
                <span className="field-hint">
                  {
                    institutions.find(
                      (institution) => institution.id === selectedInstitutionId,
                    )?.note
                  }
                </span>
              )}
            </div>

            <fieldset className="openfinance-permissions">
              <legend>Permissões</legend>
              <p className="field-hint">
                Escolha quais dados esta conexão poderá sincronizar.
              </p>
              <div className="openfinance-permissions-grid">
                {PERMISSIONS.map((permission) => {
                  const permissionId = `${uid}-permission-${permission.id}`;
                  return (
                    <label
                      key={permission.id}
                      className="openfinance-permission-option"
                      htmlFor={permissionId}
                    >
                      <input
                        id={permissionId}
                        type="checkbox"
                        checked={selectedPermissions.includes(permission.id)}
                        disabled={connecting}
                        onChange={(e) =>
                          setSelectedPermissions((current) =>
                            e.target.checked
                              ? [...current, permission.id]
                              : current.filter((id) => id !== permission.id),
                          )
                        }
                      />
                      <span>{permission.label}</span>
                    </label>
                  );
                })}
              </div>
              {!selectedPermissions.length && (
                <p className="field-hint" role="status">
                  Selecione ao menos uma permissão.
                </p>
              )}
            </fieldset>

            {connectError && (
              <Alert variant="error" message={connectError} />
            )}

            <div className="modal-actions">
              <button
                type="button"
                className="button secondary"
                disabled={connecting}
                onClick={() => setShowAdd(false)}
              >
                Cancelar
              </button>
              <button
                type="button"
                className="button"
                disabled={
                  connecting ||
                  catalogLoading ||
                  !selectedInstitutionId ||
                  !selectedPermissions.length
                }
                onClick={() => void connectInstitution()}
              >
                {connecting && (
                  <LoaderCircle
                    className="icon-spin"
                    size={16}
                    aria-hidden="true"
                  />
                )}
                Conectar
              </button>
            </div>
          </div>
        </Modal>
      )}

      {pluggyAuth && (
        <Modal
          title="Autorizar instituição na Pluggy"
          size="lg"
          onClose={() => {
            if (!completingPluggy) setPluggyAuth(null);
          }}
        >
          <div className="openfinance-modal-stack">
            <p>
              Conclua a autorização de{" "}
              <strong>{pluggyAuth.institutionName || "sua instituição"}</strong>{" "}
              no assistente da Pluggy. O retorno ao Patrimônio é automático.
            </p>
            <PluggyConnectHost
              connectToken={pluggyAuth.connectToken}
              includeSandbox={pluggyAuth.includeSandbox}
              onSuccess={(itemId) =>
                void completePluggyAuthorization(itemId)
              }
            />
            <p className="field-hint">
              Se o assistente não abrir, feche esta janela e use "Abrir
              assistente Pluggy" na conexão pendente.
            </p>
            <div className="modal-actions">
              <button
                type="button"
                className="button secondary"
                disabled={completingPluggy}
                onClick={() => setPluggyAuth(null)}
              >
                Fechar
              </button>
            </div>
          </div>
        </Modal>
      )}

      {confirmDialog}
    </div>
  );
}
