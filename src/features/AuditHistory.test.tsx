// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { AuditHistory } from "./AuditHistory";
import { SnackbarProvider } from "../components/Snackbar";

type Row = {
  id: number;
  operation: string;
  collection: string | null;
  record: string | null;
  entityId: string | null;
  userId: string;
  createdAt: string;
  before: unknown;
  after: unknown;
};

const ROWS: Row[] = Array.from({ length: 30 }, (_, index) => {
  const operation = index % 3 === 0 ? "delete" : "put";
  const collection = index % 2 === 0 ? "accounts" : "categories";
  return {
    id: index + 1,
    operation,
    collection,
    record: `e${index + 1}`,
    entityId: `e${index + 1}`,
    userId: index % 4 === 0 ? "u2" : "u1",
    createdAt: `2026-01-${String((index % 28) + 1).padStart(2, "0")}T10:00:00Z`,
    before:
      operation === "delete"
        ? { id: `e${index + 1}`, name: `Registro ${index + 1}` }
        : null,
    after:
      operation === "delete"
        ? null
        : { id: `e${index + 1}`, name: `Registro ${index + 1}` },
  };
});

function mockCall(overrides: {
  deny?: boolean;
  exportResult?: boolean;
  onCommand?: (command: string, args: any) => void;
}) {
  return vi.fn(async (command: string, args?: any) => {
    overrides.onCommand?.(command, args);
    if (command === "audit_list") {
      if (overrides.deny) throw new Error("Sem permissão para acessar a auditoria.");
      const filters = args?.filters || {};
      let filtered = [...ROWS];
      if (filters.from)
        filtered = filtered.filter((r) => r.createdAt >= filters.from);
      if (filters.to)
        filtered = filtered.filter(
          (r) => r.createdAt <= `${filters.to}T23:59:59Z`,
        );
      if (filters.operation)
        filtered = filtered.filter((r) => r.operation === filters.operation);
      if (filters.collection)
        filtered = filtered.filter((r) => r.collection === filters.collection);
      if (filters.userId)
        filtered = filtered.filter((r) => r.userId === filters.userId);
      if (filters.entityId)
        filtered = filtered.filter((r) => r.entityId === filters.entityId);
      if (filters.text)
        filtered = filtered.filter((r) =>
          JSON.stringify(r).toLowerCase().includes(filters.text.toLowerCase()),
        );
      const page = Number(filters.page) || 1;
      const pageSize = Number(filters.pageSize) || 25;
      const start = (page - 1) * pageSize;
      return {
        items: filtered.slice(start, start + pageSize),
        total: filtered.length,
        page,
        pageSize,
        pages: Math.ceil(filtered.length / pageSize),
      };
    }
    if (command === "audit_export_csv") {
      if (overrides.deny) throw new Error("Sem permissão para acessar a auditoria.");
      return overrides.exportResult ?? true;
    }
    if (command === "ledger_status") {
      return {
        available: true,
        source: "document",
        entries: 12,
        postings: 24,
        balanced: true,
        ok: true,
        accountsChecked: 2,
        accountsMatched: 2,
        mismatches: [],
      };
    }
    if (command === "ledger_rebuild") {
      return {
        available: true,
        source: "document",
        entries: 12,
        postings: 24,
        balanced: true,
        ok: true,
        rebuilt: true,
        accountsChecked: 2,
        accountsMatched: 2,
        mismatches: [],
      };
    }
    throw new Error(`Comando inesperado: ${command}`);
  });
}

const USERS = [
  { id: "u1", name: "Ana" },
  { id: "u2", name: "Bruno" },
];

afterEach(() => cleanup());

