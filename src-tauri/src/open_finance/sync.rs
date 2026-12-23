use super::model::*;
use super::provider::{ProviderError, ProviderErrorKind};
use super::store;
use crate::domain;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, String>;

/// Prefixo interno: a aplicação aborta e o chamador registra execução `blocked`.
pub const BLOCKED_PREFIX: &str = "OF_BLOCKED:";

pub fn backoff_minutes(retry_count: i64) -> i64 {
    let n = retry_count.max(1);
    let exponent = (n - 1).min(10) as u32;
    (5i64 << exponent).min(60)
}

pub fn next_retry_at(retry_count: i64) -> String {
    super::model::add_hours_rfc3339(&now_rfc3339(), 0).unwrap_or_else(now_rfc3339);
    let minutes = backoff_minutes(retry_count);
    let base = chrono::Utc::now() + chrono::Duration::minutes(minutes);
    base.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max).collect()
    }
}

fn arr<'a>(state: &'a Value, name: &str) -> &'a [Value] {
    state[name].as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn find_by_id<'a>(state: &'a Value, collection: &str, id: &str) -> Option<&'a Value> {
    arr(state, collection)
        .iter()
        .find(|v| v["id"].as_str() == Some(id))
}

fn domain_put(state: &mut Value, collection: &str, item: Value) -> Result<Value> {
    domain::execute(
        state,
        json!({"type": "put", "collection": collection, "item": item}),
    )
}

fn domain_snapshot(state: &Value) -> Result<Value> {
    domain::execute(&mut state.clone(), json!({"type": "snapshot"}))
}

fn valid_currency_or_brl(value: &str, warnings: &mut Vec<String>) -> String {
    if valid_brl_currency(value) {
        value.trim().to_ascii_uppercase()
    } else {
        warnings.push(format!(
            "Moeda '{value}' não suportada localmente; usando BRL."
        ));
        "BRL".to_string()
    }
}

pub(crate) fn map_account_type(kind: &str) -> String {
    match kind.trim().to_ascii_lowercase().as_str() {
        "savings" | "poupanca" | "poupança" => "savings".into(),
        "credit" | "credit_card" | "cartao" | "cartão" => "credit".into(),
        "payment" | "pagamento" | "conta_pagamento" | "conta de pagamento" | "conta pagamento"
        | "payment_account" => "payment".into(),
        "international" | "internacional" | "conta_internacional" | "conta internacional" => {
            "international".into()
        }
        _ => "checking".into(),
    }
}

fn clamp_date(value: &str) -> String {
    let today = today_local().to_string();
    if value > today.as_str() {
        today
    } else if NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok() {
        value.to_string()
    } else {
        today
    }
}

use chrono::{Datelike, NaiveDate};

#[derive(Debug, Clone)]
struct ImportedTx {
    local_id: String,
    ext: ExtTransaction,
    local_account_id: String,
    is_card_account: bool,
    card_local_id: Option<String>,
}

pub struct ApplyContext<'a> {
    pub connection_id: &'a str,
    pub permissions: &'a [String],
    pub run_id: &'a str,
}

