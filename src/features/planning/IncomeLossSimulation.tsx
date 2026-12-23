import "./planning.css";
import "./extended-simulators.css";
import { useId, useState, type FormEvent } from "react";
import { Play, TrendingDown } from "lucide-react";
import { Badge, Money, TableWrap } from "../../ui";
import { Alert } from "../../components/Snackbar";
import {
  AssumptionsBlock,
  ErrorAlert,
  Field,
  MetaItem,
  MetricCard,
  errMessage,
  formatInt,
  moneyInput,
  parseInteger,
  parseMoney,
  parsePercentBps,
  pickNumber,
  unwrapResult,
  type Item,
} from "./simulatorShared";

/**
 * Simulação de perda de renda de um integrante (Fase 7A, item 7.4):
 * componente reutilizável usado em **Família** e na aba própria de
 * **Simulações**. Chama apenas a ação somente leitura
 * `simulate_income_loss` (módulo `simulations` no backend) sobre o snapshot
 * redigido — simular não grava documento nem auditoria.
 */
export type IncomeLossSimulationProps = {
  state: Item;
  simulate: (action: any) => Promise<any>;
  idPrefix?: string;
};

const looksLikeIncomeLoss = (o: Item) => "reserve" in o && "loss" in o && "goals" in o;

function sourceLabel(source: unknown): string {
  switch (String(source || "")) {
    case "employment_profile":
      return "vínculo empregatício";
    case "transactions_90d":
      return "lançamentos dos últimos 90 dias";
    case "derived_history":
      return "média dos últimos 3 meses fechados";
    case "sum_member_incomes":
      return "soma das rendas dos integrantes";
    case "emergency_goal":
      return "objetivo de reserva de emergência";
    case "liquid_funds":
      return "caixa + liquidez imediata";
    case "parameter":
      return "valor informado";
    case "none":
      return "sem base (zero)";
    default:
      return String(source || "—");
  }
}

