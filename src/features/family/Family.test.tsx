// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";

// FamilyPage recebe `call` por props; o mock impede qualquer carregamento
// transitório de Tauri caso o grafo de módulos mude.
vi.mock("../../api", () => ({
  call: vi.fn(async () => undefined),
}));

import FamilyPage from "./Family";
import { ProfileGate } from "./ProfileGate";
import { SnackbarProvider } from "../../components/Snackbar";

afterEach(cleanup);

const members = [
  { id: "m1", name: "Ana" },
  { id: "m2", name: "Bruno" },
];

const ownerPermissions = {
  modules: {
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
  },
  readOnly: false,
  manageUsers: true,
  viewAggregates: true,
  exportData: true,
  manageIntegrations: true,
};

const ownerUser = {
  id: "u1",
  name: "Carla",
  role: "owner",
  memberId: "m1",
  active: true,
  hasPin: true,
  permissions: ownerPermissions,
};

const splitMembers = (anaPaid: number, anaShare: number, brunoPaid: number, brunoShare: number) => [
  { memberId: "m1", name: "Ana", paid: anaPaid, share: anaShare, balance: anaPaid - anaShare },
  { memberId: "m2", name: "Bruno", paid: brunoPaid, share: brunoShare, balance: brunoPaid - brunoShare },
];

function makeState(overrides: Record<string, any> = {}): Record<string, any> {
  const dec = splitMembers(10000, 6000, 8390, 12390);
  const nov = splitMembers(5000, 5000, 0, 0);
  return {
    asOf: "2026-12-22",
    privacy: {
      legacy: false,
      restricted: true,
      userId: "u1",
      name: "Carla",
      role: "owner",
      memberId: "m1",
      readOnly: false,
      modules: ownerPermissions.modules,
      permissions: {
        manageUsers: true,
        viewAggregates: true,
        exportData: true,
        manageIntegrations: true,
        readOnly: false,
      },
      hidden: {
        accounts: 0,
        transactions: 0,
        investments: 0,
        goals: 0,
        cards: 0,
        budgets: 0,
        assets: 0,
      },
      aggregate: null,
    },
    users: [ownerUser],
    members,
    accounts: [{ id: "a1", name: "Conta corrente", currency: "BRL" }],
    goals: [
      {
        id: "g1",
        name: "Viagem",
        memberId: "m1",
        visibility: "joint",
        target: 1000000,
        current: 200000,
      },
    ],
    goalProgress: { g1: { current: 200000 } },
    goalContributions: [
      {
        id: "gc1",
        goalId: "g1",
        memberId: "m2",
        amount: 10000,
        date: "2026-12-01",
        note: "Aporte inicial",
      },
    ],
    goalContributionSummary: {
      g1: { total: 30000, byMember: { m1: 20000, m2: 10000 }, count: 3, lastDate: "2026-12-01" },
    },
    transactions: [
      {
        id: "t1",
        kind: "expense",
        amount: 18390,
        date: "2026-12-10",
        accountId: "a1",
        description: "Mercado",
        status: "completed",
      },
      {
        id: "t2",
        kind: "expense",
        amount: 5000,
        date: "2026-11-05",
        accountId: "a1",
        description: "Almoço",
        status: "completed",
        splits: [
          { memberId: "m1", amount: 2500 },
          { memberId: "m2", amount: 2500 },
        ],
        splitMode: "equal",
      },
    ],
    expenseSplit: {
      members: dec,
      unassignedPaid: 0,
      unassignedShare: 0,
      totalExpense: 18390,
      splitExpense: 18390,
      unsplitExpense: 0,
      months: {
        "2026-11": {
          members: nov,
          unassignedPaid: 0,
          unassignedShare: 0,
          totalExpense: 5000,
          splitExpense: 5000,
          unsplitExpense: 0,
        },
        "2026-12": {
          members: dec,
          unassignedPaid: 0,
          unassignedShare: 0,
          totalExpense: 18390,
          splitExpense: 18390,
          unsplitExpense: 0,
        },
      },
    },
    ...overrides,
  };
}

