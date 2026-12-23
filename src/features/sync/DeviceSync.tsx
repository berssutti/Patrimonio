import "./sync.css";
import { useCallback, useEffect, useId, useRef, useState } from "react";
import {
  Download,
  FolderOpen,
  History,
  KeyRound,
  LoaderCircle,
  MonitorSmartphone,
  RefreshCw,
  Save,
  ShieldCheck,
  Upload,
} from "lucide-react";
import { Badge, EmptyState, TableWrap } from "../../ui";
import { Alert, useSnackbar } from "../../components/Snackbar";

export type DeviceSyncPageProps = {
  call: (cmd: string, args?: Record<string, unknown>) => Promise<any>;
};

type AnyRecord = Record<string, any>;

const transfers = {
  sync: {
    command: "device_sync_now",
    key: "device.sync.run",
    success: "Sincronização concluída.",
  },
  export: {
    command: "device_sync_export",
    key: "device.sync.export",
    success: "Pacote exportado.",
    cancelled: "Exportação cancelada.",
  },
  import: {
    command: "device_sync_import",
    key: "device.sync.import",
    success: "Pacote importado.",
    cancelled: "Importação cancelada.",
  },
};

type Conflict = {
  collection?: string;
  recordId?: string;
  winner?: string;
  reason?: string;
  localUpdatedAt?: string;
  remoteUpdatedAt?: string;
  peerDeviceId?: string;
};

type SyncReport = {
  added?: number;
  updated?: number;
  deleted?: number;
  conflicts?: number | Conflict[];
  conflictCount?: number;
  peers?: number;
  conflictList?: Conflict[];
};

type Peer = {
  fileName?: string;
  deviceId?: string;
  deviceName?: string;
  exportedAt?: string | null;
};

type SyncRun = {
  id?: string;
  startedAt?: string | null;
  finishedAt?: string | null;
  status?: string;
  direction?: string;
  peers?: number;
  added?: number;
  updated?: number;
  deleted?: number;
  conflicts?: number;
  errorMessage?: string | null;
};

type Overview = {
  configured: boolean;
  deviceId: string;
  deviceName: string;
  folderPath: string;
  lastSyncAt: string | null;
  peers: Peer[];
  runs: SyncRun[];
  lastReport: SyncReport | null;
};

const PASSWORD_MIN_LENGTH = 8;

function errText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

function asNumber(value: any): number {
  const n = Number(value);
  return Number.isFinite(n) ? n : 0;
}

function normalizeReport(value: any): SyncReport | null {
  if (!value || typeof value !== "object") return null;
  const conflictsRaw = value.conflicts;
  const conflictList: Conflict[] = Array.isArray(conflictsRaw)
    ? conflictsRaw
    : [];
  return {
    added: value.added != null ? asNumber(value.added) : undefined,
    updated: value.updated != null ? asNumber(value.updated) : undefined,
    deleted: value.deleted != null ? asNumber(value.deleted) : undefined,
    peers:
      typeof value.peers === "number" && Number.isFinite(value.peers)
        ? value.peers
        : undefined,
    conflictList,
    conflictCount:
      value.conflictCount != null
        ? asNumber(value.conflictCount)
        : Array.isArray(conflictsRaw)
          ? conflictsRaw.length
          : typeof conflictsRaw === "number"
            ? conflictsRaw
            : undefined,
    conflicts: conflictsRaw,
  };
}

