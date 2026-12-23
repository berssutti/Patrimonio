//! Central de integridade financeira (release 0.12.0 — plano 1.0).
//!
//! Verificação **determinística e somente leitura** do documento da família
//! contra o livro-razão persistido e contra as regras de referência do
//! domínio. Não corrige nem grava nada: apenas relata erros (violações que o
//! domínio não aceitaria) e avisos (suspeitas/qualidade de dados que precisam
//! de conferência humana, como duplicatas aparentes ou cotações antigas).
//!
//! A consulta é restrita a perfis administradores (proprietário/`manageUsers`
//! ou modo legado), aplicada em `Vault::integrity_check_for`, porque lê o
//! documento completo (sem redação) e pode citar ids de contas/investimentos.
//!
//! Checks:
//! - `ledger`: livro-razão equilibrado e saldos conferentes em centavos
//!   (`ledger::status`), sem partida órfã ou lançamento sem partidas;
//! - `references`: transações, contas, cartões, investimentos, objetivos,
//!   orçamentos, recorrências, lotes, avaliações e aportes apontando para
//!   registros existentes;
//! - `transfers`: transferências com destino existente, diferente da origem
//!   e na mesma moeda;
//! - `invoices`: pagamentos com `invoiceKey` válido (`cartão:AAAA-MM`),
//!   tipo `transfer` e conta de destino igual à conta do cartão;
//! - `duplicates`: grupos de movimentações realizadas com mesma conta, data,
//!   tipo, valor e descrição normalizada (aviso, nunca erro);
//! - `prices`: investimentos com quantidade e símbolo cuja última cotação
//!   (tabela `prices` ou campo de preço do próprio investimento) tem mais de
//!   90 dias ou não existe (aviso).

use chrono::{Duration, NaiveDate};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

type Result<T> = std::result::Result<T, String>;

const MAX_ISSUES: usize = 80;
const MAX_PER_CATEGORY: usize = 8;
const STALE_PRICE_DAYS: i64 = 90;

fn arr<'a>(state: &'a Value, name: &str) -> &'a [Value] {
    state[name].as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

fn ids_of(state: &Value, collection: &str) -> HashSet<String> {
    arr(state, collection)
        .iter()
        .map(|item| text(item, "id"))
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect()
}

fn name_of<'a>(map: &'a HashMap<String, String>, id: &'a str) -> &'a str {
    map.get(id).map(String::as_str).unwrap_or(id)
}

