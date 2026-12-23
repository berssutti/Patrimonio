import { useId, useState } from "react";
import { Modal, formatDate } from "../../ui";
import { Alert, useSnackbar } from "../../components/Snackbar";
import type { SpaceEntry, SpacesPayload } from "../../contract";
import "./spaces.css";

/**
 * Múltiplos espaços financeiros (Fase 7B): seletor da tela de bloqueio e
 * gerenciador (criar/abrir/renomear/excluir/exportar/importar) do cabeçalho.
 * Toda a regra sensível fica no backend (`space_*`); aqui só há formulário,
 * validações locais espelhadas e mensagens claras.
 */
export interface SpaceManagerActions {
  onCreate: (name: string, password: string) => Promise<void>;
  onSelect: (id: string) => Promise<void>;
  onRename: (id: string, name: string) => Promise<void>;
  onDelete: (id: string, password: string, confirmation: string) => Promise<void>;
  onExport: (id: string) => Promise<boolean | void>;
  onImport: (name: string, password: string) => Promise<boolean | void>;
}

/** Aceita o payload de `spaces_list`/`status` sem quebrar com mocks antigos. */
export function parseSpacesPayload(payload: unknown): SpacesPayload {
  const record = (payload ?? {}) as Record<string, unknown>;
  const raw = Array.isArray(record.spaces) ? record.spaces : [];
  const spaces = raw
    .filter(
      (entry): entry is SpaceEntry =>
        !!entry &&
        typeof entry === "object" &&
        typeof (entry as SpaceEntry).id === "string" &&
        typeof (entry as SpaceEntry).name === "string",
    )
    .map((entry) => ({
      id: entry.id,
      name: entry.name,
      createdAt: entry.createdAt,
      updatedAt: entry.updatedAt,
    }));
  const activeId =
    typeof record.activeId === "string"
      ? record.activeId
      : typeof record.activeSpaceId === "string"
        ? record.activeSpaceId
        : (spaces[0]?.id ?? null);
  return { spaces, activeId };
}

export function SpaceSelector({
  spaces,
  value,
  onChange,
  disabled,
}: {
  spaces: SpaceEntry[];
  value: string;
  onChange: (id: string) => void;
  disabled?: boolean;
}) {
  const selectId = useId();
  if (spaces.length === 0) return null;
  return (
    <div className="field">
      <label className="field-label" htmlFor={selectId}>
        Espaço financeiro
      </label>
      <select
        id={selectId}
        value={value}
        disabled={disabled}
        onChange={(event) => onChange(event.target.value)}
      >
        {spaces.map((space) => (
          <option key={space.id} value={space.id}>
            {space.name}
          </option>
        ))}
      </select>
      <p className="field-hint">
        Cada espaço tem seus próprios dados, perfis e configurações.
      </p>
    </div>
  );
}

type BusyAction = "create" | "import" | "select" | "rename" | "delete" | "export" | null;

