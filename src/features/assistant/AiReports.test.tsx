// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import {
  AiReports,
  buildEvidenceExplainRequest,
  evidenceDestination,
  explainBlockReasonFromSettings,
  type AiReportExplainRequest,
  type EvidenceDestination,
} from "./AiReports";
import { useAiReports, AI_REPORTS_POLL_MS } from "./useAiReports";
import type { AiReport } from "../../contract";
import { SnackbarProvider } from "../../components/Snackbar";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const SCHEDULE = { enabled: true, frequency: "monthly", dayOfMonth: 5 };

function sampleReports(): AiReport[] {
  return [
    {
      id: "r2",
      type: "monthly_review",
      period: "2026-01",
      content:
        "Revisão mensal — 2026-01\nReceitas: R$ 5.000,00 · Despesas: R$ 1.500,00 · Economia: R$ 3.500,00\n- Orçamento de Alimentação excedido em R$ 50,00.",
      evidence: [
        {
          kind: "monthly_summary",
          month: "2026-01",
          label: "Resumo do mês",
          valueCents: 350000,
          valueBrl: "R$ 3.500,00",
          categoryId: null,
          goalId: null,
          id: null,
          detail: { incomeCents: 500000, expenseCents: 150000, netCents: 350000 },
        },
        {
          kind: "budget_over",
          month: "2026-01",
          label: "Alimentação",
          valueCents: 5000,
          valueBrl: "R$ 50,00",
          categoryId: "food",
          goalId: null,
          id: "food",
          detail: { plannedCents: 10000, actualCents: 15000, overCents: 5000, partial: false },
        },
        {
          kind: "goal_attention",
          month: "2026-01",
          label: "Viagem",
          valueCents: 900000,
          valueBrl: "R$ 9.000,00",
          categoryId: null,
          goalId: "g1",
          id: "g1",
          detail: { reachesTarget: false, basisPoints: 1000, targetCents: 1000000 },
        },
        {
          kind: "invoice_open",
          month: "2026-01",
          label: "Faturas em aberto",
          valueCents: 80000,
          valueBrl: "R$ 800,00",
          categoryId: null,
          goalId: null,
          id: "invoices:open",
          detail: {
            count: 1,
            invoices: [
              { key: "inv1", dueDate: "2026-02-10", remainingCents: 80000, overdue: false },
            ],
          },
        },
        {
          kind: "kind_desconhecido",
          month: "2026-01",
          label: "Origem antiga",
          valueCents: null,
          valueBrl: null,
          categoryId: null,
          goalId: null,
          id: "x1",
          detail: {},
        },
      ],
      createdAt: "2026-02-05T10:00:00",
      readAt: null,
    },
    {
      id: "r1",
      type: "monthly_review",
      period: "2025-12",
      content: "Revisão mensal — 2025-12\nReceitas: R$ 4.000,00 · Despesas: R$ 1.000,00 · Economia: R$ 3.000,00",
      evidence: [],
      createdAt: "2026-01-05T10:00:00",
      readAt: "2026-01-06T10:00:00",
    },
  ];
}

function settingsPayload(overrides: Record<string, any> = {}) {
  return {
    settings: {
      provider: "opencode",
      protocol: "openai",
      baseUrl: "https://opencode.ai/inference/go/openai/v1",
      model: "glm-4.5",
      privacyMode: "pseudonymized",
      temperature: 0.2,
      maxTokens: 900,
      monthlyLimitUsd: 10,
      allowedTools: null,
      ...(overrides.settings || {}),
    },
    hasKey: overrides.hasKey ?? true,
    presets: [
      {
        id: "opencode",
        name: "OpenCode Go",
        protocol: "openai",
        baseUrl: "https://opencode.ai/inference/go/openai/v1",
        model: "glm-4.5",
        requiresKey: true,
        local: false,
        note: "Padrão.",
      },
    ],
    privacyModes: [],
    tools: [],
    monthlyUsage: overrides.monthlyUsage ?? {
      month: "2026-02",
      calls: 1,
      inputTokens: 10,
      outputTokens: 5,
      costUsdMicros: 100,
      costUsd: 0.0001,
      estimatedCalls: 0,
      limitUsd: 10,
      blocked: false,
    },
  };
}

