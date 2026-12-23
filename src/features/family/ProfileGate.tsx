import "./family.css";
import React, { useState } from "react";
import { LockKeyhole, LogIn, ShieldCheck } from "lucide-react";
import { cx } from "../../ui";
import { Alert } from "../../components/Snackbar";

export type ProfileGateProfile = {
  id: string;
  name: string;
  role: string;
  hasPin: boolean;
  active: boolean;
  memberId?: string;
};

export type ProfileGateProps = {
  profiles: Array<ProfileGateProfile>;
  familyName?: string;
  busy?: boolean;
  error?: string;
  onSelect: (userId: string, pin?: string) => void | Promise<void>;
  onLock: () => void;
};

export function profileRoleLabel(role: string): string {
  if (role === "owner") return "Proprietário";
  if (role === "adult") return "Adulto";
  if (role === "dependent") return "Dependente";
  return role || "Perfil";
}

function initials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  if (!parts.length) return "?";
  return parts
    .slice(0, 2)
    .map((part) => part[0]?.toUpperCase() || "")
    .join("");
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function ProfileGate({
  profiles,
  familyName,
  busy = false,
  error,
  onSelect,
  onLock,
}: ProfileGateProps) {
  const activeProfiles = profiles.filter((profile) => profile.active);
  const [selectedId, setSelectedId] = useState<string>("");
  const [pin, setPin] = useState("");
  const [localError, setLocalError] = useState("");

  const selected = activeProfiles.find(
    (profile) => String(profile.id) === selectedId,
  );
  const shownError = error || localError;

  async function submit(userId: string, pinValue?: string) {
    setLocalError("");
    try {
      await onSelect(userId, pinValue);
    } catch (caught) {
      setLocalError(errorMessage(caught));
    }
  }

  function choose(profile: ProfileGateProfile) {
    if (busy) return;
    setSelectedId(String(profile.id));
    setPin("");
    setLocalError("");
    if (!profile.hasPin) {
      void submit(String(profile.id), undefined);
    }
  }

  async function enter(event: React.FormEvent) {
    event.preventDefault();
    if (busy || !selected) return;
    if (selected.hasPin && !pin.trim()) {
      setLocalError("Informe o PIN do perfil para entrar.");
      return;
    }
    await submit(String(selected.id), selected.hasPin ? pin : undefined);
  }

  return (
    <div className="profile-gate">
      <main className="profile-gate-card" aria-labelledby="profile-gate-title">
        <div className="profile-gate-brand" aria-hidden="true">
          <span className="profile-gate-brand-mark">P</span>
          <span>Patrimônio</span>
        </div>
        {familyName && <p className="profile-gate-family">{familyName}</p>}
        <h1 id="profile-gate-title" className="profile-gate-title">
          Selecione um perfil
        </h1>
        <p className="subtitle profile-gate-subtitle">
          Escolha quem está usando o espaço. Perfis com PIN pedem o código
          antes de entrar.
        </p>

        {shownError && (
          <Alert
            variant="error"
            message={shownError}
            className="profile-gate-error"
          />
        )}

        {activeProfiles.length ? (
          <div
            className="profile-gate-list"
            role="group"
            aria-label="Perfis disponíveis"
          >
            {activeProfiles.map((profile) => {
              const isSelected = String(profile.id) === selectedId;
              return (
                <button
                  key={String(profile.id)}
                  type="button"
                  className={cx(
                    "profile-gate-profile",
                    isSelected && "is-selected",
                  )}
                  aria-pressed={isSelected}
                  aria-label={
                    profile.hasPin
                      ? `Selecionar perfil ${profile.name}`
                      : `Entrar como ${profile.name}`
                  }
                  disabled={busy}
                  onClick={() => choose(profile)}
                >
                  <span className="profile-gate-avatar" aria-hidden="true">
                    {initials(profile.name)}
                  </span>
                  <span className="profile-gate-profile-text">
                    <span className="profile-gate-profile-name">
                      {profile.name}
                    </span>
                    <span className="profile-gate-profile-meta">
                      {profileRoleLabel(profile.role)}
                      {" · "}
                      {profile.hasPin ? (
                        <>
                          <ShieldCheck size={13} aria-hidden="true" /> PIN
                          ativo
                        </>
                      ) : (
                        "Sem PIN · toque para entrar"
                      )}
                    </span>
                  </span>
                </button>
              );
            })}
          </div>
        ) : (
          <p className="muted profile-gate-empty">
            Nenhum perfil ativo disponível. Abra o espaço novamente ou crie o
            primeiro perfil para continuar.
          </p>
        )}

        {selected?.hasPin && (
          <form className="profile-gate-pin-form" onSubmit={enter}>
            <label className="field" htmlFor="profile-gate-pin">
              <span>PIN do perfil</span>
            </label>
            <input
              id="profile-gate-pin"
              type="password"
              inputMode="numeric"
              autoComplete="off"
              disabled={busy}
              value={pin}
              onChange={(event) =>
                setPin(event.target.value.replace(/\D/g, ""))
              }
              placeholder="Digite o PIN"
            />
            <button type="submit" className="button" disabled={busy}>
              <LogIn size={16} aria-hidden="true" />
              <span>Entrar</span>
            </button>
          </form>
        )}

        <div className="profile-gate-actions">
          <button
            type="button"
            className="button secondary"
            onClick={onLock}
            disabled={busy}
          >
            <LockKeyhole size={16} aria-hidden="true" />
            <span>Bloquear espaço</span>
          </button>
        </div>
      </main>
    </div>
  );
}
