// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import DeviceSyncPage from "./DeviceSync";
import { SnackbarProvider } from "../../components/Snackbar";

afterEach(() => {
  cleanup();
  localStorage.clear();
});

function makeOverview(overrides: Record<string, any> = {}) {
  return {
    configured: true,
    deviceId: "123e4567-e89b-12d3-a456-426614174000",
    deviceName: "Notebook",
    folderPath: "/tmp/sync",
    lastSyncAt: null,
    peers: [
      {
        fileName: "patrimonio-peer.patrimonio-sync",
        deviceId: "peer-1",
        deviceName: "PC da Sala",
        exportedAt: "2026-12-21T10:00:00.000Z",
      },
    ],
    runs: [
      {
        id: "run-1",
        startedAt: "2026-12-21T10:01:00.000Z",
        finishedAt: "2026-12-21T10:01:05.000Z",
        status: "success",
        direction: "folder",
        peers: 1,
        added: 2,
        updated: 1,
        deleted: 0,
        conflicts: 1,
        errorMessage: null,
      },
      {
        id: "run-2",
        startedAt: "2026-12-20T09:00:00.000Z",
        finishedAt: "2026-12-20T09:00:03.000Z",
        status: "error",
        direction: "export",
        peers: 0,
        added: 0,
        updated: 0,
        deleted: 0,
        conflicts: 0,
        errorMessage: "Disco cheio",
      },
    ],
    lastReport: null,
    ...overrides,
  };
}

function createCall(
  overviewOrFn: any,
  overrides: Record<string, (args: any) => any> = {},
) {
  return vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd in overrides) return overrides[cmd](args);
    if (cmd === "device_sync_overview") {
      return typeof overviewOrFn === "function"
        ? overviewOrFn()
        : overviewOrFn;
    }
    return null;
  });
}

function renderPage(call: any) {
  render(
    <SnackbarProvider>
      <DeviceSyncPage call={call as any} />
    </SnackbarProvider>,
  );
  return {};
}

function callsFor(call: any, cmd: string) {
  return call.mock.calls.filter(([name]: any[]) => name === cmd);
}

async function typePassword(value: string) {
  const input = await screen.findByLabelText("Senha de sincronização");
  fireEvent.change(input, { target: { value } });
  return input as HTMLInputElement;
}