function makeCall(overrides: Record<string, any> = {}) {
  let reports = sampleReports();
  const unread = () => reports.filter((r) => !r.readAt).length;
  const call = vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd in overrides) {
      const handler = overrides[cmd];
      return typeof handler === "function" ? handler(args) : handler;
    }
    switch (cmd) {
      case "ai_ensure_due_reports":
        return {
          generated: [],
          generatedCount: 0,
          duePeriod: null,
          unreadCount: unread(),
          schedule: SCHEDULE,
        };
      case "ai_list_reports":
        return {
          reports: structuredClone(reports),
          unreadCount: unread(),
          schedule: SCHEDULE,
        };
      case "ai_get_report":
        return structuredClone(reports.find((r) => r.id === args?.id) ?? null);
      case "ai_mark_report_read": {
        const found = reports.find((r) => r.id === args?.id);
        if (found) found.readAt = "2026-02-06T10:00:00";
        return { id: args?.id, read: true, unreadCount: unread() };
      }
      case "ai_generate_report": {
        const period = typeof args?.period === "string" ? args.period : "2026-01";
        const existing = reports.find((r) => r.period === period);
        if (existing) return { report: structuredClone(existing), created: false };
        const created: AiReport = {
          id: `r-${period}`,
          type: "monthly_review",
          period,
          content: `Revisão mensal — ${period}\nReceitas: R$ 0,00 · Despesas: R$ 0,00 · Economia: R$ 0,00`,
          evidence: [],
          createdAt: "2026-02-10T10:00:00",
          readAt: null,
        };
        reports = [created, ...reports];
        return { report: structuredClone(created), created: true };
      }
      case "ai_settings":
        return settingsPayload();
      default:
        return null;
    }
  });
  return { call, getReports: () => reports };
}

type HarnessProps = {
  call: any;
  enabled?: boolean;
  profileKey?: string;
  onEvidenceNavigate?: (d: EvidenceDestination) => void;
  onExplain?: (r: AiReportExplainRequest) => void;
};

function HarnessInner({
  call,
  enabled = true,
  profileKey = "u1",
  onEvidenceNavigate,
  onExplain,
}: HarnessProps) {
  const controller = useAiReports({ call, enabled, profileKey });
  return (
    <AiReports
      controller={controller}
      call={call}
      onEvidenceNavigate={onEvidenceNavigate}
      onExplain={onExplain}
    />
  );
}

function Harness(props: HarnessProps) {
  return (
    <SnackbarProvider>
      <HarnessInner {...props} />
    </SnackbarProvider>
  );
}

async function openJanReport() {
  fireEvent.click(
    await screen.findByRole("button", {
      name: /Abrir relatório de Janeiro de 2026/,
    }),
  );
}

