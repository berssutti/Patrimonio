import { useState, type FormEvent } from "react";
import { Briefcase, Pencil, Plus, Trash2, X } from "lucide-react";
import { Alert, useSnackbar } from "../../components/Snackbar";
import { Badge, EmptyState, Money, TableWrap, useConfirm } from "../../ui";
import {
  ErrorAlert,
  Field,
  VISIBILITY_OPTIONS,
  errMessage,
  parseInteger,
  parseMoney,
  parsePercentBps,
  type Item,
} from "./simulatorShared";

/**
 * Gerenciamento de vínculos empregatícios (`employmentProfiles`, Fase 5.2)
 * na tela de Simulações: criar/editar/excluir com titular e visibilidade.
 * Os registos vivem no módulo `family` no backend — perfil sem o módulo não
 * os vê aqui (e os simuladores caem para a renda derivada dos lançamentos).
 * Valores monetários em centavos; horas semanais com uma casa decimal;
 * contrapartida em % do salário e/ou valor mensal absoluto (prevalece).
 */

export type EmploymentProfilesManagerProps = {
  state: Item;
  execute: (action: any) => Promise<any>;
};

type EmploymentDraft = {
  memberId: string;
  employer: string;
  role: string;
  monthlySalary: string;
  weeklyHours: string;
  benefitsMonthly: string;
  pensionMatchPct: string;
  pensionMatchMonthly: string;
  expectedRaisePct: string;
  promotionEnabled: boolean;
  promotionRaisePct: string;
  promotionYear: string;
  visibility: string;
};

const emptyDraft: EmploymentDraft = {
  memberId: "",
  employer: "",
  role: "",
  monthlySalary: "",
  weeklyHours: "40",
  benefitsMonthly: "0",
  pensionMatchPct: "0",
  pensionMatchMonthly: "",
  expectedRaisePct: "0",
  promotionEnabled: false,
  promotionRaisePct: "",
  promotionYear: "",
  visibility: "joint",
};

function hoursToX10(value: string, label: string): number {
  const trimmed = value.trim().replace(",", ".");
  if (!/^\d+(\.\d)?$/.test(trimmed)) {
    throw new Error(`${label}: informe as horas semanais com uma casa decimal.`);
  }
  const x10 = Math.round(Number(trimmed) * 10);
  if (x10 < 1 || x10 > 1680) {
    throw new Error(`${label}: informe entre 0,1 e 168 horas semanais.`);
  }
  return x10;
}

function draftFromProfile(profile: Item, fallbackMemberId: string): EmploymentDraft {
  const hasPromotion =
    profile.promotionRaiseBps != null && profile.promotionYear != null;
  return {
    memberId: String(profile.memberId || fallbackMemberId || ""),
    employer: String(profile.employer || ""),
    role: String(profile.role || ""),
    monthlySalary: (Number(profile.monthlySalary || 0) / 100).toFixed(2),
    weeklyHours: String(Number(profile.weeklyHoursX10 || 400) / 10),
    benefitsMonthly: (Number(profile.benefitsMonthly || 0) / 100).toFixed(2),
    pensionMatchPct: (Number(profile.pensionMatchBps || 0) / 100).toFixed(2),
    pensionMatchMonthly:
      profile.pensionMatchMonthly != null
        ? (Number(profile.pensionMatchMonthly) / 100).toFixed(2)
        : "",
    expectedRaisePct: (Number(profile.expectedAnnualRaiseBps || 0) / 100).toFixed(2),
    promotionEnabled: hasPromotion,
    promotionRaisePct: hasPromotion
      ? (Number(profile.promotionRaiseBps) / 100).toFixed(2)
      : "",
    promotionYear: hasPromotion ? String(profile.promotionYear) : "",
    visibility: String(profile.visibility || "joint"),
  };
}