/// Aplica um snapshot normalizado dentro da transação já aberta:
/// contas/cartões/investimentos via `domain::execute`, transações via
/// `import_batch` + `reconcile`, e ajuste de saldo inicial. Quem chama
/// grava documento + tabelas Open Finance na mesma transação SQLite.
pub fn apply_snapshot(
    db: &Connection,
    doc: &mut Value,
    snapshot: &NormalizedSnapshot,
    ctx: &ApplyContext<'_>,
) -> Result<RunCounts> {
    let mut counts = RunCounts::default();
    let mut warnings: Vec<String> = snapshot.warnings.clone();
    let has = |p: &str| ctx.permissions.iter().any(|x| x == p);

    // Deduplica transações do snapshot por externalId (primeira ocorrência).
    let mut seen_ext: HashSet<String> = HashSet::new();
    let mut txs: Vec<ExtTransaction> = Vec::new();
    for tx in &snapshot.transactions {
        if tx.external_id.trim().is_empty() {
            warnings.push("Transação sem identificador externo ignorada.".into());
            counts.transactions_skipped += 1;
            continue;
        }
        if seen_ext.insert(tx.external_id.clone()) {
            txs.push(tx.clone());
        }
    }
    txs.sort_by(|a, b| a.date.cmp(&b.date).then(a.external_id.cmp(&b.external_id)));

    // --- Contas bancárias ---
    let mut account_local: HashMap<String, String> = HashMap::new(); // external -> local
    if has("accounts") || has("transactions") {
        for acc in &snapshot.accounts {
            if acc.external_id.trim().is_empty() {
                warnings.push("Conta sem identificador externo ignorada.".into());
                continue;
            }
            let currency = valid_currency_or_brl(
                if acc.currency.is_empty() {
                    "BRL"
                } else {
                    &acc.currency
                },
                &mut warnings,
            );
            let local_type = map_account_type(if acc.kind.is_empty() {
                "checking"
            } else {
                &acc.kind
            });
            match store::link_local_id(db, ctx.connection_id, "account", &acc.external_id)? {
                Some(local_id) => {
                    account_local.insert(acc.external_id.clone(), local_id.clone());
                    if let Some(existing) = find_by_id(doc, "accounts", &local_id).cloned() {
                        let changed = existing["name"].as_str() != Some(acc.name.as_str())
                            || existing["type"].as_str() != Some(local_type.as_str());
                        let mut item = existing.clone();
                        item["name"] = json!(acc.name);
                        item["type"] = json!(local_type);
                        // Moeda de conta existente é fixa no domínio: preserva.
                        domain_put(doc, "accounts", item)?;
                        if changed {
                            counts.accounts_updated += 1;
                        }
                    }
                }
                None => {
                    let local_id = Uuid::new_v4().to_string();
                    domain_put(
                        doc,
                        "accounts",
                        json!({
                            "id": local_id, "name": acc.name, "type": local_type,
                            "currency": currency, "initialBalance": 0,
                        }),
                    )?;
                    store::upsert_link(
                        db,
                        ctx.connection_id,
                        "account",
                        &acc.external_id,
                        &local_id,
                        None,
                    )?;
                    account_local.insert(acc.external_id.clone(), local_id);
                    counts.accounts_created += 1;
                }
            }
        }
    }

    // --- Cartões (+ conta de crédito associada) ---
    let mut card_account_local: HashMap<String, String> = HashMap::new();
    let mut card_local: HashMap<String, String> = HashMap::new();
    if has("cards") {
        for card in &snapshot.cards {
            if card.external_id.trim().is_empty() {
                warnings.push("Cartão sem identificador externo ignorado.".into());
                continue;
            }
            let currency = valid_currency_or_brl(
                if card.currency.is_empty() {
                    "BRL"
                } else {
                    &card.currency
                },
                &mut warnings,
            );
            let account_id = match store::link_local_id(
                db,
                ctx.connection_id,
                "card_account",
                &card.external_id,
            )? {
                Some(existing) => existing,
                None => {
                    let local_id = Uuid::new_v4().to_string();
                    domain_put(
                        doc,
                        "accounts",
                        json!({
                            "id": local_id, "name": card.name, "type": "credit",
                            "currency": currency, "initialBalance": 0,
                        }),
                    )?;
                    store::upsert_link(
                        db,
                        ctx.connection_id,
                        "card_account",
                        &card.external_id,
                        &local_id,
                        None,
                    )?;
                    counts.accounts_created += 1;
                    local_id
                }
            };
            card_account_local.insert(card.external_id.clone(), account_id.clone());

            for bill in &card.bills {
                store::upsert_bill(db, ctx.connection_id, &card.external_id, bill)?;
            }

            let closing = card
                .closing_day
                .filter(|d| (1..=31).contains(d))
                .unwrap_or(1);
            let due = card.due_day.filter(|d| (1..=31).contains(d)).unwrap_or(1);
            let limit = card.limit.unwrap_or(0).max(0);
            match store::link_local_id(db, ctx.connection_id, "card", &card.external_id)? {
                Some(local_card_id) => {
                    card_local.insert(card.external_id.clone(), local_card_id.clone());
                    if let Some(existing) = find_by_id(doc, "cards", &local_card_id).cloned() {
                        let changed = existing["name"].as_str() != Some(card.name.as_str())
                            || existing["limit"].as_i64() != Some(limit)
                            || existing["closingDay"].as_u64() != Some(closing as u64)
                            || existing["dueDay"].as_u64() != Some(due as u64);
                        let mut item = existing.clone();
                        item["name"] = json!(card.name);
                        item["limit"] = json!(limit);
                        item["closingDay"] = json!(closing);
                        item["dueDay"] = json!(due);
                        if let Some(brand) = &card.brand {
                            item["brand"] = json!(brand);
                        }
                        if let Some(last4) = &card.last4 {
                            item["last4"] = json!(last4);
                        }
                        domain_put(doc, "cards", item)?;
                        if changed {
                            counts.cards_updated += 1;
                        }
                    }
                }
                None => {
                    let local_card_id = Uuid::new_v4().to_string();
                    let mut item = json!({
                        "id": local_card_id, "accountId": account_id, "name": card.name,
                        "limit": limit, "closingDay": closing, "dueDay": due,
                    });
                    if let Some(brand) = &card.brand {
                        item["brand"] = json!(brand);
                    }
                    if let Some(last4) = &card.last4 {
                        item["last4"] = json!(last4);
                    }
                    domain_put(doc, "cards", item)?;
                    store::upsert_link(
                        db,
                        ctx.connection_id,
                        "card",
                        &card.external_id,
                        &local_card_id,
                        None,
                    )?;
                    card_local.insert(card.external_id.clone(), local_card_id);
                    counts.cards_created += 1;
                }
            }
        }
    }

    // --- Investimentos ---
    if has("investments") {
        for inv in &snapshot.investments {
            if inv.external_id.trim().is_empty() {
                warnings.push("Investimento sem identificador externo ignorado.".into());
                continue;
            }
            apply_investment(
                db,
                doc,
                inv,
                ctx,
                &account_local,
                &mut counts,
                &mut warnings,
            )?;
        }
    }

    // --- Operações de crédito (Fase 3.6) ---
    if has("loans") {
        let mut seen_loans: HashSet<String> = HashSet::new();
        for loan in &snapshot.loans {
            if loan.external_id.trim().is_empty() {
                warnings.push("Operação de crédito sem identificador externo ignorada.".into());
                continue;
            }
            if !seen_loans.insert(loan.external_id.clone()) {
                continue;
            }
            apply_loan(
                db,
                doc,
                loan,
                snapshot.institution_name.as_deref(),
                ctx,
                &mut counts,
                &mut warnings,
            )?;
        }
    }

    // --- Transações ---
    let pre_existing_ids: HashSet<String> = arr(doc, "transactions")
        .iter()
        .filter_map(|t| t["id"].as_str().map(str::to_string))
        .collect();
    let mut imported: Vec<ImportedTx> = Vec::new();
    let mut seen_this_run: HashSet<String> = HashSet::new();

    if has("transactions") {
        // Resolve conta local de cada transação e separa novas/alteradas/conhecidas.
        struct NewRow {
            ext: ExtTransaction,
            local_account_id: String,
            is_card_account: bool,
            card_local_id: Option<String>,
        }
        let mut new_rows: Vec<NewRow> = Vec::new();

        for ext in &txs {
            seen_this_run.insert(ext.external_id.clone());
            let (local_account_id, is_card, card_local_id) = resolve_tx_account(
                db,
                ctx,
                ext,
                &account_local,
                &card_account_local,
                &card_local,
            );
            let (Some(local_account_id), is_card_account) = (local_account_id, is_card) else {
                warnings.push(format!(
                    "Conta externa '{}' não resolvida para a transação '{}'.",
                    ext.account_external_id, ext.external_id
                ));
                counts.transactions_skipped += 1;
                continue;
            };
            if ext.amount == 0 || NaiveDate::parse_from_str(&ext.date, "%Y-%m-%d").is_err() {
                warnings.push(format!(
                    "Transação '{}' com valor ou data inválidos ignorada.",
                    ext.external_id
                ));
                counts.transactions_skipped += 1;
                continue;
            }
            let fingerprint = ext.fingerprint();
            match store::load_external_tx(db, ctx.connection_id, &ext.external_id)? {
                Some(existing) if existing.fingerprint == fingerprint => {
                    counts.transactions_skipped += 1;
                    store::update_external_tx_seen(
                        db,
                        ctx.connection_id,
                        &ext.external_id,
                        None,
                        None,
                        None,
                        None,
                        Some(ctx.run_id),
                    )?;
                }
                Some(existing) => {
                    // Alterada no provedor: nunca sobrescreve o local.
                    counts.transactions_changed += 1;
                    let before = tx_summary(
                        &serde_json::from_value::<ExtTransaction>(existing.snapshot.clone())
                            .unwrap_or_else(|_| ext.clone()),
                    );
                    let after = tx_summary(ext);
                    let summary = format!(
                        "{}: {} → {}",
                        before["description"].as_str().unwrap_or(""),
                        format_brl(before["amount"].as_i64().unwrap_or(0)),
                        format_brl(after["amount"].as_i64().unwrap_or(0)),
                    );
                    let created = store::insert_review(
                        db,
                        ctx.connection_id,
                        "transaction_changed",
                        &ext.external_id,
                        existing.local_transaction_id.as_deref(),
                        "Transação alterada",
                        &summary,
                        &before,
                        Some(&after),
                        Some(&serde_json::to_value(ext).unwrap_or(Value::Null)),
                        Some(&fingerprint),
                    )?;
                    if created.is_some() {
                        counts.reviews_created += 1;
                    }
                    store::update_external_tx_seen(
                        db,
                        ctx.connection_id,
                        &ext.external_id,
                        None,
                        None,
                        None,
                        Some("changed"),
                        Some(ctx.run_id),
                    )?;
                }
                None => {
                    new_rows.push(NewRow {
                        ext: ext.clone(),
                        local_account_id,
                        is_card_account,
                        card_local_id,
                    });
                }
            }
        }

        // Importa as novas por conta via import_batch (ids mapeados por diff).
        let mut by_account: HashMap<String, Vec<NewRow>> = HashMap::new();
        for row in new_rows {
            by_account
                .entry(row.local_account_id.clone())
                .or_default()
                .push(row);
        }
        for (local_account_id, rows) in &by_account {
            let mut import_rows: Vec<Value> = Vec::new();
            for row in rows {
                let kind = if normalize_direction(&row.ext.direction) == "credit" {
                    "income"
                } else {
                    "expense"
                };
                let mut item = json!({
                    "date": row.ext.date,
                    "description": if row.ext.description.trim().is_empty() { "Movimento importado" } else { &row.ext.description },
                    "amount": row.ext.amount.abs(),
                    "kind": kind,
                    "status": "realized",
                    "externalId": row.ext.external_id,
                    "allowDuplicate": true,
                });
                if let Some(card_id) = &row.card_local_id {
                    item["cardId"] = json!(card_id);
                }
                if let Some(op) = &row.ext.operation_type {
                    item["operationType"] = json!(op);
                }
                if let Some(n) = row.ext.installment_number {
                    item["installmentNumber"] = json!(n);
                }
                if let Some(n) = row.ext.total_installments {
                    item["totalInstallments"] = json!(n);
                }
                import_rows.push(item);
            }
            let ids_before: HashSet<String> = arr(doc, "transactions")
                .iter()
                .filter_map(|t| t["id"].as_str().map(str::to_string))
                .collect();
            domain::execute(
                doc,
                json!({
                    "type": "import_batch", "accountId": local_account_id, "rows": import_rows,
                }),
            )?;
            let inserted: HashMap<String, String> = arr(doc, "transactions")
                .iter()
                .filter(|t| !ids_before.contains(t["id"].as_str().unwrap_or("")))
                .filter_map(|t| {
                    Some((
                        t["externalId"].as_str()?.to_string(),
                        t["id"].as_str()?.to_string(),
                    ))
                })
                .collect();
            for row in rows {
                match inserted.get(&row.ext.external_id) {
                    Some(local_id) => {
                        counts.transactions_imported += 1;
                        store::upsert_external_tx(
                            db,
                            ctx.connection_id,
                            &row.ext,
                            Some(&row.local_account_id),
                            Some(local_id),
                            &row.ext.fingerprint(),
                            "imported",
                            Some(ctx.run_id),
                        )?;
                        imported.push(ImportedTx {
                            local_id: local_id.clone(),
                            ext: row.ext.clone(),
                            local_account_id: row.local_account_id.clone(),
                            is_card_account: row.is_card_account,
                            card_local_id: row.card_local_id.clone(),
                        });
                    }
                    None => {
                        // O domínio deduplicou (mesmo externalId já presente
                        // no documento): registra para não reimportar.
                        counts.transactions_skipped += 1;
                        store::upsert_external_tx(
                            db,
                            ctx.connection_id,
                            &row.ext,
                            Some(&row.local_account_id),
                            None,
                            &row.ext.fingerprint(),
                            "imported",
                            Some(ctx.run_id),
                        )?;
                    }
                }
            }
        }

        auto_reconcile(
            db,
            doc,
            ctx,
            &imported,
            &pre_existing_ids,
            &account_local,
            &card_account_local,
            &mut counts,
            &mut warnings,
        )?;
    }

    // --- Transações ausentes no provedor (snapshot completo) ---
    if has("transactions") && snapshot.complete {
        if let Some(window_from) = &snapshot.window_from {
            for existing in store::list_external_txs(db, ctx.connection_id)? {
                if seen_this_run.contains(&existing.external_id) {
                    continue;
                }
                let Ok(old) = serde_json::from_value::<ExtTransaction>(existing.snapshot.clone())
                else {
                    continue;
                };
                if old.date.as_str() < window_from.as_str() {
                    continue;
                }
                if store::has_pending_review(
                    db,
                    ctx.connection_id,
                    "transaction_missing",
                    &existing.external_id,
                    None,
                )? || store::has_rejected_review(
                    db,
                    ctx.connection_id,
                    "transaction_missing",
                    &existing.external_id,
                )? {
                    continue;
                }
                let before = tx_summary(&old);
                let summary = format!(
                    "{}: {}",
                    before["description"].as_str().unwrap_or(""),
                    format_brl(before["amount"].as_i64().unwrap_or(0))
                );
                if store::insert_review(
                    db,
                    ctx.connection_id,
                    "transaction_missing",
                    &existing.external_id,
                    existing.local_transaction_id.as_deref(),
                    "Transação ausente no provedor",
                    &summary,
                    &before,
                    None,
                    None,
                    None,
                )?
                .is_some()
                {
                    counts.reviews_created += 1;
                }
            }
        }
    }

    // --- Ajuste de saldo inicial para casar com o saldo reportado ---
    adjust_initial_balances(
        doc,
        snapshot,
        &account_local,
        &card_account_local,
        &mut counts,
    )?;

    counts.warnings = warnings.len() as i64 + if snapshot.complete { 0 } else { 1 };
    if !snapshot.complete {
        // warnings já contam o snapshot parcial como 1 aviso adicional acima.
    }
    Ok(counts)
}

