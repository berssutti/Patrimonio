// @vitest-environment jsdom
import { useState } from "react";
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { NumericInput, currencySuffix } from "./numeric";

afterEach(cleanup);

function Harness({
  format = "money" as const,
  currency = "BRL",
  initial = "",
  min,
  max,
  step,
  decimals,
  onValue,
}: {
  format?: "money" | "percent" | "integer" | "decimal";
  currency?: string;
  initial?: string;
  min?: string | number;
  max?: string | number;
  step?: string | number;
  decimals?: number;
  onValue?: (value: string) => void;
}) {
  const [value, setValue] = useState(initial);
  return (
    <form>
      <label className="field">
        <span>Valor</span>
        <NumericInput
          format={format}
          currency={currency}
          min={min}
          max={max}
          step={step}
          decimals={decimals}
          required
          value={value}
          onChange={(next) => {
            setValue(next);
            onValue?.(next);
          }}
        />
      </label>
      <output data-testid="raw">{value}</output>
    </form>
  );
}

describe("NumericInput", () => {
  it("exibe moeda brasileira com moeda ao final e valor canônico preservado", () => {
    const onValue = vi.fn();
    render(<Harness initial="1250.9" onValue={onValue} />);
    const input = screen.getByLabelText("Valor") as HTMLInputElement;
    expect(input.value).toBe("1.250,90");
    expect(input.closest(".numeric-input")?.getAttribute("data-suffix")).toBe("R$");
    expect(input.type).toBe("text");
    expect(input.inputMode).toBe("decimal");
    expect(document.activeElement).not.toBe(input);
    expect(onValue).not.toHaveBeenCalled();
  });

  it("digita valores nos formatos brasileiro e com ponto decimal", async () => {
    const user = userEvent.setup();
    const onValue = vi.fn();
    render(<Harness onValue={onValue} />);
    const input = screen.getByLabelText("Valor") as HTMLInputElement;
    await user.type(input, "1250.90");
    expect(input.value).toBe("1.250,90");
    expect(screen.getByTestId("raw").textContent).toBe("1250.90");
    expect(input.getAttribute("inputmode")).toBe("decimal");
    await user.clear(input);
    await user.type(input, "250,5");
    expect(input.value).toBe("250,5");
    expect(screen.getByTestId("raw").textContent).toBe("250.5");
  });

  it("preserva a posição do cursor ao inserir dígitos no meio", async () => {
    const user = userEvent.setup();
    render(<Harness initial="1234" />);
    const input = screen.getByLabelText("Valor") as HTMLInputElement;
    await user.click(input);
    input.setSelectionRange(1, 1);
    await user.keyboard("9");
    expect(input.value).toBe("19.234,00");
    expect(input.selectionStart).toBe(2);
  });

  it("aplica separadores de milhar em inteiros e percentuais", () => {
    const { rerender } = render(<Harness key="int" format="integer" initial="1234567" />);
    let input = screen.getByLabelText("Valor") as HTMLInputElement;
    expect(input.value).toBe("1.234.567");
    expect(input.inputMode).toBe("numeric");
    rerender(<Harness key="pct" format="percent" initial="12.5" />);
    input = screen.getByLabelText("Valor") as HTMLInputElement;
    expect(input.value).toBe("12,50");
    expect(input.closest(".numeric-input")?.getAttribute("data-suffix")).toBe("%");
  });

  it("formata decimais com até 8 casas apenas quando necessárias", async () => {
    const user = userEvent.setup();
    render(<Harness format="decimal" initial="1250.12345678" />);
    const input = screen.getByLabelText("Valor") as HTMLInputElement;
    expect(input.value).toBe("1.250,12345678");
    await user.clear(input);
    await user.type(input, "1234.5");
    expect(input.value).toBe("1.234,5");
    expect(input.closest(".numeric-input")?.getAttribute("data-suffix")).toBeNull();
  });

  it("aceita colar valor formatado e converte símbolos de outras moedas", async () => {
    const user = userEvent.setup();
    const { rerender } = render(<Harness />);
    const input = screen.getByLabelText("Valor") as HTMLInputElement;
    await user.click(input);
    await user.paste("R$ 1.234,56");
    expect(input.value).toBe("1.234,56");
    expect(screen.getByTestId("raw").textContent).toBe("1234.56");
    rerender(<Harness key="usd" currency="USD" initial="1000" />);
    expect(screen.getByLabelText("Valor").closest(".numeric-input")?.getAttribute("data-suffix")).toBe("US$");
    rerender(<Harness key="gbp" currency="GBP" initial="1000" />);
    expect(screen.getByLabelText("Valor").closest(".numeric-input")?.getAttribute("data-suffix")).toBe("£");
    rerender(<Harness key="jpy" currency="JPY" initial="1000" />);
    expect(screen.getByLabelText("Valor").closest(".numeric-input")?.getAttribute("data-suffix")).toBe("JPY");
  });

  it("preserva validação nativa de obrigatório, mínimo e máximo", async () => {
    const user = userEvent.setup();
    render(<Harness initial="0" min="0.01" max="100" />);
    const input = screen.getByLabelText("Valor") as HTMLInputElement;
    expect(input.checkValidity()).toBe(false);
    await user.clear(input);
    expect(input.validity.valueMissing).toBe(true);
    await user.type(input, "150");
    expect(input.checkValidity()).toBe(false);
    expect(input.validationMessage).toMatch(/menor ou igual a 100/i);
    await user.clear(input);
    await user.type(input, "50");
    expect(input.checkValidity()).toBe(true);
  });

  it("limpa o campo quando o formulário restaura o valor externo", async () => {
    const user = userEvent.setup();
    function Reset() {
      const [value, setValue] = useState("");
      return (
        <>
          <label className="field">
            <span>Campo</span>
            <NumericInput format="money" value={value} onChange={setValue} />
          </label>
          <button type="button" onClick={() => setValue("")}>Limpar</button>
        </>
      );
    }
    render(<Reset />);
    const input = screen.getByLabelText("Campo") as HTMLInputElement;
    await user.type(input, "10");
    expect(input.value).toBe("10");
    await user.click(screen.getByRole("button", { name: "Limpar" }));
    expect(input.value).toBe("");
  });

  it("mantém o símbolo da moeda corrente e o estado vazio", () => {
    expect(currencySuffix("BRL")).toBe("R$");
    expect(currencySuffix("usd")).toBe("US$");
    expect(currencySuffix("EUR")).toBe("€");
    expect(currencySuffix("GBP")).toBe("£");
    expect(currencySuffix("CHF")).toBe("CHF");
    render(<Harness />);
    const input = screen.getByLabelText("Valor") as HTMLInputElement;
    expect(input.value).toBe("");
    expect(input.closest(".numeric-input")?.getAttribute("data-empty")).toBe("true");
  });

  it("aceita valores negativos somente quando permitido", async () => {
    const user = userEvent.setup();
    render(<Harness format="percent" min="-100" />);
    const input = screen.getByLabelText("Valor") as HTMLInputElement;
    await user.type(input, "-5.5");
    expect(input.value).toBe("-5,5");
    expect(screen.getByTestId("raw").textContent).toBe("-5.5");
  });

  it("remove as setas nativas ao lidar com passo decimal", async () => {
    const user = userEvent.setup();
    render(<Harness format="percent" step="0.01" initial="10" />);
    const input = screen.getByLabelText("Valor") as HTMLInputElement;
    expect(input.type).toBe("text");
    await user.clear(input);
    await user.type(input, "1,999");
    expect(input.value).toBe("1,99");
  });

  it("dispara teclado e foco opcionais sem perder a máscara", async () => {
    const user = userEvent.setup();
    const onKeyDown = vi.fn();
    render(
      <label className="field">
        <span>Campo</span>
        <NumericInput format="decimal" value="" onChange={() => {}} onKeyDown={onKeyDown} />
      </label>,
    );
    await user.type(screen.getByLabelText("Campo"), "12");
    expect(onKeyDown).toHaveBeenCalled();
  });
});