export default function IncomeLossSimulation({
  state,
  simulate,
  idPrefix,
}: IncomeLossSimulationProps) {
  const autoId = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const prefix = idPrefix || `income-loss-${autoId}`;
  const members: Item[] = Array.isArray(state?.members) ? state.members : [];
  const profiles: Item[] =
    state?.privacy?.modules?.family === false || !Array.isArray(state?.employmentProfiles)
      ? []
      : state.employmentProfiles;
  const simulationsOff = state?.privacy?.modules?.simulations === false;

  const [memberId, setMemberId] = useState(() =>
    String(state?.privacy?.memberId || members[0]?.id || ""),
  );
  const effectiveMemberId = memberId || String(members[0]?.id || "");
  const [monthlyIncome, setMonthlyIncome] = useState("");
  const [durationMonths, setDurationMonths] = useState("6");
  const [startMonth, setStartMonth] = useState("1");
  const [replacementPct, setReplacementPct] = useState("0");
  const [expenseReductionPct, setExpenseReductionPct] = useState("0");
  const [monthlyExpense, setMonthlyExpense] = useState("");
  const [reserve, setReserve] = useState("");
  const [result, setResult] = useState<Item | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const selectedProfile = profiles.find(
    (p) => String(p.memberId) === effectiveMemberId,
  );

  async function submit(event: FormEvent) {
    event.preventDefault();
    setError("");
    if (!effectiveMemberId) {
      setError("Integrante: selecione um integrante para simular a perda de renda.");
      return;
    }
    let parameters: Item;
    try {
      parameters = {
        memberId: effectiveMemberId,
        durationMonths: parseInteger(durationMonths, "Duração da perda (meses)", 1, 600),
        startMonth: parseInteger(startMonth, "Mês de início da perda", 1, 600),
        replacementBps: parsePercentBps(
          replacementPct || "0",
          "Reposição durante a perda (% da renda)",
          0,
          10000,
        ),
        expenseReductionBps: parsePercentBps(
          expenseReductionPct || "0",
          "Redução de despesas durante a perda (%)",
          0,
          10000,
        ),
      };
      if (monthlyIncome.trim() !== "") {
        parameters.monthlyIncome = parseMoney(
          monthlyIncome,
          "Renda mensal do integrante (R$, opcional)",
        );
      }
      if (monthlyExpense.trim() !== "") {
        parameters.monthlyExpense = parseMoney(
          monthlyExpense,
          "Despesa mensal da casa (R$, opcional)",
        );
      }
      if (reserve.trim() !== "") {
        parameters.emergencyReserveCents = parseMoney(
          reserve,
          "Reserva de emergência (R$, opcional)",
        );
      }
    } catch (caught) {
      setError(errMessage(caught));
      return;
    }
    setBusy(true);
    try {
      const raw = await simulate({ type: "simulate_income_loss", parameters });
      const extracted = unwrapResult(raw, "incomeLossSimulation", looksLikeIncomeLoss);
      if (!extracted) {
        throw new Error(
          "Resposta inesperada do backend: nenhum resultado de perda de renda foi retornado.",
        );
      }
      setResult(extracted);
    } catch (caught) {
      setResult(null);
      setError(errMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  const loss = result?.loss as Item | undefined;
  const reserveResult = result?.reserve as Item | undefined;
  const basis = result?.basis as Item | undefined;
  const goals: Item[] = Array.isArray(result?.goals) ? result.goals : [];
  const coveredMonths =
    reserveResult && reserveResult.coveredMonths != null
      ? Number(reserveResult.coveredMonths)
      : null;

  return (
    <div className="income-loss-simulation">
      {simulationsOff ? (
        <Alert
          variant="warning"
          role="status"
          message="O módulo Simulações está desligado para este perfil: a simulação de perda de renda está indisponível."
        />
      ) : (
        <>
          <p className="muted">
            Simula a perda da renda de um integrante mantendo as demais
            rendas, as despesas da casa e a reserva de emergência visíveis —
            mostra por quantos meses a reserva cobre a falta e quais metas
            são afetadas. Nada é alterado nos seus dados.
          </p>
          {selectedProfile && (
            <p className="muted" role="status">
              Vínculo visível sugerido para o integrante: salário de{" "}
              {moneyInput(selectedProfile.monthlySalary)} (campos em branco
              derivam do vínculo ou dos lançamentos).
            </p>
          )}
          <form onSubmit={submit} noValidate>
            <fieldset className="planning-fieldset" disabled={busy}>
              <div className="planning-fields">
                <div className="planning-field">
                  <label className="field" htmlFor={`${prefix}-member`}>
                    <span>Integrante</span>
                    <select
                      id={`${prefix}-member`}
                      value={effectiveMemberId}
                      onChange={(e) => setMemberId(e.target.value)}
                    >
                      {!members.length && <option value="">Sem integrantes</option>}
                      {members.map((member) => (
                        <option key={String(member.id)} value={String(member.id)}>
                          {String(member.name || "Integrante sem nome")}
                        </option>
                      ))}
                    </select>
                  </label>
                </div>
                <Field
                  id={`${prefix}-income`}
                  label="Renda mensal do integrante (R$, opcional)"
                  hint="Em branco, usa o vínculo empregatício visível ou a renda dos lançamentos."
                  required={false}
                  value={monthlyIncome}
                  onChange={setMonthlyIncome}
                />
                <Field
                  id={`${prefix}-duration`}
                  label="Duração da perda (meses)"
                  min="1"
                  max="600"
                  step="1"
                  value={durationMonths}
                  onChange={setDurationMonths}
                />
                <Field
                  id={`${prefix}-start`}
                  label="Mês de início da perda"
                  min="1"
                  max="600"
                  step="1"
                  value={startMonth}
                  onChange={setStartMonth}
                />
                <Field
                  id={`${prefix}-replacement`}
                  label="Reposição durante a perda (% da renda)"
                  min="0"
                  max="100"
                  value={replacementPct}
                  onChange={setReplacementPct}
                />
                <Field
                  id={`${prefix}-expense-reduction`}
                  label="Redução de despesas durante a perda (%)"
                  min="0"
                  max="100"
                  value={expenseReductionPct}
                  onChange={setExpenseReductionPct}
                />
                <Field
                  id={`${prefix}-expense`}
                  label="Despesa mensal da casa (R$, opcional)"
                  hint="Em branco, usa a média dos últimos 3 meses fechados visíveis."
                  required={false}
                  value={monthlyExpense}
                  onChange={setMonthlyExpense}
                />
                <Field
                  id={`${prefix}-reserve`}
                  label="Reserva de emergência (R$, opcional)"
                  hint="Em branco, usa o objetivo de reserva ou os recursos líquidos visíveis."
                  required={false}
                  value={reserve}
                  onChange={setReserve}
                />
              </div>
              {error && <ErrorAlert message={error} />}
              <div className="actions">
                <button type="submit" className="button" disabled={busy || !members.length}>
                  <Play size={16} aria-hidden="true" />
                  <span>{busy ? "Simulando..." : "Simular perda de renda"}</span>
                </button>
              </div>
            </fieldset>
          </form>
        </>
      )}

      {result && loss && reserveResult && (
        <>
          <div className="cards section-space planning-cards">
            <MetricCard
              label="Meses cobertos pela reserva"
              icon={<TrendingDown size={15} aria-hidden="true" />}
              note={
                coveredMonths == null
                  ? "Sem falta mensal na janela simulada."
                  : `Falta mensal de ${formatInt(pickNumber(loss, ["monthlyShortfall"]))} centavos coberta pela reserva.`
              }
            >
              {coveredMonths == null ? (
                "Toda a duração"
              ) : (
                <span>{formatInt(coveredMonths)} meses</span>
              )}
            </MetricCard>
            <MetricCard label="Renda durante a perda (casa)">
              <Money value={pickNumber(loss, ["householdIncomeDuringLoss"])} />
            </MetricCard>
            <MetricCard label="Despesa mensal na perda">
              <Money value={pickNumber(loss, ["monthlyExpenseDuringLoss"])} />
            </MetricCard>
            <MetricCard label="Reserva disponível">
              <Money value={pickNumber(reserveResult, ["availableCents"])} />
            </MetricCard>
          </div>

          <div className="card section-space">
            <h3>Resultado da perda de renda</h3>
            {coveredMonths == null ? (
              <p role="status">
                A renda restante cobre as despesas durante toda a duração
                simulada; a reserva não é consumida.
              </p>
            ) : reserveResult.coversDuration === true ? (
              <p role="status">
                A reserva cobre {formatInt(coveredMonths)} meses completos de
                falta e dura toda a janela simulada (restam{" "}
                <Money value={pickNumber(reserveResult, ["remainingAfterDurationCents"])} />).
              </p>
            ) : (
              <p role="status">
                A reserva cobre {formatInt(coveredMonths)} meses completos de
                falta; ao fim da janela faltariam{" "}
                <Money value={pickNumber(reserveResult, ["uncoveredAfterReserveCents"])} />.
              </p>
            )}
            <dl className="meta-grid planning-meta-grid">
              <MetaItem label="Renda do integrante">
                <Money value={pickNumber(loss, ["monthlyIncome"])} />
              </MetaItem>
              <MetaItem label="Renda perdida por mês">
                <Money value={pickNumber(loss, ["monthlyLostIncome"])} />
              </MetaItem>
              <MetaItem label="Fonte da renda do integrante">
                {sourceLabel(basis?.memberIncomeSource)}
              </MetaItem>
              <MetaItem label="Fonte da reserva">
                {sourceLabel(basis?.emergencyReserveSource)}
              </MetaItem>
              <MetaItem label="Perda total de renda na janela">
                <Money value={pickNumber(loss, ["totalLostIncome"])} />
              </MetaItem>
              <MetaItem label="Falta mensal">
                <Money value={pickNumber(loss, ["monthlyShortfall"])} />
              </MetaItem>
            </dl>
          </div>

          {goals.length > 0 && (
            <div className="card section-space">
              <h3>Impacto nos objetivos visíveis</h3>
              <TableWrap className="planning-table-wrap">
                <table className="list planning-table">
                  <thead>
                    <tr>
                      <th>Objetivo</th>
                      <th className="num">Aporte planejado/mês</th>
                      <th className="num">Projeção base</th>
                      <th className="num">Projeção no cenário</th>
                      <th>Atraso estimado</th>
                    </tr>
                  </thead>
                  <tbody>
                    {goals.map((goal) => (
                      <tr key={String(goal.goalId)}>
                        <td>
                          {String(goal.name || "Objetivo")}
                          {goal.affected === true && (
                            <>
                              {" "}
                              <Badge tone="warning">afetado</Badge>
                            </>
                          )}
                        </td>
                        <td className="num">
                          <Money value={pickNumber(goal, ["plannedMonthlyCents"])} />
                        </td>
                        <td className="num">
                          <Money value={pickNumber(goal, ["baselineProjectedCents"])} />
                        </td>
                        <td className="num">
                          <Money value={pickNumber(goal, ["scenarioProjectedCents"])} />
                        </td>
                        <td>
                          {goal.delayMonths == null
                            ? "—"
                            : Number(goal.delayMonths) === 0
                              ? "sem atraso"
                              : `${formatInt(pickNumber(goal, ["delayMonths"]))} meses`}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </TableWrap>
            </div>
          )}

          <AssumptionsBlock result={result} />
        </>
      )}
    </div>
  );
}
