// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import TagsManager from "../src/features/Tags";
import Reports from "../src/imports/Reports";
import { SnackbarProvider } from "../src/components/Snackbar";
import App from "../src/App";

vi.mock("echarts/core", () => ({
  use: () => {},
  init: () => ({ setOption: () => {}, resize: () => {}, dispose: () => {} }),
}));
vi.mock("echarts/charts", () => ({ PieChart: {}, LineChart: {} }));
vi.mock("echarts/components", () => ({
  GridComponent: {},
  TooltipComponent: {},
  LegendComponent: {},
}));
vi.mock("echarts/renderers", () => ({ CanvasRenderer: {} }));
vi.mock("../src/features/Evolution", () => ({ default: () => null }));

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
        (state[a.collection] = state[a.collection] || []).push(a.item);
      }
      if (a.type === "delete") {
        state[a.collection] = (state[a.collection] || []).filter(
          (x: any) => x.id !== a.id,
        );
      }
      return structuredClone(state);
    }
  },
}));

afterEach(cleanup);
beforeEach(() => {
  localStorage.clear();
  document.documentElement.removeAttribute("data-theme");
  document.documentElement.removeAttribute("data-motion");
  exists = false;
  locked = true;
  password = "";
  calls = [];
  state = {
    accounts: [
      { id: "a1", name: "Conta Corrente", currency: "BRL", initialBalance: 100000 },
    ],
    transactions: [
      {
        id: "tx1",
        kind: "expense",
        accountId: "a1",
        amount: 1000,
        amountBrl: 1000,
        date: "2026-01-10",
        description: "Hotel",
        status: "realized",
        categoryId: "food",
        tagIds: ["tag-viagem"],
      },
      {
        id: "tx2",
        kind: "expense",
        accountId: "a1",
        amount: 5000,
        amountBrl: 5000,
        date: "2026-01-11",
        description: "Mercado",
        status: "realized",
        categoryId: "food",
        tagIds: [],
      },
    ],
    categories: [{ id: "food", name: "Alimentação", kind: "expense" }],
    members: [{ id: "m1", name: "Ana" }],
    goals: [],
    investments: [],
    cards: [],
    recurrences: [],
    importRules: [],
    importBatches: [],
    assets: [],
    tags: [
      { id: "tag-viagem", name: "Viagem", color: "#112233" },
      { id: "tag-trabalho", name: "Trabalho" },
    ],
    summary: { netWorth: 0, balances: { a1: 94000 } },
  };
});

describe("Tags: gerenciamento (Fase 3.4)", () => {
  it("lista tags com uso e cria/edita/remove pelo formulário", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    render(
      <SnackbarProvider>
        <TagsManager state={state} execute={execute} />
      </SnackbarProvider>,
    );
    expect(await screen.findByText("Viagem")).toBeTruthy();
    expect(screen.getByText("1 lançamento(s)")).toBeTruthy();

    fireEvent.change(screen.getByLabelText("Nome da tag"), {
      target: { value: "Saúde" },
    });
    fireEvent.change(screen.getByLabelText("Cor da tag"), {
      target: { value: "#00ff00" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Adicionar tag" }));
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith({
        type: "put",
        collection: "tags",
        item: { name: "Saúde", color: "#00ff00" },
      }),
    );
    expect(await screen.findByText("Tag criada.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Fechar notificação" }));

    fireEvent.click(screen.getByRole("button", { name: "Editar tag Viagem" }));
    const nameInput = screen.getByLabelText("Nome da tag") as HTMLInputElement;
    expect(nameInput.value).toBe("Viagem");
    fireEvent.change(nameInput, { target: { value: "Viagem 2026" } });
    fireEvent.click(screen.getByRole("button", { name: "Salvar tag" }));
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith({
        type: "put",
        collection: "tags",
        item: expect.objectContaining({ id: "tag-viagem", name: "Viagem 2026" }),
      }),
    );
    expect(await screen.findByText("Tag atualizada.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Fechar notificação" }));

    fireEvent.click(screen.getByRole("button", { name: "Remover tag Trabalho" }));
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith({
        type: "delete",
        collection: "tags",
        id: "tag-trabalho",
      }),
    );
    expect(await screen.findByText("Tag removida.")).toBeTruthy();
  });

  it("mostra estado vazio e erro do backend", async () => {
    const execute = vi.fn().mockRejectedValue(new Error("Tag em uso"));
    render(
      <SnackbarProvider>
        <TagsManager state={{ ...state, tags: [] }} execute={execute} />
      </SnackbarProvider>,
    );
    expect(await screen.findByText(/Nenhuma tag cadastrada/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Nome da tag"), {
      target: { value: "Viagem" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Adicionar tag" }));
    expect(await screen.findByText("Tag em uso")).toBeTruthy();
  });
});

describe("Tags: relatório filtra por tag (Fase 3.4)", () => {
  it("restringe receitas/despesas à tag selecionada", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    render(
      <SnackbarProvider>
        <Reports state={{ ...state, asOf: "2026-12-22" }} execute={execute} />
      </SnackbarProvider>,
    );
    // Sem filtro: despesas de R$ 60,00 (10 + 50).
    expect((await screen.findAllByText("R$ 60,00")).length).toBeGreaterThan(0);
    fireEvent.change(screen.getByLabelText("Filtrar por tag"), {
      target: { value: "tag-viagem" },
    });
    await waitFor(() =>
      expect(screen.queryByText("R$ 60,00")).toBeNull(),
    );
    expect(screen.getAllByText("R$ 10,00").length).toBeGreaterThan(0);
    // Limpar filtros volta ao total.
    fireEvent.click(screen.getByRole("button", { name: "Limpar filtros" }));
    await waitFor(() =>
      expect(screen.getAllByText("R$ 60,00").length).toBeGreaterThan(0),
    );
  });
});

