import React, { useMemo, useState } from "react";
import {
  GraduationCap,
  Pencil,
  Plus,
  ScrollText,
  Trash2,
  X,
} from "lucide-react";
import {
  EmptyState,
  Money,
  TableWrap,
  formatDate,
  formatMoney,
  useConfirm,
} from "../../ui";
import { Alert, useSnackbar } from "../../components/Snackbar";
import { NumericInput } from "../../numeric";
import {
  VISIBILITY_OPTIONS,
  errMessage,
  moneyInput,
  parseMoney,
  parsePercentBps,
  percentInput,
  type Item,
} from "../planning/simulatorShared";

/**
 * Planejamento sucessório básico e educação/filhos (Fase 7A, itens 7.2/7.3):
 * CRUD das coleções `successionPlans` e `educationPlans` (módulo `family`,
 * visibilidade por registro aplicada no backend), resumo sucessório e
 * projeções de educação calculados no snapshot. Nada aqui é orientação
 * jurídica nem altera saldos, metas ou lançamentos.
 */
export type FamilyPlanningProps = {
  state: Item;
  execute: (action: any) => Promise<any>;
};

function asArray(value: any): Item[] {
  return Array.isArray(value) ? value : [];
}

function num(value: any): number | null {
  const n = typeof value === "string" ? Number(value) : value;
  return typeof n === "number" && Number.isFinite(n) ? n : null;
}

function pctText(bps: any): string {
  const n = num(bps);
  if (n == null) return "—";
  return new Intl.NumberFormat("pt-BR", {
    style: "percent",
    maximumFractionDigits: 2,
  }).format(n / 10000);
}

function isFamilyOff(state: Item): boolean {
  return state?.privacy?.modules?.family === false;
}

function isReadOnly(state: Item): boolean {
  return state?.privacy?.readOnly === true || state?.privacy?.permissions?.readOnly === true;
}

/* ------------------------------------------------------------------ */
/* 7.2 Planejamento sucessório básico                                 */
/* ------------------------------------------------------------------ */

type DistributionDraft = {
  assetKind: string;
  assetId: string;
  beneficiaryMemberId: string;
  percent: string;
};

type InsuranceDraft = {
  name: string;
  kind: string;
  provider: string;
  beneficiaryMemberId: string;
  percent: string;
  coverage: string;
  premium: string;
};

const emptyDistribution = (): DistributionDraft => ({
  assetKind: "investment",
  assetId: "",
  beneficiaryMemberId: "",
  percent: "",
});

const emptyInsurance = (): InsuranceDraft => ({
  name: "",
  kind: "life",
  provider: "",
  beneficiaryMemberId: "",
  percent: "",
  coverage: "",
  premium: "",
});

