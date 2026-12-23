import React, { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check } from "lucide-react";

type Menu = {
  select: HTMLSelectElement;
  options: HTMLOptionElement[];
  active: number;
};

function enabled(option: HTMLOptionElement) {
  return !option.disabled && !(
    option.parentElement instanceof HTMLOptGroupElement &&
    option.parentElement.disabled
  );
}

function singleSelect(target: EventTarget | null): target is HTMLSelectElement {
  return target instanceof HTMLSelectElement &&
    !target.matches(":disabled") && !target.multiple && target.size <= 1;
}

/** Aprimora apenas os menus de todos os selects, inclusive os montados em modais.
 * O select original preserva layout, labels, validação, valores e eventos React.
 */
export function SelectMenus() {
  const id = useId();
  const [menu, setMenu] = useState<Menu | null>(null);
  const current = useRef(menu);
  current.current = menu;
  const list = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<React.CSSProperties>({});

  useEffect(() => {
    let query = "";
    let typedAt = 0;
    const close = () => setMenu(null);
    const open = (select: HTMLSelectElement) => {
      const options = Array.from(select.options).filter((option) => !option.hidden);
      if (!options.length) return;
      query = "";
      setMenu({
        select,
        options,
        active: options.findIndex((o) => o.selected && enabled(o)) >= 0
          ? options.findIndex((o) => o.selected && enabled(o))
          : options.findIndex(enabled),
      });
    };
    const pointer = (event: PointerEvent) => {
      if (event.button !== 0) return;
      if (singleSelect(event.target)) {
        event.preventDefault();
        event.target.focus({ preventScroll: true });
        if (current.current?.select === event.target) close();
        else open(event.target);
      } else if (!list.current?.contains(event.target as Node)) {
        close();
      }
    };
    // Também impede a abertura nativa em cliques sintetizados por toque/AT.
    const click = (event: MouseEvent) => {
      if (!singleSelect(event.target)) return;
      event.preventDefault();
      if (event.detail === 0 && !current.current) open(event.target);
    };
    const mouse = (event: MouseEvent) => {
      if (singleSelect(event.target)) event.preventDefault();
    };
    const key = (event: KeyboardEvent) => {
      if (!singleSelect(event.target)) return;
      const state = current.current;
      if (!state || state.select !== event.target) {
        if (["ArrowDown", "ArrowUp", "Enter", " "].includes(event.key)) {
          event.preventDefault();
          event.stopPropagation();
          open(event.target);
        }
        return;
      }
      if (event.key === "Tab") {
        close();
        return;
      }
      if (event.ctrlKey || event.metaKey) return;
      event.stopPropagation();
      if (event.key === "Escape") {
        event.preventDefault();
        close();
      } else if (event.key === "Enter" || (event.key === " " && !query)) {
        event.preventDefault();
        const option = state.options[state.active];
        if (option && enabled(option)) choose(state.select, option);
        close();
      } else if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
        event.preventDefault();
        query = "";
        const indexes = state.options.flatMap((o, i) => enabled(o) ? [i] : []);
        const offset = indexes.indexOf(state.active);
        const next = event.key === "Home" ? indexes[0]
          : event.key === "End" ? indexes[indexes.length - 1]
          : indexes[Math.max(0, Math.min(indexes.length - 1,
            offset + (event.key === "ArrowDown" ? 1 : -1)))];
        setMenu({ ...state, active: next ?? -1 });
      } else if (event.key.length === 1) {
        event.preventDefault();
        const now = Date.now();
        query = now - typedAt > 700 ? event.key : query + event.key;
        typedAt = now;
        const normalize = (text: string) => text.normalize("NFD")
          .replace(/[\u0300-\u036f]/g, "").toLocaleLowerCase();
        const term = normalize(query);
        const repeated = [...term].every((char) => char === term[0]);
        const match = state.options.findIndex((_, offset) => {
          const index = (state.active + 1 + offset) % state.options.length;
          const option = state.options[index];
          return enabled(option) &&
            normalize(option.label.trim()).startsWith(repeated ? term[0] : term);
        });
        if (match >= 0) setMenu({
          ...state, active: (state.active + 1 + match) % state.options.length,
        });
      }
    };
    const blur = (event: FocusEvent) => {
      if (event.target === current.current?.select) close();
    };
    document.addEventListener("pointerdown", pointer, true);
    document.addEventListener("mousedown", mouse, true);
    document.addEventListener("click", click, true);
    // Antes do Escape dos modais: fecha primeiro somente a lista.
    window.addEventListener("keydown", key, true);
    document.addEventListener("blur", blur, true);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    return () => {
      document.removeEventListener("pointerdown", pointer, true);
      document.removeEventListener("mousedown", mouse, true);
      document.removeEventListener("click", click, true);
      window.removeEventListener("keydown", key, true);
      document.removeEventListener("blur", blur, true);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
    };
  }, []);

  const select = menu?.select;
  useLayoutEffect(() => {
    if (!select) return;
    const rect = select.getBoundingClientRect();
    const below = window.innerHeight - rect.bottom - 14;
    const above = rect.top - 14;
    const upwards = below < 180 && above > below;
    const width = Math.min(Math.max(rect.width, 180), window.innerWidth - 16);
    setPosition({
      width,
      left: Math.max(8, Math.min(rect.left, window.innerWidth - width - 8)),
      maxHeight: Math.max(40, Math.min(320, upwards ? above : below)),
      ...(upwards
        ? { bottom: window.innerHeight - rect.top + 6 }
        : { top: rect.bottom + 6 }),
    });
    const attributes = ["aria-expanded", "aria-controls", "aria-activedescendant"];
    const previous = attributes.map((name) => select.getAttribute(name));
    select.setAttribute("aria-expanded", "true");
    select.setAttribute("aria-controls", id);
    const scroll = (event: Event) => {
      if (!list.current?.contains(event.target as Node)) setMenu(null);
    };
    const observer = new MutationObserver(() => {
      if (!select.isConnected || select.matches(":disabled")) setMenu(null);
    });
    observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["disabled"] });
    document.addEventListener("scroll", scroll, true);
    return () => {
      observer.disconnect();
      document.removeEventListener("scroll", scroll, true);
      attributes.forEach((name, index) => {
        if (previous[index] == null) select.removeAttribute(name);
        else select.setAttribute(name, previous[index]!);
      });
    };
  }, [select, id]);

  useLayoutEffect(() => {
    if (!menu) return;
    const activeId = `${id}-${menu.active}`;
    menu.select.setAttribute("aria-activedescendant", activeId);
    document.getElementById(activeId)?.scrollIntoView?.({ block: "nearest" });
  }, [menu, id]);

  if (!menu || !select) return null;
  const label = select.getAttribute("aria-label") ||
    Array.from(select.labels || []).map((label) =>
      label.querySelector("span")?.textContent || label.textContent,
    ).join(" ") || "Opções";

  return createPortal(
    <div
      id={id}
      ref={list}
      className="select-menu"
      role="listbox"
      aria-label={label}
      style={position}
      onPointerDown={(event) => event.preventDefault()}
      onMouseDown={(event) => event.preventDefault()}
    >
      {menu.options.map((option, index) => {
        const group = option.parentElement instanceof HTMLOptGroupElement
          ? option.parentElement : null;
        return (
          <React.Fragment key={index}>
            {group && menu.options[index - 1]?.parentElement !== group && (
              <div className="select-menu-group">{group.label}</div>
            )}
            <div
              id={`${id}-${index}`}
              role="option"
              className="select-menu-option"
              aria-selected={option.selected}
              aria-disabled={!enabled(option)}
              data-active={menu.active === index}
              onPointerMove={() => {
                if (enabled(option) && menu.active !== index) {
                  setMenu({ ...menu, active: index });
                }
              }}
              onClick={() => {
                if (!enabled(option)) return;
                choose(select, option);
                setMenu(null);
              }}
            >
              <span>{option.label}</span>
              {option.selected && <Check size={16} aria-hidden="true" />}
            </div>
          </React.Fragment>
        );
      })}
    </div>,
    document.body,
  );
}

function choose(select: HTMLSelectElement, option: HTMLOptionElement) {
  if (select.value === option.value) return;
  select.value = option.value;
  select.dispatchEvent(new Event("input", { bubbles: true }));
  select.dispatchEvent(new Event("change", { bubbles: true }));
}
