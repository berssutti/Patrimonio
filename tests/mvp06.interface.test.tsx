// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import App from "../src/App";

const MODULES = {
  overview: true,
  accounts: true,
  transactions: true,
  cards: true,
  budgets: true,
  investments: true,
  portfolio: true,
  goals: true,
  simulations: true,
  reports: true,
  imports: true,
  openFinance: true,
  ai: true,
  family: true,
  sync: true,
};

const profiles = [
  {
    id: "u1",
    name: "Ana",
    role: "owner",
    memberId: "m1",
    active: true,
    hasPin: true,
  },
  {
    id: "u2",
    name: "Bruno",
    role: "adult",
    memberId: "m2",
    active: true,
    hasPin: false,
  },
];

function baseState(overrides: Record<string, any> = {}) {
  return {
    name: "Família Teste",
    asOf: "2026-12-22",
    accounts: [],
    transactions: [],
    categories: [],
    members: [
      { id: "m1", name: "Ana" },
      { id: "m2", name: "Bruno" },
    ],
    users: profiles,
    goals: [],
    investments: [],
    cards: [],
    recurrences: [],
    importRules: [],
    importBatches: [],
    budgets: [],
    goalContributions: [],
    goalContributionSummary: {},
    monthlyHistory: [],
    invoices: [],
    summary: {
      balances: {},
      projectedBalances: {},
      income: 0,
      expense: 0,
      net: 0,
      cash: 0,
      investments: 0,
      netWorth: 0,
      partial: false,
    },
    privacy: {
      legacy: false,
      restricted: true,
      userId: "u1",
      name: "Ana",
      role: "owner",
      memberId: "m1",
      readOnly: false,
      modules: { ...MODULES },
      permissions: {
        manageUsers: true,
        viewAggregates: true,
        exportData: true,
        manageIntegrations: true,
      },
      hidden: { accounts: 0, transactions: 0 },
      aggregate: null,
    },
    ...overrides,
  };
}

function ownerSnapshot() {
  return baseState();
}

function adultSnapshot() {
  return baseState({
    privacy: {
      legacy: false,
      restricted: true,
      userId: "u2",
      name: "Bruno",
      role: "adult",
      memberId: "m2",
      readOnly: false,
      modules: {
        ...MODULES,
        simulations: false,
        ai: false,
        imports: false,
        openFinance: false,
        sync: false,
      },
      permissions: {
        manageUsers: false,
        viewAggregates: true,
        exportData: true,
        manageIntegrations: false,
      },
      hidden: { accounts: 1, transactions: 2 },
      aggregate: {
        present: true,
        cash: 50000,
        investments: 0,
        assets: 50000,
        liabilities: 0,
        netWorth: 50000,
        partial: false,
      },
    },
    summary: {
      balances: {},
      projectedBalances: {},
      income: 0,
      expense: 0,
      net: 0,
      cash: 0,
      investments: 0,
      netWorth: 10000,
      partial: false,
    },
  });
}

let calls: Array<{ command: string; args?: any }> = [];
let locked = true;
let snapshot = ownerSnapshot();

vi.mock("../src/api", () => ({
  call: async (command: string, args?: any) => {
    calls.push({ command, args });
    if (command === "status") return { exists: true, locked };
    if (command === "unlock") {
      if (args.password !== "senha-segura-123") throw new Error("Senha incorreta");
      locked = false;
      return {
        profilesRequired: true,
        familyName: "Família Teste",
        profiles,
      };
    }
    if (command === "family_select_user") {
      const pin = args.pin;
      if (args.userId === "u1") {
        if (pin !== "1234") throw new Error("PIN incorreto.");
        snapshot = ownerSnapshot();
        return snapshot;
      }
      if (args.userId === "u2") {
        snapshot = adultSnapshot();
        return snapshot;
      }
      throw new Error("Perfil não encontrado.");
    }
    if (command === "family_logout") return { active: false };
    if (command === "family_profiles") return profiles;
    if (command === "lock") {
      locked = true;
      return;
    }
    if (command === "execute") return snapshot;
    if (command === "device_sync_overview") {
      return {
        configured: false,
        deviceId: "dev-1",
        deviceName: "Este dispositivo",
        folderPath: "",
        lastSyncAt: null,
        peers: [],
        runs: [],
        lastReport: null,
      };
    }
    if (command === "ai_settings") {
      return {
        providers: [],
        settings: {},
        privacyModes: [],
        presets: [],
        tools: [],
      };
    }
    throw new Error(`Comando inesperado: ${command}`);
  },
}));

vi.mock("../src/features/Evolution", () => ({ default: () => null }));

beforeEach(() => {
  localStorage.clear();
  calls = [];
  locked = true;
  snapshot = ownerSnapshot();
});
afterEach(() => cleanup());

