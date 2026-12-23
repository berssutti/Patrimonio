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
import AssistantPage from "./Assistant";
import AiSettings from "./AiSettings";
import { SnackbarProvider } from "../../components/Snackbar";

afterEach(cleanup);

function renderWithSnackbar(ui: React.ReactElement) {
  return render(<SnackbarProvider>{ui}</SnackbarProvider>);
}

function settingsPayload(overrides: Record<string, any> = {}) {
  const settings = {
    provider: "opencode",
    protocol: "openai",
    baseUrl: "https://opencode.ai/zen/go/v1",
    model: "glm-4.5",
    privacyMode: "aggregate",
    temperature: 0.2,
    maxTokens: 1024,
    monthlyLimitUsd: 10,
    allowedTools: null,
    ...(overrides.settings || {}),
  };
  return {
    settings,
    hasKey: overrides.hasKey ?? true,
    presets: [
      {
        id: "opencode",
        name: "OpenCode Go",
        protocol: "openai",
        baseUrl: "https://opencode.ai/zen/go/v1",
        model: "glm-4.5",
        requiresKey: true,
        local: false,
        note: "Padrão do Patrimônio.",
      },
      {
        id: "ollama",
        name: "Ollama (local)",
        protocol: "ollama",
        baseUrl: "http://127.0.0.1:11434",
        model: "llama3.1",
        requiresKey: false,
        local: true,
        note: "Modelo local.",
      },
    ],
    privacyModes: [
      {
        id: "local",
        label: "Local",
        description: "Somente loopback.",
      },
      {
        id: "aggregate",
        label: "Agregado",
        description: "Apenas totais agregados.",
      },
      {
        id: "custom",
        label: "Personalizado",
        description: "Escolha as ferramentas permitidas.",
      },
      {
        id: "disabled",
        label: "Desativado",
        description: "Assistente indisponível.",
      },
    ],
    tools: [
      { name: "get_spending_by_category", description: "Gastos por categoria" },
      { name: "get_portfolio_summary", description: "Resumo da carteira" },
    ],
  };
}

