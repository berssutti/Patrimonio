// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { BackupSettings } from "./Backup";
import { SnackbarProvider } from "../components/Snackbar";

afterEach(() => cleanup());

const STATUS = {
  configured: true,
  enabled: true,
  folder: "/mnt/backups",
  frequency: "daily",
  retention: 7,
  lastSuccessAt: "2026-12-20T10:00:00Z",
  lastAttemptAt: "2026-12-20T10:00:00Z",
  lastError: null,
  lastFiles: ["Patrimonio_familia_abc_auto_20261220-100000000.patrimonio"],
  lastKind: "auto",
  history: [],
  neverBackedUp: false,
  stale: false,
  staleDays: 7,
  due: false,
  nextDueAt: "2026-12-21T10:00:00Z",
  configError: null,
  spaces: 1,
};

function setup(overrides: {
  status?: any;
  backup?: any;
  runDue?: any;
  pickFolder?: any;
  configure?: (args: any) => any;
  inspect?: any;
  runNow?: any;
} = {}) {
  const calls: Array<{ command: string; args?: any }> = [];
  const call = vi.fn(async (command: string, args?: any) => {
    calls.push({ command, args });
    if (command === "backup_status") return overrides.status ?? STATUS;
    if (command === "backup_run_due")
      return (
        overrides.runDue ?? {
          ...(overrides.status ?? STATUS),
          ran: false,
          ok: true,
        }
      );
    if (command === "backup") return overrides.backup ?? true;
    if (command === "backup_pick_folder")
      return overrides.pickFolder ?? "/mnt/novo";
    if (command === "backup_configure")
      return overrides.configure ? overrides.configure(args) : {
        ...STATUS,
        enabled: args.settings.enabled,
        folder: args.settings.folder,
        frequency: args.settings.frequency,
        retention: args.settings.retention,
      };
    if (command === "backup_run_now")
      return overrides.runNow ?? { ...STATUS, ran: true, ok: true };
    if (command === "backup_inspect")
      return overrides.inspect ?? {
        cancelled: false,
        fileName: "familia.patrimonio",
        spaceName: "Família Silva",
        users: 2,
        summary: { netWorth: 1234500 },
        counts: { accounts: 3, transactions: 42, investments: 2, cards: 1, goals: 1, budgets: 2 },
      };
    throw new Error(`comando inesperado: ${command}`);
  });
  const onRestore = vi.fn();
  render(
    <SnackbarProvider>
      <BackupSettings call={call} canManage onRestore={onRestore} />
    </SnackbarProvider>,
  );
  return { call, calls, onRestore };
}

