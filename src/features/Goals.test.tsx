// @vitest-environment jsdom
import React from "react";
import { cleanup, render, screen } from "@testing-library/react";
import { SnackbarProvider } from "../components/Snackbar";
const renderWithSnackbar = (ui: React.ReactElement) =>
  render(<SnackbarProvider>{ui}</SnackbarProvider>);
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import Goals from "./Goals";
import { CurrencyField, normalizeCurrencyCode } from "../currency";

afterEach(() => cleanup());

function foreignGoalState() {
  return {
    goals: [
      {
        id: "g1",
        name: "Viagem GBP",
        target: 20000,
        current: 5000,
        currentBrl: 30000,
        currency: "GBP",
        goalKind: "other",
        priority: "medium",
        visibility: "joint",
        deadline: "2027-12-01",
        riskTolerance: "baixa",
        liquidityNeed: "imediata",
        flexibility: "rígida",
        correctionIndex: "ipca",
        ownerKind: "family",
      },
    ],
    accounts: [{ id: "a1", name: "Conta BRL", currency: "BRL" }],
    investments: [
      {
        id: "i1",
        name: "Fundo Arrojado",
        amount: 100000,
        currency: "BRL",
        risk: "alto",
        liquidity: "diária",
      },
    ],
    members: [{ id: "m1", name: "Ana" }],
    summary: { balances: { a1: 1000000 } },
    portfolio: {
      rows: [
        {
          id: "i1",
          kind: "investment",
          amount: 100000,
          currency: "BRL",
          brl: 100000,
        },
      ],
    },
    goalProgress: {
      g1: {
        basisPoints: 2273,
        current: 5000,
        currentBrl: 30000,
        target: 20000,
        correctedTarget: 22000,
        currency: "GBP",
        plannedMonthlyContribution: 1000,
        requiredMonthlyContribution: 1500,
        remaining: 17000,
        requiredReturnBps: 4000,
        partial: false,
        exchangeRateDate: "2026-12-20",
        correction: {
          index: "ipca",
          annualBps: 1000,
          source: "annual_premise",
          baseDate: "2026-12-22",
          months: 12,
          premise:
            "Premissa anual de inflação cadastrada no objetivo (sem série de índice)",
        },
        allocations: [],
        projection: { targetAdjusted: 22000, reachesTarget: false },
      },
    },
    goalInvestmentCompatibility: {
      g1: [
        {
          investmentId: "i1",
          allocatedAmount: 50000,
          level: "incompatible",
          reasons: [
            {
              code: "risk_tolerance_exceeded",
              severity: "blocking",
              message: "Risco do investimento acima da tolerância da meta (baixa).",
            },
          ],
        },
      ],
    },
    goalCompatibility: {
      g1: {
        level: "incompatible",
        reasons: [
          {
            code: "required_return_high",
            severity: "warning",
            message: "Rentabilidade anual necessária elevada (40.00%).",
          },
        ],
      },
    },
  };
}