describe("evidenceDestination (fontes clicáveis)", () => {
  it("mapeia cada kind conhecido para a tela de origem com contexto", () => {
    const base = {
      month: "2026-01",
      label: "X",
      valueCents: null,
      valueBrl: null,
      categoryId: null,
      goalId: null,
      id: null,
      detail: {},
    };
    expect(evidenceDestination({ ...base, kind: "monthly_summary" })).toEqual({
      page: "Visão geral",
      month: "2026-01",
    });
    expect(
      evidenceDestination({ ...base, kind: "diagnosis", id: "liquidity" }),
    ).toEqual({ page: "Visão geral", month: "2026-01", diagnosisId: "liquidity" });
    expect(
      evidenceDestination({ ...base, kind: "category_change", categoryId: "food" }),
    ).toEqual({ page: "Transações", month: "2026-01", categoryId: "food" });
    expect(
      evidenceDestination({ ...base, kind: "budget_over", categoryId: "food" }),
    ).toEqual({ page: "Orçamento", month: "2026-01", categoryId: "food" });
    expect(
      evidenceDestination({
        ...base,
        kind: "invoice_open",
        id: "invoices:open",
        detail: { invoices: [{ key: "inv9" }] },
      }),
    ).toEqual({ page: "Cartões", month: "2026-01", invoiceKey: "inv9" });
    expect(
      evidenceDestination({ ...base, kind: "goal_attention", goalId: "g1" }),
    ).toEqual({ page: "Objetivos", month: "2026-01", goalId: "g1" });
    expect(evidenceDestination({ ...base, kind: "desconhecido" })).toBeNull();
  });

  it("monta a pergunta de explicação só com rótulos conferíveis", () => {
    const [report] = sampleReports();
    const budget = report.evidence.find((e) => e.kind === "budget_over")!;
    const request = buildEvidenceExplainRequest(report, budget);
    expect(request.question).toContain("Alimentação");
    expect(request.question).toContain("Janeiro de 2026");
    expect(request.context).toEqual({
      page: "Relatórios proativos",
      section: "Orçamento excedido",
      month: "2026-01",
      filters: { category: "Alimentação" },
    });
  });

  it("bloqueia a explicação quando desativado, sem chave ou no limite", () => {
    expect(explainBlockReasonFromSettings(null)).toMatch(/indisponível/);
    expect(
      explainBlockReasonFromSettings(
        settingsPayload({ settings: { privacyMode: "disabled" } }),
      ),
    ).toMatch(/desativada/);
    expect(
      explainBlockReasonFromSettings(settingsPayload({ hasKey: false })),
    ).toMatch(/Chave/);
    expect(
      explainBlockReasonFromSettings(
        settingsPayload({
          monthlyUsage: {
            month: "2026-02",
            calls: 9,
            inputTokens: 1,
            outputTokens: 1,
            costUsdMicros: 10_000_000,
            costUsd: 10,
            estimatedCalls: 0,
            limitUsd: 10,
            blocked: true,
          },
        }),
      ),
    ).toMatch(/Limite mensal/);
    expect(explainBlockReasonFromSettings(settingsPayload())).toBeNull();
  });
});

