// @vitest-environment jsdom
import React from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import Merchants from "./Merchants";
import { SnackbarProvider } from "../components/Snackbar";

afterEach(cleanup);

const baseState = {
  merchants: [
    {
      id: "m1",
      name: "Padaria Central",
      aliases: ["Padaria", "Padaria Central LTDA"],
      categoryId: "food",
      kind: "expense",
    },
  ],
  categories: [
    { id: "food", name: "Alimentação", kind: "expense" },
    { id: "salary", name: "Salário", kind: "income" },
  ],
};

function renderUi(ui: React.ReactElement) {
  return render(<SnackbarProvider>{ui}</SnackbarProvider>);
}

describe("Merchants (estabelecimentos conhecidos)", () => {
  it("lista estabelecimentos com categoria e tipo", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    renderUi(<Merchants state={baseState} execute={execute} />);
    expect(await screen.findByText("Padaria Central")).toBeTruthy();
    expect(screen.getAllByText("Alimentação").length).toBeGreaterThan(0);
    expect(screen.getByText("Padaria, Padaria Central LTDA")).toBeTruthy();
    expect(execute).not.toHaveBeenCalled();
  });

  it("adiciona um estabelecimento com apelidos separados por vírgula", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    renderUi(<Merchants state={baseState} execute={execute} />);
    fireEvent.change(screen.getByLabelText("Nome do estabelecimento"), {
      target: { value: "Posto Ipiranga" },
    });
    fireEvent.change(screen.getByLabelText("Apelidos do estabelecimento"), {
      target: { value: "Ipiranga, Posto Ipiranga SA" },
    });
    fireEvent.change(screen.getByLabelText("Categoria do estabelecimento"), {
      target: { value: "food" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Adicionar estabelecimento" }));
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith({
        type: "put",
        collection: "merchants",
        item: {
          name: "Posto Ipiranga",
          aliases: ["Ipiranga", "Posto Ipiranga SA"],
          categoryId: "food",
          kind: "expense",
        },
      }),
    );
    expect(await screen.findByText("Estabelecimento salvo.")).toBeTruthy();
  });

  it("edita preenchendo o formulário e remove com confirmação do clique", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    renderUi(<Merchants state={baseState} execute={execute} />);
    fireEvent.click(
      screen.getByRole("button", { name: "Editar estabelecimento Padaria Central" }),
    );
    const nameInput = screen.getByLabelText("Nome do estabelecimento") as HTMLInputElement;
    expect(nameInput.value).toBe("Padaria Central");
    fireEvent.change(nameInput, { target: { value: "Padaria Central Nova" } });
    fireEvent.click(screen.getByRole("button", { name: "Salvar estabelecimento" }));
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith({
        type: "put",
        collection: "merchants",
        item: expect.objectContaining({
          id: "m1",
          name: "Padaria Central Nova",
          categoryId: "food",
          kind: "expense",
        }),
      }),
    );

    fireEvent.click(
      screen.getByRole("button", { name: "Remover estabelecimento Padaria Central" }),
    );
    await waitFor(() =>
      expect(execute).toHaveBeenCalledWith({
        type: "delete",
        collection: "merchants",
        id: "m1",
      }),
    );
  });

  it("mostra estado vazio sem estabelecimentos", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    renderUi(
      <Merchants state={{ merchants: [], categories: [] }} execute={execute} />,
    );
    expect(await screen.findByText(/Nenhum estabelecimento lembrado/)).toBeTruthy();
  });
});
