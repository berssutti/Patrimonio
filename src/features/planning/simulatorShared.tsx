import { useState, type FormEvent, type ReactNode } from "react";
import { Save } from "lucide-react";
import { cents } from "../../values";
import { Badge, cx } from "../../ui";
import { Alert, useSnackbar } from "../../components/Snackbar";
import { NumericInput, numericFormatFromLabel } from "../../numeric";

/**
 * Utilidades dos simuladores: conversão e validação local das entradas, um
 * campo numerado acessível, o bloco de premissas/limitações e o formulário
 * “Salvar cenário” (coleção `scenarios`, fluxo normal de `put`).
 */

export type Item = Record<string, any>;

export function asRecord(value: any): Item | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? value
    : null;
}

export function pickNumber(obj: Item | null, keys: string[]): number | undefined {
  if (!obj) return undefined;
  for (const key of keys) {
    const value = obj[key];
    if (typeof value === "number" && Number.isFinite(value)) return value;
    if (
      typeof value === "string" &&
      value.trim() !== "" &&
      Number.isFinite(Number(value))
    )
      return Number(value);
  }
  return undefined;
}

export function stringArray(value: any): string[] {
  if (typeof value === "string") return value.trim() ? [value] : [];
  if (Array.isArray(value))
    return value
      .filter((item) => typeof item === "string" || typeof item === "number")
      .map((item) => String(item))
      .filter((item) => item.trim() !== "");
  return [];
}

export function stringsFrom(obj: Item, keys: string[]): string[] {
  const out: string[] = [];
  for (const key of keys) out.push(...stringArray(obj[key]));
  return out;
}

/** Desembrulha tolerante: `root[key]`, embrulhos result/simulation/data ou a raiz. */
export function unwrapResult(
  raw: any,
  key: string,
  looksLike: (obj: Item) => boolean,
): Item | null {
  const root = asRecord(raw);
  if (!root) return null;
  const direct = asRecord(root[key]);
  if (direct) return direct;
  for (const wrap of [
    asRecord(root.result),
    asRecord(root.simulation),
    asRecord(root.data),
  ]) {
    if (!wrap) continue;
    const inner = asRecord(wrap[key]);
    if (inner) return inner;
    if (looksLike(wrap)) return wrap;
  }
  return looksLike(root) ? root : null;
}

export function errMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/* ------------------------------------------------------------------ */
/* Conversão/validação local                                           */
/* ------------------------------------------------------------------ */

export function parseMoney(
  value: string,
  label: string,
  minCents = 0,
): number {
  let amount: number;
  try {
    amount = cents(value);
  } catch {
    throw new Error(
      `${label}: informe um valor em reais com até duas casas decimais.`,
    );
  }
  if (amount < minCents) {
    throw new Error(
      minCents > 0
        ? `${label}: informe um valor maior que zero.`
        : `${label}: informe um valor maior ou igual a zero.`,
    );
  }
  return amount;
}

/** Percentual digitado ("10,5"/"10.5") → bps inteiros, com faixa inclusiva. */
export function parsePercentBps(
  value: string,
  label: string,
  minBps: number,
  maxBps: number,
): number {
  let bps: number;
  try {
    bps = cents(value);
  } catch {
    throw new Error(
      `${label}: informe um percentual com até duas casas decimais.`,
    );
  }
  if (bps < minBps || bps > maxBps) {
    const fmt = (n: number) =>
      new Intl.NumberFormat("pt-BR", {
        minimumFractionDigits: 0,
        maximumFractionDigits: 2,
      }).format(n / 100);
    throw new Error(
      `${label}: informe um percentual entre ${fmt(minBps)}% e ${fmt(maxBps)}%.`,
    );
  }
  return bps;
}

export function parseInteger(
  value: string,
  label: string,
  min: number,
  max: number,
): number {
  const trimmed = String(value).trim();
  const n = Number(trimmed);
  if (trimmed === "" || !Number.isInteger(n) || n < min || n > max) {
    throw new Error(
      `${label}: informe um inteiro entre ${new Intl.NumberFormat("pt-BR").format(min)} e ${new Intl.NumberFormat("pt-BR").format(max)}.`,
    );
  }
  return n;
}

/** Centavos → texto do campo monetário ("1234.56"). */
export function moneyInput(value: unknown): string {
  const n = typeof value === "number" && Number.isFinite(value) ? value : 0;
  return (n / 100).toFixed(2);
}

/** Bps → texto do campo percentual ("10.00" para 1000 bps; pode ser negativo). */
export function percentInput(value: unknown): string {
  const n = typeof value === "number" && Number.isFinite(value) ? value : 0;
  return (n / 100).toFixed(2);
}

