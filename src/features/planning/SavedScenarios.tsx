import { Bookmark, Play, Trash2 } from "lucide-react";
import { Badge, EmptyState, Money, TableWrap, useConfirm } from "../../ui";
import { Alert, useSnackbar } from "../../components/Snackbar";
import {
  scenarioTypeLabel,
  visibilityLabel,
  type Item,
} from "./simulatorShared";

/**
 * Lista de cenários persistidos (`scenarios`, Fase 5.3) visíveis ao perfil
 * ativo no snapshot redigido (módulo `simulations` + visibilidade já
 * aplicados pelo backend). Carregar restaura parâmetros e exibe o resultado
 * (reexecuta o simulador); excluir usa o fluxo normal de `delete` com
 * confirmação. Nada é aplicado automaticamente aos dados financeiros.
 */

export type SavedScenariosProps = {
  state: Item;
  execute?: (action: any) => Promise<any>;
  onLoad: (scenario: Item) => void;
};

const MONEY_SUMMARY_KEYS = /(Cents|Real|Nominal|Final|Interest|Amount|Brl|Paid|Saved|Difference|Impact|Total|P50|P5|P90|Mean|Cash|Comp)/i;

function SummaryPreview({ summary }: { summary: Item }) {
  const entries = Object.entries(summary).filter(
    ([, value]) => value != null && value !== "",
  );
  if (!entries.length) {
    return <span className="muted">Sem resumo salvo</span>;
  }
  return (
    <ul className="simulator-summary-list">
      {entries.slice(0, 6).map(([key, value]) => (
        <li key={key}>
          <span className="muted">{key}: </span>
          {typeof value === "number" && MONEY_SUMMARY_KEYS.test(key) ? (
            <Money value={value} />
          ) : typeof value === "number" ? (
            new Intl.NumberFormat("pt-BR").format(value)
          ) : typeof value === "string" ? (
            value
          ) : (
            JSON.stringify(value)
          )}
        </li>
      ))}
      {entries.length > 6 && (
        <li className="muted">… e mais {entries.length - 6} campo(s)</li>
      )}
    </ul>
  );
}

export default function SavedScenarios({
  state,
  execute,
  onLoad,
}: SavedScenariosProps) {
  const { confirm, confirmDialog } = useConfirm();
  const scenarios: Item[] = Array.isArray(state.scenarios)
    ? state.scenarios
    : [];
  const members: Item[] = Array.isArray(state.members) ? state.members : [];
  const readOnly = Boolean(state.privacy?.readOnly);
  const simulationsOff = state.privacy?.modules?.simulations === false;
  const snackbar = useSnackbar();
  const memberName = (id: unknown) =>
    members.find((m) => String(m.id) === String(id || ""))?.name || "—";

  async function remove(scenario: Item) {
    if (!execute) return;
    const token = snackbar.getSessionToken();
    const accepted = await confirm({
      title: "Excluir cenário salvo",
      message: `Excluir “${String(scenario.name || "cenário sem nome")}”? Esta exclusão também vale para os demais dispositivos após a sincronização.`,
      confirmLabel: "Confirmar exclusão",
      cancelLabel: "Cancelar",
      tone: "danger",
    });
    if (!accepted || !snackbar.isSessionCurrent(token)) return;
    try {
      await execute({
        type: "delete",
        collection: "scenarios",
        id: scenario.id,
      });
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Cenário excluído.", { key: "scenario.delete" });
      }
    } catch {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error("Não foi possível excluir o cenário.", {
          key: "scenario.delete",
        });
      }
    }
  }

  return (
    <section className="card section-space" aria-label="Cenários salvos">
      {confirmDialog}
      <div className="panel-head">
        <div>
          <h3>Cenários salvos</h3>
          <p className="subtitle">
            Nome, tipo, parâmetros e resumo de simulações anteriores, com a
            visibilidade de cada registro. Carregar restaura os parâmetros e
            reexecuta o simulador; nada muda nos seus dados financeiros.
          </p>
        </div>
        <Bookmark size={20} aria-hidden="true" />
      </div>
      {simulationsOff ? (
        <Alert
          variant="warning"
          role="status"
          message="O módulo Simulações está desligado para este perfil: os cenários salvos não são exibidos."
        />
      ) : scenarios.length ? (
        <TableWrap className="planning-table-wrap">
          <table className="list planning-table">
            <thead>
              <tr>
                <th>Cenário</th>
                <th>Tipo</th>
                <th>Titular</th>
                <th>Visibilidade</th>
                <th>Resumo salvo</th>
                <th>Ações</th>
              </tr>
            </thead>
            <tbody>
              {scenarios.map((scenario) => (
                <tr key={String(scenario.id)}>
                  <td>
                    <span className="cell-primary">
                      {String(scenario.name || "Cenário sem nome")}
                    </span>
                    {scenario.createdAt && (
                      <span className="cell-sub">
                        {String(scenario.createdAt).slice(0, 10)}
                      </span>
                    )}
                  </td>
                  <td>
                    <Badge tone="info">
                      {scenarioTypeLabel(scenario.type)}
                    </Badge>
                  </td>
                  <td>{memberName(scenario.memberId)}</td>
                  <td>
                    <Badge>{visibilityLabel(scenario.visibility)}</Badge>
                  </td>
                  <td>
                    <SummaryPreview
                      summary={
                        scenario.summary && typeof scenario.summary === "object"
                          ? (scenario.summary as Item)
                          : {}
                      }
                    />
                  </td>
                  <td className="table-actions">
                    <button
                      type="button"
                      className="icon-button"
                      aria-label={`Carregar cenário ${String(scenario.name || "")}`}
                      onClick={() => onLoad(scenario)}
                    >
                      <Play size={15} aria-hidden="true" />
                      Carregar
                    </button>
                    {!readOnly && execute && (
                      <button
                        type="button"
                        className="icon-button danger"
                        aria-label={`Excluir cenário ${String(scenario.name || "")}`}
                        onClick={() => void remove(scenario)}
                      >
                        <Trash2 size={15} aria-hidden="true" />
                        Excluir
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableWrap>
      ) : (
        <EmptyState
          icon={<Bookmark size={22} aria-hidden="true" />}
          title="Nenhum cenário salvo visível"
        >
          Execute uma simulação e use “Salvar cenário” para guardar os
          parâmetros e o resumo aqui.
        </EmptyState>
      )}
    </section>
  );
}