function normalizeOverview(value: any): Overview {
  const v: AnyRecord = value && typeof value === "object" ? value : {};
  const folderPath = String(v.folderPath ?? v.folder_path ?? "");
  const peers: Peer[] = Array.isArray(v.peers)
    ? v.peers.map((p: any) => ({
        fileName: p?.fileName ?? p?.file_name ?? undefined,
        deviceId: p?.deviceId ?? p?.device_id ?? undefined,
        deviceName: p?.deviceName ?? p?.device_name ?? undefined,
        exportedAt: p?.exportedAt ?? p?.exported_at ?? null,
      }))
    : [];
  const runs: SyncRun[] = Array.isArray(v.runs)
    ? v.runs.map((r: any) => ({
        id: r?.id ?? undefined,
        startedAt: r?.startedAt ?? r?.started_at ?? null,
        finishedAt: r?.finishedAt ?? r?.finished_at ?? null,
        status: r?.status ?? undefined,
        direction: r?.direction ?? undefined,
        peers: r?.peers != null ? asNumber(r.peers) : 0,
        added: r?.added != null ? asNumber(r.added) : 0,
        updated: r?.updated != null ? asNumber(r.updated) : 0,
        deleted: r?.deleted != null ? asNumber(r.deleted) : 0,
        conflicts: r?.conflicts != null ? asNumber(r.conflicts) : 0,
        errorMessage: r?.errorMessage ?? r?.error_message ?? null,
      }))
    : [];
  return {
    configured:
      typeof v.configured === "boolean" ? v.configured : folderPath.trim() !== "",
    deviceId: String(v.deviceId ?? v.device_id ?? ""),
    deviceName: String(v.deviceName ?? v.device_name ?? ""),
    folderPath,
    lastSyncAt: v.lastSyncAt ?? v.last_sync_at ?? null,
    peers,
    runs,
    lastReport: normalizeReport(v.lastReport ?? v.last_report ?? null),
  };
}

function isOverviewLike(value: any): boolean {
  return Boolean(
    value &&
      typeof value === "object" &&
      ("configured" in value ||
        "deviceId" in value ||
        "peers" in value ||
        "runs" in value ||
        "folderPath" in value),
  );
}

function formatDateTime(value?: string | null): string {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return String(value);
  return new Intl.DateTimeFormat("pt-BR", {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  }).format(date);
}

function directionLabel(direction?: string): string {
  switch (direction) {
    case "folder":
      return "Pasta";
    case "export":
      return "Exportação";
    case "import":
      return "Importação";
    default:
      return direction || "—";
  }
}

function statusInfo(status?: string): {
  label: string;
  tone: "positive" | "negative" | "warning" | "neutral" | "info";
} {
  switch (status) {
    case "success":
      return { label: "Sucesso", tone: "positive" };
    case "error":
    case "failed":
      return { label: "Erro", tone: "negative" };
    case "partial":
      return { label: "Parcial", tone: "warning" };
    default:
      return { label: status || "—", tone: "neutral" };
  }
}

function winnerLabel(winner?: string): string {
  if (winner === "local") return "Local";
  if (winner === "remote") return "Remoto";
  return winner || "—";
}

function reasonLabel(reason?: string): string {
  if (reason === "timestamp") return "por data e hora";
  if (reason === "tie") return "por desempate";
  return reason || "";
}