function renderFamily(overrides: Record<string, any> = {}, props: Record<string, any> = {}) {
  const execute = props.execute || vi.fn(async () => ({}));
  const simulate = props.simulate || vi.fn(async () => ({}));
  const call = props.call || vi.fn(async () => undefined);
  const refreshState = props.refreshState || vi.fn(async () => undefined);
  const onSessionExit = props.onSessionExit || vi.fn();
  render(
    <SnackbarProvider>
      <FamilyPage
        state={makeState(overrides)}
        execute={execute}
        simulate={simulate}
        call={call}
        refreshState={refreshState}
        onSessionExit={onSessionExit}
      />
    </SnackbarProvider>,
  );
  return { execute, simulate, call, refreshState, onSessionExit };
}

describe("FamilyPage — perfis", () => {
  it("renderiza o perfil ativo, o papel traduzido e o integrante vinculado", () => {
    renderFamily();
    expect(screen.getByText("Perfil ativo agora")).toBeTruthy();
    expect(screen.getAllByText("Carla").length).toBeGreaterThan(0);
    expect(screen.getAllByText("Proprietário").length).toBeGreaterThan(0);
    expect(screen.getByText(/Integrante vinculado: Ana/)).toBeTruthy();
    expect(screen.getByText("PIN ativo")).toBeTruthy();
  });

  it("cria o primeiro perfil no modo legado, entra com family_select_user e atualiza o estado", async () => {
    const execute = vi.fn(async () => ({
      users: [
        { id: "u-new", name: "Duda", role: "owner", active: true, hasPin: true },
      ],
    }));
    const { call, refreshState } = renderFamily(
      {
        users: [],
        privacy: {
          legacy: true,
          restricted: false,
          userId: null,
          name: "",
          role: "owner",
          memberId: "",
          readOnly: false,
          modules: ownerPermissions.modules,
          permissions: {
            manageUsers: true,
            viewAggregates: true,
            exportData: true,
            manageIntegrations: true,
            readOnly: false,
          },
        },
      },
      { execute },
    );

    expect(screen.getByText("Sem perfis")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Novo perfil" }));
    fireEvent.change(screen.getByLabelText("Nome do perfil"), {
      target: { value: "Duda" },
    });
    fireEvent.change(screen.getByLabelText(/PIN do perfil/), {
      target: { value: "1234" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Criar perfil" }));

    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "users",
      item: expect.objectContaining({
        name: "Duda",
        role: "owner",
        active: true,
        pin: "1234",
        permissions: expect.objectContaining({
          modules: expect.objectContaining({ overview: true, sync: true }),
          manageUsers: true,
          readOnly: false,
        }),
      }),
    });
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("family_select_user", {
        userId: "u-new",
        pin: "1234",
      }),
    );
    expect(refreshState).toHaveBeenCalledTimes(1);
    expect(execute.mock.invocationCallOrder[0]).toBeLessThan(
      call.mock.invocationCallOrder[0],
    );
    expect(call.mock.invocationCallOrder[0]).toBeLessThan(
      refreshState.mock.invocationCallOrder[0],
    );
    expect(
      await screen.findByText("Primeiro perfil criado. Sessão iniciada."),
    ).toBeTruthy();
  });

  it("primeiro perfil: se execute não devolve o snapshot, localiza o id via snapshot somente leitura", async () => {
    const execute = vi.fn(async () => undefined);
    const simulate = vi.fn(async (action: any) =>
      action.type === "snapshot"
        ? { users: [{ id: "u-snap", name: "Duda", role: "owner", active: true, hasPin: false }] }
        : {},
    );
    const { call, refreshState } = renderFamily(
      {
        users: [],
        privacy: {
          legacy: true,
          restricted: false,
          userId: null,
          name: "",
          role: "owner",
          memberId: "",
          readOnly: false,
          modules: ownerPermissions.modules,
          permissions: {
            manageUsers: true,
            viewAggregates: true,
            exportData: true,
            manageIntegrations: true,
            readOnly: false,
          },
        },
      },
      { execute, simulate },
    );
    fireEvent.click(screen.getByRole("button", { name: "Novo perfil" }));
    fireEvent.change(screen.getByLabelText("Nome do perfil"), {
      target: { value: "Duda" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Criar perfil" }));
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("family_select_user", {
        userId: "u-snap",
        pin: undefined,
      }),
    );
    expect(refreshState).toHaveBeenCalledTimes(1);
  });

  it("proprietário cria adulto com matriz de permissões e PIN, sem trocar de sessão", async () => {
    const execute = vi.fn(async (_action: any) => ({}));
    const { call, refreshState } = renderFamily({}, { execute });

    fireEvent.click(screen.getByRole("button", { name: "Novo perfil" }));
    fireEvent.change(screen.getByLabelText("Nome do perfil"), {
      target: { value: "Eva" },
    });
    fireEvent.change(screen.getByLabelText("Papel do perfil"), {
      target: { value: "adult" },
    });
    fireEvent.change(screen.getByLabelText(/PIN do perfil/), {
      target: { value: "4321" },
    });
    // Adulto: importações desligado por padrão; desliga também "Exportar dados".
    expect(
      (screen.getByLabelText("Importações") as HTMLInputElement).checked,
    ).toBe(false);
    fireEvent.click(screen.getByLabelText("Exportar dados"));
    fireEvent.click(screen.getByRole("button", { name: "Criar perfil" }));

    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    const action = execute.mock.calls[0][0];
    expect(action.type).toBe("put");
    expect(action.collection).toBe("users");
    expect(action.item).toMatchObject({
      name: "Eva",
      role: "adult",
      active: true,
      pin: "4321",
      permissions: {
        modules: { overview: true, imports: false, openFinance: false, sync: false },
        readOnly: false,
        manageUsers: false,
        viewAggregates: true,
        exportData: false,
        manageIntegrations: false,
      },
    });
    expect(call).not.toHaveBeenCalledWith(
      "family_select_user",
      expect.anything(),
    );
    expect(refreshState).not.toHaveBeenCalled();
  });

  it("adulto sem manageUsers não vê “Novo perfil” nem edição, mas vê os integrantes", () => {
    renderFamily({
      privacy: {
        legacy: false,
        restricted: true,
        userId: "u2",
        name: "Bruno",
        role: "adult",
        memberId: "m2",
        readOnly: false,
        modules: ownerPermissions.modules,
        permissions: {
          manageUsers: false,
          viewAggregates: true,
          exportData: true,
          manageIntegrations: false,
          readOnly: false,
        },
      },
      users: [
        ownerUser,
        {
          id: "u2",
          name: "Bruno",
          role: "adult",
          memberId: "m2",
          active: true,
          hasPin: false,
          permissions: ownerPermissions,
        },
      ],
    });

    expect(screen.queryByRole("button", { name: "Novo perfil" })).toBeNull();
    expect(screen.queryByLabelText(/Editar perfil/)).toBeNull();
    expect(screen.queryByRole("button", { name: /Editar perfil/ })).toBeNull();
    expect(screen.getByText(/não tem permissão para gerenciar perfis/)).toBeTruthy();
    expect(screen.getAllByText("Bruno").length).toBeGreaterThan(0);
    expect(screen.getByText("Sem PIN")).toBeTruthy();
  });

  it("não permite desativar o próprio perfil ativo", () => {
    renderFamily();
    const deactivate = screen.getByRole("button", {
      name: "Desativar perfil Carla",
    }) as HTMLButtonElement;
    expect(deactivate.disabled).toBe(true);
  });

  it("trocar perfil chama family_logout e onSessionExit", async () => {
    const { call, onSessionExit } = renderFamily();
    fireEvent.click(screen.getByRole("button", { name: "Trocar perfil" }));
    await waitFor(() => expect(call).toHaveBeenCalledWith("family_logout"));
    expect(onSessionExit).toHaveBeenCalledTimes(1);
  });
});

describe("FamilyPage — integrantes, objetivos e aportes", () => {
  it("adiciona integrante via execute na coleção members", async () => {
    const execute = vi.fn(async () => ({}));
    renderFamily({}, { execute });
    fireEvent.change(screen.getByLabelText("Nome do novo integrante"), {
      target: { value: "Clara" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Adicionar integrante" }));
    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "members",
      item: { name: "Clara" },
    });
    expect(await screen.findByText("Integrante adicionado.")).toBeTruthy();
  });

  it("registra aporte chamando execute com a coleção goalContributions", async () => {
    const execute = vi.fn(async () => ({}));
    renderFamily({}, { execute });

    fireEvent.change(screen.getByLabelText("Valor do aporte (R$)"), {
      target: { value: "250,00" },
    });
    fireEvent.change(screen.getByLabelText("Observação do aporte (opcional)"), {
      target: { value: "Mesada" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Registrar aporte" }));

    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "goalContributions",
      item: {
        goalId: "g1",
        memberId: "m1",
        amount: 25000,
        date: "2026-12-22",
        note: "Mesada",
      },
    });
    expect(await screen.findByText("Aporte registrado.")).toBeTruthy();
  });

  it("altera a visibilidade do objetivo enviando o objetivo completo", async () => {
    const execute = vi.fn(async () => ({}));
    renderFamily({}, { execute });
    fireEvent.change(
      screen.getByLabelText("Visibilidade do objetivo Viagem"),
      { target: { value: "private" } },
    );
    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "goals",
      item: expect.objectContaining({
        id: "g1",
        name: "Viagem",
        visibility: "private",
      }),
    });
  });

  it("mostra o resumo de aportes por integrante no objetivo", () => {
    renderFamily();
    expect(screen.getByText(/Ana: R\$ 200,00/)).toBeTruthy();
    expect(screen.getByText(/Bruno: R\$ 100,00/)).toBeTruthy();
    expect(screen.getByText("Aporte inicial")).toBeTruthy();
  });
});

describe("FamilyPage — divisão de despesas", () => {
  it("exibe o resumo do mês padrão e troca de mês pelo seletor", () => {
    renderFamily();
    const monthSelect = screen.getByLabelText("Mês da divisão") as HTMLSelectElement;
    expect(monthSelect.value).toBe("2026-12");

    const anaRow = screen
      .getAllByText("Ana")
      .map((el) => el.closest("tr"))
      .find((tr) => tr?.textContent?.includes("a receber"));
    expect(anaRow?.textContent).toContain("a receber");
    expect(anaRow?.textContent).toContain("100,00");
    expect(anaRow?.textContent).toContain("60,00");
    expect(screen.getByText(/Saldo positivo significa/)).toBeTruthy();

    fireEvent.change(monthSelect, { target: { value: "2026-11" } });
    const anaNovRow = screen
      .getAllByText("Ana")
      .map((el) => el.closest("tr"))
      .find((tr) => tr?.textContent?.includes("50,00"));
    expect(anaNovRow?.textContent).toContain("50,00");
    expect(monthSelect.value).toBe("2026-11");
  });

  it("calcula a divisão com simulate e aplica com execute enviando splits", async () => {
    const execute = vi.fn(async () => ({}));
    const simulate = vi.fn(async () => ({
      expenseSplitPreview: {
        amount: 18390,
        method: "equal",
        splits: [
          { memberId: "m1", amount: 9195, shareBps: 5000 },
          { memberId: "m2", amount: 9195, shareBps: 5000 },
        ],
        incomes: {},
        warnings: [],
      },
    }));
    renderFamily({}, { execute, simulate });

    fireEvent.click(screen.getByRole("button", { name: "Calcular divisão" }));
    expect(await screen.findByText("Prévia da divisão")).toBeTruthy();
    expect(simulate).toHaveBeenCalledWith({
      type: "expense_split_preview",
      parameters: {
        expenseId: "t1",
        method: "equal",
        memberIds: ["m1", "m2"],
      },
    });
    expect(screen.getAllByText(/91,95/).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "Aplicar divisão" }));
    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "transactions",
      item: expect.objectContaining({
        id: "t1",
        description: "Mercado",
        splits: [
          { memberId: "m1", amount: 9195 },
          { memberId: "m2", amount: 9195 },
        ],
        splitMode: "equal",
      }),
    });
    expect(await screen.findByText("Divisão aplicada.")).toBeTruthy();
  });

  it("mostra o erro retornado pelo cálculo da divisão", async () => {
    const simulate = vi.fn(async () => {
      throw new Error("Divisão de despesas exige conta em reais (BRL).");
    });
    renderFamily({}, { simulate });
    fireEvent.click(screen.getByRole("button", { name: "Calcular divisão" }));
    expect(
      await screen.findByText(/exige conta em reais/),
    ).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain("BRL");
  });

  it("remove a divisão de uma despesa já dividida", async () => {
    const execute = vi.fn(async () => ({}));
    renderFamily({}, { execute });
    fireEvent.click(
      screen.getByRole("button", { name: "Remover divisão de Almoço" }),
    );
    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "transactions",
      item: expect.objectContaining({ id: "t2", splits: [] }),
    });
    expect(await screen.findByText("Divisão removida.")).toBeTruthy();
  });
});