fn resolve_tx_account(
    db: &Connection,
    ctx: &ApplyContext<'_>,
    ext: &ExtTransaction,
    account_local: &HashMap<String, String>,
    card_account_local: &HashMap<String, String>,
    card_local: &HashMap<String, String>,
) -> (Option<String>, bool, Option<String>) {
    // Cartão explícito tem prioridade.
    if let Some(card_ext) = &ext.card_external_id {
        if let Some(local) = card_account_local.get(card_ext) {
            return (Some(local.clone()), true, card_local.get(card_ext).cloned());
        }
        if let Ok(Some(local)) =
            store::link_local_id(db, ctx.connection_id, "card_account", card_ext)
        {
            let card_id = card_local.get(card_ext).cloned().or_else(|| {
                store::link_local_id(db, ctx.connection_id, "card", card_ext)
                    .ok()
                    .flatten()
            });
            return (Some(local), true, card_id);
        }
    }
    if let Some(local) = account_local.get(&ext.account_external_id) {
        return (Some(local.clone()), false, None);
    }
    if let Some(local) = card_account_local.get(&ext.account_external_id) {
        return (
            Some(local.clone()),
            true,
            card_local.get(&ext.account_external_id).cloned(),
        );
    }
    if let Ok(Some(local)) =
        store::link_local_id(db, ctx.connection_id, "account", &ext.account_external_id)
    {
        return (Some(local), false, None);
    }
    if let Ok(Some(local)) = store::link_local_id(
        db,
        ctx.connection_id,
        "card_account",
        &ext.account_external_id,
    ) {
        let card_id = store::link_local_id(db, ctx.connection_id, "card", &ext.account_external_id)
            .ok()
            .flatten();
        return (Some(local), true, card_id);
    }
    (None, false, None)
}