export function SuccessionPlansSection({ state, execute }: FamilyPlanningProps) {
  const snackbar = useSnackbar();
  const { confirm, confirmDialog } = useConfirm();
  const plans = asArray(state.successionPlans);
  const summary: Item | null = state.successionSummary || null;
  const members = asArray(state.members);
  const canWrite = !isReadOnly(state) && !isFamilyOff(state);

  const memberById = useMemo(() => {
    const map = new Map<string, Item>();
    for (const member of members) map.set(String(member.id), member);
    return map;
  }, [members]);
  const memberName = (id: any) =>
    String(memberById.get(String(id || ""))?.name || "Integrante");

  function assetOptions(kind: string): Item[] {
    if (kind === "investment") return asArray(state.investments);
    if (kind === "asset") return asArray(state.assets).filter((a) => String(a.kind || "asset") === "asset");
    if (kind === "account")
      return asArray(state.accounts).filter((a) => a.type !== "loan");
    return [];
  }
  function assetLabel(kind: string, assetId: string): string {
    const found = assetOptions(kind).find((a) => String(a.id) === String(assetId));
    if (!found) return String(assetId || "—");
    return String(found.name || found.symbol || found.id);
  }

  const [editingId, setEditingId] = useState("");
  const [name, setName] = useState("");
  const [notes, setNotes] = useState("");
  const [memberId, setMemberId] = useState("");
  const [visibility, setVisibility] = useState("joint");
  const [distributions, setDistributions] = useState<DistributionDraft[]>([emptyDistribution()]);
  const [insurances, setInsurances] = useState<InsuranceDraft[]>([emptyInsurance()]);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const [showForm, setShowForm] = useState(false);

  function resetForm() {
    setEditingId("");
    setName("");
    setNotes("");
    setMemberId("");
    setVisibility("joint");
    setDistributions([emptyDistribution()]);
    setInsurances([emptyInsurance()]);
    setError("");
    setShowForm(false);
  }

  function openEdit(plan: Item) {
    setEditingId(String(plan.id));
    setName(String(plan.name || ""));
    setNotes(String(plan.notes || ""));
    setMemberId(String(plan.memberId || ""));
    setVisibility(String(plan.visibility || "joint"));
    const dists = asArray(plan.distributions);
    setDistributions(
      dists.length
        ? dists.map((d) => ({
            assetKind: String(d.assetKind || "investment"),
            assetId: String(d.assetId || ""),
            beneficiaryMemberId: String(d.beneficiaryMemberId || ""),
            percent: percentInput(d.percentBps),
          }))
        : [emptyDistribution()],
    );
    const inss = asArray(plan.insurances);
    setInsurances(
      inss.length
        ? inss.map((ins) => ({
            name: String(ins.name || ""),
            kind: String(ins.kind || "other"),
            provider: String(ins.provider || ""),
            beneficiaryMemberId: String(ins.beneficiaryMemberId || ""),
            percent: ins.percentBps != null ? percentInput(ins.percentBps) : "",
            coverage: ins.coverageCents != null ? moneyInput(ins.coverageCents) : "",
            premium: ins.monthlyPremiumCents != null ? moneyInput(ins.monthlyPremiumCents) : "",
          }))
        : [emptyInsurance()],
    );
    setError("");
    setShowForm(true);
  }

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    setError("");
    const cleanName = name.trim().replace(/\s+/g, " ");
    if (!cleanName) {
      setError("Nome do plano: informe um nome de 1 a 120 caracteres.");
      return;
    }
    let distRows: Item[] = [];
    try {
      const sums = new Map<string, number>();
      for (let i = 0; i < distributions.length; i += 1) {
        const row = distributions[i];
        const touched =
          row.assetId || row.beneficiaryMemberId || row.percent.trim() !== "";
        if (!touched) continue;
        const label = `Distribuição ${i + 1}`;
        if (!row.assetId) {
          throw new Error(`${label}: selecione um ativo.`);
        }
        if (!row.beneficiaryMemberId) {
          throw new Error(`${label}: selecione um beneficiário.`);
        }
        const percentBps = parsePercentBps(row.percent, `${label} — Percentual (%)`, 1, 10000);
        const key = `${row.assetKind}:${row.assetId}`;
        const total = (sums.get(key) || 0) + percentBps;
        if (total > 10000) {
          throw new Error(
            `${label}: a soma dos percentuais deste ativo excede 100%.`,
          );
        }
        sums.set(key, total);
        distRows.push({
          assetKind: row.assetKind,
          assetId: row.assetId,
          beneficiaryMemberId: row.beneficiaryMemberId,
          percentBps,
        });
      }
    } catch (caught) {
      setError(errMessage(caught));
      return;
    }
    let insuranceRows: Item[] = [];
    try {
      for (let i = 0; i < insurances.length; i += 1) {
        const row = insurances[i];
        const touched =
          row.name.trim() !== "" ||
          row.provider.trim() !== "" ||
          row.beneficiaryMemberId ||
          row.percent.trim() !== "" ||
          row.coverage.trim() !== "" ||
          row.premium.trim() !== "";
        if (!touched) continue;
        const label = `Seguro/previdência ${i + 1}`;
        const insName = row.name.trim().replace(/\s+/g, " ");
        if (!insName) {
          throw new Error(`${label}: informe o nome do seguro/previdência.`);
        }
        if (!row.beneficiaryMemberId) {
          throw new Error(`${label}: selecione um beneficiário.`);
        }
        const record: Item = {
          name: insName,
          kind: row.kind,
          beneficiaryMemberId: row.beneficiaryMemberId,
        };
        if (row.provider.trim()) record.provider = row.provider.trim();
        if (row.percent.trim() !== "") {
          record.percentBps = parsePercentBps(
            row.percent,
            `${label} — Percentual do beneficiário (%)`,
            1,
            10000,
          );
        }
        if (row.coverage.trim() !== "") {
          record.coverageCents = parseMoney(row.coverage, `${label} — Cobertura (R$)`);
        }
        if (row.premium.trim() !== "") {
          record.monthlyPremiumCents = parseMoney(
            row.premium,
            `${label} — Prêmio mensal (R$)`,
          );
        }
        insuranceRows.push(record);
      }
    } catch (caught) {
      setError(errMessage(caught));
      return;
    }

    const item: Item = {
      name: cleanName,
      visibility,
      distributions: distRows,
      insurances: insuranceRows,
    };
    if (notes.trim()) item.notes = notes.trim();
    if (memberId) item.memberId = memberId;
    if (editingId) item.id = editingId;

    setSaving(true);
    const token = snackbar.getSessionToken();
    const saveKey = editingId
      ? "family.succession.update"
      : "family.succession.create";
    try {
      await execute({ type: "put", collection: "successionPlans", item });
      resetForm();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success(
          editingId ? "Plano sucessório atualizado." : "Plano sucessório criado.",
          { key: saveKey },
        );
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errMessage(caught), { key: saveKey });
      }
    } finally {
      setSaving(false);
    }
  }

  async function removePlan(plan: Item) {
    setError("");
    const accepted = await confirm({
      title: "Excluir plano sucessório",
      message: `Excluir o plano “${String(plan.name || "sem nome")}”?`,
      confirmLabel: "Confirmar exclusão",
      cancelLabel: "Cancelar",
      tone: "danger",
    });
    if (!accepted) return;
    const token = snackbar.getSessionToken();
    try {
      await execute({ type: "delete", collection: "successionPlans", id: plan.id });
      if (editingId === String(plan.id)) resetForm();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Plano sucessório excluído.", {
          key: "family.succession.delete",
        });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errMessage(caught), { key: "family.succession.delete" });
      }
    }
  }

  const summaryByPlan = useMemo(() => {
    const map = new Map<string, Item>();
    for (const row of asArray(summary?.plans)) map.set(String(row.planId), row);
    return map;
  }, [summary]);

  const disclaimer =
    String(summary?.disclaimer || "") ||
    "Plano sucessório básico apenas para organização familiar: não é orientação jurídica, testamento nem substituto da orientação de profissional habilitado.";

  return (
    <section className="card family-section" aria-labelledby="family-sucessao-title">
      <div className="panel-head">
        <div>
          <h2 id="family-sucessao-title">Planejamento sucessório básico</h2>
          <p className="subtitle">
            Distribuição de ativos por beneficiário e seguros/previdência com
            beneficiários, com resumo consolidado calculado no sistema.
          </p>
        </div>
        <ScrollText size={20} className="family-section-icon" aria-hidden="true" />
      </div>

      <Alert variant="warning" role="note" message={disclaimer} />

      {isFamilyOff(state) ? (
        <p className="muted" role="status">
          O módulo Família está desligado para este perfil: os planos
          sucessórios estão indisponíveis.
        </p>
      ) : (
        <>
          {error && <Alert variant="error" message={error} onDismiss={() => setError("")} dismissLabel="Fechar erro" />}

          {plans.length ? (
            <TableWrap className="family-table-wrap">
              <table className="list family-table">
                <thead>
                  <tr>
                    <th>Plano</th>
                    <th>Titular</th>
                    <th>Distribuições</th>
                    <th className="num">Seguros</th>
                    {canWrite && <th>Ações</th>}
                  </tr>
                </thead>
                <tbody>
                  {plans.map((plan) => {
                    const planSummary = summaryByPlan.get(String(plan.id));
                    const dists: Item[] = Array.isArray(planSummary?.distributions)
                      ? planSummary.distributions
                      : asArray(plan.distributions);
                    return (
                      <tr key={String(plan.id)}>
                        <td>
                          <span className="cell-primary">{String(plan.name || "Plano sem nome")}</span>
                          {plan.notes && <span className="cell-sub">{String(plan.notes)}</span>}
                        </td>
                        <td>{plan.memberId ? memberName(plan.memberId) : "Família"}</td>
                        <td>
                          {dists.length
                            ? dists
                                .map(
                                  (d) =>
                                    `${String(d.beneficiaryName || memberName(d.beneficiaryMemberId))}: ${pctText(d.percentBps)} de ${String(d.assetName || assetLabel(String(d.assetKind), String(d.assetId)))}`,
                                )
                                .join(" · ")
                            : "—"}
                        </td>
                        <td className="num">{asArray(plan.insurances).length}</td>
                        {canWrite && (
                          <td className="table-actions">
                            <button
                              type="button"
                              className="icon-button"
                              aria-label={`Editar plano sucessório ${String(plan.name || "")}`}
                              onClick={() => openEdit(plan)}
                            >
                              <Pencil size={15} aria-hidden="true" />
                              Editar
                            </button>
                            <button
                              type="button"
                              className="icon-button danger"
                              aria-label={`Excluir plano sucessório ${String(plan.name || "")}`}
                              onClick={() => void removePlan(plan)}
                            >
                              <Trash2 size={15} aria-hidden="true" />
                              Excluir
                            </button>
                          </td>
                        )}
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </TableWrap>
          ) : (
            <EmptyState icon={<ScrollText size={22} aria-hidden="true" />} title="Nenhum plano sucessório cadastrado ainda">
              Cadastre distribuições percentuais e seguros para ver o resumo
              consolidado por beneficiário, ativo e seguro.
            </EmptyState>
          )}

          {summary && asArray(summary.plans).length > 0 && (
            <div className="family-succession-summary">
              <h3 className="family-subtitle">Resumo consolidado</h3>
              {asArray(summary.plans).map((planSummary) => (
                <div key={String(planSummary.planId)} className="family-summary-plan">
                  <h4>{String(planSummary.name || "Plano")}</h4>
                  {asArray(planSummary.byBeneficiary).map((row) => (
                    <p key={String(row.memberId)} className="muted">
                      {String(row.name || memberName(row.memberId))}: patrimônio
                      estimado <Money value={num(row.estimatedValueCents)} />
                      {Number(row.unvaluedDistributions || 0) > 0 &&
                        ` (${formatIntSafe(row.unvaluedDistributions)} sem cotação em reais)`}
                    </p>
                  ))}
                  {asArray(planSummary.byAsset).map((row) => (
                    <p key={`${String(row.assetKind)}:${String(row.assetId)}`} className="muted">
                      {String(row.assetName || row.assetId)}:{" "}
                      {pctText(row.assignedPercentBps)} distribuído
                      {num(row.remainingPercentBps) != null &&
                        `, ${pctText(row.remainingPercentBps)} não distribuído`}
                    </p>
                  ))}
                  {asArray(planSummary.insurances).map((row, index) => (
                    <p key={`${String(row.name)}-${index}`} className="muted">
                      {String(row.name)} — beneficiário{" "}
                      {String(row.beneficiaryName || memberName(row.beneficiaryMemberId))}:{" "}
                      cobertura esperada <Money value={num(row.expectedCoverageCents)} />
                      {num(row.monthlyPremiumCents) != null &&
                        ` (prêmio ${formatMoney(num(row.monthlyPremiumCents))}/mês)`}
                    </p>
                  ))}
                </div>
              ))}
              <p className="muted">
                Totais: estimado em ativos{" "}
                <Money value={num(summary.totals?.estimatedAssetsCents)} /> ·
                cobertura esperada{" "}
                <Money value={num(summary.totals?.totalExpectedCoverageCents)} />
              </p>
            </div>
          )}

          {canWrite && !showForm && (
            <div className="actions family-form-actions">
              <button
                type="button"
                className="button"
                onClick={() => {
                  setError("");
                  setShowForm(true);
                }}
              >
                <Plus size={16} aria-hidden="true" />
                <span>Novo plano sucessório</span>
              </button>
            </div>
          )}

          {canWrite && showForm && (
            <form className="family-subform" onSubmit={submit} noValidate>
              <h3>{editingId ? "Editar plano sucessório" : "Novo plano sucessório"}</h3>
              <div className="form-grid">
                <label className="field" htmlFor="succession-name">
                  <span>Nome do plano sucessório</span>
                  <input id="succession-name" type="text" value={name} onChange={(e) => setName(e.target.value)} placeholder="Ex.: Plano da família" />
                </label>
                <label className="field" htmlFor="succession-member">
                  <span>Titular do plano (opcional)</span>
                  <select id="succession-member" value={memberId} onChange={(e) => setMemberId(e.target.value)}>
                    <option value="">Família (sem titular)</option>
                    {members.map((member) => (
                      <option key={String(member.id)} value={String(member.id)}>
                        {String(member.name || "Integrante sem nome")}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="field" htmlFor="succession-visibility">
                  <span>Visibilidade</span>
                  <select id="succession-visibility" value={visibility} onChange={(e) => setVisibility(e.target.value)}>
                    {VISIBILITY_OPTIONS.map((option) => (
                      <option key={option.value} value={option.value}>{option.label}</option>
                    ))}
                  </select>
                </label>
                <label className="field field--full" htmlFor="succession-notes">
                  <span>Notas do plano (opcional)</span>
                  <textarea id="succession-notes" value={notes} onChange={(e) => setNotes(e.target.value)} rows={3} placeholder="Observações familiares (não substitui documento legal)" />
                </label>
              </div>

              <fieldset className="family-permissions">
                <legend>Distribuição de ativos</legend>
                {distributions.map((row, index) => (
                  <div className="form-grid" key={`dist-${index}`}>
                    <label className="field" htmlFor={`succession-dist-kind-${index}`}>
                      <span>Tipo de ativo da distribuição {index + 1}</span>
                      <select
                        id={`succession-dist-kind-${index}`}
                        value={row.assetKind}
                        onChange={(e) =>
                          setDistributions((prev) =>
                            prev.map((r, i) =>
                              i === index ? { ...r, assetKind: e.target.value, assetId: "" } : r,
                            ),
                          )
                        }
                      >
                        <option value="investment">Investimento</option>
                        <option value="asset">Bem</option>
                        <option value="account">Conta</option>
                      </select>
                    </label>
                    <label className="field" htmlFor={`succession-dist-asset-${index}`}>
                      <span>Ativo da distribuição {index + 1}</span>
                      <select
                        id={`succession-dist-asset-${index}`}
                        value={row.assetId}
                        onChange={(e) =>
                          setDistributions((prev) =>
                            prev.map((r, i) => (i === index ? { ...r, assetId: e.target.value } : r)),
                          )
                        }
                      >
                        <option value="">Selecione um ativo</option>
                        {assetOptions(row.assetKind).map((asset) => (
                          <option key={String(asset.id)} value={String(asset.id)}>
                            {String(asset.name || asset.symbol || asset.id)}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label className="field" htmlFor={`succession-dist-beneficiary-${index}`}>
                      <span>Beneficiário da distribuição {index + 1}</span>
                      <select
                        id={`succession-dist-beneficiary-${index}`}
                        value={row.beneficiaryMemberId}
                        onChange={(e) =>
                          setDistributions((prev) =>
                            prev.map((r, i) =>
                              i === index ? { ...r, beneficiaryMemberId: e.target.value } : r,
                            ),
                          )
                        }
                      >
                        <option value="">Selecione um beneficiário</option>
                        {members.map((member) => (
                          <option key={String(member.id)} value={String(member.id)}>
                            {String(member.name || "Integrante sem nome")}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label className="field" htmlFor={`succession-dist-percent-${index}`}>
                      <span>Percentual da distribuição {index + 1} (%)</span>
                      <NumericInput
                        id={`succession-dist-percent-${index}`}
                        format="percent"
                        value={row.percent}
                        onChange={(value) =>
                          setDistributions((prev) =>
                            prev.map((r, i) => (i === index ? { ...r, percent: value } : r)),
                          )
                        }
                        placeholder="0"
                      />
                    </label>
                  </div>
                ))}
                <button
                  type="button"
                  className="button secondary small"
                  onClick={() => setDistributions((prev) => [...prev, emptyDistribution()])}
                >
                  <Plus size={14} aria-hidden="true" /> Adicionar distribuição
                </button>
                <p className="field-hint">
                  Cada percentual vale até 100% e a soma por ativo também não
                  pode passar de 100% (validado aqui e no backend).
                </p>
              </fieldset>

              <fieldset className="family-permissions">
                <legend>Seguros e previdência</legend>
                {insurances.map((row, index) => (
                  <div className="form-grid" key={`ins-${index}`}>
                    <label className="field" htmlFor={`succession-ins-name-${index}`}>
                      <span>Nome do seguro/previdência {index + 1}</span>
                      <input id={`succession-ins-name-${index}`} type="text" value={row.name} onChange={(e) => setInsurances((prev) => prev.map((r, i) => (i === index ? { ...r, name: e.target.value } : r)))} placeholder="Ex.: seguro de vida" />
                    </label>
                    <label className="field" htmlFor={`succession-ins-kind-${index}`}>
                      <span>Tipo do seguro/previdência {index + 1}</span>
                      <select id={`succession-ins-kind-${index}`} value={row.kind} onChange={(e) => setInsurances((prev) => prev.map((r, i) => (i === index ? { ...r, kind: e.target.value } : r)))}>
                        <option value="life">Seguro de vida</option>
                        <option value="pension">Previdência</option>
                        <option value="other">Outro</option>
                      </select>
                    </label>
                    <label className="field" htmlFor={`succession-ins-provider-${index}`}>
                      <span>Provedor do seguro/previdência {index + 1} (opcional)</span>
                      <input id={`succession-ins-provider-${index}`} type="text" value={row.provider} onChange={(e) => setInsurances((prev) => prev.map((r, i) => (i === index ? { ...r, provider: e.target.value } : r)))} />
                    </label>
                    <label className="field" htmlFor={`succession-ins-beneficiary-${index}`}>
                      <span>Beneficiário do seguro/previdência {index + 1}</span>
                      <select id={`succession-ins-beneficiary-${index}`} value={row.beneficiaryMemberId} onChange={(e) => setInsurances((prev) => prev.map((r, i) => (i === index ? { ...r, beneficiaryMemberId: e.target.value } : r)))}>
                        <option value="">Selecione um beneficiário</option>
                        {members.map((member) => (
                          <option key={String(member.id)} value={String(member.id)}>{String(member.name || "Integrante sem nome")}</option>
                        ))}
                      </select>
                    </label>
                    <label className="field" htmlFor={`succession-ins-percent-${index}`}>
                      <span>Percentual do beneficiário {index + 1} (%), opcional</span>
                      <NumericInput id={`succession-ins-percent-${index}`} format="percent" value={row.percent} onChange={(value) => setInsurances((prev) => prev.map((r, i) => (i === index ? { ...r, percent: value } : r)))} placeholder="100" />
                    </label>
                    <label className="field" htmlFor={`succession-ins-coverage-${index}`}>
                      <span>Cobertura do seguro/previdência {index + 1} (R$, opcional)</span>
                      <NumericInput id={`succession-ins-coverage-${index}`} format="money" currency="BRL" value={row.coverage} onChange={(value) => setInsurances((prev) => prev.map((r, i) => (i === index ? { ...r, coverage: value } : r)))} placeholder="0,00" />
                    </label>
                    <label className="field" htmlFor={`succession-ins-premium-${index}`}>
                      <span>Prêmio mensal {index + 1} (R$, opcional)</span>
                      <NumericInput id={`succession-ins-premium-${index}`} format="money" currency="BRL" value={row.premium} onChange={(value) => setInsurances((prev) => prev.map((r, i) => (i === index ? { ...r, premium: value } : r)))} placeholder="0,00" />
                    </label>
                  </div>
                ))}
                <button
                  type="button"
                  className="button secondary small"
                  onClick={() => setInsurances((prev) => [...prev, emptyInsurance()])}
                >
                  <Plus size={14} aria-hidden="true" /> Adicionar seguro/previdência
                </button>
              </fieldset>

              <div className="actions family-form-actions">
                <button type="button" className="button secondary" onClick={resetForm} disabled={saving}>
                  <X size={16} aria-hidden="true" /> <span>Cancelar</span>
                </button>
                <button type="submit" className="button" disabled={saving}>
                  {saving ? "Salvando..." : editingId ? "Salvar plano sucessório" : "Criar plano sucessório"}
                </button>
              </div>
            </form>
          )}
        </>
      )}
      {confirmDialog}
    </section>
  );
}

function formatIntSafe(value: any): string {
  const n = num(value);
  return n == null ? "—" : new Intl.NumberFormat("pt-BR").format(n);
}

/* ------------------------------------------------------------------ */
/* 7.3 Educação e filhos                                              */
/* ------------------------------------------------------------------ */

export function EducationPlansSection({ state, execute }: FamilyPlanningProps) {
  const snackbar = useSnackbar();
  const { confirm, confirmDialog } = useConfirm();
  const plans = asArray(state.educationPlans);
  const summary: Item | null = state.educationSummary || null;
  const members = asArray(state.members);
  const goals = asArray(state.goals);
  const canWrite = !isReadOnly(state) && !isFamilyOff(state);
  const asOf = String(state.asOf || "").slice(0, 10);

  const memberName = (id: any) => {
    const found = members.find((m) => String(m.id) === String(id || ""));
    return found ? String(found.name || "Integrante") : "Integrante";
  };
  const goalName = (id: any) => {
    const found = goals.find((g) => String(g.id) === String(id || ""));
    return found ? String(found.name || "Objetivo") : String(id || "—");
  };

  const [editingId, setEditingId] = useState("");
  const [memberId, setMemberId] = useState("");
  const effectiveMemberId = memberId || String(members[0]?.id || "");
  const [institution, setInstitution] = useState("");
  const [startDate, setStartDate] = useState("");
  const [endDate, setEndDate] = useState("");
  const [monthlyCost, setMonthlyCost] = useState("");
  const [adjustmentPct, setAdjustmentPct] = useState("0");
  const [returnPct, setReturnPct] = useState("");
  const [goalId, setGoalId] = useState("");
  const [visibility, setVisibility] = useState("joint");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const [showForm, setShowForm] = useState(false);

  function resetForm() {
    setEditingId("");
    setMemberId("");
    setInstitution("");
    setStartDate("");
    setEndDate("");
    setMonthlyCost("");
    setAdjustmentPct("0");
    setReturnPct("");
    setGoalId("");
    setVisibility("joint");
    setError("");
    setShowForm(false);
  }

  function openEdit(plan: Item) {
    setEditingId(String(plan.id));
    setMemberId(String(plan.memberId || ""));
    setInstitution(String(plan.institution || ""));
    setStartDate(String(plan.startDate || ""));
    setEndDate(String(plan.endDate || ""));
    setMonthlyCost(plan.monthlyCostCents != null ? moneyInput(plan.monthlyCostCents) : "");
    setAdjustmentPct(percentInput(plan.annualAdjustmentBps ?? 0));
    setReturnPct(plan.expectedAnnualReturnBps != null ? percentInput(plan.expectedAnnualReturnBps) : "");
    setGoalId(String(plan.goalId || ""));
    setVisibility(String(plan.visibility || "joint"));
    setError("");
    setShowForm(true);
  }

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    setError("");
    if (!effectiveMemberId) {
      setError("Filho/integrante: selecione um integrante.");
      return;
    }
    if (!/^\d{4}-\d{2}-\d{2}$/.test(startDate) || !/^\d{4}-\d{2}-\d{2}$/.test(endDate)) {
      setError("Período: informe início e fim válidos.");
      return;
    }
    if (endDate < startDate) {
      setError("Período: o fim não pode ser anterior ao início.");
      return;
    }
    let item: Item;
    try {
      item = {
        memberId: effectiveMemberId,
        startDate,
        endDate,
        monthlyCostCents: parseMoney(monthlyCost, "Custo mensal (R$)", 1),
        annualAdjustmentBps: parsePercentBps(
          adjustmentPct || "0",
          "Reajuste anual (% ao ano)",
          -9999,
          100000,
        ),
        expectedAnnualReturnBps:
          returnPct.trim() === ""
            ? 0
            : parsePercentBps(
                returnPct,
                "Retorno real anual esperado (% ao ano, opcional)",
                -9999,
                100000,
              ),
        visibility,
      };
      if (institution.trim()) item.institution = institution.trim();
      if (goalId) item.goalId = goalId;
      if (editingId) item.id = editingId;
    } catch (caught) {
      setError(errMessage(caught));
      return;
    }

    setSaving(true);
    const token = snackbar.getSessionToken();
    const saveKey = editingId
      ? "family.education.update"
      : "family.education.create";
    try {
      await execute({ type: "put", collection: "educationPlans", item });
      resetForm();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success(
          editingId ? "Plano de educação atualizado." : "Plano de educação criado.",
          { key: saveKey },
        );
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errMessage(caught), { key: saveKey });
      }
    } finally {
      setSaving(false);
    }
  }

  async function removePlan(plan: Item) {
    setError("");
    const accepted = await confirm({
      title: "Excluir plano de educação",
      message: `Excluir o plano de educação de ${memberName(plan.memberId)}${plan.institution ? ` (${String(plan.institution)})` : ""}?`,
      confirmLabel: "Confirmar exclusão",
      cancelLabel: "Cancelar",
      tone: "danger",
    });
    if (!accepted) return;
    const token = snackbar.getSessionToken();
    try {
      await execute({ type: "delete", collection: "educationPlans", id: plan.id });
      if (editingId === String(plan.id)) resetForm();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Plano de educação excluído.", {
          key: "family.education.delete",
        });
      }
    } catch (caught) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(errMessage(caught), { key: "family.education.delete" });
      }
    }
  }

  const projectionOf = (plan: Item): Item | null => {
    if (plan.projection && typeof plan.projection === "object") return plan.projection;
    const row = asArray(summary?.plans).find((r) => String(r.planId) === String(plan.id));
    return row || null;
  };

  return (
    <section className="card family-section" aria-labelledby="family-educacao-title">
      <div className="panel-head">
        <div>
          <h2 id="family-educacao-title">Educação e filhos</h2>
          <p className="subtitle">
            Custo total em reais de hoje, aporte mensal necessário e impacto
            no objetivo vinculado — projeção somente leitura sobre o
            snapshot, sem alterar dados reais.
          </p>
        </div>
        <GraduationCap size={20} className="family-section-icon" aria-hidden="true" />
      </div>

      {isFamilyOff(state) ? (
        <p className="muted" role="status">
          O módulo Família está desligado para este perfil: os planos de
          educação estão indisponíveis.
        </p>
      ) : (
        <>
          {error && <Alert variant="error" message={error} onDismiss={() => setError("")} dismissLabel="Fechar erro" />}

          {plans.length ? (
            <TableWrap className="family-table-wrap">
              <table className="list family-table">
                <thead>
                  <tr>
                    <th>Filho/integrante</th>
                    <th>Período</th>
                    <th className="num">Custo mensal hoje</th>
                    <th className="num">Custo total (reais de hoje)</th>
                    <th className="num">Aporte necessário/mês</th>
                    <th>Objetivo</th>
                    {canWrite && <th>Ações</th>}
                  </tr>
                </thead>
                <tbody>
                  {plans.map((plan) => {
                    const projection = projectionOf(plan);
                    const impact =
                      projection?.goalImpact && typeof projection.goalImpact === "object"
                        ? (projection.goalImpact as Item)
                        : null;
                    return (
                      <tr key={String(plan.id)}>
                        <td>
                          <span className="cell-primary">{memberName(plan.memberId)}</span>
                          {plan.institution && <span className="cell-sub">{String(plan.institution)}</span>}
                        </td>
                        <td>
                          {formatDate(String(plan.startDate || ""))} —{" "}
                          {formatDate(String(plan.endDate || ""))}
                          {num(projection?.months) != null &&
                            ` (${formatIntSafe(projection?.months)} meses)`}
                        </td>
                        <td className="num">
                          <Money value={num(projection?.firstMonthlyCostCents) ?? num(plan.monthlyCostCents)} />
                        </td>
                        <td className="num">
                          <Money value={num(projection?.totalTodayCents)} />
                        </td>
                        <td className="num">
                          <Money value={num(projection?.requiredMonthlyCents)} />
                        </td>
                        <td>
                          {plan.goalId ? (
                            <>
                              {goalName(plan.goalId)}
                              {impact?.gapMonthlyCents != null && (
                                <span className="cell-sub">
                                  faltam {formatMoney(num(impact.gapMonthlyCents))}/mês
                                </span>
                              )}
                            </>
                          ) : (
                            "—"
                          )}
                        </td>
                        {canWrite && (
                          <td className="table-actions">
                            <button
                              type="button"
                              className="icon-button"
                              aria-label={`Editar plano de educação de ${memberName(plan.memberId)}`}
                              onClick={() => openEdit(plan)}
                            >
                              <Pencil size={15} aria-hidden="true" />
                              Editar
                            </button>
                            <button
                              type="button"
                              className="icon-button danger"
                              aria-label={`Excluir plano de educação de ${memberName(plan.memberId)}`}
                              onClick={() => void removePlan(plan)}
                            >
                              <Trash2 size={15} aria-hidden="true" />
                              Excluir
                            </button>
                          </td>
                        )}
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </TableWrap>
          ) : (
            <EmptyState icon={<GraduationCap size={22} aria-hidden="true" />} title="Nenhum plano de educação cadastrado ainda">
              Cadastre o plano de um filho para projetar o custo total e o
              aporte mensal necessário.
            </EmptyState>
          )}

          {summary && (
            <div className="family-education-summary">
              <p className="muted">
                Totais dos planos visíveis: custo total{" "}
                <Money value={num(summary.totals?.totalTodayCents)} /> · aporte
                necessário somado <Money value={num(summary.totals?.requiredMonthlyCents)} />
                /mês.
              </p>
              {[...asArray(summary.assumptions), ...asArray(summary.limitations)].map(
                (text: any, index: number) => (
                  <p key={index} className="muted">{String(text)}</p>
                ),
              )}
            </div>
          )}

          {canWrite && !showForm && (
            <div className="actions family-form-actions">
              <button
                type="button"
                className="button"
                onClick={() => {
                  setError("");
                  setShowForm(true);
                }}
              >
                <Plus size={16} aria-hidden="true" />
                <span>Novo plano de educação</span>
              </button>
            </div>
          )}

          {canWrite && showForm && (
            <form className="family-subform" onSubmit={submit} noValidate>
              <h3>{editingId ? "Editar plano de educação" : "Novo plano de educação"}</h3>
              <div className="form-grid">
                <label className="field" htmlFor="education-member">
                  <span>Filho/integrante</span>
                  <select id="education-member" value={effectiveMemberId} onChange={(e) => setMemberId(e.target.value)}>
                    {!members.length && <option value="">Sem integrantes</option>}
                    {members.map((member) => (
                      <option key={String(member.id)} value={String(member.id)}>
                        {String(member.name || "Integrante sem nome")}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="field" htmlFor="education-institution">
                  <span>Instituição (opcional)</span>
                  <input id="education-institution" type="text" value={institution} onChange={(e) => setInstitution(e.target.value)} placeholder="Ex.: Escola Exemplo" />
                </label>
                <label className="field" htmlFor="education-start">
                  <span>Início do plano de educação</span>
                  <input id="education-start" type="date" value={startDate} onChange={(e) => setStartDate(e.target.value)} />
                </label>
                <label className="field" htmlFor="education-end">
                  <span>Fim do plano de educação</span>
                  <input id="education-end" type="date" value={endDate} onChange={(e) => setEndDate(e.target.value)} />
                </label>
                <label className="field" htmlFor="education-cost">
                  <span>Custo mensal (R$, em reais de hoje)</span>
                  <NumericInput id="education-cost" format="money" currency="BRL" value={monthlyCost} onChange={setMonthlyCost} placeholder="0,00" />
                </label>
                <label className="field" htmlFor="education-adjustment">
                  <span>Reajuste anual (% ao ano)</span>
                  <NumericInput id="education-adjustment" format="percent" value={adjustmentPct} onChange={setAdjustmentPct} placeholder="0" />
                </label>
                <label className="field" htmlFor="education-return">
                  <span>Retorno real anual esperado (% ao ano, opcional)</span>
                  <NumericInput id="education-return" format="percent" value={returnPct} onChange={setReturnPct} placeholder="0 = sem retorno" />
                </label>
                <label className="field" htmlFor="education-goal">
                  <span>Objetivo vinculado (opcional)</span>
                  <select id="education-goal" value={goalId} onChange={(e) => setGoalId(e.target.value)}>
                    <option value="">Nenhum objetivo</option>
                    {goals.map((goal) => (
                      <option key={String(goal.id)} value={String(goal.id)}>
                        {String(goal.name || "Objetivo sem nome")}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="field" htmlFor="education-visibility">
                  <span>Visibilidade</span>
                  <select id="education-visibility" value={visibility} onChange={(e) => setVisibility(e.target.value)}>
                    {VISIBILITY_OPTIONS.map((option) => (
                      <option key={option.value} value={option.value}>{option.label}</option>
                    ))}
                  </select>
                </label>
              </div>
              <p className="field-hint">
                Premissa da projeção: custo de hoje reajustado a cada ano; o
                aporte necessário usa retorno real de 0% quando o campo fica
                em branco{asOf ? ` (data-base ${formatDate(asOf)})` : ""}.
              </p>
              <div className="actions family-form-actions">
                <button type="button" className="button secondary" onClick={resetForm} disabled={saving}>
                  <X size={16} aria-hidden="true" /> <span>Cancelar</span>
                </button>
                <button type="submit" className="button" disabled={saving}>
                  {saving ? "Salvando..." : editingId ? "Salvar plano de educação" : "Criar plano de educação"}
                </button>
              </div>
            </form>
          )}
        </>
      )}
      {confirmDialog}
    </section>
  );
}
