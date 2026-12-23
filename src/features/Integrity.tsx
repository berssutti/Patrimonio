import { useCallback, useEffect, useState } from "react";
import {
  AlertCircle,
  CheckCircle2,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
} from "lucide-react";
import { Alert, useSnackbar } from "../components/Snackbar";

/**
 * Central de integridade financeira (release 0.12.0 — plano 1.0).
 *
 * Somente leitura: o backend confere livro-razão, referências, transferências,
 * faturas, duplicatas aparentes e cotações antigas sobre o documento completo.
 * O comando é restrito a administradores no backend; a tela só é montada em
 * Configurações quando `canManage` é verdadeiro.
 */

export type IntegrityCallFn = (
  command: string,
  args?: Record<string, unknown>,
) => Promise<any>;

type Props = {
  call: IntegrityCallFn;
  canManage: boolean;
};

type CheckItem = {
  id: string;
  title: string;
  status: "ok" | "warning" | "error";
  count: number;
  detail: string;
};

function errorMessage(cause: unknown): string {
  return cause instanceof Error && cause.message
    ? cause.message
    : typeof cause === "string" && cause
      ? cause
      : "Não foi possível verificar a integridade dos dados.";
}

function StatusIcon({ status }: { status: string }) {
  if (status === "ok")
    return <CheckCircle2 size={17} aria-hidden="true" />;
  if (status === "error")
    return <AlertCircle size={17} aria-hidden="true" />;
  return <ShieldAlert size={17} aria-hidden="true" />;
}

const STATUS_LABEL: Record<string, string> = {
  ok: "OK",
  warning: "Aviso",
  error: "Erro",
};

export function IntegrityCheck({ call, canManage }: Props) {
  const snackbar = useSnackbar();
  const [result, setResult] = useState<any>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");

  const run = useCallback(
    async (announce = false) => {
      setLoading(true);
      setError("");
      const token = snackbar.getSessionToken();
      try {
        const value = await call("integrity_check");
        if (value && typeof value === "object") {
          setResult(value);
          if (announce && snackbar.isSessionCurrent(token)) {
            const errors = Number(value.errors || 0);
            const warnings = Number(value.warnings || 0);
            if (value.clean) {
              snackbar.success(
                "Integridade verificada: nenhum problema encontrado.",
                { key: "integrity.check" },
              );
            } else if (errors > 0) {
              snackbar.error(
                `Integridade verificada: ${errors} erro(s) e ${warnings} aviso(s).`,
                { key: "integrity.check" },
              );
            } else {
              snackbar.warning(
                `Integridade verificada: ${errors} erro(s) e ${warnings} aviso(s).`,
                { key: "integrity.check" },
              );
            }
          }
        }
      } catch (cause) {
        if (!snackbar.isSessionCurrent(token)) return;
        if (announce) {
          snackbar.error(errorMessage(cause), { key: "integrity.check" });
        } else {
          setError(errorMessage(cause));
        }
      } finally {
        setLoading(false);
      }
    },
    [call, snackbar],
  );

  useEffect(() => {
    if (!canManage) return;
    void run(false);
  }, [canManage, run, call]);

  if (!canManage) return null;

  const checks: CheckItem[] = Array.isArray(result?.checks)
    ? result.checks
    : [];
  const issues: any[] = Array.isArray(result?.issues) ? result.issues : [];
  const errors = Number(result?.errors || 0);
  const warnings = Number(result?.warnings || 0);
  const clean = Boolean(result?.clean);
  const summaryTone = clean ? "ok" : errors > 0 ? "error" : "warning";

  return (
    <section className="card settings-card integrity-card">
      <div className="panel-head">
        <div>
          <h2>Integridade dos dados</h2>
          <p className="subtitle">
            Confere o livro-razão, os vínculos entre registros, transferências,
            faturas, possíveis duplicatas e cotações. A verificação é somente
            leitura e não altera seus dados.
          </p>
        </div>
      </div>
      <div className="settings-actions">
        <button
          type="button"
          className="button secondary"
          disabled={loading}
          onClick={() => void run(true)}
        >
          <RefreshCw size={16} aria-hidden="true" />{" "}
          {loading ? "Verificando..." : "Verificar novamente"}
        </button>
        {result?.generatedAt && (
          <span className="cell-sub">
            Última verificação: {String(result.generatedAt).slice(0, 19).replace("T", " ")}
          </span>
        )}
      </div>

      {error && (
        <Alert
          variant="error"
          message={error}
          action={{
            label: "Verificar novamente",
            onClick: () => void run(true),
          }}
          onDismiss={() => setError("")}
          dismissLabel="Fechar erro"
        />
      )}

      {result && (
        <>
          <div
            className={`integrity-summary integrity-summary--${summaryTone}`}
            role="status"
          >
            <StatusIcon status={summaryTone} />
            <div>
              <strong>
                {clean
                  ? "Nenhum problema encontrado"
                  : errors > 0
                    ? `${errors} erro(s) e ${warnings} aviso(s)`
                    : `${warnings} aviso(s) para conferir`}
              </strong>
              <span>
                {clean
                  ? "Livro-razão, referências, faturas, transferências e cotações estão coerentes."
                  : errors > 0
                    ? "Corrija os erros indicados; avisos não impedem o uso, mas merecem conferência."
                    : "Nenhum erro estrutural; os avisos indicam pontos que podem precisar de atenção."}
              </span>
            </div>
          </div>

          <ul className="integrity-checks">
            {checks.map((check) => (
              <li
                key={check.id}
                className={`integrity-check integrity-check--${check.status}`}
              >
                <StatusIcon status={check.status} />
                <div className="integrity-check-copy">
                  <div className="integrity-check-head">
                    <strong>{check.title}</strong>
                    <span className="integrity-badge">
                      {STATUS_LABEL[check.status] || check.status}
                      {check.count > 0 ? ` · ${check.count}` : ""}
                    </span>
                  </div>
                  <span>{check.detail}</span>
                </div>
              </li>
            ))}
          </ul>

          {issues.length > 0 && (
            <details className="integrity-issues">
              <summary>
                Ver detalhes dos problemas ({Number(result.issueCount || issues.length)})
              </summary>
              <ul>
                {issues.map((issue) => (
                  <li key={issue.id} className={`severity-${issue.severity}`}>
                    <strong>{issue.title}</strong>
                    <span>{issue.description}</span>
                    {issue.severity === "warning" && (
                      <small>Aviso: confirme antes de alterar qualquer registro.</small>
                    )}
                  </li>
                ))}
              </ul>
              {result.truncated && (
                <p className="cell-sub">
                  A lista mostra apenas os primeiros itens; há mais problemas
                  além dos exibidos.
                </p>
              )}
            </details>
          )}
        </>
      )}

      {!result && !error && !loading && (
        <p className="subtitle">
          <ShieldCheck size={15} aria-hidden="true" /> A verificação ainda não
          foi executada.
        </p>
      )}
    </section>
  );
}
