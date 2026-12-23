pub(crate) mod alerts;
pub(crate) mod amortization;
pub(crate) mod diagnosis;
pub(crate) mod employment;
pub(crate) mod family_planning;
pub(crate) mod scenarios;
pub(crate) mod simulators;
pub(crate) mod investment_analytics;
pub(crate) mod merchants;
pub(crate) mod tags;
pub(crate) mod planning_advanced;
mod planning;
mod portfolio;
use chrono::{Datelike, Months, NaiveDate};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub(crate) const COLLECTIONS: &[&str] = &[
    "accounts",
    "transactions",
    "categories",
    "members",
    "goals",
    "investments",
    "cards",
    "recurrences",
    "imports",
    "importBatches",
    "importRules",
    "investmentValuations",
    "rates",
    "prices",
    "assets",
    "positionBatches",
    "goalAllocations",
    "budgets",
    "reconciliations",
    "users",
    "goalContributions",
    "syncTombstones",
    "diagnosisSettings",
    "merchants",
    "tags",
    "indexSeries",
    "fundCompositions",
    "employmentProfiles",
    "scenarios",
    "successionPlans",
    "educationPlans",
    "alerts",
];

fn init(state: &mut Value) -> Result<(), String> {
    if state.is_null() {
        *state = json!({});
    }
    if !state.is_object() {
        return Err("Estado financeiro inválido".into());
    }
    for name in COLLECTIONS {
        if state.get(*name).is_none() {
            state[*name] = json!([]);
        }
        if !state[*name].is_array() {
            return Err(format!("Coleção inválida: {name}"));
        }
    }
    Ok(())
}
fn array<'a>(state: &'a Value, name: &str) -> &'a [Value] {
    state[name].as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn id(v: &Value) -> &str {
    v["id"].as_str().unwrap_or("")
}
fn exists(state: &Value, collection: &str, key: &str) -> bool {
    array(state, collection).iter().any(|v| id(v) == key)
}
fn add(a: i64, b: i64) -> Result<i64, String> {
    a.checked_add(b)
        .ok_or_else(|| "Valor excede o limite permitido".into())
}
fn check_transaction(state: &Value, item: &Value) -> Result<(), String> {
    // Fase 3.4: `tagIds[]` precisa referenciar tags existentes (vale para
    // `put`, importação, recorrência gerada e compra parcelada, que passam
    // todos por esta checagem).
    tags::validate_tag_ids(state, item)?;
    if let Some(category) = item["categoryId"].as_str().filter(|v| !v.is_empty()) {
        if !exists(state, "categories", category) {
            return Err("Categoria não encontrada".into());
        }
    }
    let amount = item["amount"]
        .as_i64()
        .filter(|n| *n > 0)
        .ok_or("Valor deve ser inteiro positivo em centavos")?;
    let _ = amount;
    let kind = item["kind"].as_str().ok_or("Tipo de transação ausente")?;
    if ![
        "income",
        "expense",
        "refund",
        "transfer",
        "investment_contribution",
        "investment_redemption",
    ]
    .contains(&kind)
    {
        return Err("Tipo de transação inválido".into());
    }
    let account = item["accountId"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or("Conta ausente")?;
    if !exists(state, "accounts", account) {
        return Err("Conta não encontrada".into());
    }
    let account_record = array(state, "accounts")
        .iter()
        .find(|a| id(a) == account)
        .cloned()
        .unwrap_or(Value::Null);
    // Fase 3.3: conta de financiamento/empréstimo não aceita movimentações —
    // o saldo devedor é calculado pelo cronograma de amortização.
    if account_record["type"].as_str() == Some("loan") {
        return Err("Conta de financiamento/empréstimo não aceita movimentações".into());
    }
    // Fase 3.2: em conta com múltiplos titulares, o `memberId` informado
    // precisa ser um dos titulares (sem `memberId`, fica não atribuído).
    family::validate_attribution_holder(&account_record, item)
        .map_err(|e| e.trim_end_matches('.').to_owned())?;
    if kind.starts_with("investment_") {
        let investment = item["investmentId"]
            .as_str()
            .ok_or("Investimento ausente")?;
        if !exists(state, "investments", investment) {
            return Err("Investimento não encontrado".into());
        }
    }
    if kind == "transfer" {
        let other = item["destinationAccountId"]
            .as_str()
            .filter(|v| !v.is_empty())
            .ok_or("Conta de destino ausente")?;
        let currency_of = |key: &str| {
            array(state, "accounts")
                .iter()
                .find(|a| id(a) == key)
                .and_then(|a| a["currency"].as_str())
                .unwrap_or("BRL")
        };
        if currency_of(other) != currency_of(account) {
            return Err("Transferências entre contas exigem a mesma moeda".into());
        }
        if other == account || !exists(state, "accounts", other) {
            return Err("Conta de destino inválida".into());
        }
    }
    if let Some(category) = item["categoryId"].as_str().filter(|x| !x.is_empty()) {
        if !exists(state, "categories", category) {
            return Err("Categoria não encontrada".into());
        }
    }
    if let Some(card_id) = item["cardId"].as_str().filter(|x| !x.is_empty()) {
        let card = array(state, "cards")
            .iter()
            .find(|c| id(c) == card_id)
            .ok_or("Cartão não encontrado")?;
        if card["accountId"] != account {
            return Err("Conta do cartão inválida".into());
        }
    }
    if let Some(status) = item["status"].as_str() {
        if !["planned", "cancelled", "realized"].contains(&status) {
            return Err("Estado da movimentação inválido".into());
        }
    }
    if let Some(date) = item["date"].as_str() {
        chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| "Data inválida")?;
    } else {
        return Err("Data ausente".into());
    }
    Ok(())
}
fn month_day(date: NaiveDate, day: u32) -> NaiveDate {
    let first = date.with_day(1).unwrap();
    let next = first.checked_add_months(Months::new(1)).unwrap();
    let last = (next - chrono::Duration::days(1)).day();
    first.with_day(day.min(last)).unwrap()
}
use crate::family::{self, Viewer};

fn snapshot(state: &Value) -> Result<Value, String> {
    snapshot_at(state, None)
}
/// Snapshot puro (sem redação por perfil), usado por family::redact_for_viewer
/// para calcular agregados de outros integrantes.
pub(crate) fn snapshot_raw(state: &Value) -> Result<Value, String> {
    snapshot_core(state, None)
}
fn snapshot_at(state: &Value, as_of: Option<&str>) -> Result<Value, String> {
    snapshot_core(state, as_of)
}
/// Snapshot visível para o perfil informado (`None` = modo legado sem perfis).
fn snapshot_view(
    state: &Value,
    as_of: Option<&str>,
    viewer: Option<&Viewer>,
) -> Result<Value, String> {
    match viewer {
        None => {
            let mut result = snapshot_core(state, as_of)?;
            let privacy = family::legacy_privacy();
            family::enrich(state, &mut result, &privacy)?;
            Ok(result)
        }
        Some(v) => {
            let (working, privacy) = family::redact_for_viewer(state, v)?;
            let mut result = snapshot_core(&working, as_of)?;
            family::enrich(&working, &mut result, &privacy)?;
            Ok(result)
        }
    }
}
fn snapshot_core(state: &Value, as_of: Option<&str>) -> Result<Value, String> {
    let mut result = state.clone();
    result["asOf"] = json!(chrono::Local::now().date_naive().to_string());
    let mut balances = HashMap::<String, i64>::new();
    for account in array(state, "accounts") {
        // Conta `loan`: saldo de lançamentos é sempre zero (o devedor é
        // calculado pelo cronograma e exposto em `portfolio`/na conta).
        let initial = if account["type"].as_str() == Some("loan") {
            0
        } else {
            account["initialBalance"].as_i64().unwrap_or(0)
        };
        balances.insert(id(account).to_owned(), initial);
    }
    let mut projected = balances.clone();
    let today = chrono::Local::now().date_naive();
    let mut monthly = BTreeMap::<String, (i64, i64)>::new();
    let mut flow_partial = false;
    let mut converted = Vec::new();
    let mut invoices = BTreeMap::<String, Value>::new();
    for tx in array(state, "transactions") {
        check_transaction(state, tx)?;
        let mut converted_tx = tx.clone();
        // Fase 3.4: o snapshot sempre expõe `tagIds[]` deduplicado
        // (lançamento antigo sem o campo aparece sem tags, nunca sem o campo).
        converted_tx["tagIds"] = json!(tags::display_tag_ids(tx));
        converted_tx["amountBrl"] = json!(portfolio::brl(
            state,
            tx["accountId"].as_str().unwrap_or(""),
            tx["date"].as_str().unwrap_or(""),
            tx["amount"].as_i64().unwrap_or(0)
        )?);
        converted.push(converted_tx);
        if tx["status"] == "cancelled" {
            continue;
        }
        let date = NaiveDate::parse_from_str(tx["date"].as_str().unwrap_or(""), "%Y-%m-%d")
            .map_err(|_| "Data inválida")?;
        let amount = tx["amount"].as_i64().ok_or("Valor inválido")?;
        let kind = tx["kind"].as_str().unwrap_or("");
        let account = tx["accountId"].as_str().unwrap_or("");
        let delta = if kind == "income" || kind == "refund" || kind == "investment_redemption" {
            amount
        } else {
            -amount
        };
        *projected.get_mut(account).ok_or("Conta não encontrada")? =
            add(*projected.get(account).unwrap(), delta)?;
        if kind == "transfer" {
            let dest = tx["destinationAccountId"].as_str().ok_or("Conta ausente")?;
            *projected.get_mut(dest).ok_or("Conta não encontrada")? =
                add(*projected.get(dest).unwrap(), amount)?;
        }
        if date <= today && tx["status"] != "planned" {
            let entry = monthly.entry(date.format("%Y-%m").to_string()).or_default();
            if kind == "income" || kind == "expense" || kind == "refund" {
                if let Some(brl) = portfolio::brl(state, account, &date.to_string(), amount)? {
                    if kind == "income" {
                        entry.0 = add(entry.0, brl)?;
                    } else {
                        entry.1 = add(entry.1, if kind == "refund" { -brl } else { brl })?;
                    }
                } else {
                    flow_partial = true;
                }
            }
        }
        if kind == "expense" {
            if let Some(card) = array(state, "cards")
                .iter()
                .find(|c| c["accountId"] == tx["accountId"])
            {
                let closing = card["closingDay"].as_u64().unwrap_or(1) as u32;
                let due = card["dueDay"].as_u64().unwrap_or(1) as u32;
                let close = month_day(date, closing);
                let close = if date > close {
                    month_day(
                        date.checked_add_months(Months::new(1))
                            .ok_or("Data inválida")?,
                        closing,
                    )
                } else {
                    close
                };
                let due_month = if due <= closing {
                    close
                        .checked_add_months(Months::new(1))
                        .ok_or("Data inválida")?
                } else {
                    close
                };
                let due_date = month_day(due_month, due);
                let key = format!("{}:{}", id(card), close.format("%Y-%m"));
                let invoice=invoices.entry(key.clone()).or_insert(json!({"key":key,"cardId":id(card),"accountId":card["accountId"],"closingDate":close.format("%Y-%m-%d").to_string(),"dueDate":due_date.format("%Y-%m-%d").to_string(),"total":0,"paid":0}));
                invoice["total"] = json!(add(invoice["total"].as_i64().unwrap(), amount)?);
            }
        }
    }
    for tx in array(state, "transactions") {
        if let Some(key) = tx["invoiceKey"].as_str().filter(|s| !s.is_empty()) {
            let invoice = invoices
                .get_mut(key)
                .ok_or("Pagamento possui fatura inexistente")?;
            if tx["kind"] != "transfer" || tx["destinationAccountId"] != invoice["accountId"] {
                return Err("Pagamento de fatura inválido".into());
            }
            if tx["status"] != "cancelled"
                && tx["status"] != "planned"
                && tx["date"].as_str().unwrap_or("")
                    <= today.format("%Y-%m-%d").to_string().as_str()
            {
                invoice["paid"] = json!(add(
                    invoice["paid"].as_i64().unwrap(),
                    tx["amount"].as_i64().ok_or("Valor inválido")?
                )?);
            }
        }
    }
    // Créditos de estornos são associados à fatura original da compra.
    for refund in array(state, "transactions").iter().filter(|t| {
        t["kind"] == "refund"
            && t["status"] != "cancelled"
            && t["status"] != "planned"
            && t["date"].as_str().unwrap_or("") <= today.to_string().as_str()
    }) {
        if let Some(original) = array(state, "transactions")
            .iter()
            .find(|t| id(t) == refund["refundOf"].as_str().unwrap_or(""))
        {
            if let Some(card) = array(state, "cards")
                .iter()
                .find(|c| c["accountId"] == original["accountId"])
            {
                let date =
                    NaiveDate::parse_from_str(original["date"].as_str().unwrap_or(""), "%Y-%m-%d")
                        .map_err(|_| "Data inválida")?;
                let day = card["closingDay"].as_u64().unwrap_or(1) as u32;
                let close = month_day(date, day);
                let close = if date > close {
                    month_day(
                        date.checked_add_months(Months::new(1))
                            .ok_or("Data inválida")?,
                        day,
                    )
                } else {
                    close
                };
                let key = format!("{}:{}", id(card), close.format("%Y-%m"));
                if let Some(invoice) = invoices.get_mut(&key) {
                    invoice["total"] = json!(add(
                        invoice["total"].as_i64().unwrap(),
                        -refund["amount"].as_i64().unwrap_or(0)
                    )?);
                }
            }
        }
    }
    let invoices: Vec<Value> = invoices
        .into_values()
        .map(|mut invoice| {
            let total = invoice["total"].as_i64().unwrap();
            let paid = invoice["paid"].as_i64().unwrap();
            invoice["remaining"] = json!(total.saturating_sub(paid).max(0));
            invoice["credit"] = json!(paid.saturating_sub(total).max(0));
            invoice
        })
        .collect();
    result["invoices"] = json!(invoices);
    result["transactions"] = json!(converted);
    let mut months = std::collections::BTreeSet::new();
    for tx in array(state, "transactions")
        .iter()
        .chain(array(state, "investmentValuations"))
        .chain(array(state, "prices"))
        .chain(array(state, "rates"))
        .chain(array(state, "assets"))
    {
        let d = tx["date"].as_str().unwrap_or("");
        if d <= today.to_string().as_str()
            && tx["status"] != "cancelled"
            && tx["status"] != "planned"
        {
            if let Some(m) = d.get(..7) {
                months.insert(m.to_string());
            }
        }
    }
    for m in monthly.keys() {
        months.insert(m.clone());
    }
    let mut history = Vec::new();
    for month in months {
        let first = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d")
            .map_err(|_| "Data inválida")?;
        let end = first
            .checked_add_months(Months::new(1))
            .and_then(|d| d.pred_opt())
            .ok_or("Data inválida")?
            .min(today)
            .to_string();
        let balances = portfolio::balances_at(state, &end)?;
        let report = portfolio::report(state, &end, &balances, false)?;
        let (income, expense) = monthly.get(&month).copied().unwrap_or_default();
        history.push(json!({"month":month,"income":income,"expense":expense,"net":add(income,-expense)?,"netWorth":report["netWorth"],"cash":if report["partial"]==true {Value::Null}else{report["cash"].clone()},"investments":if report["partial"]==true {Value::Null}else{report["investments"].clone()},"partial":report["partial"]}));
    }
    result["monthlyHistory"] = json!(history);
    let (mut income, mut expense) = (0_i64, 0_i64);
    let mut postings = Vec::new();
    for tx in array(state, "transactions") {
        if matches!(tx["status"].as_str(), Some("planned" | "cancelled"))
            || tx["date"].as_str().unwrap_or("") > today.format("%Y-%m-%d").to_string().as_str()
        {
            continue;
        }
        check_transaction(state, tx)?;
        let amount = tx["amount"].as_i64().unwrap();
        let account = tx["accountId"].as_str().unwrap();
        let kind = tx["kind"].as_str().unwrap();
        let delta = if kind == "income" || kind == "refund" || kind == "investment_redemption" {
            amount
        } else {
            -amount
        };
        let balance = balances.get_mut(account).ok_or("Conta não encontrada")?;
        *balance = add(*balance, delta)?;
        let counterpart = if kind == "transfer" {
            tx["destinationAccountId"].as_str().unwrap()
        } else if kind == "income" {
            "income"
        } else if kind.starts_with("investment_") {
            tx["investmentId"].as_str().unwrap()
        } else {
            "expense"
        };
        if kind == "transfer" {
            let target = balances
                .get_mut(counterpart)
                .ok_or("Conta não encontrada")?;
            *target = add(*target, amount)?;
        } else if kind == "income" || kind == "expense" || kind == "refund" {
            if let Some(brl) = portfolio::brl(state, account, tx["date"].as_str().unwrap(), amount)?
            {
                if kind == "income" {
                    income = add(income, brl)?;
                } else {
                    expense = add(expense, if kind == "refund" { -brl } else { brl })?;
                }
            }
        }
        postings.push(json!({"transactionId":id(tx),"accountId":account,"amount":delta}));
        postings.push(json!({"transactionId":id(tx),"accountId":counterpart,"amount":-delta}));
    }
    result["summary"] = json!({"balances":balances,"projectedBalances":projected,"income":income,"expense":expense,"net":add(income,-expense)?});
    result["postings"] = json!(postings);
    // goalProgress, alocações efetivas, orçamento e compatibilidade são
    // derivados em planning::enrich (legado sintetizado sem dupla contagem).
    result["summary"]["flowPartial"] = json!(flow_partial);
    let current = today.to_string();
    let report = portfolio::report(state, &current, &balances, true)?;
    for k in ["cash", "investments", "netWorth", "partial"] {
        result["summary"][k] = report[k].clone()
    }
    result["portfolio"] = match as_of {
        Some(d) if d != current => {
            portfolio::report(state, d, &portfolio::balances_at(state, d)?, true)?
        }
        _ => report,
    };
    planning::enrich(state, &mut result)?;
    // Fase 3.2: o snapshot sempre expõe `memberIds` derivado (conta antiga
    // sem o campo deriva do `memberId` legado, sem regravá-la).
    if let Some(accounts) = result["accounts"].as_array_mut() {
        for account in accounts.iter_mut() {
            let holders = family::account_holders(account);
            if let Some(obj) = account.as_object_mut() {
                obj.insert("memberIds".into(), json!(holders));
            }
        }
    }
    // Fase 4.4: o snapshot expõe o regime de tributação efetivo de cada
    // investimento (registro legado sem o campo ⇒ `unknown`, sem presumir
    // isenção), sem regravá-lo no documento.
    if let Some(investments) = result["investments"].as_array_mut() {
        for investment in investments.iter_mut() {
            let regime = portfolio::effective_tax_regime(investment);
            if let Some(obj) = investment.as_object_mut() {
                obj.insert("taxRegime".into(), json!(regime));
            }
        }
    }
    // Fase 3.3: saldo devedor atual, próxima parcela e cronograma das contas
    // `loan` (antes do diagnóstico, que usa o cronograma nos vencimentos).
    amortization::enrich_loan_accounts(state, &mut result)?;
    // Fase 1: diagnóstico, métricas do dashboard, vencimentos, distribuição
    // e alertas — sempre sobre este snapshot (já redigido, quando há perfil).
    diagnosis::enrich(state, &mut result)?;
    // Fase 8B: mescla os alertas determinísticos com o estado persistido
    // (lido/dispensado) por chave estável; falha de sincronização e
    // relatórios são anexados pelo cofre sobre esta mesma lista.
    alerts::enrich(state, &mut result);
    // Fase 4A: analíticos de investimentos (benchmarks/CDI/IPCA, retorno
    // real, risco, concentração, liquidez, calendário e proventos) —
    // somente leitura, derivados deste snapshot já redigido.
    investment_analytics::enrich(state, &mut result)?;
    // Fase 7A: padrões familiares, resumo sucessório e projeções de
    // educação — somente leitura sobre este snapshot já redigido.
    family_planning::enrich(&mut result)?;
    Ok(result)
}

