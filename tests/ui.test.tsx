// @vitest-environment jsdom
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Modal, ProgressBar, useConfirm } from "../src/ui";

afterEach(cleanup);

function ConfirmHarness() {
  const { confirm, confirmDialog } = useConfirm();
  const [result, setResult] = useState("pendente");
  return (
    <>
      <button
        type="button"
        onClick={async () => {
          const value = await confirm({
            title: "Excluir registro?",
            message: "Esta ação não pode ser desfeita.",
            confirmLabel: "Excluir",
            tone: "danger",
          });
          setResult(String(value));
        }}
      >
        Abrir confirmação
      </button>
      <output>{result}</output>
      {confirmDialog}
    </>
  );
}

describe("ui compartilhada", () => {
  it("abre o modal acessível, foca o primeiro campo e fecha com Esc", async () => {
    const onClose = vi.fn();
    render(
      <Modal title="Adicionar conta" onClose={onClose}>
        <label className="field">
          <span>Nome da conta</span>
          <input />
        </label>
      </Modal>,
    );
    const dialog = screen.getByRole("dialog", { name: "Adicionar conta" });
    expect(dialog.getAttribute("aria-modal")).toBe("true");
    const input = screen.getByLabelText("Nome da conta");
    await waitFor(() => expect(document.activeElement).toBe(input));
    fireEvent.keyDown(document, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("renderiza o modal em portal para não ser afetado por ancestrais transformados", () => {
    const { container } = render(
      <div className="page" style={{ transform: "translateY(0)" }}>
        <Modal title="Conferir backup" onClose={() => {}}>
          conteúdo
        </Modal>
      </div>,
    );
    const dialog = screen.getByRole("dialog", { name: "Conferir backup" });
    expect(container.contains(dialog)).toBe(false);
    expect(dialog.parentElement?.parentElement).toBe(document.body);
  });

  it("resolve a confirmação como falsa ao cancelar e verdadeira ao confirmar", async () => {
    const user = userEvent.setup();
    render(<ConfirmHarness />);
    await user.click(
      screen.getByRole("button", { name: "Abrir confirmação" }),
    );
    expect(
      screen.getByRole("dialog", { name: "Excluir registro?" }),
    ).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Cancelar" }));
    await waitFor(() =>
      expect(screen.getByRole("status").textContent).toBe("false"),
    );
    await user.click(
      screen.getByRole("button", { name: "Abrir confirmação" }),
    );
    await user.click(screen.getByRole("button", { name: "Excluir" }));
    await waitFor(() =>
      expect(screen.getByRole("status").textContent).toBe("true"),
    );
  });

  it("expõe progresso acessível com valor limitado ao máximo", () => {
    render(<ProgressBar value={150} max={100} label="Progresso da meta" />);
    const bar = screen.getByRole("progressbar", { name: "Progresso da meta" });
    expect(bar.getAttribute("aria-valuenow")).toBe("100");
    expect(bar.getAttribute("aria-valuemax")).toBe("100");
  });
});