async function createVault() {
  const u = userEvent.setup();
  render(<App />);
  await screen.findByText("Suas finanças, com clareza.");
  await u.type(screen.getByLabelText("Nome da família"), "Família Silva");
  await u.type(screen.getByLabelText("Senha mestra"), "senha-segura-123");
  await u.click(screen.getByRole("button", { name: "Criar meu espaço" }));
  await screen.findByText("Patrimônio estimado");
  return u;
}

describe("Tags: transação no aplicativo (Fase 3.4)", () => {
  it("marca tags no formulário, exibe na lista e filtra por tag", async () => {
    const u = await createVault();
    await u.click(screen.getByRole("button", { name: "Transações" }));
    // Lista inicial mostra as duas despesas e a tag da primeira.
    expect(await screen.findByText("Hotel")).toBeTruthy();
    expect(screen.getByText("Mercado")).toBeTruthy();
    expect(screen.getAllByText("Viagem").length).toBeGreaterThan(0);

    // Filtro por tag esconde a sem tag.
    await u.selectOptions(screen.getByLabelText("Filtrar por tag"), "tag-viagem");
    await waitFor(() => expect(screen.queryByText("Mercado")).toBeNull());
    expect(screen.getByText("Hotel")).toBeTruthy();

    // Nova transação marcando duas tags grava tagIds deduplicado.
    await u.click(screen.getByRole("button", { name: "Nova transação" }));
    await u.type(screen.getByLabelText("Descrição"), "Passagem aérea");
    await u.selectOptions(screen.getByLabelText("Tipo"), "expense");
    await u.type(screen.getByLabelText("Valor"), "200,50");
    await u.type(screen.getByLabelText("Data"), "2026-01-12");
    await u.selectOptions(screen.getByLabelText("Conta"), "a1");
    await u.click(screen.getByLabelText("Trabalho"));
    await u.click(screen.getByLabelText("Viagem"));
    await u.click(screen.getByRole("button", { name: "Salvar" }));
    await waitFor(() => {
      const put = calls.find(
        (c) =>
          c.command === "execute" &&
          c.args.action.type === "put" &&
          c.args.action.collection === "transactions" &&
          c.args.action.item.description === "Passagem aérea",
      );
      expect(put).toBeTruthy();
      expect(put.args.action.item.tagIds).toEqual(
        expect.arrayContaining(["tag-viagem", "tag-trabalho"]),
      );
      expect(put.args.action.item.tagIds).toHaveLength(2);
    });
  });

  it("gerencia tags na tela Categorias", async () => {
    const u = await createVault();
    await u.click(screen.getByRole("button", { name: "Categorias" }));
    expect(await screen.findByLabelText("Tags")).toBeTruthy();
    await u.type(screen.getByLabelText("Nome da tag"), "Saúde");
    await u.click(screen.getByRole("button", { name: "Adicionar tag" }));
    await waitFor(() => {
      const put = calls.find(
        (c) =>
          c.command === "execute" &&
          c.args.action.type === "put" &&
          c.args.action.collection === "tags",
      );
      expect(put).toBeTruthy();
      expect(put.args.action.item).toEqual(
        expect.objectContaining({ name: "Saúde" }),
      );
    });
  });
});