describe("DeviceSyncPage", () => {
  it("mostra carregando enquanto o overview não responde", async () => {
    const call = vi.fn(() => new Promise<any>(() => undefined));
    renderPage(call);
    expect(await screen.findByText("Carregando sincronização…")).toBeTruthy();
    expect(call).toHaveBeenCalledWith("device_sync_overview");
  });

  it("carrega o overview: dispositivo, nunca sincronizado, pares e histórico", async () => {
    const call = createCall(makeOverview());
    renderPage(call);

    expect(
      await screen.findByRole("heading", { name: "Este dispositivo" }),
    ).toBeTruthy();
    expect(screen.getByText("123e4567-e89b-12d3-a456-426614174000")).toBeTruthy();
    expect(screen.getByText("Nunca sincronizado")).toBeTruthy();
    expect(
      (screen.getByLabelText("Nome do dispositivo") as HTMLInputElement).value,
    ).toBe("Notebook");
    expect(
      (screen.getByLabelText("Pasta de sincronização") as HTMLInputElement)
        .value,
    ).toBe("/tmp/sync");

    // Pares encontrados
    expect(screen.getByText("PC da Sala")).toBeTruthy();
    expect(screen.getByText("patrimonio-peer.patrimonio-sync")).toBeTruthy();
    expect(
      screen.getAllByText(/Syncthing, OneDrive, iCloud ou Nextcloud/).length,
    ).toBeGreaterThan(0);

    // Histórico
    expect(screen.getByRole("heading", { name: "Histórico" })).toBeTruthy();
    expect(document.body.textContent).toContain("Pasta");
    expect(document.body.textContent).toContain("Exportação");
    expect(screen.getAllByText("Sucesso").length).toBeGreaterThan(0);
    expect(screen.getAllByText("Erro").length).toBeGreaterThan(0);
    expect(screen.getByText("Disco cheio")).toBeTruthy();

    expect(call).toHaveBeenCalledWith("device_sync_overview");
  });

  it("mostra erro ao carregar e permite tentar novamente", async () => {
    let attempts = 0;
    const call = createCall(() => {
      attempts += 1;
      if (attempts === 1) throw new Error("Falha ao carregar sincronização");
      return makeOverview();
    });
    renderPage(call);

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("Falha ao carregar sincronização");

    fireEvent.click(screen.getByRole("button", { name: "Tentar novamente" }));
    expect(
      await screen.findByRole("heading", { name: "Este dispositivo" }),
    ).toBeTruthy();
    expect(callsFor(call, "device_sync_overview")).toHaveLength(2);
  });

  it("salva a configuração com nome e pasta informados", async () => {
    const saved = makeOverview({
      deviceName: "Notebook Ana",
      folderPath: "/tmp/pasta-nova",
      configured: true,
    });
    const call = createCall(makeOverview(), {
      device_sync_configure: () => saved,
    });
    renderPage(call);

    fireEvent.change(await screen.findByLabelText("Nome do dispositivo"), {
      target: { value: "  Notebook Ana  " },
    });
    fireEvent.change(screen.getByLabelText("Pasta de sincronização"), {
      target: { value: "  /tmp/pasta-nova  " },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "Salvar configuração" }),
    );

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("device_sync_configure", {
        deviceName: "Notebook Ana",
        folderPath: "/tmp/pasta-nova",
      }),
    );
    expect(await screen.findByText("Configuração salva.")).toBeTruthy();
    await waitFor(() =>
      expect(
        (screen.getByLabelText("Pasta de sincronização") as HTMLInputElement)
          .value,
      ).toBe("/tmp/pasta-nova"),
    );
  });

  it("escolher pasta preenche o campo e cancelamento não gera erro", async () => {
    let picked: string | null = "/home/ana/Sincronização Patrimônio";
    const call = createCall(makeOverview(), {
      device_sync_pick_folder: () => picked,
    });
    renderPage(call);
    await screen.findByLabelText("Pasta de sincronização");

    fireEvent.click(screen.getByRole("button", { name: /Escolher pasta/ }));
    await waitFor(() =>
      expect(
        (screen.getByLabelText("Pasta de sincronização") as HTMLInputElement)
          .value,
      ).toBe("/home/ana/Sincronização Patrimônio"),
    );
    expect(call).toHaveBeenCalledWith("device_sync_pick_folder");
    expect(screen.queryByRole("alert")).toBeNull();

    picked = null;
    fireEvent.click(screen.getByRole("button", { name: /Escolher pasta/ }));
    await waitFor(() =>
      expect(callsFor(call, "device_sync_pick_folder")).toHaveLength(2),
    );
    // Cancelar mantém o valor anterior e não mostra erro.
    expect(
      (screen.getByLabelText("Pasta de sincronização") as HTMLInputElement)
        .value,
    ).toBe("/home/ana/Sincronização Patrimônio");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("senha curta bloqueia sincronizar, exportar e importar", async () => {
    const call = createCall(makeOverview());
    renderPage(call);
    await typePassword("curta");

    expect(
      await screen.findByText("A senha deve ter pelo menos 8 caracteres."),
    ).toBeTruthy();
    expect(
      (screen.getByRole("button", { name: "Sincronizar agora" }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
    expect(
      (screen.getByRole("button", { name: /Exportar pacote/ }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
    expect(
      (screen.getByRole("button", { name: /Importar pacote/ }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
    expect(callsFor(call, "device_sync_now")).toHaveLength(0);
    expect(callsFor(call, "device_sync_export")).toHaveLength(0);
    expect(callsFor(call, "device_sync_import")).toHaveLength(0);
  });

  it("desabilita sincronizar quando a pasta não está configurada", async () => {
    const call = createCall(
      makeOverview({ configured: false, folderPath: "", peers: [] }),
    );
    renderPage(call);
    await typePassword("senha-valida-123");

    expect(
      (screen.getByRole("button", { name: "Sincronizar agora" }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
    expect(screen.getByText("Não configurada")).toBeTruthy();
    expect(screen.getByText("Nenhum par encontrado")).toBeTruthy();
  });

  it("sincroniza com a senha, exibe relatório/conflitos e limpa a senha", async () => {
    const synced = makeOverview({
      lastSyncAt: "2026-12-22T18:00:00.000Z",
      peers: [],
      lastReport: {
        peers: 1,
        added: 2,
        updated: 3,
        deleted: 1,
        conflictCount: 1,
        conflicts: [
          {
            collection: "transactions",
            recordId: "tx-42",
            winner: "remote",
            reason: "timestamp",
            localUpdatedAt: "2026-12-21T10:00:00.000Z",
            remoteUpdatedAt: "2026-12-22T10:00:00.000Z",
          },
        ],
      },
    });
    const call = createCall(makeOverview(), {
      device_sync_now: () => synced,
    });
    renderPage(call);

    const passwordInput = await typePassword("senha-de-sync-valida");
    fireEvent.click(screen.getByRole("button", { name: "Sincronizar agora" }));

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("device_sync_now", {
        passphrase: "senha-de-sync-valida",
      }),
    );
    expect(await screen.findByText("Sincronização concluída.")).toBeTruthy();

    expect(screen.getByText("Relatório da última execução")).toBeTruthy();
    expect(document.body.textContent).toContain("transactions");
    expect(document.body.textContent).toContain("tx-42");
    expect(document.body.textContent).toContain("vencedor: Remoto");

    // Senha limpa após sucesso e nunca persistida.
    await waitFor(() => expect(passwordInput.value).toBe(""));
    expect(localStorage.length).toBe(0);
  });

  it("recarrega o resumo e limpa a senha após sincronização parcial", async () => {
    const call = createCall(makeOverview(), {
      device_sync_now: () => ({ status: "partial" }),
    });
    renderPage(call);
    const password = await typePassword("senha-de-sync-valida");
    fireEvent.click(screen.getByRole("button", { name: "Sincronizar agora" }));

    expect(await screen.findByText("Sincronização concluída parcialmente.")).toBeTruthy();
    expect(callsFor(call, "device_sync_overview")).toHaveLength(2);
    expect(password.value).toBe("");
  });

  it("trata cancelled na exportação sem mostrar erro", async () => {
    const call = createCall(makeOverview(), {
      device_sync_export: () => ({ cancelled: true }),
    });
    renderPage(call);
    await typePassword("senha-de-sync-valida");

    fireEvent.click(screen.getByRole("button", { name: /Exportar pacote/ }));
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("device_sync_export", {
        passphrase: "senha-de-sync-valida",
      }),
    );
    expect(await screen.findByText("Exportação cancelada.")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    // Overview continua o mesmo.
    expect(screen.getByText("123e4567-e89b-12d3-a456-426614174000")).toBeTruthy();
  });

  it("trata cancelled na importação sem mostrar erro", async () => {
    const call = createCall(makeOverview(), {
      device_sync_import: () => ({ cancelled: true }),
    });
    renderPage(call);
    await typePassword("senha-de-sync-valida");

    fireEvent.click(screen.getByRole("button", { name: /Importar pacote/ }));
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("device_sync_import", {
        passphrase: "senha-de-sync-valida",
      }),
    );
    expect(await screen.findByText("Importação cancelada.")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("exporta e importa com sucesso atualizando o relatório", async () => {
    const afterExport = makeOverview({
      runs: [],
      lastReport: { added: 0, updated: 0, deleted: 0, conflicts: [], conflictCount: 0 },
    });
    const afterImport = makeOverview({
      runs: [],
      lastReport: {
        added: 5,
        updated: 1,
        deleted: 0,
        conflictCount: 0,
        conflicts: [],
      },
    });
    const call = createCall(makeOverview(), {
      device_sync_export: () => ({ cancelled: false, ...afterExport }),
      device_sync_import: () => ({ cancelled: false, ...afterImport }),
    });
    renderPage(call);

    await typePassword("senha-de-sync-valida");
    fireEvent.click(screen.getByRole("button", { name: /Exportar pacote/ }));
    expect(await screen.findByText("Pacote exportado.")).toBeTruthy();
    // Dispensa a Snackbar visível para a próxima não ficar na fila atrás dela.
    fireEvent.click(screen.getByRole("button", { name: "Fechar notificação" }));

    await typePassword("senha-de-sync-valida");
    fireEvent.click(screen.getByRole("button", { name: /Importar pacote/ }));
    expect(await screen.findByText("Pacote importado.")).toBeTruthy();
    expect(screen.getByText("Relatório da última execução")).toBeTruthy();
    expect(document.body.textContent).toContain("Adicionados");
    expect(localStorage.length).toBe(0);
  });

  it("mostra erro da sincronização em role=alert", async () => {
    const call = createCall(makeOverview(), {
      device_sync_now: () => {
        throw new Error(
          "Senha de sincronização incorreta ou arquivo inválido.",
        );
      },
    });
    renderPage(call);
    await typePassword("senha-errada.valida");

    fireEvent.click(screen.getByRole("button", { name: "Sincronizar agora" }));

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain(
      "Senha de sincronização incorreta ou arquivo inválido.",
    );
  });

  it("mostra erro ao salvar a configuração em role=alert", async () => {
    const call = createCall(makeOverview(), {
      device_sync_configure: () => {
        throw new Error(
          "Pasta de sincronização inválida ou sem permissão de escrita.",
        );
      },
    });
    renderPage(call);
    await screen.findByLabelText("Nome do dispositivo");

    fireEvent.click(
      screen.getByRole("button", { name: "Salvar configuração" }),
    );
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain(
      "Pasta de sincronização inválida ou sem permissão de escrita.",
    );
  });
});
