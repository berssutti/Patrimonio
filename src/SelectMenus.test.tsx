// @vitest-environment jsdom
import { useState } from "react";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SelectMenus } from "./SelectMenus";
import { Modal } from "./ui";

afterEach(cleanup);

function Field({ onChange = () => {} }: { onChange?: (value: string) => void }) {
  const [value, setValue] = useState("");
  return (
    <label className="field">
      <span>Classe</span>
      <select name="kind" required value={value} onChange={(event) => {
        setValue(event.target.value);
        onChange(event.target.value);
      }}>
        <option value="">Selecione (sem classe)</option>
        <option value="fixed">Renda fixa pública</option>
        <option value="disabled" disabled>Indisponível</option>
        <option value="stocks">Ações BR</option>
        <optgroup label="Exterior" disabled>
          <option value="foreign">Ações internacionais</option>
        </optgroup>
      </select>
    </label>
  );
}

describe("menus compartilhados de seleção", () => {
  it("seleciona pelo menu e preserva onChange, validação e FormData", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    const { container } = render(<><SelectMenus /><form><Field onChange={onChange} /></form></>);
    const select = screen.getByLabelText("Classe") as HTMLSelectElement;
    expect(select.checkValidity()).toBe(false);
    await user.click(select);
    const menu = screen.getByRole("listbox");
    await user.click(within(menu).getByRole("option", { name: "Renda fixa pública" }));
    expect(select.value).toBe("fixed");
    expect(onChange).toHaveBeenCalledExactlyOnceWith("fixed");
    expect(new FormData(container.querySelector("form")!).get("kind")).toBe("fixed");
    expect(select.checkValidity()).toBe(true);
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(document.activeElement).toBe(select);
    expect(select.hasAttribute("aria-controls")).toBe(false);
  });

  it("navega por teclado, ignora desabilitados e busca sem acentos", async () => {
    const user = userEvent.setup();
    render(<><SelectMenus /><Field /></>);
    const select = screen.getByLabelText("Classe") as HTMLSelectElement;
    select.focus();
    await user.keyboard("{ArrowDown}{End}{Enter}");
    expect(select.value).toBe("stocks");
    await user.keyboard("{ArrowDown}{Home}{ArrowDown}{ArrowDown}{Enter}");
    expect(select.value).toBe("stocks");
    await user.keyboard("{ArrowDown}renda{Enter}");
    expect(select.value).toBe("fixed");
    await user.keyboard("{ArrowDown}acoes{Enter}");
    expect(select.value).toBe("stocks");
  });

  it("Escape cancela a escolha sem fechar o modal", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(<><SelectMenus /><Modal title="Editar" onClose={onClose}><Field /></Modal></>);
    const select = screen.getByLabelText("Classe") as HTMLSelectElement;
    await user.click(select);
    await user.keyboard("{End}{Escape}");
    expect(select.value).toBe("");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("fecha com Tab e clique externo sem alterar o valor", async () => {
    const user = userEvent.setup();
    render(<><SelectMenus /><Field /><button>Próximo</button></>);
    const select = screen.getByLabelText("Classe") as HTMLSelectElement;
    await user.click(select);
    await user.tab();
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(document.activeElement).toBe(screen.getByRole("button"));
    await user.click(select);
    await user.click(screen.getByRole("button"));
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(select.value).toBe("");
  });

  it("abrange campos montados depois e não permite selecionar opções desabilitadas", async () => {
    const user = userEvent.setup();
    const { rerender } = render(<SelectMenus />);
    rerender(<><SelectMenus /><Field /></>);
    const select = screen.getByLabelText("Classe") as HTMLSelectElement;
    await user.click(select);
    await user.click(within(screen.getByRole("listbox")).getByRole("option", { name: "Indisponível" }));
    expect(select.value).toBe("");
    expect(screen.queryByRole("listbox")).not.toBeNull();
    fireEvent.scroll(window.document);
    expect(screen.queryByRole("listbox")).toBeNull();
    select.disabled = true;
    await user.click(select);
    expect(screen.queryByRole("listbox")).toBeNull();
  });
});