fn apply_investment(
    db: &Connection,
    doc: &mut Value,
    inv: &ExtInvestment,
    ctx: &ApplyContext<'_>,
    account_local: &HashMap<String, String>,
    counts: &mut RunCounts,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let currency = valid_currency_or_brl(
        if inv.currency.is_empty() {
            "BRL"
        } else {
            &inv.currency
        },
        warnings,
    );
    let balance = inv.balance.unwrap_or(0).max(0);
    let reference = clamp_date(inv.reference_date.as_deref().unwrap_or(""));
    let metadata = serde_json::to_value(inv).unwrap_or(Value::Null);
    match store::link_local_id(db, ctx.connection_id, "investment", &inv.external_id)? {
        Some(local_id) => {
            let existing = find_by_id(doc, "investments", &local_id).cloned();
            let Some(existing) = existing else {
                return Ok(());
            };
            let current_amount = existing["amount"].as_i64().unwrap_or(0);
            let mut changed = false;
            if current_amount != balance {
                // `investment_valuation` muda o valor sem criar fluxo de caixa.
                // A data nunca retrocede antes da última avaliação existente.
                let last_date = arr(doc, "investmentValuations")
                    .iter()
                    .filter(|v| v["investmentId"].as_str() == Some(local_id.as_str()))
                    .filter_map(|v| v["date"].as_str().map(str::to_string))
                    .max();
                let mut date = reference.clone();
                if let Some(last) = last_date {
                    if date < last {
                        date = last;
                    }
                }
                let date = clamp_date(&date);
                domain::execute(
                    doc,
                    json!({
                        "type": "investment_valuation", "investmentId": local_id,
                        "amount": balance, "date": date,
                    }),
                )?;
                changed = true;
            }
            // Atualiza metadados descritivos preservando quantidade/preço locais.
            if let Some(current) = find_by_id(doc, "investments", &local_id).cloned() {
                let mut item = current.clone();
                item["name"] = json!(inv.name);
                item["amount"] = json!(balance);
                if let Some(issuer) = &inv.issuer {
                    item["custodian"] = json!(issuer);
                }
                if let Some(code) = &inv.code {
                    item["symbol"] = json!(code);
                }
                if let Some(subtype) = &inv.subtype {
                    item["assetClass"] = json!(subtype);
                } else if !inv.kind_type.is_empty() {
                    item["assetClass"] = json!(inv.kind_type);
                }
                if item != current {
                    // `put` de investimento exige o mesmo valor já avaliado.
                    item["amount"] = json!(balance);
                    domain_put(doc, "investments", item)?;
                    changed = true;
                }
            }
            store::upsert_link(
                db,
                ctx.connection_id,
                "investment",
                &inv.external_id,
                &local_id,
                Some(&metadata),
            )?;
            if changed {
                counts.investments_updated += 1;
            }
        }
        None => {
            let local_id = Uuid::new_v4().to_string();
            let symbol = investment_symbol(inv);
            let asset_class = inv
                .subtype
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| inv.kind_type.clone());
            let mut item = json!({
                "id": local_id,
                "name": inv.name,
                "amount": balance,
                "currency": currency,
                "date": reference,
            });
            if !symbol.is_empty() {
                item["symbol"] = json!(symbol);
            }
            if !asset_class.is_empty() {
                item["assetClass"] = json!(asset_class);
            }
            if let Some(issuer) = &inv.issuer {
                item["custodian"] = json!(issuer);
            }
            if let Some(account_id) = account_local.values().next() {
                item["accountId"] = json!(account_id);
            }
            domain_put(doc, "investments", item)?;
            store::upsert_link(
                db,
                ctx.connection_id,
                "investment",
                &inv.external_id,
                &local_id,
                Some(&metadata),
            )?;
            counts.investments_created += 1;
        }
    }
    Ok(())
}

fn investment_symbol(inv: &ExtInvestment) -> String {
    if let Some(code) = &inv.code {
        let cleaned: String = code
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(16)
            .collect();
        if !cleaned.is_empty() {
            return cleaned.to_uppercase();
        }
    }
    let base = inv
        .subtype
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("INV");
    let suffix: String = inv
        .external_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .rev()
        .take(6)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{}-{}", base.to_uppercase(), suffix.to_uppercase())
}

fn tx_of<'a>(doc: &'a Value, id: &str) -> Option<&'a Value> {
    find_by_id(doc, "transactions", id)
}

fn reconcile(doc: &mut Value, kind: &str, source_id: &str, target_id: &str) -> Result<()> {
    domain::execute(
        doc,
        json!({
            "type": "reconcile", "kind": kind, "sourceId": source_id, "targetId": target_id,
        }),
    )?;
    Ok(())
}

