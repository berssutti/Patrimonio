// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import App from "../src/App";
import Portfolio from "../src/features/Portfolio";
import { SnackbarProvider } from "../src/components/Snackbar";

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
    members: [
      { id: "m1", name: "Ana" },
      { id: "m2", name: "Bruno" },
    ],
    goals: [],
    investments: [],
    cards: [],
    recurrences: [],
    importRules: [],
    importBatches: [],
    assets: [
      {
        id: "liab1",
        kind: "liability",
        name: "Empréstimo manual",
        amount: 999999,
        currency: "BRL",
        date: "2026-01-01",
      },
      {
        id: "bem1",
        kind: "asset",
        name: "Casa",
        amount: 100000,
        currency: "BRL",
        date: "2026-01-01",
      },
    ],
    summary: { netWorth: 0, balances: {} },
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

describe("Contas: titulares múltiplos e financiamento (Fases 3.2/3.3)", () => {
  it("cadastra conta loan com titulares, taxa em % e passivo vinculado", async () => {
    const u = await create();
    await u.click(screen.getByRole("button", { name: "Contas" }));
    await u.click(screen.getByRole("button", { name: "Nova conta" }));

    await u.type(screen.getByLabelText("Nome da conta"), "Financiamento do imóvel");
    await u.selectOptions(screen.getByLabelText("Tipo"), "loan");

    // Campos exclusivos do loan aparecem; saldo inicial some.
    expect(screen.queryByLabelText("Saldo inicial")).toBeNull();
    await u.type(screen.getByLabelText("Valor principal"), "3000");
    await u.type(screen.getByLabelText("Taxa anual (% ao ano)"), "12");
    await u.type(screen.getByLabelText("Prazo (meses)"), "12");
    await u.selectOptions(screen.getByLabelText("Sistema de amortização"), "sac");
    await u.type(screen.getByLabelText("Data de início"), "2026-01-10");
    await u.type(screen.getByLabelText("Dia de vencimento"), "15");
    await u.selectOptions(screen.getByLabelText("Passivo manual vinculado"), "liab1");

    // Seleção múltipla de titulares.
    await u.click(screen.getByLabelText("Ana"));
    await u.click(screen.getByLabelText("Bruno"));

    await u.click(screen.getByRole("button", { name: "Salvar" }));
    await waitFor(() => expect(state.accounts).toHaveLength(1));
    expect(await screen.findByText("Conta cadastrada.")).toBeTruthy();
    expect(state.accounts[0]).toMatchObject({
      name: "Financiamento do imóvel",
      type: "loan",
      memberIds: ["m1", "m2"],
      memberId: "m1",
      loanPrincipal: 300000,
      loanAnnualRateBps: 1200,
      loanTermMonths: 12,
      loanSystem: "sac",
      loanStartDate: "2026-01-10",
      loanDueDay: 15,
      loanLiabilityId: "liab1",
      initialBalance: 0,
    });
    expect(state.accounts[0]).not.toHaveProperty("loanAnnualRatePercent");
    expect(state.accounts[0]).not.toHaveProperty("outstandingBalance");
    expect(state.accounts[0]).not.toHaveProperty("loanSchedule");

    // Lista exibe os titulares e o saldo devedor.
    expect(await screen.findByText("Ana, Bruno")).toBeTruthy();
    expect(screen.getByText(/Saldo devedor/)).toBeTruthy();
  });

  it("conta comum não mostra campos de loan e grava um titular", async () => {
    const u = await create();
    await u.click(screen.getByRole("button", { name: "Contas" }));
    await u.click(screen.getByRole("button", { name: "Nova conta" }));
    await u.type(screen.getByLabelText("Nome da conta"), "Conta principal");
    await u.selectOptions(screen.getByLabelText("Tipo"), "checking");
    expect(screen.queryByLabelText("Valor principal")).toBeNull();
    expect(screen.queryByLabelText("Taxa anual (% ao ano)")).toBeNull();
    await u.type(screen.getByLabelText("Saldo inicial"), "1500");
    await u.click(screen.getByLabelText("Bruno"));
    await u.click(screen.getByRole("button", { name: "Salvar" }));
    await waitFor(() => expect(state.accounts).toHaveLength(1));
    expect(state.accounts[0]).toMatchObject({
      name: "Conta principal",
      memberIds: ["m2"],
      memberId: "m2",
      initialBalance: 150000,
    });
    expect(state.accounts[0]).not.toHaveProperty("loanPrincipal");
    expect(state.accounts[0]).not.toHaveProperty("loanLiabilityId");
  });

  it("transação informa quem pagou (atribuição manual)", async () => {
    const u = await create();
    await u.click(screen.getByRole("button", { name: "Contas" }));
    await u.click(screen.getByRole("button", { name: "Nova conta" }));
    await u.type(screen.getByLabelText("Nome da conta"), "Conjunta");
    await u.selectOptions(screen.getByLabelText("Tipo"), "checking");
    await u.type(screen.getByLabelText("Saldo inicial"), "1000");
    await u.click(screen.getByLabelText("Ana"));
    await u.click(screen.getByLabelText("Bruno"));
    await u.click(screen.getByRole("button", { name: "Salvar" }));
    await screen.findByText("Conjunta");

    await u.click(screen.getByRole("button", { name: "Transações" }));
    await u.click(screen.getByRole("button", { name: "Nova transação" }));
    await u.type(screen.getByLabelText("Descrição"), "Mercado");
    await u.selectOptions(screen.getByLabelText("Tipo"), "expense");
    await u.type(screen.getByLabelText("Valor"), "42.35");
    await u.type(screen.getByLabelText("Data"), "2026-01-10");
    await u.selectOptions(screen.getByLabelText("Conta"), state.accounts[0].id);
    await u.selectOptions(screen.getByLabelText("Quem pagou"), "m2");
    await u.click(screen.getByRole("button", { name: "Salvar" }));
    await waitFor(() => expect(state.transactions).toHaveLength(1));
    expect(state.transactions[0]).toMatchObject({
      description: "Mercado",
      amount: 4235,
      memberId: "m2",
    });
  });
});

