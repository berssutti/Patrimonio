// @vitest-environment jsdom
import React from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import OpenFinancePage from "./OpenFinance";
import { SnackbarProvider } from "../../components/Snackbar";

afterEach(cleanup);

function makeConnection(overrides: Record<string, any> = {}): any {
  return {
    id: "conn-1",
    provider: "demo",
    institutionId: "banco-horizonte",
    institutionName: "Banco Horizonte",
    status: "active",
    statusReason: null,
    permissions: ["accounts", "transactions", "cards", "investments"],
    createdAt: "2026-12-01T10:00:00.000Z",
    updatedAt: "2026-12-21T10:00:00.000Z",
    lastSyncedAt: "2026-12-21T10:00:00.000Z",
    nextRetryAt: null,
    retryCount: 0,
    lastErrorCode: null,
    lastErrorMessage: null,
    authorizationUrl: null,
    autoSyncEnabled: true,
    syncIntervalHours: 24,
    nextAutoSyncAt: "2999-01-01T10:00:00.000Z",
    consent: {
      id: "consent-1",
      status: "active",
      permissions: ["accounts", "transactions", "cards", "investments"],
      grantedAt: "2026-12-01T10:00:00.000Z",
      expiresAt: "2027-03-01T10:00:00.000Z",
      revokedAt: null,
    },
    counts: { accounts: 1, cards: 1, investments: 1, transactions: 42 },
    ...overrides,
  };
}

function makeOverview(overrides: Record<string, any> = {}) {
  return {
    settings: {
      gatewayUrl: "",
      hasGatewayToken: false,
      hasPluggyCredentials: false,
      pluggyKeyStore: {
        available: true,
        backend: "os",
        persistent: true,
        warning: null,
      },
    },
    providers: [
      {
        id: "demo",
        label: "Demonstração offline",
        configured: true,
        description: "Dados sintéticos offline",
      },
      {
        id: "gateway",
        label: "Gateway Open Finance",
        configured: false,
        description: "Gateway opcional",
      },
      {
        id: "pluggy",
        label: "Pluggy (conexão direta)",
        configured: false,
        description: "Conexão direta com a Pluggy",
      },
    ],
    connections: [],
    runs: [],
    reviews: [],
    ...overrides,
  };
}

function makeRun(overrides: Record<string, any> = {}) {
  return {
    id: "run-1",
    connectionId: "conn-1",
    trigger: "manual",
    status: "success",
    startedAt: "2026-12-21T10:01:00.000Z",
    finishedAt: "2026-12-21T10:01:02.000Z",
    durationMs: 2000,
    counts: {
      accountsCreated: 1,
      accountsUpdated: 0,
      cardsCreated: 0,
      cardsUpdated: 0,
      investmentsCreated: 0,
      investmentsUpdated: 0,
      transactionsImported: 3,
      transactionsSkipped: 0,
      transactionsChanged: 0,
      autoTransfers: 0,
      autoRefunds: 0,
      autoMatches: 0,
      reviewsCreated: 0,
      warnings: 0,
    },
    errorCode: null,
    errorMessage: null,
    ...overrides,
  };
}

function makeReview(overrides: Record<string, any> = {}) {
  return {
    id: "review-1",
    connectionId: "conn-1",
    kind: "transaction_changed",
    externalId: "ext-1",
    localId: "tx-local",
    title: "Transação alterada",
    summary: "Mercado: R$ 100,00 → R$ 120,00",
    before: {
      amount: 10000,
      date: "2026-12-01",
      description: "Mercado",
      direction: "debit",
    },
    after: {
      amount: 12000,
      date: "2026-12-02",
      description: "Mercado Maior",
      direction: "debit",
    },
    status: "pending",
    createdAt: "2026-12-21T10:02:00.000Z",
    resolvedAt: null,
    ...overrides,
  };
}

function createCall(
  overviewOrFn: any,
  overrides: Record<string, (args: any) => any> = {},
) {
  return vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd in overrides) return overrides[cmd](args);
    if (cmd === "open_finance_overview") {
      return typeof overviewOrFn === "function" ? overviewOrFn() : overviewOrFn;
    }
    return null;
  });
}