export function formatBps(bps: number | null | undefined): string {
  if (bps == null || !Number.isFinite(bps)) return "—";
  return new Intl.NumberFormat("pt-BR", {
    style: "percent",
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  }).format(bps / 10000);
}

export function formatInt(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value)) return "—";
  return new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 0 }).format(
    value,
  );
}

/* ------------------------------------------------------------------ */
/* Componentes de apresentação                                         */
/* ------------------------------------------------------------------ */

export function Field({
  id,
  label,
  value,
  onChange,
  hint,
  min,
  max,
  step = "0.01",
  required = true,
  type = "number",
}: {
  id: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
  hint?: string;
  min?: string;
  max?: string;
  step?: string;
  required?: boolean;
  type?: string;
}) {
  const hintId = hint ? `${id}-hint` : undefined;
  const isText = type !== "number";
  const format = numericFormatFromLabel(label, step);
  return (
    <div className="planning-field">
      <label className="field" htmlFor={id}>
        <span>{label}</span>
        {isText ? (
          <input
            id={id}
            type={type}
            aria-describedby={hintId}
            required={required}
            value={value}
            onChange={(e) => onChange(e.target.value)}
          />
        ) : (
          <NumericInput
            id={id}
            format={format}
            currency="BRL"
            min={min}
            max={max}
            step={step}
            required={required}
            aria-describedby={hintId}
            value={value}
            onChange={onChange}
          />
        )}
      </label>
      {hint && (
        <p id={hintId} className="field-hint planning-hint">
          {hint}
        </p>
      )}
    </div>
  );
}

export function ErrorAlert({ message }: { message: string }) {
  return <Alert variant="error" message={message} />;
}

export function AssumptionsBlock({
  result,
  heading: Heading = "h4",
  defaultLimitation = "Simulação com as premissas informadas: não é previsão de mercado nem recomendação financeira.",
}: {
  result: Item;
  heading?: "h3" | "h4";
  defaultLimitation?: string;
}) {
  const assumptions = stringsFrom(result, [
    "assumptions",
    "premises",
    "premissas",
  ]);
  const limitations = stringsFrom(result, [
    "limitations",
    "limitation",
    "warnings",
    "limitacoes",
    "limitações",
  ]);
  const shownAssumptions = assumptions.length
    ? assumptions
    : [
        "Simulação calculada pelo backend a partir das premissas informadas nesta tela.",
      ];
  const shownLimitations = limitations.length ? limitations : [defaultLimitation];
  return (
    <section
      className="card section-space planning-assumptions"
      aria-label="Premissas e limitações"
    >
      <div className="panel-head">
        <div>
          <Heading>Premissas e limitações</Heading>
          <p className="subtitle">
            O que foi mantido constante — e o que a simulação não considera —
            antes de usar o resultado para decidir.
          </p>
        </div>
      </div>
      <div className="planning-assumptions-grid">
        <div className="planning-assumption-panel">
          <h4>Premissas</h4>
          <ul className="planning-list">
            {shownAssumptions.map((item) => (
              <li key={item}>{item}</li>
            ))}
          </ul>
        </div>
        <div className="planning-assumption-panel planning-assumption-panel--limitations">
          <h4>Limitações</h4>
          <ul className="planning-list">
            {shownLimitations.map((item) => (
              <li key={item}>{item}</li>
            ))}
          </ul>
        </div>
      </div>
    </section>
  );
}

export function MetricCard({
  label,
  icon,
  children,
  note,
  tone,
}: {
  label: string;
  icon?: ReactNode;
  children: ReactNode;
  note?: ReactNode;
  tone?: "positive" | "negative";
}) {
  return (
    <div
      className={cx(
        "card planning-metric",
        tone === "positive" && "metric-card--positive",
        tone === "negative" && "metric-card--negative",
      )}
    >
      <div className="metric-label">
        {icon}
        {label}
      </div>
      <div className="metric-value">{children}</div>
      {note != null && <p className="metric-note">{note}</p>}
    </div>
  );
}