fn auto_reconcile(
    db: &Connection,
    doc: &mut Value,
    ctx: &ApplyContext<'_>,
    imported: &[ImportedTx],
    pre_existing_ids: &HashSet<String>,
    account_local: &HashMap<String, String>,
    card_account_local: &HashMap<String, String>,
    counts: &mut RunCounts,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let mut used: HashSet<String> = HashSet::new();
    let is_available = |doc: &Value, id: &str, used: &HashSet<String>| -> bool {
        if used.contains(id) {
            return false;
        }
        match tx_of(doc, id) {
            Some(tx) => {
                tx["reconciliationId"].is_null() && tx["status"].as_str() != Some("cancelled")
            }
            None => false,
        }
    };
    let direction_of = |tx: &ExtTransaction| normalize_direction(&tx.direction);

    // 1) Transferências entre contas próprias (par débito/crédito).
    for debit in imported.iter().filter(|t| direction_of(&t.ext) == "debit") {
        if !is_available(doc, &debit.local_id, &used) {
            continue;
        }
        let mut best: Option<&ImportedTx> = None;
        let mut best_distance = i64::MAX;
        for credit in imported.iter().filter(|t| direction_of(&t.ext) == "credit") {
            if credit.local_id == debit.local_id
                || credit.local_account_id == debit.local_account_id
                || credit.ext.amount.abs() != debit.ext.amount.abs()
                || !is_available(doc, &credit.local_id, &used)
                || !(debit.ext.is_transfer_signal()
                    || credit.ext.is_transfer_signal()
                    || ((debit.is_card_account || credit.is_card_account)
                        && (debit.ext.is_bill_payment_signal()
                            || credit.ext.is_bill_payment_signal())))
            {
                continue;
            }
            let Some(distance) = date_days_between(&debit.ext.date, &credit.ext.date) else {
                continue;
            };
            if distance > 2 {
                continue;
            }
            if distance < best_distance {
                best_distance = distance;
                best = Some(credit);
            }
        }
        if let Some(credit) = best {
            let (source_id, target_id) = (debit.local_id.clone(), credit.local_id.clone());
            if reconcile(doc, "transfer", &source_id, &target_id).is_ok() {
                used.insert(source_id);
                used.insert(target_id);
                counts.auto_transfers += 1;
            }
        }
    }

    // 2) Pagamento de fatura de perna única: crédito no cartão reconhecido
    //    contra fatura (bill do provedor ou fatura derivada) vira transferência
    //    da primeira conta corrente vinculada da mesma conexão.
    let source_account = account_local
        .values()
        .find(|local| {
            find_by_id(doc, "accounts", local)
                .map(|a| a["type"].as_str() != Some("credit"))
                .unwrap_or(false)
        })
        .cloned();
    if let Some(source_account) = source_account {
        for credit in imported
            .iter()
            .filter(|t| t.is_card_account && direction_of(&t.ext) == "credit")
            .collect::<Vec<_>>()
        {
            if !is_available(doc, &credit.local_id, &used) || !credit.ext.is_bill_payment_signal() {
                continue;
            }
            let card_ext = credit
                .ext
                .card_external_id
                .clone()
                .unwrap_or_else(|| credit.ext.account_external_id.clone());
            let bills = store::list_bills(db, ctx.connection_id, &card_ext).unwrap_or_default();
            let bill_match = bills
                .iter()
                .any(|b| b["amount"].as_i64() == Some(credit.ext.amount.abs()));
            let card_local_id = credit.card_local_id.clone();
            let invoice_key = if bill_match {
                find_invoice_key(doc, card_local_id.as_deref(), credit.ext.amount.abs())
            } else {
                None
            };
            if !bill_match && invoice_key.is_none() {
                continue;
            }
            let Some(original) = tx_of(doc, &credit.local_id).cloned() else {
                continue;
            };
            let mut cancelled = original.clone();
            cancelled["status"] = json!("cancelled");
            if domain_put(doc, "transactions", cancelled).is_err() {
                continue;
            }
            let mut transfer = json!({
                "id": Uuid::new_v4().to_string(),
                "kind": "transfer",
                "accountId": source_account,
                "destinationAccountId": credit.local_account_id,
                "amount": credit.ext.amount.abs(),
                "date": credit.ext.date,
                "description": credit.ext.description,
                "status": "realized",
            });
            if let Some(key) = invoice_key {
                transfer["invoiceKey"] = json!(key);
            }
            if domain_put(doc, "transactions", transfer).is_ok() {
                used.insert(credit.local_id.clone());
                counts.auto_transfers += 1;
            }
        }
    }

    // 3) Estornos/reembolsos sinalizados contra a despesa original.
    for credit in imported.iter().filter(|t| direction_of(&t.ext) == "credit") {
        if !credit.ext.is_refund_signal() || !is_available(doc, &credit.local_id, &used) {
            continue;
        }
        let mut best: Option<String> = None;
        let mut best_distance = u32::MAX;
        for candidate in arr(doc, "transactions") {
            let cid = candidate["id"].as_str().unwrap_or("");
            if cid.is_empty()
                || cid == credit.local_id
                || candidate["kind"].as_str() != Some("expense")
                || candidate["accountId"].as_str() != Some(credit.local_account_id.as_str())
                || candidate["status"].as_str() == Some("cancelled")
                || candidate["status"].as_str() == Some("planned")
                || candidate["amount"].as_i64().unwrap_or(0) < credit.ext.amount.abs()
                || candidate["date"].as_str() > Some(credit.ext.date.as_str())
            {
                continue;
            }
            let previous_refunds: i64 = arr(doc, "transactions")
                .iter()
                .filter(|x| {
                    x["refundOf"].as_str() == Some(cid) && x["status"].as_str() != Some("cancelled")
                })
                .map(|x| x["amount"].as_i64().unwrap_or(0))
                .sum();
            if previous_refunds + credit.ext.amount.abs()
                > candidate["amount"].as_i64().unwrap_or(0)
            {
                continue;
            }
            let distance =
                date_days_between(&credit.ext.date, candidate["date"].as_str().unwrap_or(""))
                    .unwrap_or(i64::MAX);
            if (distance as u32) < best_distance {
                best_distance = distance as u32;
                best = Some(cid.to_string());
            }
        }
        if let Some(target_id) = best {
            if reconcile(doc, "refund", &credit.local_id, &target_id).is_ok() {
                used.insert(credit.local_id.clone());
                counts.auto_refunds += 1;
            }
        }
    }

    // 4) Duplicatas contra lançamentos locais não conciliados.
    for imp in imported {
        if !is_available(doc, &imp.local_id, &used) {
            continue;
        }
        let want_kind = if direction_of(&imp.ext) == "credit" {
            "income"
        } else {
            "expense"
        };
        let imp_norm = normalize_text(&imp.ext.description);
        let mut best: Option<String> = None;
        let mut best_distance = i64::MAX;
        for candidate in arr(doc, "transactions") {
            let cid = candidate["id"].as_str().unwrap_or("");
            if cid.is_empty()
                || !pre_existing_ids.contains(cid)
                || candidate["accountId"].as_str() != Some(imp.local_account_id.as_str())
                || candidate["kind"].as_str() != Some(want_kind)
                || candidate["amount"].as_i64() != Some(imp.ext.amount.abs())
                || !candidate["reconciliationId"].is_null()
                || candidate["status"].as_str() == Some("cancelled")
            {
                continue;
            }
            let Some(distance) =
                date_days_between(&imp.ext.date, candidate["date"].as_str().unwrap_or(""))
            else {
                continue;
            };
            if distance > 3 {
                continue;
            }
            let cand_norm = normalize_text(candidate["description"].as_str().unwrap_or(""));
            let similar = cand_norm == imp_norm
                || (!cand_norm.is_empty()
                    && !imp_norm.is_empty()
                    && (cand_norm.contains(&imp_norm) || imp_norm.contains(&cand_norm)));
            if !similar {
                continue;
            }
            if distance < best_distance {
                best_distance = distance;
                best = Some(cid.to_string());
            }
        }
        if let Some(target_id) = best {
            if reconcile(doc, "match", &imp.local_id, &target_id).is_ok() {
                used.insert(imp.local_id.clone());
                counts.auto_matches += 1;
            }
        }
    }

    // 5) Créditos de cartão sem despesa/fatura correspondente não viram receita.
    for imp in imported
        .iter()
        .filter(|t| t.is_card_account && direction_of(&t.ext) == "credit")
    {
        if !is_available(doc, &imp.local_id, &used) {
            continue;
        }
        if let Some(current) = tx_of(doc, &imp.local_id).cloned() {
            if current["kind"].as_str() == Some("income") {
                let mut cancelled = current.clone();
                cancelled["status"] = json!("cancelled");
                if domain_put(doc, "transactions", cancelled).is_ok() {
                    used.insert(imp.local_id.clone());
                    warnings.push(format!(
                        "Crédito de cartão '{}' sem despesa correspondente não foi lançado como receita.",
                        imp.ext.description
                    ));
                }
            }
        }
    }

    let _ = card_account_local;
    Ok(())
}

