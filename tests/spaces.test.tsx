// @vitest-environment jsdom
import React from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import App from "../src/App";
import {
  SpaceManagerDialog,
  SpaceSelector,
} from "../src/features/spaces/Spaces";
import type { SpaceManagerActions } from "../src/features/spaces/Spaces";
import { SnackbarProvider } from "../src/components/Snackbar";

function renderDialog(props: React.ComponentProps<typeof SpaceManagerDialog>) {
  return render(
    <SnackbarProvider>
      <SpaceManagerDialog {...props} />
    </SnackbarProvider>,
  );
}

const spaceA = {
  id: "11111111-1111-4111-8111-111111111111",
  name: "Família A",
  createdAt: "2026-01-01T10:00:00Z",
  updatedAt: "2026-01-01T10:00:00Z",
};
const spaceB = {
  id: "22222222-2222-4222-8222-222222222222",
  name: "Família B",
  createdAt: "2026-01-02T10:00:00Z",
  updatedAt: "2026-01-02T10:00:00Z",
};

function makeState(name: string, netWorth: number) {
  return {
    name,
    accounts: [],
    transactions: [],
    categories: [],
    members: [],
    goals: [],
    investments: [],
    cards: [],
    recurrences: [],
    importRules: [],
    importBatches: [],
    monthlyHistory: [],
    summary: { netWorth, cash: netWorth, investments: 0, partial: false },
  };
}

let spaces: any[];
let passwords: Record<string, string>;
let activeId: string;
let locked: boolean;
let currentState: any;
let calls: any[] = [];

vi.mock("../src/api", () => ({
  call: async (command: string, args: any) => {
    calls.push({ command, args });
    const payload = () => ({
      spaces: structuredClone(spaces),
      activeId,
    });
    if (command === "status") {
      return {
        exists: spaces.length > 0,
        locked,
        activeSpaceId: activeId || null,
        spaceCount: spaces.length,
      };
    }
    if (command === "spaces_list") return payload();
    if (command === "space_unlock" || command === "unlock") {
      const id = command === "space_unlock" ? args.id : activeId;
      if (passwords[id] !== args.password) throw Error("Senha incorreta ou arquivo inválido.");
      activeId = id;
      locked = false;
      const space = spaces.find((s) => s.id === id);
      currentState = makeState(space.name, id === spaceA.id ? 11100 : 22200);
      return structuredClone(currentState);
    }
    if (command === "space_select") {
      if (!spaces.some((s) => s.id === args.id)) throw Error("Espaço não encontrado.");
      activeId = args.id;
      locked = true;
      return payload();
    }
    if (command === "space_create") {
      const entry = {
        id: "33333333-3333-4333-8333-333333333333",
        name: args.name,
        createdAt: "2026-01-03T10:00:00Z",
        updatedAt: "2026-01-03T10:00:00Z",
      };
      spaces = [...spaces, entry];
      passwords[entry.id] = args.password;
      activeId = entry.id;
      locked = false;
      currentState = makeState(args.name, 33300);
      return structuredClone(currentState);
    }
    if (command === "space_rename") {
      const entry = spaces.find((s) => s.id === args.id);
      if (!entry) throw Error("Espaço não encontrado.");
      entry.name = args.name;
      return structuredClone(entry);
    }
    if (command === "space_delete") {
      const entry = spaces.find((s) => s.id === args.id);
      if (!entry) throw Error("Espaço não encontrado.");
      if (args.confirmation !== entry.name) {
        throw Error("Digite o nome do espaço exatamente para confirmar a exclusão.");
      }
      if (passwords[args.id] !== args.password) {
        throw Error("Senha incorreta ou arquivo inválido.");
      }
      const wasActive = activeId === args.id;
      spaces = spaces.filter((s) => s.id !== args.id);
      if (wasActive) {
        activeId = spaces[0]?.id ?? "";
        locked = true;
      }
      return { id: args.id, deleted: true, wasActive, activeId: activeId || null };
    }
    if (command === "space_export_backup") return true;
    if (command === "space_import_backup") {
      if (args.password !== "senha-do-backup") {
        throw Error("Senha incorreta ou arquivo inválido.");
      }
      const entry = {
        id: "44444444-4444-4444-8444-444444444444",
        name: args.name,
        createdAt: "2026-01-04T10:00:00Z",
        updatedAt: "2026-01-04T10:00:00Z",
      };
      spaces = [...spaces, entry];
      passwords[entry.id] = args.password;
      activeId = entry.id;
      locked = true;
      return { ...structuredClone(entry), cancelled: false };
    }
    if (command === "lock") {
      locked = true;
      return;
    }
    if (command === "execute") return structuredClone(currentState);
  },
}));
vi.mock("../src/features/Evolution", () => ({ default: () => null }));

