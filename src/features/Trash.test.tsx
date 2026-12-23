// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { TrashBin } from "./Trash";
import { SnackbarProvider } from "../components/Snackbar";

afterEach(() => cleanup());

const ENTRY = {
  auditId: 12,
  transactionId: "t1",
  date: "2026-01-02",
  description: "Mercado",
  kind: "expense",
  status: "realized",
  amount: 2500,
  accountId: "a1",
  accountName: "Conta principal",
  currency: "BRL",
  categoryId: "c1",
  categoryName: "Alimentação",
  deletedAt: "2026-12-20T10:00:00Z",
  deletedBy: "u1",
};

describe("TrashBin (0.12.0)", () => {
  it("lista movimentações excluídas e restaura pela auditoria", async () => {
    let listed = [ENTRY];
    const calls: Array<{ command: string; args?: any }> = [];
    const call = vi.fn(async (command: string, args?: any) => {
      calls.push({ command, args });
      if (command === "trash_list") return { items: listed, total: listed.length };
      if (command === "trash_restore") {
        listed = [];
        return { transactions: [{ id: "t1" }, { id: "t2" }], summary: {} };
      }
      throw new Error(`comando inesperado: ${command}`);
    });
    const onRestored = vi.fn();
    render(
      <SnackbarProvider>
        <TrashBin call={call} canManage onRestored={onRestored} />
      </SnackbarProvider>,
    );
    expect(await screen.findByText("Mercado")).toBeTruthy();
    expect(screen.getByText("Conta principal")).toBeTruthy();
    expect(screen.getByText(/R\$\s*25,00/)).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: /Restaurar/ }));
    await waitFor(() =>
      expect(calls.some((c) => c.command === "trash_restore")).toBe(true),
    );
    expect(calls.find((c) => c.command === "trash_restore")!.args).toEqual({
      auditId: 12,
    });
    expect(onRestored).toHaveBeenCalledWith(
      expect.objectContaining({ transactions: expect.any(Array) }),
    );
    expect(await screen.findByText("Movimentação restaurada.")).toBeTruthy();
    expect(await screen.findByText(/Nenhuma movimentação excluída/)).toBeTruthy();
  });

  it("mostra erro de restauração (vínculo/permissão) sem travar", async () => {
    const call = vi.fn(async (command: string) => {
      if (command === "trash_list") return { items: [ENTRY], total: 1 };
      if (command === "trash_restore") {
        throw new Error("Desfaça os estornos vinculados antes de alterar a despesa");
      }
      throw new Error("comando inesperado");
    });
    render(
      <SnackbarProvider>
        <TrashBin call={call} canManage />
      </SnackbarProvider>,
    );
    await screen.findByText("Mercado");
    await userEvent.click(screen.getByRole("button", { name: /Restaurar/ }));
    expect(
      await screen.findByText(/Desfaça os estornos vinculados/),
    ).toBeTruthy();
    // A lista permanece visível para nova tentativa depois de corrigir o vínculo.
    expect(screen.getByText("Mercado")).toBeTruthy();
  });

  it("estado vazio e perfil sem permissão", async () => {
    const call = vi.fn(async () => ({ items: [], total: 0 }));
    const { rerender, container } = render(
      <SnackbarProvider>
        <TrashBin call={call} canManage />
      </SnackbarProvider>,
    );
    expect(await screen.findByText(/Nenhuma movimentação excluída/)).toBeTruthy();
    call.mockClear();
    rerender(
      <SnackbarProvider>
        <TrashBin call={call} canManage={false} />
      </SnackbarProvider>,
    );
    expect(container.firstChild).toBeNull();
    expect(call).not.toHaveBeenCalled();
  });
});
