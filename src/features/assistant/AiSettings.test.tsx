// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import AiSettings from "./AiSettings";
import { SnackbarProvider } from "../../components/Snackbar";

afterEach(cleanup);

function renderAiSettings(call: any) {
  return render(
    <SnackbarProvider>
      <AiSettings call={call} />
    </SnackbarProvider>,
  );
}

const PRESETS = [
  {
    id: "opencode",
    name: "OpenCode Go",
    protocol: "openai",
    baseUrl: "https://opencode.ai/inference/go/openai/v1",
    model: "deepseek-v4.1-flash",
    requiresKey: true,
    local: false,
    note: "Padrão.",
  },
  {
    id: "openai",
    name: "OpenAI",
    protocol: "openai",
    baseUrl: "https://api.openai.com/v1",
    model: "gpt-4.1-mini",
    requiresKey: true,
    local: false,
    note: "OpenAI.",
  },
  {
    id: "ollama",
    name: "Ollama (local)",
    protocol: "ollama",
    baseUrl: "http://127.0.0.1:11434",
    model: "llama3.1",
    requiresKey: false,
    local: true,
    note: "Local.",
  },
  {
    id: "deepseek",
    name: "DeepSeek",
    protocol: "openai",
    baseUrl: "https://api.deepseek.com/v1",
    model: "deepseek-chat",
    requiresKey: true,
    local: false,
    note: "DeepSeek.",
  },
];

const ACTIVITIES = [
  { id: "categorization", label: "Categorização", description: "Classificação." },
  { id: "chat_simple", label: "Conversa simples", description: "Assistente." },
  {
    id: "investment_analysis",
    label: "Análise de investimentos",
    description: "Carteira.",
  },
  {
    id: "complex_planning",
    label: "Planejamento complexo",
    description: "Simulações.",
  },
  {
    id: "sensitive_data",
    label: "Dados sensíveis",
    description: "Sensível.",
  },
];

function payload(overrides: Record<string, any> = {}) {
  return {
    settings: {
      provider: "opencode",
      protocol: "openai",
      baseUrl: "https://opencode.ai/inference/go/openai/v1",
      model: "deepseek-v4.1-flash",
      privacyMode: "pseudonymized",
      temperature: 0.2,
      maxTokens: 900,
      monthlyLimitUsd: 10,
      allowedTools: null,
      activityModels: null,
      fallback: null,
      pricingOverrides: null,
      reportSchedule: null,
      ...(overrides.settings || {}),
    },
    hasKey: overrides.hasKey ?? true,
    presets: PRESETS,
    privacyModes: [
      { id: "local", label: "Local", description: "Loopback." },
      { id: "aggregate", label: "Agregado", description: "Totais." },
      {
        id: "pseudonymized",
        label: "Pseudonimizado",
        description: "Tokens locais.",
      },
      { id: "custom", label: "Personalizado", description: "Escolha." },
      { id: "disabled", label: "Desativado", description: "Desligado." },
    ],
    tools: [{ name: "get_financial_overview", description: "Resumo." }],
    monthlyUsage: overrides.monthlyUsage ?? {
      month: "2026-01",
      calls: 3,
      inputTokens: 1200,
      outputTokens: 300,
      costUsdMicros: 900000,
      costUsd: 0.9,
      estimatedCalls: 0,
      limitUsd: 10,
      blocked: false,
    },
    keyStore: overrides.keyStore ?? {
      available: true,
      backend: "secret-service",
      persistent: true,
      warning: null,
    },
    keys: overrides.keys ?? {},
    activities: ACTIVITIES,
    reportSchedule: overrides.reportSchedule ?? {
      enabled: false,
      frequency: "monthly",
      dayOfMonth: 1,
    },
  };
}

function baseCall(overrides: Record<string, any> = {}) {
  return vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd in overrides) {
      const handler = overrides[cmd];
      return typeof handler === "function" ? handler(args) : handler;
    }
    switch (cmd) {
      case "ai_settings":
        return (overrides.payload as any)?.() ?? payload();
      case "ai_save_settings":
        return payload({
          settings: { ...(args?.settings as object) },
          monthlyUsage: (overrides.monthlyUsage as any)?.(),
          reportSchedule: (args?.settings as any)?.reportSchedule,
        });
      case "ai_clear_key":
        return payload({ hasKey: false });
      default:
        return null;
    }
  });
}