describe("BackupSettings (0.12.0)", () => {
  it("mostra o indicador de último backup, pasta e próxima execução", async () => {
    const { calls } = setup();
    expect(await screen.findByText(/Último backup:/)).toBeTruthy();
    expect(screen.getByText(/\/mnt\/backups/)).toBeTruthy();
    expect(screen.getByText(/próxima execução/)).toBeTruthy();
    expect(calls.some((c) => c.command === "backup_run_due")).toBe(true);
    expect(screen.getByRole("button", { name: /Executar agora/ })).toBeTruthy();
  });

  it("só abre a conferência de backup ao acionar o botão, sem cobrir Configurações", async () => {
    setup();
    await screen.findByText(/Último backup:/);
    // Sem clique, não pode existir backdrop de modal cobrindo a página.
    expect(screen.queryByRole("dialog", { name: "Conferir backup" })).toBeNull();
    expect(document.querySelector(".modal-bg")).toBeNull();

    await userEvent.click(
      screen.getByRole("button", { name: /Conferir backup/ }),
    );
    expect(
      screen.getByRole("dialog", { name: "Conferir backup" }),
    ).toBeTruthy();

    fireEvent.keyDown(document, { key: "Escape" });
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Conferir backup" })).toBeNull(),
    );
  });

  it("cancelar o backup manual NÃO anuncia sucesso", async () => {
    setup({ backup: false });
    await screen.findByText(/Último backup:/);
    await userEvent.click(screen.getByRole("button", { name: /Fazer backup/ }));
    expect(
      await screen.findByText("Backup cancelado. Nenhum arquivo foi criado."),
    ).toBeTruthy();
    expect(screen.queryByText("Backup criado com sucesso.")).toBeNull();
  });

  it("backup manual concluído anuncia sucesso e atualiza o status", async () => {
    const { calls } = setup({ backup: true });
    await screen.findByText(/Último backup:/);
    await userEvent.click(screen.getByRole("button", { name: /Fazer backup/ }));
    expect(await screen.findByText("Backup criado com sucesso.")).toBeTruthy();
    expect(
      calls.filter((c) => c.command === "backup_status").length,
    ).toBeGreaterThanOrEqual(2);
  });

  it("configura pasta, frequência, retenção e ativação", async () => {
    const { calls } = setup();
    await screen.findByText(/Último backup:/);
    await userEvent.click(screen.getByRole("button", { name: /Escolher pasta/ }));
    await waitFor(() =>
      expect((screen.getByLabelText("Pasta de backup") as HTMLInputElement).value).toBe("/mnt/novo"),
    );
    await userEvent.selectOptions(screen.getByLabelText("Frequência"), "weekly");
    const retention = screen.getByLabelText("Cópias mantidas por espaço");
    await userEvent.clear(retention);
    await userEvent.type(retention, "3");
    await userEvent.click(screen.getByLabelText("Ativar backup automático"));
    await userEvent.click(
      screen.getByRole("button", { name: /Salvar configuração/ }),
    );
    await waitFor(() =>
      expect(calls.some((c) => c.command === "backup_configure")).toBe(true),
    );
    const configure = calls.find((c) => c.command === "backup_configure")!;
    expect(configure.args.settings).toEqual({
      enabled: false,
      folder: "/mnt/novo",
      frequency: "weekly",
      retention: 3,
    });
    expect(await screen.findByText("Configuração de backup salva.")).toBeTruthy();
  });

  it("exibe erro de validação do backend ao salvar configuração inválida", async () => {
    const { calls } = setup({
      configure: () => {
        throw new Error("Escolha uma pasta de backup fora da pasta de dados do cofre.");
      },
    });
    await screen.findByText(/Último backup:/);
    await userEvent.click(
      screen.getByRole("button", { name: /Salvar configuração/ }),
    );
    expect(
      await screen.findByText(
        "Escolha uma pasta de backup fora da pasta de dados do cofre.",
      ),
    ).toBeTruthy();
    expect(calls.some((c) => c.command === "backup_configure")).toBe(true);
  });

  it("executa o backup automático vencido ao abrir e avisa", async () => {
    const status = { ...STATUS, due: true };
    setup({
      status,
      runDue: { ...status, ran: true, ok: true, due: false, lastSuccessAt: "2026-12-22T12:00:00Z" },
    });
    await waitFor(() => {
      const text = screen.getByLabelText("Situação do backup").textContent || "";
      expect(text).toContain("22/12/2026");
      expect(text).not.toContain("20/12/2026");
    });
    expect(await screen.findByText("Backup automático criado.")).toBeTruthy();
  });

  it("mostra erro da última tentativa e alerta de backup atrasado", async () => {
    setup({
      status: {
        ...STATUS,
        lastError: "Sem espaço em disco.",
        stale: true,
        lastSuccessAt: "2026-12-01T10:00:00Z",
      },
    });
    expect(await screen.findByText(/Última tentativa falhou: Sem espaço em disco\./)).toBeTruthy();
  });

  it("confere um backup com a senha e mostra o resumo sem restaurar", async () => {
    const { calls, onRestore } = setup();
    await screen.findByText(/Último backup:/);
    await userEvent.click(screen.getByRole("button", { name: /Conferir backup/ }));
    await userEvent.type(screen.getByLabelText("Senha do backup"), "senha-do-arquivo");
    await userEvent.click(
      screen.getByRole("button", { name: /Escolher arquivo e conferir/ }),
    );
    expect(await screen.findByText("Backup íntegro e legível.")).toBeTruthy();
    expect(screen.getByText("Família Silva")).toBeTruthy();
    expect(screen.getByText("42")).toBeTruthy();
    expect(screen.getByText(/R\$\s*12\.345,00/)).toBeTruthy();
    const inspect = calls.find((c) => c.command === "backup_inspect")!;
    expect(inspect.args).toEqual({ password: "senha-do-arquivo" });
    expect(onRestore).not.toHaveBeenCalled();
  });

  it("inspeção cancelada avisa como informação, sem sucesso", async () => {
    setup({ inspect: { cancelled: true } });
    await screen.findByText(/Último backup:/);
    await userEvent.click(screen.getByRole("button", { name: /Conferir backup/ }));
    await userEvent.type(screen.getByLabelText("Senha do backup"), "senha-do-arquivo");
    await userEvent.click(
      screen.getByRole("button", { name: /Escolher arquivo e conferir/ }),
    );
    expect(await screen.findByText("Inspeção de backup cancelada.")).toBeTruthy();
    expect(screen.queryByText("Backup íntegro e legível.")).toBeNull();
  });

  it("botão restaurar apenas delega ao fluxo de restauração existente", async () => {
    const { onRestore } = setup();
    await screen.findByText(/Último backup:/);
    await userEvent.click(screen.getByRole("button", { name: /Restaurar backup/ }));
    expect(onRestore).toHaveBeenCalledTimes(1);
  });

  it("não renderiza controles para perfil sem gerenciamento", () => {
    const call = vi.fn();
    render(
      <SnackbarProvider>
        <BackupSettings call={call} canManage={false} onRestore={() => {}} />
      </SnackbarProvider>,
    );
    expect(screen.queryByRole("button", { name: /Fazer backup/ })).toBeNull();
    expect(call).not.toHaveBeenCalled();
  });
});
