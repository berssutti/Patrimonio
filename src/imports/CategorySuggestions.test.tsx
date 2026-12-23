// @vitest-environment jsdom
import React from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import CategorySuggestions from "./CategorySuggestions";
import { SnackbarProvider } from "../components/Snackbar";

afterEach(cleanup);

const state = {
  transactions: [
    { id: "t1", kind: "expense", date: "2026-02-01", description: "Padaria Central", amount: 1200, status: "realized" },
    { id: "t2", kind: "expense", date: "2026-02-02", description: "Posto Ipiranga", amount: 20000, status: "realized" },
  ],
  categories: [
    { id: "food", name: "Alimentação", kind: "expense" },
    { id: "transport", name: "Transporte", kind: "expense" },
  ],
};

function renderUi(ui: React.ReactElement) {
  return render(<SnackbarProvider>{ui}</SnackbarProvider>);
}

describe("CategorySuggestions", () => {
  it("mostra sugestões determinísticas, aplica somente após clique e usa aprovação para IA", async () => {
    const call = vi.fn(async (cmd: string) => {
      if (cmd === "ai_category_suggestions") {
        return {
          suggestions: [
            { transactionId: "t1", description: "Padaria Central", date: "2026-02-01", kind: "expense", amountCents: 1200, categoryId: "food", categoryName: "Alimentação", source: "history", confidence: 0.9 },
          ],
          unmatched: [{ transactionId: "t2" }],
          unmatchedCount: 1,
        };
      }
      if (cmd === "ai_categorize_with_ai") {
        return {
          status: "approval_required",
          approval: { id: "ap1", provider: "opencode", host: "opencode.ai", model: "deepseek-v4.1-flash", privacyMode: "pseudonymized", preview: "{\"transactions\":[{\"description\":\"Posto Ipiranga\"}]}" },
        };
      }
      if (cmd === "ai_categorize_approve") {
        return {
          status: "completed",
          suggestions: [
            { transactionId: "t2", description: "Posto Ipiranga", kind: "expense", amountCents: 20000, categoryId: "transport", categoryName: "Transporte", source: "ai", confidence: 0.7 },
          ],
        };
      }
      return null;
    });
    const execute = vi.fn().mockResolvedValue(undefined);
    renderUi(<CategorySuggestions state={state} execute={execute} call={call} />);
    await screen.findByText("Padaria Central");
    expect(execute).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: /Aplicar/ }));
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith({
        type: "put",
        collection: "transactions",
        item: expect.objectContaining({ id: "t1", categoryId: "food" }),
      }),
    );

    fireEvent.click(screen.getByRole("button", { name: /Classificar restantes com IA/ }));
    expect(await screen.findByText("Aprovar envio para categorização")).toBeTruthy();
    expect(screen.getByLabelText("Conteúdo exato a enviar").textContent).toContain("Posto Ipiranga");
    expect(call).not.toHaveBeenCalledWith("ai_categorize_approve", expect.anything());

    fireEvent.click(screen.getByRole("button", { name: /Aprovar envio/ }));
    await screen.findByText("Transporte");
    const applyButtons = screen.getAllByRole("button", { name: /Aplicar/ });
    fireEvent.click(applyButtons[applyButtons.length - 1]);
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith({
        type: "put",
        collection: "transactions",
        item: expect.objectContaining({ id: "t2", categoryId: "transport" }),
      }),
    );
  });

  it("mostra sugestão de estabelecimento antes da IA e lembra ao confirmar", async () => {
    const merchantState = {
      transactions: [
        { id: "t1", kind: "expense", date: "2026-02-01", description: "PADARIA CENTRAL CNPJ 12.345.678/0001-90", amount: 1200, status: "realized" },
        { id: "t2", kind: "expense", date: "2026-02-02", description: "Posto Ipiranga", amount: 20000, status: "realized" },
      ],
      categories: [
        { id: "food", name: "Alimentação", kind: "expense" },
        { id: "transport", name: "Transporte", kind: "expense" },
      ],
    };
    const call = vi.fn(async (cmd: string) => {
      if (cmd === "ai_category_suggestions") {
        return {
          suggestions: [
            { transactionId: "t1", description: "PADARIA CENTRAL CNPJ 12.345.678/0001-90", date: "2026-02-01", kind: "expense", amountCents: 1200, categoryId: "food", categoryName: "Alimentação", source: "merchant", confidence: 1, merchantId: "m1", merchantName: "Padaria Central", matchedAlias: "Padaria Central" },
            { transactionId: "t2", description: "Posto Ipiranga", date: "2026-02-02", kind: "expense", amountCents: 20000, categoryId: "transport", categoryName: "Transporte", source: "history", confidence: 0.8 },
          ],
          unmatched: [],
          unmatchedCount: 0,
        };
      }
      return null;
    });
    const execute = vi.fn().mockResolvedValue(undefined);
    renderUi(
      <CategorySuggestions state={merchantState} execute={execute} call={call} />,
    );

    // Origem "Estabelecimento" visível e nada aplicado sem clique.
    await screen.findByText(/Estabelecimento: Padaria Central/);
    expect(screen.getAllByText(/Estabelecimento/).length).toBeGreaterThan(0);
    expect(execute).not.toHaveBeenCalled();
    expect(call).not.toHaveBeenCalledWith("ai_categorize_with_ai", expect.anything());
    // Linha já vinda de estabelecimento não oferece lembrar de novo.
    expect(
      screen.getAllByRole("button", { name: /Lembrar estabelecimento/ }),
    ).toHaveLength(1);

    // Lembrar o posto grava o estabelecimento, sem mexer no lançamento.
    fireEvent.click(screen.getByRole("button", { name: /Lembrar estabelecimento/ }));
    const nameInput = screen.getByLabelText("Nome do estabelecimento") as HTMLInputElement;
    expect(nameInput.value).toBe("Posto Ipiranga");
    fireEvent.click(screen.getByRole("button", { name: /Salvar estabelecimento/ }));
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith({
        type: "put",
        collection: "merchants",
        item: {
          name: "Posto Ipiranga",
          aliases: ["Posto Ipiranga"],
          categoryId: "transport",
          kind: "expense",
        },
      }),
    );
    expect(
      execute.mock.calls.some(
        (args: any[]) => args[0]?.collection === "transactions",
      ),
    ).toBe(false);
    expect(await screen.findByText(/lembrado para sugestões futuras/)).toBeTruthy();

    // Aplicar a sugestão do estabelecimento continua exigindo o clique.
    const applyButtons = screen.getAllByRole("button", { name: /^Aplicar$/ });
    expect(applyButtons.length).toBeGreaterThan(0);
    fireEvent.click(applyButtons[0]);
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith({
        type: "put",
        collection: "transactions",
        item: expect.objectContaining({ id: "t1", categoryId: "food" }),
      }),
    );
  });
});
