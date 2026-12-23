// @vitest-environment jsdom
import React from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import { SnackbarProvider } from "../src/components/Snackbar";
const renderWithSnackbar = (ui: React.ReactElement) =>
  render(<SnackbarProvider>{ui}</SnackbarProvider>);
import userEvent from "@testing-library/user-event";
import Goals from "../src/features/Goals";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function dateParts(offsetMonths = 0) {
  const now = new Date();
  const year =
    now.getFullYear() + Math.floor((now.getMonth() + offsetMonths) / 12);
  const month = ((now.getMonth() + offsetMonths) % 12) + 1;
  return { year, month, day: 1 };
}
function iso(offsetMonths = 0) {
  const { year, month } = dateParts(offsetMonths);
  return `${year}-${String(month).padStart(2, "0")}-01`;
}
function baseState(extra: Record<string, any> = {}) {
  return {
    asOf: iso(0),
    members: [{ id: "m1", name: "Ana" }],
    accounts: [
      {
        id: "a1",
        name: "Conta principal",
        type: "checking",
        currency: "BRL",
        memberId: "m1",
      },
      { id: "a2", name: "Conta em euros", type: "checking", currency: "EUR" },
    ],
    investments: [
      {
        id: "i1",
        name: "Fundo X",
        symbol: "FX",
        currency: "BRL",
        amount: 500000,
        goalId: "g1",
      },
      {
        id: "i2",
        name: "ETF Y",
        symbol: "ETFY",
        currency: "USD",
        amount: 10000,
      },
    ],
    goals: [],
    summary: { balances: { a1: 800000 } },
    portfolio: { rows: [] },
    goalProgress: {},
    ...extra,
  };
}