export default function EmploymentProfilesManager({
  state,
  execute,
}: EmploymentProfilesManagerProps) {
  const { confirm, confirmDialog } = useConfirm();
  const members: Item[] = Array.isArray(state.members) ? state.members : [];
  const profiles: Item[] = Array.isArray(state.employmentProfiles)
    ? state.employmentProfiles
    : [];
  const readOnly = Boolean(state.privacy?.readOnly);
  const familyOff = state.privacy?.modules?.family === false;
  const memberName = (id: unknown) =>
    members.find((m) => String(m.id) === String(id || ""))?.name ||
    "Integrante";

  const [draft, setDraft] = useState<EmploymentDraft>(() => ({
    ...emptyDraft,
    memberId: String(state.privacy?.memberId || members[0]?.id || ""),
  }));
  const [editingId, setEditingId] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const snackbar = useSnackbar();

  const set = (key: keyof EmploymentDraft) => (value: string | boolean) =>
    setDraft((current) => ({ ...current, [key]: value }));

  function reset() {
    setDraft({
      ...emptyDraft,
      memberId: String(state.privacy?.memberId || members[0]?.id || ""),
    });
    setEditingId("");
    setError("");
  }

  function startEdit(profile: Item) {
    setEditingId(String(profile.id));
    setDraft(draftFromProfile(profile, String(members[0]?.id || "")));
    setError("");
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    setError("");
    let item: Item;
    try {
      if (!draft.memberId) {
        throw new Error("Titular: selecione um integrante.");
      }
      const employer = draft.employer.trim().replace(/\s+/g, " ");
      if (!employer) throw new Error("Empregador: informe o nome do empregador.");
      if (employer.length > 120) {
        throw new Error("Empregador: use no máximo 120 caracteres.");
      }
      const role = draft.role.trim().replace(/\s+/g, " ");
      if (role.length > 80) {
        throw new Error("Cargo: use no máximo 80 caracteres.");
      }
      item = {
        memberId: draft.memberId,
        employer,
        ...(role ? { role } : {}),
        monthlySalary: parseMoney(draft.monthlySalary, "Salário mensal (R$)"),
        weeklyHoursX10: hoursToX10(draft.weeklyHours, "Horas semanais"),
        benefitsMonthly: parseMoney(
          draft.benefitsMonthly,
          "Benefícios mensais (R$)",
        ),
        pensionMatchBps: parsePercentBps(
          draft.pensionMatchPct,
          "Contrapartida de previdência (% do salário)",
          0,
          10000,
        ),
        expectedAnnualRaiseBps: parsePercentBps(
          draft.expectedRaisePct,
          "Reajuste anual esperado (% ao ano)",
          -9999,
          100000,
        ),
        visibility: draft.visibility,
      };
      if (draft.pensionMatchMonthly.trim() !== "") {
        item.pensionMatchMonthly = parseMoney(
          draft.pensionMatchMonthly,
          "Contrapartida mensal absoluta (R$)",
        );
      }
      if (draft.promotionEnabled) {
        item.promotionRaiseBps = parsePercentBps(
          draft.promotionRaisePct,
          "Promoção pontual (% a partir do ano)",
          -9999,
          100000,
        );
        item.promotionYear = parseInteger(
          draft.promotionYear,
          "Ano da promoção",
          1,
          40,
        );
      }
      if (editingId) item.id = editingId;
    } catch (caught) {
      setError(errMessage(caught));
      return;
    }
    const wasEditing = Boolean(editingId);
    const token = snackbar.getSessionToken();
    setBusy(true);
    try {
      await execute({
        type: "put",
        collection: "employmentProfiles",
        item,
      });
      reset();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success(
          wasEditing
            ? "Vínculo empregatício atualizado."
            : "Vínculo empregatício salvo.",
          { key: "employment-profile.save" },
        );
      }
    } catch {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error("Não foi possível salvar o vínculo empregatício.", {
          key: "employment-profile.save",
        });
      }
    } finally {
      setBusy(false);
    }
  }

  async function remove(profile: Item) {
    setError("");
    const token = snackbar.getSessionToken();
    const accepted = await confirm({
      title: "Excluir vínculo empregatício",
      message: `Excluir o vínculo de ${String(profile.employer || "empregador sem nome")} com ${memberName(profile.memberId)}?`,
      confirmLabel: "Confirmar exclusão",
      cancelLabel: "Cancelar",
      tone: "danger",
    });
    if (!accepted || !snackbar.isSessionCurrent(token)) return;
    try {
      await execute({
        type: "delete",
        collection: "employmentProfiles",
        id: profile.id,
      });
      if (editingId === String(profile.id)) reset();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Vínculo empregatício excluído.", {
          key: "employment-profile.delete",
        });
      }
    } catch {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error("Não foi possível excluir o vínculo empregatício.", {
          key: "employment-profile.delete",
        });
      }
    }
  }

  if (familyOff) {
    return (
      <section className="card section-space" aria-label="Vínculos empregatícios">
        <div className="panel-head">
          <div>
            <h3>Vínculos empregatícios</h3>
            <p className="subtitle">
              Estes vínculos vivem no módulo Família e não estão visíveis para
              o perfil ativo.
            </p>
          </div>
        </div>
        <Alert
          variant="warning"
          role="status"
          message="O módulo Família está desligado para este perfil: os vínculos não aparecem e os simuladores usam a renda derivada dos lançamentos visíveis como alternativa."
        />
      </section>
    );
  }

  return (
    <section className="card section-space" aria-label="Vínculos empregatícios">
      {confirmDialog}
      <div className="panel-head">
        <div>
          <h3>Vínculos empregatícios</h3>
          <p className="subtitle">
            Salário, horas, benefícios e contrapartida de cada integrante —
            usados como sugestão pela comparação de carreira e pelo fluxo de
            caixa. Sem vínculo, vale a renda derivada dos lançamentos.
          </p>
        </div>
        <Briefcase size={20} aria-hidden="true" />
      </div>
      {error && <ErrorAlert message={error} />}
      {!readOnly && (
        <form onSubmit={submit} noValidate>
          <fieldset className="planning-fieldset" disabled={busy}>
            <fieldset className="planning-group">
              <legend>{editingId ? "Editar vínculo" : "Novo vínculo"}</legend>
              <div className="planning-fields">
                <div className="planning-field">
                  <label className="field" htmlFor="employment-member">
                    <span>Titular</span>
                    <select
                      id="employment-member"
                      required
                      value={draft.memberId}
                      onChange={(e) => set("memberId")(e.target.value)}
                    >
                      {!members.length && (
                        <option value="">Sem integrantes cadastrados</option>
                      )}
                      {members.map((member) => (
                        <option key={String(member.id)} value={String(member.id)}>
                          {String(member.name || "Integrante sem nome")}
                        </option>
                      ))}
                    </select>
                  </label>
                </div>
                <Field
                  id="employment-employer"
                  label="Empregador"
                  type="text"
                  value={draft.employer}
                  onChange={set("employer")}
                />
                <Field
                  id="employment-role"
                  label="Cargo (opcional)"
                  type="text"
                  required={false}
                  value={draft.role}
                  onChange={set("role")}
                />
                <div className="planning-field">
                  <label className="field" htmlFor="employment-visibility">
                    <span>Visibilidade</span>
                    <select
                      id="employment-visibility"
                      value={draft.visibility}
                      onChange={(e) => set("visibility")(e.target.value)}
                    >
                      {VISIBILITY_OPTIONS.map((option) => (
                        <option key={option.value} value={option.value}>
                          {option.label}
                        </option>
                      ))}
                    </select>
                  </label>
                </div>
                <Field
                  id="employment-salary"
                  label="Salário mensal bruto (R$)"
                  min="0"
                  value={draft.monthlySalary}
                  onChange={set("monthlySalary")}
                />
                <Field
                  id="employment-hours"
                  label="Horas semanais"
                  hint="Ex.: 40 ou 40,5 (uma casa decimal)."
                  min="0"
                  max="168"
                  step="0.1"
                  value={draft.weeklyHours}
                  onChange={set("weeklyHours")}
                />
                <Field
                  id="employment-benefits"
                  label="Benefícios mensais (R$)"
                  min="0"
                  value={draft.benefitsMonthly}
                  onChange={set("benefitsMonthly")}
                />
                <Field
                  id="employment-pension-pct"
                  label="Contrapartida de previdência (% do salário)"
                  min="0"
                  max="100"
                  value={draft.pensionMatchPct}
                  onChange={set("pensionMatchPct")}
                />
                <Field
                  id="employment-pension-monthly"
                  label="Contrapartida mensal absoluta (R$, opcional)"
                  hint="Quando informado, prevalece sobre o percentual nos simuladores."
                  min="0"
                  required={false}
                  value={draft.pensionMatchMonthly}
                  onChange={set("pensionMatchMonthly")}
                />
                <Field
                  id="employment-raise"
                  label="Reajuste anual esperado (% ao ano)"
                  value={draft.expectedRaisePct}
                  onChange={set("expectedRaisePct")}
                />
              </div>
              <label className="checkbox-field simulator-toggle" htmlFor="employment-promotion">
                <input
                  id="employment-promotion"
                  type="checkbox"
                  checked={draft.promotionEnabled}
                  onChange={(e) => set("promotionEnabled")(e.target.checked)}
                />
                <span>Promoção pontual (percentual extra a partir de um ano)</span>
              </label>
              {draft.promotionEnabled && (
                <div className="planning-fields">
                  <Field
                    id="employment-promotion-pct"
                    label="Promoção pontual (% a partir do ano)"
                    value={draft.promotionRaisePct}
                    onChange={set("promotionRaisePct")}
                  />
                  <Field
                    id="employment-promotion-year"
                    label="Ano da promoção"
                    min="1"
                    max="40"
                    step="1"
                    value={draft.promotionYear}
                    onChange={set("promotionYear")}
                  />
                </div>
              )}
            </fieldset>
            <div className="actions simulator-save-actions">
              <button type="submit" className="button" disabled={busy}>
                {editingId ? (
                  <Pencil size={16} aria-hidden="true" />
                ) : (
                  <Plus size={16} aria-hidden="true" />
                )}
                <span>
                  {busy
                    ? "Salvando..."
                    : editingId
                      ? "Salvar alterações"
                      : "Adicionar vínculo"}
                </span>
              </button>
              {editingId && (
                <button
                  type="button"
                  className="button secondary"
                  onClick={reset}
                  disabled={busy}
                >
                  <X size={16} aria-hidden="true" />
                  <span>Cancelar edição</span>
                </button>
              )}
            </div>
          </fieldset>
        </form>
      )}

      {profiles.length ? (
        <TableWrap className="planning-table-wrap">
          <table className="list planning-table">
            <thead>
              <tr>
                <th>Titular</th>
                <th>Empregador</th>
                <th className="num">Salário mensal</th>
                <th className="num">Horas/semana</th>
                <th>Visibilidade</th>
                {!readOnly && <th>Ações</th>}
              </tr>
            </thead>
            <tbody>
              {profiles.map((profile) => (
                <tr key={String(profile.id)}>
                  <td>{memberName(profile.memberId)}</td>
                  <td>
                    <span className="cell-primary">
                      {String(profile.employer || "Empregador sem nome")}
                    </span>
                    {profile.role && (
                      <span className="cell-sub">{String(profile.role)}</span>
                    )}
                  </td>
                  <td className="num">
                    <Money value={Number(profile.monthlySalary || 0)} />
                  </td>
                  <td className="num">
                    {Number(profile.weeklyHoursX10 || 0) / 10}
                  </td>
                  <td>
                    <Badge tone="info">
                      {VISIBILITY_OPTIONS.find(
                        (o) => o.value === String(profile.visibility || "joint"),
                      )?.label || String(profile.visibility || "joint")}
                    </Badge>
                  </td>
                  {!readOnly && (
                    <td className="table-actions">
                      <button
                        type="button"
                        className="icon-button"
                        aria-label={`Editar vínculo ${String(profile.employer || "")}`}
                        onClick={() => startEdit(profile)}
                      >
                        <Pencil size={15} aria-hidden="true" />
                        Editar
                      </button>
                      <button
                        type="button"
                        className="icon-button danger"
                        aria-label={`Excluir vínculo ${String(profile.employer || "")}`}
                        onClick={() => void remove(profile)}
                      >
                        <Trash2 size={15} aria-hidden="true" />
                        Excluir
                      </button>
                    </td>
                  )}
                </tr>
              ))}
            </tbody>
          </table>
        </TableWrap>
      ) : (
        <EmptyState
          icon={<Briefcase size={22} aria-hidden="true" />}
          title="Nenhum vínculo empregatício visível"
        >
          Cadastre salário e benefícios de um integrante — ou deixe os
          simuladores usarem a renda derivada dos lançamentos visíveis.
        </EmptyState>
      )}
    </section>
  );
}