describe("Central de relatórios proativos (6D)", () => {
  it("lista lidos/não lidos, abre o relatório e marca como lido", async () => {
    const { call } = makeCall();
    render(<Harness call={call} />);
    expect(
      await screen.findByRole("button", { name: /Abrir relatório de Janeiro de 2026/ }),
    ).toBeTruthy();
    expect(screen.getByText("1 não lido(s)")).toBeTruthy();
    expect(screen.getByText("Não lido")).toBeTruthy();
    expect(screen.getByText("Lido")).toBeTruthy();

    await openJanReport();

    expect(
      await screen.findByText(/Orçamento de Alimentação excedido/),
    ).toBeTruthy();
    expect(call).toHaveBeenCalledWith("ai_get_report", { id: "r2" });
    expect(call).toHaveBeenCalledWith("ai_mark_report_read", { id: "r2" });
    await waitFor(() => expect(screen.getByText("Nenhum não lido")).toBeTruthy());
    expect(screen.queryByText("Não lido")).toBeNull();
  });

  it("clique em evidência de orçamento navega para Orçamento com mês/categoria", async () => {
    const { call } = makeCall();
    const onEvidenceNavigate = vi.fn();
    render(<Harness call={call} onEvidenceNavigate={onEvidenceNavigate} />);
    await openJanReport();
    await screen.findByText(/Orçamento de Alimentação excedido/);

    fireEvent.click(
      screen.getByRole("button", { name: "Abrir Alimentação em Orçamento" }),
    );
    expect(onEvidenceNavigate).toHaveBeenCalledTimes(1);
    expect(onEvidenceNavigate).toHaveBeenCalledWith({
      page: "Orçamento",
      month: "2026-01",
      categoryId: "food",
    });

    fireEvent.click(
      screen.getByRole("button", { name: "Abrir Viagem em Objetivos" }),
    );
    expect(onEvidenceNavigate).toHaveBeenLastCalledWith({
      page: "Objetivos",
      month: "2026-01",
      goalId: "g1",
    });
  });

  it("evidência sem destino degrada com mensagem clara, sem botão", async () => {
    const { call } = makeCall();
    render(<Harness call={call} onEvidenceNavigate={vi.fn()} />);
    await openJanReport();
    await screen.findByText(/Orçamento de Alimentação excedido/);
    expect(screen.getByText("Origem antiga")).toBeTruthy();
    expect(
      screen.getByText(/Sem tela de origem disponível para esta evidência/),
    ).toBeTruthy();
    expect(
      screen.queryByRole("button", { name: /Abrir Origem antiga/ }),
    ).toBeNull();
  });

  it("Explicar com IA pré-preenche pergunta/contexto sem enviar nada", async () => {
    const { call } = makeCall();
    const onExplain = vi.fn();
    render(<Harness call={call} onExplain={onExplain} />);
    await openJanReport();
    await screen.findByText(/Orçamento de Alimentação excedido/);

    fireEvent.click(
      screen.getByRole("button", {
        name: "Explicar com IA: Orçamento excedido Alimentação",
      }),
    );
    expect(onExplain).toHaveBeenCalledTimes(1);
    const request = onExplain.mock.calls[0][0] as AiReportExplainRequest;
    expect(request.question).toContain("Alimentação");
    expect(request.context.month).toBe("2026-01");
    expect(
      call.mock.calls.some(([cmd]: any[]) => cmd === "ai_send_message"),
    ).toBe(false);
  });

  it("desabilita Explicar com IA com motivo quando a IA está desativada", async () => {
    const { call } = makeCall({
      ai_settings: () =>
        settingsPayload({ settings: { privacyMode: "disabled" } }),
    });
    const onExplain = vi.fn();
    render(<Harness call={call} onExplain={onExplain} />);
    await openJanReport();
    await screen.findByText(/Orçamento de Alimentação excedido/);

    const button = await screen.findByRole("button", {
      name: "Explicar com IA: Orçamento excedido Alimentação",
    });
    await waitFor(() => expect(button).toHaveProperty("disabled", true));
    expect(screen.getAllByText(/Explicar com IA indisponível/).length).toBeGreaterThan(0);
    expect(screen.getByText(/Inteligência artificial desativada/)).toBeTruthy();
    fireEvent.click(button);
    expect(onExplain).not.toHaveBeenCalled();
  });

  it("gera sob demanda para o mês escolhido e mostra o novo relatório", async () => {
    const { call } = makeCall();
    render(<Harness call={call} />);
    await screen.findByRole("button", { name: /Abrir relatório de Janeiro de 2026/ });

    fireEvent.change(screen.getByLabelText("Mês para gerar relatório"), {
      target: { value: "2025-11" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Gerar relatório" }));

    await waitFor(() =>
      expect(call).toHaveBeenCalledWith("ai_generate_report", {
        period: "2025-11",
      }),
    );
    expect(
      await screen.findByRole("button", {
        name: /Abrir relatório de Novembro de 2025/,
      }),
    ).toBeTruthy();
    expect(await screen.findByText(/Relatório de 2025-11 gerado/)).toBeTruthy();
  });

  it("falha ao gerar vira Snackbar global e o retry substitui pelo sucesso", async () => {
    let attempts = 0;
    const { call } = makeCall({
      ai_generate_report: () => {
        attempts += 1;
        if (attempts === 1) throw new Error("geração falhou");
        return {
          report: {
            id: "r-2025-11",
            type: "monthly_review",
            period: "2025-11",
            content: "Revisão mensal — 2025-11\nReceitas: R$ 0,00",
            evidence: [],
            createdAt: "2026-02-10T10:00:00",
            readAt: null,
          },
          created: true,
        };
      },
    });
    render(<Harness call={call} />);
    await screen.findByRole("button", {
      name: /Abrir relatório de Janeiro de 2026/,
    });

    fireEvent.change(screen.getByLabelText("Mês para gerar relatório"), {
      target: { value: "2025-11" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Gerar relatório" }));

    const errorText = await screen.findByText("geração falhou");
    expect(errorText.closest(".snackbar--global")).toBeTruthy();
    expect(errorText.closest(".ai-reports")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Tentar novamente" }));
    expect(
      await screen.findByText(/Relatório de 2025-11 gerado/),
    ).toBeTruthy();
    await waitFor(() =>
      expect(screen.queryByText("geração falhou")).toBeNull(),
    );
    expect(attempts).toBe(2);
  });

  it("atualizar explícito confirma com Snackbar global", async () => {
    const { call } = makeCall();
    render(<Harness call={call} />);
    await screen.findByRole("button", {
      name: /Abrir relatório de Janeiro de 2026/,
    });

    fireEvent.click(screen.getByRole("button", { name: "Atualizar" }));
    const text = await screen.findByText("Relatórios atualizados.");
    expect(text.closest(".snackbar--global")).toBeTruthy();
  });

  it("estado vazio sem relatórios", async () => {
    const { call } = makeCall({
      ai_list_reports: () => ({ reports: [], unreadCount: 0, schedule: SCHEDULE }),
      ai_ensure_due_reports: () => ({
        generated: [],
        generatedCount: 0,
        duePeriod: null,
        unreadCount: 0,
        schedule: SCHEDULE,
      }),
    });
    render(<Harness call={call} />);
    expect(await screen.findByText("Nenhum relatório ainda")).toBeTruthy();
  });

  it("erro de listagem aparece com tentar de novo", async () => {
    const { call } = makeCall({
      ai_list_reports: () => {
        throw new Error("cofre bloqueado");
      },
    });
    render(<Harness call={call} />);
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("cofre bloqueado");
    expect(
      screen.getByRole("button", { name: "Tentar novamente" }),
    ).toBeTruthy();
  });

  it("perfil sem módulo ai (enabled=false) não consulta nada", async () => {
    const { call } = makeCall();
    render(<Harness call={call} enabled={false} />);
    await act(async () => {});
    expect(
      call.mock.calls.some(([cmd]: any[]) =>
        ["ai_ensure_due_reports", "ai_list_reports"].includes(cmd),
      ),
    ).toBe(false);
    expect(screen.queryByText("Relatórios proativos")).toBeNull();
  });
});

describe("ciclo de vida do agendamento (ensure no open + timer)", () => {
  it("chama ensure ao montar, repete no timer e limpa ao desmontar", async () => {
    vi.useFakeTimers();
    const { call } = makeCall();
    const { unmount } = render(<Harness call={call} />);
    await act(async () => {});
    const ensureCalls = () =>
      call.mock.calls.filter(([cmd]: any[]) => cmd === "ai_ensure_due_reports")
        .length;
    expect(ensureCalls()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(AI_REPORTS_POLL_MS);
    });
    expect(ensureCalls()).toBe(2);

    unmount();
    await act(async () => {
      vi.advanceTimersByTime(AI_REPORTS_POLL_MS * 3);
    });
    expect(ensureCalls()).toBe(2);
  });

  it("reconsome ao trocar de perfil e para ao desabilitar o módulo", async () => {
    vi.useFakeTimers();
    const { call } = makeCall();
    const ensureCalls = () =>
      call.mock.calls.filter(([cmd]: any[]) => cmd === "ai_ensure_due_reports")
        .length;
    const { rerender } = render(<Harness call={call} profileKey="u1" />);
    await act(async () => {});
    expect(ensureCalls()).toBe(1);

    rerender(<Harness call={call} profileKey="u2" />);
    await act(async () => {});
    expect(ensureCalls()).toBe(2);

    rerender(<Harness call={call} profileKey="u2" enabled={false} />);
    await act(async () => {
      vi.advanceTimersByTime(AI_REPORTS_POLL_MS * 3);
    });
    expect(ensureCalls()).toBe(2);
  });

  it("falha do ensure em segundo plano é silenciosa e a lista ainda aparece", async () => {
    const { call } = makeCall({
      ai_ensure_due_reports: () => {
        throw new Error("Relatórios exigem o módulo de IA");
      },
    });
    render(<Harness call={call} />);
    expect(
      await screen.findByRole("button", { name: /Abrir relatório de Janeiro de 2026/ }),
    ).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