async function unlockToGate() {
  const u = userEvent.setup();
  render(<App />);
  await screen.findByText("Bem-vindo de volta");
  await u.type(screen.getByLabelText("Senha mestra"), "senha-segura-123");
  await u.click(screen.getByRole("button", { name: "Desbloquear" }));
  await screen.findByRole("heading", { name: "Selecione um perfil" });
  return u;
}

describe("MVP06 — sessão por perfil e navegação", () => {
  it("não exibe dados financeiros antes de escolher o perfil e exige PIN", async () => {
    const u = await unlockToGate();
    expect(screen.queryByText("Patrimônio estimado")).toBeNull();
    await u.click(screen.getByRole("button", { name: "Selecionar perfil Ana" }));
    const pinField = await screen.findByLabelText("PIN do perfil");
    await u.type(pinField, "1234");
    await u.click(screen.getByRole("button", { name: "Entrar" }));
    await screen.findByText("Patrimônio estimado");
    expect(
      calls.find((c) => c.command === "family_select_user")?.args,
    ).toEqual({ userId: "u1", pin: "1234" });
    expect(screen.getByRole("button", { name: "Trocar perfil" })).toBeTruthy();
    const executeCalls = calls.filter((c) => c.command === "execute");
    expect(executeCalls).toHaveLength(0);
  });

  it("mostra erro de PIN, permite entrar em perfil sem PIN e esconde módulos desativados", async () => {
    snapshot = ownerSnapshot();
    const u = await unlockToGate();
    await u.click(screen.getByRole("button", { name: "Selecionar perfil Ana" }));
    const pinField = await screen.findByLabelText("PIN do perfil");
    await u.type(pinField, "9999");
    await u.click(screen.getByRole("button", { name: "Entrar" }));
    await screen.findByText("PIN incorreto.");
    expect(screen.queryByText("Patrimônio estimado")).toBeNull();

    await u.click(screen.getByRole("button", { name: "Entrar como Bruno" }));
    await screen.findByText("Patrimônio estimado");
    // Módulos desativados para o adulto somem da navegação.
    for (const hidden of [
      "Simulações",
      "Assistente IA",
      "Importações",
      "Open Finance",
      "Sincronização",
    ]) {
      expect(screen.queryByRole("button", { name: hidden })).toBeNull();
    }
    expect(screen.getByRole("button", { name: "Contas" })).toBeTruthy();
    // Agregado de outros integrantes aparece como total, sem detalhes.
    expect(screen.getByText(/Outros integrantes \(agregado\)/)).toBeTruthy();
    // Sem manageUsers, configurações não oferecem backup nem credenciais.
    await u.click(screen.getByRole("button", { name: "Configurações" }));
    await screen.findByRole("heading", { name: "Configurações" });
    expect(screen.queryByRole("button", { name: /Fazer backup/ })).toBeNull();
    expect(screen.queryByText("Senha e recuperação")).toBeNull();
    expect(screen.getByRole("button", { name: "Bloquear agora" })).toBeTruthy();
  });

  it("troca de perfil encerra a sessão e volta à seleção", async () => {
    const u = await unlockToGate();
    await u.click(screen.getByRole("button", { name: "Entrar como Bruno" }));
    await screen.findByText("Patrimônio estimado");
    await u.click(screen.getByRole("button", { name: "Trocar perfil" }));
    await screen.findByRole("heading", { name: "Selecione um perfil" });
    expect(calls.some((c) => c.command === "family_logout")).toBe(true);
    expect(calls.some((c) => c.command === "family_profiles")).toBe(true);
    expect(screen.queryByText("Patrimônio estimado")).toBeNull();
  });

  it("integra Família, Planejamento avançado e Sincronização ao proprietário", async () => {
    const u = await unlockToGate();
    await u.click(screen.getByRole("button", { name: "Selecionar perfil Ana" }));
    await u.type(await screen.findByLabelText("PIN do perfil"), "1234");
    await u.click(screen.getByRole("button", { name: "Entrar" }));
    await screen.findByText("Patrimônio estimado");

    await u.click(screen.getByRole("button", { name: "Família" }));
    await screen.findByRole("heading", { name: /Objetivos compartilhados/ });
    expect(screen.getByText("Divisão de despesas")).toBeTruthy();

    await u.click(screen.getByRole("button", { name: "Simulações" }));
    await screen.findByRole("heading", { name: "Planejamento avançado" });
    expect(screen.getByRole("tab", { name: "Monte Carlo" })).toBeTruthy();
    expect(screen.getByRole("tab", { name: "Aposentadoria" })).toBeTruthy();
    expect(screen.getByRole("tab", { name: "Imobiliário" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Sincronização" }));
    await screen.findByRole("heading", { name: "Este dispositivo" });
    await waitFor(() =>
      expect(
        calls.some((c) => c.command === "device_sync_overview"),
      ).toBe(true),
    );
  });
});
