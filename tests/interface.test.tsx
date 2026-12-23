// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import App from "../src/App";

let exists = false;
let locked = true;
let password = "";
let state: any;
let calls: any[] = [];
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
      const a = args.action;
      if (a.type === "put") {
        state[a.collection].push(a.item);
      } else if (a.type === "import_batch") {
        state.transactions.push(
          ...a.rows.map((r: any, i: number) => ({
            ...r,
            id: `import-${i}`,
            accountId: a.accountId,
          })),
        );
        state.importBatches.push({ id: "batch", count: a.rows.length });
      }
      return structuredClone(state);
    }
  },
}));
vi.mock("../src/features/Evolution", () => ({ default: () => null }));
beforeEach(() => {
  localStorage.clear();
  document.documentElement.removeAttribute("data-theme");
  document.documentElement.removeAttribute("data-motion");
  exists = false;
  locked = true;
  password = "";
  calls = [];
  state = {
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
async function addAccount(u: ReturnType<typeof userEvent.setup>) {
  await u.click(screen.getByRole("button", { name: "Contas" }));
  await u.click(screen.getByRole("button", { name: "Nova conta" }));
  await u.type(screen.getByLabelText("Nome da conta"), "Conta principal");
  await u.selectOptions(screen.getByLabelText("Tipo"), "checking");
  await u.type(screen.getByLabelText("Saldo inicial"), "1500");
  await u.click(screen.getByRole("button", { name: "Salvar" }));
  await screen.findByText("Conta principal");
  expect(await screen.findByText("Conta cadastrada.")).toBeTruthy();
}
describe("Fluxos de interface", () => {
  it("cria, bloqueia, recusa senha incorreta e desbloqueia", async () => {
    const u = await create();
    expect(calls.find((c) => c.command === "create")?.args).toEqual({
      name: "Família Silva",
      password: "senha-segura-123",
    });
    await u.click(screen.getByRole("button", { name: "Bloquear espaço" }));
    await screen.findByText("Bem-vindo de volta");
    await u.type(screen.getByLabelText("Senha mestra"), "errada");
    await u.click(screen.getByRole("button", { name: "Desbloquear" }));
    await screen.findByText(/Senha incorreta/);
    await u.clear(screen.getByLabelText("Senha mestra"));
    await u.type(screen.getByLabelText("Senha mestra"), "senha-segura-123");
    await u.click(screen.getByRole("button", { name: "Desbloquear" }));
    await screen.findByText("Patrimônio estimado");
  });
  it("cadastra conta e despesa com valores em centavos", async () => {
    const u = await create();
    await addAccount(u);
    expect(state.accounts[0]).toMatchObject({
      name: "Conta principal",
      initialBalance: 150000,
    });
    await u.click(screen.getByRole("button", { name: "Transações" }));
    // Navegação comum preserva a notificação da operação concluída.
    expect(screen.queryByText("Conta cadastrada.")).toBeTruthy();
    await u.click(screen.getByRole("button", { name: "Nova transação" }));
    await u.type(screen.getByLabelText("Descrição"), "Mercado");
    await u.selectOptions(screen.getByLabelText("Tipo"), "expense");
    await u.type(screen.getByLabelText("Valor"), "42.35");
    await u.type(screen.getByLabelText("Data"), "2024-03-01");
    await u.selectOptions(screen.getByLabelText("Conta"), state.accounts[0].id);
    await u.click(screen.getByRole("button", { name: "Salvar" }));
    await screen.findByText("Mercado");
    expect(state.transactions[0]).toMatchObject({
      description: "Mercado",
      amount: 4235,
      kind: "expense",
      accountId: state.accounts[0].id,
    });
  });
  it("mapeia e importa um extrato CSV para a conta selecionada", async () => {
    const u = await create();
    await addAccount(u);
    await u.click(screen.getByRole("button", { name: "Importações" }));
    await u.selectOptions(screen.getByLabelText("Conta"), state.accounts[0].id);
    const file = new File(
      [
        "Data;Descrição;Valor\n01/03/2024;Mercado;-42,35\n02/03/2024;Salário;5.000,00",
      ],
      "extrato.csv",
      { type: "text/csv" },
    );
    Object.defineProperty(file, "arrayBuffer", {
      value: async () =>
        new TextEncoder().encode(
          "Data;Descrição;Valor\n01/03/2024;Mercado;-42,35\n02/03/2024;Salário;5.000,00",
        ).buffer,
    });
    fireEvent.change(document.querySelector("input[type=file]")!, {
      target: { files: [file] },
    });
    await screen.findByText("Colunas do arquivo");
    await u.selectOptions(screen.getByLabelText("Descrição"), "1");
    await u.selectOptions(screen.getByLabelText("Valor"), "2");
    await u.click(screen.getByRole("button", { name: "Gerar prévia" }));
    await screen.findByText("Mercado");
    await u.click(
      screen.getByRole("button", { name: "Importar novas movimentações" }),
    );
    await waitFor(() => expect(state.transactions).toHaveLength(2));
    expect(state.transactions).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          description: "Mercado",
          kind: "expense",
          amount: 4235,
        }),
        expect.objectContaining({
          description: "Salário",
          kind: "income",
          amount: 500000,
        }),
      ]),
    );
  });
  it("persiste tema, movimento reduzido e privacidade pelas configurações", async () => {
    const u = await create();
    await u.click(screen.getByRole("button", { name: "Configurações" }));
    fireEvent.change(screen.getByLabelText("Tema"), {
      target: { value: "dark" },
    });
    await waitFor(() =>
      expect(document.documentElement.dataset.theme).toBe("dark"),
    );
    expect(document.querySelector(".shell.dark")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Movimento"), {
      target: { value: "reduced" },
    });
    await waitFor(() =>
      expect(document.documentElement.dataset.motion).toBe("reduced"),
    );
    fireEvent.change(screen.getByLabelText("Valores financeiros"), {
      target: { value: "true" },
    });
    expect(document.querySelector(".shell.private")).toBeTruthy();
    expect(localStorage.getItem("theme")).toBe("dark");
    expect(localStorage.getItem("motion")).toBe("reduced");
    expect(localStorage.getItem("hidden")).toBe("true");
  });

  it("abre orçamento e simula cenários sem substituir o snapshot", async () => {
    const u = await create();
    await u.click(screen.getByRole("button", { name: "Orçamento" }));
    expect(screen.getByRole("heading", { name: "Orçamento" })).toBeTruthy();
    await u.click(screen.getByRole("button", { name: "Simulações" }));
    await u.click(screen.getByRole("button", { name: "Simular cenários" }));
    await waitFor(() =>
      expect(
        calls.filter(
          (c) => c.command === "execute" && c.args?.action?.type === "simulate",
        ),
      ).toHaveLength(2),
    );
    expect(screen.getByRole("button", { name: "Objetivos" })).toBeTruthy();
  });
});

