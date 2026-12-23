import React, { useMemo, useState } from "react";
import { ClipboardList, Settings2 } from "lucide-react";
import { Badge, EmptyState, Modal, Money } from "../ui";
import { Alert, useSnackbar } from "../components/Snackbar";
import { NumericInput } from "../numeric";
import type {
  Diagnosis,
  DiagnosisDimension,
  DiagnosisSettings,
  DiagnosisStatus,
} from "../contract";

type Item = Record<string, any>;

const STATUS_LABEL: Record<DiagnosisStatus, string> = {
  good: "Bom",
  attention: "Atenção",
  critical: "Crítico",
  no_data: "Sem dados",
};

const STATUS_TONE: Record<
  DiagnosisStatus,
  "positive" | "warning" | "negative" | "neutral"
> = {
  good: "positive",
  attention: "warning",
  critical: "negative",
  no_data: "neutral",
};

function formatDimensionValue(dimension: DiagnosisDimension): string {
  if (dimension.value == null) return "Sem dados";
  const value = Number(dimension.value);
  if (dimension.unit.startsWith("HHI")) {
    return `${Math.round(value).toLocaleString("pt-BR")} ${dimension.unit}`;
  }
  const formatted = value.toLocaleString("pt-BR", {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
  return `${formatted} ${dimension.unit}`;
}

function formatThreshold(dimension: DiagnosisDimension): string {
  const { good, attention } = dimension.threshold;
  const fmt = (n: number) =>
    dimension.unit.startsWith("HHI")
      ? Math.round(n).toLocaleString("pt-BR")
      : Number(n).toLocaleString("pt-BR", {
          minimumFractionDigits: 1,
          maximumFractionDigits: 1,
        });
  return `Bom: ${fmt(good)} · Atenção: ${fmt(attention)} (${dimension.unit})`;
}

function DetailRows({ details }: { details?: Record<string, unknown> }) {
  if (!details) return null;
  const rows = Object.entries(details).filter(([, v]) => v != null);
  if (!rows.length) return null;
  return (
    <dl className="diagnosis-details">
      {rows.map(([key, value]) => (
        <div className="diagnosis-detail-row" key={key}>
          <dt>{key}</dt>
          <dd>
            {typeof value === "number" && /Brl$/.test(key) ? (
              <Money value={value} />
            ) : typeof value === "number" && /Bps$/.test(key) ? (
              `${(value / 100).toLocaleString("pt-BR", { minimumFractionDigits: 1, maximumFractionDigits: 1 })}%`
            ) : typeof value === "boolean" ? (
              value ? "Sim" : "Não"
            ) : (
              String(value)
            )}
          </dd>
        </div>
      ))}
    </dl>
  );
}

export default function Diagnosis({
  diagnosis,
}: {
  diagnosis?: Diagnosis | null;
}) {
  const [openId, setOpenId] = useState<string | null>(null);
  const [criteriaOpen, setCriteriaOpen] = useState(false);
  const dimensions = diagnosis?.dimensions || [];

  if (!diagnosis || !dimensions.length) {
    return (
      <div className="card section-space">
        <EmptyState
          icon={<ClipboardList size={22} aria-hidden="true" />}
          title="Sem dados para o diagnóstico"
        >
          O diagnóstico é calculado sobre os dados visíveis ao seu perfil.
          Cadastre contas, movimentações e investimentos para ver as sete
          dimensões; enquanto não houver dados, nada é classificado.
        </EmptyState>
      </div>
    );
  }

  const summary = diagnosis.summary;

  return (
    <div className="card section-space diagnosis-card">
      <div className="panel-head">
        <div>
          <h2>Diagnóstico financeiro</h2>
          <p className="subtitle">
            Sete dimensões calculadas sobre a sua visão em{" "}
            {diagnosis.asOf?.split("-").reverse().join("/")}. Dados
            insuficientes aparecem como “Sem dados”, nunca como classificação
            presumida.
          </p>
        </div>
        <button
          type="button"
          className="button secondary small"
          onClick={() => setCriteriaOpen(true)}
        >
          <ClipboardList size={15} aria-hidden="true" /> Ver critérios e
          limiares
        </button>
      </div>

      <div className="diagnosis-summary" aria-label="Resumo do diagnóstico">
        <span>
          <Badge tone="positive">Bom: {summary?.good ?? 0}</Badge>
        </span>
        <span>
          <Badge tone="warning">Atenção: {summary?.attention ?? 0}</Badge>
        </span>
        <span>
          <Badge tone="negative">Crítico: {summary?.critical ?? 0}</Badge>
        </span>
        <span>
          <Badge tone="neutral">Sem dados: {summary?.noData ?? 0}</Badge>
        </span>
      </div>

      <ul className="diagnosis-list">
        {dimensions.map((dimension) => {
          const open = openId === dimension.id;
          return (
            <li className="diagnosis-dimension" key={dimension.id}>
              <button
                type="button"
                className="diagnosis-dimension-head"
                aria-expanded={open}
                aria-controls={`diagnosis-detail-${dimension.id}`}
                onClick={() => setOpenId(open ? null : dimension.id)}
              >
                <span className="diagnosis-dimension-label">
                  {dimension.label}
                </span>
                <span className="diagnosis-dimension-value">
                  {formatDimensionValue(dimension)}
                </span>
                <Badge tone={STATUS_TONE[dimension.status]}>
                  {STATUS_LABEL[dimension.status]}
                </Badge>
              </button>
              {open && (
                <div
                  className="diagnosis-dimension-body"
                  id={`diagnosis-detail-${dimension.id}`}
                >
                  <p>{dimension.explanation}</p>
                  <p className="subtitle">
                    <strong>Critério:</strong> {dimension.criterion}
                  </p>
                  <p className="subtitle">
                    <strong>Limiares:</strong> {formatThreshold(dimension)}
                  </p>
                  <DetailRows details={dimension.details} />
                </div>
              )}
            </li>
          );
        })}
      </ul>

      {criteriaOpen && (
        <Modal
          title="Critérios e limiares do diagnóstico"
          onClose={() => setCriteriaOpen(false)}
          size="lg"
        >
          <div className="diagnosis-criteria">
            {dimensions.map((dimension) => (
              <section key={dimension.id} className="diagnosis-criterion">
                <div className="diagnosis-criterion-head">
                  <h3>{dimension.label}</h3>
                  <Badge tone={STATUS_TONE[dimension.status]}>
                    {STATUS_LABEL[dimension.status]}
                  </Badge>
                </div>
                <p>
                  <strong>Valor:</strong> {formatDimensionValue(dimension)}
                </p>
                <p>
                  <strong>Critério:</strong> {dimension.criterion}
                </p>
                <p>
                  <strong>Limiares:</strong> {formatThreshold(dimension)}
                </p>
                <p className="subtitle">{dimension.explanation}</p>
              </section>
            ))}
          </div>
          <div className="modal-actions">
            <button
              type="button"
              className="button secondary"
              onClick={() => setCriteriaOpen(false)}
            >
              Fechar
            </button>
          </div>
        </Modal>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Configuração de limiares (proprietário ou perfil com manageUsers)
// ---------------------------------------------------------------------------

const DEFAULT_SETTINGS: Required<
  Omit<DiagnosisSettings, "id" | "retirementAssumptions">
> = {
  liquidityGoodMonthsX10: 30,
  liquidityAttentionMonthsX10: 10,
  emergencyGoodMonthsX10: 60,
  emergencyAttentionMonthsX10: 30,
  debtGoodBps: 2000,
  debtAttentionBps: 4000,
  installmentsGoodBps: 1500,
  installmentsAttentionBps: 3000,
  diversificationGoodHhiBps: 2500,
  diversificationAttentionHhiBps: 5000,
  savingsGoodBps: 2000,
  savingsAttentionBps: 500,
  retirementGoodBps: 8000,
  retirementAttentionBps: 5000,
  homeGoodBps: 10000,
  homeAttentionBps: 7000,
  concentrationTop1GoodBps: 3000,
  concentrationTop1AttentionBps: 6000,
  concentrationTop3GoodBps: 6000,
  concentrationTop3AttentionBps: 8000,
};

type FieldKind = "months" | "percent" | "hhi";

const SETTINGS_FIELDS: {
  key: keyof typeof DEFAULT_SETTINGS;
  label: string;
  kind: FieldKind;
  pair: "liquidity" | "emergency" | "debt" | "installments" | "diversification" | "savings" | "retirement" | "home" | "concentrationTop1" | "concentrationTop3";
  level: "good" | "attention";
}[] = [
  { key: "liquidityGoodMonthsX10", label: "Liquidez — bom (meses)", kind: "months", pair: "liquidity", level: "good" },
  { key: "liquidityAttentionMonthsX10", label: "Liquidez — atenção (meses)", kind: "months", pair: "liquidity", level: "attention" },
  { key: "emergencyGoodMonthsX10", label: "Reserva de emergência — bom (meses)", kind: "months", pair: "emergency", level: "good" },
  { key: "emergencyAttentionMonthsX10", label: "Reserva de emergência — atenção (meses)", kind: "months", pair: "emergency", level: "attention" },
  { key: "debtGoodBps", label: "Endividamento — bom (% da renda anual)", kind: "percent", pair: "debt", level: "good" },
  { key: "debtAttentionBps", label: "Endividamento — atenção (% da renda anual)", kind: "percent", pair: "debt", level: "attention" },
  { key: "installmentsGoodBps", label: "Parcelas em 12 meses — bom (%)", kind: "percent", pair: "installments", level: "good" },
  { key: "installmentsAttentionBps", label: "Parcelas em 12 meses — atenção (%)", kind: "percent", pair: "installments", level: "attention" },
  { key: "diversificationGoodHhiBps", label: "Diversificação HHI — bom", kind: "hhi", pair: "diversification", level: "good" },
  { key: "diversificationAttentionHhiBps", label: "Diversificação HHI — atenção", kind: "hhi", pair: "diversification", level: "attention" },
  { key: "savingsGoodBps", label: "Capacidade de poupança — bom (%)", kind: "percent", pair: "savings", level: "good" },
  { key: "savingsAttentionBps", label: "Capacidade de poupança — atenção (%)", kind: "percent", pair: "savings", level: "attention" },
  { key: "retirementGoodBps", label: "Aposentadoria financiada — bom (%)", kind: "percent", pair: "retirement", level: "good" },
  { key: "retirementAttentionBps", label: "Aposentadoria financiada — atenção (%)", kind: "percent", pair: "retirement", level: "attention" },
  { key: "homeGoodBps", label: "Imóvel (aporte ÷ necessário) — bom (%)", kind: "percent", pair: "home", level: "good" },
  { key: "homeAttentionBps", label: "Imóvel (aporte ÷ necessário) — atenção (%)", kind: "percent", pair: "home", level: "attention" },
  { key: "concentrationTop1GoodBps", label: "Concentração top 1 — bom (% da carteira)", kind: "percent", pair: "concentrationTop1", level: "good" },
  { key: "concentrationTop1AttentionBps", label: "Concentração top 1 — atenção (% da carteira)", kind: "percent", pair: "concentrationTop1", level: "attention" },
  { key: "concentrationTop3GoodBps", label: "Concentração top 3 — bom (% da carteira)", kind: "percent", pair: "concentrationTop3", level: "good" },
  { key: "concentrationTop3AttentionBps", label: "Concentração top 3 — atenção (% da carteira)", kind: "percent", pair: "concentrationTop3", level: "attention" },
];

const LOWER_BETTER_PAIRS = new Set(["debt", "installments", "diversification", "concentrationTop1", "concentrationTop3"]);

function toDisplay(kind: FieldKind, stored: number): string {
  if (kind === "months") return String(stored / 10);
  if (kind === "percent") return String(stored / 100);
  return String(stored);
}

function toStored(kind: FieldKind, display: string): number | null {
  const n = Number(display.replace(",", "."));
  if (!Number.isFinite(n)) return null;
  if (kind === "months") return Math.round(n * 10);
  if (kind === "percent") return Math.round(n * 100);
  return Math.round(n);
}

export function DiagnosisSettingsForm({
  settings,
  resolved,
  canManage,
  onSave,
}: {
  /** Registro bruto atual (pode ser undefined). */
  settings?: DiagnosisSettings | null;
  /** Limiares efetivos resolvidos no snapshot (diagnosis.settings). */
  resolved?: DiagnosisSettings | null;
  canManage: boolean;
  onSave: (item: Item) => Promise<void>;
}) {
  const initial = useMemo(() => {
    const merged: Record<string, string> = {};
    for (const field of SETTINGS_FIELDS) {
      const stored =
        settings?.[field.key] ?? resolved?.[field.key] ?? DEFAULT_SETTINGS[field.key];
      merged[field.key] = toDisplay(field.kind, Number(stored));
    }
    return merged;
    // Recarrega quando um novo snapshot chega (settings/resolved mudam).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings, resolved]);

  const [values, setValues] = useState(initial);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const snackbar = useSnackbar();

  // Sincroniza o formulário quando os valores resolvidos mudam no snapshot
  // (ex.: logo após salvar ou ao trocar de perfil).
  const initialKey = JSON.stringify(initial);
  const [syncedKey, setSyncedKey] = useState(initialKey);
  if (initialKey !== syncedKey) {
    setSyncedKey(initialKey);
    setValues(initial);
  }

  if (!canManage) {
    return (
      <section className="card settings-card">
        <div className="panel-head">
          <div>
            <h2>Limiares do diagnóstico</h2>
            <p className="subtitle">
              Somente o proprietário ou um perfil com permissão de gerenciar
              a família pode alterar os limiares do diagnóstico.
            </p>
          </div>
        </div>
      </section>
    );
  }

  async function save(event: React.FormEvent) {
    event.preventDefault();
    setError("");
    const stored: Record<string, number> = {};
    for (const field of SETTINGS_FIELDS) {
      const n = toStored(field.kind, values[field.key] ?? "");
      if (n == null) {
        setError(`Informe um valor válido para “${field.label}”.`);
        return;
      }
      stored[field.key] = n;
    }
    const pairs: Record<string, [string, string]> = {
      liquidity: ["liquidityGoodMonthsX10", "liquidityAttentionMonthsX10"],
      emergency: ["emergencyGoodMonthsX10", "emergencyAttentionMonthsX10"],
      debt: ["debtGoodBps", "debtAttentionBps"],
      installments: ["installmentsGoodBps", "installmentsAttentionBps"],
      diversification: ["diversificationGoodHhiBps", "diversificationAttentionHhiBps"],
      savings: ["savingsGoodBps", "savingsAttentionBps"],
      retirement: ["retirementGoodBps", "retirementAttentionBps"],
      home: ["homeGoodBps", "homeAttentionBps"],
      concentrationTop1: ["concentrationTop1GoodBps", "concentrationTop1AttentionBps"],
      concentrationTop3: ["concentrationTop3GoodBps", "concentrationTop3AttentionBps"],
    };
    for (const [pair, [goodKey, attentionKey]] of Object.entries(pairs)) {
      const invalid = LOWER_BETTER_PAIRS.has(pair)
        ? stored[goodKey] > stored[attentionKey]
        : stored[goodKey] < stored[attentionKey];
      if (invalid) {
        setError(
          "Para cada dimensão, o limiar “bom” precisa ser melhor ou igual ao de “atenção” (em endividamento, diversificação e parcelas, menor é melhor).",
        );
        return;
      }
    }
    const token = snackbar.getSessionToken();
    try {
      setSaving(true);
      await onSave({
        ...(settings || {}),
        id: settings?.id || "diagnosis-default",
        ...stored,
      });
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Limiares salvos.", {
          key: "diagnosis.thresholds.save",
        });
      }
    } catch {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error("Não foi possível salvar os limiares.", {
          key: "diagnosis.thresholds.save",
        });
      }
    } finally {
      setSaving(false);
    }
  }

  return (
    <section className="card settings-card">
      <div className="panel-head">
        <div>
          <h2>Limiares do diagnóstico</h2>
          <p className="subtitle">
            Ajuste os cortes das sete dimensões. As alterações valem para o
            diagnóstico de todos os perfis e são sincronizadas entre
            dispositivos.
          </p>
        </div>
        <Settings2 size={18} aria-hidden="true" />
      </div>
      <form onSubmit={save}>
        <div className="form-grid">
          {SETTINGS_FIELDS.map((field) => (
            <label className="field" key={field.key} htmlFor={`diag-${field.key}`}>
              <span>{field.label}</span>
              <NumericInput
                id={`diag-${field.key}`}
                format={
                  field.kind === "hhi"
                    ? "integer"
                    : field.kind === "percent"
                      ? "percent"
                      : "decimal"
                }
                step={field.kind === "hhi" ? "1" : "0.1"}
                min={field.pair === "savings" && field.level === "attention" ? "-100" : "0"}
                value={values[field.key] ?? ""}
                onChange={(value) =>
                  setValues({ ...values, [field.key]: value })
                }
              />
            </label>
          ))}
        </div>
        {error && <Alert variant="error" message={error} />}
        <div className="modal-actions">
          <button type="button" className="button secondary" onClick={() => setValues(initial)}>
            Restaurar padrões exibidos
          </button>
          <button type="submit" className="button" disabled={saving}>
            {saving ? "Salvando..." : "Salvar limiares"}
          </button>
        </div>
      </form>
    </section>
  );
}
