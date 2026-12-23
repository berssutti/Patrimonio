import { normalizeCurrencyCode } from "../currency";
import { cents } from "../values";

type Field = {
  key: string;
  label: string;
  type?: string;
  options?: [string, string][];
  collection?: string;
};

type RecordSpec = {
  collection: string;
  singular: string;
  feminine: boolean;
  emptyTitle: string;
  emptyCopy: string;
  fields: Field[];
};

const visibilityField: Field = {
  key: "visibility",
  label: "Visibilidade",
  options: [
    ["joint", "Conjunta (todos gerenciam)"],
    ["shared", "Compartilhada (somente leitura)"],
    ["aggregate", "Agregada (somente totais)"],
    ["private", "Privada (somente titular)"],
  ],
};

export const specs: Record<string, RecordSpec | undefined> = {
  Contas: {
    collection: "accounts",
    singular: "conta",
    feminine: true,
    emptyTitle: "Nenhuma conta cadastrada",
    emptyCopy:
      "Cadastre sua primeira conta para acompanhar saldos e movimentações.",
    fields: [
      { key: "name", label: "Nome da conta" },
      {
        key: "type",
        label: "Tipo",
        options: [
          ["checking", "Conta corrente"],
          ["savings", "Poupança"],
          ["cash", "Carteira"],
          ["payment", "Conta de pagamento"],
          ["international", "Conta internacional"],
          ["brokerage", "Conta de corretora"],
          ["crypto", "Carteira de criptoativos"],
          ["pension", "Conta de previdência"],
          ["other", "Outra"],
          ["credit", "Cartão de crédito"],
          ["loan", "Financiamento / empréstimo"],
        ],
      },
      {
        key: "currency",
        label: "Moeda",
        options: [
          ["BRL", "BRL"],
          ["USD", "USD"],
          ["EUR", "EUR"],
          ["GBP", "GBP"],
        ],
      },
      { key: "initialBalance", label: "Saldo inicial", type: "money" },
      // Campos exclusivos do financiamento/empréstimo (Fase 3.3); só aparecem
      // quando o tipo é `loan`. A taxa é digitada em % e gravada em bps.
      { key: "loanPrincipal", label: "Valor principal", type: "money" },
      {
        key: "loanAnnualRatePercent",
        label: "Taxa anual (% ao ano)",
        type: "percent",
      },
      { key: "loanTermMonths", label: "Prazo (meses)", type: "number" },
      {
        key: "loanSystem",
        label: "Sistema de amortização",
        options: [
          ["price", "PRICE (parcelas constantes)"],
          ["sac", "SAC (amortização constante)"],
        ],
      },
      { key: "loanStartDate", label: "Data de início", type: "date" },
      { key: "loanDueDay", label: "Dia de vencimento", type: "number" },
      {
        key: "loanLiabilityId",
        label: "Passivo manual vinculado",
        collection: "assets",
      },
      { key: "institution", label: "Instituição financeira" },
      { key: "externalAccountId", label: "Identificador externo" },
      // Fase 3.2: seleção múltipla de titulares (`memberIds[]`).
      {
        key: "memberIds",
        label: "Titulares",
        type: "multiMembers",
        collection: "members",
      },
      visibilityField,
    ],
  },
  Transações: {
    collection: "transactions",
    singular: "transação",
    feminine: true,
    emptyTitle: "Nenhuma transação registrada",
    emptyCopy: "Registre sua primeira movimentação para começar.",
    fields: [
      { key: "description", label: "Descrição" },
      {
        key: "kind",
        label: "Tipo",
        options: [
          ["expense", "Despesa"],
          ["income", "Receita"],
          ["transfer", "Transferência"],
        ],
      },
      { key: "amount", label: "Valor", type: "money" },
      { key: "date", label: "Data", type: "date" },
      {
        key: "status",
        label: "Situação",
        options: [
          ["realized", "Realizada"],
          ["planned", "Prevista"],
        ],
      },
      { key: "accountId", label: "Conta", collection: "accounts" },
      {
        key: "destinationAccountId",
        label: "Conta de destino (transferências)",
        collection: "accounts",
      },
      { key: "categoryId", label: "Categoria", collection: "categories" },
      // Fase 3.2: em conta com múltiplos titulares, quem pagou/recebeu precisa
      // ser informado; sem isso o lançamento fica não atribuído.
      { key: "memberId", label: "Quem pagou", collection: "members" },
      // Fase 3.4: seleção múltipla de tags (`tagIds[]`).
      { key: "tagIds", label: "Tags", type: "multiTags", collection: "tags" },
    ],
  },
  Cartões: {
    collection: "cards",
    singular: "cartão",
    feminine: false,
    emptyTitle: "Nenhum cartão cadastrado",
    emptyCopy:
      "Cadastre um cartão para acompanhar compras, faturas e pagamentos.",
    fields: [
      { key: "name", label: "Nome do cartão" },
      {
        key: "accountId",
        label: "Conta de crédito vinculada",
        collection: "accounts",
      },
      { key: "limit", label: "Limite", type: "money" },
      { key: "closingDay", label: "Dia de fechamento", type: "number" },
      { key: "dueDay", label: "Dia de vencimento", type: "number" },
      visibilityField,
    ],
  },
  Categorias: {
    collection: "categories",
    singular: "categoria",
    feminine: true,
    emptyTitle: "Nenhuma categoria cadastrada",
    emptyCopy: "Crie categorias para organizar receitas e despesas.",
    fields: [
      { key: "name", label: "Nome" },
      {
        key: "parentCategoryId",
        label: "Categoria superior",
        collection: "categories",
      },
      {
        key: "kind",
        label: "Tipo",
        options: [
          ["expense", "Despesa"],
          ["income", "Receita"],
        ],
      },
    ],
  },
  Recorrências: {
    collection: "recurrences",
    singular: "recorrência",
    feminine: true,
    emptyTitle: "Nenhuma recorrência cadastrada",
    emptyCopy:
      "Cadastre despesas ou receitas que se repetem ao longo do tempo.",
    fields: [
      { key: "description", label: "Descrição" },
      {
        key: "kind",
        label: "Tipo",
        options: [
          ["expense", "Despesa"],
          ["income", "Receita"],
        ],
      },
      { key: "amount", label: "Valor", type: "money" },
      { key: "date", label: "Próxima data", type: "date" },
      {
        key: "frequency",
        label: "Frequência",
        options: [
          ["weekly", "Semanal"],
          ["monthly", "Mensal"],
          ["annual", "Anual"],
        ],
      },
      { key: "accountId", label: "Conta", collection: "accounts" },
      visibilityField,
    ],
  },
};

