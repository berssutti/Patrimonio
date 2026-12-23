// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

const mockCall = vi.fn(async (_command: string, _args?: any) => "chave-nova-secreta-123");
vi.mock("./api", () => ({
  call: (command: string, args?: any) => mockCall(command, args),
}));

import Credentials from "./Credentials";
import { SnackbarProvider } from "./components/Snackbar";

afterEach(() => {
  cleanup();
  mockCall.mockClear();
});

function renderCredentials() {
  return render(
    <SnackbarProvider>
      <Credentials />
    </SnackbarProvider>,
  );
}

describe("Credentials — notificações", () => {
  it("senha nova curta Mostra erro junto ao campo, sem chamar o backend", async () => {
    const u = userEvent.setup();
    renderCredentials();
    await u.type(
      screen.getByPlaceholderText("Digite sua senha ou chave"),
      "senha-atual-123",
    );
    await u.type(screen.getByPlaceholderText("Mínimo de 10 caracteres"), "curta");
    await u.click(screen.getByRole("button", { name: "Alterar senha" }));
    expect(
      await screen.findByText("A nova senha precisa ter pelo menos 10 caracteres."),
    ).toBeTruthy();
    expect(mockCall).not.toHaveBeenCalled();
  });

  it("alterar senha: sucesso no Snackbar sem a chave; chave e orientação persistem no Alert", async () => {
    const u = userEvent.setup();
    renderCredentials();
    await u.type(
      screen.getByPlaceholderText("Digite sua senha ou chave"),
      "senha-atual-123",
    );
    await u.type(
      screen.getByPlaceholderText("Mínimo de 10 caracteres"),
      "senha-nova-123456",
    );
    await u.click(screen.getByRole("button", { name: "Alterar senha" }));
    const dialog = await screen.findByRole("dialog");
    await u.click(within(dialog).getByRole("button", { name: "Alterar senha" }));
    expect(await screen.findByText("Senha alterada.")).toBeTruthy();
    // A chave aparece apenas no bloco .recovery-key, nunca na Snackbar.
    const viewport = document.querySelector(".snackbar-viewport");
    expect(viewport?.textContent || "").not.toContain("chave-nova-secreta-123");
    expect(document.querySelector(".recovery-key input")).toBeTruthy();
    expect(
      (document.querySelector(".recovery-key input") as HTMLInputElement).value,
    ).toBe("chave-nova-secreta-123");
    // Orientação crítica permanece visível (Alert), não some com o Snackbar.
    expect(screen.getByText(/faça outro backup/)).toBeTruthy();
    expect(mockCall).toHaveBeenCalledWith("credentials", {
      current: "senha-atual-123",
      next: "senha-nova-123456",
    });
  });

  it("gerar chave: sucesso no Snackbar e orientação persistente", async () => {
    const u = userEvent.setup();
    renderCredentials();
    await u.type(
      screen.getByPlaceholderText("Digite sua senha ou chave"),
      "senha-atual-123",
    );
    await u.click(
      screen.getByRole("button", { name: "Gerar chave de recuperação" }),
    );
    const dialog = await screen.findByRole("dialog");
    await u.click(within(dialog).getByRole("button", { name: "Gerar chave" }));
    expect(
      await screen.findByText("Chave de recuperação gerada."),
    ).toBeTruthy();
    await waitFor(() =>
      expect(screen.getByText(/Faça um novo backup/)).toBeTruthy(),
    );
  });
});