describe("Goals (Fase 3.1/3.5)", () => {
  it("exibe objetivo em GBP com perfil, correção e alertas explicados", () => {
    renderWithSnackbar(<Goals state={foreignGoalState()} execute={vi.fn()} />);
    expect(screen.getByText("Viagem GBP")).toBeTruthy();
    expect(screen.getByText("GBP")).toBeTruthy();
    expect(screen.getByText("Baixa")).toBeTruthy();
    expect(screen.getByText("Imediata")).toBeTruthy();
    expect(screen.getByText("rígida")).toBeTruthy();
    expect(screen.getByText("Família")).toBeTruthy();
    expect(screen.getAllByText(/Meta corrigida/).length).toBeGreaterThan(0);
    expect(screen.getByText(/10% ao ano/)).toBeTruthy();
    expect(
      screen.getByText(/Risco do investimento acima da tolerância/),
    ).toBeTruthy();
    expect(
      screen.getByText(/Rentabilidade anual necessária elevada/),
    ).toBeTruthy();
    expect(screen.getByText(/40% ao ano/)).toBeTruthy();
  });

  it("formulário grava moeda outra (GBP) e os campos novos", async () => {
    const user = userEvent.setup();
    const execute = vi.fn().mockResolvedValue(undefined);
    renderWithSnackbar(<Goals state={foreignGoalState()} execute={execute} />);
    await user.click(screen.getByRole("button", { name: /Novo objetivo/ }));
    await user.type(
      screen.getByLabelText("Nome do objetivo"),
      "Reserva em libras",
    );
    await user.type(screen.getByLabelText(/Valor da meta/), "200");
    await user.selectOptions(screen.getByLabelText("Moeda da meta"), "__other__");
    await user.type(screen.getByLabelText(/Outra moeda/), "gbp");
    await user.selectOptions(
      screen.getByLabelText("Tolerância a risco"),
      "baixa",
    );
    await user.selectOptions(
      screen.getByLabelText("Liquidez necessária"),
      "imediata",
    );
    await user.selectOptions(screen.getByLabelText("Flexibilidade"), "rígida");
    await user.selectOptions(screen.getByLabelText("Dono do objetivo"), "family");
    await user.selectOptions(
      screen.getByLabelText("Correção da meta"),
      "custom",
    );
    await user.type(
      screen.getByLabelText(/Índice personalizado anual/),
      "5",
    );
    await user.click(screen.getByRole("button", { name: "Salvar objetivo" }));
    expect(execute).toHaveBeenCalledTimes(1);
    const item = execute.mock.calls[0][0].item;
    expect(item.currency).toBe("GBP");
    expect(item.target).toBe(20000);
    expect(item.riskTolerance).toBe("baixa");
    expect(item.liquidityNeed).toBe("imediata");
    expect(item.flexibility).toBe("rígida");
    expect(item.ownerKind).toBe("family");
    expect(item.correctionIndex).toBe("custom");
    expect(item.customIndexBps).toBe(500);
    expect(await screen.findByText("Meta salva.")).toBeTruthy();
  });

  it("bloqueia moeda inválida antes de gravar", async () => {
    const user = userEvent.setup();
    const execute = vi.fn().mockResolvedValue(undefined);
    renderWithSnackbar(<Goals state={foreignGoalState()} execute={execute} />);
    await user.click(screen.getByRole("button", { name: /Novo objetivo/ }));
    await user.type(screen.getByLabelText("Nome do objetivo"), "Meta X");
    await user.type(screen.getByLabelText(/Valor da meta/), "100");
    await user.selectOptions(screen.getByLabelText("Moeda da meta"), "__other__");
    await user.type(screen.getByLabelText(/Outra moeda/), "US");
    await user.click(screen.getByRole("button", { name: "Salvar objetivo" }));
    expect(execute).not.toHaveBeenCalled();
    expect(screen.getByText(/código ISO 4217 de três letras/)).toBeTruthy();
  });

  it("normaliza códigos ISO 4217 e o seletor emite a moeda comum", async () => {
    expect(normalizeCurrencyCode(" gbp ")).toBe("GBP");
    expect(normalizeCurrencyCode("GB")).toBeNull();
    expect(normalizeCurrencyCode("GB1")).toBeNull();
    expect(normalizeCurrencyCode(123)).toBeNull();
    const user = userEvent.setup();
    const onChange = vi.fn();
    renderWithSnackbar(
      <CurrencyField label="Moeda" value="BRL" onChange={onChange} />,
    );
    await user.selectOptions(screen.getByLabelText("Moeda"), "EUR");
    expect(onChange).toHaveBeenCalledWith("EUR");
    await user.selectOptions(screen.getByLabelText("Moeda"), "__other__");
    await user.type(screen.getByLabelText(/Outra moeda/), "jpy");
    expect(onChange).toHaveBeenCalledWith("JPY");
  });
});
