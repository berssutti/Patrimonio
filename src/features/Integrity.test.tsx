// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { IntegrityCheck } from "./Integrity";
import { SnackbarProvider } from "../components/Snackbar";

afterEach(() => cleanup());

const CHECKS = [
  { id: "ledger", title: "Livro-razão equilibrado", status: "ok", count: 0, detail: "Livro-razão conferido contra o documento em centavos." },
  { id: "transfers", title: "Transferências consistentes", status: "ok", count: 0, detail: "Transferências com origem, destino e moeda válidos." },
  { id: "invoices", title: "Pagamentos de fatura consistentes", status: "ok", count: 0, detail: "Pagamentos de fatura vinculados a cartões e contas corretos." },
  { id: "references", title: "Referências entre registros", status: "ok", count: 0, detail: "Todos os vínculos entre registros foram encontrados." },
  { id: "duplicates", title: "Movimentações possivelmente duplicadas", status: "ok", count: 0, detail: "Nenhuma movimentação duplicada aparente." },
  { id: "prices", title: "Cotações e avaliações", status: "ok", count: 0, detail: "Cotações e avaliações dos investimentos com quantidade estão atualizadas." },
];

describe("IntegrityCheck (0.12.0)", () => {
  it("mostra todos os checks sem problemas", async () => {
    const call = vi.fn(async () => ({
      generatedAt: "2026-12-22T12:00:00Z",
      ok: true,
      clean: true,
      errors: 0,
      warnings: 0,
      issueCount: 0,
      truncated: false,
      checks: CHECKS,
      issues: [],
    }));
    render(
      <SnackbarProvider>
        <IntegrityCheck call={call} canManage />
      </SnackbarProvider>,
    );
    expect(await screen.findByText("Nenhum problema encontrado")).toBeTruthy();
    expect(screen.getByText("Livro-razão equilibrado")).toBeTruthy();
    expect(screen.getByText("Movimentações possivelmente duplicadas")).toBeTruthy();
    expect(screen.getByText("Cotações e avaliações")).toBeTruthy();
    expect(call).toHaveBeenCalledWith("integrity_check");
  });

  it("distingue avisos de erros e permite rever a verificação", async () => {
    const warningResult = {
      generatedAt: "2026-12-22T12:00:00Z",
      ok: true,
      clean: false,
      errors: 0,
      warnings: 1,
      issueCount: 1,
      truncated: false,
      checks: CHECKS.map((c) =>
        c.id === "duplicates"
          ? { ...c, status: "warning", count: 1, detail: "Há grupos de movimentações semelhantes para conferir." }
          : c,
      ),
      issues: [
        {
          id: "duplicates:1",
          category: "duplicates",
          severity: "warning",
          title: "Movimentações possivelmente duplicadas",
          description: "2 lançamentos semelhantes em 2026-01-02.",
          collection: "transactions",
          entityId: "t1",
        },
      ],
    };
    const call = vi
      .fn()
      .mockResolvedValueOnce(warningResult)
      .mockResolvedValueOnce({
        ...warningResult,
        ok: false,
        errors: 1,
        warnings: 0,
        issueCount: 1,
        checks: CHECKS.map((c) =>
          c.id === "ledger"
            ? { ...c, status: "error", count: 1, detail: "Foram encontradas divergências no livro-razão." }
            : c,
        ),
        issues: [
          {
            id: "ledger:1",
            category: "ledger",
            severity: "error",
            title: "Saldo do livro diverge do documento",
            description: "Conta a1: livro com 0 centavos, documento com 100 centavos.",
            collection: "accounts",
            entityId: "a1",
          },
        ],
      });
    render(
      <SnackbarProvider>
        <IntegrityCheck call={call} canManage />
      </SnackbarProvider>,
    );
    expect(await screen.findByText("1 aviso(s) para conferir")).toBeTruthy();
    await userEvent.click(screen.getByText(/Ver detalhes dos problemas/));
    expect(screen.getByText(/2 lançamentos semelhantes/)).toBeTruthy();
    expect(screen.getByText(/Aviso: confirme antes de alterar/)).toBeTruthy();

    await userEvent.click(
      screen.getByRole("button", { name: /Verificar novamente/ }),
    );
    await waitFor(() =>
      expect(screen.getByText("1 erro(s) e 0 aviso(s)")).toBeTruthy(),
    );
    expect(screen.getByText("Saldo do livro diverge do documento")).toBeTruthy();
    expect(
      await screen.findByText("Integridade verificada: 1 erro(s) e 0 aviso(s)."),
    ).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain(
      "Integridade verificada: 1 erro(s)",
    );
  });

  it("exibe erro do backend sem travar", async () => {
    const call = vi.fn(async () => {
      throw new Error("Sem permissão para verificar a integridade dos dados.");
    });
    render(
      <SnackbarProvider>
        <IntegrityCheck call={call} canManage />
      </SnackbarProvider>,
    );
    expect(
      await screen.findByText("Sem permissão para verificar a integridade dos dados."),
    ).toBeTruthy();
  });

  it("não consulta nem renderiza para perfil sem gerenciamento", () => {
    const call = vi.fn();
    const { container } = render(
      <SnackbarProvider>
        <IntegrityCheck call={call} canManage={false} />
      </SnackbarProvider>,
    );
    expect(container.firstChild).toBeNull();
    expect(call).not.toHaveBeenCalled();
  });
});