pub fn execute(state: &mut Value, action: Value) -> Result<Value, String> {
    execute_as(state, action, None)
}

/// Executa uma ação em nome de um perfil. `viewer == None` mantém o modo
/// legado (sem perfis cadastrados) e é usado pelos testes e módulos internos.
pub fn execute_as(
    state: &mut Value,
    action: Value,
    viewer: Option<&Viewer>,
) -> Result<Value, String> {
    let mut next = state.clone();
    init(&mut next)?;
    let kind = action["type"].as_str().unwrap_or("");
    if kind == "snapshot" || kind.is_empty() {
        return snapshot_view(&next, action["date"].as_str(), viewer);
    }
    family::authorize_read(&action, viewer)?;
    let read_only = matches!(
        kind,
        "simulate"
            | "monte_carlo"
            | "retirement_plan"
            | "real_estate_plan"
            | "expense_split_preview"
            | "simulate_debt"
            | "simulate_cash_flow"
            | "simulate_career"
            | "simulate_monte_carlo"
            | "simulate_retirement_mc"
            | "simulate_income_loss"
    );
    if !read_only {
        family::authorize(&next, &action, viewer)?;
    }
    if matches!(kind, "alert_read" | "alert_dismiss" | "alert_reopen") {
        // Fase 8B: estado de alerta pelo fluxo normal (autorização +
        // auditoria no cofre), sem tocar dados financeiros. Alertas do
        // núcleo (diagnóstico/orçamento/metas/faturas) são conferidos
        // contra as condições recalculadas sobre a visão redigida do
        // perfil — id invisível/inexistente é recusado sem vazar
        // existência. Falha de sincronização e relatório proativo são
        // gerados pelo cofre (tabelas locais), então aqui só a forma é
        // validada; o snapshot só aplica o estado a condições reais.
        let payload = action
            .get("alert")
            .filter(|v| v.is_object())
            .cloned()
            .ok_or("Alerta ausente")?;
        let payload_kind = payload["kind"].as_str().unwrap_or("");
        let payload_id = payload["id"].as_str().unwrap_or("").to_owned();
        if payload_id.is_empty() || payload_id.chars().count() > alerts::MAX_ID_CHARS {
            return Err("Alerta não encontrado".into());
        }
        let status = match kind {
            "alert_read" => "read",
            "alert_dismiss" => "dismissed",
            _ => "unread",
        };
        let condition = if matches!(payload_kind, "sync_failure" | "report_new" | "backup_missing") {
            if !alerts::KINDS.contains(&payload_kind) {
                return Err("Tipo de alerta inválido".into());
            }
            payload.clone()
        } else {
            let view = snapshot_view(&next, None, viewer)?;
            let found = view["alerts"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .find(|a| a["id"].as_str() == Some(payload_id.as_str()));
            match found {
                Some(c) => c,
                None => return Err("Alerta não encontrado (ou não está ativo para este perfil)".into()),
            }
        };
        alerts::set_status(
            &mut next,
            &condition,
            status,
            action["deviceId"].as_str(),
        )?;
        let result = snapshot_view(&next, None, viewer)?;
        *state = next;
        return Ok(result);
    }
    if kind == "reconcile" {
        let source_id = action["sourceId"]
            .as_str()
            .ok_or("Lançamento de origem ausente")?;
        if action["kind"] == "accept" {
            let source = array(&next, "transactions")
                .iter()
                .find(|x| id(x) == source_id)
                .cloned()
                .ok_or("Origem não encontrada")?;
            if source["importBatchId"].as_str().is_none() || !source["reconciliationId"].is_null() {
                return Err("Lançamento indisponível".into());
            }
            let rid = Uuid::new_v4().to_string();
            let mut after = source.clone();
            after["reconciliationId"] = json!(rid);
            for x in next["transactions"].as_array_mut().unwrap() {
                if id(x) == source_id {
                    *x = after.clone()
                }
            }
            next["reconciliations"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":rid,"kind":"accept","source":source,"resultSource":after}));
            let result = snapshot_view(&next, None, viewer)?;
            *state = next;
            return Ok(result);
        }
        let target_id = action["targetId"]
            .as_str()
            .ok_or("Lançamento correspondente ausente")?;
        if source_id == target_id {
            return Err("Selecione lançamentos diferentes".into());
        }
        let source = array(&next, "transactions")
            .iter()
            .find(|x| id(x) == source_id)
            .cloned()
            .ok_or("Origem não encontrada")?;
        let target = array(&next, "transactions")
            .iter()
            .find(|x| id(x) == target_id)
            .cloned()
            .ok_or("Correspondência não encontrada")?;
        if source["importBatchId"].as_str().is_none()
            || !source["reconciliationId"].is_null()
            || (!target["reconciliationId"].is_null() && action["kind"] != "refund")
            || source["status"] == "cancelled"
            || target["status"] == "cancelled"
        {
            return Err("Lançamentos indisponíveis para conciliação".into());
        }
        if array(&next, "transactions").iter().any(|t| {
            t["refundOf"] == source_id || (action["kind"] != "refund" && t["refundOf"] == target_id)
        }) {
            return Err("Desfaça os estornos antes de mudar o vínculo da despesa".into());
        }
        let operation = action["kind"].as_str().ok_or("Tipo ausente")?;
        let mut a = source.clone();
        let mut b = target.clone();
        match operation {
            "refund" => {
                if source["kind"] != "income"
                    || target["status"] == "planned"
                    || target["kind"] != "expense"
                    || source["accountId"] != target["accountId"]
                    || source["date"].as_str() < target["date"].as_str()
                {
                    return Err("Estorno requer crédito posterior à despesa na mesma conta".into());
                }
                let previous: i64 = array(&next, "transactions")
                    .iter()
                    .filter(|x| x["refundOf"] == target_id && x["status"] != "cancelled")
                    .map(|x| x["amount"].as_i64().unwrap_or(0))
                    .sum();
                if source["amount"].as_i64().unwrap_or(0)
                    > target["amount"].as_i64().unwrap_or(0) - previous
                {
                    return Err("Estornos excedem o valor da despesa".into());
                }
                a["kind"] = json!("refund");
                a["refundOf"] = json!(target_id);
                a["categoryId"] = target["categoryId"].clone();
            }
            "transfer" => {
                let (expense, income) = if source["kind"] == "expense" && target["kind"] == "income"
                {
                    (&source, &target)
                } else if target["kind"] == "expense" && source["kind"] == "income" {
                    (&target, &source)
                } else {
                    return Err("Transferência requer uma saída e uma entrada".into());
                };
                if expense["amount"] != income["amount"]
                    || expense["accountId"] == income["accountId"]
                {
                    return Err("Contas ou valores incompatíveis".into());
                }
                let mut transfer = expense.clone();
                transfer["kind"] = json!("transfer");
                transfer["destinationAccountId"] = income["accountId"].clone();
                check_transaction(&next, &transfer)?;
                if id(expense) == source_id {
                    a = transfer;
                    b["status"] = json!("cancelled")
                } else {
                    b = transfer;
                    a["status"] = json!("cancelled")
                }
            }
            "match" => {
                if target["kind"] == "transfer"
                    && array(&next, "reconciliations").iter().any(|r| {
                        r["kind"] == "match"
                            && id(&r["target"]) == target_id
                            && r["source"]["accountId"] == source["accountId"]
                    })
                {
                    return Err("Este lado da transferência já foi conciliado".into());
                }
                let same_account = if target["kind"] == "transfer" {
                    if source["kind"] == "expense" {
                        source["accountId"] == target["accountId"]
                    } else {
                        source["accountId"] == target["destinationAccountId"]
                    }
                } else {
                    source["accountId"] == target["accountId"]
                };
                if !same_account || source["amount"] != target["amount"] {
                    return Err("Conta ou valor incompatível".into());
                }
                let compatible = source["kind"] == target["kind"]
                    || (source["kind"] == "expense"
                        && (target["kind"] == "transfer"
                            || target["kind"] == "investment_contribution"))
                    || (source["kind"] == "income"
                        && (target["kind"] == "transfer"
                            || target["kind"] == "investment_redemption"));
                if !compatible {
                    return Err("Tipos incompatíveis".into());
                }
                a["status"] = json!("cancelled");
                if target["status"] == "planned" {
                    b["status"] = json!("realized");
                }
            }
            _ => return Err("Tipo de conciliação ainda não suportado".into()),
        }
        let rid = Uuid::new_v4().to_string();
        a["reconciliationId"] = json!(rid);
        if operation != "refund" && !(operation == "match" && target["kind"] == "transfer") {
            b["reconciliationId"] = json!(rid);
        }
        for item in next["transactions"].as_array_mut().unwrap() {
            if id(item) == source_id {
                *item = a.clone()
            } else if id(item) == target_id {
                *item = b.clone()
            }
        }
        next["reconciliations"].as_array_mut().unwrap().push(json!({"id":rid,"kind":operation,"source":source,"target":target,"resultSource":a,"resultTarget":b}));
        let result = snapshot_view(&next, None, viewer)?;
        *state = next;
        return Ok(result);
    }
    if kind == "undo_reconciliation" {
        let rid = action["reconciliationId"]
            .as_str()
            .ok_or("Conciliação ausente")?;
        let record = array(&next, "reconciliations")
            .iter()
            .find(|r| id(r) == rid)
            .cloned()
            .ok_or("Conciliação não encontrada")?;
        if array(&next, "reconciliations").iter().any(|r| {
            id(r) != rid
                && id(&r["target"]) == id(&record["target"])
                && !record["target"].is_null()
                && record["target"]["status"] == "planned"
        }) {
            return Err("Desfaça primeiro a conciliação posterior da transferência".into());
        }
        if record["kind"] != "refund"
            && array(&next, "transactions").iter().any(|t| {
                t["refundOf"]
                    .as_str()
                    .is_some_and(|key| key == id(&record["source"]) || key == id(&record["target"]))
            })
        {
            return Err("Desfaça primeiro os estornos dessa despesa".into());
        }
        for (before, after) in [("source", "resultSource"), ("target", "resultTarget")] {
            if record[before].is_null() {
                continue;
            }
            let current = array(&next, "transactions")
                .iter()
                .find(|x| id(x) == id(&record[before]))
                .ok_or("Lançamento não encontrado")?;
            if *current != record[after] {
                return Err("Lançamento alterado após conciliação".into());
            }
        }
        for item in next["transactions"].as_array_mut().unwrap() {
            if id(item) == id(&record["source"]) {
                *item = record["source"].clone()
            } else if id(item) == id(&record["target"]) {
                *item = record["target"].clone()
            }
        }
        next["reconciliations"]
            .as_array_mut()
            .unwrap()
            .retain(|x| id(x) != rid);
        let result = snapshot_view(&next, None, viewer)?;
        *state = next;
        return Ok(result);
    }
    if kind == "simulate" {
        // Somente leitura: nunca atribui `next` a `state`.
        return match viewer {
            None => {
                let mut result = planning::simulate(&next, &action)?;
                let privacy = family::legacy_privacy();
                family::enrich(&next, &mut result, &privacy)?;
                Ok(result)
            }
            Some(v) => {
                let (working, privacy) = family::redact_for_viewer(&next, v)?;
                let mut result = planning::simulate(&working, &action)?;
                family::enrich(&working, &mut result, &privacy)?;
                Ok(result)
            }
        };
    }
    if matches!(
        kind,
        "simulate_debt"
            | "simulate_cash_flow"
            | "simulate_career"
            | "simulate_monte_carlo"
            | "simulate_retirement_mc"
            | "simulate_income_loss"
    ) {
        // Fase 5.1: simuladores somente leitura sobre o snapshot redigido do
        // perfil ativo (fallback de renda/carteira sem gravar nada); nunca
        // atribuem `next` a `state`. `simulate_monte_carlo` é o Monte Carlo
        // de acumulação estendido (parâmetro opcional `unemployment`) sobre
        // o mesmo núcleo de `monte_carlo`.
        let mut snap = snapshot_view(&next, None, viewer)?;
        let (key, value) = match kind {
            "simulate_debt" => ("debtSimulation", simulators::simulate_debt(&snap, &action)?),
            "simulate_cash_flow" => {
                ("cashFlowScenario", simulators::simulate_cash_flow(&snap, &action)?)
            }
            "simulate_career" => {
                ("careerComparison", simulators::simulate_career(&snap, &action)?)
            }
            "simulate_monte_carlo" => {
                ("monteCarloExtended", planning_advanced::monte_carlo(&action)?)
            }
            "simulate_income_loss" => (
                "incomeLossSimulation",
                simulators::simulate_income_loss(&snap, &action)?,
            ),
            _ => (
                "retirementMonteCarlo",
                simulators::simulate_retirement_monte_carlo(&action)?,
            ),
        };
        snap[key] = value;
        return Ok(snap);
    }
    if matches!(kind, "monte_carlo" | "retirement_plan" | "real_estate_plan") {
        // Simulações avançadas: somente leitura, nunca alteram o documento.
        let (key, value) = match kind {
            "monte_carlo" => ("monteCarlo", planning_advanced::monte_carlo(&action)?),
            "retirement_plan" => ("retirement", planning_advanced::retirement(&action)?),
            _ => ("realEstate", planning_advanced::real_estate(&action)?),
        };
        let mut snap = snapshot_view(&next, None, viewer)?;
        snap[key] = value;
        return Ok(snap);
    }
    if kind == "expense_split_preview" {
        let (working, privacy) = match viewer {
            Some(v) => family::redact_for_viewer(&next, v)?,
            None => (next.clone(), family::legacy_privacy()),
        };
        let preview = family::expense_split_preview(&working, &action)?;
        let mut snap = snapshot_core(&working, None)?;
        family::enrich(&working, &mut snap, &privacy)?;
        snap["expenseSplitPreview"] = preview;
        return Ok(snap);
    }
    if kind == "import_index_series" {
        // Fase 4A: importação em lote de pontos de índice (CSV da UI);
        // valida o lote inteiro sobre a cópia antes de gravar qualquer ponto.
        investment_analytics::import_index_series(
            &mut next,
            &action,
            viewer,
            action["deviceId"].as_str(),
        )?;
        let result = snapshot_view(&next, None, viewer)?;
        *state = next;
        return Ok(result);
    }
    if kind == "import_fund_compositions" {
        // Fase 4.6: importação em lote de composições de fundos (CSV da
        // UI, já agrupado por símbolo); valida o lote inteiro sobre a
        // cópia antes de gravar qualquer composição.
        investment_analytics::import_fund_compositions(
            &mut next,
            &action,
            viewer,
            action["deviceId"].as_str(),
        )?;
        let result = snapshot_view(&next, None, viewer)?;
        *state = next;
        return Ok(result);
    }
    if portfolio::handle(&mut next, &action)? {
        let result = snapshot_view(&next, None, viewer)?;
        *state = next;
        return Ok(result);
    }
    if kind == "generate_recurrence" {
        let recurrence_id = action["id"].as_str().ok_or("Recorrência ausente")?;
        let date = action["date"].as_str().ok_or("Data ausente")?;
        chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| "Data inválida")?;
        let recurrence = array(&next, "recurrences")
            .iter()
            .find(|v| id(v) == recurrence_id)
            .cloned()
            .ok_or("Recorrência não encontrada")?;
        if array(&next, "transactions")
            .iter()
            .any(|v| v["recurrenceId"] == recurrence_id && v["date"] == date)
        {
            return Err("Lançamento desta data já existe".into());
        }
        // The anchor survives February and other short months.
        if date >= recurrence["date"].as_str().unwrap_or("") {
            let due = NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| "Data inválida")?;
            let anchor = recurrence["anchorDay"].as_u64().unwrap_or(due.day() as u64) as u32;
            let following = match recurrence["frequency"].as_str() {
                Some("weekly") => due.checked_add_days(chrono::Days::new(7)),
                frequency => due
                    .checked_add_months(Months::new(if frequency == Some("annual") {
                        12
                    } else {
                        1
                    }))
                    .map(|d| month_day(d, anchor)),
            }
            .ok_or("Data inválida")?;
            let rule = next["recurrences"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|r| id(r) == recurrence_id)
                .unwrap();
            rule["date"] = json!(following.to_string());
            rule["anchorDay"] = json!(anchor);
        }
        let mut item = recurrence;
        item["id"] = json!(Uuid::new_v4().to_string());
        item["recurrenceId"] = json!(recurrence_id);
        item["date"] = json!(date);
        tags::normalize_tag_ids(&next, &mut item)?;
        check_transaction(&next, &item)?;
        next["transactions"].as_array_mut().unwrap().push(item);
        let result = snapshot_view(&next, None, viewer)?;
        *state = next;
        return Ok(result);
    }
    if kind == "installment_purchase" {
        let mut item = action.get("item").cloned().ok_or("Compra ausente")?;
        tags::normalize_tag_ids(&next, &mut item)?;
        check_transaction(&next, &item)?;
        if item["kind"] != "expense" {
            return Err("Compra deve ser uma despesa".into());
        }
        let card = array(&next, "cards")
            .iter()
            .find(|c| c["id"] == item["cardId"])
            .ok_or("Cartão não encontrado")?;
        if card["accountId"] != item["accountId"] {
            return Err("Conta do cartão inválida".into());
        }
        let count = item["installmentCount"]
            .as_u64()
            .filter(|n| (1..=120).contains(n))
            .ok_or("Número de parcelas inválido")?;
        let amount = item["amount"].as_i64().unwrap();
        if amount < count as i64 {
            return Err("Valor insuficiente para o número de parcelas".into());
        }
        let date = chrono::NaiveDate::parse_from_str(item["date"].as_str().unwrap(), "%Y-%m-%d")
            .map_err(|_| "Data inválida")?;
        let purchase_id = Uuid::new_v4().to_string();
        for index in 0..count {
            let mut installment = item.clone();
            installment["id"] = json!(Uuid::new_v4().to_string());
            installment["purchaseId"] = json!(purchase_id);
            installment["installmentNumber"] = json!(index + 1);
            installment["amount"] = json!(
                amount / count as i64
                    + if index < (amount % count as i64) as u64 {
                        1
                    } else {
                        0
                    }
            );
            let due = date
                .checked_add_months(chrono::Months::new(index as u32))
                .ok_or("Data fora do intervalo")?;
            installment["date"] = json!(due.format("%Y-%m-%d").to_string());
            next["transactions"]
                .as_array_mut()
                .unwrap()
                .push(installment);
        }
        let result = snapshot_view(&next, None, viewer)?;
        *state = next;
        return Ok(result);
    }
    if kind == "import_batch" {
        let account = action["accountId"].as_str().ok_or("Conta ausente")?;
        if !exists(&next, "accounts", account) {
            return Err("Conta não encontrada".into());
        }
        let rows = action["rows"].as_array().ok_or("Registros ausentes")?;
        // Fase 8.4: limites de importação no backend (paridade com a
        // interface): lote vazio ou acima de 50.000 linhas é recusado
        // antes de qualquer gravação; campos são limitados por linha.
        if rows.is_empty() {
            return Err("Nenhum registro para importar".into());
        }
        if rows.len() > 50_000 {
            return Err("Lote excede o limite de 50.000 linhas".into());
        }
        let batch_id = Uuid::new_v4().to_string();
        let mut added = 0;
        let fingerprint = |v: &Value| {
            (
                v["date"].as_str().unwrap_or("").to_string(),
                v["amount"].as_i64().unwrap_or(0),
                v["kind"].as_str().unwrap_or("").to_string(),
                v["description"].as_str().unwrap_or("").to_string(),
            )
        };
        let mut external = HashSet::<String>::new();
        let mut fingerprints = HashSet::new();
        for tx in array(&next, "transactions")
            .iter()
            .filter(|v| v["accountId"] == account)
        {
            if let Some(ext) = tx["externalId"].as_str().filter(|s| !s.is_empty()) {
                external.insert(ext.to_owned());
            }
            fingerprints.insert(fingerprint(tx));
        }
        for rec in array(&next, "reconciliations") {
            for original in [&rec["source"], &rec["target"]] {
                if original["accountId"] == account {
                    if let Some(ext) = original["externalId"].as_str().filter(|s| !s.is_empty()) {
                        external.insert(ext.to_owned());
                    }
                    fingerprints.insert(fingerprint(original));
                }
            }
        }
        for row in rows {
            let mut item = row.clone();
            if !item.is_object() {
                return Err("Registro inválido".into());
            }
            if !matches!(item["kind"].as_str(), Some("expense" | "income"))
                || !item["reconciliationId"].is_null()
                || !item["refundOf"].is_null()
            {
                return Err("Importe débitos e créditos antes de conciliar".into());
            }
            // Fase 8.4: limites de campos por linha importada.
            if let Some(desc) = item.get("description").filter(|v| !v.is_null()) {
                let desc = desc.as_str().ok_or("Descrição inválida na importação")?;
                if desc.chars().count() > 1000 {
                    return Err("Descrição excede 1.000 caracteres na importação".into());
                }
            }
            if let Some(ext) = item.get("externalId").filter(|v| !v.is_null()) {
                let ext = ext.as_str().ok_or("Identificador externo inválido na importação")?;
                if ext.chars().count() > 200 {
                    return Err("Identificador externo excede 200 caracteres na importação".into());
                }
            }
            {
                let date_raw = item["date"].as_str().unwrap_or("");
                let parsed = chrono::NaiveDate::parse_from_str(date_raw, "%Y-%m-%d")
                    .ok()
                    .filter(|d| d.format("%Y-%m-%d").to_string() == date_raw);
                if parsed.is_none() {
                    return Err("Data inválida na importação (use AAAA-MM-DD)".into());
                }
            }
            item["accountId"] = json!(account);
            item["id"] = json!(Uuid::new_v4().to_string());
            item["importBatchId"] = json!(batch_id);
            // Fase 3.4: tags da linha importada são validadas/deduplicadas;
            // referência inexistente aborta o lote sem gravar nada.
            tags::normalize_tag_ids(&next, &mut item)?;
            check_transaction(&next, &item)?;
            if item["kind"]
                .as_str()
                .unwrap_or("")
                .starts_with("investment_")
            {
                return Err("Movimento de investimento inválido na importação".into());
            }
            let ext = item["externalId"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let fp = fingerprint(&item);
            let duplicate = ext.as_ref().is_some_and(|x| external.contains(x))
                || (item["allowDuplicate"] != true && fingerprints.contains(&fp));
            if !duplicate {
                if let Some(value) = ext {
                    external.insert(value);
                }
                fingerprints.insert(fp);
                next["transactions"].as_array_mut().unwrap().push(item);
                added += 1;
            }
        }
        next["importBatches"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":batch_id,"accountId":account,"count":added}));
        let result = snapshot_view(&next, None, viewer)?;
        *state = next;
        return Ok(result);
    }
    if kind == "undo_import" {
        let batch = action["batchId"].as_str().ok_or("Lote ausente")?;
        if !exists(&next, "importBatches", batch) {
            return Err("Lote não encontrado".into());
        }
        if array(&next, "transactions").iter().any(|v| {
            v["importBatchId"].as_str() == Some(batch)
                && (!v["reconciliationId"].is_null()
                    || array(&next, "reconciliations")
                        .iter()
                        .any(|r| id(&r["target"]) == id(v)))
        }) {
            return Err("Desfaça as conciliações antes de reverter o lote".into());
        }
        next["transactions"]
            .as_array_mut()
            .unwrap()
            .retain(|v| v["importBatchId"].as_str() != Some(batch));
        next["importBatches"]
            .as_array_mut()
            .unwrap()
            .retain(|v| id(v) != batch);
        let result = snapshot_view(&next, None, viewer)?;
        *state = next;
        return Ok(result);
    }
    let collection = action["collection"].as_str().ok_or("Coleção ausente")?;
    // Fase 3.3: passivo manual vinculado a um financiamento não pode ser
    // excluído enquanto o vínculo existir (desvincule editando a conta `loan`).
    if kind == "delete"
        && collection == "assets"
        && array(&next, "accounts").iter().any(|a| {
            a["type"].as_str() == Some("loan") && a["loanLiabilityId"] == action["id"]
        })
    {
        return Err("Passivo manual vinculado a um financiamento: desvincule antes de excluir".into());
    }
    // Fase 7A: bem distribuído em plano sucessório também é protegido
    // (a exclusão genérica de `assets` já é recusada; o erro nomeia o vínculo).
    if kind == "delete"
        && collection == "assets"
        && array(&next, "successionPlans").iter().any(|plan| {
            plan["distributions"].as_array().map(|list| {
                list.iter().any(|d| {
                    d["assetKind"].as_str() == Some("asset") && d["assetId"] == action["id"]
                })
            }).unwrap_or(false)
        })
    {
        return Err("Registro possui vínculos e não pode ser excluído".into());
    }
    if !COLLECTIONS.contains(&collection)
        || matches!(
            collection,
            "imports"
                | "importBatches"
                | "investmentValuations"
                | "assets"
                | "rates"
                | "prices"
                | "positionBatches"
                | "reconciliations"
        )
    {
        return Err("Coleção desconhecida".into());
    }
    if collection == "investmentValuations" {
        return Err("Avaliações devem ser registradas pela operação de investimento".into());
    }
    if collection == "syncTombstones" {
        return Err("Registro interno não pode ser alterado diretamente.".into());
    }
    if collection == "alerts" {
        return Err("Alertas só mudam pelas ações de leitura/dispensa (alert_read/alert_dismiss/alert_reopen).".into());
    }
    if collection == "transactions" {
        let ref_id = if kind == "put" {
            action["item"]["id"].as_str()
        } else {
            action["id"].as_str()
        };
        if ref_id.is_some_and(|key| {
            array(&next, "transactions")
                .iter()
                .any(|x| x["refundOf"].as_str() == Some(key))
        }) {
            return Err("Desfaça os estornos vinculados antes de alterar a despesa".into());
        }
        let key = if kind == "put" {
            action["item"]["id"].as_str()
        } else {
            action["id"].as_str()
        };
        if key.is_some_and(|key| {
            array(&next, "reconciliations")
                .iter()
                .any(|r| id(&r["target"]) == key)
        }) {
            return Err("Desfaça as conciliações vinculadas antes de alterar".into());
        }
        if key.is_some_and(|key| {
            array(&next, "transactions")
                .iter()
                .any(|x| id(x) == key && !x["reconciliationId"].is_null())
        }) {
            return Err("Desfaça a conciliação antes de editar ou excluir".into());
        }
    }
    match kind {
        "put" => {
            let mut item = action.get("item").cloned().ok_or("Item ausente")?;
            if !item.is_object() {
                return Err("Item inválido".into());
            }
            let id = item["id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            item["id"] = json!(id);
            family::prepare_put(
                &next,
                collection,
                &mut item,
                viewer,
                action["deviceId"].as_str(),
            )?;
            if matches!(collection, "transactions" | "recurrences")
                && (item["kind"] == "refund"
                    || !item["refundOf"].is_null()
                    || !item["reconciliationId"].is_null())
            {
                return Err("Use a conciliação para registrar estornos e vínculos".into());
            }
            portfolio::validate(&next, collection, &mut item)?;
            if collection == "goals" {
                planning::normalize_goal(&mut item, &next)?;
                if item["allocations"].is_array() {
                    planning::apply_goal_allocations(&mut next, &mut item, &id)?;
                }
            }
            if collection == "budgets" {
                planning::normalize_budget(&next, &mut item)?;
            }
            if collection == "diagnosisSettings" {
                diagnosis::normalize_settings(&mut item)?;
            }
            if collection == "merchants" {
                merchants::normalize_merchant(&next, &mut item)?;
            }
            if collection == "tags" {
                tags::normalize_tag(&next, &mut item)?;
            }
            if collection == "indexSeries" {
                investment_analytics::normalize_index_series(&next, &mut item)?;
            }
            if collection == "fundCompositions" {
                investment_analytics::normalize_fund_composition(&next, &mut item)?;
            }
            if collection == "employmentProfiles" {
                employment::normalize_employment_profile(&next, &mut item)?;
            }
            if collection == "members" {
                family_planning::normalize_member(&next, &mut item)?;
            }
            if collection == "successionPlans" {
                family_planning::normalize_succession_plan(&next, &mut item)?;
            }
            if collection == "educationPlans" {
                family_planning::normalize_education_plan(&next, &mut item)?;
            }
            if collection == "scenarios" {
                scenarios::normalize_scenario(&next, &mut item)?;
            }
            if matches!(collection, "transactions" | "recurrences") {
                tags::normalize_tag_ids(&next, &mut item)?;
            }
            if collection == "goalAllocations" {
                planning::normalize_allocation(&mut item)?;
                planning::materialize_goal(&mut next, item["goalId"].as_str().unwrap_or(""))?;
                planning::validate_allocation(&next, &item, &id)?;
            }
            if collection == "accounts" {
                if let Some(member) = item["memberId"].as_str().filter(|s| !s.is_empty()) {
                    if !exists(&next, "members", member) {
                        return Err("Integrante não encontrado".into());
                    }
                }
            }
            if collection == "categories" {
                if let Some(parent) = item["parentCategoryId"].as_str().filter(|s| !s.is_empty()) {
                    if !exists(&next, "categories", parent) {
                        return Err("Categoria superior não encontrada".into());
                    }
                    let mut cursor = parent;
                    for _ in 0..=array(&next, "categories").len() {
                        if cursor == id {
                            return Err("Ciclo de categorias inválido".into());
                        }
                        match array(&next, "categories")
                            .iter()
                            .find(|c| self::id(c) == cursor)
                            .and_then(|c| c["parentCategoryId"].as_str())
                            .filter(|s| !s.is_empty())
                        {
                            Some(v) => cursor = v,
                            None => break,
                        }
                    }
                }
            }
            if collection == "goals" {
                planning::validate_goal_capacity(&next, &item, &id)?;
            }
            if collection == "investments" {
                if let Some(existing) = array(&next, "investments")
                    .iter()
                    .find(|v| self::id(v) == id)
                {
                    if existing["amount"] != item["amount"] {
                        return Err("Use avaliação ou transferência para alterar a posição".into());
                    }
                }
            }
            if collection == "transactions" {
                if item["kind"]
                    .as_str()
                    .unwrap_or("")
                    .starts_with("investment_")
                    || array(&next, "transactions").iter().any(|v| {
                        v["id"] == id && v["kind"].as_str().unwrap_or("").starts_with("investment_")
                    })
                {
                    return Err("Use uma operação de investimento para alterar a posição".into());
                }
                check_transaction(&next, &item)?;
                if let Some(key) = item["invoiceKey"].as_str().filter(|s| !s.is_empty()) {
                    let snap = snapshot(&next)?;
                    let invoice = snap["invoices"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|v| v["key"] == key)
                        .ok_or("Fatura não encontrada")?;
                    if item["kind"] != "transfer"
                        || item["destinationAccountId"] != invoice["accountId"]
                    {
                        return Err("Pagamento de fatura inválido".into());
                    }
                }
            }
            if collection == "recurrences" {
                check_transaction(&next, &item)?;
                if !matches!(item["kind"].as_str(), Some("expense" | "income")) {
                    return Err("Tipo de recorrência inválido".into());
                }
                item["anchorDay"] = json!(NaiveDate::parse_from_str(
                    item["date"].as_str().unwrap(),
                    "%Y-%m-%d"
                )
                .map_err(|_| "Data inválida")?
                .day());
            }
            if collection == "goals" || collection == "investments" {
                for (field, table) in [("accountId", "accounts"), ("memberId", "members")] {
                    if let Some(reference) = item[field].as_str().filter(|s| !s.is_empty()) {
                        if !exists(&next, table, reference) {
                            return Err(format!("Referência inválida: {field}"));
                        }
                    }
                }
            }
            if collection == "goals" {
                if item["target"].as_i64().filter(|n| *n > 0).is_none()
                    || item["current"].as_i64().filter(|n| *n >= 0).is_none()
                {
                    return Err("Valores do objetivo inválidos".into());
                }
                if let Some(date) = item["deadline"].as_str().filter(|s| !s.is_empty()) {
                    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
                        .map_err(|_| "Data do objetivo inválida")?;
                }
            }
            if collection == "investments" && item["amount"].as_i64().filter(|n| *n >= 0).is_none()
            {
                return Err("Valor do investimento inválido".into());
            }
            if collection == "cards" {
                let account = item["accountId"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("Conta do cartão ausente")?;
                if !array(&next, "accounts")
                    .iter()
                    .any(|a| a["id"] == account && (a["type"].is_null() || a["type"] == "credit"))
                {
                    return Err(
                        "Crie uma conta do tipo Cartão de crédito e vincule-a ao cartão.".into(),
                    );
                }
                if array(&next, "cards")
                    .iter()
                    .any(|c| c["accountId"] == account && c["id"] != id)
                {
                    return Err("Conta já pertence a outro cartão".into());
                }
                if item["limit"].as_i64().filter(|n| *n >= 0).is_none() {
                    return Err("Limite do cartão inválido".into());
                }
                for field in ["closingDay", "dueDay"] {
                    if item[field]
                        .as_u64()
                        .filter(|n| (1..=31).contains(n))
                        .is_none()
                    {
                        return Err("Dia do cartão inválido".into());
                    }
                }
            }
            if collection == "accounts"
                && !item["initialBalance"].is_null()
                && item["initialBalance"].as_i64().is_none()
            {
                return Err("Saldo inicial inválido".into());
            }
            if collection == "investments" && !exists(&next, "investments", &id) {
                portfolio::record(&mut next, &item, Value::Null);
            }
            let items = next[collection].as_array_mut().unwrap();
            if let Some(index) = items.iter().position(|v| v["id"] == id) {
                items[index] = item;
            } else {
                items.push(item);
            }
        }
        "delete" => {
            let id = action["id"].as_str().ok_or("Identificador ausente")?;
            if collection == "transactions"
                && array(&next, "transactions").iter().any(|v| {
                    self::id(v) == id && v["kind"].as_str().unwrap_or("").starts_with("investment_")
                })
            {
                return Err("Movimento de investimento não pode ser excluído isoladamente".into());
            }
            let refs: &[(&str, &[&str])] = match collection {
                "accounts" => &[
                    ("transactions", &["accountId", "destinationAccountId"]),
                    ("recurrences", &["accountId", "destinationAccountId"]),
                    ("cards", &["accountId"]),
                    ("investments", &["accountId"]),
                    ("goals", &["accountId"]),
                    ("importBatches", &["accountId"]),
                ],
                "cards" => &[("transactions", &["cardId"])],
                "investments" => &[("transactions", &["investmentId"])],
                "categories" => &[
                    ("transactions", &["categoryId"]),
                    ("recurrences", &["categoryId"]),
                    ("importRules", &["categoryId"]),
                    ("categories", &["parentCategoryId"]),
                    ("budgets", &["categoryId"]),
                    ("merchants", &["categoryId"]),
                ],

                "goals" => &[
                    ("investments", &["goalId"]),
                    ("goalAllocations", &["goalId"]),
                    ("goalContributions", &["goalId"]),
                    ("educationPlans", &["goalId"]),
                ],
                "members" => &[
                    ("assets", &["memberId"]),
                    ("accounts", &["memberId"]),
                    ("transactions", &["memberId"]),
                    ("goals", &["memberId"]),
                    ("investments", &["memberId"]),
                    ("goalContributions", &["memberId"]),
                    ("employmentProfiles", &["memberId"]),
                    ("scenarios", &["memberId"]),
                    ("successionPlans", &["memberId"]),
                    ("educationPlans", &["memberId"]),
                    ("users", &["memberId"]),
                ],
                _ => &[],
            };
            if collection == "goalAllocations"
                && !array(&next, "goalAllocations")
                    .iter()
                    .any(|v| self::id(v) == id)
            {
                // Alocação legada sintetizada: materializa antes de excluir
                // para a exclusão ser definitiva (sem ressurreição no snapshot).
                if let Some(alloc) = planning::effective_allocations(&next)?
                    .into_iter()
                    .find(|v| self::id(v) == id)
                {
                    planning::materialize_goal(&mut next, alloc["goalId"].as_str().unwrap_or(""))?;
                }
            }
            if matches!(collection, "accounts" | "investments") {
                let source_kind = if collection == "accounts" {
                    "account"
                } else {
                    "investment"
                };
                if planning::effective_allocations(&next)?
                    .iter()
                    .any(|a| a["sourceKind"] == source_kind && a["sourceId"] == id)
                {
                    return Err("Registro possui alocações de objetivo vinculadas".into());
                }
            }
            // Fase 3.2: integrante referenciado em `memberIds` de qualquer
            // conta também bloqueia a exclusão (além do `memberId` legado).
            if collection == "members"
                && array(&next, "accounts").iter().any(|a| {
                    family::account_holders(a).iter().any(|h| h == id)
                })
            {
                return Err("Registro possui vínculos e não pode ser excluído".into());
            }
            // Fase 7A: responsável (guardianIds), beneficiário de plano
            // sucessório/seguro e bem/conta/investimento distribuído também
            // bloqueiam a exclusão (nunca limpar referências em silêncio).
            if collection == "members"
                && (array(&next, "members").iter().any(|m| {
                    m["guardianIds"]
                        .as_array()
                        .map(|list| list.iter().any(|g| g.as_str() == Some(id)))
                        .unwrap_or(false)
                }) || array(&next, "successionPlans").iter().any(|plan| {
                    plan["distributions"]
                        .as_array()
                        .map(|list| {
                            list.iter().any(|d| d["beneficiaryMemberId"].as_str() == Some(id))
                        })
                        .unwrap_or(false)
                        || plan["insurances"]
                            .as_array()
                            .map(|list| {
                                list.iter().any(|ins| ins["beneficiaryMemberId"].as_str() == Some(id))
                            })
                            .unwrap_or(false)
                }))
            {
                return Err("Registro possui vínculos e não pode ser excluído".into());
            }
            if matches!(collection, "accounts" | "investments" | "assets")
                && array(&next, "successionPlans").iter().any(|plan| {
                    plan["distributions"].as_array().map(|list| {
                        list.iter().any(|d| {
                            d["assetId"].as_str() == Some(id)
                                && ((d["assetKind"].as_str() == Some("account")
                                    && collection == "accounts")
                                    || (d["assetKind"].as_str() == Some("investment")
                                        && collection == "investments")
                                    || (d["assetKind"].as_str() == Some("asset")
                                        && collection == "assets"))
                        })
                    }).unwrap_or(false)
                })
            {
                return Err("Registro possui vínculos e não pode ser excluído".into());
            }
            // Fase 3.4: tag em uso não pode ser excluída — remova-a dos
            // lançamentos/recorrências antes (decisão documentada em
            // `domain/tags.rs`); nunca limpar referências silenciosamente.
            if collection == "tags" && tags::tag_in_use(&next, id) {
                return Err(
                    "Tag está em uso em lançamentos: remova a tag dos lançamentos antes de excluir"
                        .into(),
                );
            }
            // Fase 3.3: financiamento vinculado a passivo manual só é excluído
            // depois de desvincular (limpar `loanLiabilityId` na edição).
            if collection == "accounts" {
                if let Some(account) = array(&next, "accounts").iter().find(|a| self::id(a) == id) {
                    if account["type"].as_str() == Some("loan")
                        && account["loanLiabilityId"]
                            .as_str()
                            .map(|s| !s.is_empty())
                            .unwrap_or(false)
                    {
                        return Err(
                            "Desvincule o passivo manual do financiamento antes de excluir a conta"
                                .into(),
                        );
                    }
                }
            }
            if refs.iter().any(|(table, fields)| {
                array(&next, table)
                    .iter()
                    .any(|v| fields.iter().any(|field| v[*field] == id))
            }) {
                return Err("Registro possui vínculos e não pode ser excluído".into());
            }
            if collection == "accounts"
                && array(&next, "transactions")
                    .iter()
                    .any(|v| v["accountId"] == id || v["destinationAccountId"] == id)
            {
                return Err("Conta possui movimentações vinculadas".into());
            }
            if collection == "investments" {
                next["investmentValuations"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|v| v["investmentId"] != id);
            }
            next[collection]
                .as_array_mut()
                .unwrap()
                .retain(|v| v["id"].as_str() != Some(id));
            // Lápide para propagação da exclusão na sincronização entre dispositivos.
            next["syncTombstones"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "id": Uuid::new_v4().to_string(),
                    "collection": collection,
                    "recordId": id,
                    "deletedAt": chrono::Utc::now().to_rfc3339(),
                    "deviceId": action["deviceId"].as_str().unwrap_or("")
                }));
        }
        _ => return Err("Ação desconhecida".into()),
    }
    let result = snapshot_view(&next, None, viewer)?;
    *state = next;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn put(s: &mut Value, c: &str, item: Value) -> Value {
        execute(s, json!({"type":"put","collection":c,"item":item})).unwrap()
    }
    #[test]
    fn transfer_preserves_net_worth_and_balances_entries() {
        let mut s = json!({});
        put(
            &mut s,
            "accounts",
            json!({"id":"a","initialBalance":100000}),
        );
        put(&mut s, "accounts", json!({"id":"b","initialBalance":0}));
        let snap = put(
            &mut s,
            "transactions",
            json!({"id":"t","kind":"transfer","accountId":"a","destinationAccountId":"b","amount":10000,"date":"2026-01-01"}),
        );
        assert_eq!(snap["summary"]["netWorth"], 100000);
        assert_eq!(snap["summary"]["balances"]["a"], 90000);
        assert_eq!(snap["summary"]["balances"]["b"], 10000);
        assert_eq!(
            snap["postings"][0]["amount"].as_i64().unwrap()
                + snap["postings"][1]["amount"].as_i64().unwrap(),
            0
        );
    }
    #[test]
    fn installment_purchase_and_payment_preserve_totals() {
        let mut s = json!({});
        put(
            &mut s,
            "accounts",
            json!({"id":"bank","initialBalance":10000}),
        );
        put(
            &mut s,
            "accounts",
            json!({"id":"credit","initialBalance":0}),
        );
        put(
            &mut s,
            "cards",
            json!({"id":"card","accountId":"credit","limit":100000,"closingDay":1,"dueDay":10}),
        );
        let snap=execute(&mut s,json!({"type":"installment_purchase","item":{"kind":"expense","accountId":"credit","cardId":"card","amount":1001,"date":"2026-01-31","installmentCount":3}})).unwrap();
        assert_eq!(snap["transactions"].as_array().unwrap().len(), 3);
        assert_eq!(snap["summary"]["netWorth"], 8999);
        let snap = put(
            &mut s,
            "transactions",
            json!({"kind":"transfer","accountId":"bank","destinationAccountId":"credit","amount":334,"date":"2026-02-10"}),
        );
        assert_eq!(snap["summary"]["netWorth"], 8999);
        assert_eq!(snap["summary"]["expense"], 1001);
    }
    #[test]
    fn two_imported_sides_match_manual_transfer_once() {
        let mut s = json!({});
        put(&mut s, "accounts", json!({"id":"a","initialBalance":1000}));
        put(&mut s, "accounts", json!({"id":"b","initialBalance":0}));
        put(
            &mut s,
            "transactions",
            json!({"id":"manual","kind":"transfer","accountId":"a","destinationAccountId":"b","amount":300,"date":"2020-01-01"}),
        );
        for (account, kind) in [("a", "expense"), ("b", "income")] {
            execute(&mut s,json!({"type":"import_batch","accountId":account,"rows":[{"date":"2020-01-01","kind":kind,"amount":300}]})).unwrap();
            let imported = s["transactions"].as_array().unwrap().last().unwrap()["id"].clone();
            execute(
                &mut s,
                json!({"type":"reconcile","sourceId":imported,"targetId":"manual","kind":"match"}),
            )
            .unwrap();
        }
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["summary"]["balances"]["a"], 700);
        assert_eq!(snap["summary"]["balances"]["b"], 300);
        assert_eq!(snap["summary"]["income"], 0);
        assert_eq!(snap["summary"]["expense"], 0);
        assert!(execute(
            &mut s,
            json!({"type":"delete","collection":"transactions","id":"manual"})
        )
        .is_err());
    }
    #[test]
    fn partial_refunds_in_budget_and_fully_paid_invoice() {
        let mut s = json!({});
        put(
            &mut s,
            "accounts",
            json!({"id":"a","initialBalance":1000,"type":"credit"}),
        );
        put(
            &mut s,
            "accounts",
            json!({"id":"bank","initialBalance":10000}),
        );
        put(&mut s, "categories", json!({"id":"food","kind":"expense"}));
        put(
            &mut s,
            "cards",
            json!({"id":"card","accountId":"a","limit":10000,"closingDay":10,"dueDay":20}),
        );
        put(
            &mut s,
            "transactions",
            json!({"id":"p","accountId":"a","kind":"expense","categoryId":"food","amount":400,"date":"2020-01-01"}),
        );
        put(
            &mut s,
            "transactions",
            json!({"id":"payment","accountId":"bank","destinationAccountId":"a","invoiceKey":"card:2020-01","kind":"transfer","amount":400,"date":"2020-01-15"}),
        );
        for amount in [100, 150] {
            execute(&mut s,json!({"type":"import_batch","accountId":"a","rows":[{"date":"2020-01-20","kind":"income","amount":amount}]})).unwrap();
            let imported = s["transactions"].as_array().unwrap().last().unwrap()["id"].clone();
            execute(
                &mut s,
                json!({"type":"reconcile","sourceId":imported,"targetId":"p","kind":"refund"}),
            )
            .unwrap();
        }
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["summary"]["expense"], 150);
        assert_eq!(snap["budgetReport"]["actualExpense"], 150);
        assert_eq!(snap["invoices"][0]["total"], 150);
        assert_eq!(snap["invoices"][0]["credit"], 250);
        assert_eq!(snap["invoices"][0]["remaining"], 0);
        assert!(execute(
            &mut s,
            json!({"type":"delete","collection":"transactions","id":"p"})
        )
        .is_err());
    }
    #[test]
    fn refund_after_accept_and_undo_order() {
        let mut s = json!({"accounts":[{"id":"a"}]});
        let data=execute(&mut s,json!({"type":"import_batch","accountId":"a","rows":[{"kind":"expense","date":"2025-02-10","amount":800},{"kind":"income","date":"2025-02-12","amount":200}]})).unwrap();
        let tx = &data["transactions"];
        let accepted = execute(
            &mut s,
            json!({"type":"reconcile","kind":"accept","sourceId":tx[0]["id"]}),
        )
        .unwrap();
        let undo = json!({"type":"undo_reconciliation","reconciliationId":accepted["reconciliations"][0]["id"]});
        let net=execute(&mut s,json!({"type":"reconcile","kind":"refund","sourceId":tx[1]["id"],"targetId":tx[0]["id"]})).unwrap();
        assert_eq!(net["summary"]["expense"], 600);
        assert!(execute(&mut s, undo.clone()).is_err());
        execute(&mut s,json!({"type":"undo_reconciliation","reconciliationId":net["reconciliations"][1]["id"]})).unwrap();
        assert!(execute(&mut s, undo).is_ok());
        assert!(execute(&mut s,json!({"type":"put","collection":"transactions","item":{"kind":"refund","date":"2025-02-12","accountId":"a","amount":500}})).is_err());
    }
    #[test]
    fn refund_reduces_expense_and_respects_original() {
        let mut s = json!({});
        put(&mut s, "accounts", json!({"id":"a","initialBalance":1000}));
        put(&mut s, "categories", json!({"id":"food","kind":"expense"}));
        put(
            &mut s,
            "transactions",
            json!({"id":"p","accountId":"a","kind":"expense","categoryId":"food","amount":400,"date":"2020-01-01"}),
        );
        execute(&mut s,json!({"type":"import_batch","accountId":"a","rows":[{"date":"2020-01-02","kind":"income","amount":100}]})).unwrap();
        let x = s["transactions"][1]["id"].clone();
        let out = execute(
            &mut s,
            json!({"type":"reconcile","sourceId":x,"targetId":"p","kind":"refund"}),
        )
        .unwrap();
        assert_eq!(out["summary"]["income"], 0);
        assert_eq!(out["summary"]["expense"], 300);
        assert_eq!(out["summary"]["balances"]["a"], 700);
        let rec = s["reconciliations"][0]["id"].clone();
        execute(
            &mut s,
            json!({"type":"undo_reconciliation","reconciliationId":rec}),
        )
        .unwrap();
        assert_eq!(s["transactions"][1]["kind"], "income");
    }
    #[test]
    fn reconcile_transfer_and_restore() {
        let mut s = json!({});
        put(&mut s, "accounts", json!({"id":"a","initialBalance":1000}));
        put(&mut s, "accounts", json!({"id":"b","initialBalance":0}));
        execute(&mut s,json!({"type":"import_batch","accountId":"a","rows":[{"date":"2020-01-01","kind":"expense","amount":300}]})).unwrap();
        execute(&mut s,json!({"type":"import_batch","accountId":"b","rows":[{"date":"2020-01-01","kind":"income","amount":300}]})).unwrap();
        let x = s["transactions"][0]["id"].clone();
        let y = s["transactions"][1]["id"].clone();
        let out = execute(
            &mut s,
            json!({"type":"reconcile","sourceId":x,"targetId":y,"kind":"transfer"}),
        )
        .unwrap();
        assert_eq!(out["summary"]["income"], 0);
        assert_eq!(out["summary"]["expense"], 0);
        assert_eq!(out["summary"]["balances"]["a"], 700);
        assert_eq!(out["summary"]["balances"]["b"], 300);
        let rec = s["reconciliations"][0]["id"].clone();
        assert!(execute(
            &mut s,
            json!({"type":"delete","collection":"transactions","id":x})
        )
        .is_err());
        execute(
            &mut s,
            json!({"type":"undo_reconciliation","reconciliationId":rec}),
        )
        .unwrap();
        assert_eq!(s["transactions"][0]["kind"], "expense");
    }
    #[test]
    fn import_is_atomic_and_idempotent() {
        let mut s = json!({});
        put(&mut s, "accounts", json!({"id":"a"}));
        let action = json!({"type":"import_batch","accountId":"a","rows":[{"date":"2026-01-01","description":"x","amount":100,"kind":"expense","externalId":"abc"}]});
        execute(&mut s, action.clone()).unwrap();
        execute(&mut s, action).unwrap();
        assert_eq!(s["transactions"].as_array().unwrap().len(), 1);
        let before = s.clone();
        assert!(execute(&mut s,json!({"type":"import_batch","accountId":"a","rows":[{"date":"bad","amount":1,"kind":"income"}]})).is_err());
        assert_eq!(s, before);
    }
    #[test]
    fn recurring_generation_cannot_duplicate_date() {
        let mut s = json!({});
        put(&mut s, "accounts", json!({"id":"a"}));
        put(
            &mut s,
            "recurrences",
            json!({"id":"r","accountId":"a","kind":"expense","amount":10,"date":"2026-01-01"}),
        );
        let action = json!({"type":"generate_recurrence","id":"r","date":"2026-02-01"});
        execute(&mut s, action.clone()).unwrap();
        assert!(execute(&mut s, action).is_err());
        assert_eq!(s["recurrences"][0]["date"], "2026-03-01");
    }
    #[test]
    fn invoice_closing_and_partial_payment() {
        let mut s = json!({});
        put(
            &mut s,
            "accounts",
            json!({"id":"bank","initialBalance":10000}),
        );
        put(
            &mut s,
            "accounts",
            json!({"id":"credit","initialBalance":0}),
        );
        put(
            &mut s,
            "cards",
            json!({"id":"card","accountId":"credit","limit":10000,"closingDay":20,"dueDay":5}),
        );
        let snap = put(
            &mut s,
            "transactions",
            json!({"id":"purchase","kind":"expense","accountId":"credit","cardId":"card","amount":1000,"date":"2020-01-21"}),
        );
        assert_eq!(snap["invoices"][0]["closingDate"], "2020-02-20");
        assert_eq!(snap["invoices"][0]["dueDate"], "2020-03-05");
        let snap = put(
            &mut s,
            "transactions",
            json!({"kind":"transfer","accountId":"bank","destinationAccountId":"credit","invoiceKey":"card:2020-02","amount":300,"date":"2020-03-01"}),
        );
        assert_eq!(snap["invoices"][0]["paid"], 300);
        assert_eq!(snap["invoices"][0]["remaining"], 700);
        assert_eq!(snap["monthlyHistory"][0]["month"], "2020-01");
    }
    #[test]
    fn future_and_planned_amounts_are_projected_only() {
        let mut s = json!({});
        put(&mut s, "accounts", json!({"id":"a","initialBalance":1000}));
        let snap = put(
            &mut s,
            "transactions",
            json!({"kind":"expense","accountId":"a","amount":200,"date":"2099-01-01"}),
        );
        assert_eq!(snap["summary"]["balances"]["a"], 1000);
        assert_eq!(snap["summary"]["projectedBalances"]["a"], 800);
    }
    #[test]
    fn investment_transfers_and_valuations_preserve_cash_flow() {
        let mut s = json!({});
        let date = chrono::Local::now()
            .date_naive()
            .format("%Y-%m-%d")
            .to_string();
        put(&mut s, "accounts", json!({"id":"a","initialBalance":10000}));
        put(&mut s, "investments", json!({"id":"i","amount":0}));
        let snap=execute(&mut s,json!({"type":"investment_transfer","investmentId":"i","accountId":"a","kind":"contribution","amount":5000,"date":date})).unwrap();
        assert_eq!(snap["summary"]["netWorth"], 10000);
        assert_eq!(snap["summary"]["expense"], 0);
        let snap = execute(
            &mut s,
            json!({"type":"investment_valuation","investmentId":"i","amount":5500,"date":date}),
        )
        .unwrap();
        assert_eq!(snap["summary"]["netWorth"], 10500);
        assert_eq!(
            snap["monthlyHistory"].as_array().unwrap().last().unwrap()["netWorth"],
            10500
        );
        let snap=execute(&mut s,json!({"type":"investment_transfer","investmentId":"i","accountId":"a","kind":"redemption","amount":1000,"date":date})).unwrap();
        assert_eq!(snap["summary"]["netWorth"], 10500);
        assert_eq!(snap["summary"]["income"], 0);
        let before = s.clone();
        assert!(execute(&mut s,json!({"type":"investment_transfer","investmentId":"i","accountId":"a","kind":"redemption","amount":9000,"date":date})).is_err());
        assert_eq!(s, before);
    }
    #[test]
    fn categories_members_and_allocations_validate_references() {
        let mut s = json!({});
        put(&mut s, "members", json!({"id":"m"}));
        put(
            &mut s,
            "accounts",
            json!({"id":"a","memberId":"m","initialBalance":1000}),
        );
        put(&mut s, "categories", json!({"id":"parent"}));
        put(
            &mut s,
            "categories",
            json!({"id":"child","parentCategoryId":"parent"}),
        );
        assert!(execute(&mut s,json!({"type":"put","collection":"categories","item":{"id":"parent","parentCategoryId":"child"}})).is_err());
        assert!(execute(
            &mut s,
            json!({"type":"delete","collection":"members","id":"m"})
        )
        .is_err());
        put(
            &mut s,
            "goals",
            json!({"id":"g","accountId":"a","target":1000,"current":600}),
        );
        assert!(execute(&mut s,json!({"type":"put","collection":"goals","item":{"id":"g2","accountId":"a","target":1000,"current":500}})).is_err());
    }
    #[test]
    fn invalid_transaction_does_not_mutate_state() {
        let mut s = json!({});
        put(&mut s, "accounts", json!({"id":"a"}));
        let before = s.clone();
        assert!(execute(&mut s,json!({"type":"put","collection":"transactions","item":{"kind":"expense","accountId":"a","amount":-2,"date":"2026-01-01"}})).is_err());
        assert_eq!(s, before);
    }
    #[test]
    fn prevents_deleting_account_with_entries() {
        let mut s = json!({});
        put(&mut s, "accounts", json!({"id":"a"}));
        put(
            &mut s,
            "transactions",
            json!({"kind":"income","accountId":"a","amount":1,"date":"2026-01-01"}),
        );
        assert!(execute(
            &mut s,
            json!({"type":"delete","collection":"accounts","id":"a"})
        )
        .is_err());
    }
    #[test]
    fn profiles_redact_snapshot_and_authorize_actions() {
        let mut s = json!({});
        put(&mut s, "members", json!({"id":"m1","name":"Ana"}));
        put(&mut s, "members", json!({"id":"m2","name":"Bruno"}));
        // Primeiro perfil em modo legado é forçado a proprietário.
        let snap = execute(
            &mut s,
            json!({"type":"put","collection":"users","item":{"id":"u1","name":"Ana","role":"adult","memberId":"m1"}}),
        )
        .unwrap();
        assert_eq!(snap["users"][0]["role"], "owner");
        assert!(snap["users"][0].get("pinHash").is_none());
        assert_eq!(snap["users"][0]["hasPin"], false);
        let snap = execute(
            &mut s,
            json!({"type":"put","collection":"users","item":{"id":"u2","name":"Bruno","role":"adult","memberId":"m2","pin":"1234"}}),
        )
        .unwrap();
        assert_eq!(snap["users"][1]["hasPin"], true);
        assert_eq!(snap["users"][1]["role"], "adult");
        assert!(snap["users"][1].get("pinHash").is_none());
        // Dependente somente leitura.
        execute(
            &mut s,
            json!({"type":"put","collection":"users","item":{"id":"u3","name":"Carla","role":"dependent"}}),
        )
        .unwrap();
        let owner = family::viewer_for(&s, "u1").unwrap();
        let adult = family::viewer_for(&s, "u2").unwrap();
        let dependent = family::viewer_for(&s, "u3").unwrap();

        // Segundo perfil criado em modo legado também é permitido; com perfil
        // ativo, só quem gerencia perfis pode criar outro.
        let denied = execute_as(
            &mut s.clone(),
            json!({"type":"put","collection":"users","item":{"id":"u4","name":"Dora","role":"adult"}}),
            Some(&adult),
        );
        assert!(denied.unwrap_err().contains("Sem permissão"));

        let mut st = s.clone();
        for item in [
            json!({"id":"acc-private","name":"Privada","initialBalance":100000,"memberId":"m1","visibility":"private"}),
            json!({"id":"acc-agg","name":"Agregada","initialBalance":50000,"memberId":"m1","visibility":"aggregate"}),
            json!({"id":"acc-joint","name":"Conjunta","initialBalance":25000,"memberId":"m1","visibility":"joint"}),
            json!({"id":"acc-shared","name":"Compartilhada","initialBalance":5000,"memberId":"m1","visibility":"shared"}),
        ] {
            execute_as(
                &mut st,
                json!({"type":"put","collection":"accounts","item":item}),
                Some(&owner),
            )
            .unwrap();
        }
        execute_as(
            &mut st,
            json!({"type":"put","collection":"accounts","item":{"id":"acc-adult","name":"Do Bruno","initialBalance":10000}}),
            Some(&adult),
        )
        .unwrap();
        let created = array(&st, "accounts").iter().find(|a| id(a) == "acc-adult").unwrap();
        assert_eq!(created["memberId"], "m2");
        assert_eq!(created["visibility"], "joint");

        // Adulto não vê a conta privada nem a agregada em detalhes.
        let view = execute_as(&mut st.clone(), json!({"type":"snapshot"}), Some(&adult)).unwrap();
        let ids: Vec<&str> = view["accounts"].as_array().unwrap().iter().filter_map(|a| a["id"].as_str()).collect();
        assert!(ids.contains(&"acc-joint"));
        assert!(ids.contains(&"acc-shared"));
        assert!(ids.contains(&"acc-adult"));
        assert!(!ids.contains(&"acc-private"));
        assert!(!ids.contains(&"acc-agg"));
        assert_eq!(view["privacy"]["legacy"], false);
        assert_eq!(view["privacy"]["restricted"], true);
        assert_eq!(view["privacy"]["aggregate"]["present"], true);
        assert_eq!(view["privacy"]["aggregate"]["netWorth"], 50000);
        assert_eq!(view["privacy"]["hidden"]["accounts"], 2);
        assert_eq!(view["summary"]["netWorth"], 40000);
        // Usuário não-proprietário só vê o próprio perfil; hash nunca sai.
        let users = view["users"].as_array().unwrap();
        assert_eq!(users.len(), 1);
        assert_eq!(users[0]["id"], "u2");
        assert!(users[0].get("pinHash").is_none());
        // Sem perfil ativo, execute_for (via execute_as direto) continua sendo
        // responsabilidade do cofre; aqui o dono vê o hash removido.
        let owner_view = execute_as(&mut st.clone(), json!({"type":"snapshot"}), Some(&owner)).unwrap();
        assert_eq!(owner_view["summary"]["netWorth"], 190000);
        for user in owner_view["users"].as_array().unwrap() {
            assert!(user.get("pinHash").is_none());
        }

        // shared: lê, mas não edita; joint: edita.
        let err = execute_as(
            &mut st.clone(),
            json!({"type":"put","collection":"accounts","item":{"id":"acc-shared","name":"Alterada","initialBalance":5000}}),
            Some(&adult),
        )
        .unwrap_err();
        assert!(err.contains("Sem permissão"));
        execute_as(
            &mut st,
            json!({"type":"put","collection":"accounts","item":{"id":"acc-joint","name":"Conjunta editada","initialBalance":25000}}),
            Some(&adult),
        )
        .unwrap();

        // Somente leitura bloqueia qualquer escrita.
        let err = execute_as(
            &mut st.clone(),
            json!({"type":"put","collection":"categories","item":{"id":"c1","name":"Casa"}}),
            Some(&dependent),
        )
        .unwrap_err();
        assert!(err.contains("somente leitura"));
        // Módulo desligado esvazia a coleção no snapshot.
        let dep_view = execute_as(&mut st, json!({"type":"snapshot"}), Some(&dependent)).unwrap();
        assert!(dep_view["investments"].as_array().unwrap().is_empty());
        assert_eq!(dep_view["privacy"]["readOnly"], true);

        // Módulo simulations desligado recusa simulações.
        execute(
            &mut st,
            json!({"type":"put","collection":"users","item":{"id":"u5","name":"Sem Simulações","role":"adult","permissions":{"modules":{"simulations":false}}}}),
        )
        .unwrap();
        let no_sim = family::viewer_for(&st, "u5").unwrap();
        assert_eq!(no_sim.permissions["modules"]["simulations"], false);
        let err = execute_as(
            &mut st.clone(),
            json!({"type":"simulate","parameters":{"months":12}}),
            Some(&no_sim),
        );
        assert!(err.unwrap_err().contains("Módulo indisponível"));
        let err = execute_as(
            &mut st.clone(),
            json!({"type":"monte_carlo","parameters":{"months":12,"simulations":100}}),
            Some(&no_sim),
        );
        assert!(err.unwrap_err().contains("Módulo indisponível"));
    }
    #[test]
    fn expense_split_preview_and_goal_contributions_flow() {
        let mut s = json!({});
        put(&mut s, "members", json!({"id":"m1","name":"Ana"}));
        put(&mut s, "members", json!({"id":"m2","name":"Bruno"}));
        execute(
            &mut s,
            json!({"type":"put","collection":"users","item":{"id":"u1","name":"Ana","role":"owner","memberId":"m1"}}),
        )
        .unwrap();
        execute(
            &mut s,
            json!({"type":"put","collection":"users","item":{"id":"u2","name":"Bruno","role":"adult","memberId":"m2"}}),
        )
        .unwrap();
        let owner = family::viewer_for(&s, "u1").unwrap();
        let adult = family::viewer_for(&s, "u2").unwrap();
        let mut st = s.clone();
        execute_as(
            &mut st,
            json!({"type":"put","collection":"accounts","item":{"id":"a1","name":"Conta","initialBalance":100000,"memberId":"m1","visibility":"joint"}}),
            Some(&owner),
        )
        .unwrap();
        let today = chrono::Local::now().date_naive().to_string();
        execute_as(
            &mut st,
            json!({"type":"put","collection":"transactions","item":{"id":"t-income","kind":"income","accountId":"a1","amount":600000,"date":today,"description":"Salário"}}),
            Some(&owner),
        )
        .unwrap();
        execute_as(
            &mut st,
            json!({"type":"put","collection":"transactions","item":{"id":"t-exp","kind":"expense","accountId":"a1","amount":10000,"date":today,"description":"Mercado"}}),
            Some(&adult),
        )
        .unwrap();
        // Soma divergente é rejeitada.
        let err = execute_as(
            &mut st.clone(),
            json!({"type":"put","collection":"transactions","item":{"id":"t-exp","kind":"expense","accountId":"a1","amount":10000,"date":today,"description":"Mercado","splits":[{"memberId":"m1","amount":3000},{"memberId":"m2","amount":3000}]}}),
            Some(&adult),
        )
        .unwrap_err();
        assert!(err.contains("soma da divisão"));
        // Divisão válida: Ana paga tudo (membro da conta), partes 60/40.
        execute_as(
            &mut st,
            json!({"type":"put","collection":"transactions","item":{"id":"t-exp","kind":"expense","accountId":"a1","amount":10000,"date":today,"description":"Mercado","splits":[{"memberId":"m1","amount":6000},{"memberId":"m2","amount":4000}],"splitMode":"custom"}}),
            Some(&adult),
        )
        .unwrap();
        let view = execute_as(&mut st.clone(), json!({"type":"snapshot"}), Some(&owner)).unwrap();
        let rows = view["expenseSplit"]["members"].as_array().unwrap();
        let ana = rows.iter().find(|r| r["memberId"] == "m1").unwrap();
        let bruno = rows.iter().find(|r| r["memberId"] == "m2").unwrap();
        assert_eq!(ana["paid"], 10000);
        assert_eq!(ana["share"], 6000);
        assert_eq!(ana["balance"], 4000);
        assert_eq!(bruno["paid"], 0);
        assert_eq!(bruno["share"], 4000);
        assert_eq!(bruno["balance"], -4000);
        // Preview igual com resto de centavos (10001 em 3 partes) e proporcional.
        let preview = execute_as(
            &mut st.clone(),
            json!({"type":"expense_split_preview","parameters":{"amount":10001,"method":"equal","memberIds":["m1","m2"]}}),
            Some(&adult),
        )
        .unwrap();
        let splits = preview["expenseSplitPreview"]["splits"].as_array().unwrap();
        assert_eq!(splits[0]["amount"], 5001);
        assert_eq!(splits[1]["amount"], 5000);
        let preview = execute_as(
            &mut st.clone(),
            json!({"type":"expense_split_preview","parameters":{"expenseId":"t-exp","method":"proportional_income"}}),
            Some(&adult),
        )
        .unwrap();
        let splits = preview["expenseSplitPreview"]["splits"].as_array().unwrap();
        // Renda de Ana = 600000; Bruno sem renda. Proporcional exige renda > 0,
        // então só Ana participa se os dois forem selecionados? A API rejeita
        // quando a soma das rendas é zero; aqui Ana tem renda, então 100% Ana.
        assert_eq!(splits.len(), 2);
        let total: i64 = splits.iter().map(|s| s["amount"].as_i64().unwrap()).sum();
        assert_eq!(total, 10000);
        assert_eq!(splits[0]["amount"], 10000);
        assert_eq!(splits[1]["amount"], 0);

        // Objetivo compartilhado e aportes por integrante.
        execute_as(
            &mut st,
            json!({"type":"put","collection":"goals","item":{"id":"g1","name":"Viagem","target":100000,"memberId":"m1","visibility":"shared"}}),
            Some(&owner),
        )
        .unwrap();
        execute_as(
            &mut st,
            json!({"type":"put","collection":"goalContributions","item":{"id":"gc1","goalId":"g1","memberId":"m2","amount":25000,"date":today,"note":"Aporte"}}),
            Some(&adult),
        )
        .unwrap();
        let view = execute_as(&mut st.clone(), json!({"type":"snapshot"}), Some(&adult)).unwrap();
        assert_eq!(view["goalContributionSummary"]["g1"]["total"], 25000);
        assert_eq!(view["goalContributionSummary"]["g1"]["byMember"]["m2"], 25000);
        // Objetivo privado de outro integrante não é visível para aporte.
        execute_as(
            &mut st,
            json!({"type":"put","collection":"goals","item":{"id":"g2","name":"Privado","target":100000,"memberId":"m1","visibility":"private"}}),
            Some(&owner),
        )
        .unwrap();
        // Depende de o objetivo privado não aparecer em snapshot/authorize:
        let err = execute_as(
            &mut st,
            json!({"type":"put","collection":"goalContributions","item":{"id":"gc2","goalId":"g2","memberId":"m2","amount":1000,"date":today}}),
            Some(&adult),
        )
        .unwrap_err();
        assert!(err.contains("Sem permissão") || err.contains("não encontrado"));
        // Excluir objetivo com aportes é bloqueado.
        execute_as(
            &mut st,
            json!({"type":"delete","collection":"goals","id":"g1"}),
            Some(&owner),
        )
        .unwrap_err();
    }

    #[test]
    fn multi_holder_account_normalization_and_legacy_derivation() {
        let mut s = json!({});
        put(&mut s, "members", json!({"id":"m1","name":"Ana"}));
        put(&mut s, "members", json!({"id":"m2","name":"Bruno"}));
        // Lista explícita vence, deduplica na ordem e normaliza `memberId`.
        put(
            &mut s,
            "accounts",
            json!({"id":"multi","name":"Conjunta","initialBalance":100000,"memberIds":["m2","m1","m2"]}),
        );
        let acc = array(&s, "accounts").iter().find(|a| id(a) == "multi").unwrap().clone();
        assert_eq!(acc["memberIds"], json!(["m2", "m1"]));
        assert_eq!(acc["memberId"], json!("m2"));
        // Titular inexistente, não-texto e lista inválida são recusados.
        for item in [
            json!({"id":"bad1","memberIds":["m1","m99"],"initialBalance":0}),
            json!({"id":"bad2","memberIds":["m1",2],"initialBalance":0}),
            json!({"id":"bad3","memberIds":"m1","initialBalance":0}),
            json!({"id":"bad4","memberIds":[""],"initialBalance":0}),
        ] {
            assert!(
                execute(&mut s, json!({"type":"put","collection":"accounts","item":item})).is_err()
            );
        }
        // Conta antiga só com `memberId` deriva `memberIds` na gravação.
        put(
            &mut s,
            "accounts",
            json!({"id":"legacy","name":"Antiga","initialBalance":5000,"memberId":"m1"}),
        );
        let legacy = array(&s, "accounts").iter().find(|a| id(a) == "legacy").unwrap().clone();
        assert_eq!(legacy["memberIds"], json!(["m1"]));
        assert_eq!(legacy["memberId"], json!("m1"));
        // Edição parcial (sem campos de titular) preserva os titulares.
        put(&mut s, "accounts", json!({"id":"multi","name":"Conjunta editada"}));
        let acc = array(&s, "accounts").iter().find(|a| id(a) == "multi").unwrap().clone();
        assert_eq!(acc["memberIds"], json!(["m2", "m1"]));
        assert_eq!(acc["name"], json!("Conjunta editada"));
        // Lista explícita reduz a um titular só.
        put(
            &mut s,
            "accounts",
            json!({"id":"multi","name":"Só Ana","memberIds":["m1"]}),
        );
        let acc = array(&s, "accounts").iter().find(|a| id(a) == "multi").unwrap().clone();
        assert_eq!(acc["memberIds"], json!(["m1"]));
        assert_eq!(acc["memberId"], json!("m1"));

        // Snapshot de documento antigo (sem `memberIds` gravado) deriva a
        // lista do `memberId` legado sem regravá-la no documento.
        let mut raw = json!({
            "members":[{"id":"m1","name":"Ana"}],
            "accounts":[{"id":"old","name":"Antiga","initialBalance":100,"memberId":"m1"}]
        });
        let snap = execute(&mut raw, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["accounts"][0]["memberIds"], json!(["m1"]));
        assert!(raw["accounts"][0].get("memberIds").is_none());
    }

    #[test]
    fn multi_holder_private_visibility_and_member_deletion_protection() {
        let mut s = json!({});
        put(&mut s, "members", json!({"id":"m1","name":"Ana"}));
        put(&mut s, "members", json!({"id":"m2","name":"Bruno"}));
        put(&mut s, "members", json!({"id":"m3","name":"Caio"}));
        execute(&mut s, json!({"type":"put","collection":"users","item":{"id":"u1","name":"Ana","role":"owner","memberId":"m1"}})).unwrap();
        execute(&mut s, json!({"type":"put","collection":"users","item":{"id":"u2","name":"Bruno","role":"adult","memberId":"m2"}})).unwrap();
        execute(&mut s, json!({"type":"put","collection":"users","item":{"id":"u3","name":"Caio","role":"adult","memberId":"m3"}})).unwrap();
        let owner = family::viewer_for(&s, "u1").unwrap();
        let second = family::viewer_for(&s, "u2").unwrap();
        let third = family::viewer_for(&s, "u3").unwrap();

        // Privada com dois titulares: ambos veem e gerenciam; o terceiro não.
        execute_as(
            &mut s,
            json!({"type":"put","collection":"accounts","item":{"id":"priv-multi","name":"Privada conjunta","initialBalance":100000,"memberIds":["m1","m2"],"visibility":"private"}}),
            Some(&owner),
        )
        .unwrap();
        let today = chrono::Local::now().date_naive().to_string();
        execute_as(
            &mut s,
            json!({"type":"put","collection":"transactions","item":{"id":"tx-multi","kind":"income","accountId":"priv-multi","amount":5000,"date":today}}),
            Some(&second),
        )
        .unwrap();
        let view_second = execute_as(&mut s.clone(), json!({"type":"snapshot"}), Some(&second)).unwrap();
        assert!(view_second["accounts"].as_array().unwrap().iter().any(|a| a["id"] == "priv-multi"));
        assert!(view_second["transactions"].as_array().unwrap().iter().any(|t| t["id"] == "tx-multi"));
        let view_third = execute_as(&mut s.clone(), json!({"type":"snapshot"}), Some(&third)).unwrap();
        assert!(!view_third["accounts"].as_array().unwrap().iter().any(|a| a["id"] == "priv-multi"));
        assert!(!view_third.to_string().contains("tx-multi"));
        // Segundo titular edita a conta privada; terceiro, não.
        execute_as(
            &mut s,
            json!({"type":"put","collection":"accounts","item":{"id":"priv-multi","name":"Privada editada","memberIds":["m1","m2"]}}),
            Some(&second),
        )
        .unwrap();
        let err = execute_as(
            &mut s.clone(),
            json!({"type":"put","collection":"accounts","item":{"id":"priv-multi","name":"Invasão"}}),
            Some(&third),
        )
        .unwrap_err();
        assert!(err.contains("Sem permissão"), "{err}");

        // Agregada multi-titular: titular vê detalhes; terceiro só o total.
        execute_as(
            &mut s,
            json!({"type":"put","collection":"accounts","item":{"id":"agg-multi","name":"Agregada","initialBalance":50000,"memberIds":["m1","m2"],"visibility":"aggregate"}}),
            Some(&owner),
        )
        .unwrap();
        let view_second = execute_as(&mut s.clone(), json!({"type":"snapshot"}), Some(&second)).unwrap();
        assert!(view_second["accounts"].as_array().unwrap().iter().any(|a| a["id"] == "agg-multi"));
        let view_third = execute_as(&mut s.clone(), json!({"type":"snapshot"}), Some(&third)).unwrap();
        assert!(!view_third["accounts"].as_array().unwrap().iter().any(|a| a["id"] == "agg-multi"));
        assert_eq!(view_third["privacy"]["aggregate"]["netWorth"], 50000);

        // Integrante referenciado só em `memberIds` (m2 não é o `memberId`)
        // não pode ser excluído.
        assert!(execute(
            &mut s,
            json!({"type":"delete","collection":"members","id":"m2"})
        )
        .is_err());
        // Nem o primeiro titular.
        assert!(execute(
            &mut s,
            json!({"type":"delete","collection":"members","id":"m1"})
        )
        .is_err());
    }

    #[test]
    fn multi_holder_expense_attribution_requires_holder_member_id() {
        let mut s = json!({});
        put(&mut s, "members", json!({"id":"m1","name":"Ana"}));
        put(&mut s, "members", json!({"id":"m2","name":"Bruno"}));
        put(&mut s, "members", json!({"id":"m3","name":"Caio"}));
        put(
            &mut s,
            "accounts",
            json!({"id":"multi","name":"Conjunta","initialBalance":0,"memberIds":["m1","m2"],"visibility":"joint"}),
        );
        put(
            &mut s,
            "accounts",
            json!({"id":"single","name":"Só Ana","initialBalance":0,"memberId":"m1","visibility":"joint"}),
        );
        let today = chrono::Local::now().date_naive().to_string();
        // Multi-titular sem `memberId`: fica não atribuída (não cai em m1).
        put(
            &mut s,
            "transactions",
            json!({"id":"e-multi-none","accountId":"multi","kind":"expense","amount":10000,"date":today}),
        );
        // Multi-titular com titular informado: atribuída a ele.
        put(
            &mut s,
            "transactions",
            json!({"id":"e-multi-m2","accountId":"multi","kind":"expense","amount":20000,"date":today,"memberId":"m2"}),
        );
        // Multi-titular com não titular: recusado na escrita.
        let err = execute(
            &mut s,
            json!({"type":"put","collection":"transactions","item":{"id":"e-multi-m3","accountId":"multi","kind":"expense","amount":1,"date":today,"memberId":"m3"}}),
        )
        .unwrap_err();
        assert!(err.contains("titular"), "{err}");
        // Titular único mantém o legado: sem `memberId`, atribui ao titular.
        put(
            &mut s,
            "transactions",
            json!({"id":"e-single","accountId":"single","kind":"expense","amount":30000,"date":today}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        let report = &snap["expenseSplit"];
        assert_eq!(report["totalExpense"], 60000);
        assert_eq!(report["unassignedPaid"], 10000);
        assert_eq!(report["unassignedShare"], 10000);
        let rows = report["members"].as_array().unwrap();
        let line = |member: &str| rows.iter().find(|r| r["memberId"] == member).unwrap();
        assert_eq!(line("m1")["paid"], 30000);
        assert_eq!(line("m1")["share"], 30000);
        assert_eq!(line("m2")["paid"], 20000);
        assert_eq!(line("m2")["share"], 20000);
        assert_eq!(line("m3")["paid"], 0);
        // Conta de titular único aceita `memberId` de outro pagador (legado).
        put(
            &mut s,
            "transactions",
            json!({"id":"e-single-m2","accountId":"single","kind":"expense","amount":7000,"date":today,"memberId":"m2"}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        let rows = snap["expenseSplit"]["members"].as_array().unwrap();
        let bruno = rows.iter().find(|r| r["memberId"] == "m2").unwrap();
        assert_eq!(bruno["paid"], 27000);
    }

    fn loan_item(start: &str, link: Option<&str>) -> Value {
        let mut item = json!({
            "id":"loan1","name":"Financiamento","type":"loan","currency":"BRL",
            "loanPrincipal":300000,"loanAnnualRateBps":0,"loanTermMonths":3,
            "loanSystem":"price","loanStartDate":start,"loanDueDay":10
        });
        if let Some(link) = link {
            item["loanLiabilityId"] = json!(link);
        }
        item
    }

    #[test]
    fn loan_account_portfolio_linking_without_double_count() {
        let mut s = json!({});
        let today = chrono::Local::now().date_naive();
        let start = today
            .with_day(1)
            .unwrap()
            .checked_sub_months(Months::new(2))
            .unwrap()
            .with_day(10)
            .unwrap()
            .to_string();
        let past = (today - chrono::Duration::days(30)).to_string();
        put(&mut s, "members", json!({"id":"m1","name":"Ana"}));
        put(
            &mut s,
            "accounts",
            json!({"id":"bank","name":"Banco","initialBalance":1000000,"memberId":"m1"}),
        );
        put(
            &mut s,
            "assets",
            json!({"id":"liab1","kind":"liability","name":"Financiamento manual","amount":999999,"currency":"BRL","date":past}),
        );
        // Sem vínculo: o devedor calculado é o único passivo e não é caixa.
        put(&mut s, "accounts", loan_item(&start, None));
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        let acc = snap["accounts"].as_array().unwrap().iter().find(|a| a["id"] == "loan1").unwrap();
        let schedule = acc["loanSchedule"].as_array().unwrap();
        assert_eq!(schedule.len(), 3);
        assert_eq!(schedule[0]["amount"], 100000);
        let paid = schedule
            .iter()
            .filter(|i| i["dueDate"].as_str().unwrap() <= today.to_string().as_str())
            .count();
        let outstanding = acc["outstandingBalance"].as_i64().unwrap();
        assert_eq!(outstanding, (3 - paid as i64) * 100000);
        assert_eq!(acc["paidInstallments"], json!(paid));
        assert_eq!(acc["totalInstallments"], 3);
        assert!(acc["nextDueDate"].as_str().unwrap() > today.to_string().as_str());
        assert_eq!(snap["summary"]["balances"]["loan1"], 0);
        assert_eq!(snap["portfolio"]["cash"], 1000000, "loan não entra no caixa");
        assert_eq!(snap["portfolio"]["liabilities"], outstanding + 999999);
        assert_eq!(snap["portfolio"]["netWorth"], 1000000 - outstanding - 999999);
        assert!(snap["upcomingBills"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["kind"] == "loan_installment" && b["amountCents"] == 100000));

        // Com vínculo: o passivo manual sai dos totais (sem dupla contagem).
        put(&mut s, "accounts", loan_item(&start, Some("liab1")));
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["portfolio"]["liabilities"], outstanding);
        assert_eq!(snap["portfolio"]["netWorth"], 1000000 - outstanding);
        let manual = snap["portfolio"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "liab1")
            .unwrap();
        assert_eq!(manual["excludedFromTotals"], true);
        assert_eq!(manual["linkedLoanAccountId"], json!("loan1"));
        // Vencimentos: só as parcelas do financiamento, sem o passivo manual.
        let bills = snap["upcomingBills"].as_array().unwrap();
        assert!(bills.iter().any(|b| b["kind"] == "loan_installment"));
        assert!(!bills.iter().any(|b| b["kind"] == "liability"));

        // Exclusões protegidas enquanto vinculado, dos dois lados.
        let err = execute(&mut s, json!({"type":"delete","collection":"assets","id":"liab1"})).unwrap_err();
        assert!(err.contains("vinculado"), "{err}");
        let err = execute(&mut s, json!({"type":"delete","collection":"accounts","id":"loan1"})).unwrap_err();
        assert!(err.contains("Desvincule"), "{err}");

        // Desvincular (string vazia) volta a contar o passivo manual.
        let mut unlinked = loan_item(&start, None);
        unlinked["loanLiabilityId"] = json!("");
        put(&mut s, "accounts", unlinked);
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["portfolio"]["liabilities"], outstanding + 999999);
    }

    #[test]
    fn loan_validation_and_no_transactions_on_loan_accounts() {
        let mut s = json!({});
        let today = chrono::Local::now().date_naive();
        let start = today
            .with_day(1)
            .unwrap()
            .checked_sub_months(Months::new(1))
            .unwrap()
            .with_day(10)
            .unwrap()
            .to_string();
        let past = (today - chrono::Duration::days(30)).to_string();
        put(&mut s, "members", json!({"id":"m1","name":"Ana"}));
        put(
            &mut s,
            "accounts",
            json!({"id":"bank","name":"Banco","initialBalance":100000,"memberId":"m1"}),
        );
        put(
            &mut s,
            "assets",
            json!({"id":"liab1","kind":"liability","name":"Manual","amount":1000,"currency":"BRL","date":past}),
        );
        put(
            &mut s,
            "assets",
            json!({"id":"bem1","kind":"asset","name":"Casa","amount":1000,"currency":"BRL","date":past}),
        );
        put(
            &mut s,
            "assets",
            json!({"id":"liab_usd","kind":"liability","name":"Dólar","amount":1000,"currency":"USD","date":past}),
        );
        let today_s = today.to_string();

        let bad_cases: Vec<(Value, &str)> = vec![
            (json!({"loanPrincipal":0}), "loanPrincipal"),
            (json!({"loanPrincipal":-100}), "loanPrincipal"),
            (json!({"loanTermMonths":0}), "loanTermMonths"),
            (json!({"loanTermMonths":601}), "loanTermMonths"),
            (json!({"loanAnnualRateBps":-1}), "loanAnnualRateBps"),
            (json!({"loanAnnualRateBps":100001}), "loanAnnualRateBps"),
            (json!({"loanSystem":"fixed"}), "loanSystem"),
            (json!({"loanStartDate":"2026-02-30"}), "loanStartDate"),
            (json!({"loanStartDate":"10/01/2026"}), "loanStartDate"),
            (json!({"loanDueDay":0}), "loanDueDay"),
            (json!({"loanDueDay":32}), "loanDueDay"),
            (json!({"initialBalance":5000}), "saldo inicial"),
            (json!({"loanLiabilityId":"inexistente"}), "não encontrado"),
            (json!({"loanLiabilityId":"bem1"}), "não encontrado"),
            (json!({"loanLiabilityId":"liab_usd"}), "mesma moeda"),
        ];
        for (over, needle) in bad_cases {
            let mut item = loan_item(&start, None);
            for (k, v) in over.as_object().unwrap() {
                item[k] = v.clone();
            }
            let err = execute(
                &mut s,
                json!({"type":"put","collection":"accounts","item":item}),
            )
            .unwrap_err();
            assert!(err.contains(needle), "{err} deveria conter {needle}");
        }

        put(&mut s, "accounts", loan_item(&start, Some("liab1")));
        // Segundo financiamento no mesmo passivo manual é recusado.
        let mut second = loan_item(&start, Some("liab1"));
        second["id"] = json!("loan2");
        assert!(execute(
            &mut s,
            json!({"type":"put","collection":"accounts","item":second})
        )
        .is_err());

        // Movimentação em conta `loan` é recusada.
        let err = execute(
            &mut s,
            json!({"type":"put","collection":"transactions","item":{"id":"tx-loan","accountId":"loan1","kind":"expense","amount":1000,"date":today_s}}),
        )
        .unwrap_err();
        assert!(err.contains("financiamento"), "{err}");

        // Converter conta com movimentações em financiamento é recusado.
        put(
            &mut s,
            "transactions",
            json!({"id":"tx-bank","accountId":"bank","kind":"income","amount":1000,"date":today_s}),
        );
        let mut convert = loan_item(&start, None);
        convert["id"] = json!("bank");
        let err = execute(
            &mut s,
            json!({"type":"put","collection":"accounts","item":convert}),
        )
        .unwrap_err();
        assert!(err.contains("vinculadas"), "{err}");
    }
}