export function MetaItem({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}

/* ------------------------------------------------------------------ */
/* Cenários salvos: tipos, rótulos e formulário de salvamento          */
/* ------------------------------------------------------------------ */

const SCENARIO_TYPE_LABELS: Record<string, string> = {
  debt: "Amortização de dívida",
  cash_flow: "Fluxo de caixa",
  career: "Comparação de carreira",
  monte_carlo: "Monte Carlo estendido",
  retirement_mc: "Monte Carlo de aposentadoria",
  simulate: "Cenários (base × alternativo)",
  retirement: "Aposentadoria (determinístico)",
  real_estate: "Imobiliário",
};

export function scenarioTypeLabel(type: unknown): string {
  const key = String(type || "");
  return SCENARIO_TYPE_LABELS[key] || key || "Simulador";
}

export const VISIBILITY_OPTIONS: Array<{ value: string; label: string }> = [
  { value: "joint", label: "Conjunto (todos gerenciam)" },
  { value: "shared", label: "Compartilhado (somente leitura)" },
  { value: "aggregate", label: "Agregado (somente totais)" },
  { value: "private", label: "Privado (somente titular)" },
];

export function visibilityLabel(value: unknown): string {
  const key = String(value || "joint");
  return VISIBILITY_OPTIONS.find((item) => item.value === key)?.label || key;
}

/**
 * “Salvar cenário”: grava nome, tipo, parâmetros e resumo estruturado via
 * fluxo normal de `put` (coleção `scenarios`, com auditoria no backend).
 * Salvar não aplica nada aos dados financeiros. Sem `execute` (testes
 * isolados antigos) o formulário não aparece; somente leitura não salva.
 */
export function SaveScenarioForm({
  state,
  execute,
  type,
  parameters,
  summary,
  defaultMemberId,
  idPrefix,
}: {
  state: Item;
  execute?: (action: any) => Promise<any>;
  type: string;
  parameters: Item;
  summary: Item;
  defaultMemberId?: string;
  idPrefix: string;
}) {
  const readOnly = Boolean(state?.privacy?.readOnly);
  const members: Item[] = Array.isArray(state?.members) ? state.members : [];
  const initialMember =
    defaultMemberId ||
    String(state?.privacy?.memberId || "") ||
    String(members[0]?.id || "");
  const [name, setName] = useState("");
  const [memberId, setMemberId] = useState(initialMember);
  const [visibility, setVisibility] = useState("joint");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const snackbar = useSnackbar();

  if (!execute) return null;
  const executeFn = execute;
  if (readOnly) {
    return (
      <p className="muted section-space">
        Perfil somente leitura: não é possível salvar cenários.
      </p>
    );
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    setError("");
    const cleanName = name.trim().replace(/\s+/g, " ");
    if (!cleanName) {
      setError("Nome do cenário: informe um nome de 1 a 120 caracteres.");
      return;
    }
    if (cleanName.length > 120) {
      setError("Nome do cenário: use no máximo 120 caracteres.");
      return;
    }
    if (!memberId) {
      setError("Titular do cenário: selecione um integrante.");
      return;
    }
    const token = snackbar.getSessionToken();
    setBusy(true);
    try {
      await executeFn({
        type: "put",
        collection: "scenarios",
        item: {
          name: cleanName,
          type,
          parameters,
          summary,
          memberId,
          visibility,
        },
      });
      setName("");
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success(
          "Cenário salvo. Ele aparece na aba “Cenários salvos”.",
          { key: "scenario.save" },
        );
      }
    } catch {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error("Não foi possível salvar o cenário.", {
          key: "scenario.save",
        });
      }
    } finally {
      setBusy(false);
    }
  }

  return (
    <section
      className="card section-space simulator-save"
      aria-label="Salvar cenário"
    >
      <div className="panel-head">
        <div>
          <h4>Salvar cenário</h4>
          <p className="subtitle">
            Guarda nome, parâmetros e resumo desta simulação. Nada é aplicado
            aos seus dados financeiros — salve apenas para comparar depois.
          </p>
        </div>
        <Badge tone="info">{scenarioTypeLabel(type)}</Badge>
      </div>
      <form onSubmit={submit} noValidate>
        <div className="planning-fields">
          <div className="planning-field">
            <label className="field" htmlFor={`${idPrefix}-name`}>
              <span>Nome do cenário</span>
              <input
                id={`${idPrefix}-name`}
                type="text"
                required
                maxLength={120}
                placeholder="Ex.: Quitar em 3 anos com extra mensal"
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
            </label>
          </div>
          <div className="planning-field">
            <label className="field" htmlFor={`${idPrefix}-member`}>
              <span>Titular</span>
              <select
                id={`${idPrefix}-member`}
                value={memberId}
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
          <div className="planning-field">
            <label className="field" htmlFor={`${idPrefix}-visibility`}>
              <span>Visibilidade</span>
              <select
                id={`${idPrefix}-visibility`}
                value={visibility}
                onChange={(e) => setVisibility(e.target.value)}
              >
                {VISIBILITY_OPTIONS.map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            </label>
          </div>
        </div>
        {error && <ErrorAlert message={error} />}
        <div className="actions simulator-save-actions">
          <button type="submit" className="button secondary" disabled={busy}>
            <Save size={16} aria-hidden="true" />
            <span>{busy ? "Salvando..." : "Salvar cenário"}</span>
          </button>
        </div>
      </form>
    </section>
  );
}
