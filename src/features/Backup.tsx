import React, { useCallback, useEffect, useState } from "react";
import {
  Archive,
  CheckCircle2,
  Download,
  FileUp,
  FolderOpen,
  RefreshCw,
  ShieldCheck,
  ShieldAlert,
} from "lucide-react";
import { Modal, formatMoney } from "../ui";
import { Alert, useSnackbar } from "../components/Snackbar";
import { NumericInput } from "../numeric";

/**
 * Configurações → Dados e backup (release 0.12.0 — plano 1.0).
 *
 * - corrige o fluxo de backup manual: `backup` devolve `false` quando o
 *   diálogo é cancelado e a UI **não** anuncia sucesso nesse caso;
 * - mostra o indicador de último backup, próxima execução, pasta e erros;
 * - configura o backup automático (pasta, frequência, retenção e ativação),
 *   com validação no backend;
 * - executa o backup automático vencido ao abrir e a cada 5 minutos enquanto
 *   o componente/shell está aberto (sem segundo plano com o app fechado);
 * - "Conferir backup" abre uma cópia temporária com a senha informada e
 *   mostra nome, contagens e totais sem tocar no espaço ativo.
 *
 * Todas as autorizações são reaplicadas no backend (`require_admin`).
 */

export type BackupCallFn = (
  command: string,
  args?: Record<string, unknown>,
) => Promise<any>;

type Props = {
  call: BackupCallFn;
  canManage: boolean;
  onRestore: () => void;
};

export function formatBackupDate(value?: string | null): string {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString("pt-BR");
}

function errorMessage(cause: unknown): string {
  return cause instanceof Error && cause.message
    ? cause.message
    : typeof cause === "string" && cause
      ? cause
      : "Não foi possível concluir a operação de backup.";
}

const FREQUENCY_LABEL: Record<string, string> = {
  daily: "Diário",
  weekly: "Semanal",
  monthly: "Mensal",
};