fn find_invoice_key(doc: &Value, card_local_id: Option<&str>, amount: i64) -> Option<String> {
    let snapshot = domain_snapshot(doc).ok()?;
    for invoice in snapshot["invoices"].as_array().cloned().unwrap_or_default() {
        if invoice["remaining"].as_i64() == Some(amount)
            && card_local_id
                .map(|c| invoice["cardId"].as_str() == Some(c))
                .unwrap_or(true)
        {
            return invoice["key"].as_str().map(str::to_string);
        }
    }
    None
}

fn adjust_initial_balances(
    doc: &mut Value,
    snapshot: &NormalizedSnapshot,
    account_local: &HashMap<String, String>,
    card_account_local: &HashMap<String, String>,
    counts: &mut RunCounts,
) -> Result<()> {
    let mut targets: HashMap<String, i64> = HashMap::new();
    for acc in &snapshot.accounts {
        if let (Some(local), Some(balance)) = (account_local.get(&acc.external_id), acc.balance) {
            targets.insert(local.clone(), balance);
        }
    }
    for card in &snapshot.cards {
        if let (Some(local), Some(balance)) =
            (card_account_local.get(&card.external_id), card.balance)
        {
            // `balance` já vem com sinal do provedor: dívida positiva vira
            // conta devedora (`-balance`); crédito excedente (negativo)
            // vira saldo positivo (`-balance` > 0), sem `abs()`.
            targets.insert(local.clone(), -balance);
        }
    }
    if targets.is_empty() {
        return Ok(());
    }
    let snap = domain_snapshot(doc)?;
    let balances = snap["summary"]["balances"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    for (local_id, target) in targets {
        let derived = balances
            .get(&local_id)
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if derived == target {
            continue;
        }
        if let Some(existing) = find_by_id(doc, "accounts", &local_id).cloned() {
            let initial = existing["initialBalance"].as_i64().unwrap_or(0);
            let mut item = existing.clone();
            item["initialBalance"] = json!(initial + (target - derived));
            domain_put(doc, "accounts", item)?;
            counts.accounts_updated += 1;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Operações de crédito (Fase 3.6): conta `loan` × passivo manual
// ---------------------------------------------------------------------------
//
// Decisão de modelagem (documentada também em docs/ARQUITETURA.md):
// - Com principal, taxa anual, prazo e data de início válidos, a operação
//   vira uma **conta `loan`** (o saldo devedor passa a ser calculado pelo
//   cronograma PRICE/SAC da Fase 3.3, sem lançamentos na conta).
// - Sem esses dados (taxa/prazo/início ausentes ou inválidos), a operação
//   vira um **passivo manual** (`assets` com `kind = "liability"`) cujo
//   valor é o saldo devedor informado pelo provedor, atualizado a cada
//   sincronização — nunca um cronograma inventado a partir de taxa zero.
// - O vínculo externo é `open_finance_links` com `kind = "loan"`
//   (único por conexão+externalId): reimportações/sincronizações repetidas
//   nunca duplicam o registro local, e a limpeza manual do registro pelo
//   usuário não é desfeita pela sincronização seguinte (como investimentos).
// - Mudança nos termos financeiros de uma operação já vinculada **não**
//   sobrescreve o local: vira revisão `loan_changed` (aprovar aplica os
//   novos termos; rejeitar reconhece o valor do provedor sem recriar a
//   revisão). Nome e, no passivo manual, saldo/vencimento são atualizações
//   seguras aplicadas diretamente, como contas/investimentos.

/// Termos suficientes para montar uma conta `loan` válida.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LoanPlan {
    pub principal: i64,
    pub annual_rate_bps: i64,
    pub term_months: i64,
    pub system: String,
    pub start_date: String,
    pub due_day: i64,
}

fn loan_currency(ext: &ExtLoan, warnings: &mut Vec<String>) -> String {
    valid_currency_or_brl(
        if ext.currency.trim().is_empty() {
            "BRL"
        } else {
            ext.currency.as_str()
        },
        warnings,
    )
}

fn loan_rate_bps(ext: &ExtLoan) -> Option<i64> {
    let text = ext.annual_rate_bps.as_deref()?.trim();
    let parsed = text
        .parse::<i64>()
        .ok()
        .or_else(|| text.parse::<f64>().ok().map(|v| v.round() as i64))?;
    if (0..=100_000).contains(&parsed) {
        Some(parsed)
    } else {
        None
    }
}

fn valid_civil_date(value: Option<&str>) -> Option<String> {
    let text = value?.trim();
    let parsed = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    if parsed.to_string() == text {
        Some(text.to_string())
    } else {
        None
    }
}

/// Monta o plano de conta `loan` quando a operação traz principal, taxa,
/// prazo e início válidos; `None` significa usar o passivo manual.
pub(crate) fn loan_plan(ext: &ExtLoan) -> Option<LoanPlan> {
    let principal = ext.principal.filter(|n| *n > 0)?;
    // Acima do limite exato de inteiro do domínio, o cronograma não é seguro.
    if principal > 9_007_199_254_740_991 {
        return None;
    }
    let annual_rate_bps = loan_rate_bps(ext)?;
    let term_months = ext.term_months.filter(|n| (1..=600).contains(n))?;
    let start_date = valid_civil_date(ext.start_date.as_deref())?;
    let start = NaiveDate::parse_from_str(&start_date, "%Y-%m-%d").ok()?;
    let due_day = ext
        .due_day
        .filter(|n| (1..=31).contains(n))
        .or_else(|| valid_civil_date(ext.next_due_date.as_deref()).map(|d| {
            NaiveDate::parse_from_str(&d, "%Y-%m-%d")
                .map(|parsed| parsed.day() as i64)
                .unwrap_or(start.day() as i64)
        }))
        .unwrap_or(start.day() as i64);
    let system = match ext.system.as_deref().unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "sac" => "sac".to_string(),
        _ => "price".to_string(),
    };
    Some(LoanPlan {
        principal,
        annual_rate_bps,
        term_months,
        system,
        start_date,
        due_day,
    })
}

fn loan_display_name(ext: &ExtLoan, institution_name: Option<&str>) -> String {
    if let Some(name) = ext.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return name.chars().take(120).collect();
    }
    match institution_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(institution) => format!(
            "Operação de crédito {}",
            institution.chars().take(90).collect::<String>()
        ),
        None => "Operação de crédito".to_string(),
    }
}

fn loan_outstanding(ext: &ExtLoan) -> i64 {
    ext.outstanding_balance
        .or(ext.principal)
        .map(|n| n.abs())
        .unwrap_or(0)
}

