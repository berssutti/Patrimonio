// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import App from "../src/App";

let calls: Array<{ command: string; args?: any }> = [];
let state: any;
let overview: any;

function baseState() {
  return {
    accounts: [],
    transactions: [],
    categories: [],
    members: [],
    goals: [],
    investments: [],
    cards: [],
    recurrences: [],
    importRules: [],
    importBatches: [],
    summary: { netWorth: 0 },
  };
}

function baseOverview() {
  const now = new Date().toISOString();
  return {
    settings: { gatewayUrl: "", hasGatewayToken: false },
    providers: [
      {
        id: "demo",
        label: "Demonstração offline",
        configured: true,
        description: "Dados sintéticos.",
      },
      {
        id: "gateway",
        label: "Gateway Open Finance",
        configured: false,
        description: "Gateway opcional.",
      },
    ],
    connections: [
      {
        id: "conn-1",
        provider: "demo",
        institutionId: "banco-horizonte",
        institutionName: "Banco Horizonte",
        status: "active",
        statusReason: null,
        permissions: ["accounts", "transactions", "cards", "investments"],
        createdAt: now,
        updatedAt: now,
        lastSyncedAt: null,
        nextRetryAt: null,
        retryCount: 0,
        lastErrorCode: null,
        lastErrorMessage: null,
        authorizationUrl: null,
        autoSyncEnabled: true,
        syncIntervalHours: 24,
        nextAutoSyncAt: "2099-01-01T00:00:00.000Z",
        consent: {
          id: "consent-1",
          status: "active",
          permissions: ["accounts", "transactions", "cards", "investments"],
          grantedAt: now,
          expiresAt: "2099-01-01T00:00:00.000Z",
          revokedAt: null,
        },
        counts: { accounts: 0, cards: 0, investments: 0, transactions: 0 },
      },
    ],
    runs: [],
    reviews: [],
  };
}

vi.mock("../src/api", () => ({
  call: async (command: string, args?: any) => {
    calls.push({ command, args });
    if (command === "status") return { exists: true, locked: true };
    if (command === "unlock") return structuredClone(state);
    if (command === "lock") return null;
    if (command === "execute") {
      return structuredClone(state);
    }
    if (command === "open_finance_overview") return structuredClone(overview);
    if (command === "open_finance_sync") {
      overview = {
        ...overview,
        connections: overview.connections.map((connection: any) => ({
          ...connection,
          lastSyncedAt: "2026-12-22T12:00:00.000Z",
          counts: { accounts: 1, cards: 1, investments: 1, transactions: 4 },
        })),
        runs: [
          {
            id: "run-1",
            connectionId: "conn-1",
            trigger: args?.trigger || "manual",
            status: "success",
            startedAt: "2026-12-22T12:00:00.000Z",
            finishedAt: "2026-12-22T12:00:01.000Z",
            durationMs: 1000,
            counts: {
              transactionsImported: 4,
              transactionsSkipped: 0,
              transactionsChanged: 0,
              reviewsCreated: 0,
              warnings: 0,
            },
            errorCode: null,
            errorMessage: null,
          },
        ],
      };
      state = {
        ...state,
        accounts: [{ id: "acc-1", name: "Conta Corrente", initialBalance: 0 }],
      };
      return structuredClone(overview);
    }
    throw new Error(`Comando inesperado: ${command}`);
  },
}));

vi.mock("../src/features/Evolution", () => ({ default: () => null }));

beforeEach(() => {
  localStorage.clear();
  calls = [];
  state = baseState();
  overview = baseOverview();
});

afterEach(() => cleanup());

async function unlock() {
  const user = userEvent.setup();
  render(<App />);
  await screen.findByLabelText("Senha mestra");
  await user.type(screen.getByLabelText("Senha mestra"), "senha-segura-123");
  await user.click(screen.getByRole("button", { name: "Desbloquear" }));
  await screen.findByText("Patrimônio estimado");
  return user;
}

describe("Open Finance no aplicativo", () => {
  it("abre a tela pela navegação e sincroniza atualizando o estado financeiro", async () => {
    const user = await unlock();
    await user.click(screen.getByRole("button", { name: "Open Finance" }));
    await screen.findByText("Banco Horizonte");
    expect(screen.getByRole("heading", { name: "Open Finance" })).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Sincronizar agora" }));
    await screen.findByText(/4 transações importadas/);
    // Resultado da operação volta pela Snackbar global (sem prop onNotice).
    expect(await screen.findByText("Sincronização concluída.")).toBeTruthy();

    const syncCall = calls.find(
      (entry) => entry.command === "open_finance_sync",
    );
    expect(syncCall?.args).toMatchObject({
      connectionId: "conn-1",
      trigger: "manual",
    });
    await waitFor(() => {
      expect(
        calls.some(
          (entry) =>
            entry.command === "execute" &&
            entry.args?.action?.type === "snapshot",
        ),
      ).toBe(true);
    });
    expect(
      calls.some(
        (entry) =>
          entry.command === "execute" &&
          entry.args?.action?.type === "snapshot",
      ),
    ).toBe(true);
  });
});