it("separa a consulta histórica do estado atual e restringe a reserva em BRL", async () => {
  state.accounts = [
    { id: "a", name: "Conta em euros", currency: "EUR" },
    { id: "b", name: "Conta em reais" },
  ];
  state.portfolio = { date: "2024-01-01", rows: [], netWorth: 150000 };
  const u = await create();
  await u.click(screen.getByRole("button", { name: "Patrimônio" }));
  state.portfolio = { date: "2023-01-01", rows: [], netWorth: 100000 };
  fireEvent.change(screen.getByLabelText("Data de consulta"), {
    target: { value: "2023-01-01" },
  });
  await u.click(screen.getByRole("button", { name: "Consultar" }));
  await screen.findByText("Data efetiva: 2023-01-01");
  await u.click(screen.getByRole("button", { name: "Objetivos" }));
  await u.click(screen.getByRole("button", { name: "Novo objetivo" }));
  const options = within(screen.getByLabelText("Conta vinculada"));
  expect(options.queryByText("Conta em euros")).toBeNull();
  expect(options.getByText("Conta em reais")).toBeTruthy();
  expect(calls.filter((c) => c.args?.action?.type === "snapshot")).toHaveLength(
    1,
  );
});

it("descarta a prévia de posições se o arquivo seguinte for inválido", async () => {
  state.accounts = [{ id: "c", name: "Corretora" }];
  state.members = [{ id: "m", name: "Ana" }];
  const u = await create();
  await u.click(screen.getByRole("button", { name: "Importações" }));
  const upload = async (text: string) => {
    const file = new File([text], "teste.csv", { type: "text/csv" });
    Object.defineProperty(file, "arrayBuffer", {
      value: async () => new TextEncoder().encode(text).buffer,
    });
    await u.upload(screen.getByLabelText("Arquivo CSV de posições"), file);
  };
  await upload(
    "name;accountId;memberId;symbol;custodian;assetClass;currency;amount;date\nFundo;Corretora;Ana;ABC;Corretora;ETF;BRL;100,00;2023-01-01",
  );
  await u.click(await screen.findByText("Gerar prévia"));
  expect(await screen.findByText("Confirmar importação")).toBeTruthy();
  await upload("arquivo inválido");
  await screen.findByRole("alert");
  expect(screen.queryByText("Confirmar importação")).toBeNull();
});

it("limita a tabela de 100 mil registros e mostra proventos como entradas", async () => {
  state.transactions = Array.from({ length: 99999 }, (_, i) => ({
    id: String(i),
    kind: "expense",
    amount: 10,
    description: "Compra " + i,
    date: "2023-01-01",
  }));
  state.transactions.push({
    id: "div",
    kind: "investment_redemption",
    dividend: true,
    amount: 1234,
    date: "2023-01-01",
    investmentId: "fund",
  });
  state.investments = [{ id: "fund", name: "Fundo de teste" }];
  const u = await create();
  expect(screen.getByText("Provento").closest("tr")?.textContent).toContain(
    "+",
  );
  await u.click(screen.getByRole("button", { name: "Transações" }));
  expect(screen.getAllByRole("row")).toHaveLength(101);
  await u.click(screen.getByText("Próxima"));
  expect(screen.getByText("Compra 100")).toBeTruthy();
  fireEvent.change(screen.getByPlaceholderText("Buscar..."), {
    target: { value: "provento" },
  });
  expect(screen.getByText("Fundo de teste")).toBeTruthy();
  expect(screen.queryByText("Editar")).toBeNull();
}, 15000);