/// Cria o registro local de uma operação de crédito (conta `loan` ou
/// passivo manual) e devolve o id local criado.
fn create_loan_target(
    doc: &mut Value,
    ext: &ExtLoan,
    currency: &str,
    institution_name: Option<&str>,
    warnings: &mut Vec<String>,
) -> Result<String> {
    let name = loan_display_name(ext, institution_name);
    let local_id = Uuid::new_v4().to_string();
    if let Some(plan) = loan_plan(ext) {
        domain_put(
            doc,
            "accounts",
            json!({
                "id": local_id, "name": name, "type": "loan",
                "currency": currency, "initialBalance": 0,
                "loanPrincipal": plan.principal,
                "loanAnnualRateBps": plan.annual_rate_bps,
                "loanTermMonths": plan.term_months,
                "loanSystem": plan.system,
                "loanStartDate": plan.start_date,
                "loanDueDay": plan.due_day,
            }),
        )?;
    } else {
        let amount = loan_outstanding(ext);
        if ext.outstanding_balance.is_none() && ext.principal.is_none() {
            warnings.push(format!(
                "Operação de crédito '{name}' sem saldo informado; registrada como passivo manual com valor zero."
            ));
        }
        let mut item = json!({
            "id": local_id, "name": name, "kind": "liability",
            "amount": amount, "currency": currency,
            "date": clamp_date(ext.start_date.as_deref().unwrap_or("")),
        });
        if let Some(due) = valid_civil_date(ext.next_due_date.as_deref())
            .or_else(|| valid_civil_date(ext.final_due_date.as_deref()))
        {
            item["dueDate"] = json!(due);
        }
        domain_put(doc, "assets", item)?;
    }
    Ok(local_id)
}

/// Atualiza com segurança um passivo manual vinculado (nome, saldo e
/// vencimento são avaliações, como nos investimentos). Devolve `true` se
/// algo mudou.
fn update_liability_target(doc: &mut Value, ext: &ExtLoan, local_id: &str, institution_name: Option<&str>) -> Result<bool> {
    let Some(existing) = find_by_id(doc, "assets", local_id).cloned() else {
        return Ok(false);
    };
    let name = loan_display_name(ext, institution_name);
    let amount = loan_outstanding(ext);
    let due = valid_civil_date(ext.next_due_date.as_deref())
        .or_else(|| valid_civil_date(ext.final_due_date.as_deref()));
    let changed = existing["name"].as_str() != Some(name.as_str())
        || existing["amount"].as_i64() != Some(amount)
        || due.as_deref() != existing["dueDate"].as_str();
    if changed {
        let mut item = existing.clone();
        item["name"] = json!(name);
        item["amount"] = json!(amount);
        match &due {
            Some(due) => item["dueDate"] = json!(due),
            None => {
                if let Some(obj) = item.as_object_mut() {
                    obj.remove("dueDate");
                }
            }
        }
        domain_put(doc, "assets", item)?;
    }
    Ok(changed)
}

fn loan_target_category(doc: &Value, local_id: &str) -> Option<&'static str> {
    if find_by_id(doc, "accounts", local_id).is_some() {
        Some("loan_account")
    } else if find_by_id(doc, "assets", local_id).is_some() {
        Some("liability")
    } else {
        None
    }
}

fn previous_loan(ext_metadata: Option<&Value>, doc: &Value, local_id: &str) -> Option<ExtLoan> {
    if let Some(previous) = ext_metadata.and_then(|m| serde_json::from_value::<ExtLoan>(m.clone()).ok()) {
        if !previous.external_id.is_empty() {
            return Some(previous);
        }
    }
    // Sem metadados gravados (vínculo antigo): reconstrói o resumo do local.
    let summary = if let Some(account) = find_by_id(doc, "accounts", local_id) {
        json!({
            "description": account["name"],
            "amount": account["loanPrincipal"],
            "date": account["loanStartDate"],
            "direction": "debit",
        })
    } else if let Some(asset) = find_by_id(doc, "assets", local_id) {
        json!({
            "description": asset["name"],
            "amount": asset["amount"],
            "date": asset["date"],
            "direction": "debit",
        })
    } else {
        return None;
    };
    Some(ExtLoan {
        name: summary["description"].as_str().map(str::to_string),
        principal: summary["amount"].as_i64(),
        outstanding_balance: summary["amount"].as_i64(),
        start_date: summary["date"].as_str().map(str::to_string),
        ..Default::default()
    })
}

fn apply_loan(
    db: &Connection,
    doc: &mut Value,
    ext: &ExtLoan,
    institution_name: Option<&str>,
    ctx: &ApplyContext<'_>,
    counts: &mut RunCounts,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let currency = loan_currency(ext, warnings);
    let metadata = serde_json::to_value(ext).unwrap_or(Value::Null);
    let desired_category = if loan_plan(ext).is_some() {
        "loan_account"
    } else {
        "liability"
    };
    match store::link_local_id(db, ctx.connection_id, "loan", &ext.external_id)? {
        None => {
            let was_plan = loan_plan(ext).is_some();
            let local_id = create_loan_target(doc, ext, &currency, institution_name, warnings)?;
            if !was_plan {
                warnings.push(format!(
                    "Operação de crédito '{}' sem principal, taxa, prazo e início completos; registrada como passivo manual vinculado.",
                    loan_display_name(ext, institution_name)
                ));
            }
            store::upsert_link(
                db,
                ctx.connection_id,
                "loan",
                &ext.external_id,
                &local_id,
                Some(&metadata),
            )?;
            counts.loans_created += 1;
        }
        Some(local_id) => {
            let Some(category) = loan_target_category(doc, &local_id) else {
                // Registro local excluído pelo usuário: como investimentos,
                // a sincronização não o recria silenciosamente.
                return Ok(());
            };
            let previous_metadata =
                store::link_metadata(db, ctx.connection_id, "loan", &ext.external_id)?;
            let previous = previous_loan(previous_metadata.as_ref(), doc, &local_id);
            let name = loan_display_name(ext, institution_name);

            if desired_category == "liability" && category == "liability" {
                // Passivo manual: saldo/nome/vencimento são avaliações e
                // atualizam direto; os termos conhecidos entrando depois
                // não forçam revisão (a categoria segue passivo até haver
                // plano completo — aí vira loan_changed abaixo).
                if update_liability_target(doc, ext, &local_id, institution_name)? {
                    counts.loans_updated += 1;
                }
                store::upsert_link(
                    db,
                    ctx.connection_id,
                    "loan",
                    &ext.external_id,
                    &local_id,
                    Some(&metadata),
                )?;
                return Ok(());
            }

            let terms_changed = match &previous {
                Some(previous) => previous.terms_fingerprint() != ext.terms_fingerprint(),
                None => category != desired_category,
            };
            if category != desired_category || terms_changed {
                let before = previous
                    .as_ref()
                    .map(|p| p.summary())
                    .unwrap_or_else(|| json!({"description": name, "direction": "debit"}));
                let after = ext.summary();
                let summary = format!(
                    "{}: termos da operação de crédito mudaram no provedor (principal/saldo: {} → {})",
                    before["description"].as_str().unwrap_or("Operação de crédito"),
                    format_brl(before["amount"].as_i64().unwrap_or(0)),
                    format_brl(after["amount"].as_i64().unwrap_or(0)),
                );
                if store::insert_review(
                    db,
                    ctx.connection_id,
                    "loan_changed",
                    &ext.external_id,
                    Some(&local_id),
                    "Operação de crédito alterada",
                    &summary,
                    &before,
                    Some(&after),
                    Some(&metadata),
                    Some(&ext.terms_fingerprint()),
                )?
                .is_some()
                {
                    counts.reviews_created += 1;
                }
                return Ok(());
            }

            // Mesma categoria e mesmos termos: só o nome pode ter mudado
            // (atualização segura, como nas contas).
            if category == "loan_account" {
                if let Some(existing) = find_by_id(doc, "accounts", &local_id).cloned() {
                    if existing["name"].as_str() != Some(name.as_str()) {
                        let mut item = existing.clone();
                        item["name"] = json!(name);
                        domain_put(doc, "accounts", item)?;
                        counts.loans_updated += 1;
                    }
                }
            }
            store::upsert_link(
                db,
                ctx.connection_id,
                "loan",
                &ext.external_id,
                &local_id,
                Some(&metadata),
            )?;
        }
    }
    Ok(())
}

