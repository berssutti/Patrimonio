// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useState } from "react";
import { Snackbar } from "./Snackbar";
import { SnackbarProvider } from "./SnackbarProvider";
import { useSnackbar } from "./useSnackbar";
import type { SnackbarApi } from "./SnackbarContext";
import { Modal } from "../../ui";

let api!: SnackbarApi;

function CaptureApi() {
  api = useSnackbar();
  return null;
}

function renderProvider() {
  return render(
    <SnackbarProvider>
      <CaptureApi />
    </SnackbarProvider>,
  );
}

function ModalHarness() {
  const [open, setOpen] = useState(true);
  return (
    <>
      <button type="button">Fora do modal</button>
      {open && (
        <Modal title="Confirmar ação" onClose={() => setOpen(false)}>
          <button type="button">Dentro do modal</button>
        </Modal>
      )}
    </>
  );
}

function renderProviderWithModal() {
  return render(
    <SnackbarProvider>
      <CaptureApi />
      <ModalHarness />
    </SnackbarProvider>,
  );
}

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("Snackbar contextual (inline)", () => {
  it("renderiza o padrão da referência com ícone, variante e papel acessível", () => {
    const { rerender } = render(
      <Snackbar
        variant="success"
        message="Conexão bem-sucedida com opencode (deepseek-v4.1-flash)."
      />,
    );

    const status = screen.getByRole("status");
    expect(status.className).toContain("snackbar--inline");
    expect(status.className).toContain("snackbar--success");
    expect(status.textContent).toContain("Conexão bem-sucedida");
    expect(status.querySelector("svg")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Fechar notificação" })).toBeNull();

    rerender(<Snackbar variant="error" message="Não foi possível conectar." />);
    const alert = screen.getByRole("alert");
    expect(alert.className).toContain("snackbar--error");
    expect(alert.getAttribute("aria-live")).toBe("assertive");
  });

  it("fecha pela ação de dismiss e executa ação opcional", () => {
    const onDismiss = vi.fn();
    const actionClick = vi.fn();
    const { rerender } = render(
      <Snackbar
        variant="warning"
        message="Existem lançamentos duplicados."
        onDismiss={onDismiss}
        dismissLabel="Fechar aviso"
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "Fechar aviso" }));
    expect(onDismiss).toHaveBeenCalledTimes(1);

    rerender(
      <Snackbar
        variant="success"
        message="Transação arquivada."
        action={{ label: "Desfazer", onClick: actionClick }}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Desfazer" }));
    expect(actionClick).toHaveBeenCalledTimes(1);
  });
});

