// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import App from "../src/App";

let exists = false;
let locked = true;
let password = "";
let state: any;
let calls: any[] = [];
let reports: any[] = [];

const SCHEDULE = { enabled: true, frequency: "monthly", dayOfMonth: 5 };

function unreadCount() {
  return reports.filter((r) => !r.readAt).length;
}

vi.mock("../src/api", () => ({
  call: async (command: string, args: any) => {
    calls.push({ command, args });
    if (command === "status") return { exists, locked };
    if (command === "create") {
      exists = true;
      locked = false;
      password = args.password;
      return state;
    }
    if (command === "unlock") {
      if (args.password !== password) throw Error("Senha incorreta");
      locked = false;
      return state;
    }
    if (command === "lock") {
      locked = true;
      return;
    }
    if (command === "execute") {
      return structuredClone(state);
    }
    if (command === "ai_ensure_due_reports") {
      return {
        generated: [],
        generatedCount: 0,
        duePeriod: null,
        unreadCount: unreadCount(),
        schedule: SCHEDULE,
      };
    }
    if (command === "ai_list_reports") {
      return {
        reports: structuredClone(reports),
        unreadCount: unreadCount(),
        schedule: SCHEDULE,
      };
    }
    if (command === "ai_get_report") {
      const found = reports.find((r) => r.id === args?.id);
      if (!found) throw Error("Relatório não encontrado");
      return structuredClone(found);
    }
    if (command === "ai_mark_report_read") {
      const found = reports.find((r) => r.id === args?.id);
      if (found) found.readAt = "2026-02-06T10:00:00";
      return { id: args?.id, read: true, unreadCount: unreadCount() };
    }
    if (command === "ai_settings") {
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
        },
        hasKey: true,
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
        ],
        tools: [],
        monthlyUsage: {
          month: "2026-02",
          calls: 0,
          inputTokens: 0,
          outputTokens: 0,
          costUsdMicros: 0,
          costUsd: 0,
          estimatedCalls: 0,
          limitUsd: 10,
          blocked: false,
        },
      };
    }
    if (command === "ai_list_conversations") return [];
    return null;
  },
}));
vi.mock("../src/features/Evolution", () => ({ default: () => null }));

beforeEach(() => {
  localStorage.clear();
  exists = false;
  locked = true;
  password = "";
  calls = [];
  reports = [
    {
      id: "r2",
      type: "monthly_review",
      period: "2026-01",
      content:
        "Revisão mensal — 2026-01\nReceitas: R$ 5.000,00 · Despesas: R$ 1.500,00 · Economia: R$ 3.500,00\n- Orçamento de Alimentação excedido em R$ 50,00.",
      evidence: [
        {
          kind: "budget_over",
          month: "2026-01",
          label: "Alimentação",
          valueCents: 5000,
          valueBrl: "R$ 50,00",
          categoryId: "food",
          goalId: null,
          id: "food",
          detail: { plannedCents: 10000, actualCents: 15000, overCents: 5000 },
        },
      ],
      createdAt: "2026-02-05T10:00:00",
      readAt: null,
    },
  ];
  state = {
    name: "Família Silva",
    accounts: [{ id: "a1", name: "Conta principal", type: "checking", currency: "BRL" }],
    transactions: [],
    categories: [{ id: "food", name: "Alimentação", kind: "expense" }],
    members: [{ id: "m1", name: "Ana" }],
    goals: [{ id: "g1", name: "Viagem", target: 1000000 }],
    budgets: [
      { id: "b1", month: "2026-01", categoryId: "food", amount: 10000, kind: "expense" },
    ],
    investments: [],
    cards: [{ id: "card1", name: "Cartão X", accountId: "a1" }],
    recurrences: [],
    importRules: [],
    importBatches: [],
    invoices: [
      {
        key: "inv1",
        cardId: "card1",
        accountId: "a1",
        closingDate: "2026-01-25",
        dueDate: "2026-02-10",
        total: 80000,
        paid: 0,
        remaining: 80000,
      },
    ],
    monthlyHistory: [],
    summary: { netWorth: 0, cash: 0, investments: 0, balances: {} },
    privacy: {
      legacy: false,
      restricted: false,
      userId: "u1",
      name: "Ana",
      role: "adult",
      memberId: "m1",
      readOnly: false,
      modules: {
        overview: true,
        accounts: true,
        transactions: true,
        cards: true,
        budgets: true,
        goals: true,
        ai: true,
        reports: true,
      },
      permissions: {
        manageUsers: false,
        viewAggregates: false,
        exportData: true,
        manageIntegrations: false,
      },
      hidden: {},
      aggregate: null,
    },
  };
});
afterEach(() => cleanup());

async function create() {
  const u = userEvent.setup();
  render(<App />);
  await screen.findByText("Suas finanças, com clareza.");
  await u.type(screen.getByLabelText("Nome da família"), "Família Silva");
  await u.type(screen.getByLabelText("Senha mestra"), "senha-segura-123");
  await u.click(screen.getByRole("button", { name: "Criar meu espaço" }));
  await screen.findByText("Patrimônio estimado");
  return u;
}

describe("Relatórios proativos no app (6D)", () => {
  it("badge no dashboard, abrir marca lido e evidência navega para Orçamento no mês", async () => {
    const u = await create();

    // Ensure ao abrir/desbloquear com perfil ativo.
    await waitFor(() =>
      expect(
        calls.some((c) => c.command === "ai_ensure_due_reports"),
      ).toBeTruthy(),
    );
    // Badge acessível na navegação + aviso no dashboard.
    expect(
      await screen.findByRole("button", {
        name: /Assistente IA, 1 relatório\(s\) proativo\(s\) não lido\(s\)/,
      }),
    ).toBeTruthy();
    expect(screen.getByText(/relatório proativo não lido/)).toBeTruthy();

    await u.click(screen.getByRole("button", { name: "Ver relatórios" }));
    const openButton = await screen.findByRole("button", {
      name: /Abrir relatório de Janeiro de 2026/,
    });
    await u.click(openButton);
    expect(
      await screen.findByText(/Orçamento de Alimentação excedido/),
    ).toBeTruthy();
    await waitFor(() =>
      expect(
        calls.some((c) => c.command === "ai_mark_report_read"),
      ).toBeTruthy(),
    );
    // Badge some depois de abrir/marcar lido.
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "Assistente IA" }),
      ).toBeTruthy(),
    );

    // Evidência clicável: vai para Orçamento já no mês da evidência.
    await u.click(
      screen.getByRole("button", { name: "Abrir Alimentação em Orçamento" }),
    );
    expect(
      screen.getByRole("heading", { name: "Orçamento" }),
    ).toBeTruthy();
    expect(
      (screen.getByLabelText("Filtrar por mês") as HTMLInputElement).value,
    ).toBe("2026-01");
    expect((await screen.findAllByText("Alimentação")).length).toBeGreaterThan(0);
  });
});