beforeEach(() => {
  localStorage.clear();
  spaces = [structuredClone(spaceA), structuredClone(spaceB)];
  passwords = { [spaceA.id]: "senha-da-a-123", [spaceB.id]: "senha-da-b-123" };
  activeId = spaceA.id;
  locked = true;
  currentState = makeState("Família A", 11100);
  calls = [];
});
afterEach(() => cleanup());

const dialogActions = (): SpaceManagerActions & {
  calls: Array<[string, ...unknown[]]>;
} => {
  const record: Array<[string, ...unknown[]]> = [];
  return {
    calls: record,
    onCreate: async (name, password) => void record.push(["create", name, password]),
    onSelect: async (id) => void record.push(["select", id]),
    onRename: async (id, name) => void record.push(["rename", id, name]),
    onDelete: async (id, password, confirmation) =>
      void record.push(["delete", id, password, confirmation]),
    onExport: async (id) => void record.push(["export", id]),
    onImport: async (name, password) => void record.push(["import", name, password]),
  };
};

describe("SpaceSelector", () => {
  it("lista os espaços e avisa a troca", async () => {
    const u = userEvent.setup();
    const onChange = vi.fn();
    render(
      <SpaceSelector
        spaces={[spaceA, spaceB]}
        value={spaceA.id}
        onChange={onChange}
      />,
    );
    const select = screen.getByLabelText("Espaço financeiro");
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual([
      "Família A",
      "Família B",
    ]);
    await u.selectOptions(select, spaceB.id);
    expect(onChange).toHaveBeenCalledWith(spaceB.id);
  });
});

