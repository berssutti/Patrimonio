// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act } from "@testing-library/react";
import { Alert } from "./Alert";
import { FeedbackBase } from "../Feedback";

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("Alert contextual", () => {
  it.each([
    ["success", "status"] as const,
    ["warning", "status"] as const,
    ["info", "status"] as const,
    ["error", "alert"] as const,
  ])("variante %s usa papel %s com ícone e classes compartilhadas", (variant, role) => {
    render(<Alert variant={variant} message={`Mensagem ${variant}`} />);
    const el = screen.getByRole(role);
    expect(el.className).toContain(`feedback--${variant}`);
    expect(el.className).toContain(`feedback--inline`);
    expect(el.className).toContain(`snackbar--${variant}`);
    expect(el.className).toContain("alert-contextual");
    expect(el.textContent).toContain(`Mensagem ${variant}`);
    expect(el.querySelector("svg")).toBeTruthy();
    expect(el.getAttribute("aria-live")).toBe(
      variant === "error" ? "assertive" : "polite",
    );
  });

  it("é persistente: não tem temporizador nem portal", () => {
    const { container } = render(
      <Alert variant="error" message="Erro que permanece na seção." />,
    );
    act(() => {
      vi.advanceTimersByTime(120_000);
    });
    expect(screen.getByText("Erro que permanece na seção.")).toBeTruthy();
    expect(container.contains(screen.getByRole("alert"))).toBe(true);
  });

  it("executa ação opcional e botão de fechar quando solicitados", () => {
    const onAction = vi.fn();
    const onDismiss = vi.fn();
    render(
      <Alert
        variant="warning"
        message="Existem lançamentos duplicados."
        action={{ label: "Revisar", onClick: onAction }}
        onDismiss={onDismiss}
        dismissLabel="Fechar aviso"
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Revisar" }));
    expect(onAction).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole("button", { name: "Fechar aviso" }));
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("permite papel customizado para preservar avisos existentes", () => {
    const { rerender } = render(
      <Alert variant="warning" role="note" message="Aviso já anunciado." />,
    );
    const note = screen.getByRole("note");
    expect(note.getAttribute("aria-live")).toBeNull();

    rerender(
      <Alert variant="warning" role="alert" message="Atenção urgente." />,
    );
    expect(screen.getByRole("alert").getAttribute("aria-live")).toBe(
      "assertive",
    );
  });

  it("aceita children (JSX) como alternativa a message", () => {
    render(
      <Alert variant="info">
        <span>
          Detalhes em <strong>Configurações</strong>.
        </span>
      </Alert>,
    );
    expect(screen.getByText(/Detalhes em/)).toBeTruthy();
    expect(screen.getByRole("status").querySelector("strong")).toBeTruthy();
  });

  it("não renderiza mensagem vazia", () => {
    const { container, rerender } = render(<Alert message="   " />);
    expect(container.firstChild).toBeNull();
    rerender(<Alert variant="error" />);
    expect(container.firstChild).toBeNull();
    rerender(<Alert variant="success">{null}</Alert>);
    expect(container.firstChild).toBeNull();
  });
});

describe("FeedbackBase (base compartilhada)", () => {
  it("modo global mantém classes legadas snackbar--global/--leaving", () => {
    render(
      <FeedbackBase mode="global" variant="success" message="Flutuante." leaving />,
    );
    const el = screen.getByRole("status");
    expect(el.className).toContain("feedback--global");
    expect(el.className).toContain("snackbar--global");
    expect(el.className).toContain("snackbar--leaving");
    expect(el.className).toContain("feedback--leaving");
  });
});
