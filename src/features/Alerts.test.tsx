// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  AlertList,
  NotificationCenter,
  alertDestination,
  alertsFromState,
  unreadAlertCount,
} from "./Alerts";
import { SnackbarProvider } from "../components/Snackbar";

afterEach(cleanup);

const alerts = [
  {
    id: "diagnosis:liquidity",
    key: "diagnosis:liquidity",
    kind: "diagnosis",
    severity: "critical",
    title: "Liquidez",
    message: "Recursos equivalem a 0,3 meses.",
    dimensionId: "liquidity",
    entityKind: "dimension",
    entityId: "liquidity",
    status: "unread",
  },
  {
    id: "goal:g1",
    key: "goal:g1",
    kind: "goal_attention",
    severity: "warning",
    title: "Meta em atenção",
    message: "Reserva: projeção não atinge a meta.",
    goalId: "g1",
    entityKind: "goal",
    entityId: "g1",
    status: "read",
    readAt: "2026-01-10T10:00:00Z",
  },
  {
    id: "budget:b1",
    key: "budget:b1",
    kind: "budget_over",
    severity: "warning",
    title: "Orçamento excedido",
    message: "Mercado: realizado acima do planejado.",
    categoryId: "food",
    month: "2026-01",
    status: "dismissed",
    dismissedAt: "2026-01-11T10:00:00Z",
  },
];

describe("central de notificações (Fase 8B)", () => {
  it("conta não lidos do resumo e deduplica por id", () => {
    const state = {
      alerts: [...alerts, alerts[0]],
      alertSummary: { total: 3, unread: 1, read: 1, dismissed: 1, critical: 1, warning: 2, activeUnreadCritical: 1 },
    };
    expect(alertsFromState(state).length).toBe(3);
    expect(unreadAlertCount(state)).toBe(1);
    expect(unreadAlertCount({ dashboardAlerts: alerts })).toBe(1);
  });

  it("traduz cada tipo para a tela de origem sem inventar destino", () => {
    expect(alertDestination(alerts[0] as any)).toMatchObject({ page: "Visão geral" });
    expect(alertDestination(alerts[1] as any)).toMatchObject({ page: "Objetivos", goalId: "g1" });
    expect(alertDestination(alerts[2] as any)).toMatchObject({ page: "Orçamento", month: "2026-01" });
    expect(
      alertDestination({ id: "invoices:open", kind: "invoice_open", severity: "warning", title: "Faturas", message: "m", invoiceKey: "c1:2026-01" } as any),
    ).toMatchObject({ page: "Cartões", invoiceKey: "c1:2026-01" });
    expect(
      alertDestination({ id: "sync:x", kind: "sync_failure", severity: "critical", title: "Sync", message: "m" } as any),
    ).toMatchObject({ page: "Sincronização" });
    expect(
      alertDestination({ id: "backup:missing:never", kind: "backup_missing", severity: "warning", title: "Backup pendente", message: "m" } as any),
    ).toMatchObject({ page: "Configurações" });
    expect(alertDestination({ id: "x", kind: "desconhecido", severity: "warning", title: "t", message: "m" } as any)).toBeNull();
  });

  it("lista ativos, marca como lido, dispensa, navega e reabre", async () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    const onNavigate = vi.fn();
    render(
      <SnackbarProvider>
        <AlertList alerts={alerts as any} execute={execute} onNavigate={onNavigate} />
      </SnackbarProvider>,
    );
    // Dispensado fica escondido até pedir para mostrar.
    expect(screen.queryByText(/realizado acima do planejado/)).toBeNull();
    expect(screen.getByText(/Não lido/)).toBeTruthy();
    expect(screen.getByText(/Lido/)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Marcar como lido: Liquidez/ }));
    await waitFor(() => expect(execute).toHaveBeenCalled());
    expect(execute.mock.calls[0][0]).toMatchObject({ type: "alert_read" });
    expect(execute.mock.calls[0][0].alert.id).toBe("diagnosis:liquidity");

    fireEvent.click(screen.getByRole("button", { name: /Abrir origem: Meta em atenção/ }));
    expect(onNavigate).toHaveBeenCalledWith(expect.objectContaining({ id: "goal:g1" }));

    fireEvent.click(screen.getByRole("button", { name: /Dispensar: Meta em atenção/ }));
    await waitFor(() => expect(execute).toHaveBeenCalledTimes(2));
    expect(execute.mock.calls[1][0]).toMatchObject({ type: "alert_dismiss" });

    // Mostrar dispensados expõe o orçamento com ação de reabrir.
    fireEvent.click(screen.getByLabelText(/Mostrar dispensados/));
    expect(screen.getByText(/realizado acima do planejado/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /Reabrir alerta: Orçamento excedido/ }));
    await waitFor(() => expect(execute).toHaveBeenCalledTimes(3));
    expect(execute.mock.calls[2][0]).toMatchObject({ type: "alert_reopen" });
  });

  it("falha ao marcar como lido vira Snackbar de erro, sem travar a central", async () => {
    const execute = vi.fn().mockRejectedValue(new Error("Sem permissão para alterar alertas."));
    render(
      <SnackbarProvider>
        <AlertList alerts={alerts as any} execute={execute} />
      </SnackbarProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: /Marcar como lido: Liquidez/ }));
    expect(
      await screen.findByText("Sem permissão para alterar alertas."),
    ).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain("Sem permissão");
    // O alerta continua na lista para nova tentativa.
    expect(screen.getByText(/Recursos equivalem a 0,3 meses/)).toBeTruthy();
  });

  it("estado vazio e perfil somente leitura sem ações de estado", () => {
    const execute = vi.fn().mockResolvedValue(undefined);
    const { rerender } = render(
      <SnackbarProvider>
        <AlertList alerts={[]} execute={execute} />
      </SnackbarProvider>,
    );
    expect(screen.getByText("Nenhum alerta")).toBeTruthy();
    rerender(
      <SnackbarProvider>
        <AlertList alerts={alerts as any} execute={execute} readOnly />
      </SnackbarProvider>,
    );
    expect(screen.queryByRole("button", { name: /Marcar como lido/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /Dispensar:/ })).toBeNull();
  });

  it("a central mostra o resumo e fecha com Esc (Modal)", async () => {
    const onClose = vi.fn();
    render(
      <SnackbarProvider>
        <NotificationCenter
          state={{ alerts, alertSummary: { total: 3, unread: 1, read: 1, dismissed: 1, critical: 1, warning: 2, activeUnreadCritical: 1 } }}
          execute={vi.fn().mockResolvedValue(undefined)}
          onClose={onClose}
        />
      </SnackbarProvider>,
    );
    expect(screen.getByText(/Notificações/)).toBeTruthy();
    expect(screen.getByText(/1 alerta\(s\) não lido\(s\)/)).toBeTruthy();
    fireEvent.keyDown(document, { key: "Escape" });
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });
});