export function recordLabel({ singular }: RecordSpec) {
  return singular.charAt(0).toUpperCase() + singular.slice(1);
}

function uniqueIds(values: unknown[]): string[] {
  const ids = values.filter(
    (v): v is string => typeof v === "string" && v !== "",
  );
  return [...new Set(ids)];
}

export function prepareRecord(spec: RecordSpec, form: Record<string, unknown>) {
  const item = { ...form };
  for (const f of spec.fields) {
    if (f.type === "money") item[f.key] = cents(String(item[f.key] ?? "0"));
    else if (f.type === "number") item[f.key] = Number(item[f.key] || 0);
  }
  if (spec.collection === "accounts") {
    item.currency = normalizeCurrencyCode(item.currency) || "BRL";
    // `memberId` mantém o primeiro titular para clientes antigos.
    const holderIds: string[] = Array.isArray(item.memberIds)
      ? uniqueIds(item.memberIds)
      : item.memberId
        ? [String(item.memberId)]
        : [];
    item.memberIds = holderIds;
    if (holderIds.length) item.memberId = holderIds[0];
    else delete item.memberId;
    // Campos derivados do backend nunca voltam gravados na conta.
    for (const derived of [
      "outstandingBalance",
      "outstandingBrl",
      "paidInstallments",
      "totalInstallments",
      "nextDueDate",
      "nextPaymentAmount",
      "nextPaymentNumber",
      "finalDueDate",
      "settled",
      "loanSchedule",
    ])
      delete item[derived];
    if (item.type === "loan") {
      // A taxa digitada em % é gravada em pontos-base inteiros.
      const percent = Number(item.loanAnnualRatePercent ?? 0);
      item.loanAnnualRateBps = Number.isFinite(percent)
        ? Math.round(percent * 100)
        : 0;
      delete item.loanAnnualRatePercent;
      item.initialBalance = 0;
      if (!item.loanLiabilityId) delete item.loanLiabilityId;
    } else {
      for (const loanField of [
        "loanPrincipal",
        "loanAnnualRatePercent",
        "loanAnnualRateBps",
        "loanTermMonths",
        "loanSystem",
        "loanStartDate",
        "loanDueDay",
        "loanLiabilityId",
      ])
        delete item[loanField];
    }
  }
  if (spec.collection === "transactions") {
    if (item.kind !== "transfer") delete item.destinationAccountId;
    if (!item.memberId) delete item.memberId;
    item.tagIds = Array.isArray(item.tagIds) ? uniqueIds(item.tagIds) : [];
  }
  return item;
}
