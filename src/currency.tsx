import { useEffect, useState } from "react";

/** Moedas comuns oferecidas nas listas (Fase 3.5); qualquer outro código
 * ISO 4217 de três letras pode ser informado no campo "Outra moeda". */
export const COMMON_CURRENCIES = ["BRL", "USD", "EUR", "GBP"] as const;
export const OTHER_CURRENCY_VALUE = "__other__";

/** Normaliza um código ISO 4217 (maiúsculas, três letras) ou retorna null. */
export function normalizeCurrencyCode(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const code = value.trim().toUpperCase();
  return /^[A-Z]{3}$/.test(code) ? code : null;
}

type CurrencyFieldProps = {
  label?: string;
  value: string;
  onChange: (value: string) => void;
  options?: readonly string[];
  disabled?: boolean;
  required?: boolean;
  /** Mostra o campo de texto do código quando "Outra moeda" é escolhida. */
  otherLabel?: string;
};

/**
 * Seletor de moeda: lista de moedas comuns + opção "Outra moeda (ISO 4217)"
 * com campo de texto para qualquer código de três letras. O valor emitido
 * ao pai é o código normalizado em maiúsculas (enquanto digitado, sem
 * validação final — a validação/erros ficam no formulário chamador).
 */
export function CurrencyField({
  label = "Moeda",
  value,
  onChange,
  options = COMMON_CURRENCIES,
  disabled = false,
  required = false,
  otherLabel = "Outra moeda (código ISO 4217)",
}: CurrencyFieldProps) {
  const normalized = normalizeCurrencyCode(value) ?? value ?? "";
  const [selection, setSelection] = useState<string>(
    options.includes(normalized) && normalized ? normalized : OTHER_CURRENCY_VALUE,
  );
  const [custom, setCustom] = useState<string>(
    options.includes(normalized) ? "" : normalized,
  );

  // Sincroniza quando o formulário recebe outro valor (edição/limpeza).
  useEffect(() => {
    if (options.includes(normalized) && normalized) {
      setSelection(normalized);
      setCustom("");
    } else if (normalized && normalized !== custom) {
      setSelection(OTHER_CURRENCY_VALUE);
      setCustom(normalized);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [normalized, options]);

  const isOther = selection === OTHER_CURRENCY_VALUE;

  return (
    <>
      <label className="field">
        <span>{label}</span>
        <select
          disabled={disabled}
          required={required && !isOther}
          value={selection}
          onChange={(e) => {
            const next = e.target.value;
            setSelection(next);
            if (next === OTHER_CURRENCY_VALUE) {
              setCustom("");
              onChange("");
            } else {
              setCustom("");
              onChange(next);
            }
          }}
        >
          {options.map((code) => (
            <option key={code} value={code}>
              {code}
            </option>
          ))}
          <option value={OTHER_CURRENCY_VALUE}>Outra moeda…</option>
        </select>
      </label>
      {isOther && (
        <label className="field">
          <span>{otherLabel}</span>
          <input
            disabled={disabled}
            required={required}
            value={custom}
            placeholder="Ex.: GBP, JPY, CHF"
            maxLength={3}
            onChange={(e) => {
              const next = e.target.value.toUpperCase();
              setCustom(next);
              onChange(next.trim());
            }}
          />
        </label>
      )}
    </>
  );
}