describe("Configurações de IA (Fase 6C)", () => {
  it("exibe consumo do mês com bloqueio e aumenta o limite ao salvar", async () => {
    const call = baseCall({
      payload: () =>
        payload({
          monthlyUsage: {
            month: "2026-01",
            calls: 12,
            inputTokens: 50000,
            outputTokens: 8000,
            costUsdMicros: 12_500_000,
            costUsd: 12.5,
            estimatedCalls: 2,
            limitUsd: 10,
            blocked: true,
          },
        }),
    });
    const { container } = renderAiSettings(call);
    await screen.findByLabelText("Provedor");

    expect(await screen.findByText("Janeiro de 2026")).toBeTruthy();
    expect(container.textContent).toContain("50.000");
    expect(container.textContent).toContain("Limite mensal de IA atingido");
    expect(screen.getByRole("progressbar")).toBeTruthy();
    expect(
      screen.getByText(/tokens estimados e\/ou preço desconhecido/),
    ).toBeTruthy();

    fireEvent.change(screen.getByLabelText("Limite mensal (USD)"), {
      target: { value: "25" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "Salvar configurações" }),
    );
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith(
        "ai_save_settings",
        expect.objectContaining({
          settings: expect.objectContaining({ monthlyLimitUsd: 25 }),
        }),
      ),
    );
  });

  it("avisa cofre indisponível, salva a chave e esquece a chave", async () => {
    const call = baseCall({
      payload: () =>
        payload({
          keyStore: {
            available: false,
            backend: "session-memory",
            persistent: false,
            warning: "Aviso de cofre simulado indisponível.",
          },
        }),
    });
    renderAiSettings(call);
    await screen.findByLabelText("Provedor");
    expect(
      await screen.findByText("Aviso de cofre simulado indisponível."),
    ).toBeTruthy();
    expect(screen.getByText(/memória desta sessão/)).toBeTruthy();

    fireEvent.change(screen.getByLabelText("Chave de API"), {
      target: { value: "chave-do-cofre" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "Salvar configurações" }),
    );
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith(
        "ai_save_settings",
        expect.objectContaining({ apiKey: "chave-do-cofre" }),
      ),
    );
    // A fila global mostra um aviso por vez: dispensa o de salvar para o
    // de esquecer a chave aparecer em seguida.
    await screen.findByText("Configurações de IA salvas.");
    fireEvent.click(
      screen.getByRole("button", { name: "Fechar notificação" }),
    );
    await waitFor(() =>
      expect(screen.queryByText("Configurações de IA salvas.")).toBeNull(),
    );

    fireEvent.click(screen.getByRole("button", { name: "Esquecer chave" }));
    await waitFor(() => expect(call).toHaveBeenCalledWith("ai_clear_key"));
    expect(
      await screen.findByText(/Chave esquecida: removida do cofre/),
    ).toBeTruthy();
  });

  it("roteia modelo por atividade, força local em dados sensíveis e preserva preços", async () => {
    const pricing = [
      {
        provider: "openrouter",
        model: "x/y",
        inputUsdPerMillion: 1,
        outputUsdPerMillion: 2,
      },
    ];
    const call = baseCall({
      payload: () =>
        payload({
          settings: {
            activityModels: {
              categorization: {
                provider: "deepseek",
                protocol: "openai",
                baseUrl: "https://api.deepseek.com/v1",
                model: "deepseek-chat",
              },
            },
            pricingOverrides: pricing,
          },
        }),
    });
    renderAiSettings(call);
    await screen.findByRole("combobox", { name: "Provedor" });

    const categoryModel = await screen.findByLabelText(
      "Categorização — modelo",
    );
    expect((categoryModel as HTMLInputElement).value).toBe("deepseek-chat");
    expect(
      (
        screen.getByLabelText(
          "Configuração própria para Categorização",
        ) as HTMLInputElement
      ).checked,
    ).toBe(true);
    fireEvent.change(categoryModel, {
      target: { value: "deepseek-reasoner" },
    });

    fireEvent.click(
      screen.getByLabelText("Configuração própria para Dados sensíveis"),
    );
    fireEvent.change(screen.getByLabelText("Dados sensíveis — provedor"), {
      target: { value: "ollama" },
    });
    expect(
      (
        screen.getByLabelText(
          "Dados sensíveis — URL base",
        ) as HTMLInputElement
      ).value,
    ).toContain("127.0.0.1");
    fireEvent.click(
      screen.getByLabelText("Dados sensíveis — exigir provedor local"),
    );

    fireEvent.click(
      screen.getByRole("button", { name: "Salvar configurações" }),
    );
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith(
        "ai_save_settings",
        expect.objectContaining({
          settings: expect.objectContaining({
            activityModels: expect.objectContaining({
              categorization: expect.objectContaining({
                model: "deepseek-reasoner",
              }),
              sensitive_data: expect.objectContaining({
                provider: "ollama",
                localOnly: true,
              }),
            }),
            pricingOverrides: pricing,
          }),
        }),
      ),
    );
    const savedArgs = call.mock.calls.find(
      ([cmd]) => cmd === "ai_save_settings",
    )?.[1] as any;
    expect(savedArgs.settings.activityModels.chat_simple).toBeUndefined();
  });

  it("configura fallback com chave própria e permite limpar", async () => {
    const call = baseCall();
    renderAiSettings(call);
    await screen.findByLabelText("Provedor");

    fireEvent.click(
      screen.getByLabelText("Ativar fallback em falha transitória"),
    );
    fireEvent.change(screen.getByLabelText("Fallback — provedor"), {
      target: { value: "ollama" },
    });
    fireEvent.change(screen.getByLabelText("Fallback — chave de API"), {
      target: { value: "chave-fallback" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "Salvar configurações" }),
    );
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith(
        "ai_save_settings",
        expect.objectContaining({
          apiKeys: { fallback: "chave-fallback" },
          settings: expect.objectContaining({
            fallback: expect.objectContaining({
              provider: "ollama",
              protocol: "ollama",
              temperature: null,
            }),
          }),
        }),
      ),
    );

    fireEvent.click(screen.getByRole("button", { name: "Limpar fallback" }));
    fireEvent.click(
      screen.getByRole("button", { name: "Salvar configurações" }),
    );
    await waitFor(() => {
      const saves = call.mock.calls.filter(
        ([cmd]) => cmd === "ai_save_settings",
      );
      expect((saves[saves.length - 1]?.[1] as any).settings.fallback).toBeNull();
    });
  });

  it("edita o agendamento mensal de relatórios (dia 1–28)", async () => {
    const call = baseCall();
    renderAiSettings(call);
    await screen.findByLabelText("Provedor");

    fireEvent.click(
      screen.getByLabelText("Ativar revisão mensal automática"),
    );
    fireEvent.change(screen.getByLabelText("Dia do relatório mensal"), {
      target: { value: "28" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "Salvar configurações" }),
    );
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith(
        "ai_save_settings",
        expect.objectContaining({
          settings: expect.objectContaining({
            reportSchedule: {
              enabled: true,
              frequency: "monthly",
              dayOfMonth: 28,
            },
          }),
        }),
      ),
    );
  });

  it("aplica preset DeepSeek e permite o protocolo OpenAI Responses", async () => {
    const call = baseCall();
    renderAiSettings(call);
    const provider = await screen.findByLabelText("Provedor");

    fireEvent.change(provider, { target: { value: "deepseek" } });
    expect(
      (screen.getByLabelText("URL base") as HTMLInputElement).value,
    ).toContain("api.deepseek.com");
    expect((screen.getByLabelText("Modelo") as HTMLInputElement).value).toBe(
      "deepseek-chat",
    );

    fireEvent.change(provider, { target: { value: "openai" } });
    expect(
      screen.getByRole("option", { name: "OpenAI Responses" }),
    ).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Protocolo"), {
      target: { value: "openai_responses" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "Salvar configurações" }),
    );
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith(
        "ai_save_settings",
        expect.objectContaining({
          settings: expect.objectContaining({
            provider: "openai",
            protocol: "openai_responses",
          }),
        }),
      ),
    );
  });

  it("testa a conexão com loading no botão e Snackbar global substituindo o erro pela mesma key", async () => {
    let attempts = 0;
    let release!: (value: any) => void;
    const call = baseCall({
      ai_test_connection: () => {
        attempts += 1;
        if (attempts === 1) {
          return new Promise<any>((resolve) => {
            release = resolve;
          });
        }
        return { ok: true, message: "Conexão OK" };
      },
    });
    const { container } = renderAiSettings(call);
    await screen.findByLabelText("Provedor");

    fireEvent.click(screen.getByRole("button", { name: "Testar conexão" }));
    const testingButton = screen.getByRole("button", {
      name: "Testando conexão...",
    });
    expect(testingButton).toHaveProperty("disabled", true);
    expect(screen.queryByText("Falha simulada de conexão")).toBeNull();

    release({ ok: false, message: "Falha simulada de conexão" });
    const errorText = await screen.findByText("Falha simulada de conexão");
    expect(errorText.closest(".snackbar--global")).toBeTruthy();
    expect(
      container.querySelector(".ai-settings")?.textContent,
    ).not.toContain("Falha simulada de conexão");

    fireEvent.click(screen.getByRole("button", { name: "Tentar novamente" }));
    expect(await screen.findByText("Conexão OK")).toBeTruthy();
    await waitFor(() =>
      expect(screen.queryByText("Falha simulada de conexão")).toBeNull(),
    );
    expect(document.querySelectorAll(".snackbar--global")).toHaveLength(1);
    expect(attempts).toBe(2);
  });

  it("salvar com falha mostra Snackbar global sem ecoar a chave digitada", async () => {
    const secret = "chave-super-secreta-123";
    const call = baseCall({
      ai_save_settings: () => {
        throw new Error(`backend falhou com ${secret}`);
      },
    });
    renderAiSettings(call);
    await screen.findByLabelText("Provedor");

    fireEvent.change(screen.getByLabelText("Chave de API"), {
      target: { value: secret },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "Salvar configurações" }),
    );

    const text = await screen.findByText(
      /backend falhou com \[chave oculta\]/,
    );
    const snackbarEl = text.closest(".snackbar--global");
    expect(snackbarEl).toBeTruthy();
    expect(snackbarEl?.textContent).not.toContain(secret);
  });
});