fn normalize_text(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

struct Collector {
    issues: Vec<Value>,
    total_issues: usize,
    errors: u64,
    warnings: u64,
    counts: BTreeMap<&'static str, u64>,
    per_category: BTreeMap<&'static str, usize>,
    categories_with_errors: HashSet<&'static str>,
}

impl Collector {
    fn new() -> Self {
        Self {
            issues: Vec::new(),
            total_issues: 0,
            errors: 0,
            warnings: 0,
            counts: BTreeMap::new(),
            per_category: BTreeMap::new(),
            categories_with_errors: HashSet::new(),
        }
    }

    fn push(
        &mut self,
        category: &'static str,
        severity: &'static str,
        title: &str,
        description: String,
        collection: &str,
        entity_id: &str,
    ) {
        self.total_issues += 1;
        *self.counts.entry(category).or_default() += 1;
        if severity == "error" {
            self.errors += 1;
            self.categories_with_errors.insert(category);
        } else {
            self.warnings += 1;
        }
        let recorded = self.per_category.entry(category).or_default();
        if *recorded >= MAX_PER_CATEGORY || self.issues.len() >= MAX_ISSUES {
            return;
        }
        *recorded += 1;
        let id = format!("{category}:{}", self.total_issues);
        self.issues.push(json!({
            "id": id,
            "category": category,
            "severity": severity,
            "title": title,
            "description": description,
            "collection": collection,
            "entityId": entity_id,
        }));
    }

    fn count(&self, category: &str) -> u64 {
        self.counts.get(category).copied().unwrap_or(0)
    }
}

fn push_missing_reference(
    collector: &mut Collector,
    category: &'static str,
    severity: &'static str,
    collection: &'static str,
    item_id: &str,
    field: &str,
    target: &str,
    target_name: &str,
) {
    collector.push(
        category,
        severity,
        "Referência inexistente",
        format!(
            "O campo {field} de {collection}/{item_id} aponta para {target_name} inexistente ({target})."
        ),
        collection,
        item_id,
    );
}

fn check_transfers(document: &Value, collector: &mut Collector) {
    let accounts: HashMap<&str, &Value> = arr(document, "accounts")
        .iter()
        .map(|account| (text(account, "id"), account))
        .collect();
    for tx in arr(document, "transactions") {
        if text(tx, "kind") != "transfer" {
            continue;
        }
        let tx_id = text(tx, "id");
        let from = text(tx, "accountId");
        let to = text(tx, "destinationAccountId");
        if to.is_empty() {
            collector.push(
                "transfers",
                "error",
                "Transferência sem conta de destino",
                format!("A transferência {tx_id} não informa a conta de destino."),
                "transactions",
                tx_id,
            );
            continue;
        }
        if to == from {
            collector.push(
                "transfers",
                "error",
                "Transferência para a mesma conta",
                format!("A transferência {tx_id} tem origem e destino iguais ({from})."),
                "transactions",
                tx_id,
            );
            continue;
        }
        let Some(target) = accounts.get(to) else {
            collector.push(
                "transfers",
                "error",
                "Transferência para conta inexistente",
                format!("A transferência {tx_id} aponta para a conta {to}, que não existe."),
                "transactions",
                tx_id,
            );
            continue;
        };
        if let Some(source) = accounts.get(from) {
            let source_currency = text(source, "currency");
            let target_currency = text(target, "currency");
            let source_currency = if source_currency.is_empty() { "BRL" } else { source_currency };
            let target_currency = if target_currency.is_empty() { "BRL" } else { target_currency };
            if source_currency != target_currency {
                collector.push(
                    "transfers",
                    "error",
                    "Transferência entre moedas diferentes",
                    format!(
                        "A transferência {tx_id} sai de {from} ({source_currency}) para {to} ({target_currency}); o domínio exige a mesma moeda."
                    ),
                    "transactions",
                    tx_id,
                );
            }
        }
    }
}

fn check_invoices(document: &Value, collector: &mut Collector) {
    let cards: HashMap<&str, &Value> = arr(document, "cards")
        .iter()
        .map(|card| (text(card, "id"), card))
        .collect();
    for tx in arr(document, "transactions") {
        let key = tx["invoiceKey"].as_str().unwrap_or("");
        if key.is_empty() {
            continue;
        }
        let tx_id = text(tx, "id");
        let Some((card_id, month)) = key.split_once(':') else {
            collector.push(
                "invoices",
                "error",
                "Pagamento de fatura inválido",
                format!("A movimentação {tx_id} tem invoiceKey fora do formato cartão:AAAA-MM ({key})."),
                "transactions",
                tx_id,
            );
            continue;
        };
        if month.len() != 7 || month.as_bytes().get(4) != Some(&b'-') {
            collector.push(
                "invoices",
                "error",
                "Mês de fatura inválido",
                format!("A movimentação {tx_id} referencia o mês inválido {month} na fatura {key}."),
                "transactions",
                tx_id,
            );
        }
        let Some(card) = cards.get(card_id) else {
            collector.push(
                "invoices",
                "warning",
                "Fatura de cartão inexistente",
                format!("A movimentação {tx_id} referencia a fatura {key}, mas o cartão {card_id} não existe."),
                "transactions",
                tx_id,
            );
            continue;
        };
        if text(tx, "kind") != "transfer" {
            collector.push(
                "invoices",
                "error",
                "Pagamento de fatura com tipo inválido",
                format!("A movimentação {tx_id} referencia a fatura {key} mas não é uma transferência."),
                "transactions",
                tx_id,
            );
        }
        if text(tx, "destinationAccountId") != text(card, "accountId") {
            collector.push(
                "invoices",
                "error",
                "Pagamento de fatura em conta divergente",
                format!(
                    "A movimentação {tx_id} paga a fatura {key} para a conta {}, mas o cartão está vinculado à conta {}.",
                    text(tx, "destinationAccountId"),
                    text(card, "accountId")
                ),
                "transactions",
                tx_id,
            );
        }
    }
}

fn check_references(document: &Value, collector: &mut Collector) {
    let accounts = ids_of(document, "accounts");
    let categories = ids_of(document, "categories");
    let cards = ids_of(document, "cards");
    let investments = ids_of(document, "investments");
    let goals = ids_of(document, "goals");
    let members = ids_of(document, "members");
    let tags = ids_of(document, "tags");
    let transactions = ids_of(document, "transactions");
    let card_accounts: HashMap<&str, &str> = arr(document, "cards")
        .iter()
        .map(|card| (text(card, "id"), text(card, "accountId")))
        .collect();
    let account_names: HashMap<String, String> = arr(document, "accounts")
        .iter()
        .map(|account| (text(account, "id").to_owned(), text(account, "name").to_owned()))
        .collect();

    for tx in arr(document, "transactions") {
        let tx_id = text(tx, "id");
        let account = text(tx, "accountId");
        if !accounts.contains(account) {
            collector.push(
                "references",
                "error",
                "Movimentação em conta inexistente",
                format!(
                    "A movimentação {tx_id} aponta para a conta {} ({account}), que não existe.",
                    name_of(&account_names, account)
                ),
                "transactions",
                tx_id,
            );
        }
        let category = text(tx, "categoryId");
        if !category.is_empty() && !categories.contains(category) {
            push_missing_reference(
                collector,
                "references",
                "error",
                "transactions",
                tx_id,
                "categoryId",
                category,
                "categoria",
            );
        }
        let card = text(tx, "cardId");
        if !card.is_empty() && !cards.contains(card) {
            push_missing_reference(
                collector,
                "references",
                "warning",
                "transactions",
                tx_id,
                "cardId",
                card,
                "cartão",
            );
        }
        if !card.is_empty() && card_accounts.get(card).is_some_and(|owner| *owner != account) {
            collector.push(
                "references",
                "warning",
                "Cartão de outra conta",
                format!(
                    "A movimentação {tx_id} usa o cartão {card}, que pertence a outra conta ({}), não a {account}.",
                    card_accounts.get(card).copied().unwrap_or("")
                ),
                "transactions",
                tx_id,
            );
        }
        let investment = text(tx, "investmentId");
        if text(tx, "kind").starts_with("investment_")
            && (investment.is_empty() || !investments.contains(investment))
        {
            push_missing_reference(
                collector,
                "references",
                "error",
                "transactions",
                tx_id,
                "investmentId",
                investment,
                "investimento",
            );
        }
        let refund_of = text(tx, "refundOf");
        if !refund_of.is_empty() && !transactions.contains(refund_of) {
            push_missing_reference(
                collector,
                "references",
                "warning",
                "transactions",
                tx_id,
                "refundOf",
                refund_of,
                "movimentação original do estorno",
            );
        }
        let member = text(tx, "memberId");
        if !member.is_empty() && !members.contains(member) {
            push_missing_reference(
                collector,
                "references",
                "warning",
                "transactions",
                tx_id,
                "memberId",
                member,
                "integrante",
            );
        }
        for tag in tx["tagIds"].as_array().into_iter().flatten() {
            if let Some(tag) = tag.as_str().filter(|tag| !tag.is_empty()) {
                if !tags.contains(tag) {
                    collector.push(
                        "references",
                        "warning",
                        "Tag inexistente em movimentação",
                        format!("A movimentação {tx_id} referencia a tag {tag}, que não existe."),
                        "transactions",
                        tx_id,
                    );
                }
            }
        }
    }

    for account in arr(document, "accounts") {
        let account_id = text(account, "id");
        let mut holders: Vec<&str> = account["memberIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let legacy = text(account, "memberId");
        if holders.is_empty() && !legacy.is_empty() {
            holders.push(legacy);
        }
        for member in holders {
            if !member.is_empty() && !members.contains(member) {
                push_missing_reference(
                    collector,
                    "references",
                    "warning",
                    "accounts",
                    account_id,
                    "memberIds",
                    member,
                    "integrante",
                );
            }
        }
    }

    for card in arr(document, "cards") {
        let card_id = text(card, "id");
        let account = text(card, "accountId");
        if !accounts.contains(account) {
            push_missing_reference(
                collector,
                "references",
                "error",
                "cards",
                card_id,
                "accountId",
                account,
                "conta do cartão",
            );
        }
    }

    for investment in arr(document, "investments") {
        let investment_id = text(investment, "id");
        for (field, table, target_name, severity) in [
            ("accountId", &accounts, "conta", "error"),
            ("goalId", &goals, "objetivo", "warning"),
            ("memberId", &members, "integrante", "warning"),
        ] {
            let reference = text(investment, field);
            if !reference.is_empty() && !table.contains(reference) {
                push_missing_reference(
                    collector,
                    "references",
                    severity,
                    "investments",
                    investment_id,
                    field,
                    reference,
                    target_name,
                );
            }
        }
    }

    for goal in arr(document, "goals") {
        let goal_id = text(goal, "id");
        for (field, table, target_name) in [
            ("accountId", &accounts, "conta"),
            ("memberId", &members, "integrante"),
        ] {
            let reference = text(goal, field);
            if !reference.is_empty() && !table.contains(reference) {
                push_missing_reference(
                    collector,
                    "references",
                    if field == "accountId" { "error" } else { "warning" },
                    "goals",
                    goal_id,
                    field,
                    reference,
                    target_name,
                );
            }
        }
    }

    for budget in arr(document, "budgets") {
        let budget_id = text(budget, "id");
        for (field, table, target_name) in [
            ("categoryId", &categories, "categoria"),
            ("memberId", &members, "integrante"),
        ] {
            let reference = text(budget, field);
            if !reference.is_empty() && !table.contains(reference) {
                push_missing_reference(
                    collector,
                    "references",
                    "warning",
                    "budgets",
                    budget_id,
                    field,
                    reference,
                    target_name,
                );
            }
        }
    }

    for recurrence in arr(document, "recurrences") {
        let recurrence_id = text(recurrence, "id");
        for (field, table, target_name) in [
            ("accountId", &accounts, "conta"),
            ("destinationAccountId", &accounts, "conta de destino"),
            ("categoryId", &categories, "categoria"),
        ] {
            let reference = text(recurrence, field);
            if !reference.is_empty() && !table.contains(reference) {
                push_missing_reference(
                    collector,
                    "references",
                    "warning",
                    "recurrences",
                    recurrence_id,
                    field,
                    reference,
                    target_name,
                );
            }
        }
    }

    for batch in arr(document, "importBatches") {
        let batch_id = text(batch, "id");
        let account = text(batch, "accountId");
        if !account.is_empty() && !accounts.contains(account) {
            push_missing_reference(
                collector,
                "references",
                "warning",
                "importBatches",
                batch_id,
                "accountId",
                account,
                "conta do lote",
            );
        }
    }

    for valuation in arr(document, "investmentValuations") {
        let valuation_id = text(valuation, "id");
        let investment = text(valuation, "investmentId");
        if !investment.is_empty() && !investments.contains(investment) {
            push_missing_reference(
                collector,
                "references",
                "warning",
                "investmentValuations",
                valuation_id,
                "investmentId",
                investment,
                "investimento",
            );
        }
    }

    for allocation in arr(document, "goalAllocations") {
        let allocation_id = text(allocation, "id");
        let goal = text(allocation, "goalId");
        if !goal.is_empty() && !goals.contains(goal) {
            push_missing_reference(
                collector,
                "references",
                "warning",
                "goalAllocations",
                allocation_id,
                "goalId",
                goal,
                "objetivo",
            );
        }
        let source_id = text(allocation, "sourceId");
        if !source_id.is_empty() {
            let exists = match text(allocation, "sourceKind") {
                "account" => accounts.contains(source_id),
                "investment" => investments.contains(source_id),
                _ => true,
            };
            if !exists {
                collector.push(
                    "references",
                    "warning",
                    "Origem de alocação inexistente",
                    format!(
                        "A alocação {allocation_id} aponta para {} {source_id}, que não existe.",
                        text(allocation, "sourceKind")
                    ),
                    "goalAllocations",
                    allocation_id,
                );
            }
        }
    }

    for contribution in arr(document, "goalContributions") {
        let contribution_id = text(contribution, "id");
        for (field, table, target_name) in [
            ("goalId", &goals, "objetivo"),
            ("memberId", &members, "integrante"),
        ] {
            let reference = text(contribution, field);
            if !reference.is_empty() && !table.contains(reference) {
                push_missing_reference(
                    collector,
                    "references",
                    "warning",
                    "goalContributions",
                    contribution_id,
                    field,
                    reference,
                    target_name,
                );
            }
        }
    }

    for asset in arr(document, "assets") {
        let asset_id = text(asset, "id");
        let linked = text(asset, "assetId");
        if !linked.is_empty() && !ids_of(document, "assets").contains(linked) {
            push_missing_reference(
                collector,
                "references",
                "warning",
                "assets",
                asset_id,
                "assetId",
                linked,
                "bem vinculado",
            );
        }
    }
}

fn check_duplicates(document: &Value, collector: &mut Collector) {
    let account_names: HashMap<String, String> = arr(document, "accounts")
        .iter()
        .map(|account| (text(account, "id").to_owned(), text(account, "name").to_owned()))
        .collect();
    let mut groups: BTreeMap<(String, String, String, i64, String), Vec<&Value>> =
        BTreeMap::new();
    for tx in arr(document, "transactions") {
        if matches!(text(tx, "status"), "cancelled" | "planned") {
            continue;
        }
        if !matches!(text(tx, "kind"), "income" | "expense" | "refund") {
            continue;
        }
        let description = normalize_text(text(tx, "description"));
        if description.is_empty() {
            continue;
        }
        let Some(amount) = tx["amount"].as_i64() else {
            continue;
        };
        let key = (
            text(tx, "accountId").to_owned(),
            text(tx, "date").to_owned(),
            text(tx, "kind").to_owned(),
            amount,
            description,
        );
        groups.entry(key).or_default().push(tx);
    }
    for ((account, date, kind, amount, description), items) in groups {
        if items.len() < 2 {
            continue;
        }
        let first_id = text(items[0], "id");
        let ids: Vec<&str> = items.iter().map(|item| text(item, "id")).collect();
        collector.push(
            "duplicates",
            "warning",
            "Movimentações possivelmente duplicadas",
            format!(
                "{} lançamentos semelhantes em {date} na conta {} ({account}): {kind} de {amount} centavos, \"{description}\" (ids: {}). Confirme antes de excluir.",
                items.len(),
                name_of(&account_names, &account),
                ids.join(", ")
            ),
            "transactions",
            first_id,
        );
    }
}

fn check_prices(document: &Value, today: NaiveDate, collector: &mut Collector) {
    let latest_price: HashMap<&str, &str> = {
        let mut map: HashMap<&str, &str> = HashMap::new();
        for price in arr(document, "prices") {
            let symbol = text(price, "symbol");
            let date = text(price, "date");
            if symbol.is_empty() || date.is_empty() {
                continue;
            }
            let entry = map.entry(symbol).or_insert(date);
            if date > *entry {
                *entry = date;
            }
        }
        map
    };
    let cutoff = (today - Duration::days(STALE_PRICE_DAYS))
        .format("%Y-%m-%d")
        .to_string();
    for investment in arr(document, "investments") {
        let investment_id = text(investment, "id");
        let symbol = text(investment, "symbol");
        let quantity = text(investment, "quantity");
        if symbol.is_empty() || quantity.is_empty() {
            continue;
        }
        let candidate_dates = [
            latest_price.get(symbol).copied().unwrap_or(""),
            text(investment, "priceDate"),
            text(investment, "date"),
        ];
        let latest = candidate_dates
            .into_iter()
            .filter(|date| !date.is_empty())
            .max();
        let stale = match latest {
            None => true,
            Some(date) => {
                NaiveDate::parse_from_str(date, "%Y-%m-%d").map_or(true, |parsed| parsed < NaiveDate::parse_from_str(&cutoff, "%Y-%m-%d").unwrap_or(today))
            }
        };
        if stale {
            let detail = match latest {
                Some(date) => format!(
                    "A cotação de {symbol} (investimento {investment_id}) é de {date}, há mais de {STALE_PRICE_DAYS} dias. Atualize o preço para refletir a posição atual."
                ),
                None => format!(
                    "O investimento {investment_id} ({symbol}) tem quantidade, mas nenhuma cotação registrada. Informe o preço para refletir a posição atual."
                ),
            };
            collector.push(
                "prices",
                "warning",
                "Cotação ausente ou desatualizada",
                detail,
                "investments",
                investment_id,
            );
        }
    }
}

fn check_ledger(db: &Connection, document: &Value, collector: &mut Collector) {
    match crate::ledger::status(db, document) {
        Ok(status) => {
            if status["ok"] == true {
                return;
            }
            let unbalanced = status["unbalancedEntries"].as_u64().unwrap_or(0);
            let orphans = status["orphans"].as_u64().unwrap_or(0);
            if unbalanced > 0 || orphans > 0 {
                collector.push(
                    "ledger",
                    "error",
                    "Livro-razão inconsistente",
                    format!(
                        "Livro-razão com {unbalanced} lançamento(s) fora do equilíbrio e {orphans} partida(s) órfã(s). Use Reconstruir livro na auditoria após conferir os dados."
                    ),
                    "ledger",
                    "ledger",
                );
            }
            for mismatch in status["mismatches"].as_array().into_iter().flatten() {
                let account_id = text(mismatch, "accountId");
                collector.push(
                    "ledger",
                    "error",
                    "Saldo do livro diverge do documento",
                    format!(
                        "Conta {account_id} ({}): livro com {} centavos, documento com {} centavos.",
                        text(mismatch, "currency"),
                        mismatch["ledgerCents"].as_i64().unwrap_or(0),
                        mismatch["documentCents"].as_i64().unwrap_or(0)
                    ),
                    "accounts",
                    account_id,
                );
            }
        }
        Err(error) => collector.push(
            "ledger",
            "error",
            "Livro-razão não pôde ser verificado",
            error,
            "ledger",
            "ledger",
        ),
    }
}

/// Executa todos os checks sobre o documento completo e o banco aberto.
/// `today` é injetável para testes determinísticos das cotações.
pub(crate) fn check(db: &Connection, document: &Value, today: NaiveDate) -> Result<Value> {
    let mut collector = Collector::new();
    check_ledger(db, document, &mut collector);
    check_transfers(document, &mut collector);
    check_invoices(document, &mut collector);
    check_references(document, &mut collector);
    check_duplicates(document, &mut collector);
    check_prices(document, today, &mut collector);

    let checks = [
        (
            "ledger",
            "Livro-razão equilibrado",
            "Livro-razão conferido contra o documento em centavos.",
            "Foram encontradas divergências no livro-razão.",
        ),
        (
            "transfers",
            "Transferências consistentes",
            "Transferências com origem, destino e moeda válidos.",
            "Há transferências com problemas.",
        ),
        (
            "invoices",
            "Pagamentos de fatura consistentes",
            "Pagamentos de fatura vinculados a cartões e contas corretos.",
            "Há pagamentos de fatura com problemas.",
        ),
        (
            "references",
            "Referências entre registros",
            "Todos os vínculos entre registros foram encontrados.",
            "Há vínculos apontando para registros inexistentes.",
        ),
        (
            "duplicates",
            "Movimentações possivelmente duplicadas",
            "Nenhuma movimentação duplicada aparente.",
            "Há grupos de movimentações semelhantes para conferir.",
        ),
        (
            "prices",
            "Cotações e avaliações",
            "Cotações e avaliações dos investimentos com quantidade estão atualizadas.",
            "Há investimentos com cotação ausente ou antiga.",
        ),
    ]
    .into_iter()
    .map(|(id, title, ok_detail, issue_detail)| {
        let count = collector.count(id);
        let status = if count == 0 {
            "ok"
        } else if collector.categories_with_errors.contains(id) {
            "error"
        } else {
            "warning"
        };
        json!({
            "id": id,
            "title": title,
            "status": status,
            "count": count,
            "detail": if count == 0 { ok_detail } else { issue_detail },
        })
    })
    .collect::<Vec<_>>();

    Ok(json!({
        "generatedAt": crate::audit::now_iso(),
        "ok": collector.errors == 0,
        "clean": collector.total_issues == 0,
        "errors": collector.errors,
        "warnings": collector.warnings,
        "issueCount": collector.total_issues,
        "truncated": collector.total_issues > collector.issues.len(),
        "checks": checks,
        "issues": collector.issues,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::Vault;
    use serde_json::json;

    fn vault_with(doc: Value) -> (tempfile::TempDir, Vault) {
        let tmp = tempfile::tempdir().unwrap();
        let mut vault = Vault::new(tmp.path().join("cofre")).unwrap();
        vault.create("Família", "senha longa 123").unwrap();
        vault.test_replace_document(&doc).unwrap();
        (tmp, vault)
    }

    fn check_vault(vault: &Vault, day: &str) -> Value {
        vault.test_integrity_check(day).unwrap()
    }

    fn base_doc() -> Value {
        json!({
            "name": "Família",
            "members": [{"id":"m1","name":"Ana"}],
            "accounts": [
                {"id":"a1","name":"Conta","initialBalance":100000,"currency":"BRL"},
                {"id":"a2","name":"Destino","initialBalance":0,"currency":"BRL"}
            ],
            "categories": [{"id":"c1","kind":"expense","name":"Mercado"}],
            "transactions": [
                {"id":"t1","date":"2026-01-02","accountId":"a1","kind":"expense","amount":1000,"categoryId":"c1","description":"Mercado"},
                {"id":"t2","date":"2026-01-03","accountId":"a1","kind":"transfer","amount":2000,"destinationAccountId":"a2"}
            ],
            "cards": [],
            "investments": [],
            "goals": [],
            "budgets": [],
            "recurrences": [],
            "importBatches": [],
            "investmentValuations": [],
            "goalAllocations": [],
            "goalContributions": [],
            "assets": [],
            "tags": [],
            "prices": []
        })
    }

    #[test]
    fn clean_document_has_no_issues() {
        let (_tmp, vault) = vault_with(base_doc());
        let result = check_vault(&vault, "2026-06-01");
        assert_eq!(result["ok"], true);
        assert_eq!(result["clean"], true);
        assert_eq!(result["errors"], 0);
        assert_eq!(result["warnings"], 0);
        assert_eq!(result["issues"].as_array().unwrap().len(), 0);
        assert_eq!(result["checks"].as_array().unwrap().len(), 6);
        assert!(result["checks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["status"] == "ok"));
    }

    #[test]
    fn broken_references_transfers_and_invoices_are_reported() {
        let mut doc = base_doc();
        doc["transactions"].as_array_mut().unwrap().extend([
            json!({"id":"t3","date":"2026-01-04","accountId":"missing","kind":"expense","amount":500,"categoryId":"no-cat","description":"X"}),
            json!({"id":"t4","date":"2026-01-05","accountId":"a1","kind":"transfer","amount":300,"destinationAccountId":"a1"}),
            json!({"id":"t5","date":"2026-01-06","accountId":"a1","kind":"expense","amount":400,"invoiceKey":"no-card:2026-01"}),
            json!({"id":"t6","date":"2026-01-07","accountId":"a1","kind":"investment_contribution","amount":100,"investmentId":"no-inv"}),
        ]);
        doc["cards"] = json!([{"id":"card1","accountId":"a2","closingDay":10,"dueDay":20,"limit":1000}]);
        doc["tags"] = json!([{"id":"tag1","name":"Viagem"}]);
        doc["transactions"].as_array_mut().unwrap().push(
            json!({"id":"t7","date":"2026-01-08","accountId":"a1","kind":"expense","amount":200,"tagIds":["tag1","tag-missing"]}),
        );
        doc["transactions"].as_array_mut().unwrap().push(
            json!({"id":"t8","date":"2026-01-09","accountId":"a1","kind":"transfer","amount":500,"destinationAccountId":"a1","invoiceKey":"card1:2026-01"}),
        );
        let tmp = tempfile::tempdir().unwrap();
        let mut vault = Vault::new(tmp.path().join("cofre")).unwrap();
        vault.create("Família", "senha longa 123").unwrap();
        vault.test_replace_document_raw(&doc).unwrap();
        let result = check_vault(&vault, "2026-06-01");
        assert_eq!(result["ok"], false);
        assert_eq!(result["errors"].as_u64().unwrap() >= 4, true);
        let issues = result["issues"].as_array().unwrap();
        let descriptions: Vec<String> = issues
            .iter()
            .map(|i| i["description"].as_str().unwrap().to_owned())
            .collect();
        assert!(descriptions.iter().any(|d| d.contains("missing") && d.contains("t3")));
        assert!(descriptions.iter().any(|d| d.contains("t4") && d.contains("iguais")));
        assert!(descriptions.iter().any(|d| d.contains("t5") && d.contains("no-card")));
        assert!(descriptions.iter().any(|d| d.contains("t6") && d.contains("no-inv")));
        assert!(descriptions.iter().any(|d| d.contains("tag-missing")));
        let checks = result["checks"].as_array().unwrap();
        let by_id = |id: &str| checks.iter().find(|c| c["id"] == id).unwrap();
        assert_eq!(by_id("references")["status"], "error");
        assert_eq!(by_id("transfers")["status"], "error");
        assert_eq!(by_id("invoices")["status"], "error");
    }

    #[test]
    fn duplicates_are_warnings_and_do_not_fail_integrity() {
        let mut doc = base_doc();
        doc["transactions"].as_array_mut().unwrap().extend([
            json!({"id":"dup1","date":"2026-01-02","accountId":"a1","kind":"expense","amount":1000,"categoryId":"c1","description":"Mercado"}),
            json!({"id":"dup2","date":"2026-01-02","accountId":"a1","kind":"expense","amount":1000,"categoryId":"c1","description":"  MERCADO  "}),
        ]);
        let (_tmp, vault) = vault_with(doc);
        let result = check_vault(&vault, "2026-06-01");
        assert_eq!(result["ok"], true);
        assert_eq!(result["clean"], false);
        assert_eq!(result["warnings"], 1);
        let issue = &result["issues"][0];
        assert_eq!(issue["category"], "duplicates");
        assert_eq!(issue["severity"], "warning");
        assert!(issue["description"].as_str().unwrap().contains("3 lançamentos"));
        let checks = result["checks"].as_array().unwrap();
        let duplicates = checks.iter().find(|c| c["id"] == "duplicates").unwrap();
        assert_eq!(duplicates["status"], "warning");
    }

    #[test]
    fn stale_or_missing_prices_are_warnings_only_for_quantity_investments() {
        let mut doc = base_doc();
        doc["investments"] = json!([
            {"id":"inv-q","name":"ETF","symbol":"ETF","quantity":"10","price":"100","priceDate":"2026-01-01","amount":100000},
            {"id":"inv-amount","name":"Fundo","symbol":"FUND","amount":100000,"date":"2020-01-01"},
            {"id":"inv-hist","name":"Ação","symbol":"ACAO","quantity":"5","price":"10","priceDate":"2026-01-01","amount":5000}
        ]);
        doc["prices"] = json!([
            {"symbol":"ACAO","date":"2026-05-20","price":"12"}
        ]);
        let (_tmp, vault) = vault_with(doc);
        let result = check_vault(&vault, "2026-06-01");
        assert_eq!(result["ok"], true);
        assert_eq!(result["warnings"], 1);
        let issue = &result["issues"][0];
        assert_eq!(issue["category"], "prices");
        assert_eq!(issue["entityId"], "inv-q");
        assert!(issue["description"].as_str().unwrap().contains("inv-q"));
    }
}
