// @vitest-environment jsdom
import React from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { AssistantDrawer } from "./AssistantDrawer";
import { cleanScreenContext } from "./useAssistantChat";
import { SnackbarProvider } from "../../components/Snackbar";

afterEach(cleanup);

function renderWithSnackbar(ui: React.ReactElement) {
  return render(<SnackbarProvider>{ui}</SnackbarProvider>);
}

function settingsPayload(overrides: Record<string, any> = {}) {
  return {
    settings: {
      provider: "opencode",
      protocol: "openai",
      baseUrl: "https://opencode.ai/inference/go/openai/v1",
      model: "glm-4.5",
      privacyMode: "pseudonymized",
      temperature: 0.2,
      maxTokens: 900,
      monthlyLimitUsd: 10,
      allowedTools: null,
      ...(overrides.settings || {}),
    },
    hasKey: overrides.hasKey ?? true,
    presets: [
      {
        id: "opencode",
        name: "OpenCode Go",
        protocol: "openai",
        baseUrl: "https://opencode.ai/inference/go/openai/v1",
        model: "glm-4.5",
        requiresKey: true,
        local: false,
        note: "Padrão.",
      },
    ],
    privacyModes: [
      { id: "pseudonymized", label: "Pseudonimizado", description: "Tokens." },
      { id: "disabled", label: "Desativado", description: "Desligado." },
    ],
    tools: [],
    monthlyUsage: overrides.monthlyUsage ?? {
      month: "2026-01",
      calls: 1,
      inputTokens: 10,
      outputTokens: 5,
      costUsdMicros: 100,
      costUsd: 0.0001,
      estimatedCalls: 0,
      limitUsd: 10,
      blocked: false,
    },
    keyStore: {
      available: true,
      backend: "secret-service",
      persistent: true,
      warning: null,
    },
    keys: {},
  };
}

const CONTEXT = {
  page: "Transações",
  month: "2026-01",
  filters: { account: "Conta principal" },
};

function baseCall(overrides: Record<string, any> = {}) {
  return vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd in overrides) {
      const handler = overrides[cmd];
      return typeof handler === "function" ? handler(args) : handler;
    }
    switch (cmd) {
      case "ai_settings":
        return settingsPayload();
      case "ai_list_conversations":
        return [
          {
            id: "c1",
            title: "Gastos de janeiro",
            updatedAt: "2026-01-02",
            messageCount: 2,
          },
        ];
      case "ai_get_conversation":
        return {
          id: "c1",
          title: "Gastos de janeiro",
          messages: [
            {
              id: "m1",
              role: "user",
              content: "Quanto gastei?",
              createdAt: "2026-01-01T10:00:00",
            },
            {
              id: "m2",
              role: "assistant",
              content: "Você gastou R$ 100 em janeiro.",
              createdAt: "2026-01-01T10:00:05",
              meta: { provider: "opencode", model: "glm-4.5" },
            },
          ],
        };
      case "ai_create_conversation":
        return {
          id: "c2",
          title: "Nova conversa",
          updatedAt: "2026-01-03",
          messageCount: 0,
        };
      default:
        return null;
    }
  });
}

async function openDrawer() {
  fireEvent.click(screen.getByRole("button", { name: "Abrir assistente IA" }));
  return screen.findByRole("dialog", { name: "Assistente IA contextual" });
}

