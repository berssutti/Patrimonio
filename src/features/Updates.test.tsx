// @vitest-environment jsdom
import React from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Updates } from "./Updates";
import { SnackbarProvider } from "../components/Snackbar";

function renderUpdates(props: React.ComponentProps<typeof Updates>) {
  return render(
    <SnackbarProvider>
      <Updates {...props} />
    </SnackbarProvider>,
  );
}

afterEach(() => cleanup());

const NOT_CONFIGURED = {
  currentVersion: "0.10.0",
  configured: false,
  endpoint: null,
  publicKeyConfigured: true,
};

function mockCall(overrides: {
  status?: Record<string, unknown>;
  check?: Record<string, unknown> | Error;
  download?: Record<string, unknown> | Error;
  onCommand?: (command: string) => void;
}) {
  return vi.fn(async (command: string) => {
    overrides.onCommand?.(command);
    if (command === "updater_status") return overrides.status ?? NOT_CONFIGURED;
    if (command === "updater_check") {
      if (overrides.check instanceof Error) throw overrides.check;
      return (
        overrides.check ?? {
          ...NOT_CONFIGURED,
          status: "not_configured",
          message:
            "Atualizações não configuradas neste aplicativo. O funcionamento offline não é afetado.",
          updateAvailable: false,
        }
      );
    }
    if (command === "updater_download") {
      if (overrides.download instanceof Error) throw overrides.download;
      return (
        overrides.download ?? {
          cancelled: false,
          saved: true,
          version: "0.11.0",
          verified: true,
          fileName: "Patrimonio_0.11.0_amd64.deb",
        }
      );
    }
    throw new Error(`comando inesperado: ${command}`);
  });
}

describe("Updates (Fase 8C)", () => {
  it("mostra a versão atual e o aviso de não configurado, sem rede", async () => {
    const call = mockCall({});
    renderUpdates({ call, canManage: true });
    expect(await screen.findByText(/Versão atual:/)).toBeTruthy();
    expect(screen.getByText(/0\.10\.0/)).toBeTruthy();
    expect(
      await screen.findByText(/Atualizações não configuradas/),
    ).toBeTruthy();
    // Só o status foi consultado na abertura; verificar é ação do usuário.
    expect(call.mock.calls.map(([c]) => c)).toEqual(["updater_status"]);
    expect(
      screen.getByRole("button", { name: /Verificar atualizações/ }),
    ).toBeTruthy();
  });

  it("falha offline ao verificar avisa sem travar nem perder a versão", async () => {
    const call = mockCall({
      status: { ...NOT_CONFIGURED, configured: true, endpoint: "https://example.invalid/latest.json" },
      check: {
        ...NOT_CONFIGURED,
        configured: true,
        endpoint: "https://example.invalid/latest.json",
        status: "offline",
        message:
          "Não foi possível verificar atualizações agora (sem conexão?). O aplicativo continua funcionando offline.",
        updateAvailable: false,
      },
    });
    renderUpdates({ call, canManage: true });
    await screen.findByText(/Versão atual:/);
    await userEvent.click(
      screen.getByRole("button", { name: /Verificar atualizações/ }),
    );
    expect(await screen.findByText(/continua funcionando offline/)).toBeTruthy();
    expect(screen.getByText(/0\.10\.0/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Baixar e verificar/ })).toBeNull();
  });

  it("atualização disponível libera o download verificado", async () => {
    const call = mockCall({
      status: { ...NOT_CONFIGURED, configured: true },
      check: {
        ...NOT_CONFIGURED,
        configured: true,
        status: "update_available",
        message: "Há uma atualização assinada disponível.",
        updateAvailable: true,
        latestVersion: "0.11.0",
        notes: "Correções diversas.",
      },
    });
    renderUpdates({ call, canManage: true });
    await screen.findByText(/Versão atual:/);
    await userEvent.click(
      screen.getByRole("button", { name: /Verificar atualizações/ }),
    );
    expect(await screen.findByText(/0\.11\.0/)).toBeTruthy();
    await userEvent.click(
      screen.getByRole("button", { name: /Baixar e verificar/ }),
    );
    // Snackbar global de sucesso com o nome do pacote...
    expect(
      await screen.findByText(
        "Pacote 0.11.0 verificado e salvo como Patrimonio_0.11.0_amd64.deb.",
      ),
    ).toBeTruthy();
    // ...e a instrução de instalação permanece no Alert persistente.
    expect(screen.getByText(/sudo dpkg -i Patrimonio_0\.11\.0_amd64\.deb/)).toBeTruthy();
  });

  it("download cancelado avisa como informação, sem pacote salvo", async () => {
    const call = mockCall({
      status: { ...NOT_CONFIGURED, configured: true },
      check: {
        ...NOT_CONFIGURED,
        configured: true,
        status: "update_available",
        message: "Há uma atualização assinada disponível.",
        updateAvailable: true,
        latestVersion: "0.11.0",
      },
      download: { cancelled: true, saved: false, verified: false },
    });
    renderUpdates({ call, canManage: true });
    await screen.findByText(/Versão atual:/);
    await userEvent.click(
      screen.getByRole("button", { name: /Verificar atualizações/ }),
    );
    await userEvent.click(
      screen.getByRole("button", { name: /Baixar e verificar/ }),
    );
    expect(
      await screen.findByText("Download cancelado; nenhum arquivo foi salvo."),
    ).toBeTruthy();
    expect(screen.queryByText(/sudo dpkg -i/)).toBeNull();
  });

  it("perfil sem gerenciar a família vê só status, sem botões", async () => {
    const call = mockCall({});
    renderUpdates({ call, canManage: false });
    expect(await screen.findByText(/Versão atual:/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Verificar/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /Baixar/ })).toBeNull();
  });

  it("erro do backend ao verificar vira aviso, sem quebrar a tela", async () => {
    const call = mockCall({
      check: new Error("Sem permissão para verificar atualizações."),
    });
    renderUpdates({ call, canManage: true });
    await screen.findByText(/Versão atual:/);
    await userEvent.click(
      screen.getByRole("button", { name: /Verificar atualizações/ }),
    );
    expect(
      await screen.findByText(/Sem permissão para verificar atualizações/),
    ).toBeTruthy();
    expect(screen.getByText(/0\.10\.0/)).toBeTruthy();
  });
});