describe("FamilyPage — dependentes e dados familiares (7.1)", () => {
  it("exibe relacionamento, nascimento, dependência e responsáveis na tabela", () => {
    renderFamily({
      members: [
        { id: "m1", name: "Ana", relationship: "mãe", isDependent: false, guardianIds: [] },
        {
          id: "m3",
          name: "Clara",
          relationship: "filha",
          birthDate: "2015-05-20",
          isDependent: true,
          guardianIds: ["m1"],
        },
      ],
    });
    expect(screen.getByText("Relacionamento")).toBeTruthy();
    expect(screen.getByText("filha")).toBeTruthy();
    expect(screen.getAllByText("Dependente").length).toBeGreaterThan(0);
    const claraRow = screen
      .getAllByText("Clara")
      .map((el) => el.closest("tr"))
      .find((tr) => tr?.textContent?.includes("filha"));
    expect(claraRow?.textContent).toContain("Ana");
    expect(claraRow?.textContent).toContain("2015");
  });

  it("cadastra integrante com relacionamento, nascimento, dependência e responsáveis", async () => {
    const execute = vi.fn(async () => ({}));
    renderFamily({}, { execute });
    fireEvent.change(screen.getByLabelText("Nome do novo integrante"), {
      target: { value: "Clara" },
    });
    fireEvent.change(screen.getByLabelText("Relacionamento do novo integrante"), {
      target: { value: "filha" },
    });
    fireEvent.change(screen.getByLabelText("Data de nascimento do novo integrante"), {
      target: { value: "2015-05-20" },
    });
    fireEvent.click(screen.getByLabelText(/Novo integrante dependente/));
    // Primeira caixa "Ana" do formulário de responsáveis do novo integrante.
    fireEvent.click(screen.getAllByRole("checkbox", { name: "Ana" })[0]);
    fireEvent.click(screen.getByRole("button", { name: "Adicionar integrante" }));

    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "members",
      item: {
        name: "Clara",
        relationship: "filha",
        birthDate: "2015-05-20",
        isDependent: true,
        guardianIds: ["m1"],
      },
    });
    expect(await screen.findByText("Integrante adicionado.")).toBeTruthy();
  });

  it("edita os dados familiares ao renomear, preservando o id", async () => {
    const execute = vi.fn(async () => ({}));
    renderFamily({}, { execute });
    fireEvent.click(screen.getByRole("button", { name: "Renomear integrante Ana" }));
    fireEvent.change(screen.getByLabelText("Novo nome do integrante"), {
      target: { value: "Ana Maria" },
    });
    fireEvent.change(screen.getByLabelText("Relacionamento do integrante"), {
      target: { value: "mãe" },
    });
    fireEvent.change(screen.getByLabelText("Data de nascimento do integrante"), {
      target: { value: "1990-04-02" },
    });
    fireEvent.click(screen.getByLabelText(/Integrante dependente/));
    fireEvent.click(screen.getByRole("button", { name: "Salvar" }));

    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "members",
      item: expect.objectContaining({
        id: "m1",
        name: "Ana Maria",
        relationship: "mãe",
        birthDate: "1990-04-02",
        isDependent: true,
        guardianIds: [],
      }),
    });
  });

  it("mostra o bloqueio do backend ao excluir integrante com vínculos", async () => {
    const execute = vi.fn(async () => {
      throw new Error("Registro possui vínculos e não pode ser excluído");
    });
    renderFamily({}, { execute });
    fireEvent.click(screen.getByRole("button", { name: "Excluir integrante Ana" }));
    expect(
      await screen.findByRole("button", { name: "Confirmar exclusão" }),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Confirmar exclusão" }));
    expect(
      await screen.findByText(/Registro possui vínculos e não pode ser excluído/),
    ).toBeTruthy();
  });
});