describe("Patrimônio: exibição de loan e cronograma", () => {
  it("mostra saldo devedor, parcelas e passivo manual fora dos totais", () => {
    render(
      <SnackbarProvider>
      <Portfolio
        state={{
          members: [{ id: "m1", name: "Ana" }],
          accounts: [
            {
              id: "loan1",
              name: "Financiamento",
              type: "loan",
              currency: "BRL",
              loanPrincipal: 300000,
              loanAnnualRateBps: 1200,
              loanTermMonths: 3,
              loanSystem: "price",
              loanStartDate: "2026-01-05",
              loanDueDay: 10,
              loanLiabilityId: "liab1",
              outstandingBalance: 200000,
              paidInstallments: 1,
              totalInstallments: 3,
              nextDueDate: "2026-02-10",
              nextPaymentAmount: 101000,
              settled: false,
              loanSchedule: [
                { number: 1, dueDate: "2026-01-10", amount: 101000, interest: 2800, principal: 98200, balanceAfter: 201800 },
                { number: 2, dueDate: "2026-02-10", amount: 101000, interest: 1900, principal: 99100, balanceAfter: 102700 },
                { number: 3, dueDate: "2026-03-10", amount: 102700, interest: 2700, principal: 100000, balanceAfter: 0 },
              ],
            },
          ],
          assets: [],
          portfolio: {
            partial: false,
            assets: 0,
            liabilities: 200000,
            netWorth: -200000,
            rows: [
              {
                id: "loan1",
                name: "Financiamento",
                kind: "loan",
                currency: "BRL",
                amount: 200000,
                outstandingBalance: 200000,
                brl: 200000,
              },
              {
                id: "liab1",
                name: "Empréstimo manual",
                kind: "liability",
                currency: "BRL",
                amount: 999999,
                brl: 999999,
                excludedFromTotals: true,
                linkedLoanAccountId: "loan1",
              },
            ],
          },
        }}
        execute={vi.fn()}
      />
      </SnackbarProvider>,
    );
    expect(screen.getByText("Financiamentos e empréstimos")).toBeTruthy();
    expect(screen.getAllByText("Financiamento/empréstimo").length).toBeGreaterThan(0);
    expect(screen.getAllByText(/Saldo devedor/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/Fora dos totais/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/vinculado ao financiamento/).length).toBeGreaterThan(0);
    expect(screen.getByText("Ver parcelas")).toBeTruthy();
    expect(screen.getAllByText("2026-02-10").length).toBeGreaterThan(0);
    expect(screen.getByText("1/3")).toBeTruthy();
  });
});