describe("SpaceManagerDialog", () => {
  it("cria espaço validando a senha localmente antes de chamar a ação", async () => {
    const u = userEvent.setup();
    const actions = dialogActions();
    renderDialog({
      spaces: [spaceA],
      activeId: spaceA.id,
      actions,
      onClose: () => {},
    });
    await u.type(screen.getByLabelText("Nome do novo espaço"), "Família C");
    await u.type(screen.getByLabelText("Senha mestra do novo espaço"), "curta");
    await u.click(screen.getByRole("button", { name: "Criar espaço" }));
    expect(await screen.findByText(/pelo menos 10 caracteres/)).toBeTruthy();
    expect(actions.calls).toEqual([]);
    await u.clear(screen.getByLabelText("Senha mestra do novo espaço"));
    await u.type(screen.getByLabelText("Senha mestra do novo espaço"), "senha-longa-123");
    await u.click(screen.getByRole("button", { name: "Criar espaço" }));
    await waitFor(() => expect(actions.calls.length).toBe(1));
    expect(actions.calls[0]).toEqual(["create", "Família C", "senha-longa-123"]);
    expect(await screen.findByText("Novo espaço criado e aberto.")).toBeTruthy();
  });

  it("renomeia só pelo formulário e mantém o botão Abrir apenas para inativos", async () => {
    const u = userEvent.setup();
    const actions = dialogActions();
    renderDialog({
      spaces: [spaceA, spaceB],
      activeId: spaceA.id,
      actions,
      onClose: () => {},
    });
    expect(screen.getByText("Atual")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Abrir espaço Família A" })).toBeNull();
    await u.click(screen.getByRole("button", { name: "Abrir espaço Família B" }));
    await waitFor(() => expect(actions.calls).toEqual([["select", spaceB.id]]));
    expect(
      await screen.findByText("Espaço selecionado. Desbloqueie com a senha dele."),
    ).toBeTruthy();
    await u.click(screen.getByRole("button", { name: "Fechar notificação" }));

    await u.click(screen.getByRole("button", { name: "Renomear espaço Família B" }));
    const input = screen.getByLabelText("Novo nome do espaço");
    await u.clear(input);
    await u.type(input, "Família B Nova");
    await u.click(screen.getByRole("button", { name: "Salvar nome" }));
    await waitFor(() =>
      expect(actions.calls).toContainEqual(["rename", spaceB.id, "Família B Nova"]),
    );
    expect(await screen.findByText("Espaço renomeado.")).toBeTruthy();
  });

  it("exclusão exige nome exato digitado e senha antes de habilitar", async () => {
    const u = userEvent.setup();
    const actions = dialogActions();
    renderDialog({
      spaces: [spaceA, spaceB],
      activeId: spaceA.id,
      actions,
      onClose: () => {},
    });
    await u.click(screen.getByRole("button", { name: "Excluir espaço Família B" }));
    expect(screen.getByText(/Faça um backup antes/)).toBeTruthy();
    const confirmButton = screen.getByRole("button", {
      name: "Excluir espaço definitivamente",
    }) as HTMLButtonElement;
    expect(confirmButton.disabled).toBe(true);

    await u.type(
      screen.getByLabelText("Digite o nome do espaço para confirmar"),
      "familia b",
    );
    await u.type(screen.getByLabelText("Senha mestra do espaço"), "senha-da-b-123");
    expect(confirmButton.disabled).toBe(true);

    await u.clear(screen.getByLabelText("Digite o nome do espaço para confirmar"));
    await u.type(
      screen.getByLabelText("Digite o nome do espaço para confirmar"),
      "Família B",
    );
    expect(confirmButton.disabled).toBe(false);
    await u.click(confirmButton);
    await waitFor(() =>
      expect(actions.calls).toContainEqual([
        "delete",
        spaceB.id,
        "senha-da-b-123",
        "Família B",
      ]),
    );
    expect(
      await screen.findByText("Espaço excluído definitivamente."),
    ).toBeTruthy();
  });

  it("exporta backup por espaço e importa backup com nome e senha", async () => {
    const u = userEvent.setup();
    const actions = dialogActions();
    renderDialog({
      spaces: [spaceA, spaceB],
      activeId: spaceA.id,
      actions,
      onClose: () => {},
    });
    await u.click(
      screen.getByRole("button", { name: "Exportar backup do espaço Família B" }),
    );
    await waitFor(() => expect(actions.calls).toEqual([["export", spaceB.id]]));
    expect(
      await screen.findByText(
        "Backup do espaço exportado. Guarde o arquivo em local seguro.",
      ),
    ).toBeTruthy();
    await u.click(screen.getByRole("button", { name: "Fechar notificação" }));

    await u.type(screen.getByLabelText("Nome do espaço importado"), "Cópia antiga");
    await u.type(screen.getByLabelText("Senha do backup"), "senha-do-backup");
    await u.click(screen.getByRole("button", { name: "Importar backup" }));
    await waitFor(() =>
      expect(actions.calls).toContainEqual(["import", "Cópia antiga", "senha-do-backup"]),
    );
    expect(
      await screen.findByText(
        "Backup importado como novo espaço. Desbloqueie-o com a senha do backup.",
      ),
    ).toBeTruthy();
  });
});

describe("App com múltiplos espaços", () => {
  async function unlockFirstSpace(u: ReturnType<typeof userEvent.setup>) {
    render(<App />);
    await screen.findByText("Bem-vindo de volta");
    // O seletor traz os dois espaços; o ativo (A) vem selecionado.
    expect(screen.getByLabelText("Espaço financeiro")).toBeTruthy();
    await u.type(screen.getByLabelText("Senha mestra"), "senha-da-a-123");
    await u.click(screen.getByRole("button", { name: "Desbloquear" }));
    await screen.findByText("Patrimônio estimado");
  }

  it("desbloqueia o espaçoB selecionado na tela de bloqueio, sem misturar dados", async () => {
    const u = userEvent.setup();
    render(<App />);
    await screen.findByText("Bem-vindo de volta");
    await u.selectOptions(screen.getByLabelText("Espaço financeiro"), spaceB.id);
    await u.type(screen.getByLabelText("Senha mestra"), "senha-da-b-123");
    await u.click(screen.getByRole("button", { name: "Desbloquear" }));
    await screen.findByText("Patrimônio estimado");
    expect(calls).toContainEqual({
      command: "space_unlock",
      args: { id: spaceB.id, password: "senha-da-b-123" },
    });
    // O cabeçalho mostra o nome do espaço B (não o de A).
    expect(screen.getAllByText("Família B").length).toBeGreaterThan(0);
    expect(screen.queryByText("Família A")).toBeNull();
  });

  it("trocar de espaço no cabeçalho bloqueia o atual e volta ao bloqueio", async () => {
    const u = await userEvent.setup();
    await unlockFirstSpace(u);
    await u.click(
      screen.getByRole("button", { name: "Gerenciar espaços financeiros" }),
    );
    await screen.findByText(/Um espaço aberto por vez/);
    await u.click(screen.getByRole("button", { name: "Abrir espaço Família B" }));
    await screen.findByText("Bem-vindo de volta");
    expect(calls).toContainEqual({
      command: "space_select",
      args: { id: spaceB.id },
    });
    // Estado visual do espaço A foi limpo; o seletor já aponta para B.
    expect(screen.queryByText("Patrimônio estimado")).toBeNull();
    expect(
      (screen.getByLabelText("Espaço financeiro") as HTMLSelectElement).value,
    ).toBe(spaceB.id);
    await u.type(screen.getByLabelText("Senha mestra"), "senha-da-b-123");
    await u.click(screen.getByRole("button", { name: "Desbloquear" }));
    await screen.findByText("Patrimônio estimado");
    expect(screen.getAllByText("Família B").length).toBeGreaterThan(0);
  });

  it("cria um novo espaço pelo gerenciador e o abre", async () => {
    const u = await userEvent.setup();
    await unlockFirstSpace(u);
    await u.click(
      screen.getByRole("button", { name: "Gerenciar espaços financeiros" }),
    );
    await screen.findByText(/Um espaço aberto por vez/);
    await u.type(screen.getByLabelText("Nome do novo espaço"), "Família C");
    await u.type(
      screen.getByLabelText("Senha mestra do novo espaço"),
      "senha-da-c-123",
    );
    await u.click(screen.getByRole("button", { name: "Criar espaço" }));
    await waitFor(() =>
      expect(calls).toContainEqual({
        command: "space_create",
        args: { name: "Família C", password: "senha-da-c-123" },
      }),
    );
    await waitFor(() =>
      expect(screen.queryByText(/Um espaço aberto por vez/)).toBeNull(),
    );
    await screen.findByText("Patrimônio estimado");
    expect(screen.getAllByText("Família C").length).toBeGreaterThan(0);
  });

  it("exclusão com senha errada mostra o erro do backend e mantém o espaço", async () => {
    const u = await userEvent.setup();
    await unlockFirstSpace(u);
    await u.click(
      screen.getByRole("button", { name: "Gerenciar espaços financeiros" }),
    );
    await screen.findByText(/Um espaço aberto por vez/);
    await u.click(screen.getByRole("button", { name: "Excluir espaço Família B" }));
    await u.type(
      screen.getByLabelText("Digite o nome do espaço para confirmar"),
      "Família B",
    );
    await u.type(screen.getByLabelText("Senha mestra do espaço"), "senha-errada-123");
    await u.click(
      screen.getByRole("button", { name: "Excluir espaço definitivamente" }),
    );
    expect(await screen.findByText(/Senha incorreta/)).toBeTruthy();
    // B continua na lista: a exclusão não aconteceu.
    expect(screen.getByText("Família B")).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Abrir espaço Família B" }),
    ).toBeTruthy();
  });

  it("importa um backup como espaço novo selecionado e bloqueado", async () => {
    const u = await userEvent.setup();
    await unlockFirstSpace(u);
    await u.click(
      screen.getByRole("button", { name: "Gerenciar espaços financeiros" }),
    );
    await screen.findByText(/Um espaço aberto por vez/);
    await u.type(screen.getByLabelText("Nome do espaço importado"), "Cópia antiga");
    await u.type(screen.getByLabelText("Senha do backup"), "senha-do-backup");
    await u.click(screen.getByRole("button", { name: "Importar backup" }));
    await screen.findByText("Bem-vindo de volta");
    expect(calls).toContainEqual({
      command: "space_import_backup",
      args: { name: "Cópia antiga", password: "senha-do-backup" },
    });
    const select = screen.getByLabelText("Espaço financeiro") as HTMLSelectElement;
    expect(
      within(select)
        .getAllByRole("option")
        .some((option) => option.textContent === "Cópia antiga"),
    ).toBe(true);
    expect(screen.queryByText("Patrimônio estimado")).toBeNull();
  });
});