describe("FamilyPage — somente leitura", () => {
  it("esconde ações de escrita e desabilita aplicar divisão", async () => {
    const simulate = vi.fn(async () => ({
      expenseSplitPreview: {
        amount: 18390,
        method: "equal",
        splits: [
          { memberId: "m1", amount: 9195, shareBps: 5000 },
          { memberId: "m2", amount: 9195, shareBps: 5000 },
        ],
        incomes: {},
        warnings: [],
      },
    }));
    renderFamily(
      {
        privacy: {
          legacy: false,
          restricted: true,
          userId: "u3",
          name: "Teo",
          role: "dependent",
          memberId: "m2",
          readOnly: true,
          modules: {},
          permissions: {
            manageUsers: false,
            viewAggregates: false,
            exportData: false,
            manageIntegrations: false,
            readOnly: true,
          },
        },
        users: [
          {
            id: "u3",
            name: "Teo",
            role: "dependent",
            memberId: "m2",
            active: true,
            hasPin: false,
          },
        ],
      },
      { simulate },
    );

    expect(screen.getByText("Somente leitura")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Novo perfil" })).toBeNull();
    expect(
      screen.queryByRole("button", { name: "Registrar aporte" }),
    ).toBeNull();
    expect(
      screen.queryByRole("button", { name: /Remover divisão/ }),
    ).toBeNull();
    expect(
      screen.queryByLabelText(/Visibilidade do objetivo/),
    ).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Calcular divisão" }));
    expect(await screen.findByText("Prévia da divisão")).toBeTruthy();
    const apply = screen.getByRole("button", {
      name: "Aplicar divisão",
    }) as HTMLButtonElement;
    expect(apply.disabled).toBe(true);
    // Trocar de perfil continua permitido em modo somente leitura.
    expect(
      screen.getByRole("button", { name: "Trocar perfil" }),
    ).toBeTruthy();
  });
});

describe("FamilyPage — ações complementares", () => {
  it("desativa outro perfil enviando o usuário com active=false", async () => {
    const execute = vi.fn(async () => ({}));
    renderFamily(
      {
        users: [
          ownerUser,
          {
            id: "u2",
            name: "Bruno",
            role: "adult",
            memberId: "m2",
            active: true,
            hasPin: false,
            permissions: ownerPermissions,
          },
        ],
      },
      { execute },
    );
    const button = screen.getByRole("button", {
      name: "Desativar perfil Bruno",
    }) as HTMLButtonElement;
    expect(button.disabled).toBe(false);
    fireEvent.click(button);
    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "users",
      item: expect.objectContaining({ id: "u2", name: "Bruno", active: false }),
    });
  });

  it("renomeia integrante preservando o id", async () => {
    const execute = vi.fn(async () => ({}));
    renderFamily({}, { execute });
    fireEvent.click(
      screen.getByRole("button", { name: "Renomear integrante Ana" }),
    );
    fireEvent.change(screen.getByLabelText("Novo nome do integrante"), {
      target: { value: "Ana Maria" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Salvar" }));
    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "members",
      item: expect.objectContaining({ id: "m1", name: "Ana Maria" }),
    });
  });

  it("exclui aporte somente após confirmar", async () => {
    const execute = vi.fn(async () => ({}));
    renderFamily({}, { execute });
    fireEvent.click(screen.getByRole("button", { name: "Excluir aporte" }));
    expect(
      await screen.findByRole("button", { name: "Confirmar exclusão" }),
    ).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Confirmar exclusão" }));
    await waitFor(() => expect(execute).toHaveBeenCalledTimes(1));
    expect(execute).toHaveBeenCalledWith({
      type: "delete",
      collection: "goalContributions",
      id: "gc1",
    });
  });

  it("calcula divisão personalizada enviando splits validados", async () => {
    const simulate = vi.fn(async () => ({
      expenseSplitPreview: {
        amount: 18390,
        method: "custom",
        splits: [
          { memberId: "m1", amount: 10000, shareBps: 5438 },
          { memberId: "m2", amount: 8390, shareBps: 4562 },
        ],
        incomes: {},
        warnings: [],
      },
    }));
    renderFamily({}, { simulate });

    fireEvent.click(screen.getByLabelText("Personalizado"));
    fireEvent.change(screen.getByLabelText("Valor para Ana (R$)"), {
      target: { value: "100,00" },
    });
    fireEvent.change(screen.getByLabelText("Valor para Bruno (R$)"), {
      target: { value: "83,90" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Calcular divisão" }));

    await waitFor(() => expect(simulate).toHaveBeenCalledTimes(1));
    expect(simulate).toHaveBeenCalledWith({
      type: "expense_split_preview",
      parameters: {
        expenseId: "t1",
        method: "custom",
        memberIds: ["m1", "m2"],
        splits: [
          { memberId: "m1", amount: 10000 },
          { memberId: "m2", amount: 8390 },
        ],
      },
    });
    expect(await screen.findByText("Prévia da divisão")).toBeTruthy();
  });
});

describe("ProfileGate", () => {
  const profiles = [
    { id: "u1", name: "Carla", role: "owner", hasPin: true, active: true, memberId: "m1" },
    { id: "u2", name: "Bruno", role: "adult", hasPin: false, active: true },
    { id: "u3", name: "Inativo", role: "adult", hasPin: false, active: false },
  ];

  it("mostra apenas perfis ativos com nome e papel", () => {
    render(
      <ProfileGate
        profiles={profiles}
        familyName="Família Silva"
        onSelect={vi.fn()}
        onLock={vi.fn()}
      />,
    );
    expect(screen.getByText("Família Silva")).toBeTruthy();
    expect(screen.getByText("Carla")).toBeTruthy();
    expect(screen.getByText("Bruno")).toBeTruthy();
    expect(screen.queryByText("Inativo")).toBeNull();
    expect(screen.getByText(/Proprietário/)).toBeTruthy();
  });

  it("exige PIN quando o perfil tem PIN e chama onSelect com userId e PIN", async () => {
    const onSelect = vi.fn(async () => undefined);
    render(<ProfileGate profiles={profiles} onSelect={onSelect} onLock={vi.fn()} />);

    expect(screen.queryByLabelText("PIN do perfil")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /Selecionar perfil Carla/ }));
    const pinInput = screen.getByLabelText("PIN do perfil") as HTMLInputElement;
    expect(pinInput.type).toBe("password");

    fireEvent.click(screen.getByRole("button", { name: "Entrar" }));
    expect(
      await screen.findByText(/Informe o PIN do perfil/),
    ).toBeTruthy();
    expect(onSelect).not.toHaveBeenCalled();

    fireEvent.change(pinInput, { target: { value: "1234" } });
    fireEvent.click(screen.getByRole("button", { name: "Entrar" }));
    await waitFor(() => expect(onSelect).toHaveBeenCalledTimes(1));
    expect(onSelect).toHaveBeenCalledWith("u1", "1234");
  });

  it("perfil sem PIN entra com um clique e chama onSelect sem PIN", async () => {
    const onSelect = vi.fn(async () => undefined);
    render(<ProfileGate profiles={profiles} onSelect={onSelect} onLock={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: /Entrar como Bruno/ }));
    await waitFor(() => expect(onSelect).toHaveBeenCalledTimes(1));
    expect(onSelect).toHaveBeenCalledWith("u2", undefined);
    expect(screen.queryByLabelText("PIN do perfil")).toBeNull();
  });

  it("exibe erro e desabilita botões quando busy", () => {
    const onLock = vi.fn();
    render(
      <ProfileGate
        profiles={profiles}
        busy
        error="PIN incorreto."
        onSelect={vi.fn()}
        onLock={onLock}
      />,
    );
    expect(screen.getByRole("alert").textContent).toContain("PIN incorreto.");
    expect(
      (screen.getByRole("button", { name: /Bloquear espaço/ }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
    expect(
      (screen.getByRole("button", { name: /Carla/ }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it("chama onLock ao bloquear o espaço", () => {
    const onLock = vi.fn();
    render(
      <ProfileGate profiles={profiles} onSelect={vi.fn()} onLock={onLock} />,
    );
    fireEvent.click(screen.getByRole("button", { name: /Bloquear espaço/ }));
    expect(onLock).toHaveBeenCalledTimes(1);
  });
});