describe("Assistente contextual (drawer)", () => {
  it("abre em qualquer tela, mostra o contexto e fecha com Esc devolvendo o foco", async () => {
    const call = baseCall();
    renderWithSnackbar(
      <AssistantDrawer call={call} context={CONTEXT} canUseAi />,
    );
    const button = screen.getByRole("button", {
      name: "Abrir assistente IA",
    });
    const dialog = await openDrawer();
    expect(dialog.textContent).toContain("Contexto atual: Transações");
    expect(dialog.textContent).toContain("Janeiro de 2026");
    expect(dialog.textContent).toContain("conta: Conta principal");

    fireEvent.keyDown(document, { key: "Escape" });
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).toBeNull(),
    );
    expect(document.activeElement).toBe(button);
  });

  it("compartilha conversas com a página e envia página/mês/filtro", async () => {
    let sent = false;
    const call = baseCall({
      ai_send_message: () => {
        sent = true;
        return {
          status: "completed",
          conversationId: "c2",
          message: {
            id: "m9",
            role: "assistant",
            content: "Nesta tela, você gastou R$ 42.",
            createdAt: "2026-01-03T10:00:00",
            meta: { provider: "opencode", model: "glm-4.5" },
          },
        };
      },
      ai_get_conversation: (args: any) =>
        sent
          ? {
              id: "c2",
              title: "Nova conversa",
              messages: [
                {
                  id: "m8",
                  role: "user",
                  content: "Quanto gastei nesta tela?",
                  createdAt: "2026-01-03T09:59:00",
                },
                {
                  id: "m9",
                  role: "assistant",
                  content: "Nesta tela, você gastou R$ 42.",
                  createdAt: "2026-01-03T10:00:00",
                  meta: { provider: "opencode", model: "glm-4.5" },
                },
              ],
            }
          : args?.id === "c1"
            ? {
                id: "c1",
                title: "Gastos de janeiro",
                messages: [
                  {
                    id: "m1",
                    role: "user",
                    content: "Quanto gastei?",
                    createdAt: "2026-01-01T10:00:00",
                  },
                  {
                    id: "m2",
                    role: "assistant",
                    content: "Você gastou R$ 100 em janeiro.",
                    createdAt: "2026-01-01T10:00:05",
                    meta: { provider: "opencode", model: "glm-4.5" },
                  },
                ],
              }
            : { id: "c2", title: "Nova conversa", messages: [] },
      ai_list_conversations: () => [
        {
          id: "c2",
          title: "Nova conversa",
          updatedAt: "2026-01-03",
          messageCount: 2,
        },
        {
          id: "c1",
          title: "Gastos de janeiro",
          updatedAt: "2026-01-02",
          messageCount: 2,
        },
      ],
    });
    renderWithSnackbar(<AssistantDrawer call={call} context={CONTEXT} canUseAi />);
    await openDrawer();
    await screen.findByLabelText("Mensagem para o assistente");

    // Conversa criada na página Assistente IA aparece no drawer.
    fireEvent.change(screen.getByLabelText("Conversa"), {
      target: { value: "c1" },
    });
    expect(
      await screen.findByText("Você gastou R$ 100 em janeiro."),
    ).toBeTruthy();
    expect(call).toHaveBeenCalledWith("ai_get_conversation", { id: "c1" });

    fireEvent.click(screen.getByRole("button", { name: "Nova conversa" }));
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("ai_create_conversation"),
    );
    fireEvent.change(screen.getByLabelText("Mensagem para o assistente"), {
      target: { value: "Quanto gastei nesta tela?" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Enviar" }));

    expect(
      await screen.findByText("Nesta tela, você gastou R$ 42."),
    ).toBeTruthy();
    expect(call).toHaveBeenCalledWith("ai_send_message", {
      conversationId: "c2",
      text: "Quanto gastei nesta tela?",
      context: {
        page: "Transações",
        month: "2026-01",
        filters: { account: "Conta principal" },
      },
    });
  });

  it("não aparece para perfil sem o módulo ai nem na página do Assistente", async () => {
    const call = baseCall();
    const { unmount } = renderWithSnackbar(
      <AssistantDrawer call={call} context={CONTEXT} canUseAi={false} />,
    );
    expect(
      screen.queryByRole("button", { name: "Abrir assistente IA" }),
    ).toBeNull();
    unmount();
    renderWithSnackbar(
      <AssistantDrawer
        call={call}
        context={CONTEXT}
        canUseAi
        hiddenOnCurrentPage
      />,
    );
    expect(
      screen.queryByRole("button", { name: "Abrir assistente IA" }),
    ).toBeNull();
  });

  it("avisa limite mensal bloqueado e desabilita o envio", async () => {
    const call = baseCall({
      ai_settings: () =>
        settingsPayload({
          monthlyUsage: {
            month: "2026-01",
            calls: 99,
            inputTokens: 1,
            outputTokens: 1,
            costUsdMicros: 10_000_000,
            costUsd: 10,
            estimatedCalls: 0,
            limitUsd: 10,
            blocked: true,
          },
        }),
    });
    renderWithSnackbar(<AssistantDrawer call={call} context={CONTEXT} canUseAi />);
    await openDrawer();
    expect(
      await screen.findByText(/Limite mensal de IA atingido/),
    ).toBeTruthy();
    expect(
      screen.getByLabelText("Mensagem para o assistente"),
    ).toHaveProperty("disabled", true);
  });

  it("pede aprovação inline antes do envio externo e conclui ao aprovar", async () => {
    let approved = false;
    const call = baseCall({
      ai_send_message: () => ({
        status: "approval_required",
        conversationId: "c2",
        approval: {
          id: "ap1",
          provider: "OpenCode Go",
          protocol: "openai",
          host: "opencode.ai",
          model: "glm-4.5",
          privacyMode: "pseudonymized",
          preview: JSON.stringify({ page: "Transações", total: 4200 }),
          payload: { page: "Transações", total: 4200 },
        },
      }),
      ai_approve: () => {
        approved = true;
        return {
          status: "completed",
          conversationId: "c2",
          message: {
            id: "m10",
            role: "assistant",
            content: "Resposta aprovada no drawer.",
            createdAt: "2026-01-03T10:00:00",
            meta: { provider: "opencode", model: "glm-4.5" },
          },
        };
      },
      ai_get_conversation: () =>
        approved
          ? {
              id: "c2",
              title: "Nova conversa",
              messages: [
                {
                  id: "m10",
                  role: "assistant",
                  content: "Resposta aprovada no drawer.",
                  createdAt: "2026-01-03T10:00:00",
                  meta: { provider: "opencode", model: "glm-4.5" },
                },
              ],
            }
          : { id: "c2", title: "Nova conversa", messages: [] },
      ai_list_conversations: () => [
        {
          id: "c2",
          title: "Nova conversa",
          updatedAt: "2026-01-03",
          messageCount: 2,
        },
      ],
    });
    renderWithSnackbar(<AssistantDrawer call={call} context={CONTEXT} canUseAi />);
    await openDrawer();
    fireEvent.click(
      await screen.findByRole("button", { name: "Nova conversa" }),
    );
    fireEvent.change(screen.getByLabelText("Mensagem para o assistente"), {
      target: { value: "Pergunta externa" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Enviar" }));

    const approval = await screen.findByLabelText(
      "Aprovação de envio ao provedor",
    );
    expect(approval.textContent).toContain("opencode.ai");
    expect(approval.textContent).toContain("4200");
    expect(call.mock.calls.some(([cmd]) => cmd === "ai_approve")).toBe(false);

    fireEvent.click(screen.getByRole("button", { name: "Aprovar envio" }));
    expect(
      await screen.findByText("Resposta aprovada no drawer."),
    ).toBeTruthy();
    expect(call).toHaveBeenCalledWith("ai_approve", { approvalId: "ap1" });
  });

  it("abre controlado com pergunta pré-preenchida (Explicar com IA) sem enviar sozinho", async () => {
    let sentArgs: any = null;
    const call = baseCall({
      ai_send_message: (args: any) => {
        sentArgs = args;
        return {
          status: "completed",
          conversationId: "c2",
          message: {
            id: "m11",
            role: "assistant",
            content: "Explicação do relatório.",
            createdAt: "2026-01-03T10:00:00",
            meta: { provider: "opencode", model: "glm-4.5" },
          },
        };
      },
      ai_create_conversation: () => ({
        id: "c2",
        title: "Nova conversa",
        updatedAt: "2026-01-03",
        messageCount: 0,
      }),
      ai_get_conversation: () =>
        sentArgs
          ? {
              id: "c2",
              title: "Nova conversa",
              messages: [
                {
                  id: "m8",
                  role: "user",
                  content: sentArgs.text,
                  createdAt: "2026-01-03T09:59:00",
                },
                {
                  id: "m11",
                  role: "assistant",
                  content: "Explicação do relatório.",
                  createdAt: "2026-01-03T10:00:00",
                  meta: { provider: "opencode", model: "glm-4.5" },
                },
              ],
            }
          : { id: "c2", title: "Nova conversa", messages: [] },
      ai_list_conversations: () => [
        {
          id: "c2",
          title: "Nova conversa",
          updatedAt: "2026-01-03",
          messageCount: 2,
        },
      ],
    });
    const onOpenChange = vi.fn();
    renderWithSnackbar(
      <AssistantDrawer
        call={call}
        context={{
          page: "Relatórios proativos",
          section: "Orçamento excedido",
          month: "2026-01",
          filters: { category: "Alimentação" },
        }}
        canUseAi
        open
        onOpenChange={onOpenChange}
        initialDraft="Explique a afirmação: Orçamento excedido — Alimentação."
        initialDraftNonce={7}
      />,
    );
    await screen.findByRole("dialog", { name: "Assistente IA contextual" });
    const textarea = (await screen.findByLabelText(
      "Mensagem para o assistente",
    )) as HTMLTextAreaElement;
    await waitFor(() =>
      expect(textarea.value).toContain("Explique a afirmação"),
    );
    expect(sentArgs).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Enviar" }));
    expect(await screen.findByText("Explicação do relatório.")).toBeTruthy();
    expect(sentArgs).toMatchObject({
      text: "Explique a afirmação: Orçamento excedido — Alimentação.",
      context: {
        page: "Relatórios proativos",
        month: "2026-01",
        filters: { category: "Alimentação" },
      },
    });
  });

  it("limpa o contexto antes do envio (mês inválido e filtros fora da lista caem)", () => {
    expect(
      cleanScreenContext({
        page: "  Transações\ncom quebra ",
        month: "2026-13",
        filters: { account: " Conta X ", evil: "segredo" } as any,
      }),
    ).toEqual({
      page: "Transações com quebra",
      filters: { account: "Conta X" },
    });
    expect(cleanScreenContext({ month: "abc" })).toBeNull();
    expect(cleanScreenContext(null)).toBeNull();
  });
});