const summary = {
  id: "c1",
  title: "Gastos de janeiro",
  updatedAt: "2026-01-02",
  messageCount: 2,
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
        return [summary];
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
              meta: {
                provider: "opencode",
                model: "glm-4.5",
                toolRuns: [
                  {
                    id: "t1",
                    tool: "get_spending_by_category",
                    args: { month: "2026-01" },
                    result: { total: 10000 },
                    createdAt: "2026-01-01T10:00:04",
                  },
                ],
              },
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

describe("Assistente financeiro", () => {
  it("carrega configurações e conversas e mostra mensagens com fontes", async () => {
    const call = baseCall();
    renderWithSnackbar(<AssistantPage call={call} />);

    expect(
      await screen.findByRole("heading", { name: "Assistente financeiro" }),
    ).toBeTruthy();
    expect(await screen.findByText("Gastos de janeiro")).toBeTruthy();
    expect(screen.getByText(/Privacidade: Agregado/)).toBeTruthy();
    expect(call).toHaveBeenCalledWith("ai_settings");
    expect(call).toHaveBeenCalledWith("ai_list_conversations");

    fireEvent.click(
      screen.getByRole("button", { name: "Abrir conversa Gastos de janeiro" }),
    );
    expect(
      await screen.findByText("Você gastou R$ 100 em janeiro."),
    ).toBeTruthy();
    expect(screen.getByText("Fontes e cálculos")).toBeTruthy();
    expect(screen.getByText(/get_spending_by_category/)).toBeTruthy();
  });

  it("envia mensagem em conversa nova e recarrega a conversa do backend", async () => {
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
            content: "Sua carteira está em R$ 1.000.",
            createdAt: "2026-01-03T10:00:00",
            meta: { provider: "opencode", model: "glm-4.5" },
          },
        };
      },
      ai_get_conversation: () =>
        sent
          ? {
              id: "c2",
              title: "Nova conversa",
              messages: [
                {
                  id: "m8",
                  role: "user",
                  content: "Como está minha carteira?",
                  createdAt: "2026-01-03T09:59:00",
                },
                {
                  id: "m9",
                  role: "assistant",
                  content: "Sua carteira está em R$ 1.000.",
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
    renderWithSnackbar(<AssistantPage call={call} />);
    await screen.findByRole("button", { name: "Nova conversa" });

    fireEvent.click(screen.getByRole("button", { name: "Nova conversa" }));
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("ai_create_conversation"),
    );

    fireEvent.change(screen.getByLabelText("Mensagem para o assistente"), {
      target: { value: "Como está minha carteira?" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Enviar" }));

    expect(
      await screen.findByText("Sua carteira está em R$ 1.000."),
    ).toBeTruthy();
    expect(call).toHaveBeenCalledWith("ai_send_message", {
      conversationId: "c2",
      text: "Como está minha carteira?",
    });
    expect(call).toHaveBeenCalledWith("ai_get_conversation", { id: "c2" });
  });

  it("exige aprovação antes do envio externo e conclui após aprovar", async () => {
    let approved = false;
    const approval = {
      id: "ap1",
      provider: "OpenCode Go",
      protocol: "openai",
      host: "opencode.ai",
      model: "glm-4.5",
      privacyMode: "aggregate",
      preview: JSON.stringify({ prompt: "pergunta agregada", total: 123 }),
      payload: { prompt: "pergunta agregada", total: 123 },
    };
    const call = baseCall({
      ai_send_message: () => ({
        status: "approval_required",
        conversationId: "c2",
        approval,
      }),
      ai_approve: () => {
        approved = true;
        return {
          status: "completed",
          conversationId: "c2",
          message: {
            id: "m10",
            role: "assistant",
            content: "Resposta aprovada e recebida.",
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
                  id: "m8",
                  role: "user",
                  content: "Pergunta externa",
                  createdAt: "2026-01-03T09:59:00",
                },
                {
                  id: "m10",
                  role: "assistant",
                  content: "Resposta aprovada e recebida.",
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
    renderWithSnackbar(<AssistantPage call={call} />);
    await screen.findByRole("button", { name: "Nova conversa" });

    fireEvent.click(screen.getByRole("button", { name: "Nova conversa" }));
    fireEvent.change(screen.getByLabelText("Mensagem para o assistente"), {
      target: { value: "Pergunta externa" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Enviar" }));

    const dialog = await screen.findByRole("dialog");
    expect(dialog.textContent).toContain("opencode.ai");
    expect(dialog.textContent).toContain("OpenCode Go");
    expect(dialog.textContent).toContain("glm-4.5");
    expect(dialog.querySelector("pre")?.textContent).toContain(
      "pergunta agregada",
    );
    expect(call.mock.calls.some(([cmd]) => cmd === "ai_approve")).toBe(false);

    fireEvent.click(screen.getByRole("button", { name: "Aprovar envio" }));

    expect(
      await screen.findByText("Resposta aprovada e recebida."),
    ).toBeTruthy();
    expect(call).toHaveBeenCalledWith("ai_approve", { approvalId: "ap1" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("cancela o envio pela modal de aprovação", async () => {
    const call = baseCall({
      ai_send_message: () => ({
        status: "approval_required",
        conversationId: "c2",
        approval: {
          id: "ap2",
          provider: "OpenCode Go",
          protocol: "openai",
          host: "opencode.ai",
          model: "glm-4.5",
          privacyMode: "aggregate",
          preview: "{}",
          payload: {},
        },
      }),
      ai_get_conversation: () => ({
        id: "c2",
        title: "Nova conversa",
        messages: [],
      }),
    });
    renderWithSnackbar(<AssistantPage call={call} />);
    await screen.findByText("Gastos de janeiro");

    fireEvent.click(screen.getByRole("button", { name: "Nova conversa" }));
    fireEvent.change(screen.getByLabelText("Mensagem para o assistente"), {
      target: { value: "Não envie ainda" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Enviar" }));

    await screen.findByRole("dialog");
    fireEvent.click(screen.getByRole("button", { name: "Cancelar envio" }));

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("ai_cancel", { approvalId: "ap2" }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("mostra estado desativado sem derrubar o app", async () => {
    const call = baseCall({
      ai_settings: () =>
        settingsPayload({ settings: { privacyMode: "disabled" } }),
    });
    renderWithSnackbar(<AssistantPage call={call} />);

    expect(
      await screen.findByText(/Inteligência artificial desativada/),
    ).toBeTruthy();
    expect(screen.getByText(/continua funcionando/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Enviar" })).toBeNull();
  });

  it("orienta configurar a chave quando o provedor a exige e ela falta", async () => {
    const call = baseCall({
      ai_settings: () => settingsPayload({ hasKey: false }),
    });
    renderWithSnackbar(<AssistantPage call={call} />);

    expect(
      await screen.findByText(/Configurações > Inteligência artificial/),
    ).toBeTruthy();
  });

  it("excluir conversa mostra Snackbar global de sucesso", async () => {
    const call = baseCall();
    renderWithSnackbar(<AssistantPage call={call} />);
    await screen.findByText("Gastos de janeiro");

    fireEvent.click(
      screen.getByRole("button", {
        name: "Excluir conversa Gastos de janeiro",
      }),
    );

    const text = await screen.findByText("Conversa excluída.");
    expect(text.closest(".snackbar--global")).toBeTruthy();
    await waitFor(() =>
      expect(screen.queryByText("Gastos de janeiro")).toBeNull(),
    );
  });

  it("erro ao abrir conversa vira Alert contextual com retry", async () => {
    let attempts = 0;
    const call = baseCall({
      ai_get_conversation: () => {
        attempts += 1;
        if (attempts === 1) throw new Error("conversa não carregou");
        return {
          id: "c1",
          title: "Gastos de janeiro",
          messages: [
            {
              id: "m2",
              role: "assistant",
              content: "Você gastou R$ 100 em janeiro.",
              createdAt: "2026-01-01T10:00:05",
            },
          ],
        };
      },
    });
    renderWithSnackbar(<AssistantPage call={call} />);
    await screen.findByText("Gastos de janeiro");

    fireEvent.click(
      screen.getByRole("button", { name: "Abrir conversa Gastos de janeiro" }),
    );
    const alertEl = await screen.findByRole("alert");
    expect(alertEl.textContent).toContain("conversa não carregou");
    expect(alertEl.closest(".ai-chat")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Tentar novamente" }));
    expect(
      await screen.findByText("Você gastou R$ 100 em janeiro."),
    ).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("falha ao aprovar vira Snackbar global e o retry conclui", async () => {
    let approveAttempts = 0;
    let approved = false;
    const call = baseCall({
      ai_send_message: () => ({
        status: "approval_required",
        conversationId: "c2",
        approval: {
          id: "ap-fail",
          provider: "OpenCode Go",
          protocol: "openai",
          host: "opencode.ai",
          model: "glm-4.5",
          privacyMode: "aggregate",
          preview: "{}",
          payload: {},
        },
      }),
      ai_approve: () => {
        approveAttempts += 1;
        if (approveAttempts === 1) {
          throw new Error("Provedor recusou o envio");
        }
        approved = true;
        return {
          status: "completed",
          conversationId: "c2",
          message: {
            id: "m11",
            role: "assistant",
            content: "Resposta após retry.",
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
                  id: "m11",
                  role: "assistant",
                  content: "Resposta após retry.",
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
          messageCount: 1,
        },
      ],
    });
    renderWithSnackbar(<AssistantPage call={call} />);
    await screen.findByRole("button", { name: "Nova conversa" });

    fireEvent.click(screen.getByRole("button", { name: "Nova conversa" }));
    fireEvent.change(screen.getByLabelText("Mensagem para o assistente"), {
      target: { value: "Pergunta externa" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Enviar" }));
    await screen.findByRole("dialog");

    fireEvent.click(screen.getByRole("button", { name: "Aprovar envio" }));
    const errorText = await screen.findByText("Provedor recusou o envio");
    expect(errorText.closest(".snackbar--global")).toBeTruthy();
    expect(screen.getByRole("dialog")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Tentar novamente" }));
    expect(await screen.findByText("Resposta após retry.")).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });
});

describe("Configurações de IA", () => {
  it("aplica preset ao trocar o provedor e salva com a chave da sessão", async () => {
    const call = baseCall({
      ai_save_settings: (args: any) =>
        settingsPayload({
          settings: { ...args.settings },
          hasKey: true,
        }),
    });
    renderWithSnackbar(<AiSettings call={call} />);

    const provider = await screen.findByLabelText("Provedor");
    expect(provider).toBeTruthy();
    fireEvent.change(provider, { target: { value: "ollama" } });
    expect(
      (screen.getByLabelText("URL base") as HTMLInputElement).value,
    ).toContain("127.0.0.1");
    expect((screen.getByLabelText("Modelo") as HTMLInputElement).value).toBe(
      "llama3.1",
    );

    fireEvent.change(screen.getByLabelText("Chave de API"), {
      target: { value: "segredo-da-sessao" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "Salvar configurações" }),
    );

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith(
        "ai_save_settings",
        expect.objectContaining({
          apiKey: "segredo-da-sessao",
          settings: expect.objectContaining({
            provider: "ollama",
            protocol: "ollama",
          }),
        }),
      ),
    );
    expect(await screen.findByText("Configurações de IA salvas.")).toBeTruthy();
  });

  it("testa a conexão e limpa a chave da sessão", async () => {
    const call = baseCall({
      ai_test_connection: () => ({ ok: true, message: "Conexão OK" }),
    });
    renderWithSnackbar(<AiSettings call={call} />);
    await screen.findByLabelText("Provedor");

    fireEvent.click(screen.getByRole("button", { name: "Testar conexão" }));
    expect(await screen.findByText("Conexão OK")).toBeTruthy();
    expect(call).toHaveBeenCalledWith(
      "ai_test_connection",
      expect.objectContaining({
        settings: expect.objectContaining({ provider: "opencode" }),
      }),
    );
    // Um aviso global visível por vez: dispensa o de conexão para o de
    // esquecer a chave aparecer em seguida.
    fireEvent.click(
      screen.getByRole("button", { name: "Fechar notificação" }),
    );
    await waitFor(() =>
      expect(screen.queryByText("Conexão OK")).toBeNull(),
    );

    fireEvent.click(screen.getByRole("button", { name: "Esquecer chave" }));
    await waitFor(() => expect(call).toHaveBeenCalledWith("ai_clear_key"));
    expect(
      await screen.findByText(/Chave esquecida: removida do cofre/),
    ).toBeTruthy();
    expect(screen.getByText("Sem chave nesta sessão")).toBeTruthy();
  });

  it("permite escolher ferramentas apenas no modo personalizado", async () => {
    const call = baseCall({
      ai_save_settings: (args: any) =>
        settingsPayload({ settings: args.settings }),
    });
    renderWithSnackbar(<AiSettings call={call} />);
    await screen.findByLabelText("Provedor");

    fireEvent.click(screen.getByLabelText("Personalizado"));
    expect(await screen.findByLabelText("get_portfolio_summary")).toBeTruthy();

    fireEvent.click(screen.getByLabelText("get_portfolio_summary"));
    fireEvent.click(
      screen.getByRole("button", { name: "Salvar configurações" }),
    );

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith(
        "ai_save_settings",
        expect.objectContaining({
          settings: expect.objectContaining({
            privacyMode: "custom",
            allowedTools: ["get_spending_by_category"],
          }),
        }),
      ),
    );
  });
});