function ReportSummary({ report }: { report: SyncReport }) {
  const conflicts =
    report.conflictCount ??
    (typeof report.conflicts === "number"
      ? report.conflicts
      : (report.conflictList?.length ?? 0));
  return (
    <div className="device-sync-report" aria-label="Relatório da última execução">
      <h3>Relatório da última execução</h3>
      <div className="device-sync-report-stats">
        {report.peers != null && (
          <div className="device-sync-report-stat">
            <span>Pares</span>
            <strong>{report.peers}</strong>
          </div>
        )}
        <div className="device-sync-report-stat">
          <span>Adicionados</span>
          <strong>{report.added ?? 0}</strong>
        </div>
        <div className="device-sync-report-stat">
          <span>Atualizados</span>
          <strong>{report.updated ?? 0}</strong>
        </div>
        <div className="device-sync-report-stat">
          <span>Removidos</span>
          <strong>{report.deleted ?? 0}</strong>
        </div>
        <div className="device-sync-report-stat">
          <span>Conflitos</span>
          <strong>{conflicts}</strong>
        </div>
      </div>
      {report.conflictList && report.conflictList.length > 0 && (
        <div className="device-sync-conflicts">
          <h4>Conflitos</h4>
          <ul>
            {report.conflictList.map((conflict, index) => (
              <li key={`${conflict.collection ?? ""}-${conflict.recordId ?? ""}-${index}`}>
                <strong>{conflict.collection || "Coleção desconhecida"}</strong>
                {" — registro "}
                <code>{conflict.recordId || "—"}</code>
                {" — vencedor: "}
                <strong>{winnerLabel(conflict.winner)}</strong>
                {reasonLabel(conflict.reason) && (
                  <>
                    {" ("}
                    {reasonLabel(conflict.reason)}
                    {")"}
                  </>
                )}
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}

export default function DeviceSyncPage({ call }: DeviceSyncPageProps) {
  const snackbar = useSnackbar();
  const [overview, setOverview] = useState<Overview | null>(null);
  const [loading, setLoading] = useState(true);
  const [deviceName, setDeviceName] = useState("");
  const [folderPath, setFolderPath] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const [error, setError] = useState("");
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const mountedRef = useRef(true);

  const nameId = useId();
  const folderId = useId();
  const folderHintId = useId();
  const passwordId = useId();
  const passwordHintId = useId();
  const passwordWarningId = useId();
  const deviceTitleId = useId();
  const syncTitleId = useId();
  const fileTitleId = useId();
  const historyTitleId = useId();

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const applyOverview = useCallback((value: any) => {
    const normalized = normalizeOverview(value);
    setOverview(normalized);
    setDeviceName(normalized.deviceName);
    setFolderPath(normalized.folderPath);
    return normalized;
  }, []);

  const load = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const result = await call("device_sync_overview");
      if (!mountedRef.current) return;
      applyOverview(result);
    } catch (e) {
      if (!mountedRef.current) return;
      setError(errText(e));
    } finally {
      if (mountedRef.current) setLoading(false);
    }
  }, [applyOverview, call]);

  useEffect(() => {
    void load();
  }, [load]);

  const showSuccess = (token: number, message: string, key: string) => {
    if (snackbar.isSessionCurrent(token)) snackbar.success(message, { key });
  };

  const showInfo = (token: number, message: string, key: string) => {
    if (snackbar.isSessionCurrent(token)) snackbar.info(message, { key });
  };

  const showWarning = (token: number, message: string, key: string) => {
    if (snackbar.isSessionCurrent(token)) snackbar.warning(message, { key });
  };

  const showError = (token: number, message: string, key: string) => {
    if (snackbar.isSessionCurrent(token)) snackbar.error(message, { key });
  };

  const passwordTooShort = passphrase.length < PASSWORD_MIN_LENGTH;
  const passwordWarningVisible = passphrase.length > 0 && passwordTooShort;
  const configured = overview?.configured ?? false;

  const handlePickFolder = async () => {
    setError("");
    setBusyAction("pick");
    const token = snackbar.getSessionToken();
    try {
      const result = await call("device_sync_pick_folder");
      if (!mountedRef.current) return;
      if (typeof result === "string" && result.trim()) {
        setFolderPath(result);
        showInfo(
          token,
          "Pasta selecionada. Salve a configuração para usá-la.",
          "device.sync.folder.pick",
        );
      }
      // null / vazio = usuário cancelou: sem erro e sem notificação.
    } catch (e) {
      if (!mountedRef.current) return;
      showError(token, errText(e), "device.sync.folder.pick");
    } finally {
      if (mountedRef.current) setBusyAction(null);
    }
  };

  const handleSaveConfig = async () => {
    setError("");
    setBusyAction("save");
    const token = snackbar.getSessionToken();
    try {
      const result = await call("device_sync_configure", {
        deviceName: deviceName.trim(),
        folderPath: folderPath.trim(),
      });
      if (!mountedRef.current) return;
      if (isOverviewLike(result)) {
        applyOverview(result);
      } else {
        // Resposta sem overview: recarrega para refletir o estado salvo.
        await load();
        if (!mountedRef.current) return;
      }
      showSuccess(token, "Configuração salva.", "device.sync.settings.save");
    } catch (e) {
      if (!mountedRef.current) return;
      showError(token, errText(e), "device.sync.settings.save");
    } finally {
      if (mountedRef.current) setBusyAction(null);
    }
  };

  const transfer = async (action: keyof typeof transfers) => {
    if (passwordTooShort || (action === "sync" && !configured)) return;
    const operation = transfers[action];
    setError("");
    setBusyAction(action);
    const token = snackbar.getSessionToken();
    try {
      const result = await call(operation.command, { passphrase });
      if (!mountedRef.current) return;
      if ("cancelled" in operation && result?.cancelled === true) {
        showInfo(token, operation.cancelled, operation.key);
        return;
      }
      if (isOverviewLike(result)) {
        applyOverview(result);
      } else {
        await load();
        if (!mountedRef.current) return;
      }
      setPassphrase("");
      if (action === "sync" && result?.status === "partial") {
        showWarning(token, "Sincronização concluída parcialmente.", operation.key);
      } else {
        showSuccess(token, operation.success, operation.key);
      }
    } catch (e) {
      if (!mountedRef.current) return;
      showError(token, errText(e), operation.key);
    } finally {
      if (mountedRef.current) setBusyAction(null);
    }
  };

  if (loading && !overview) {
    return (
      <div className="device-sync-stack">
        <section className="card" aria-label="Sincronização entre dispositivos">
          <p role="status" className="device-sync-loading">
            <LoaderCircle className="icon-spin" size={18} aria-hidden="true" />
            Carregando sincronização…
          </p>
        </section>
      </div>
    );
  }

  if (!overview) {
    return (
      <div className="device-sync-stack">
        <section className="card" aria-label="Sincronização entre dispositivos">
          <div className="panel-head">
            <div>
              <h2>Sincronização entre dispositivos</h2>
              <p className="subtitle">
                Não foi possível carregar a configuração de sincronização.
              </p>
            </div>
          </div>
          {error && (
            <Alert
              variant="error"
              message={error}
              onDismiss={() => setError("")}
              action={
                loading
                  ? undefined
                  : { label: "Tentar novamente", onClick: () => void load() }
              }
            />
          )}
        </section>
      </div>
    );
  }

  const peers = overview.peers;
  const runs = overview.runs;

  return (
    <div className="device-sync-stack">
      <div className="device-sync-privacy" role="note">
        <ShieldCheck size={16} aria-hidden="true" />
        <span>
          <strong>Senha de sincronização:</strong> ela protege os pacotes
          trocados entre dispositivos e não é a senha do cofre. A senha de
          sincronização não é armazenada neste aplicativo nem salva no
          navegador.
        </span>
      </div>

      {error && (
        <Alert
          variant="error"
          message={error}
          onDismiss={() => setError("")}
          dismissLabel="Fechar mensagem de erro"
        />
      )}

      <section className="card" aria-labelledby={deviceTitleId}>
        <div className="panel-head">
          <div>
            <h2 id={deviceTitleId}>Este dispositivo</h2>
            <p className="subtitle">
              Nome e pasta usados para trocar pacotes criptografados com os
              outros dispositivos.
            </p>
          </div>
          <span className="metric-icon" aria-hidden="true">
            <MonitorSmartphone size={16} />
          </span>
        </div>

        <dl className="device-sync-meta">
          <div>
            <dt>Identificador do dispositivo</dt>
            <dd>
              <code>{overview.deviceId || "—"}</code>
            </dd>
          </div>
          <div>
            <dt>Última sincronização</dt>
            <dd>
              {overview.lastSyncAt
                ? formatDateTime(overview.lastSyncAt)
                : "Nunca sincronizado"}
            </dd>
          </div>
          <div>
            <dt>Pasta de sincronização</dt>
            <dd>
              <Badge tone={configured ? "positive" : "warning"}>
                {configured ? "Configurada" : "Não configurada"}
              </Badge>
            </dd>
          </div>
        </dl>

        <div className="field">
          <label htmlFor={nameId}>Nome do dispositivo</label>
          <input
            id={nameId}
            type="text"
            value={deviceName}
            onChange={(e) => setDeviceName(e.target.value)}
            autoComplete="off"
          />
        </div>

        <div className="field">
          <label htmlFor={folderId}>Pasta de sincronização</label>
          <div className="device-sync-folder-row">
            <input
              id={folderId}
              type="text"
              value={folderPath}
              onChange={(e) => setFolderPath(e.target.value)}
              placeholder="Pasta compartilhada de sincronização"
              autoComplete="off"
              aria-describedby={folderHintId}
            />
            <button
              type="button"
              className="button secondary"
              disabled={busyAction === "pick"}
              onClick={() => void handlePickFolder()}
            >
              <FolderOpen size={16} aria-hidden="true" />
              Escolher pasta…
            </button>
          </div>
          <p className="field-hint" id={folderHintId}>
            Escolha uma pasta local ou compartilhada. Pastas compartilhadas
            (Syncthing, OneDrive, iCloud ou Nextcloud) funcionam como
            transporte entre os dispositivos.
          </p>
        </div>

        <div className="device-sync-actions">
          <button
            type="button"
            className="button"
            disabled={busyAction === "save"}
            aria-busy={busyAction === "save"}
            onClick={() => void handleSaveConfig()}
          >
            {busyAction === "save" ? (
              <LoaderCircle className="icon-spin" size={16} aria-hidden="true" />
            ) : (
              <Save size={16} aria-hidden="true" />
            )}
            Salvar configuração
          </button>
        </div>
      </section>

      <section className="card" aria-labelledby={syncTitleId}>
        <div className="panel-head">
          <div>
            <h2 id={syncTitleId}>Sincronizar por pasta</h2>
            <p className="subtitle">
              Troca pacotes criptografados com os pares encontrados na pasta
              configurada.
            </p>
          </div>
          <span className="metric-icon" aria-hidden="true">
            <RefreshCw size={16} />
          </span>
        </div>

        <Alert
          variant="warning"
          role="note"
          className="device-sync-transport"
          message="Pastas compartilhadas (Syncthing, OneDrive, iCloud ou Nextcloud) funcionam como transporte: cada dispositivo grava o seu pacote criptografado e a sincronização mescla as alterações."
        />

        {!configured && (
          <Alert
            variant="warning"
            message="Configure uma pasta de sincronização primeiro e salve a configuração para habilitar a sincronização por pasta."
          />
        )}

        <div className="field">
          <label htmlFor={passwordId}>Senha de sincronização</label>
          <input
            id={passwordId}
            type="password"
            value={passphrase}
            onChange={(e) => setPassphrase(e.target.value)}
            autoComplete="new-password"
            aria-describedby={`${passwordHintId}${
              passwordWarningVisible ? ` ${passwordWarningId}` : ""
            }`}
            aria-invalid={passwordWarningVisible}
          />
          <p className="field-hint" id={passwordHintId}>
            Mínimo de 8 caracteres. Use a mesma senha em todos os dispositivos.
            A senha não é armazenada e é esquecida ao fechar esta tela ou após
            uma operação bem-sucedida.
          </p>
          {passwordWarningVisible && (
            <p className="device-sync-password-warning" id={passwordWarningId}>
              A senha deve ter pelo menos 8 caracteres.
            </p>
          )}
        </div>

        <div className="device-sync-actions">
          <button
            type="button"
            className="button"
            disabled={!configured || passwordTooShort || busyAction === "sync"}
            aria-busy={busyAction === "sync"}
            onClick={() => void transfer("sync")}
          >
            {busyAction === "sync" ? (
              <LoaderCircle className="icon-spin" size={16} aria-hidden="true" />
            ) : (
              <RefreshCw size={16} aria-hidden="true" />
            )}
            Sincronizar agora
          </button>
        </div>

        {overview.lastReport && <ReportSummary report={overview.lastReport} />}

        <div className="device-sync-peers">
          <h3>Pares encontrados</h3>
          {peers.length === 0 ? (
            <EmptyState
              icon={<MonitorSmartphone size={22} aria-hidden="true" />}
              title="Nenhum par encontrado"
            >
              <span>
                Nenhum outro dispositivo publicou um pacote nesta pasta. Sincronize
                em outro dispositivo para ele aparecer aqui.
              </span>
            </EmptyState>
          ) : (
            <ul className="device-sync-peer-list">
              {peers.map((peer, index) => (
                <li
                  key={`${peer.deviceId ?? peer.fileName ?? "peer"}-${index}`}
                  className="device-sync-peer"
                >
                  <div className="device-sync-peer-main">
                    <strong>{peer.deviceName || "Dispositivo sem nome"}</strong>
                    <span>{formatDateTime(peer.exportedAt)}</span>
                  </div>
                  <code>{peer.fileName || "—"}</code>
                </li>
              ))}
            </ul>
          )}
        </div>
      </section>

      <section className="card" aria-labelledby={fileTitleId}>
        <div className="panel-head">
          <div>
            <h2 id={fileTitleId}>Arquivo criptografado</h2>
            <p className="subtitle">
              Exporta ou importa um pacote avulso para mover ou mesclar os
              dados manualmente.
            </p>
          </div>
          <span className="metric-icon" aria-hidden="true">
            <KeyRound size={16} />
          </span>
        </div>
        <p className="device-sync-file-note">
          O pacote é criptografado com a senha de sincronização informada
          acima e não contém a senha do cofre. Use a mesma senha em todos os
          dispositivos e guarde-a em local seguro: sem ela o pacote não pode
          ser aberto.
        </p>
        <div className="device-sync-actions">
          <button
            type="button"
            className="button secondary"
            disabled={passwordTooShort || busyAction === "export"}
            aria-busy={busyAction === "export"}
            onClick={() => void transfer("export")}
          >
            {busyAction === "export" ? (
              <LoaderCircle className="icon-spin" size={16} aria-hidden="true" />
            ) : (
              <Download size={16} aria-hidden="true" />
            )}
            Exportar pacote…
          </button>
          <button
            type="button"
            className="button secondary"
            disabled={passwordTooShort || busyAction === "import"}
            aria-busy={busyAction === "import"}
            onClick={() => void transfer("import")}
          >
            {busyAction === "import" ? (
              <LoaderCircle className="icon-spin" size={16} aria-hidden="true" />
            ) : (
              <Upload size={16} aria-hidden="true" />
            )}
            Importar pacote…
          </button>
        </div>
      </section>

      <section className="card" aria-labelledby={historyTitleId}>
        <div className="panel-head">
          <div>
            <h2 id={historyTitleId}>Histórico</h2>
            <p className="subtitle">
              Execuções recentes de sincronização, exportação e importação.
            </p>
          </div>
          <span className="metric-icon" aria-hidden="true">
            <History size={16} />
          </span>
        </div>
        {runs.length === 0 ? (
          <EmptyState
            icon={<History size={22} aria-hidden="true" />}
            title="Nenhuma execução registrada"
          >
            <span>As próximas sincronizações aparecerão aqui.</span>
          </EmptyState>
        ) : (
          <TableWrap>
            <table className="list">
              <thead>
                <tr>
                  <th scope="col">Data/hora</th>
                  <th scope="col">Direção</th>
                  <th scope="col">Status</th>
                  <th scope="col" className="num">Pares</th>
                  <th scope="col" className="num">Adicionados</th>
                  <th scope="col" className="num">Atualizados</th>
                  <th scope="col" className="num">Removidos</th>
                  <th scope="col" className="num">Conflitos</th>
                  <th scope="col">Erro</th>
                </tr>
              </thead>
              <tbody>
                {runs.map((run, index) => {
                  const status = statusInfo(run.status);
                  return (
                    <tr key={run.id ?? `${run.startedAt ?? ""}-${index}`}>
                      <td>{formatDateTime(run.finishedAt || run.startedAt)}</td>
                      <td>{directionLabel(run.direction)}</td>
                      <td>
                        <Badge tone={status.tone}>{status.label}</Badge>
                      </td>
                      <td className="num">{run.peers ?? 0}</td>
                      <td className="num">{run.added ?? 0}</td>
                      <td className="num">{run.updated ?? 0}</td>
                      <td className="num">{run.deleted ?? 0}</td>
                      <td className="num">{run.conflicts ?? 0}</td>
                      <td>
                        {run.errorMessage ? (
                          <span className="danger">{run.errorMessage}</span>
                        ) : (
                          <span className="cell-empty">—</span>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </TableWrap>
        )}
      </section>
    </div>
  );
}
