import { useCallback, useEffect, useState } from "react";
import { Download, RefreshCw } from "lucide-react";
import type {
  UpdaterCheckResult,
  UpdaterDownloadResult,
  UpdaterStatus,
} from "../contract";
import { Alert, useSnackbar } from "../components/Snackbar";

/**
 * Seção "Atualizações" de Configurações (Fase 8C, item 8.5).
 *
 * A leitura de status é geral (qualquer perfil vê a versão atual e se as
 * atualizações estão configuradas); verificar a rede e baixar o pacote
 * exigem proprietário/`manageUsers` (autorizado de novo no backend), e o
 * botão de baixar só aparece quando há atualização disponível no manifest.
 * Endpoint ausente ou falha de rede mostram aviso sem erro: o aplicativo
 * continua funcionando offline. O pacote é verificado (minisign) no
 * backend antes de ser salvo; a instalação é manual (`dpkg -i`).
 */

export type UpdatesCallFn = (
  command: string,
  args?: Record<string, unknown>,
) => Promise<any>;

export type UpdatesProps = {
  call: UpdatesCallFn;
  /** Proprietário ou `manageUsers` (o backend volta a autorizar). */
  canManage: boolean;
};

export function Updates({ call, canManage }: UpdatesProps) {
  const snackbar = useSnackbar();
  const [status, setStatus] = useState<UpdaterStatus | null>(null);
  const [result, setResult] = useState<UpdaterCheckResult | null>(null);
  const [downloaded, setDownloaded] = useState<string>("");
  const [checking, setChecking] = useState(false);
  const [downloading, setDownloading] = useState(false);

  const loadStatus = useCallback(async () => {
    try {
      const payload = (await call("updater_status")) as UpdaterStatus;
      setStatus(payload);
    } catch {
      setStatus(null);
    }
  }, [call]);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus]);

  const check = async () => {
    setDownloaded("");
    setChecking(true);
    const token = snackbar.getSessionToken();
    try {
      const payload = (await call("updater_check")) as UpdaterCheckResult;
      setResult(payload);
      if (payload.currentVersion) {
        setStatus((current) => ({
          ...(current || ({} as UpdaterStatus)),
          currentVersion: payload.currentVersion,
          configured: payload.configured,
          endpoint: payload.endpoint ?? null,
          publicKeyConfigured: payload.publicKeyConfigured,
        }));
      }
    } catch (e) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(
          e instanceof Error && e.message
            ? e.message
            : "Não foi possível verificar atualizações agora.",
          { key: "updates.check" },
        );
      }
    } finally {
      setChecking(false);
    }
  };

  const download = async () => {
    setDownloading(true);
    const token = snackbar.getSessionToken();
    try {
      const payload = (await call("updater_download")) as UpdaterDownloadResult;
      if (payload.cancelled) {
        if (snackbar.isSessionCurrent(token)) {
          snackbar.info("Download cancelado; nenhum arquivo foi salvo.", {
            key: "updates.download",
          });
        }
        return;
      }
      if (payload.saved && payload.verified) {
        const name = payload.fileName || "pacote verificado";
        setDownloaded(name);
        if (snackbar.isSessionCurrent(token)) {
          snackbar.success(
            `Pacote ${payload.version || ""} verificado e salvo como ${name}.`,
            { key: "updates.download" },
          );
        }
      }
    } catch (e) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(
          e instanceof Error && e.message
            ? e.message
            : "Não foi possível baixar a atualização verificada.",
          { key: "updates.download" },
        );
      }
    } finally {
      setDownloading(false);
    }
  };

  const configured = status?.configured === true;
  const updateAvailable = result?.status === "update_available";

  return (
    <section className="card settings-card" aria-label="Atualizações">
      <div className="panel-head">
        <div>
          <h2>Atualizações</h2>
          <p className="subtitle">
            O aplicativo pode verificar se há uma nova versão assinada. Sem
            endpoint configurado ou sem rede, nada muda: o uso offline
            continua normal.
          </p>
        </div>
      </div>
      <div className="settings-actions">
        <span>
          Versão atual: <strong>{status?.currentVersion || "—"}</strong>
        </span>
        {canManage && (
          <button
            type="button"
            className="button secondary"
            onClick={() => void check()}
            disabled={checking || downloading}
          >
            <RefreshCw size={16} aria-hidden="true" />
            {checking ? "Verificando…" : "Verificar atualizações"}
          </button>
        )}
        {canManage && updateAvailable && (
          <button
            type="button"
            className="button secondary"
            onClick={() => void download()}
            disabled={checking || downloading}
          >
            <Download size={16} aria-hidden="true" />
            {downloading ? "Baixando e verificando…" : "Baixar e verificar"}
          </button>
        )}
      </div>
      {!configured && status && (
        <Alert
          variant="warning"
          role="status"
          message="Atualizações não configuradas neste aplicativo. O funcionamento offline não é afetado."
        />
      )}
      {configured && !result && (
        <Alert
          variant="info"
          role="status"
          message="Verificação de atualizações configurada. A assinatura do pacote é conferida antes de qualquer download ser salvo."
        />
      )}
      {result && (
        <Alert
          variant={result.status === "offline" ? "warning" : "success"}
          role="status"
          message={`${result.message}${
            updateAvailable && result.latestVersion
              ? ` Versão disponível: ${result.latestVersion}.`
              : ""
          }${updateAvailable && result.notes ? ` ${result.notes}` : ""}`}
        />
      )}
      {downloaded && (
        <Alert variant="success" role="status">
          <span>
            Pacote verificado e salvo como {downloaded}. Para instalar,
            execute manualmente: <code>sudo dpkg -i {downloaded}</code> (o
            aplicativo não instala nada sozinho).
          </span>
        </Alert>
      )}
    </section>
  );
}