/// Aplica uma revisão `loan_changed` aprovada: atualiza os termos no mesmo
/// registro quando a categoria se mantém; quando a operação passa a ter
/// (ou deixa de ter) dados para conta `loan`, cria o novo registro,
/// move o vínculo e remove o antigo — tudo na transação do chamador.
pub fn apply_approved_loan_change(
    db: &Connection,
    doc: &mut Value,
    connection_id: &str,
    external_id: &str,
    local_id: &str,
    ext: &ExtLoan,
) -> Result<()> {
    let mut warnings: Vec<String> = Vec::new();
    let currency = loan_currency(ext, &mut warnings);
    let metadata = serde_json::to_value(ext).unwrap_or(Value::Null);
    let category = loan_target_category(doc, local_id)
        .ok_or("Registro local da operação de crédito não encontrado; ele pode ter sido excluído.")?;
    let desired = if loan_plan(ext).is_some() {
        "loan_account"
    } else {
        "liability"
    };
    if category == desired {
        if desired == "loan_account" {
            let plan = loan_plan(ext).ok_or("Termos da operação de crédito inválidos.")?;
            let existing = find_by_id(doc, "accounts", local_id).cloned().ok_or(
                "Registro local da operação de crédito não encontrado; ele pode ter sido excluído.",
            )?;
            let mut item = existing.clone();
            item["name"] = json!(loan_display_name(ext, None));
            item["loanPrincipal"] = json!(plan.principal);
            item["loanAnnualRateBps"] = json!(plan.annual_rate_bps);
            item["loanTermMonths"] = json!(plan.term_months);
            item["loanSystem"] = json!(plan.system);
            item["loanStartDate"] = json!(plan.start_date);
            item["loanDueDay"] = json!(plan.due_day);
            // Moeda de conta existente é fixa: se o provedor mudou a moeda,
            // recusar em vez de reinterpretar a dívida já registrada.
            if existing["currency"].as_str().unwrap_or("BRL") != currency {
                return Err(
                    "A moeda da operação de crédito mudou no provedor e não pode substituir a dívida local."
                        .into(),
                );
            }
            domain_put(doc, "accounts", item)?;
        } else {
            update_liability_target(doc, ext, local_id, None)?;
        }
        store::upsert_link(db, connection_id, "loan", external_id, local_id, Some(&metadata))?;
        return Ok(());
    }
    // Troca de categoria: cria o novo, move o vínculo e remove o antigo.
    let new_id = create_loan_target(doc, ext, &currency, None, &mut warnings)?;
    store::upsert_link(db, connection_id, "loan", external_id, &new_id, Some(&metadata))?;
    if category == "loan_account" {
        domain::execute(
            doc,
            json!({"type": "delete", "collection": "accounts", "id": local_id}),
        )?;
    } else {
        // `assets` não passa pelo delete genérico do domínio (guardas de
        // coleção): remove-se o registro aqui, com o mesmo tombstone que o
        // delete genérico gravaria, para a remoção propagar na
        // sincronização entre dispositivos sem ressuscitar o passivo.
        if let Some(list) = doc["assets"].as_array_mut() {
            list.retain(|v| v["id"].as_str() != Some(local_id));
        }
        if doc["syncTombstones"].as_array().is_none() {
            doc["syncTombstones"] = json!([]);
        }
        doc["syncTombstones"].as_array_mut().unwrap().push(json!({
            "id": Uuid::new_v4().to_string(),
            "collection": "assets",
            "recordId": local_id,
            "deletedAt": now_rfc3339(),
            "deviceId": "",
        }));
    }
    Ok(())
}

/// Classifica o erro do provedor no pós-falha de sincronização.
pub fn apply_provider_error(
    db: &Connection,
    connection_id: &str,
    error: &ProviderError,
) -> Result<()> {
    let now = now_rfc3339();
    let code = truncate(&error.code, 80);
    let message = truncate(&error.user_message(), 500);
    match error.kind {
        ProviderErrorKind::ConsentExpired => {
            store::update_consent(db, connection_id, Some("expired"), None, None, None)?;
            store::update_connection_fields(
                db,
                connection_id,
                Some("reconnect_required"),
                Some(Some("consent_expired")),
                None,
                None,
                Some(None),
                None,
                Some(Some(code.as_str())),
                Some(Some(message.as_str())),
                None,
            )?;
        }
        ProviderErrorKind::ConsentRevoked => {
            store::update_consent(
                db,
                connection_id,
                Some("revoked"),
                None,
                None,
                Some(Some(now.as_str())),
            )?;
            store::update_connection_fields(
                db,
                connection_id,
                Some("revoked"),
                Some(None),
                None,
                None,
                Some(None),
                None,
                Some(Some(code.as_str())),
                Some(Some(message.as_str())),
                None,
            )?;
        }
        ProviderErrorKind::Auth | ProviderErrorKind::NotFound => {
            store::update_connection_fields(
                db,
                connection_id,
                Some("reconnect_required"),
                Some(Some("provider_auth")),
                None,
                None,
                Some(None),
                None,
                Some(Some(code.as_str())),
                Some(Some(message.as_str())),
                None,
            )?;
        }
        _ => {
            let conn = store::load_connection(db, connection_id)?;
            let retry = conn.retry_count + 1;
            let retry_at = next_retry_at(retry);
            store::update_connection_fields(
                db,
                connection_id,
                Some("error"),
                Some(None),
                None,
                None,
                Some(Some(retry_at.as_str())),
                Some(retry),
                Some(Some(code.as_str())),
                Some(Some(message.as_str())),
                None,
            )?;
        }
    }
    Ok(())
}
