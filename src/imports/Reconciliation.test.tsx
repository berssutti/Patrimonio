// @vitest-environment jsdom
import React from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import Reconciliation from "./Reconciliation";
import { SnackbarProvider } from "../components/Snackbar";
afterEach(cleanup);
const source = {
  id: "s",
  date: "2026-01-02",
  description: "Mercado",
  amount: 500,
  kind: "expense",
  accountId: "a",
  importBatchId: "batch",
};
const target = {
  id: "t",
  date: "2026-01-02",
  description: "Compra",
  amount: 500,
  kind: "expense",
  accountId: "a",
};
const state = {
  transactions: [source, target],
  accounts: [{ id: "a", name: "Banco" }],
  reconciliations: [{ id: "r", kind: "match", source, target }],
};
function renderUi(ui: React.ReactElement) {
  return render(<SnackbarProvider>{ui}</SnackbarProvider>);
}

describe("revisão das conciliações", () => {
  it("confirma uma correspondência e apresenta erro do motor", async () => {
    const execute = vi.fn().mockRejectedValueOnce(Error("Conflito"));
    renderUi(<Reconciliation state={state} execute={execute} />);
    fireEvent.change(screen.getByLabelText(/Lançamento importado/), {
      target: { value: "s" },
    });
    fireEvent.change(screen.getByLabelText(/Movimentação correspondente/), {
      target: { value: "t" },
    });
    fireEvent.click(screen.getByText("Confirmar conciliação"));
    await waitFor(() =>
      expect(screen.getByRole("alert").textContent).toContain("Conflito"),
    );
    expect(execute).toHaveBeenCalledWith({
      type: "reconcile",
      kind: "match",
      sourceId: "s",
      targetId: "t",
    });
  });
  it("confirma lançamento independente sem alvo e desfaz vínculo", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    renderUi(<Reconciliation state={state} execute={execute} />);
    fireEvent.change(screen.getByLabelText(/Lançamento importado/), {
      target: { value: "s" },
    });
    fireEvent.change(screen.getByLabelText(/Tipo de vínculo/), {
      target: { value: "accept" },
    });
    fireEvent.click(screen.getByText("Confirmar conciliação"));
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith({
        type: "reconcile",
        kind: "accept",
        sourceId: "s",
      }),
    );
    expect(await screen.findByText("Conciliação confirmada.")).toBeTruthy();
    fireEvent.click(screen.getByText("Desfazer conciliação"));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Desfazer conciliação" }),
    );
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith({
        type: "undo_reconciliation",
        reconciliationId: "r",
      }),
    );
  });
});