describe("Goals (MVP03)", () => {
  it("mostra progresso legado com goalProgress e a conta vinculada em BRL", () => {
    const execute = vi.fn(async () => {});
    renderWithSnackbar(
      <Goals
        execute={execute}
        state={baseState({
          goals: [
            {
              id: "g1",
              name: "Viagem",
              target: 1200000,
              current: 300000,
              deadline: iso(12),
              accountId: "a1",
              memberId: "m1",
            },
          ],
          goalProgress: {
            g1: {
              basisPoints: 2500,
              remaining: 900000,
              monthlyContribution: 75000,
            },
          },
        })}
      />,
    );
    expect(screen.getByText("Viagem")).toBeTruthy();
    expect(screen.getAllByText("25%").length).toBeGreaterThan(0);
    expect(screen.getByText("Conta principal")).toBeTruthy();
    expect(screen.getByText(/Aporte mensal necessário/)).toBeTruthy();
    expect(screen.getByText(/750,00/)).toBeTruthy();
    // Investimento com goalId aparece como vínculo legado, sem virar alocação.
    expect(screen.getByText(/Fundo X/)).toBeTruthy();
    expect(screen.getByText(/parcela alocada não informada/)).toBeTruthy();
  });

  it("cadastra objetivo com alocação parcial em investimento, valores em centavos e taxas em bps", async () => {
    const u = userEvent.setup();
    const execute = vi.fn(async (_action: Record<string, any>) => {});
    renderWithSnackbar(<Goals execute={execute} state={baseState()} />);

    await u.click(screen.getByRole("button", { name: /Novo objetivo/ }));
    await u.type(screen.getByLabelText("Nome do objetivo"), "Reserva");
    await u.type(screen.getByLabelText("Valor da meta (BRL)"), "1000.00");
    await u.type(screen.getByLabelText("Prazo"), iso(12));
    await u.selectOptions(screen.getByLabelText("Titular"), "m1");
    await u.selectOptions(screen.getByLabelText("Prioridade"), "high");
    await u.type(screen.getByLabelText("Aporte mensal planejado (BRL)"), "100");
    await u.type(screen.getByLabelText("Retorno anual estimado (%)"), "6.5");
    await u.type(screen.getByLabelText("Inflação anual estimada (%)"), "4.5");

    await u.selectOptions(
      screen.getByLabelText("Tipo da alocação 1"),
      "investment",
    );
    const source = screen.getByLabelText("Investimento vinculado");
    expect(within(source).queryByText(/Conta em euros/)).toBeNull();
    await u.selectOptions(source, "i2");
    await u.type(screen.getByLabelText("Valor da alocação 1 (R$)"), "250.50");

    await u.click(screen.getByRole("button", { name: "Salvar objetivo" }));

    expect(execute).toHaveBeenCalledTimes(1);
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "goals",
      item: expect.objectContaining({
        name: "Reserva",
        target: 100000,
        current: 25050,
        deadline: iso(12),
        memberId: "m1",
        priority: "high",
        plannedMonthlyContribution: 10000,
        expectedAnnualReturnBps: 650,
        expectedAnnualInflationBps: 450,
        allocations: [
          { sourceType: "investment", investmentId: "i2", amount: 25050 },
        ],
      }),
    });
    const item = execute.mock.calls[0][0].item;
    expect(item.accountId).toBeUndefined();
    expect(await screen.findByText("Meta salva.")).toBeTruthy();
  });

  it("oferece contas em qualquer moeda nas alocações em conta (convertidas pelo motor)", async () => {
    const u = userEvent.setup();
    renderWithSnackbar(<Goals execute={vi.fn(async () => {})} state={baseState()} />);
    await u.click(screen.getByRole("button", { name: /Novo objetivo/ }));
    const select = within(screen.getByLabelText("Conta vinculada"));
    expect(select.getByText("Conta principal")).toBeTruthy();
    expect(select.getByText(/Conta em euros/)).toBeTruthy();
  });

  it("bloqueia fontes duplicadas nas alocações", async () => {
    const u = userEvent.setup();
    const execute = vi.fn(async () => {});
    renderWithSnackbar(<Goals execute={execute} state={baseState()} />);
    await u.click(screen.getByRole("button", { name: /Novo objetivo/ }));
    await u.type(screen.getByLabelText("Nome do objetivo"), "Duplicado");
    await u.type(screen.getByLabelText("Valor da meta (BRL)"), "500");
    await u.selectOptions(screen.getByLabelText("Conta vinculada"), "a1");
    await u.type(screen.getByLabelText("Valor da alocação 1 (R$)"), "10");
    await u.click(screen.getByRole("button", { name: /Adicionar alocação/ }));
    await u.selectOptions(screen.getByLabelText("Conta vinculada 2"), "a1");
    await u.type(screen.getByLabelText("Valor da alocação 2 (R$)"), "20");
    await u.click(screen.getByRole("button", { name: "Salvar objetivo" }));
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(screen.getByText(/já foi usada/)).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();
  });

  it("edita objetivo legado preservando conta BRL única e alocação sintetizada", async () => {
    const u = userEvent.setup();
    const execute = vi.fn(async () => {});
    renderWithSnackbar(
      <Goals
        execute={execute}
        state={baseState({
          goals: [
            {
              id: "g1",
              name: "Viagem",
              target: 1200000,
              current: 300000,
              deadline: iso(12),
              accountId: "a1",
            },
          ],
        })}
      />,
    );
    await u.click(screen.getByRole("button", { name: "Editar" }));
    expect(
      (screen.getByLabelText("Valor da meta (BRL)") as HTMLInputElement).value,
    ).toBe("12.000,00");
    expect(
      (screen.getByLabelText("Valor da alocação 1 (R$)") as HTMLInputElement)
        .value,
    ).toBe("3.000,00");
    await u.clear(screen.getByLabelText("Nome do objetivo"));
    await u.type(screen.getByLabelText("Nome do objetivo"), "Viagem 2028");
    await u.click(screen.getByRole("button", { name: "Salvar objetivo" }));
    expect(execute).toHaveBeenCalledWith({
      type: "put",
      collection: "goals",
      item: expect.objectContaining({
        id: "g1",
        name: "Viagem 2028",
        target: 1200000,
        current: 300000,
        accountId: "a1",
        allocations: [
          { sourceType: "account", accountId: "a1", amount: 300000 },
        ],
      }),
    });
  });

  it("exclui após confirmação", async () => {
    const u = userEvent.setup();
    const execute = vi.fn(async () => {});
    renderWithSnackbar(
      <Goals
        execute={execute}
        state={baseState({
          goals: [
            {
              id: "g9",
              name: "Apagar",
              target: 1000,
              current: 0,
              deadline: iso(6),
            },
          ],
        })}
      />,
    );
    await u.click(screen.getByRole("button", { name: "Excluir Apagar" }));
    await u.click(screen.getByRole("button", { name: "Excluir" }));
    await vi.waitFor(() => {
      expect(execute).toHaveBeenCalledWith({
        type: "delete",
        collection: "goals",
        id: "g9",
      });
    });
    expect(await screen.findByText("Meta excluída.")).toBeTruthy();
  });

  it("falha operacional ao excluir vai para o Snackbar global genérico", async () => {
    const u = userEvent.setup();
    const execute = vi.fn(async () => {
      throw new Error("backend indisponível");
    });
    renderWithSnackbar(
      <Goals
        execute={execute}
        state={baseState({
          goals: [
            {
              id: "g9",
              name: "Apagar",
              target: 1000,
              current: 0,
              deadline: iso(6),
            },
          ],
        })}
      />,
    );
    await u.click(screen.getByRole("button", { name: "Excluir Apagar" }));
    await u.click(screen.getByRole("button", { name: "Excluir" }));
    expect(
      await screen.findByText("Não foi possível excluir a meta."),
    ).toBeTruthy();
    expect(screen.queryByText(/backend indisponível/)).toBeNull();
  });

  it("falha operacional ao salvar vai para o Snackbar global genérico", async () => {
    const u = userEvent.setup();
    const execute = vi.fn(async () => {
      throw new Error("backend indisponível");
    });
    renderWithSnackbar(<Goals execute={execute} state={baseState()} />);
    await u.click(screen.getByRole("button", { name: /Novo objetivo/ }));
    await u.type(screen.getByLabelText("Nome do objetivo"), "Reserva");
    await u.type(screen.getByLabelText("Valor da meta (BRL)"), "1000");
    await u.click(screen.getByRole("button", { name: "Salvar objetivo" }));
    expect(
      await screen.findByText("Não foi possível salvar a meta."),
    ).toBeTruthy();
    expect(screen.queryByText(/backend indisponível/)).toBeNull();
  });

  it("usa projeção do backend quando presente e mostra seus alertas", () => {
    renderWithSnackbar(
      <Goals
        execute={vi.fn(async () => {})}
        state={baseState({
          goals: [
            {
              id: "g2",
              name: "Casa",
              target: 1000000,
              current: 100000,
              deadline: iso(10),
            },
          ],
          goalProgress: {
            g2: {
              basisPoints: 1000,
              remaining: 900000,
              monthlyContribution: 90000,
              projectedAmount: 950000,
              projectedDate: "2027-01-01",
              inflationAdjustedTarget: 900000,
              status: "behind",
              alerts: [
                { severity: "warning", message: "Backend sinaliza atraso." },
              ],
            },
          },
        })}
      />,
    );
    expect(screen.getByText(/9\.500,00/)).toBeTruthy();
    expect(screen.getByText(/2027-01-01/)).toBeTruthy();
    expect(screen.getByText(/Backend sinaliza atraso\./)).toBeTruthy();
    expect(screen.getByText(/Situação: atrasado/)).toBeTruthy();
    expect(screen.queryByText(/Indisponível até cálculo do motor/)).toBeNull();
  });

  it("não calcula projeção local sem goalProgress e alerta conta legada não-BRL", () => {
    renderWithSnackbar(
      <Goals
        execute={vi.fn(async () => {})}
        state={baseState({
          goals: [
            {
              id: "g3",
              name: "Euro legado",
              target: 120000,
              current: 60000,
              deadline: iso(12),
              accountId: "a2",
              plannedMonthlyContribution: 5000,
              expectedAnnualReturnBps: 1200,
              expectedAnnualInflationBps: 600,
            },
          ],
        })}
      />,
    );
    expect(screen.getByText(/está em EUR/)).toBeTruthy();
    // Sem campos do motor, nada é projetado no JS: só o aviso padrão.
    expect(
      screen.getAllByText(/Indisponível até cálculo do motor/).length,
    ).toBeGreaterThan(0);
    expect(screen.queryByText(/estimativa local/)).toBeNull();
    expect(
      screen.getByText(/Meta corrigida até o prazo/).textContent,
    ).toContain("Indisponível até cálculo do motor");
    expect(screen.getByText(/Valor projetado:/).textContent).toContain(
      "Indisponível até cálculo do motor",
    );
    expect(
      screen.getByText(/Aporte mensal necessário/).closest("div")?.textContent,
    ).toContain("Indisponível até cálculo do motor");
  });
  it("exibe incompatibilidades calculadas pelo motor para investimento alocado", () => {
    renderWithSnackbar(
      <Goals
        execute={vi.fn(async () => {})}
        state={baseState({
          goals: [{ id: "g4", name: "Imóvel", target: 500000 }],
          investments: [
            { id: "i4", name: "ETF internacional", amount: 100000 },
          ],
          goalInvestmentCompatibility: {
            g4: [
              {
                investmentId: "i4",
                allocatedAmount: 50000,
                level: "incompatible",
                reasons: [
                  {
                    severity: "blocking",
                    message: "Vencimento posterior ao prazo da meta.",
                  },
                ],
              },
            ],
          },
        })}
      />,
    );
    expect(
      screen.getByText(
        "ETF internacional: Vencimento posterior ao prazo da meta.",
      ),
    ).toBeTruthy();
  });
});
