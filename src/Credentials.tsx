import { useState } from "react";
import { KeyRound } from "lucide-react";
import { call } from "./api";
import { Alert, useSnackbar } from "./components/Snackbar";
import { useConfirm } from "./ui";

export default function Credentials() {
  const snackbar = useSnackbar();
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [code, setCode] = useState("");
  const [passwordError, setPasswordError] = useState("");
  const [guidance, setGuidance] = useState("");
  const [busy, setBusy] = useState(false);
  const { confirm, confirmDialog } = useConfirm();

  async function change(reset: boolean) {
    if (!current || busy) return;
    if (reset && next.length < 10) {
      setPasswordError("A nova senha precisa ter pelo menos 10 caracteres.");
      return;
    }
    const token = snackbar.getSessionToken();
    const ok = await confirm({
      title: reset ? "Alterar senha?" : "Gerar nova chave de recuperação?",
      message: reset
        ? "A alteração invalida a chave de recuperação atual. Os backups anteriores mantêm a senha antiga. Continuar?"
        : "Esta ação substitui a chave de recuperação anterior. Guarde a nova chave fora do computador. Continuar?",
      confirmLabel: reset ? "Alterar senha" : "Gerar chave",
    });
    if (!ok) return;
    setBusy(true);
    setPasswordError("");
    setGuidance("");
    setCode("");
    const key = reset
      ? "credentials.password.change"
      : "credentials.recovery.generate";
    try {
      const result = await call("credentials", {
        current,
        next: reset ? next : null,
      });
      setCode(result);
      setCurrent("");
      setNext("");
      setGuidance(
        reset
          ? "Guarde a nova chave de recuperação mostrada abaixo em local seguro, fora deste computador, e faça outro backup. A anterior foi invalidada; os backups anteriores mantêm a senha antiga."
          : "Guarde a chave mostrada abaixo em local seguro, separadamente deste computador. Ela permite abrir o espaço e os backups feitos a partir de agora. Faça um novo backup.",
      );
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.success(
        reset ? "Senha alterada." : "Chave de recuperação gerada.",
        { key },
      );
    } catch (e) {
      if (!snackbar.isSessionCurrent(token)) return;
      const text = String(e);
      // Nunca ecoar senha/chave na notificação global.
      const sensitive = text.includes(current) || (next && text.includes(next));
      snackbar.error(
        sensitive
          ? "Não foi possível concluir a operação. Tente novamente."
          : text,
        { key },
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="card settings-card">
      <div className="panel-head">
        <div>
          <h2>Senha e recuperação</h2>
          <p className="subtitle">
            Use a chave no lugar da senha para desbloquear e definir uma nova
            senha. Sem uma das duas, não há como recuperar o acesso.
          </p>
        </div>
        <span className="metric-icon">
          <KeyRound size={16} aria-hidden="true" />
        </span>
      </div>

      <div className="security-block">
        <label className="field">
          <span>Senha atual ou chave de recuperação</span>
          <input
            autoComplete="off"
            type="password"
            value={current}
            onChange={(e) => setCurrent(e.target.value)}
            placeholder="Digite sua senha ou chave"
          />
        </label>
        <label className="field">
          <span>Nova senha para alteração</span>
          <input
            autoComplete="new-password"
            type="password"
            minLength={10}
            value={next}
            onChange={(e) => {
              setNext(e.target.value);
              if (passwordError) setPasswordError("");
            }}
            placeholder="Mínimo de 10 caracteres"
          />
          <p className="field-hint">
            Necessária apenas para alterar a senha. Deixe em branco para gerar
            uma chave de recuperação.
          </p>
        </label>
        {passwordError && (
          <Alert variant="error" message={passwordError} />
        )}

        <div className="security-actions">
          <button
            type="button"
            className="button"
            disabled={!current || !next || busy}
            onClick={() => change(true)}
          >
            {busy ? "Processando..." : "Alterar senha"}
          </button>
          <button
            type="button"
            className="button secondary"
            disabled={!current || busy}
            onClick={() => change(false)}
          >
            Gerar chave de recuperação
          </button>
        </div>

        {guidance && <Alert variant="warning" message={guidance} />}

        {code && (
          <div className="recovery-key">
            <label>
              <span>Chave de recuperação</span>
              <input
                readOnly
                value={code}
                onFocus={(e) => e.target.select()}
              />
            </label>
            <p className="field-hint">
              Copie e guarde esta chave em local seguro, fora deste computador.
              Ela não será exibida novamente.
            </p>
            <div className="actions">
              <button
                type="button"
                className="button secondary small"
                onClick={() => {
                  setCode("");
                  setGuidance("");
                }}
              >
                Já guardei a chave
              </button>
            </div>
          </div>
        )}
      </div>
      {confirmDialog}
    </section>
  );
}