export function BackupSettings({ call, canManage, onRestore }: Props) {
  const snackbar = useSnackbar();
  const [status, setStatus] = useState<any>(null);
  const [enabled, setEnabled] = useState(false);
  const [folder, setFolder] = useState("");
  const [frequency, setFrequency] = useState("daily");
  const [retention, setRetention] = useState("7");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState("");
  const [inspectOpen, setInspectOpen] = useState(false);
  const [inspectPassword, setInspectPassword] = useState("");
  const [inspectResult, setInspectResult] = useState<any>(null);
  const [inspectError, setInspectError] = useState("");
  const [inspecting, setInspecting] = useState(false);

  const syncForm = useCallback((value: any) => {
    if (!value || typeof value !== "object") return;
    setEnabled(Boolean(value.enabled));
    setFolder(typeof value.folder === "string" ? value.folder : "");
    setFrequency(typeof value.frequency === "string" ? value.frequency : "daily");
    setRetention(String(value.retention ?? 7));
  }, []);

  const applyStatus = useCallback(
    (value: any, sync: boolean) => {
      if (!value || typeof value !== "object") return;
      setStatus(value);
      if (sync) syncForm(value);
    },
    [syncForm],
  );

  const refresh = useCallback(
    async (sync: boolean) => {
      const token = snackbar.getSessionToken();
      try {
        const result = await call("backup_status");
        if (!snackbar.isSessionCurrent(token)) return;
        applyStatus(result, sync);
      } catch (cause) {
        if (!snackbar.isSessionCurrent(token)) return;
        // Mocks antigos/sem o comando: os botões de backup continuam
        // utilizáveis e o erro só aparece se houver falha real de leitura.
        const message = errorMessage(cause);
        if (!/comando inesperado|not a function|is not defined/i.test(message)) {
          setError(message);
        }
      }
    },
    [applyStatus, call, snackbar],
  );

  useEffect(() => {
    if (!canManage) return;
    void refresh(true);
  }, [canManage, refresh]);

  const runDue = useCallback(async () => {
    const token = snackbar.getSessionToken();
    try {
      const result = await call("backup_run_due");
      if (result && typeof result === "object" && "ran" in result) {
        setStatus(result);
        if (result.ran) {
          if (result.ok) {
            syncForm(result);
            if (snackbar.isSessionCurrent(token)) {
              snackbar.success("Backup automático criado.", {
                key: "backup.auto",
              });
            }
          } else if (!result.lastError && snackbar.isSessionCurrent(token)) {
            // Com `lastError`, o painel de estado já exibe o Alert contextual.
            snackbar.error(
              typeof result.error === "string" && result.error
                ? result.error
                : "Falha no backup automático.",
              { key: "backup.auto" },
            );
          }
        }
      }
    } catch {
      // O backup automático nunca derruba a tela; o estado/erro aparece
      // quando a consulta de status ou uma ação explícita falhar.
    }
  }, [call, syncForm, snackbar]);

  useEffect(() => {
    if (!canManage) return;
    void runDue();
    const timer = window.setInterval(() => void runDue(), 5 * 60 * 1000);
    return () => window.clearInterval(timer);
  }, [canManage, runDue]);

  if (!canManage) return null;

  async function manualBackup() {
    setBusy("backup");
    setError("");
    const token = snackbar.getSessionToken();
    try {
      const result = await call("backup");
      if (!snackbar.isSessionCurrent(token)) return;
      if (result === false) {
        snackbar.info("Backup cancelado. Nenhum arquivo foi criado.", {
          key: "backup.manual",
        });
        return;
      }
      snackbar.success("Backup criado com sucesso.", { key: "backup.manual" });
      await refresh(false);
    } catch (cause) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(cause), { key: "backup.manual" });
      }
    } finally {
      setBusy("");
    }
  }

  async function pickFolder() {
    setBusy("pick");
    setError("");
    const token = snackbar.getSessionToken();
    try {
      const result = await call("backup_pick_folder");
      if (typeof result === "string" && result) setFolder(result);
    } catch (cause) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(cause), { key: "backup.pick-folder" });
      }
    } finally {
      setBusy("");
    }
  }

  async function saveConfiguration() {
    setBusy("save");
    setError("");
    const token = snackbar.getSessionToken();
    try {
      const result = await call("backup_configure", {
        settings: {
          enabled,
          folder: folder.trim() ? folder.trim() : null,
          frequency,
          retention: Number(retention),
        },
      });
      applyStatus(result, true);
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Configuração de backup salva.", {
          key: "backup.settings.save",
        });
      }
    } catch (cause) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(cause), { key: "backup.settings.save" });
      }
    } finally {
      setBusy("");
    }
  }

  async function runNow() {
    setBusy("run");
    setError("");
    const token = snackbar.getSessionToken();
    try {
      const result = await call("backup_run_now");
      applyStatus(result, false);
      if (!snackbar.isSessionCurrent(token)) return;
      if (result === false) {
        snackbar.info("Execução do backup automático cancelada.", {
          key: "backup.auto",
        });
        return;
      }
      snackbar.success("Backup automático criado.", { key: "backup.auto" });
    } catch (cause) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(cause), { key: "backup.auto" });
      }
    } finally {
      setBusy("");
    }
  }

  function openInspect() {
    setInspectOpen(true);
    setInspectPassword("");
    setInspectResult(null);
    setInspectError("");
  }

  async function inspectBackup(event: React.FormEvent) {
    event.preventDefault();
    if (!inspectPassword) {
      setInspectError("Informe a senha do backup.");
      return;
    }
    setInspecting(true);
    setInspectError("");
    const token = snackbar.getSessionToken();
    try {
      const result = await call("backup_inspect", {
        password: inspectPassword,
      });
      if (result?.cancelled) {
        setInspectOpen(false);
        if (snackbar.isSessionCurrent(token)) {
          snackbar.info("Inspeção de backup cancelada.", {
            key: "backup.inspect",
          });
        }
        return;
      }
      setInspectResult(result);
    } catch (cause) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errorMessage(cause), { key: "backup.inspect" });
      }
    } finally {
      setInspecting(false);
    }
  }

  const inspectCounts: [string, string][] = [
    ["Contas", "accounts"],
    ["Movimentações", "transactions"],
    ["Investimentos", "investments"],
    ["Cartões", "cards"],
    ["Objetivos", "goals"],
    ["Orçamentos", "budgets"],
  ];

  return (
    <>
      <div className="settings-actions">
        <button
          type="button"
          className="button secondary"
          disabled={busy === "backup"}
          onClick={manualBackup}
        >
          <Download size={16} aria-hidden="true" />{" "}
          {busy === "backup" ? "Criando backup..." : "Fazer backup"}
        </button>
        <button
          type="button"
          className="button secondary"
          disabled={inspecting}
          onClick={openInspect}
        >
          <ShieldCheck size={16} aria-hidden="true" /> Conferir backup
        </button>
        <button type="button" className="button secondary" onClick={onRestore}>
          <FileUp size={16} aria-hidden="true" /> Restaurar backup
        </button>
      </div>

      {error && (
        <Alert
          variant="error"
          message={error}
          onDismiss={() => setError("")}
          dismissLabel="Fechar erro"
        />
      )}

      {status && (
        <div className="backup-status" aria-label="Situação do backup">
          <div className="backup-status-row">
            <Archive size={15} aria-hidden="true" />
            <span>
              <strong>Último backup:</strong>{" "}
              {status.lastSuccessAt
                ? formatBackupDate(status.lastSuccessAt)
                : "nenhum backup realizado ainda"}
              {status.lastFiles?.length ? (
                <span className="cell-sub">
                  {" "}
                  ({Array.isArray(status.lastFiles) ? status.lastFiles.join(", ") : status.lastFiles})
                </span>
              ) : null}
            </span>
          </div>
          {status.folder && (
            <div className="backup-status-row">
              <FolderOpen size={15} aria-hidden="true" />
              <span>
                <strong>Pasta:</strong>{" "}
                <span className="backup-folder">{status.folder}</span>
              </span>
            </div>
          )}
          <div className="backup-status-row">
            {status.enabled && status.folder ? (
              <>
                <RefreshCw size={15} aria-hidden="true" />
                <span>
                  <strong>Backup automático:</strong>{" "}
                  {FREQUENCY_LABEL[status.frequency] || status.frequency}
                  {status.nextDueAt
                    ? ` · próxima execução em ${formatBackupDate(status.nextDueAt)}`
                    : ""}
                </span>
              </>
            ) : (
              <>
                <ShieldAlert size={15} aria-hidden="true" />
                <span>
                  <strong>Backup automático:</strong> desativado
                </span>
              </>
            )}
          </div>
          {status.lastError && (
            <Alert
              variant="error"
              message={`Última tentativa falhou: ${status.lastError}`}
            />
          )}
          {status.stale && !status.lastError && (
            <Alert
              variant="warning"
              role="alert"
              message={
                status.neverBackedUp
                  ? `Nenhum backup realizado ainda. Configure o backup automático ou faça um backup manual para proteger seus dados.`
                  : `O último backup tem mais de ${status.staleDays || 7} dias. Faça um backup manual ou ative o backup automático.`
              }
            />
          )}
          {status.configError && (
            <Alert variant="warning" role="alert" message={status.configError} />
          )}
        </div>
      )}

      <div className="backup-auto">
        <h3>Backup automático</h3>
        <p className="subtitle">
          Copia todos os espaços financeiros para uma pasta escolhida por você,
          sem conexão externa. A retenção remove apenas cópias antigas geradas
          pelo aplicativo.
        </p>
        <div className="settings-grid">
          <label className="check-field">
            <input
              type="checkbox"
              checked={enabled}
              onChange={(event) => setEnabled(event.target.checked)}
            />
            <span>Ativar backup automático</span>
          </label>
          <label className="field">
            <span>Frequência</span>
            <select
              value={frequency}
              onChange={(event) => setFrequency(event.target.value)}
            >
              <option value="daily">Diário</option>
              <option value="weekly">Semanal</option>
              <option value="monthly">Mensal</option>
            </select>
          </label>
          <label className="field">
            <span>Cópias mantidas por espaço</span>
            <NumericInput
              format="integer"
              min={1}
              max={60}
              step="1"
              value={retention}
              onChange={setRetention}
            />
          </label>
          <label className="field">
            <span>Pasta de backup</span>
            <input
              readOnly
              value={folder || "Nenhuma pasta escolhida"}
              title={folder || undefined}
            />
          </label>
        </div>
        <div className="settings-actions">
          <button
            type="button"
            className="button secondary"
            disabled={busy === "pick"}
            onClick={pickFolder}
          >
            <FolderOpen size={16} aria-hidden="true" /> Escolher pasta
          </button>
          <button
            type="button"
            className="button secondary"
            disabled={busy === "save"}
            onClick={saveConfiguration}
          >
            <CheckCircle2 size={16} aria-hidden="true" />{" "}
            {busy === "save" ? "Salvando..." : "Salvar configuração"}
          </button>
          {status?.folder && status?.configured && (
            <button
              type="button"
              className="button secondary"
              disabled={busy === "run"}
              onClick={runNow}
            >
              <RefreshCw size={16} aria-hidden="true" />{" "}
              {busy === "run" ? "Executando..." : "Executar agora"}
            </button>
          )}
        </div>
      </div>

      {inspectOpen && (
        <Modal
          title="Conferir backup"
          onClose={() => setInspectOpen(false)}
          size="md"
        >
          {!inspectResult ? (
            <form onSubmit={inspectBackup}>
              <p className="subtitle">
                Escolha um arquivo de backup e informe a senha dele. A cópia é
                aberta em uma pasta temporária e conferida; nada do seu espaço
                atual é alterado.
              </p>
              <label className="field">
                <span>Senha do backup</span>
                <input
                  type="password"
                  autoFocus
                  value={inspectPassword}
                  onChange={(event) => setInspectPassword(event.target.value)}
                  placeholder="Senha ou chave de recuperação"
                />
              </label>
              {inspectError && (
                <p className="form-error" role="alert">
                  {inspectError}
                </p>
              )}
              <div className="modal-actions">
                <button
                  type="button"
                  className="button secondary"
                  onClick={() => setInspectOpen(false)}
                  disabled={inspecting}
                >
                  Cancelar
                </button>
                <button
                  type="submit"
                  className="button primary"
                  disabled={inspecting}
                >
                  {inspecting ? "Conferindo..." : "Escolher arquivo e conferir"}
                </button>
              </div>
            </form>
          ) : (
            <div className="backup-inspect">
              <div className="backup-inspect-result">
                <CheckCircle2 size={18} aria-hidden="true" />
                <span>Backup íntegro e legível.</span>
              </div>
              <dl className="backup-inspect-grid">
                <div>
                  <dt>Arquivo</dt>
                  <dd>{inspectResult.fileName || "—"}</dd>
                </div>
                <div>
                  <dt>Espaço</dt>
                  <dd>{inspectResult.spaceName || "—"}</dd>
                </div>
                <div>
                  <dt>Patrimônio líquido</dt>
                  <dd>{formatMoney(Number(inspectResult.summary?.netWorth || 0))}</dd>
                </div>
                <div>
                  <dt>Perfis</dt>
                  <dd>{inspectResult.users ?? 0}</dd>
                </div>
              </dl>
              <ul className="backup-inspect-counts">
                {inspectCounts.map(([label, key]) => (
                  <li key={key}>
                    <span>{label}</span>
                    <strong>{Number(inspectResult.counts?.[key] ?? 0)}</strong>
                  </li>
                ))}
              </ul>
              <div className="modal-actions">
                <button
                  type="button"
                  className="button secondary"
                  onClick={() => setInspectResult(null)}
                >
                  Conferir outro
                </button>
                <button
                  type="button"
                  className="button primary"
                  onClick={() => setInspectOpen(false)}
                >
                  Fechar
                </button>
              </div>
            </div>
          )}
        </Modal>
      )}
    </>
  );
}