describe("Snackbar global", () => {
  it("exibe em portal, cria o botão de fechar e respeita a saída", () => {
    const { container } = renderProvider();

    act(() => {
      api.success("Transação salva com sucesso.");
    });

    const snackbar = screen.getByRole("status");
    expect(container.contains(snackbar)).toBe(false);
    expect(snackbar.parentElement?.parentElement).toBe(document.body);
    expect(snackbar.className).toContain("snackbar--global");
    expect(snackbar.className).toContain("snackbar--success");

    fireEvent.click(screen.getByRole("button", { name: "Fechar notificação" }));
    expect(screen.getByRole("status").className).toContain("snackbar--leaving");

    act(() => {
      vi.advanceTimersByTime(149);
    });
    expect(screen.queryByRole("status")).toBeTruthy();

    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("fecha sucesso em 4s; erros permanecem até serem fechados", () => {
    renderProvider();

    act(() => {
      api.success("Registro adicionado.");
    });
    act(() => {
      vi.advanceTimersByTime(3999);
    });
    expect(screen.getByText("Registro adicionado.")).toBeTruthy();
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(screen.getByRole("status").className).toContain("snackbar--leaving");
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.queryByRole("status")).toBeNull();

    act(() => {
      api.error("Não foi possível salvar a transação.");
    });
    expect(screen.getByRole("alert")).toBeTruthy();
    act(() => {
      vi.advanceTimersByTime(60_000);
    });
    expect(screen.getByRole("alert")).toBeTruthy();
    expect(screen.getByText("Não foi possível salvar a transação.")).toBeTruthy();
  });

  it("mostra uma notificação por vez e avança pela fila", () => {
    renderProvider();

    act(() => {
      api.success("Primeira");
      api.info("Segunda");
      api.warning("Terceira");
    });

    expect(screen.getByText("Primeira")).toBeTruthy();
    expect(screen.queryByText("Segunda")).toBeNull();

    act(() => {
      vi.advanceTimersByTime(4000);
    });
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.getByText("Segunda")).toBeTruthy();
    expect(screen.queryByText("Primeira")).toBeNull();

    act(() => {
      vi.advanceTimersByTime(5000);
    });
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.getByText("Terceira")).toBeTruthy();

    act(() => {
      vi.advanceTimersByTime(8000);
    });
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("evita notificações duplicadas na tela e na fila", () => {
    renderProvider();

    act(() => {
      api.success("Ação concluída.");
      api.success("Ação concluída.");
      api.info("Outra mensagem.");
      api.info("Outra mensagem.");
    });

    act(() => {
      vi.advanceTimersByTime(4000);
    });
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.getByText("Outra mensagem.")).toBeTruthy();
    expect(screen.queryByText("Ação concluída.")).toBeNull();

    act(() => {
      vi.advanceTimersByTime(5000);
    });
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("pausa o temporizador ao receber foco e retoma ao sair", () => {
    renderProvider();

    act(() => {
      api.success("Mensagem pausável.");
    });
    act(() => {
      vi.advanceTimersByTime(2000);
    });

    const close = screen.getByRole("button", { name: "Fechar notificação" });
    fireEvent.focus(close);
    act(() => {
      vi.advanceTimersByTime(10_000);
    });
    expect(screen.getByText("Mensagem pausável.")).toBeTruthy();
    expect(screen.getByRole("status").className).not.toContain("snackbar--leaving");

    fireEvent.blur(close, { relatedTarget: document.body });
    act(() => {
      vi.advanceTimersByTime(1999);
    });
    expect(screen.getByRole("status").className).not.toContain("snackbar--leaving");
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(screen.getByRole("status").className).toContain("snackbar--leaving");
  });

  it("pausa o temporizador com o ponteiro sobre a notificação", () => {
    renderProvider();

    act(() => {
      api.success("Mensagem com hover.");
    });
    act(() => {
      vi.advanceTimersByTime(1000);
    });
    const snackbar = screen.getByRole("status");
    fireEvent.pointerEnter(snackbar);
    act(() => {
      vi.advanceTimersByTime(10_000);
    });
    expect(screen.getByRole("status").className).not.toContain("snackbar--leaving");

    fireEvent.pointerLeave(snackbar);
    act(() => {
      vi.advanceTimersByTime(2999);
    });
    expect(screen.getByRole("status").className).not.toContain("snackbar--leaving");
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(screen.getByRole("status").className).toContain("snackbar--leaving");
  });

  it("executa a ação opcional e fecha a notificação", () => {
    renderProvider();
    const undo = vi.fn();

    act(() => {
      api.warning("Transação arquivada.", {
        action: { label: "Desfazer", onClick: undo },
      });
    });
    fireEvent.click(screen.getByRole("button", { name: "Desfazer" }));
    expect(undo).toHaveBeenCalledTimes(1);

    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("limpa a notificação atual e a fila ao chamar dismiss sem identificador", () => {
    renderProvider();

    act(() => {
      api.success("Atual");
      api.info("Na fila");
    });
    act(() => {
      api.dismiss();
    });
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.queryByText("Na fila")).toBeNull();
  });

  it("remove apenas um item da fila pelo identificador", () => {
    renderProvider();
    let queuedId = "";

    act(() => {
      api.success("Atual");
      queuedId = api.info("Removível");
      api.info("Permanece");
    });
    act(() => {
      api.dismiss(queuedId);
      vi.advanceTimersByTime(4000);
    });
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.getByText("Permanece")).toBeTruthy();
    expect(screen.queryByText("Removível")).toBeNull();
  });

  it("ignora mensagens vazias", () => {
    renderProvider();
    act(() => {
      api.show("   ");
    });
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("retorna o id existente em duplicação sem key", () => {
    renderProvider();
    let first = "";
    let second = "";
    act(() => {
      first = api.success("Mesmo texto.");
      second = api.success("Mesmo texto.");
    });
    expect(first).toBeTruthy();
    expect(second).toBe(first);
  });

  it("prioriza erro (high) sobre normais já na fila", () => {
    renderProvider();
    act(() => {
      api.success("Atual");
      api.info("Normal na fila");
      api.error("Erro prioritário");
    });
    expect(screen.getByText("Atual")).toBeTruthy();

    act(() => {
      vi.advanceTimersByTime(4000);
    });
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.getByText("Erro prioritário")).toBeTruthy();
    expect(screen.queryByText("Normal na fila")).toBeNull();

    // Persistente reaparecida com fila atrás rotaciona após a janela.
    act(() => {
      vi.advanceTimersByTime(5000);
    });
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.getByText("Normal na fila")).toBeTruthy();

    act(() => {
      vi.advanceTimersByTime(5000);
    });
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.getByText("Erro prioritário")).toBeTruthy();
  });

  it("erro persistente não bloqueia novos feedbacks e reemerge depois", () => {
    renderProvider();

    act(() => {
      api.error("Não foi possível salvar.");
    });
    expect(screen.getByRole("alert")).toBeTruthy();

    act(() => {
      api.success("Tentativa registrada.");
    });
    expect(screen.getByText("Tentativa registrada.")).toBeTruthy();
    expect(screen.getByText(/\+1 pendente/)).toBeTruthy();

    act(() => {
      vi.advanceTimersByTime(4000);
    });
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.getByText("Não foi possível salvar.")).toBeTruthy();

    // Sem fila atrás, volta a ser persistente até fechar.
    act(() => {
      vi.advanceTimersByTime(60_000);
    });
    expect(screen.getByText("Não foi possível salvar.")).toBeTruthy();

    act(() => {
      api.info("Outra confirmação.");
    });
    expect(screen.getByText("Outra confirmação.")).toBeTruthy();
    act(() => {
      vi.advanceTimersByTime(5000);
    });
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.getByText("Não foi possível salvar.")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Fechar notificação" }));
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("key substitui erro persistente por sucesso preservando o id", () => {
    renderProvider();
    const oldAction = vi.fn();
    const newAction = vi.fn();
    let errorId = "";
    let successId = "";

    act(() => {
      errorId = api.error("Falha ao salvar.", {
        key: "save-transaction",
        action: { label: "De novo", onClick: oldAction },
      });
    });
    act(() => {
      successId = api.success("Transação salva.", {
        key: "save-transaction",
        action: { label: "Ver transação", onClick: newAction },
      });
    });

    expect(successId).toBe(errorId);
    expect(screen.queryByText("Falha ao salvar.")).toBeNull();
    expect(screen.getByText("Transação salva.")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Ver transação" }));
    expect(newAction).toHaveBeenCalledTimes(1);
    expect(oldAction).not.toHaveBeenCalled();
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("key substitui item na fila e mensagem vazia não substitui", () => {
    renderProvider();
    let queuedId = "";
    let replacementId = "";

    act(() => {
      api.success("Atual");
      queuedId = api.error("Erro enfileirado", { key: "import-step" });
    });
    act(() => {
      replacementId = api.success("Etapa importada", { key: "import-step" });
    });
    expect(replacementId).toBe(queuedId);

    act(() => {
      expect(api.success("   ", { key: "import-step" })).toBe("");
    });

    act(() => {
      vi.advanceTimersByTime(4000);
    });
    act(() => {
      vi.advanceTimersByTime(150);
    });
    expect(screen.getByText("Etapa importada")).toBeTruthy();
    expect(screen.queryByText("Erro enfileirado")).toBeNull();
  });

  it("pausa só libera quando ponteiro E foco saem (fontes separadas)", () => {
    renderProvider();
    act(() => {
      api.success("Pausável por duas fontes.");
    });
    act(() => {
      vi.advanceTimersByTime(1000);
    });

    const snackbar = screen.getByRole("status");
    const close = screen.getByRole("button", { name: "Fechar notificação" });
    fireEvent.pointerEnter(snackbar);
    fireEvent.focus(close);
    // Soltar o ponteiro não pode retomar enquanto o foco continua.
    fireEvent.pointerLeave(snackbar);
    act(() => {
      vi.advanceTimersByTime(10_000);
    });
    expect(screen.getByRole("status").className).not.toContain("snackbar--leaving");

    fireEvent.blur(close, { relatedTarget: document.body });
    act(() => {
      vi.advanceTimersByTime(2999);
    });
    expect(screen.getByRole("status").className).not.toContain("snackbar--leaving");
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(screen.getByRole("status").className).toContain("snackbar--leaving");
  });

  it("pausa com documento oculto e com janela sem foco", () => {
    renderProvider();
    act(() => {
      api.success("Pausa global.");
    });
    act(() => {
      vi.advanceTimersByTime(1000);
    });

    Object.defineProperty(document, "hidden", {
      value: true,
      configurable: true,
    });
    act(() => {
      document.dispatchEvent(new Event("visibilitychange"));
    });
    act(() => {
      vi.advanceTimersByTime(10_000);
    });
    expect(screen.getByRole("status").className).not.toContain("snackbar--leaving");

    Object.defineProperty(document, "hidden", {
      value: false,
      configurable: true,
    });
    act(() => {
      document.dispatchEvent(new Event("visibilitychange"));
    });
    // Janela sem foco volta a pausar pelo outro canal.
    act(() => {
      window.dispatchEvent(new Event("blur"));
    });
    act(() => {
      vi.advanceTimersByTime(10_000);
    });
    expect(screen.getByRole("status").className).not.toContain("snackbar--leaving");

    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    act(() => {
      vi.advanceTimersByTime(2999);
    });
    expect(screen.getByRole("status").className).not.toContain("snackbar--leaving");
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(screen.getByRole("status").className).toContain("snackbar--leaving");
  });

  it("clear imediato remove atual e fila sem animação", () => {
    renderProvider();
    act(() => {
      api.success("Atual");
      api.info("Na fila");
      api.clear({ immediate: true });
    });
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.queryByText("Na fila")).toBeNull();
  });

  it("sessão: invalidateSession limpa já e invalida tokens antigos", () => {
    renderProvider();
    let token = -1;
    act(() => {
      api.success("Antes do bloqueio.");
      token = api.getSessionToken();
    });
    expect(api.isSessionCurrent(token)).toBe(true);

    let nextToken = -1;
    act(() => {
      nextToken = api.invalidateSession();
    });
    expect(nextToken).not.toBe(token);
    expect(api.isSessionCurrent(token)).toBe(false);
    expect(api.isSessionCurrent(nextToken)).toBe(true);
    expect(screen.queryByRole("status")).toBeNull();

    // Resposta assíncrona antiga não deve notificar após a invalidação.
    act(() => {
      if (api.isSessionCurrent(token)) api.success("Resposta tardia.");
    });
    expect(screen.queryByText("Resposta tardia.")).toBeNull();

    act(() => {
      if (api.isSessionCurrent(nextToken)) api.success("Resposta atual.");
    });
    expect(screen.getByText("Resposta atual.")).toBeTruthy();
  });

  it("duração customizada null mantém info visível até fechar", () => {
    renderProvider();
    act(() => {
      api.info("Aviso fixado.", { duration: null });
    });
    act(() => {
      vi.advanceTimersByTime(60_000);
    });
    expect(screen.getByText("Aviso fixado.")).toBeTruthy();

    // Nova notificação preempta mesmo persistente não-erro.
    act(() => {
      api.success("Depois do fixo.");
    });
    expect(screen.getByText("Depois do fixo.")).toBeTruthy();
  });

  it("eleva a viewport quando o controle focado está na faixa inferior", () => {
    const view = render(
      <SnackbarProvider>
        <CaptureApi />
        <button type="button">Salvar no fim da página</button>
      </SnackbarProvider>,
    );
    const button = screen.getByRole("button", { name: "Salvar no fim da página" });
    vi.spyOn(button, "getBoundingClientRect").mockReturnValue({
      bottom: window.innerHeight - 8,
      height: 40,
      top: window.innerHeight - 48,
      left: 0,
      right: 100,
      width: 100,
      x: 0,
      y: window.innerHeight - 48,
      toJSON: () => ({}),
    } as DOMRect);

    act(() => {
      button.focus();
      api.success("Salvo.");
    });

    const status = screen.getByRole("status");
    const viewport = status.parentElement;
    expect(viewport?.className).toContain("snackbar-viewport--raised");
    expect(viewport?.getAttribute("data-raised")).toBe("true");
    view.unmount();
  });
  it("com movimento reduzido, a saída remove sem esperar 150ms", () => {
    renderProvider();
    const originalMatchMedia = window.matchMedia;
    window.matchMedia = vi.fn().mockReturnValue({
      matches: true,
      media: "(prefers-reduced-motion: reduce)",
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }) as unknown as typeof window.matchMedia;
    try {
      act(() => {
        api.success("Sem animação de saída.");
      });
      act(() => {
        api.dismiss();
      });
      act(() => {
        vi.advanceTimersByTime(0);
      });
      expect(screen.queryByRole("status")).toBeNull();
    } finally {
      window.matchMedia = originalMatchMedia;
    }
  });
});

describe("Snackbar global com modal aberto", () => {
  it("portaliza para o modal, não rouba foco e Tab alcança a notificação", () => {
    renderProviderWithModal();
    act(() => {
      vi.advanceTimersByTime(0);
    });

    const dialog = screen.getByRole("dialog");
    const modalBg = dialog.parentElement;
    expect(modalBg?.className).toContain("modal-bg");
    const focusBefore = document.activeElement;
    expect(focusBefore).not.toBe(document.body);

    act(() => {
      api.error("Erro com modal aberto.");
    });

    const alert = screen.getByRole("alert");
    expect(modalBg?.contains(alert)).toBe(true);
    expect(alert.parentElement?.className).toContain("snackbar-viewport--in-modal");
    // Aparecer não move o foco para dentro da notificação.
    expect(document.activeElement).toBe(focusBefore);

    const close = screen.getByRole("button", { name: "Fechar notificação" });
    act(() => {
      close.focus();
    });
    expect(document.activeElement).toBe(close);

    // Tab a partir do último controle (notificação) volta ao primeiro do modal.
    fireEvent.keyDown(close, { key: "Tab" });
    const firstInModal = screen.getByRole("button", { name: "Fechar" });
    expect(document.activeElement).toBe(firstInModal);

    // Shift+Tab a partir do primeiro alcança a notificação por último.
    fireEvent.keyDown(firstInModal, { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(close);

    // Esc continua fechando o modal (comportamento preservado).
    fireEvent.keyDown(close, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    // Sem modal, a notificação volta para o portal do corpo.
    expect(document.body.contains(screen.getByRole("alert"))).toBe(true);
    expect(screen.getByRole("alert").parentElement?.parentElement).toBe(
      document.body,
    );
  });
});