function renderPage(call: any, opts: { strict?: boolean } = {}) {
  const refreshState = vi.fn(async () => undefined);
  const ui = (
    <SnackbarProvider>
      <OpenFinancePage
        call={call as any}
        state={{}}
        refreshState={refreshState as any}
      />
    </SnackbarProvider>
  );
  render(opts.strict ? <React.StrictMode>{ui}</React.StrictMode> : ui);
  return { refreshState };
}

function callsFor(call: any, cmd: string) {
  return call.mock.calls.filter(([name]: any[]) => name === cmd);
}

describe("Open Finance", () => {
  it("renderiza o overview, o resumo e o status da conexão", async () => {
    const connection = makeConnection();
    const call = createCall(
      makeOverview({ connections: [connection], runs: [makeRun()] }),
    );
    renderPage(call);

    expect(await screen.findByText("Banco Horizonte")).toBeTruthy();
    expect(screen.queryByRole("heading", { level: 1 })).toBeNull();
    expect(
      screen.getByText(/segredos do agregador ficam somente/),
    ).toBeTruthy();
    expect(screen.getByText("Conexões ativas")).toBeTruthy();
    expect(screen.getByText("Transações sincronizadas")).toBeTruthy();
    expect(screen.getByText("42")).toBeTruthy();
    expect(screen.getByText("Ativa")).toBeTruthy();
    expect(screen.getByText("Demo")).toBeTruthy();
    expect(screen.getByText(/3 transações importadas/)).toBeTruthy();
    expect(screen.getByText(/Nenhuma revisão pendente/)).toBeTruthy();
    expect(call).toHaveBeenCalledWith("open_finance_overview");
  });

  it("mostra erro ao carregar e permite tentar novamente", async () => {
    let attempts = 0;
    const call = createCall(() => {
      attempts += 1;
      if (attempts === 1) throw new Error("Falha ao carregar conexões");
      return makeOverview({ connections: [makeConnection()] });
    });
    renderPage(call);

    expect(await screen.findByText("Falha ao carregar conexões")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Tentar novamente" }));

    expect(await screen.findByText("Banco Horizonte")).toBeTruthy();
    expect(callsFor(call, "open_finance_overview")).toHaveLength(2);
  });

  it("configura o gateway e limpa o token da sessão", async () => {
    let settings = { gatewayUrl: "", hasGatewayToken: false };
    const call = createCall(() => makeOverview({ settings }), {
      open_finance_configure_gateway: (args: any) => {
        settings = {
          gatewayUrl: args.gatewayUrl,
          hasGatewayToken: Boolean(args.accessToken),
        };
        return makeOverview({ settings });
      },
      open_finance_clear_gateway_token: () => {
        settings = { ...settings, hasGatewayToken: false };
        return makeOverview({ settings });
      },
    });
    renderPage(call);

    const urlInput = await screen.findByLabelText("URL do gateway");
    fireEvent.change(urlInput, {
      target: { value: "https://gateway.exemplo.com" },
    });
    fireEvent.change(screen.getByLabelText("Token do gateway"), {
      target: { value: "token-da-sessao" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Salvar" }));

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_configure_gateway", {
        gatewayUrl: "https://gateway.exemplo.com",
        accessToken: "token-da-sessao",
      }),
    );
    expect(
      (screen.getByLabelText("Token do gateway") as HTMLInputElement).value,
    ).toBe("");
    expect(await screen.findByText("Token nesta sessão")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Limpar token" }));
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_clear_gateway_token"),
    );
    expect(await screen.findByText("Sem token nesta sessão")).toBeTruthy();
  });

  it("adiciona instituição demo pelo catálogo, conecta e sincroniza", async () => {
    const newConnection = makeConnection({
      id: "conn-nova",
      counts: { accounts: 1, cards: 0, investments: 0, transactions: 10 },
    });
    let syncedOverview = makeOverview();
    const call = createCall(() => syncedOverview, {
      open_finance_catalog: () => ({
        provider: "demo",
        institutions: [
          {
            id: "banco-horizonte",
            name: "Banco Horizonte",
            provider: "demo",
            isSandbox: true,
            supports: ["accounts", "transactions", "cards", "investments"],
            note: "Sandbox",
          },
        ],
      }),
      open_finance_connect: () => ({
        connection: newConnection,
        authorizationUrl: null,
      }),
      open_finance_sync: () => {
        syncedOverview = makeOverview({ connections: [newConnection] });
        return syncedOverview;
      },
    });
    const { refreshState } = renderPage(call);

    fireEvent.click(
      await screen.findByRole("button", { name: "Adicionar instituição" }),
    );
    await screen.findByRole("dialog");
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_catalog", {
        provider: "demo",
      }),
    );
    expect(
      (screen.getByLabelText("Instituição") as HTMLSelectElement).value,
    ).toBe("banco-horizonte");
    expect((screen.getByLabelText("Contas") as HTMLInputElement).checked).toBe(
      true,
    );
    fireEvent.click(screen.getByLabelText("Investimentos"));

    fireEvent.click(screen.getByRole("button", { name: "Conectar" }));

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_connect", {
        provider: "demo",
        institutionId: "banco-horizonte",
        institutionName: "Banco Horizonte",
        permissions: ["accounts", "transactions", "cards", "loans"],
      }),
    );
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_sync", {
        connectionId: "conn-nova",
        trigger: "manual",
      }),
    );
    await waitFor(() => expect(refreshState).toHaveBeenCalled());
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(await screen.findByText("Banco Horizonte")).toBeTruthy();
  });

  it("sincroniza uma conexão ativa manualmente", async () => {
    const connection = makeConnection();
    const call = createCall(makeOverview({ connections: [connection] }), {
      open_finance_sync: () => makeOverview({ connections: [connection] }),
    });
    const { refreshState } = renderPage(call);

    fireEvent.click(
      await screen.findByRole("button", { name: "Sincronizar agora" }),
    );

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_sync", {
        connectionId: "conn-1",
        trigger: "manual",
      }),
    );
    await waitFor(() => expect(refreshState).toHaveBeenCalled());
    expect(await screen.findByText("Sincronização concluída.")).toBeTruthy();
  });

  it("mostra erro de sincronização e recarrega o overview", async () => {
    const active = makeConnection();
    const failed = makeConnection({
      status: "error",
      lastErrorMessage: "Gateway indisponível no provedor",
    });
    let overviewCalls = 0;
    const call = createCall(
      () => {
        overviewCalls += 1;
        return makeOverview({
          connections: [overviewCalls === 1 ? active : failed],
        });
      },
      {
        open_finance_sync: () => {
          throw new Error("Falha de rede ao sincronizar");
        },
      },
    );
    renderPage(call);

    fireEvent.click(
      await screen.findByRole("button", { name: "Sincronizar agora" }),
    );

    expect(
      await screen.findByText("Falha de rede ao sincronizar"),
    ).toBeTruthy();
    expect(
      await screen.findByText("Gateway indisponível no provedor"),
    ).toBeTruthy();
    expect(overviewCalls).toBeGreaterThanOrEqual(2);
  });

  it("força nova tentativa em conexão com erro e espera futura", async () => {
    const connection = makeConnection({
      status: "error",
      lastErrorMessage: "Falha temporária do provedor",
      nextRetryAt: "2999-01-01T10:00:00.000Z",
    });
    const recovered = makeConnection({
      status: "active",
      lastErrorMessage: null,
    });
    const call = createCall(makeOverview({ connections: [connection] }), {
      open_finance_sync: () => makeOverview({ connections: [recovered] }),
    });
    const { refreshState } = renderPage(call);

    expect(
      await screen.findByText(/Nova tentativa a partir de 01\/01\/2999 10:00/),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Tentar novamente" }));

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_sync", {
        connectionId: "conn-1",
        force: true,
        trigger: "retry",
      }),
    );
    await waitFor(() => expect(refreshState).toHaveBeenCalled());
  });

  it("verifica autorização pendente e sincroniza ao ativar", async () => {
    const pending = makeConnection({
      status: "pending_authorization",
      authorizationUrl: "https://auth.exemplo.com/autorizar",
      consent: {
        id: "consent-1",
        status: "pending",
        permissions: ["accounts"],
        grantedAt: "2026-12-01T10:00:00.000Z",
        expiresAt: "2027-03-01T10:00:00.000Z",
        revokedAt: null,
      },
    });
    const active = makeConnection({ status: "active" });
    const call = createCall(makeOverview({ connections: [pending] }), {
      open_finance_authorization_status: () => ({
        connection: active,
        changed: true,
      }),
      open_finance_sync: () => makeOverview({ connections: [active] }),
    });
    const { refreshState } = renderPage(call);

    const link = await screen.findByRole("link", {
      name: "Abrir link de autorização",
    });
    expect(link.getAttribute("href")).toBe(
      "https://auth.exemplo.com/autorizar",
    );
    expect(link.getAttribute("target")).toBe("_blank");
    expect(link.getAttribute("rel")).toContain("noreferrer");

    fireEvent.click(
      screen.getByRole("button", { name: "Já autorizei, verificar" }),
    );

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_authorization_status", {
        connectionId: "conn-1",
      }),
    );
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_sync", {
        connectionId: "conn-1",
        trigger: "manual",
      }),
    );
    await waitFor(() => expect(refreshState).toHaveBeenCalled());
  });

  it("aprova uma revisão pendente e atualiza os dados financeiros", async () => {
    const review = makeReview();
    const resolved = makeReview({
      status: "approved",
      resolvedAt: "2026-12-21T11:00:00.000Z",
    });
    const call = createCall(makeOverview({ reviews: [review] }), {
      open_finance_review_resolve: () => makeOverview({ reviews: [resolved] }),
    });
    const { refreshState } = renderPage(call);

    expect(await screen.findByText("Transação alterada")).toBeTruthy();
    expect(document.body.textContent).toContain("100,00");
    expect(document.body.textContent).toContain("120,00");
    expect(screen.getByText("Antes")).toBeTruthy();
    expect(screen.getByText("Depois")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Aprovar alteração" }));

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_review_resolve", {
        reviewId: "review-1",
        decision: "approve",
      }),
    );
    await waitFor(() => expect(refreshState).toHaveBeenCalled());
    expect(await screen.findByText("Aprovada")).toBeTruthy();
  });

  it("rejeita uma revisão pendente sem atualizar os dados financeiros", async () => {
    const review = makeReview();
    const resolved = makeReview({
      status: "rejected",
      resolvedAt: "2026-12-21T11:00:00.000Z",
    });
    const call = createCall(makeOverview({ reviews: [review] }), {
      open_finance_review_resolve: () => makeOverview({ reviews: [resolved] }),
    });
    const { refreshState } = renderPage(call);

    fireEvent.click(await screen.findByRole("button", { name: "Rejeitar" }));
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_review_resolve", {
        reviewId: "review-1",
        decision: "reject",
      }),
    );
    expect(await screen.findByText("Rejeitada")).toBeTruthy();
    expect(refreshState).not.toHaveBeenCalled();
  });

  it("revoga o consentimento após confirmação preservando os dados", async () => {
    const connection = makeConnection();
    const revoked = makeConnection({
      status: "revoked",
      consent: {
        ...connection.consent,
        status: "revoked",
        revokedAt: "2026-12-21T11:00:00.000Z",
      },
    });
    const call = createCall(makeOverview({ connections: [connection] }), {
      open_finance_revoke: () => makeOverview({ connections: [revoked] }),
    });
    const { refreshState } = renderPage(call);

    fireEvent.click(
      await screen.findByRole("button", { name: "Revogar consentimento" }),
    );
    const dialog = await screen.findByRole("dialog");
    expect(dialog.textContent).toContain(
      "dados já importados serão preservados",
    );
    fireEvent.click(
      screen.getByRole("button", { name: "Confirmar revogação" }),
    );

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_revoke", {
        connectionId: "conn-1",
      }),
    );
    await waitFor(() => expect(refreshState).toHaveBeenCalled());
    expect(await screen.findByText("Revogada")).toBeTruthy();
    expect(
      screen.queryByRole("button", { name: "Revogar consentimento" }),
    ).toBeNull();
  });

  it("reconecta uma conexão demo e sincroniza ao ativar", async () => {
    const connection = makeConnection({ status: "reconnect_required" });
    const active = makeConnection({ status: "active" });
    const call = createCall(makeOverview({ connections: [connection] }), {
      open_finance_reconnect: () => ({
        connection: active,
        authorizationUrl: null,
      }),
      open_finance_sync: () => makeOverview({ connections: [active] }),
    });
    const { refreshState } = renderPage(call);

    fireEvent.click(await screen.findByRole("button", { name: "Reconectar" }));

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_reconnect", {
        connectionId: "conn-1",
      }),
    );
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_sync", {
        connectionId: "conn-1",
        trigger: "manual",
      }),
    );
    await waitFor(() => expect(refreshState).toHaveBeenCalled());
  });

  it("reconecta pela gateway e mostra o link de autorização pendente", async () => {
    let current = makeConnection({
      provider: "gateway",
      status: "revoked",
      consent: {
        id: "consent-1",
        status: "revoked",
        permissions: ["accounts"],
        grantedAt: "2026-12-01T10:00:00.000Z",
        expiresAt: "2027-03-01T10:00:00.000Z",
        revokedAt: "2026-12-20T10:00:00.000Z",
      },
    });
    const call = createCall(() => makeOverview({ connections: [current] }), {
      open_finance_reconnect: () => {
        current = {
          ...current,
          status: "pending_authorization",
          authorizationUrl: "https://auth.exemplo.com/reconectar",
        };
        return {
          connection: current,
          authorizationUrl: "https://auth.exemplo.com/reconectar",
        };
      },
    });
    renderPage(call);

    fireEvent.click(await screen.findByRole("button", { name: "Reconectar" }));

    const link = await screen.findByRole("link", {
      name: "Abrir link de autorização",
    });
    expect(link.getAttribute("href")).toBe(
      "https://auth.exemplo.com/reconectar",
    );
    expect(callsFor(call, "open_finance_sync")).toHaveLength(0);
  });

  it("atualiza a política de sincronização automática", async () => {
    const connection = makeConnection();
    let current = connection;
    const call = createCall(() => makeOverview({ connections: [current] }), {
      open_finance_set_sync_policy: (args: any) => {
        current = {
          ...current,
          autoSyncEnabled: args.autoSyncEnabled,
          syncIntervalHours: args.syncIntervalHours,
        };
        return makeOverview({ connections: [current] });
      },
    });
    renderPage(call);

    fireEvent.change(
      await screen.findByLabelText("Intervalo de sincronização"),
      { target: { value: "12" } },
    );
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_set_sync_policy", {
        connectionId: "conn-1",
        autoSyncEnabled: true,
        syncIntervalHours: 12,
      }),
    );

    fireEvent.click(screen.getByLabelText("Sincronização automática"));
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_set_sync_policy", {
        connectionId: "conn-1",
        autoSyncEnabled: false,
        syncIntervalHours: 12,
      }),
    );
  });

  it("executa auto-sync de conexão vencida uma única vez ao abrir", async () => {
    const connection = makeConnection({
      nextAutoSyncAt: "2000-01-01T00:00:00.000Z",
      nextRetryAt: null,
    });
    const call = createCall(makeOverview({ connections: [connection] }), {
      open_finance_sync: () => makeOverview({ connections: [connection] }),
    });
    renderPage(call, { strict: true });

    expect(await screen.findByText("Banco Horizonte")).toBeTruthy();
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_sync", {
        connectionId: "conn-1",
        trigger: "auto",
      }),
    );
    expect(callsFor(call, "open_finance_sync")).toHaveLength(1);
    // Auto-sync silencioso no sucesso: nenhuma Snackbar de conclusão.
    expect(screen.queryByText("Sincronização automática concluída.")).toBeNull();
    expect(screen.queryByText("Sincronização concluída.")).toBeNull();
  });

  it("configura credenciais da Pluggy, testa conexão e remove", async () => {
    let hasCredentials = false;
    const base = () =>
      makeOverview({
        settings: {
          gatewayUrl: "",
          hasGatewayToken: false,
          hasPluggyCredentials: hasCredentials,
          pluggyKeyStore: {
            available: true,
            backend: "os",
            persistent: true,
            warning: null,
          },
        },
        providers: [
          {
            id: "demo",
            label: "Demonstração offline",
            configured: true,
            description: "Dados sintéticos offline",
          },
          {
            id: "gateway",
            label: "Gateway Open Finance",
            configured: false,
            description: "Gateway opcional",
          },
          {
            id: "pluggy",
            label: "Pluggy (conexão direta)",
            configured: hasCredentials,
            description: "Conexão direta com a Pluggy",
          },
        ],
      });
    const call = createCall(() => base(), {
      open_finance_configure_pluggy: () => {
        hasCredentials = true;
        return base();
      },
      open_finance_test_pluggy: () => ({ ok: true }),
      open_finance_clear_pluggy_credentials: () => {
        hasCredentials = false;
        return base();
      },
    });
    renderPage(call);

    expect(await screen.findByText("Sem credenciais Pluggy")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Salvar credenciais" }));
    expect(
      await screen.findByText(
        "Informe o Client ID e o Client Secret da Pluggy.",
      ),
    ).toBeTruthy();
    expect(callsFor(call, "open_finance_configure_pluggy")).toHaveLength(0);

    fireEvent.change(screen.getByLabelText("Client ID da Pluggy"), {
      target: { value: "client-id-teste" },
    });
    fireEvent.change(screen.getByLabelText("Client Secret da Pluggy"), {
      target: { value: "client-secret-teste" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Salvar credenciais" }));
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_configure_pluggy", {
        clientId: "client-id-teste",
        clientSecret: "client-secret-teste",
      }),
    );
    expect(
      (screen.getByLabelText("Client Secret da Pluggy") as HTMLInputElement)
        .value,
    ).toBe("");
    expect(await screen.findByText("Credenciais Pluggy configuradas")).toBeTruthy();
    expect(await screen.findByText("Credenciais da Pluggy salvas.")).toBeTruthy();

    fireEvent.change(screen.getByLabelText("Client Secret da Pluggy"), {
      target: { value: "novo-secret" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Salvar credenciais" }));
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_configure_pluggy", {
        clientSecret: "novo-secret",
      }),
    );
    // Dispensa a Snackbar visível para a próxima não ficar na fila atrás dela.
    fireEvent.click(screen.getByRole("button", { name: "Fechar notificação" }));

    fireEvent.click(
      screen.getByRole("button", { name: "Testar conexão com Pluggy" }),
    );
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("open_finance_test_pluggy"),
    );
    expect(await screen.findByText("Conexão com a Pluggy validada.")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Remover credenciais" }));
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith(
        "open_finance_clear_pluggy_credentials",
      ),
    );
    expect(await screen.findByText("Sem credenciais Pluggy")).toBeTruthy();
  });

  it("conecta instituição pela Pluggy direta e conclui no assistente", async () => {
    let widgetOptions: any = null;
    class FakePluggyConnect {
      constructor(options: any) {
        widgetOptions = options;
      }
      init() {}
      close() {}
    }
    (window as any).PluggyConnect = FakePluggyConnect;
    try {
      const baseConnection = makeConnection();
      const pending = makeConnection({
        id: "conn-pluggy",
        provider: "pluggy",
        institutionId: "201",
        institutionName: "Banco Pluggy",
        status: "pending_authorization",
        authorizationUrl: null,
        consent: {
          ...baseConnection.consent,
          status: "pending",
          grantedAt: null,
          expiresAt: null,
        },
        counts: {
          accounts: 0,
          cards: 0,
          investments: 0,
          transactions: 0,
          loans: 0,
        },
      });
      const active = makeConnection({
        id: "conn-pluggy",
        provider: "pluggy",
        institutionId: "201",
        institutionName: "Banco Pluggy",
        status: "active",
        authorizationUrl: null,
      });
      let connections: any[] = [];
      const base = () =>
        makeOverview({
          settings: {
            gatewayUrl: "",
            hasGatewayToken: false,
            hasPluggyCredentials: true,
            pluggyKeyStore: {
              available: true,
              backend: "os",
              persistent: true,
              warning: null,
            },
          },
          providers: [
            {
              id: "demo",
              label: "Demonstração offline",
              configured: true,
              description: "Dados sintéticos offline",
            },
            {
              id: "gateway",
              label: "Gateway Open Finance",
              configured: false,
              description: "Gateway opcional",
            },
            {
              id: "pluggy",
              label: "Pluggy (conexão direta)",
              configured: true,
              description: "Conexão direta com a Pluggy",
            },
          ],
          connections,
        });
      const call = createCall(() => base(), {
        open_finance_catalog: (args: any) => ({
          provider: args.provider,
          institutions:
            args.provider === "pluggy"
              ? [
                  {
                    id: "201",
                    name: "Banco Pluggy",
                    provider: "pluggy",
                    isSandbox: false,
                    supports: [
                      "accounts",
                      "transactions",
                      "cards",
                      "loans",
                      "investments",
                    ],
                    note: "Open Finance Brasil via Pluggy.",
                  },
                ]
              : [],
        }),
        open_finance_connect: () => {
          connections = [pending];
          return { connection: pending, authorizationUrl: null };
        },
        open_finance_pluggy_authorization: () => ({
          connectToken: "connect-token-1",
          includeSandbox: false,
          institutionName: "Banco Pluggy",
        }),
        open_finance_complete_pluggy_connection: () => {
          connections = [active];
          return { connection: active, changed: true };
        },
        open_finance_sync: () => {
          connections = [active];
          return base();
        },
      });
      const { refreshState } = renderPage(call);

      fireEvent.click(
        await screen.findByRole("button", { name: "Adicionar instituição" }),
      );
      await screen.findByRole("dialog");
      const providerSelect = screen.getByLabelText(
        "Provedor",
      ) as HTMLSelectElement;
      expect(
        (providerSelect.querySelector(
          'option[value="pluggy"]',
        ) as HTMLOptionElement).disabled,
      ).toBe(false);
      fireEvent.change(providerSelect, { target: { value: "pluggy" } });
      await waitFor(() =>
        expect(call).toHaveBeenCalledWith("open_finance_catalog", {
          provider: "pluggy",
        }),
      );
      expect(
        await screen.findByRole("option", { name: "Banco Pluggy" }),
      ).toBeTruthy();

      fireEvent.click(screen.getByRole("button", { name: "Conectar" }));
      await waitFor(() =>
        expect(call).toHaveBeenCalledWith("open_finance_connect", {
          provider: "pluggy",
          institutionId: "201",
          institutionName: "Banco Pluggy",
          permissions: [
            "accounts",
            "transactions",
            "cards",
            "loans",
            "investments",
          ],
        }),
      );
      await waitFor(() =>
        expect(call).toHaveBeenCalledWith(
          "open_finance_pluggy_authorization",
          { connectionId: "conn-pluggy" },
        ),
      );
      expect(
        await screen.findByText("Autorizar instituição na Pluggy"),
      ).toBeTruthy();
      await waitFor(() => expect(widgetOptions).not.toBeNull());
      expect(widgetOptions.connectToken).toBe("connect-token-1");
      expect(widgetOptions.includeSandbox).toBe(false);

      await act(async () => {
        widgetOptions.onSuccess({ item: { id: "item-1" } });
      });
      await waitFor(() =>
        expect(call).toHaveBeenCalledWith(
          "open_finance_complete_pluggy_connection",
          { connectionId: "conn-pluggy", itemId: "item-1" },
        ),
      );
      await waitFor(() =>
        expect(call).toHaveBeenCalledWith("open_finance_sync", {
          connectionId: "conn-pluggy",
          trigger: "manual",
        }),
      );
      await waitFor(() => expect(refreshState).toHaveBeenCalled());
      expect(await screen.findByText("Banco Pluggy")).toBeTruthy();
    } finally {
      delete (window as any).PluggyConnect;
    }
  });

  it("abre o assistente Pluggy para uma conexão pendente", async () => {
    class FakePluggyConnect {
      init() {}
      close() {}
    }
    (window as any).PluggyConnect = FakePluggyConnect;
    try {
      const baseConnection = makeConnection();
      const pending = makeConnection({
        id: "conn-pluggy",
        provider: "pluggy",
        institutionId: "201",
        institutionName: "Banco Pluggy",
        status: "pending_authorization",
        authorizationUrl: null,
        consent: {
          ...baseConnection.consent,
          status: "pending",
          grantedAt: null,
          expiresAt: null,
        },
      });
      const call = createCall(
        makeOverview({
          settings: {
            gatewayUrl: "",
            hasGatewayToken: false,
            hasPluggyCredentials: true,
            pluggyKeyStore: {
              available: true,
              backend: "os",
              persistent: true,
              warning: null,
            },
          },
          connections: [pending],
        }),
        {
          open_finance_pluggy_authorization: () => ({
            connectToken: "connect-token-pending",
            includeSandbox: true,
            institutionName: "Banco Pluggy",
          }),
        },
      );
      renderPage(call);

      expect(
        screen.queryByRole("button", { name: "Já autorizei, verificar" }),
      ).toBeNull();
      fireEvent.click(
        await screen.findByRole("button", { name: "Abrir assistente Pluggy" }),
      );
      await waitFor(() =>
        expect(call).toHaveBeenCalledWith(
          "open_finance_pluggy_authorization",
          { connectionId: "conn-pluggy" },
        ),
      );
      expect(
        await screen.findByText("Autorizar instituição na Pluggy"),
      ).toBeTruthy();
    } finally {
      delete (window as any).PluggyConnect;
    }
  });

  it("reconecta conexão Pluggy abrindo o assistente automaticamente", async () => {
    class FakePluggyConnect {
      init() {}
      close() {}
    }
    (window as any).PluggyConnect = FakePluggyConnect;
    try {
      const baseConnection = makeConnection();
      const revoked = makeConnection({
        id: "conn-pluggy",
        provider: "pluggy",
        institutionName: "Banco Pluggy",
        status: "revoked",
        authorizationUrl: null,
        consent: {
          ...baseConnection.consent,
          status: "revoked",
          revokedAt: "2026-12-20T10:00:00.000Z",
        },
      });
      const pending = makeConnection({
        ...revoked,
        status: "pending_authorization",
        statusReason: "reconnect",
        authorizationUrl: null,
      });
      const call = createCall(makeOverview({ connections: [revoked] }), {
        open_finance_reconnect: () => ({
          connection: pending,
          authorizationUrl: null,
        }),
        open_finance_pluggy_authorization: () => ({
          connectToken: "connect-token-reconnect",
          includeSandbox: false,
          institutionName: "Banco Pluggy",
        }),
      });
      renderPage(call);

      fireEvent.click(await screen.findByRole("button", { name: "Reconectar" }));
      await waitFor(() =>
        expect(call).toHaveBeenCalledWith("open_finance_reconnect", {
          connectionId: "conn-pluggy",
        }),
      );
      await waitFor(() =>
        expect(call).toHaveBeenCalledWith(
          "open_finance_pluggy_authorization",
          { connectionId: "conn-pluggy" },
        ),
      );
      expect(
        await screen.findByText("Autorizar instituição na Pluggy"),
      ).toBeTruthy();
      expect(callsFor(call, "open_finance_sync")).toHaveLength(0);
    } finally {
      delete (window as any).PluggyConnect;
    }
  });
});
