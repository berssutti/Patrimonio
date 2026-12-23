import React, {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { normalizeCurrencyCode } from "./currency";

export type NumericFormat = "money" | "percent" | "integer" | "decimal";

const CURRENCY_SYMBOLS: Record<string, string> = {
  BRL: "R$",
  USD: "US$",
  EUR: "€",
  GBP: "£",
};

/** Infere o formato a partir do rótulo usado pelos helpers de formulário. */
export function numericFormatFromLabel(
  label: string,
  step?: string | number,
): NumericFormat {
  if (/R\$|reais\b/i.test(label)) return "money";
  if (/%/.test(label)) return "percent";
  if (String(step ?? "") === "1") return "integer";
  return "decimal";
}

/** Símbolo exibido ao final do campo; códigos menos comuns usam o próprio ISO. */
export function currencySuffix(currency?: string | null): string {
  const code = normalizeCurrencyCode(currency) || "BRL";
  return CURRENCY_SYMBOLS[code] || code;
}

function stepDecimals(step: string | number | undefined): number | null {
  if (step == null) return null;
  const text = String(step).trim();
  if (!text || text === "any") return null;
  const match = /\.(\d+)$/.exec(text);
  return match ? match[1].length : 0;
}

function normalizePropValue(value: unknown): string {
  if (value == null) return "";
  let text = String(value).trim();
  if (!text) return "";
  if (text.includes(",")) {
    text = text.replace(/\./g, "").replace(",", ".");
  }
  return text.replace(/^\+/, "");
}

function groupThousands(digits: string): string {
  return digits.replace(/\B(?=(\d{3})+(?!\d))/g, ".");
}

function significantCount(text: string): number {
  return (text.match(/[\d,-]/g) || []).length;
}

function caretAtSignificant(text: string, count: number): number {
  if (count <= 0) return 0;
  let seen = 0;
  for (let index = 0; index < text.length; index += 1) {
    if (/[\d,-]/.test(text[index])) seen += 1;
    if (seen >= count) return index + 1;
  }
  return text.length;
}

export type NumericInputProps = Omit<
  React.InputHTMLAttributes<HTMLInputElement>,
  "type" | "value" | "defaultValue" | "onChange" | "min" | "max" | "step"
> & {
  value?: string | number | null;
  onChange: (value: string) => void;
  format?: NumericFormat;
  currency?: string;
  decimals?: number;
  min?: string | number;
  max?: string | number;
  step?: string | number;
  allowNegative?: boolean;
  suffix?: string;
};

/**
 * Campo numérico compartilhado por todos os formulários.
 *
 * O estado do formulário continua recebendo o valor canônico (ponto decimal,
 * sem agrupamento) para preservar cálculos e gravação; apenas a apresentação
 * usa o padrão brasileiro. Moedas e percentuais mostram o símbolo ao final.
 */
export function NumericInput({
  value,
  onChange,
  format = "decimal",
  currency,
  decimals,
  min,
  max,
  step,
  allowNegative,
  suffix,
  className,
  onFocus,
  onBlur,
  onKeyDown,
  inputMode,
  ...rest
}: NumericInputProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const pendingCaret = useRef<number | null>(null);
  const propRaw = normalizePropValue(value);
  const lastCanonical = useRef(propRaw);

  const maxDecimals =
    decimals ??
    (format === "integer"
      ? 0
      : format === "money" || format === "percent"
        ? 2
        : stepDecimals(step) ?? 8);
  const minDecimals =
    format === "money" || format === "percent"
      ? Math.min(2, maxDecimals)
      : 0;
  const negativeAllowed =
    allowNegative ??
    (min == null ? true : Number(String(min).replace(",", ".")) < 0);

  const suffixText =
    suffix ??
    (format === "money"
      ? currencySuffix(currency)
      : format === "percent"
        ? "%"
        : "");

  const restDisplay = useMemo(() => {
    if (!propRaw) return "";
    const number = Number(propRaw);
    if (!Number.isFinite(number)) return "";
    return new Intl.NumberFormat("pt-BR", {
      minimumFractionDigits: minDecimals,
      maximumFractionDigits: maxDecimals,
    }).format(number === 0 ? 0 : number);
  }, [propRaw, minDecimals, maxDecimals]);

  const [focused, setFocused] = useState(false);
  const [draft, setDraft] = useState<string | null>(null);
  const display = draft ?? restDisplay;

  // Mudança externa no valor (edição/carregamento/limpeza) atualiza a máscara;
  // o valor emitido pelo próprio campo mantém o rascunho parcial durante a digitação.
  useLayoutEffect(() => {
    if (propRaw === lastCanonical.current) return;
    lastCanonical.current = propRaw;
    if (focused) setDraft(formatForEditing(propRaw, minDecimals, maxDecimals));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [propRaw, focused]);

  useLayoutEffect(() => {
    if (pendingCaret.current == null || !focused) return;
    const input = inputRef.current;
    if (input && document.activeElement === input) {
      const position = Math.max(
        0,
        Math.min(pendingCaret.current, input.value.length),
      );
      input.setSelectionRange(position, position);
    }
    pendingCaret.current = null;
  }, [display, focused]);

  // Mantém a validade nativa (required/min/max) para os formulários existentes.
  useLayoutEffect(() => {
    const input = inputRef.current;
    if (!input) return;
    if (!propRaw) {
      input.setCustomValidity("");
      return;
    }
    const number = Number(propRaw);
    const minNumber =
      min == null || min === "" ? null : Number(String(min).replace(",", "."));
    const maxNumber =
      max == null || max === "" ? null : Number(String(max).replace(",", "."));
    let message = "";
    if (!Number.isFinite(number)) {
      message = "Informe um número válido.";
    } else if (minNumber != null && number < minNumber) {
      message = `Informe um valor maior ou igual a ${formatBound(minNumber)}.`;
    } else if (maxNumber != null && number > maxNumber) {
      message = `Informe um valor menor ou igual a ${formatBound(maxNumber)}.`;
    }
    input.setCustomValidity(message);
  }, [propRaw, min, max]);

  const handleChange = (event: React.ChangeEvent<HTMLInputElement>) => {
    const input = event.currentTarget;
    const incoming = input.value;
    const caret = input.selectionStart ?? incoming.length;
    const native = event.nativeEvent as InputEvent;
    const data = native.data;
    const inputType = native.inputType || "";
    const pasted = inputType === "insertFromPaste";
    const programmatic = data == null && !inputType;
    let text = incoming;

    // Digitar ponto no teclado numérico/principal vira separador decimal brasileiro.
    if (data === "." && format !== "integer" && caret > 0 && text[caret - 1] === ".") {
      text = `${text.slice(0, caret - 1)},${text.slice(caret)}`;
    }

    const keepGroupingDots = !pasted && !programmatic;
    const normalized = keepGroupingDots
      ? text.replace(/\./g, "").trim()
      : parseLocalized(text, format, maxDecimals);

    const hasNegative = negativeAllowed && normalized.includes("-");
    const unsigned = normalized.replace(/-/g, "");
    const hasComma = unsigned.includes(",");
    const [integerPartRaw = "", fractionPartRaw = ""] = unsigned.split(",");
    let integerPart = integerPartRaw.replace(/\D/g, "").slice(0, 15);
    const fractionPart = fractionPartRaw
      .replace(/\D/g, "")
      .slice(0, maxDecimals);
    integerPart = integerPart.replace(/^0+(?=\d)/, "");

    const sign = hasNegative ? "-" : "";
    if (!integerPart && !fractionPart && !hasComma) {
      const onlySign = hasNegative ? "-" : "";
      setDraft(onlySign);
      pendingCaret.current = onlySign.length;
      lastCanonical.current = "";
      onChange("");
      return;
    }

    const integerDisplay = integerPart || (hasComma ? "0" : "");
    const nextDisplay =
      `${sign}${groupThousands(integerDisplay)}` +
      (hasComma ? `,${fractionPart}` : "");
    const canonicalValue = `${sign}${integerPart || "0"}` +
      (fractionPart ? `.${fractionPart}` : "");

    const beforeCaret = significantCount(text.slice(0, caret));
    const atEnd = caret === incoming.length;
    setDraft(nextDisplay);
    pendingCaret.current = atEnd
      ? nextDisplay.length
      : caretAtSignificant(nextDisplay, beforeCaret);
    lastCanonical.current = canonicalValue;
    onChange(canonicalValue);
  };

  const handleFocus = (event: React.FocusEvent<HTMLInputElement>) => {
    setFocused(true);
    setDraft(restDisplay);
    onFocus?.(event);
  };

  const handleBlur = (event: React.FocusEvent<HTMLInputElement>) => {
    setFocused(false);
    setDraft(null);
    pendingCaret.current = null;
    onBlur?.(event);
  };

  const suffixSpace = suffixText
    ? Math.max(18, suffixText.length * 8 + 18)
    : 0;
  const wrapperStyle = suffixText
    ? ({ "--numeric-suffix-space": `${suffixSpace}px` } as React.CSSProperties)
    : undefined;

  return (
    <span
      className="numeric-input"
      data-format={format}
      data-suffix={suffixText || undefined}
      data-empty={display === "" ? "true" : undefined}
      style={wrapperStyle}
    >
      <input
        {...rest}
        ref={inputRef}
        type="text"
        className={className}
        inputMode={
          inputMode || (format === "integer" ? "numeric" : "decimal")
        }
        value={display}
        onChange={handleChange}
        onFocus={handleFocus}
        onBlur={handleBlur}
        onKeyDown={onKeyDown}
      />
    </span>
  );
}

function formatBound(value: number): string {
  return new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 8 }).format(
    value,
  );
}

