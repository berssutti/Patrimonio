// @vitest-environment jsdom
import React from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import Imports from "./Imports";
import { SnackbarProvider } from "../components/Snackbar";

afterEach(cleanup);

const state = {
  accounts: [{ id: "a1", name: "Conta principal", currency: "BRL" }],
  categories: [{ id: "food", name: "Alimentação", kind: "expense" }],
  transactions: [],
  importRules: [],
  importBatches: [],
  reconciliations: [],
  merchants: [],
};

const extratoRows = [
  ["Data", "Descrição", "Valor", "Observação"],
  ["2025-03-05", "Compra mercado", "-120.5", "doc fictício"],
  ["2025-03-06", "Salário fictício", "abc", ""],
  ["2025-03-07", "Açougue Boi Forte", "-45.99", "pix"],
];

function xlsxCall() {
  return vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd === "import_xlsx_sheets") {
      return { sheets: ["Extrato", "Resumo"] };
    }
    if (cmd === "import_parse_xlsx") {
      return args?.sheetName === "Resumo"
        ? {
            sheetName: "Resumo",
            rows: [
              ["Item", "Valor"],
              ["Total", "2833.51"],
            ],
          }
        : { sheetName: "Extrato", rows: extratoRows };
    }
    return null;
  });
}

function xlsxFile(name = "extrato.xlsx") {
  const file = new File(["conteudo-falso"], name, {
    type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
  });
  return file;
}

function renderUi(ui: React.ReactElement) {
  return render(<SnackbarProvider>{ui}</SnackbarProvider>);
}

describe("Imports (Fase 2)", () => {
  it("carrega XLSX, mostra a planilha, permite trocar e mapeia com erros por linha", async () => {
    const call = xlsxCall();
    const execute = vi.fn().mockResolvedValue(undefined);
    renderUi(<Imports state={state} execute={execute} call={call} />);

    const input = screen.getByLabelText("Arquivo do extrato");
    expect(input.getAttribute("accept")).toContain(".xlsx");
    fireEvent.change(input, { target: { files: [xlsxFile()] } });

    // Primeira planilha por padrão, com o nome visível e os cabeçalhos
    // disponíveis para o mapeamento.
    await screen.findByText(/planilha Extrato/);
    expect(call).toHaveBeenCalledWith(
      "import_xlsx_sheets",
      expect.objectContaining({ fileName: "extrato.xlsx" }),
    );
    expect(call).toHaveBeenCalledWith(
      "import_parse_xlsx",
      expect.objectContaining({ fileName: "extrato.xlsx", sheetName: "Extrato" }),
    );
    expect(screen.getAllByText("Descrição").length).toBeGreaterThan(0);

    // Troca para a segunda planilha: o backend relê só a escolhida.
    fireEvent.change(screen.getByLabelText("Planilha"), {
      target: { value: "Resumo" },
    });
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith(
        "import_parse_xlsx",
        expect.objectContaining({ sheetName: "Resumo" }),
      ),
    );
    await screen.findByText(/planilha Resumo/);
    expect(screen.getAllByText("Item").length).toBeGreaterThan(0);

    // Volta ao extrato e gera a prévia: a linha 3 (valor "abc") vira erro
    // por linha e as demais seguem para a revisão, sem salvar nada ainda.
    fireEvent.change(screen.getByLabelText("Planilha"), {
      target: { value: "Extrato" },
    });
    await screen.findByText(/planilha Extrato/);
    fireEvent.change(screen.getByLabelText("Conta"), { target: { value: "a1" } });
    fireEvent.click(screen.getByRole("button", { name: /Gerar prévia/ }));

    expect(await screen.findByText(/Linha 3: Valor inválido/)).toBeTruthy();
    expect(await screen.findByText("Compra mercado")).toBeTruthy();
    expect(screen.getByText("Açougue Boi Forte")).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();

    fireEvent.click(
      screen.getByRole("button", { name: /Importar novas movimentações/ }),
    );
    await waitFor(() => expect(execute).toHaveBeenCalled());
    const action = execute.mock.calls[0][0];
    expect(action.type).toBe("import_batch");
    expect(action.accountId).toBe("a1");
    expect(action.rows).toHaveLength(2);
    expect(action.rows[0]).toMatchObject({
      date: "2025-03-05",
      description: "Compra mercado",
      amount: 12050,
      kind: "expense",
    });
    expect(
      await screen.findByText("2 movimentação(ões) importada(s)."),
    ).toBeTruthy();
  });

  it("mostra o erro do backend quando o XLSX é inválido, sem salvar", async () => {
    const call = vi.fn(async () => {
      throw new Error("O arquivo não é uma planilha .xlsx válida (conteúdo inválido).");
    });
    const execute = vi.fn().mockResolvedValue(undefined);
    renderUi(<Imports state={state} execute={execute} call={call} />);
    fireEvent.change(screen.getByLabelText("Arquivo do extrato"), {
      target: { files: [xlsxFile("quebrado.xlsx")] },
    });
    expect(
      await screen.findByText(/não é uma planilha \.xlsx válida/),
    ).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();
  });

  it("recusa extensão desconhecida e arquivo grande sem salvar (Fase 8.4)", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    renderUi(<Imports state={state} execute={execute} call={xlsxCall()} />);
    const input = screen.getByLabelText("Arquivo do extrato");

    // Extensão desconhecida não cai no ramo CSV.
    fireEvent.change(input, {
      target: { files: [new File(["conteudo"], "boleto.pdf")] },
    });
    expect(await screen.findByText(/Formato não suportado/)).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();

    // Acima de 20 MiB (tamanho declarado) é recusado antes do parse.
    const big = new File(["x"], "extrato.csv");
    Object.defineProperty(big, "size", { value: 20 * 1024 * 1024 + 1 });
    fireEvent.change(input, { target: { files: [big] } });
    expect(await screen.findByText(/excede o limite de 20 MiB/)).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();

    // Vazio também é recusado com mensagem clara.
    fireEvent.change(input, {
      target: { files: [new File([], "vazio.csv")] },
    });
    expect(await screen.findByText(/está vazio/)).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();
  });

  it("mantém o fluxo CSV existente (mapeamento e prévia)", async () => {
    const call = xlsxCall();
    const execute = vi.fn().mockResolvedValue(undefined);
    renderUi(<Imports state={state} execute={execute} call={call} />);
    const csvFile = new File(
      ["Data;Descrição;Valor\n2025-03-05;Compra mercado;-120.5"],
      "banco.csv",
      { type: "text/csv" },
    );
    fireEvent.change(screen.getByLabelText("Arquivo do extrato"), {
      target: { files: [csvFile] },
    });
    await screen.findByText("banco.csv");
    expect(call).not.toHaveBeenCalledWith("import_xlsx_sheets", expect.anything());
    fireEvent.click(screen.getByRole("button", { name: /Gerar prévia/ }));
    expect(await screen.findByText("Compra mercado")).toBeTruthy();
  });
});