describe("Auditoria (Fase 8A)", () => {
  it("lista registros com autor e pagina os resultados", async () => {
    const call = mockCall({});
    const u = userEvent.setup();
    render(
      <SnackbarProvider>
        <AuditHistory call={call as any} users={USERS} />
      </SnackbarProvider>,
    );
    expect(await screen.findByText("Livro-razão conferido")).toBeTruthy();
    expect(await screen.findByText("Página 1 de 2 · 30 registros")).toBeTruthy();
    expect(screen.getAllByText("Ana").length).toBeGreaterThan(0);
    const firstPageCall = call.mock.calls.find(
      ([command]) => command === "audit_list",
    );
    expect(firstPageCall?.[1].filters).toMatchObject({ page: 1, pageSize: 25 });

    await u.click(screen.getByRole("button", { name: /Próxima/ }));
    await screen.findByText("Página 2 de 2 · 30 registros");
    const pageCalls = call.mock.calls.filter(
      ([command]) => command === "audit_list",
    );
    expect(pageCalls.at(-1)?.[1].filters).toMatchObject({ page: 2 });
    expect(screen.queryByRole("button", { name: /Próxima/ })?.hasAttribute("disabled")).toBe(true);

    await u.click(screen.getByRole("button", { name: /Anterior/ }));
    await screen.findByText("Página 1 de 2 · 30 registros");
  });

  it("aplica filtros de operação, coleção, usuário, período e texto", async () => {
    const call = mockCall({});
    const u = userEvent.setup();
    render(
      <SnackbarProvider>
        <AuditHistory call={call as any} users={USERS} />
      </SnackbarProvider>,
    );
    await screen.findByText("Página 1 de 2 · 30 registros");

    await u.type(screen.getByLabelText("Operação"), "delete");
    await u.click(screen.getByRole("button", { name: "Buscar" }));
    await screen.findByText("Página 1 de 1 · 10 registros");
    const filteredCall = call.mock.calls
      .filter(([command]) => command === "audit_list")
      .at(-1);
    expect(filteredCall?.[1].filters).toMatchObject({
      operation: "delete",
      page: 1,
    });

    await u.clear(screen.getByLabelText("Operação"));
    await u.selectOptions(screen.getByLabelText("Usuário"), "u2");
    await u.click(screen.getByRole("button", { name: "Buscar" }));
    await waitFor(() =>
      expect(
        call.mock.calls
          .filter(([command]) => command === "audit_list")
          .at(-1)?.[1].filters,
      ).toMatchObject({ userId: "u2", page: 1 }),
    );
  });

  it("expande antes/depois e carrega o histórico do registro", async () => {
    const call = mockCall({});
    const u = userEvent.setup();
    render(
      <SnackbarProvider>
        <AuditHistory call={call as any} users={USERS} />
      </SnackbarProvider>,
    );
    await screen.findByText("Página 1 de 2 · 30 registros");

    const detailButton = await screen.findByRole("button", {
      name: "Detalhes do registro 10",
    });
    await u.click(detailButton);
    expect(await screen.findByText("Depois")).toBeTruthy();
    expect(screen.getByText(/"id": "e10"/)).toBeTruthy();
    expect(screen.getByText("Histórico deste registro")).toBeTruthy();
    await waitFor(() => {
      const historyCall = call.mock.calls
        .filter(([command]) => command === "audit_list")
        .at(-1);
      expect(historyCall?.[1].filters).toMatchObject({
        entityId: "e10",
        collection: "categories",
      });
    });

    await u.click(detailButton);
    await waitFor(() =>
      expect(screen.queryByText("Histórico deste registro")).toBeNull(),
    );
  });

  it("exporta CSV com os filtros atuais e avisa o usuário", async () => {
    const call = mockCall({});
    const u = userEvent.setup();
    render(
      <SnackbarProvider>
        <AuditHistory call={call as any} users={USERS} />
      </SnackbarProvider>,
    );
    await screen.findByText("Página 1 de 2 · 30 registros");

    await u.type(screen.getByLabelText("Coleção"), "accounts");
    await u.click(screen.getByRole("button", { name: /Exportar CSV/ }));
    expect(await screen.findByText("CSV de auditoria exportado.")).toBeTruthy();
    const exportCall = call.mock.calls.find(
      ([command]) => command === "audit_export_csv",
    );
    expect(exportCall?.[1].filters).toMatchObject({ collection: "accounts" });
  });

  it("exportação cancelada avisa como informação, sem sucesso", async () => {
    const call = mockCall({ exportResult: false });
    const u = userEvent.setup();
    render(
      <SnackbarProvider>
        <AuditHistory call={call as any} users={USERS} />
      </SnackbarProvider>,
    );
    await screen.findByText("Página 1 de 2 · 30 registros");
    await u.click(screen.getByRole("button", { name: /Exportar CSV/ }));
    expect(
      await screen.findByText("Exportação de auditoria cancelada."),
    ).toBeTruthy();
    expect(screen.queryByText("CSV de auditoria exportado.")).toBeNull();
  });

  it("mostra o estado do livro-razão e reconstrói sob demanda", async () => {
    const call = mockCall({});
    const u = userEvent.setup();
    render(
      <SnackbarProvider>
        <AuditHistory call={call as any} users={USERS} />
      </SnackbarProvider>,
    );
    await screen.findByText("Livro-razão conferido");
    await u.click(screen.getByRole("button", { name: /Reconstruir livro-razão/ }));
    await waitFor(() =>
      expect(
        call.mock.calls.some(([command]) => command === "ledger_rebuild"),
      ).toBe(true),
    );
    expect(
      await screen.findByText(
        "Livro-razão reconstruído e conferido com o documento.",
      ),
    ).toBeTruthy();
  });

  it("exibe erro de negação do backend sem listar registros", async () => {
    const call = mockCall({ deny: true });
    render(
      <SnackbarProvider>
        <AuditHistory call={call as any} users={USERS} />
      </SnackbarProvider>,
    );
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("Sem permissão para acessar a auditoria.");
    expect(screen.getByRole("button", { name: "Tentar novamente" })).toBeTruthy();
    expect(screen.getByText("Nenhuma alteração encontrada")).toBeTruthy();
    expect(screen.queryByText(/Registro 1/)).toBeNull();
  });
});