export function SpaceManagerDialog({
  spaces,
  activeId,
  actions,
  onClose,
}: {
  spaces: SpaceEntry[];
  activeId: string | null;
  actions: SpaceManagerActions;
  onClose: () => void;
}) {
  const snackbar = useSnackbar();
  const uid = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const [busy, setBusy] = useState<BusyAction>(null);
  const [error, setError] = useState("");
  const [createName, setCreateName] = useState("");
  const [createPassword, setCreatePassword] = useState("");
  const [importName, setImportName] = useState("");
  const [importPassword, setImportPassword] = useState("");
  const [renameId, setRenameId] = useState<string | null>(null);
  const [renameName, setRenameName] = useState("");
  const [deleteId, setDeleteId] = useState<string | null>(null);
  const [deletePassword, setDeletePassword] = useState("");
  const [deleteConfirmation, setDeleteConfirmation] = useState("");

  async function run(
    action: BusyAction,
    task: () => Promise<void | "cancelled">,
    success: string,
    cancelledMessage?: string,
  ) {
    setBusy(action);
    setError("");
    const key = `spaces.${action}`;
    const token = snackbar.getSessionToken();
    try {
      const outcome = await task();
      if (!snackbar.isSessionCurrent(token)) return;
      if (outcome === "cancelled") {
        snackbar.info(cancelledMessage || "Operação cancelada.", { key });
      } else {
        snackbar.success(success, { key });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(
          caught instanceof Error ? caught.message : String(caught),
          { key },
        );
      }
    } finally {
      setBusy(null);
    }
  }

  const deleteSpace = spaces.find((space) => space.id === deleteId);
  const deleteReady = Boolean(
    deleteSpace &&
      deletePassword &&
      deleteConfirmation.trim() === deleteSpace.name,
  );

  return (
    <Modal title="Espaços financeiros" onClose={onClose} size="lg">
      <p className="subtitle">
        Um espaço aberto por vez: ao abrir ou criar outro, o atual é bloqueado
        e a sessão (perfil, IA e Open Finance) é encerrada. Cada espaço tem
        banco, senha mestra, perfis e configurações próprios.
      </p>
      {error && (
        <Alert
          variant="error"
          message={error}
          onDismiss={() => setError("")}
          dismissLabel="Fechar erro"
        />
      )}

      <ul className="space-manager-list">
        {spaces.map((space) => {
          const isActive = space.id === activeId;
          return (
            <li key={space.id} className="space-manager-item">
              <div className="space-manager-item-head">
                <strong>{space.name}</strong>
                {isActive && <span className="badge badge--info">Atual</span>}
                <span className="space-manager-meta">
                  Criado em {formatDate(space.createdAt)}
                </span>
              </div>
              <div className="space-manager-actions">
                {!isActive && (
                  <button
                    type="button"
                    className="button secondary small"
                    disabled={busy !== null}
                    aria-label={`Abrir espaço ${space.name}`}
                    onClick={() =>
                      void run(
                        "select",
                        () => actions.onSelect(space.id),
                        "Espaço selecionado. Desbloqueie com a senha dele.",
                      )
                    }
                  >
                    Abrir
                  </button>
                )}
                <button
                  type="button"
                  className="button secondary small"
                  disabled={busy !== null}
                  aria-label={`Renomear espaço ${space.name}`}
                  onClick={() => {
                    setError("");
                    setDeleteId(null);
                    setRenameId(space.id);
                    setRenameName(space.name);
                  }}
                >
                  Renomear
                </button>
                <button
                  type="button"
                  className="button secondary small"
                  disabled={busy !== null}
                  aria-label={`Exportar backup do espaço ${space.name}`}
                  onClick={() =>
                    void run(
                      "export",
                      async () => {
                        const exported = await actions.onExport(space.id);
                        if (exported === false) return "cancelled";
                      },
                      "Backup do espaço exportado. Guarde o arquivo em local seguro.",
                      "Exportação cancelada.",
                    )
                  }
                >
                  Exportar backup
                </button>
                <button
                  type="button"
                  className="button small button--danger"
                  disabled={busy !== null}
                  aria-label={`Excluir espaço ${space.name}`}
                  onClick={() => {
                    setError("");
                    setRenameId(null);
                    setDeleteId(space.id);
                    setDeletePassword("");
                    setDeleteConfirmation("");
                  }}
                >
                  Excluir
                </button>
              </div>

              {renameId === space.id && (
                <form
                  className="space-manager-form"
                  onSubmit={(event) => {
                    event.preventDefault();
                    if (!renameName.trim()) {
                      setError("Informe um nome de 1 a 80 caracteres para o espaço.");
                      return;
                    }
                    void run(
                      "rename",
                      async () => {
                        await actions.onRename(space.id, renameName.trim());
                        setRenameId(null);
                        setRenameName("");
                      },
                      "Espaço renomeado.",
                    );
                  }}
                >
                  <label className="field" htmlFor={`${uid}-rename-${space.id}`}>
                    <span>Novo nome do espaço</span>
                    <input
                      id={`${uid}-rename-${space.id}`}
                      value={renameName}
                      maxLength={80}
                      onChange={(event) => setRenameName(event.target.value)}
                    />
                  </label>
                  <div className="space-manager-actions">
                    <button type="submit" className="button small" disabled={busy !== null}>
                      Salvar nome
                    </button>
                    <button
                      type="button"
                      className="button secondary small"
                      onClick={() => setRenameId(null)}
                    >
                      Cancelar
                    </button>
                  </div>
                </form>
              )}

              {deleteId === space.id && (
                <form
                  className="space-manager-form"
                  onSubmit={(event) => {
                    event.preventDefault();
                    if (!deleteReady) return;
                    void run(
                      "delete",
                      async () => {
                        await actions.onDelete(
                          space.id,
                          deletePassword,
                          deleteConfirmation.trim(),
                        );
                        setDeleteId(null);
                        setDeletePassword("");
                        setDeleteConfirmation("");
                      },
                      "Espaço excluído definitivamente.",
                    );
                  }}
                >
                  <Alert
                    variant="error"
                    message="Excluir é irreversível: todos os dados deste espaço serão apagados. Faça um backup antes — use “Exportar backup” acima — porque depois não há como recuperar."
                  />
                  <label className="field" htmlFor={`${uid}-delete-confirm-${space.id}`}>
                    <span>Digite o nome do espaço para confirmar</span>
                    <input
                      id={`${uid}-delete-confirm-${space.id}`}
                      value={deleteConfirmation}
                      placeholder={space.name}
                      autoComplete="off"
                      onChange={(event) => setDeleteConfirmation(event.target.value)}
                    />
                  </label>
                  <p className="field-hint">
                    É preciso digitar exatamente: {space.name}
                  </p>
                  <label className="field" htmlFor={`${uid}-delete-password-${space.id}`}>
                    <span>Senha mestra do espaço</span>
                    <input
                      id={`${uid}-delete-password-${space.id}`}
                      type="password"
                      value={deletePassword}
                      autoComplete="current-password"
                      onChange={(event) => setDeletePassword(event.target.value)}
                    />
                  </label>
                  <div className="space-manager-actions">
                    <button
                      type="submit"
                      className="button small button--danger"
                      disabled={!deleteReady || busy !== null}
                    >
                      Excluir espaço definitivamente
                    </button>
                    <button
                      type="button"
                      className="button secondary small"
                      onClick={() => setDeleteId(null)}
                    >
                      Cancelar
                    </button>
                  </div>
                </form>
              )}
            </li>
          );
        })}
      </ul>
      {spaces.length === 0 && (
        <p className="subtitle">Nenhum espaço criado ainda. Crie o primeiro abaixo.</p>
      )}

      <section className="space-manager-section" aria-labelledby={`${uid}-create-title`}>
        <h3 id={`${uid}-create-title`}>Criar novo espaço</h3>
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (!createName.trim()) {
              setError("Informe um nome de 1 a 80 caracteres para o espaço.");
              return;
            }
            if (createPassword.length < 10) {
              setError("A senha mestra precisa ter pelo menos 10 caracteres.");
              return;
            }
            void run(
              "create",
              async () => {
                await actions.onCreate(createName.trim(), createPassword);
                setCreateName("");
                setCreatePassword("");
              },
              "Novo espaço criado e aberto.",
            );
          }}
        >
          <label className="field" htmlFor={`${uid}-create-name`}>
            <span>Nome do novo espaço</span>
            <input
              id={`${uid}-create-name`}
              value={createName}
              maxLength={80}
              placeholder="Ex.: Família Silva"
              onChange={(event) => setCreateName(event.target.value)}
            />
          </label>
          <label className="field" htmlFor={`${uid}-create-password`}>
            <span>Senha mestra do novo espaço</span>
            <input
              id={`${uid}-create-password`}
              type="password"
              value={createPassword}
              autoComplete="new-password"
              placeholder="Mínimo de 10 caracteres"
              onChange={(event) => setCreatePassword(event.target.value)}
            />
          </label>
          <p className="field-hint">
            Independente da senha dos outros espaços. Guarde-a junto de uma
            chave de recuperação (Configurações).
          </p>
          <button type="submit" className="button" disabled={busy !== null}>
            Criar espaço
          </button>
        </form>
      </section>

      <section className="space-manager-section" aria-labelledby={`${uid}-import-title`}>
        <h3 id={`${uid}-import-title`}>Importar backup como novo espaço</h3>
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (!importName.trim()) {
              setError("Informe um nome para o espaço importado.");
              return;
            }
            if (!importPassword) {
              setError("Informe a senha do backup.");
              return;
            }
            void run(
              "import",
              async () => {
                const imported = await actions.onImport(
                  importName.trim(),
                  importPassword,
                );
                if (imported === false) return "cancelled";
                setImportName("");
                setImportPassword("");
              },
              "Backup importado como novo espaço. Desbloqueie-o com a senha do backup.",
              "Importação cancelada.",
            );
          }}
        >
          <label className="field" htmlFor={`${uid}-import-name`}>
            <span>Nome do espaço importado</span>
            <input
              id={`${uid}-import-name`}
              value={importName}
              maxLength={80}
              placeholder="Ex.: Família Silva (importada)"
              onChange={(event) => setImportName(event.target.value)}
            />
          </label>
          <label className="field" htmlFor={`${uid}-import-password`}>
            <span>Senha do backup</span>
            <input
              id={`${uid}-import-password`}
              type="password"
              value={importPassword}
              autoComplete="current-password"
              onChange={(event) => setImportPassword(event.target.value)}
            />
          </label>
          <p className="field-hint">
            A importação cria um espaço novo; nenhum espaço existente é
            sobrescrito.
          </p>
          <button type="submit" className="button secondary" disabled={busy !== null}>
            Importar backup
          </button>
        </form>
      </section>
    </Modal>
  );
}
