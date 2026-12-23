// @vitest-environment jsdom
import React from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { SnackbarProvider } from "../components/Snackbar";
const renderWithSnackbar = (ui: React.ReactElement) =>
  render(<SnackbarProvider>{ui}</SnackbarProvider>);
import Simulations from "./Simulations";

afterEach(cleanup);

const yearly = (base: number) => [
  { year: 0, nominalBalance: base, realBalance: base },
  { year: 1, nominalBalance: base + 100_000, realBalance: base + 50_000 },
  { year: 2, nominalBalance: base + 200_000, realBalance: base + 90_000 },
];

describe("Simulações", () => {
  it("envia o contrato exato para base e alternativo e exibe nominal vs real", async () => {
    const simulate = vi.fn(async (action: any) => {
      const isBase = action.parameters.annualReturnBps === 1000;
      return {
        parameters: action.parameters,
        finalNominalBalance: isBase ? 400_000 : 350_000,
        finalRealBalance: isBase ? 290_000 : 260_000,
        totalContributions: 180_000,
        totalEarnings: isBase ? 220_000 : 170_000,
        yearly: yearly(isBase ? 200_000 : 200_000).map((p) => ({
          ...p,
          totalContributions: 180_000,
          totalEarnings: p.nominalBalance - 180_000,
        })),
        assumptions: ["Retorno constante informado pelo usuário."],
        limitations: ["Não considera impostos."],
      };
    });
    renderWithSnackbar(<Simulations state={{}} simulate={simulate as any} />);
    fireEvent.change(
      screen.getByLabelText("Cenário base — Capital inicial (R$)"),
      {
        target: { value: "2000.00" },
      },
    );
    fireEvent.change(screen.getByLabelText("Cenário base — Horizonte (anos)"), {
      target: { value: "2" },
    });
    fireEvent.change(screen.getByLabelText("Cenário base — Meses adicionais"), {
      target: { value: "6" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Simular cenários" }));

    expect((await screen.findAllByText(/4\.000,00/)).length).toBeGreaterThan(0);
    expect(simulate).toHaveBeenCalledTimes(2);
    expect(simulate).toHaveBeenNthCalledWith(1, {
      type: "simulate",
      parameters: {
        initialAmount: 200_000,
        monthlyContribution: 50_000,
        months: 30,
        annualReturnBps: 1000,
        annualInflationBps: 400,
      },
    });
    expect(simulate).toHaveBeenNthCalledWith(2, {
      type: "simulate",
      parameters: {
        initialAmount: 1_000_000,
        monthlyContribution: 50_000,
        months: 240,
        annualReturnBps: 700,
        annualInflationBps: 500,
      },
    });
    const row = screen
      .getAllByText("Ano 2")
      .find((el) => el.tagName === "TD")
      ?.closest("tr");
    expect(row?.textContent).toContain("4.000,00");
    expect(row?.textContent).toContain("2.900,00");
    expect(
      screen.getAllByText(/Não considera impostos/).length,
    ).toBeGreaterThan(0);
    expect(
      screen.getByRole("img", { name: /Gráfico de projeção/ }),
    ).toBeTruthy();
    expect(screen.queryByText(/Contrato esperado com o backend/)).toBeNull();
    expect(screen.queryByText(/embrulhos simulation\/result/)).toBeNull();
  });

  it("tolera embrulho simulation e aliases de série/campos", async () => {
    const simulate = vi.fn().mockResolvedValue({
      simulation: {
        finalNominalBalance: 250_000,
        finalRealBalance: 240_000,
        years: [
          { year: 0, balance: 100_000, real: 100_000 },
          { year: 1, balance: 250_000, real: 240_000 },
        ],
      },
    });
    renderWithSnackbar(<Simulations state={{}} simulate={simulate as any} />);
    fireEvent.click(screen.getByLabelText("Comparar com cenário alternativo"));
    fireEvent.click(screen.getByRole("button", { name: "Simular cenários" }));
    expect((await screen.findAllByText(/2\.500,00/)).length).toBeGreaterThan(0);
    expect(simulate).toHaveBeenCalledTimes(1);
    expect(
      screen
        .getAllByText("Ano 1")
        .find((el) => el.tagName === "TD")
        ?.closest("tr")?.textContent,
    ).toContain("2.400,00");
  });

  it("marca a meta do objetivo opcional e mostra o período objetivo", async () => {
    const simulate = vi.fn().mockResolvedValue({
      finalNominalBalance: 300_000,
      finalRealBalance: 280_000,
      yearly: [
        { year: 0, nominalBalance: 100_000, realBalance: 100_000 },
        { year: 1, nominalBalance: 300_000, realBalance: 280_000 },
      ],
    });
    renderWithSnackbar(
      <Simulations
        state={{
          goals: [
            {
              id: "g1",
              name: "Viagem",
              target: 300_000,
              current: 0,
              deadline: "2030-01-01",
            },
          ],
        }}
        simulate={simulate as any}
      />,
    );
    fireEvent.change(screen.getByLabelText("Objetivo (opcional)"), {
      target: { value: "g1" },
    });
    expect(
      screen.getByText(/Período objetivo: prazo em 2030-01-01/),
    ).toBeTruthy();
    fireEvent.click(screen.getByLabelText("Comparar com cenário alternativo"));
    fireEvent.click(screen.getByRole("button", { name: "Simular cenários" }));
    expect(
      await screen.findByText(/Meta atingida no ano 1 pelo cenário base/),
    ).toBeTruthy();
    expect(screen.getByText(/Meta atingida \(Base atingida\)/)).toBeTruthy();
  });

  it("mantém o cenário base quando o alternativo falha", async () => {
    const simulate = vi.fn(async (action: any) => {
      if (action.parameters.annualReturnBps === 700)
        throw new Error("parâmetros alternativos recusados");
      return {
        finalNominalBalance: 400_000,
        finalRealBalance: 290_000,
        yearly: [{ year: 1, nominalBalance: 400_000, realBalance: 290_000 }],
      };
    });
    renderWithSnackbar(<Simulations state={{}} simulate={simulate as any} />);
    fireEvent.click(screen.getByRole("button", { name: "Simular cenários" }));
    expect((await screen.findAllByText(/4\.000,00/)).length).toBeGreaterThan(0);
    expect(
      screen.getByText(
        /Cenário alternativo: parâmetros alternativos recusados/,
      ),
    ).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain(
      "Cenário alternativo: parâmetros alternativos recusados",
    );
    // Recálculo de simulação não vira Snackbar global.
    expect(screen.queryByText(/Cenário salvo\. Ele aparece/)).toBeNull();
  });

  it("valida percentuais com até duas casas antes de chamar o backend", async () => {
    const simulate = vi.fn().mockResolvedValue({});
    renderWithSnackbar(<Simulations state={{}} simulate={simulate as any} />);
    fireEvent.change(
      screen.getByLabelText("Cenário base — Retorno anual (% ao ano)"),
      { target: { value: "10.555" } },
    );
    fireEvent.click(screen.getByRole("button", { name: "Simular cenários" }));
    expect(
      await screen.findByText(
        /Retorno anual \(% ao ano\): informe um percentual/,
      ),
    ).toBeTruthy();
    expect(
      screen.getByText(/Retorno anual \(% ao ano\): informe um percentual/)
        .closest('[role="alert"]'),
    ).toBeTruthy();
    expect(simulate).not.toHaveBeenCalled();
  });

  it("salvar o cenário base avisa no Snackbar global", async () => {
    const simulate = vi.fn().mockResolvedValue({
      finalNominalBalance: 400_000,
      finalRealBalance: 290_000,
      yearly: [{ year: 1, nominalBalance: 400_000, realBalance: 290_000 }],
    });
    const execute = vi.fn().mockResolvedValue(undefined);
    renderWithSnackbar(
      <Simulations
        state={{ members: [{ id: "m1", name: "Ana" }] }}
        simulate={simulate as any}
        execute={execute as any}
      />,
    );
    fireEvent.click(screen.getByLabelText("Comparar com cenário alternativo"));
    fireEvent.click(screen.getByRole("button", { name: "Simular cenários" }));
    await screen.findByLabelText("Nome do cenário");
    // Simular (recalcular) não notifica; salvar, sim.
    expect(screen.queryByText(/Cenário salvo\. Ele aparece/)).toBeNull();
    fireEvent.change(screen.getByLabelText("Nome do cenário"), {
      target: { value: "Base teste" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Salvar cenário" }));
    expect(
      await screen.findByText(/Cenário salvo\. Ele aparece na aba/),
    ).toBeTruthy();
    expect(execute).toHaveBeenCalledWith(
      expect.objectContaining({
        type: "put",
        collection: "scenarios",
        item: expect.objectContaining({ name: "Base teste", type: "simulate" }),
      }),
    );
  });
});