/** Formata um valor canônico para o estado de edição (sem zeros fixos extras). */
function formatForEditing(
  raw: string,
  minDecimals: number,
  maxDecimals: number,
): string {
  if (!raw) return "";
  const number = Number(raw);
  if (!Number.isFinite(number)) return "";
  return new Intl.NumberFormat("pt-BR", {
    minimumFractionDigits: minDecimals,
    maximumFractionDigits: maxDecimals,
  }).format(number === 0 ? 0 : number);
}

/**
 * Converte texto colado/programático para o formato interno (dígitos + vírgula).
 * Aceita "1.250,90", "1250,90", "1250.90" e "1.250".
 */
function parseLocalized(
  incoming: string,
  format: NumericFormat,
  maxDecimals: number,
): string {
  let text = incoming.trim().replace(/[^\d.,-]/g, "");
  if (!text) return text;
  const negative = text.includes("-");
  text = text.replace(/-/g, "");
  if (text.includes(",")) {
    text = text.replace(/\./g, "");
  } else {
    const dots = [...text.matchAll(/\./g)];
    if (dots.length > 1) {
      const last = dots[dots.length - 1];
      const trailing = text.length - (last.index || 0) - 1;
      const grouping =
        trailing === 3 &&
        text
          .split(".")
          .every((part, index) => index === 0 ? part.length <= 3 : part.length === 3);
      if (grouping) {
        text = text.replace(/\./g, "");
      } else {
        const lastIndex = last.index ?? 0;
        text =
          text.slice(0, lastIndex).replace(/\./g, "") +
          "," +
          text.slice(lastIndex + 1);
      }
    } else if (dots.length === 1) {
      const index = dots[0].index || 0;
      const trailing = text.length - index - 1;
      const looksGrouped =
        trailing === 3 &&
        (format === "money" || format === "percent") &&
        maxDecimals <= 2;
      text = looksGrouped
        ? text.replace(/\./g, "")
        : `${text.slice(0, index)},${text.slice(index + 1)}`;
    }
  }
  return `${negative ? "-" : ""}${text}`;
}
