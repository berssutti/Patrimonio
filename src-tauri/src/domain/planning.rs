use super::*;
use chrono::{Datelike, Months};
use serde_json::Map;
use std::collections::BTreeSet;

const MAX_MONEY: i64 = 9_007_199_254_740_991;
const MAX_BPS: i64 = 100_000;
const MIN_BPS: i64 = -9_999;

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn today_date() -> NaiveDate {
    chrono::Local::now().date_naive()
}
fn today_str() -> String {
    today_date().to_string()
}
fn clamp_money(v: i128) -> i64 {
    v.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}
fn sat_sum(values: impl Iterator<Item = i128>) -> i64 {
    clamp_money(values.fold(0i128, |a, b| a.saturating_add(b)))
}
fn amount_of(v: &Value) -> i64 {
    v["amount"].as_i64().unwrap_or(0).max(0)
}
fn months_between(from: NaiveDate, to: NaiveDate) -> i64 {
    (to.year() - from.year()) as i64 * 12 + to.month() as i64 - from.month() as i64
}
fn parse_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}
fn first_number(text: &str) -> Option<i64> {
    let mut cur = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            cur.push(c);
        } else if !cur.is_empty() {
            break;
        }
    }
    if cur.is_empty() {
        None
    } else {
        cur.parse().ok()
    }
}
fn fold(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'ê' | 'ë' => 'e',
            'í' | 'ì' => 'i',
            'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' => 'u',
            'ç' => 'c',
            _ => c.to_ascii_lowercase(),
        })
        .collect()
}
fn validate_bps(field: &str, v: Option<i64>, present: bool) -> Result<(), String> {
    if present {
        match v {
            Some(n) if (MIN_BPS..=MAX_BPS).contains(&n) => Ok(()),
            _ => Err(format!(
                "{field} inválido (pontos-base entre -9999 e 100000)"
            )),
        }
    } else {
        Ok(())
    }
}
fn validate_money(field: &str, v: &Value) -> Result<Option<i64>, String> {
    if v.is_null() {
        return Ok(None);
    }
    match v.as_i64() {
        Some(n) if (0..=MAX_MONEY).contains(&n) => Ok(Some(n)),
        _ => Err(format!("{field} inválido")),
    }
}
fn goal_return_bps(goal: &Value) -> i64 {
    for k in [
        "expectedAnnualReturnBps",
        "annualReturnBps",
        "annualReturnRateBps",
    ] {
        if let Some(n) = goal[k].as_i64() {
            return n.clamp(MIN_BPS, MAX_BPS);
        }
    }
    0
}
fn goal_inflation_bps(goal: &Value) -> i64 {
    for k in [
        "expectedAnnualInflationBps",
        "annualInflationBps",
        "inflationAnnualBps",
    ] {
        if let Some(n) = goal[k].as_i64() {
            return n.clamp(MIN_BPS, MAX_BPS);
        }
    }
    0
}
// ---------- Fase 3.1/3.5: campos novos de objetivos e moedas ----------
//
// Valores canônicos gravados (a interface mostra os rótulos):
// - `riskTolerance`: "baixa" | "média" | "alta" (níveis 1/2/3, os mesmos de
//   `risk_level` para investimentos; aliases em inglês/português aceitos).
// - `liquidityNeed`: "imediata" | "curta" | "média" | "longa".
// - `flexibility`: "flexível" | "rígida".
// - `correctionIndex`: "none" | "ipca" | "custom" (+ `customIndexBps`).
// - `currency`: qualquer código ISO 4217 de três letras (maiúsculas).
// - `ownerKind`: "member" | "family".
// Objetivos legados sem os campos recebem padrões retrocompatíveis na
// normalização e, para registros antigos ainda não regravados, também na
// exibição (`goal_display_fields`): tolerância "média", liquidez derivada do
// prazo, flexível, correção IPCA quando já havia premissa de inflação (o
// comportamento anterior) e "none" caso contrário, dono "member", BRL.

struct CorrectionInfo {
    index: String,
    bps: i64,
    source: String,
    series_name: Option<String>,
    series_latest_date: Option<String>,
    series_points: usize,
}

fn goal_currency_code(goal: &Value) -> String {
    goal["currency"]
        .as_str()
        .and_then(portfolio::normalize_currency_code)
        .unwrap_or_else(|| "BRL".to_string())
}

fn parse_risk_tolerance(raw: &str) -> Option<String> {
    // Os valores canônicos femininos ("baixa"/"alta") não casam com os
    // testes masculinos de `risk_level` ("baixo"/"alto"), então são
    // reconhecidos aqui antes de delegar aos aliases existentes.
    let t = fold(raw.trim());
    if t == "baixa" || t.contains("baix") {
        return Some("baixa".into());
    }
    if t == "alta" || t.contains("alt") && !t.contains("altern") {
        return Some("alta".into());
    }
    match risk_level(raw) {
        Some(1) => Some("baixa".into()),
        Some(2) => Some("média".into()),
        Some(3) => Some("alta".into()),
        _ => None,
    }
}
fn risk_tolerance_level(canonical: &str) -> Option<i32> {
    match canonical {
        "baixa" => Some(1),
        "média" => Some(2),
        "alta" => Some(3),
        _ => parse_risk_tolerance(canonical).map(|c| match c.as_str() {
            "baixa" => 1,
            "média" => 2,
            _ => 3,
        }),
    }
}
fn default_liquidity_need(deadline: Option<NaiveDate>, today: NaiveDate) -> &'static str {
    match deadline {
        None => "longa",
        Some(d) => {
            let months = months_between(today, d);
            if months <= 3 {
                "imediata"
            } else if months <= 12 {
                "curta"
            } else if months <= 36 {
                "média"
            } else {
                "longa"
            }
        }
    }
}
fn parse_liquidity_need(raw: &str) -> Option<String> {
    let t = fold(raw.trim());
    if t.is_empty() {
        return None;
    }
    if t.contains("imediat") || t.contains("diaria") || t.contains("daily") || t == "d+0" {
        return Some("imediata".into());
    }
    if t.contains("curta") || t.contains("short") {
        return Some("curta".into());
    }
    if t.contains("media") || t.contains("moderada") || t.contains("medium") {
        return Some("média".into());
    }
    if t.contains("longa") || t.contains("long") {
        return Some("longa".into());
    }
    match liquidity_level(raw) {
        Some(1) => Some("imediata".into()),
        Some(2) => Some("curta".into()),
        Some(3) => Some("longa".into()),
        _ => None,
    }
}
fn liquidity_need_threshold(canonical: &str) -> i32 {
    match fold(canonical) {
        t if t == "imediata" => 1,
        t if t == "curta" => 2,
        _ => 3,
    }
}
fn parse_flexibility(raw: &str) -> Option<String> {
    let t = fold(raw.trim());
    if t.contains("rigid") || t.contains("fixa") || t == "fixo" {
        Some("rígida".into())
    } else if t.contains("flex") {
        Some("flexível".into())
    } else {
        None
    }
}
fn parse_correction_index(raw: &str) -> Option<String> {
    let t = fold(raw.trim());
    if t.is_empty() || t == "none" || t.contains("nenhum") || t.contains("sem correcao") {
        Some("none".into())
    } else if t.contains("ipca") {
        Some("ipca".into())
    } else if t.contains("custom") || t.contains("personaliz") || t.contains("manual") {
        Some("custom".into())
    } else {
        None
    }
}
fn parse_owner_kind(raw: &str) -> Option<String> {
    let t = fold(raw.trim());
    if t.contains("family") || t.contains("familia") || t.contains("familiar") {
        Some("family".into())
    } else if t == "member" || t.contains("membro") || t.contains("integrante") || t.contains("pessoal") {
        Some("member".into())
    } else {
        None
    }
}

/// Campos novos já resolvidos (com padrões retrocompatíveis) de um objetivo,
/// usados tanto na gravação quanto na exibição de registros legados.
struct GoalDisplayFields {
    currency: String,
    risk_tolerance: String,
    liquidity_need: String,
    flexibility: String,
    correction_index: String,
    custom_index_bps: Option<i64>,
    owner_kind: String,
}
fn goal_display_fields(goal: &Value, today: NaiveDate) -> GoalDisplayFields {
    let risk = goal["riskTolerance"]
        .as_str()
        .and_then(parse_risk_tolerance)
        .unwrap_or_else(|| "média".into());
    let liquidity = goal["liquidityNeed"]
        .as_str()
        .and_then(parse_liquidity_need)
        .unwrap_or_else(|| default_liquidity_need(parse_date(s(goal, "deadline")), today).into());
    let flexibility = goal["flexibility"]
        .as_str()
        .and_then(parse_flexibility)
        .unwrap_or_else(|| "flexível".into());
    let correction = goal["correctionIndex"]
        .as_str()
        .and_then(parse_correction_index)
        .unwrap_or_else(|| {
            if goal_inflation_bps(goal) != 0 {
                "ipca".into()
            } else {
                "none".into()
            }
        });
    // `customIndexBps` pode vir como premissa anual explícita; sem ela, o
    // campo de inflação cadastrado serve de premissa (documentado na UI).
    let custom_bps = if correction == "custom" {
        goal["customIndexBps"].as_i64().or_else(|| {
            let infl = goal_inflation_bps(goal);
            if infl != 0 { Some(infl) } else { None }
        })
    } else {
        None
    };
    let owner = goal["ownerKind"]
        .as_str()
        .and_then(parse_owner_kind)
        .unwrap_or_else(|| "member".into());
    GoalDisplayFields {
        currency: goal_currency_code(goal),
        risk_tolerance: risk,
        liquidity_need: liquidity,
        flexibility: flexibility,
        correction_index: correction,
        custom_index_bps: custom_bps,
        owner_kind: owner,
    }
}

fn parse_series_value(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite() && *x > 0.0),
        Value::String(text) => {
            let cleaned = text.trim().replace(',', ".");
            cleaned.parse::<f64>().ok().filter(|x| x.is_finite() && *x > 0.0)
        }
        _ => None,
    }
}

/// Série de índice opcional em `state["indexSeries"]` (coleção que a Fase 4
/// registrará; aqui apenas tolerada quando presente). Devolve os pontos
/// (data, valor) do nome informado, ordenados, e a taxa anualizada em bps
/// entre o primeiro e o último ponto — premissa derivada da série quando
/// ela tem ao menos dois pontos em meses distintos.
fn index_series_annual_bps(
    state: &Value,
    needle: &str,
) -> Option<(i64, String, String, usize)> {
    let needle = fold(needle);
    let mut points: Vec<(NaiveDate, f64)> = Vec::new();
    for entry in array(state, "indexSeries") {
        let name = format!(
            "{} {}",
            s(entry, "name"),
            s(entry, "kind")
        );
        if !fold(&name).contains(&needle) {
            continue;
        }
        let Some(date) = parse_date(s(entry, "date")) else {
            continue;
        };
        let Some(value) = parse_series_value(&entry["value"]) else {
            continue;
        };
        points.push((date, value));
    }
    points.sort_by_key(|(d, _)| *d);
    points.dedup_by_key(|(d, _)| *d);
    if points.len() < 2 {
        return None;
    }
    let (first_date, first_value) = points.first().unwrap();
    let (last_date, last_value) = points.last().unwrap();
    let span_months = months_between(*first_date, *last_date);
    if span_months < 1 || *first_value <= 0.0 || *last_value <= 0.0 {
        return None;
    }
    let annual = (last_value / first_value).powf(12.0 / span_months as f64) - 1.0;
    let bps = ((annual * 10_000.0).round() as i64).clamp(MIN_BPS, MAX_BPS);
    Some((
        bps,
        first_date.to_string(),
        last_date.to_string(),
        points.len(),
    ))
}

fn correction_for_goal(
    state: &Value,
    fields: &GoalDisplayFields,
    goal: &Value,
    months: i64,
) -> CorrectionInfo {
    let _ = months;
    match fields.correction_index.as_str() {
        "ipca" => {
            if let Some((bps, _first, last_date, points)) = index_series_annual_bps(state, "ipca") {
                CorrectionInfo {
                    index: "ipca".into(),
                    bps,
                    source: "index_series".into(),
                    series_name: Some("IPCA".into()),
                    series_latest_date: Some(last_date),
                    series_points: points,
                }
            } else {
                // Sem série (ou insuficiente): premissa anual cadastrada.
                CorrectionInfo {
                    index: "ipca".into(),
                    bps: goal_inflation_bps(goal),
                    source: "annual_premise".into(),
                    series_name: None,
                    series_latest_date: None,
                    series_points: 0,
                }
            }
        }
        "custom" => CorrectionInfo {
            index: "custom".into(),
            bps: fields.custom_index_bps.unwrap_or_else(|| goal_inflation_bps(goal)),
            source: "custom_bps".into(),
            series_name: None,
            series_latest_date: None,
            series_points: 0,
        },
        _ => CorrectionInfo {
            index: "none".into(),
            bps: 0,
            source: "none".into(),
            series_name: None,
            series_latest_date: None,
            series_points: 0,
        },
    }
}

fn correction_json(info: &CorrectionInfo, today: NaiveDate, months: i64) -> Value {
    let premise = match info.source.as_str() {
        "index_series" => format!(
            "Taxa anual derivada da série {} até {} ({} pontos)",
            info.series_name.as_deref().unwrap_or("IPCA"),
            info.series_latest_date.as_deref().unwrap_or("?"),
            info.series_points
        ),
        "custom_bps" => "Índice personalizado anual informado no objetivo".into(),
        "annual_premise" => {
            "Premissa anual de inflação cadastrada no objetivo (sem série de índice)".into()
        }
        _ => "Sem correção da meta".into(),
    };
    json!({
        "index": info.index,
        "annualBps": info.bps,
        "source": info.source,
        "baseDate": today.to_string(),
        "months": months,
        "premise": premise,
        "seriesName": info.series_name,
        "seriesLatestDate": info.series_latest_date,
        "seriesPoints": info.series_points,
    })
}

/// Taxa anual (em bps) necessária para atingir `target` em `months` meses
/// com aportes mensais de `monthly`, por busca binária no valor futuro.
/// `None` quando nem o teto de premissas a alcança ou o prazo não permite.
fn required_annual_return_bps(
    current: i64,
    monthly: i64,
    months: i64,
    target: i64,
) -> Option<i64> {
    if months <= 0 || target <= 0 {
        return None;
    }
    let future = |annual_bps: i64| -> f64 {
        let m = monthly_rate(annual_bps);
        let mut balance = current as f64;
        for _ in 0..months {
            balance = balance * (1.0 + m) + monthly as f64;
        }
        balance
    };
    if future(MAX_BPS) < target as f64 {
        return None;
    }
    if future(MIN_BPS) >= target as f64 {
        return Some(MIN_BPS);
    }
    let (mut lo, mut hi) = (MIN_BPS, MAX_BPS);
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if future(mid) >= target as f64 {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Some(hi)
}

const REQUIRED_RETURN_ATTENTION_BPS: i64 = 3000;
const REQUIRED_RETURN_IMPLAUSIBLE_BPS: i64 = 5000;

fn with_alloc_aliases(item: &Value) -> Value {
    let mut item = item.clone();
    normalize_allocation_shape(&mut item);
    item
}
fn goal_planned(goal: &Value) -> Option<i64> {
    for k in [
        "plannedMonthlyContribution",
        "plannedContribution",
        "monthlyContribution",
    ] {
        if let Some(n) = goal[k].as_i64() {
            return Some(n.max(0));
        }
    }
    None
}

fn investment_brl(state: &Value) -> Result<HashMap<String, Option<i64>>, String> {
    let today = today_str();
    let balances = portfolio::balances_at(state, &today)?;
    let report = portfolio::report(state, &today, &balances, false)?;
    let mut map = HashMap::new();
    for row in array(&report, "rows") {
        if row["kind"] == "investment" {
            map.insert(id(row).to_owned(), row["brl"].as_i64());
        }
    }
    Ok(map)
}

fn normalize_allocation_shape(item: &mut Value) {
    if !item.is_object() {
        return;
    }
    let kind = if !s(item, "sourceKind").is_empty() {
        s(item, "sourceKind").to_owned()
    } else if !s(item, "kind").is_empty() {
        s(item, "kind").to_owned()
    } else if !s(item, "investmentId").is_empty() {
        "investment".into()
    } else if !s(item, "accountId").is_empty() {
        "account".into()
    } else {
        String::new()
    };
    if !kind.is_empty() {
        item["sourceKind"] = json!(kind.clone());
        item["sourceType"] = json!(kind);
    }
    let source = if !s(item, "sourceId").is_empty() {
        s(item, "sourceId").to_owned()
    } else if kind == "investment" {
        s(item, "investmentId").to_owned()
    } else if kind == "account" {
        s(item, "accountId").to_owned()
    } else if !s(item, "investmentId").is_empty() {
        s(item, "investmentId").to_owned()
    } else {
        s(item, "accountId").to_owned()
    };
    if !source.is_empty() {
        item["sourceId"] = json!(source.clone());
        if kind == "account" {
            item["accountId"] = json!(source);
        } else if kind == "investment" {
            item["investmentId"] = json!(source);
        }
    }
    if item["amount"].is_null() && item["amountCents"].as_i64().is_some() {
        item["amount"] = item["amountCents"].clone();
    }
    let is_legacy = s(item, "id").starts_with("legacy:") && s(item, "origin") == "legacy";
    item["origin"] = json!(if is_legacy { "legacy" } else { "manual" });
    if let Some(obj) = item.as_object_mut() {
        obj.remove("kind");
        obj.remove("amountCents");
        if kind == "account" {
            obj.remove("investmentId");
        } else if kind == "investment" {
            obj.remove("accountId");
        }
    }
}

fn legacy_synth(state: &Value, goal: &Value, invmap: &HashMap<String, Option<i64>>) -> Vec<Value> {
    let mut out = Vec::new();
    let gid = id(goal);
    let current = goal["current"].as_i64().unwrap_or(0).max(0);
    let account = s(goal, "accountId");
    if current > 0 && !account.is_empty() && exists(state, "accounts", account) {
        // Alocações são gravadas em centavos BRL: objetivo legado em moeda
        // estrangeira tem o `current` original convertido pela cotação da
        // data quando ela existe (objetivos antigos são BRL por padrão).
        let today = today_str();
        let amount_brl = match portfolio::convert_amount(
            state,
            &goal_currency_code(goal),
            &today,
            current,
        ) {
            Ok(Some(v)) => v,
            _ => current,
        };
        out.push(json!({
            "id": format!("legacy:{gid}:account"),
            "goalId": gid,
            "sourceKind": "account",
            "sourceId": account,
            "amount": amount_brl,
            "origin": "legacy"
        }));
    }
    for inv in array(state, "investments") {
        if s(inv, "goalId") == gid {
            if let Some(Some(amount)) = invmap.get(id(inv)) {
                if *amount > 0 {
                    out.push(json!({
                        "id": format!("legacy:{gid}:investment:{}", id(inv)),
                        "goalId": gid,
                        "sourceKind": "investment",
                        "sourceId": id(inv),
                        "amount": amount,
                        "origin": "legacy"
                    }));
                }
            }
        }
    }
    out
}

fn has_stored_allocations(state: &Value, goal_id: &str) -> bool {
    array(state, "goalAllocations")
        .iter()
        .any(|a| s(a, "goalId") == goal_id)
}

fn residual_of(goal: &Value) -> i64 {
    goal["unassignedLegacyCurrent"]
        .as_i64()
        .or_else(|| goal["unallocatedCurrent"].as_i64())
        .unwrap_or(0)
        .max(0)
}
fn legacy_unassigned(state: &Value, goal: &Value, stored_any: bool) -> i64 {
    let migrated = goal["allocationsMigrated"] == true;
    if migrated || stored_any {
        return residual_of(goal);
    }
    let current = goal["current"].as_i64().unwrap_or(0).max(0);
    let account = s(goal, "accountId");
    if current > 0 && (account.is_empty() || !exists(state, "accounts", account)) {
        current
    } else {
        0
    }
}

pub(super) fn effective_allocations(state: &Value) -> Result<Vec<Value>, String> {
    let invmap = investment_brl(state)?;
    let mut out: Vec<Value> = Vec::new();
    let mut seen = HashSet::new();
    for item in array(state, "goalAllocations") {
        let mut item = item.clone();
        normalize_allocation_shape(&mut item);
        if seen.insert(id(&item).to_owned()) {
            out.push(item);
        }
    }
    for goal in array(state, "goals") {
        if goal["allocationsMigrated"] == true || has_stored_allocations(state, id(goal)) {
            continue;
        }
        for alloc in legacy_synth(state, goal, &invmap) {
            if seen.insert(id(&alloc).to_owned()) {
                out.push(alloc);
            }
        }
    }
    out.sort_by(|a, b| {
        (s(a, "goalId"), s(a, "sourceKind"), s(a, "sourceId"), id(a)).cmp(&(
            s(b, "goalId"),
            s(b, "sourceKind"),
            s(b, "sourceId"),
            id(b),
        ))
    });
    Ok(out)
}

pub(super) fn materialize_goal(state: &mut Value, goal_id: &str) -> Result<(), String> {
    if goal_id.is_empty() {
        return Ok(());
    }
    let goal = match array(state, "goals")
        .iter()
        .find(|g| id(g) == goal_id)
        .cloned()
    {
        Some(g) => g,
        None => return Ok(()),
    };
    if goal["allocationsMigrated"] == true {
        return Ok(());
    }
    let stored_any = has_stored_allocations(state, goal_id);
    let unassigned = if stored_any {
        legacy_unassigned(state, &goal, true)
    } else {
        let invmap = investment_brl(state)?;
        let synth = legacy_synth(state, &goal, &invmap);
        let unassigned = legacy_unassigned(state, &goal, false);
        let existing_ids: HashSet<String> = array(state, "goalAllocations")
            .iter()
            .map(|a| id(a).to_owned())
            .collect();
        let arr = state["goalAllocations"].as_array_mut().unwrap();
        for alloc in synth {
            if !existing_ids.contains(id(&alloc)) {
                arr.push(alloc);
            }
        }
        unassigned
    };
    let arr = state["goals"].as_array_mut().unwrap();
    if let Some(stored) = arr.iter_mut().find(|g| id(g) == goal_id) {
        stored["allocationsMigrated"] = json!(true);
        stored["unassignedLegacyCurrent"] = json!(unassigned);
        stored["unallocatedCurrent"] = json!(unassigned);
    }
    Ok(())
}

fn derived_current(state: &Value, goal: &Value, eff: &[Value]) -> i64 {
    let gid = id(goal);
    let stored_any = has_stored_allocations(state, gid);
    let sum = sat_sum(
        eff.iter()
            .filter(|a| s(a, "goalId") == gid)
            .map(|a| amount_of(a) as i128),
    );
    sum.saturating_add(legacy_unassigned(state, goal, stored_any))
}

pub(super) fn goal_current(state: &Value, goal: &Value) -> Result<i64, String> {
    let eff = effective_allocations(state)?;
    Ok(derived_current(state, goal, &eff))
}

pub(super) fn normalize_allocation(item: &mut Value) -> Result<(), String> {
    normalize_allocation_shape(item);
    if item["amount"].is_null() {
        return Ok(());
    }
    validate_money("Valor da alocação", &item["amount"])?;
    Ok(())
}

fn source_capacity(state: &Value, kind: &str, source_id: &str) -> Result<(i64, bool), String> {
    if kind == "account" {
        let account = array(state, "accounts")
            .iter()
            .find(|a| id(a) == source_id)
            .ok_or("Conta não encontrada")?;
        // Capacidade em centavos BRL: saldo na moeda da conta convertido
        // pela cotação da data; sem cotação, capacidade desconhecida.
        let today = today_str();
        let balances = portfolio::balances_at(state, &today)?;
        let balance = balances.get(source_id).copied().unwrap_or(0);
        let currency = account["currency"].as_str().unwrap_or("BRL");
        match portfolio::convert_amount(state, currency, &today, balance)? {
            Some(cap) => Ok((cap.max(0), true)),
            None => Ok((0, false)),
        }
    } else {
        let invmap = investment_brl(state)?;
        match invmap.get(source_id) {
            Some(Some(cap)) => Ok(((*cap).max(0), true)),
            _ => Ok((0, false)),
        }
    }
}

pub(super) fn validate_allocation(
    state: &Value,
    item: &Value,
    alloc_id: &str,
) -> Result<(), String> {
    let goal_id = s(item, "goalId");
    if goal_id.is_empty() || !exists(state, "goals", goal_id) {
        return Err("Objetivo não encontrado".into());
    }
    let kind = s(item, "sourceKind");
    if !matches!(kind, "account" | "investment") {
        return Err("Tipo de fonte da alocação inválido".into());
    }
    let source_id = s(item, "sourceId");
    if source_id.is_empty() {
        return Err("Fonte da alocação ausente".into());
    }
    let table = if kind == "account" {
        "accounts"
    } else {
        "investments"
    };
    if !exists(state, table, source_id) {
        return Err(format!("Referência inválida: sourceId ({kind})"));
    }
    let amount = item["amount"]
        .as_i64()
        .filter(|n| *n > 0 && *n <= MAX_MONEY)
        .ok_or("Valor da alocação deve ser inteiro positivo em centavos")?;
    let (capacity, known) = source_capacity(state, kind, source_id)?;
    if !known {
        let old = array(state, "goalAllocations")
            .iter()
            .find(|a| id(a) == alloc_id)
            .map(amount_of)
            .unwrap_or(0);
        if amount > old {
            return Err(if kind == "account" {
                "Conta sem cotação BRL atual para alocar".into()
            } else {
                "Investimento sem cotação BRL atual para alocar".into()
            });
        }
        return Ok(());
    }
    let eff = effective_allocations(state)?;
    let before: i128 = eff
        .iter()
        .filter(|a| s(a, "sourceKind") == kind && s(a, "sourceId") == source_id)
        .map(|a| amount_of(a) as i128)
        .sum();
    let old: i128 = eff
        .iter()
        .find(|a| id(a) == alloc_id)
        .map(|a| amount_of(a) as i128)
        .unwrap_or(0);
    let after = before - old + amount as i128;
    // Bloqueia apenas aumento que excede a capacidade; reduções/manutenção
    // continuam permitidas mesmo se um lançamento posterior gerou déficit.
    if known && after > capacity as i128 && after > before {
        return Err(if kind == "account" {
            "Alocação excede o saldo disponível da conta".into()
        } else {
            "Alocação excede o valor atual do investimento".into()
        });
    }
    Ok(())
}

pub(super) fn normalize_goal(item: &mut Value, state: &Value) -> Result<(), String> {
    if !item.is_object() {
        return Err("Item inválido".into());
    }
    let existing = array(state, "goals")
        .iter()
        .find(|g| id(g) == s(item, "id"))
        .cloned();
    // Fase 3.1/3.5: moeda do objetivo é qualquer código ISO 4217 (BRL é o
    // padrão). A meta é expressa nessa moeda; um objetivo existente mantém
    // a moeda (como contas), para não reinterpretar valores já gravados.
    {
        let existing_currency = existing
            .as_ref()
            .map(|old| goal_currency_code(old))
            .unwrap_or_else(|| "BRL".into());
        let code = if item["currency"].is_null()
            || matches!(item["currency"].as_str(), None | Some(""))
        {
            if !item["currency"].is_null() && item["currency"].as_str().is_none() {
                return Err(portfolio::CURRENCY_ERROR.into());
            }
            existing.as_ref().map(|_| existing_currency.clone()).unwrap_or_else(|| "BRL".into())
        } else {
            item["currency"]
                .as_str()
                .and_then(portfolio::normalize_currency_code)
                .ok_or(portfolio::CURRENCY_ERROR)?
        };
        if existing.is_some() && code != existing_currency {
            return Err("A moeda de um objetivo existente é fixa".into());
        }
        item["currency"] = json!(code);
    }
    // Fase 1: tipo do objetivo para vincular o diagnóstico (reserva, imóvel,
    // aposentadoria). Ausente em objetivos legados => "other".
    if !item["goalKind"].is_null() && item["goalKind"].as_str().is_none() {
        return Err("Tipo de objetivo inválido (goalKind)".into());
    }
    match item["goalKind"].as_str() {
        None | Some("") => {
            let preserved = existing
                .as_ref()
                .and_then(|old| old["goalKind"].as_str())
                .filter(|k| ["emergency", "home", "retirement", "other"].contains(k));
            item["goalKind"] = json!(preserved.unwrap_or("other"));
        }
        Some(k @ ("emergency" | "home" | "retirement" | "other")) => {
            item["goalKind"] = json!(k);
        }
        Some(_) => return Err("Tipo de objetivo inválido (goalKind)".into()),
    }
    let planned = validate_money("Aporte planejado", &item["plannedMonthlyContribution"])?
        .or_else(|| {
            validate_money("Aporte planejado", &item["plannedContribution"])
                .ok()
                .flatten()
        })
        .or_else(|| {
            validate_money("Aporte planejado", &item["monthlyContribution"])
                .ok()
                .flatten()
        });
    // Revalida apelidos presentes para não aceitar valor negativo silenciosamente.
    for alias in ["plannedContribution", "monthlyContribution"] {
        if !item[alias].is_null() {
            validate_money("Aporte planejado", &item[alias].clone())?;
        }
    }
    if let Some(n) = planned {
        item["plannedMonthlyContribution"] = json!(n);
    }
    // Prioridade da UI Objetivos: expectedAnnualReturnBps /
    // expectedAnnualInflationBps; demais nomes são aceitos como apelidos.
    for k in [
        "expectedAnnualReturnBps",
        "annualReturnBps",
        "annualReturnRateBps",
    ] {
        if !item[k].is_null() {
            validate_bps(k, item[k].as_i64(), true)?;
        }
    }
    if let Some(n) = item["expectedAnnualReturnBps"]
        .as_i64()
        .or_else(|| item["annualReturnBps"].as_i64())
        .or_else(|| item["annualReturnRateBps"].as_i64())
    {
        item["expectedAnnualReturnBps"] = json!(n);
        item["annualReturnBps"] = json!(n);
    }
    for k in [
        "expectedAnnualInflationBps",
        "annualInflationBps",
        "inflationAnnualBps",
    ] {
        if !item[k].is_null() {
            validate_bps(k, item[k].as_i64(), true)?;
        }
    }
    if let Some(n) = item["expectedAnnualInflationBps"]
        .as_i64()
        .or_else(|| item["annualInflationBps"].as_i64())
        .or_else(|| item["inflationAnnualBps"].as_i64())
    {
        item["expectedAnnualInflationBps"] = json!(n);
        item["annualInflationBps"] = json!(n);
    }
    // Fase 3.1: perfil, liquidez, flexibilidade, correção e dono. Aliases
    // em inglês/português são normalizados para os valores canônicos;
    // ausência preserva o valor existente ou usa o padrão retrocompatível.
    {
        let preserved = |field: &str| -> Option<String> {
            existing
                .as_ref()
                .and_then(|old| old[field].as_str())
                .map(str::to_owned)
        };
        // riskTolerance (baixa/média/alta; aliases low/medium/high etc.)
        if !item["riskTolerance"].is_null() && item["riskTolerance"].as_str().is_none() && !item["riskTolerance"].is_number() {
            return Err("Tolerância a risco inválida (riskTolerance)".into());
        }
        let risk_input = item["riskTolerance"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| item["riskTolerance"].as_i64().map(|n| n.to_string()))
            .filter(|v| !v.trim().is_empty());
        item["riskTolerance"] = json!(match risk_input {
            Some(ref raw) => parse_risk_tolerance(raw)
                .ok_or("Tolerância a risco inválida (riskTolerance: baixa, média ou alta)")?,
            None => preserved("riskTolerance")
                .and_then(|v| parse_risk_tolerance(&v))
                .unwrap_or_else(|| "média".into()),
        });
        // liquidityNeed (imediata/curta/média/longa)
        if !item["liquidityNeed"].is_null() && item["liquidityNeed"].as_str().is_none() {
            return Err("Liquidez necessária inválida (liquidityNeed)".into());
        }
        let liquidity_input = item["liquidityNeed"]
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .map(str::to_owned);
        item["liquidityNeed"] = json!(match liquidity_input {
            Some(ref raw) => parse_liquidity_need(raw)
                .ok_or("Liquidez necessária inválida (liquidityNeed: imediata, curta, média ou longa)")?,
            None => preserved("liquidityNeed")
                .and_then(|v| parse_liquidity_need(&v))
                .unwrap_or_else(|| {
                    default_liquidity_need(parse_date(s(item, "deadline")), today_date()).into()
                }),
        });
        // flexibility (flexível/rígida)
        if !item["flexibility"].is_null() && item["flexibility"].as_str().is_none() {
            return Err("Flexibilidade inválida (flexibility)".into());
        }
        let flex_input = item["flexibility"]
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .map(str::to_owned);
        item["flexibility"] = json!(match flex_input {
            Some(ref raw) => parse_flexibility(raw)
                .ok_or("Flexibilidade inválida (flexibility: flexível ou rígida)")?,
            None => preserved("flexibility")
                .and_then(|v| parse_flexibility(&v))
                .unwrap_or_else(|| "flexível".into()),
        });
        // correctionIndex (none/ipca/custom) + customIndexBps
        validate_bps("customIndexBps", item["customIndexBps"].as_i64(), !item["customIndexBps"].is_null())?;
        if !item["correctionIndex"].is_null() && item["correctionIndex"].as_str().is_none() {
            return Err("Índice de correção inválido (correctionIndex)".into());
        }
        let correction_input = item["correctionIndex"]
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .map(str::to_owned);
        let correction = match correction_input {
            Some(ref raw) => parse_correction_index(raw)
                .ok_or("Índice de correção inválido (correctionIndex: none, ipca ou custom)")?,
            None => preserved("correctionIndex")
                .and_then(|v| parse_correction_index(&v))
                .unwrap_or_else(|| {
                    if item["expectedAnnualInflationBps"].as_i64().unwrap_or(0) != 0
                        || existing
                            .as_ref()
                            .map(|old| goal_inflation_bps(old) != 0)
                            .unwrap_or(false)
                    {
                        "ipca".into()
                    } else {
                        "none".into()
                    }
                }),
        };
        item["correctionIndex"] = json!(correction.clone());
        if correction == "custom" {
            let custom_bps = item["customIndexBps"]
                .as_i64()
                .or_else(|| existing.as_ref().and_then(|old| old["customIndexBps"].as_i64()))
                .or_else(|| item["expectedAnnualInflationBps"].as_i64())
                .or_else(|| existing.as_ref().map(|old| goal_inflation_bps(old)).filter(|n| *n != 0));
            match custom_bps {
                Some(n) => item["customIndexBps"] = json!(n),
                None => {
                    return Err(
                        "Índice personalizado inválido: informe customIndexBps (pontos-base ao ano) para correctionIndex custom."
                            .into(),
                    )
                }
            }
        } else if let Some(obj) = item.as_object_mut() {
            obj.remove("customIndexBps");
        }
        // ownerKind (member/family)
        if !item["ownerKind"].is_null() && item["ownerKind"].as_str().is_none() {
            return Err("Dono do objetivo inválido (ownerKind)".into());
        }
        let owner_input = item["ownerKind"]
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .map(str::to_owned);
        item["ownerKind"] = json!(match owner_input {
            Some(ref raw) => parse_owner_kind(raw)
                .ok_or("Dono do objetivo inválido (ownerKind: member ou family)")?,
            None => preserved("ownerKind")
                .and_then(|v| parse_owner_kind(&v))
                .unwrap_or_else(|| "member".into()),
        });
    }
    let provided_unallocated =
        validate_money("unallocatedCurrent", &item["unallocatedCurrent"].clone())?.or_else(|| {
            validate_money(
                "unallocatedCurrent",
                &item["unassignedLegacyCurrent"].clone(),
            )
            .ok()
            .flatten()
        });
    validate_money("Valor alocado (current)", &item["current"].clone())?;
    if item["current"].is_null() {
        if let Some(old) = &existing {
            item["current"] = old["current"].clone();
        }
        if item["current"].is_null() {
            item["current"] = json!(0);
        }
    }
    if item["accountId"].is_null() {
        if let Some(old) = &existing {
            if !s(old, "accountId").is_empty() {
                item["accountId"] = old["accountId"].clone();
            }
        }
    }
    if !s(item, "deadline").is_empty() && parse_date(s(item, "deadline")).is_none() {
        return Err("Data do objetivo inválida".into());
    }
    if let Some(obj) = item.as_object_mut() {
        obj.remove("plannedContribution");
        obj.remove("monthlyContribution");
        obj.remove("inflationAnnualBps");
        obj.remove("annualReturnRateBps");
        obj.remove("allocationsMigrated");
        obj.remove("unassignedLegacyCurrent");
        obj.remove("unallocatedCurrent");
        if let Some(n) = provided_unallocated {
            obj.insert("unallocatedCurrent".into(), json!(n));
            obj.insert("unassignedLegacyCurrent".into(), json!(n));
        } else if let Some(old) = &existing {
            if let Some(n) = old["unallocatedCurrent"]
                .as_i64()
                .or_else(|| old["unassignedLegacyCurrent"].as_i64())
            {
                obj.insert("unallocatedCurrent".into(), json!(n));
                obj.insert("unassignedLegacyCurrent".into(), json!(n));
            }
        }
        if let Some(old) = &existing {
            if old["allocationsMigrated"] == true {
                obj.insert("allocationsMigrated".into(), json!(true));
            }
        }
    }
    Ok(())
}

pub(super) fn validate_goal_capacity(
    state: &Value,
    item: &Value,
    goal_id: &str,
) -> Result<(), String> {
    let existing = array(state, "goals").iter().find(|g| id(g) == goal_id);
    let migrated = existing
        .map(|g| g["allocationsMigrated"] == true)
        .unwrap_or(false);
    if migrated || has_stored_allocations(state, goal_id) {
        return Ok(());
    }
    let account = s(item, "accountId");
    if account.is_empty() {
        return Ok(());
    }
    let row = array(state, "accounts")
        .iter()
        .find(|a| id(a) == account)
        .ok_or("Conta não encontrada")?;
    // Alocações são denominadas em BRL: o valor legado (`current`, na moeda
    // do objetivo) é convertido pela cotação da data quando estrangeiro.
    let today0 = today_str();
    let proposed_original = item["current"].as_i64().unwrap_or(0).max(0);
    let proposed = match portfolio::convert_amount(
        state,
        &goal_currency_code(item),
        &today0,
        proposed_original,
    )? {
        Some(v) => v.max(0) as i128,
        None => proposed_original as i128,
    };
    let eff = effective_allocations(state)?;
    let before: i128 = eff
        .iter()
        .filter(|a| s(a, "sourceKind") == "account" && s(a, "sourceId") == account)
        .map(|a| amount_of(a) as i128)
        .sum();
    let old_this: i128 = eff
        .iter()
        .filter(|a| {
            id(a) != ""
                && s(a, "goalId") == goal_id
                && s(a, "sourceKind") == "account"
                && s(a, "sourceId") == account
        })
        .map(|a| amount_of(a) as i128)
        .sum();
    let after = before - old_this + proposed;
    let balances = portfolio::balances_at(state, &today0)?;
    let balance = balances.get(account).copied().unwrap_or(0);
    let account_currency = row["currency"].as_str().unwrap_or("BRL");
    match portfolio::convert_amount(state, account_currency, &today0, balance)? {
        Some(capacity) => {
            if after > capacity.max(0) as i128 && after > before {
                return Err("Alocações excedem o saldo disponível da conta".into());
            }
        }
        None => {
            if after > before {
                return Err("Conta sem cotação BRL atual para alocar".into());
            }
        }
    }
    Ok(())
}

/// Aplica `item.allocations` (formato da UI Objetivos) como substituição
/// completa das alocações do objetivo, de forma atômica no `put` do objetivo.
/// `current` efetivo = soma das alocações + `unallocatedCurrent`.
pub(super) fn apply_goal_allocations(
    state: &mut Value,
    item: &mut Value,
    goal_id: &str,
) -> Result<(), String> {
    let entries = item["allocations"]
        .as_array()
        .ok_or("Alocações do objetivo inválidas")?
        .clone();
    let mut records: Vec<Value> = Vec::new();
    let mut record_ids = HashSet::new();
    for (index, entry) in entries.iter().enumerate() {
        if !entry.is_object() {
            return Err("Alocação inválida".into());
        }
        let mut kind = s(entry, "sourceType").to_owned();
        if kind.is_empty() {
            kind = s(entry, "sourceKind").to_owned();
        }
        if kind.is_empty() {
            kind = s(entry, "kind").to_owned();
        }
        if kind.is_empty() && !s(entry, "investmentId").is_empty() {
            kind = "investment".into();
        }
        if kind.is_empty() && !s(entry, "accountId").is_empty() {
            kind = "account".into();
        }
        if !matches!(kind.as_str(), "account" | "investment") {
            return Err("Tipo de fonte da alocação inválido".into());
        }
        if !s(entry, "goalId").is_empty() && s(entry, "goalId") != goal_id {
            return Err("Alocação pertence a outro objetivo".into());
        }
        let mut source_id = s(entry, "sourceId").to_owned();
        if source_id.is_empty() && kind == "account" {
            source_id = s(entry, "accountId").to_owned();
        }
        if source_id.is_empty() && kind == "investment" {
            source_id = s(entry, "investmentId").to_owned();
        }
        if source_id.is_empty() {
            source_id = s(entry, "accountId").to_owned();
        }
        if source_id.is_empty() {
            source_id = s(entry, "investmentId").to_owned();
        }
        if source_id.is_empty() {
            return Err("Fonte da alocação ausente".into());
        }
        let amount = entry["amount"]
            .as_i64()
            .filter(|n| *n > 0 && *n <= MAX_MONEY)
            .ok_or("Valor da alocação deve ser inteiro positivo em centavos")?;
        let table = if kind == "account" {
            "accounts"
        } else {
            "investments"
        };
        if !exists(state, table, &source_id) {
            return Err(format!("Referência inválida: sourceId ({kind})"));
        }
        let alloc_id = if !s(entry, "id").is_empty() {
            s(entry, "id").to_owned()
        } else {
            format!("goal:{goal_id}:alloc:{index}:{kind}:{source_id}")
        };
        if !record_ids.insert(alloc_id.clone()) {
            return Err("Identificador de alocação duplicado".into());
        }
        if array(state, "goalAllocations")
            .iter()
            .any(|a| id(a) == alloc_id && s(a, "goalId") != goal_id)
        {
            return Err("Identificador de alocação duplicado".into());
        }
        let origin = if s(entry, "origin") == "legacy" && alloc_id.starts_with("legacy:") {
            "legacy"
        } else {
            "manual"
        };
        let mut record = json!({
            "id": alloc_id,
            "goalId": goal_id,
            "sourceKind": kind,
            "sourceId": source_id,
            "amount": amount,
            "origin": origin
        });
        normalize_allocation_shape(&mut record);
        records.push(record);
    }
    // Capacidade por fonte: compara antes (inclui legado/outras metas)
    // com depois (troca as alocações deste objetivo pelas novas).
    let eff = effective_allocations(state)?;
    let mut sources = BTreeSet::new();
    for r in &records {
        sources.insert((s(r, "sourceKind").to_owned(), s(r, "sourceId").to_owned()));
    }
    for (kind, source_id) in &sources {
        let before: i128 = eff
            .iter()
            .filter(|a| s(a, "sourceKind") == kind && s(a, "sourceId") == source_id)
            .map(|a| amount_of(a) as i128)
            .sum();
        let old_this: i128 = eff
            .iter()
            .filter(|a| {
                s(a, "goalId") == goal_id
                    && s(a, "sourceKind") == kind
                    && s(a, "sourceId") == source_id
            })
            .map(|a| amount_of(a) as i128)
            .sum();
        let new_this: i128 = records
            .iter()
            .filter(|a| s(a, "sourceKind") == kind && s(a, "sourceId") == source_id)
            .map(|a| amount_of(a) as i128)
            .sum();
        let after = before - old_this + new_this;
        let (capacity, known) = source_capacity(state, kind, source_id)?;
        if !known && after > before {
            return Err(if kind == "account" {
                "Conta sem cotação BRL atual para alocar".into()
            } else {
                "Investimento sem cotação BRL atual para alocar".into()
            });
        }
        if known && after > capacity as i128 && after > before {
            return Err(if kind == "account" {
                "Alocação excede o saldo disponível da conta".into()
            } else {
                "Alocação excede o valor atual do investimento".into()
            });
        }
    }
    let provided_unallocated = item["unallocatedCurrent"].as_i64();
    materialize_goal(state, goal_id)?;
    let residual = match provided_unallocated {
        Some(n) => n.max(0),
        None => array(state, "goals")
            .iter()
            .find(|g| id(g) == goal_id)
            .map(|g| g["unassignedLegacyCurrent"].as_i64().unwrap_or(0).max(0))
            .unwrap_or(0),
    };
    let arr = state["goalAllocations"].as_array_mut().unwrap();
    arr.retain(|a| s(a, "goalId") != goal_id);
    arr.extend(records);
    item["allocationsMigrated"] = json!(true);
    item["unallocatedCurrent"] = json!(residual);
    item["unassignedLegacyCurrent"] = json!(residual);
    Ok(())
}

pub(super) fn normalize_budget(state: &Value, item: &mut Value) -> Result<(), String> {
    if !item.is_object() {
        return Err("Item inválido".into());
    }
    if item["amount"].is_null() && !item["amountCents"].is_null() {
        item["amount"] = item["amountCents"].clone();
    }
    if let Some(obj) = item.as_object_mut() {
        obj.remove("amountCents");
    }
    let category = s(item, "categoryId").to_owned();
    if category.is_empty() || !exists(state, "categories", &category) {
        return Err("Categoria não encontrada".into());
    }
    let month = s(item, "month").to_owned();
    let valid_month = month.len() == 7
        && NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d")
            .map(|d| d.format("%Y-%m").to_string() == month)
            .unwrap_or(false);
    if !valid_month {
        return Err("Mês do orçamento inválido (YYYY-MM)".into());
    }
    if item["amount"].is_null() {
        return Err("Valor do orçamento inválido".into());
    }
    validate_money("Valor do orçamento", &item["amount"].clone())?;
    match item["currency"].as_str() {
        None | Some("") => item["currency"] = json!("BRL"),
        Some("BRL") => {}
        Some(_) => return Err("Orçamentos suportam BRL inicialmente".into()),
    }
    let my_id = s(item, "id").to_owned();
    if array(state, "budgets")
        .iter()
        .any(|b| id(b) != my_id && s(b, "categoryId") == category && s(b, "month") == month)
    {
        return Err("Já existe orçamento para esta categoria neste mês".into());
    }
    Ok(())
}

fn monthly_rate(annual_bps: i64) -> f64 {
    (1.0 + annual_bps as f64 / 10_000.0).powf(1.0 / 12.0) - 1.0
}
fn adjusted_target(target: i64, months: i64, inflation_bps: i64) -> i64 {
    let factor = (1.0 + inflation_bps as f64 / 10_000.0).powf(months as f64 / 12.0);
    clamp_money((target as f64 * factor).round() as i128)
}
fn required_monthly(
    current: i64,
    target: i64,
    months: i64,
    annual_bps: i64,
    inflation_bps: i64,
) -> Option<i64> {
    let goal_amount = adjusted_target(target, months, inflation_bps);
    if months <= 0 {
        return if current >= goal_amount {
            Some(0)
        } else {
            None
        };
    }
    let m = monthly_rate(annual_bps);
    let factor_pow = (1.0 + m).powf(months as f64);
    let future_initial = (current as f64 * factor_pow).round() as i128;
    let gap = goal_amount as i128 - future_initial;
    if gap <= 0 {
        return Some(0);
    }
    let annuity = if m.abs() < 1e-12 {
        months as f64
    } else {
        (factor_pow - 1.0) / m
    };
    if !(annuity > 0.0) {
        return None;
    }
    Some(clamp_money((gap as f64 / annuity).ceil() as i128))
}

#[allow(dead_code)]
fn project(
    initial: i64,
    monthly: i64,
    months: i64,
    annual_bps: i64,
    inflation_bps: i64,
    target: Option<i64>,
    start: NaiveDate,
    include_series: bool,
) -> Value {
    // Uso genérico (simulações): a premissa de inflação corrige a meta e
    // deflaciona os saldos reais, como antes.
    project_with_correction(
        initial,
        monthly,
        months,
        annual_bps,
        inflation_bps,
        inflation_bps,
        target,
        start,
        include_series,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn project_with_correction(
    initial: i64,
    monthly: i64,
    months: i64,
    annual_bps: i64,
    inflation_bps: i64,
    correction_bps: i64,
    target: Option<i64>,
    start: NaiveDate,
    include_series: bool,
    correction: Option<Value>,
) -> Value {
    let m = monthly_rate(annual_bps);
    let mut balance: i128 = initial as i128;
    let mut total_interest: i128 = 0;
    let mut series = Vec::new();
    let inflation_factor = |elapsed: i64| -> f64 {
        (1.0 + inflation_bps as f64 / 10_000.0).powf(elapsed as f64 / 12.0)
    };
    let mut yearly = vec![json!({
        "index": 0,
        "year": 0,
        "month": 0,
        "nominalBalance": initial,
        "finalNominalBalance": initial,
        "balance": initial,
        "realBalance": initial,
        "finalRealBalance": initial,
        "contributions": 0,
        "totalContributions": 0,
        "interest": 0,
        "totalInterest": 0
    })];
    for i in 1..=months.max(0) {
        let interest = (balance as f64 * m).round() as i128;
        total_interest = total_interest.saturating_add(interest);
        balance = balance
            .saturating_add(interest)
            .saturating_add(monthly as i128);
        if include_series {
            let label = start
                .with_day(1)
                .unwrap()
                .checked_add_months(Months::new((i - 1) as u32))
                .map(|d| d.format("%Y-%m").to_string())
                .unwrap_or_default();
            series.push(json!({
                "index": i,
                "month": label,
                "interest": clamp_money(interest),
                "contribution": monthly,
                "balance": clamp_money(balance)
            }));
        }
        if i % 12 == 0 || i == months {
            let nominal = clamp_money(balance);
            let real = clamp_money((balance as f64 / inflation_factor(i)).round() as i128);
            let year = ((i + 11) / 12) as i64;
            yearly.push(json!({
                "index": year,
                "year": year,
                "month": i,
                "nominalBalance": nominal,
                "finalNominalBalance": nominal,
                "balance": nominal,
                "realBalance": real,
                "finalRealBalance": real,
                "contributions": clamp_money(monthly as i128 * i as i128),
                "totalContributions": clamp_money(monthly as i128 * i as i128),
                "interest": clamp_money(total_interest),
                "totalInterest": clamp_money(total_interest)
            }));
        }
    }
    let target_adjusted = target.map(|t| adjusted_target(t, months, correction_bps));
    let final_balance = clamp_money(balance);
    let (shortfall, surplus, reaches) = match target_adjusted {
        Some(t) => (
            Some((t as i128 - final_balance as i128).max(0)),
            Some((final_balance as i128 - t as i128).max(0)),
            Some(final_balance >= t),
        ),
        None => (None, None, None),
    };
    let required = target.map(|t| required_monthly(initial, t, months, annual_bps, correction_bps));
    json!({
        "initialAmount": initial,
        "monthlyContribution": monthly,
        "months": months,
        "annualReturnBps": annual_bps,
        "expectedAnnualReturnBps": annual_bps,
        "annualInflationBps": inflation_bps,
        "expectedAnnualInflationBps": inflation_bps,
        "finalBalance": final_balance,
        "finalNominalBalance": final_balance,
        "finalRealBalance": clamp_money((balance as f64 / inflation_factor(months.max(0))).round() as i128),
        "yearly": yearly,
        "totalContributions": clamp_money(monthly as i128 * months.max(0) as i128),
        "totalInterest": clamp_money(total_interest),
        "targetAmount": target,
        "targetAdjusted": target_adjusted,
        "shortfall": shortfall.map(clamp_money),
        "surplus": surplus.map(clamp_money),
        "reachesTarget": reaches,
        "requiredMonthlyContribution": required.flatten(),
        "correctionAnnualBps": correction_bps,
        "targetCorrectionAnnualBps": correction_bps,
        "correction": correction.unwrap_or_else(|| json!({
            "index": if correction_bps != 0 { "annual_premise" } else { "none" },
            "annualBps": correction_bps,
            "source": if correction_bps != 0 { "annual_premise" } else { "none" },
            "baseDate": start.to_string(),
            "months": months,
        })),
        "series": series
    })
}

pub(super) fn liquidity_level(raw: &str) -> Option<i32> {
    let t = fold(raw.trim());
    if t.is_empty() {
        return None;
    }
    if t.contains("vencimento")
        || t.contains("carencia")
        || t.contains("bloquead")
        || t.contains("sem liquidez")
        || t.contains("baixa liquidez")
        || t.contains("lock")
    {
        return Some(3);
    }
    if t.contains("diaria")
        || t.contains("imediat")
        || t.contains("daily")
        || t == "d+0"
        || t.contains("liquidez alta")
    {
        return Some(1);
    }
    let days = if t.contains("dia") || t.contains("d+") {
        first_number(&t)
    } else {
        None
    };
    if let Some(n) = days {
        return Some(if n <= 30 {
            1
        } else if n <= 90 {
            2
        } else {
            3
        });
    }
    if t.contains("media") || t.contains("moderada") {
        return Some(2);
    }
    if t.contains("baixa") {
        return Some(3);
    }
    None
}
fn risk_level(raw: &str) -> Option<i32> {
    let t = fold(raw.trim());
    if t.is_empty() {
        return None;
    }
    if t.contains("arrojad") || t.contains("alto") || t.contains("agressiv") || t.contains("high") {
        return Some(3);
    }
    if t.contains("moderado")
        || t.contains("medi")
        || t.contains("equilibrad")
        || t.contains("balanced")
    {
        return Some(2);
    }
    if t.contains("conservador") || t.contains("baixo") || t.contains("low") {
        return Some(1);
    }
    match first_number(&t) {
        Some(1) | Some(2) => Some(1),
        Some(3) => Some(2),
        Some(4) | Some(5) => Some(3),
        _ => None,
    }
}

struct CompatCtx {
    goal_currency: String,
    risk_tolerance_level: Option<i32>,
    risk_tolerance: String,
    liquidity_need: String,
    flexibility: String,
    concentration_share_bps: Option<i64>,
}

fn compatibility(
    goal: &Value,
    inv: &Value,
    brl: Option<i64>,
    allocated: i64,
    today: NaiveDate,
    ctx: &CompatCtx,
) -> Value {
    let mut reasons: Vec<Value> = Vec::new();
    let deadline = parse_date(s(goal, "deadline"));
    let horizon: i64 = deadline
        .map(|d| months_between(today, d).max(0))
        .unwrap_or(999);
    let rigid = fold(&ctx.flexibility).contains("rigid");
    let currency = portfolio::normalize_currency_code(inv["currency"].as_str().unwrap_or("BRL"))
        .unwrap_or_else(|| "BRL".into());
    // Moeda/exposição cambial (Fase 3.1): meta na própria moeda; sem cotação
    // para BRL o valor não é conversível e a compatibilidade é bloqueante.
    if currency != ctx.goal_currency {
        if brl.is_none() {
            reasons.push(json!({"code":"currency_unknown_rate","severity":"blocking","message":format!("Investimento em {currency} sem cotação BRL atual para converter para a meta em {}.", ctx.goal_currency)}));
        } else {
            reasons.push(json!({"code":"currency_mismatch","severity":"warning","message":format!("Exposição cambial: investimento em {currency}, meta em {}; o valor convertido usa a cotação BRL da data.", ctx.goal_currency)}));
        }
    } else if ctx.goal_currency != "BRL" && brl.is_none() {
        reasons.push(json!({"code":"currency_unknown_rate","severity":"blocking","message":format!("Meta em {} sem cotação BRL atual (investimento também em {}).", ctx.goal_currency, currency)}));
    }
    if let Some(deadline) = deadline {
        let maturity_raw = s(inv, "maturity").trim();
        if maturity_raw.is_empty() {
            reasons.push(json!({"code":"maturity_unknown","severity":"warning","message":"Vencimento do investimento não informado."}));
        } else if let Some(maturity) = parse_date(maturity_raw) {
            if maturity > deadline {
                reasons.push(json!({"code":"maturity_after_deadline","severity":"blocking","message":"Vencimento do investimento é posterior ao prazo da meta."}));
            }
        } else {
            reasons.push(json!({"code":"maturity_invalid","severity":"warning","message":"Vencimento do investimento não está em formato de data (YYYY-MM-DD)."}));
        }
    }
    let mut liquidity_horizon_flagged = false;
    match liquidity_level(s(inv, "liquidity")) {
        None => reasons.push(json!({"code":"liquidity_unknown","severity":"warning","message":"Liquidez do investimento não informada ou não reconhecida."})),
        Some(3) => {
            if horizon <= 12 {
                liquidity_horizon_flagged = true;
                reasons.push(json!({"code":"liquidity_low_for_horizon","severity":"blocking","message":"Liquidez baixa é incompatível com o prazo curto da meta."}));
            } else if horizon <= 36 {
                liquidity_horizon_flagged = true;
                reasons.push(json!({"code":"liquidity_low_for_horizon","severity":if rigid {"blocking"} else {"warning"},"message":if rigid {"Liquidez baixa é incompatível com meta rígida neste prazo."} else {"Liquidez baixa exige atenção para o prazo da meta."}}));
            }
        }
        Some(2) => {
            if horizon <= 3 {
                liquidity_horizon_flagged = true;
                reasons.push(json!({"code":"liquidity_low_for_horizon","severity":"blocking","message":"Liquidez intermediária é incompatível com o prazo muito curto da meta."}));
            } else if horizon <= 12 {
                liquidity_horizon_flagged = true;
                reasons.push(json!({"code":"liquidity_low_for_horizon","severity":if rigid {"blocking"} else {"warning"},"message":if rigid {"Liquidez intermediária é incompatível com meta rígida neste prazo."} else {"Liquidez intermediária exige atenção para o prazo da meta."}}));
            }
        }
        _ => {}
    }
    // Liquidez necessária declarada, quando o prazo por si só não sinalizou.
    if !liquidity_horizon_flagged {
        if let Some(level) = liquidity_level(s(inv, "liquidity")) {
            let threshold = liquidity_need_threshold(&ctx.liquidity_need);
            if level > threshold {
                let severity = if level == 3 || rigid { "blocking" } else { "warning" };
                reasons.push(json!({"code":"liquidity_need_mismatch","severity":severity,"message":format!("Liquidez do investimento abaixo da necessidade declarada ({}).", ctx.liquidity_need)}));
            }
        }
    }
    match risk_level(s(inv, "risk")) {
        None => reasons.push(json!({"code":"risk_unknown","severity":"warning","message":"Risco do investimento não informado ou não reconhecido."})),
        Some(3) => {
            if horizon <= 12 {
                reasons.push(json!({"code":"risk_high_for_short_horizon","severity":"blocking","message":"Risco alto é incompatível com prazo de até 12 meses."}));
            } else if horizon <= 36 {
                reasons.push(json!({"code":"risk_high_for_horizon","severity":"warning","message":"Risco alto exige atenção para o prazo da meta."}));
            }
        }
        Some(2) => {
            if horizon <= 12 {
                reasons.push(json!({"code":"risk_medium_for_short_horizon","severity":"warning","message":"Risco moderado exige atenção para prazo curto."}));
            }
        }
        _ => {}
    }
    // Tolerância a risco declarada do objetivo.
    if let (Some(inv_level), Some(tol_level)) =
        (risk_level(s(inv, "risk")), ctx.risk_tolerance_level)
    {
        if inv_level > tol_level {
            let severity = if inv_level - tol_level >= 2 || rigid {
                "blocking"
            } else {
                "warning"
            };
            reasons.push(json!({"code":"risk_tolerance_exceeded","severity":severity,"message":format!("Risco do investimento acima da tolerância da meta ({}).", ctx.risk_tolerance)}));
        }
    }
    // Concentração: participação deste investimento nas alocações da meta.
    if allocated > 0 {
        if let Some(share) = ctx.concentration_share_bps {
            if share > 8000 {
                reasons.push(json!({"code":"concentration_high","severity":"blocking","message":format!("Concentração alta: {:.1}% dos investimentos alocados à meta neste investimento.", share as f64 / 100.0)}));
            } else if share > 5000 {
                reasons.push(json!({"code":"concentration_high","severity":"warning","message":format!("Concentração elevada: {:.1}% dos investimentos alocados à meta neste investimento.", share as f64 / 100.0)}));
            }
        }
    }
    // Tributação estruturada (Fase 4.4): regime efetivo — registro legado
    // sem os campos conta como `unknown` (nunca presumido isento), o que
    // gera o aviso abaixo; tributável com alíquota avisa do retorno líquido.
    match portfolio::effective_tax_regime(inv) {
        "unknown" => reasons.push(json!({"code":"taxation_unknown","severity":"warning","message":"Tributação do investimento desconhecida (taxRegime ausente ou unknown): o retorno líquido não pode ser estimado."})),
        "taxable" => {
            if let Some(bps) = portfolio::effective_tax_rate_bps(inv).filter(|n| *n > 0) {
                reasons.push(json!({"code":"taxation_reduces_return","severity":"warning","message":format!("Investimento tributável (alíquota de referência de {:.2}%): o retorno líquido tende a ser menor que o bruto.", bps as f64 / 100.0)}));
            }
        }
        _ => {}
    }
    let blocking = reasons.iter().any(|r| r["severity"] == "blocking");
    let level = if blocking {
        "incompatible"
    } else if reasons.is_empty() {
        "compatible"
    } else {
        "attention"
    };
    json!({
        "goalId": id(goal),
        "investmentId": id(inv),
        "level": level,
        "compatible": !blocking,
        "allocatedAmount": allocated,
        "allocatedAmountBrl": allocated,
        "investmentAmountBrl": brl,
        "currency": currency,
        "goalCurrency": ctx.goal_currency,
        "maturity": s(inv, "maturity"),
        "liquidity": s(inv, "liquidity"),
        "risk": s(inv, "risk"),
        "taxRegime": portfolio::effective_tax_regime(inv),
        "concentrationShareBps": if allocated > 0 { ctx.concentration_share_bps.map(Value::from).unwrap_or(Value::Null) } else { Value::Null },
        "reasons": reasons
    })
}

/// Avaliação consolidada do objetivo: motivos no nível da meta (correção/
/// inflação, rentabilidade necessária, câmbio/diversificação) combinados
/// com o pior nível por investimento. Explicada na UI e pela ferramenta
/// `evaluate_goal_compatibility`.
#[allow(clippy::too_many_arguments)]
fn goal_compatibility_assessment(
    goal: &Value,
    fields: &GoalDisplayFields,
    correction: &CorrectionInfo,
    correction_value: Value,
    required_return_bps: Option<i64>,
    has_deadline: bool,
    months: i64,
    partial_currency: bool,
    per_investment: &[Value],
) -> Value {
    let mut reasons: Vec<Value> = Vec::new();
    if partial_currency {
        reasons.push(json!({"code":"exchange_rate_missing","severity":"blocking","message":format!("Meta em {} sem cotação BRL atual: progresso e alocações estão parciais.", fields.currency)}));
    }
    if correction.source == "annual_premise" && correction.index == "ipca" {
        reasons.push(json!({"code":"correction_annual_premise","severity":"warning","message":format!("Correção IPCA pela premissa anual cadastrada ({:.2}% ao ano, base na data do cálculo); nenhuma série de índice foi usada.", correction.bps as f64 / 100.0)}));
    }
    let expected_return = goal_return_bps(goal);
    if correction.index != "none" && expected_return < correction.bps {
        reasons.push(json!({"code":"inflation_above_expected_return","severity":"warning","message":format!("Retorno anual esperado ({:.2}%) está abaixo da correção ({:.2}% ao ano): em termos reais, a meta exige mais poupança.", expected_return as f64 / 100.0, correction.bps as f64 / 100.0)}));
    }
    match required_return_bps {
        Some(req) if req > REQUIRED_RETURN_IMPLAUSIBLE_BPS => {
            reasons.push(json!({"code":"required_return_implausible","severity":"blocking","message":format!("Rentabilidade anual necessária de {:.2}% é implausível com o aporte planejado e o prazo; aumente o aporte, o prazo ou reduza a meta.", req as f64 / 100.0)}));
        }
        Some(req) if req > REQUIRED_RETURN_ATTENTION_BPS => {
            reasons.push(json!({"code":"required_return_high","severity":"warning","message":format!("Rentabilidade anual necessária elevada ({:.2}%): exige atenção ao aporte planejado e ao prazo.", req as f64 / 100.0)}));
        }
        _ => {}
    }
    if has_deadline && months > 0 && required_return_bps.is_none() {
        reasons.push(json!({"code":"required_return_unknown","severity":"warning","message":"Rentabilidade necessária não calculável com as premissas atuais (aporte/prazo/meta)."}));
    }
    let allocated: Vec<&Value> = per_investment
        .iter()
        .filter(|v| v["allocatedAmount"].as_i64().unwrap_or(0) > 0)
        .collect();
    if allocated
        .iter()
        .any(|v| v["currency"].as_str().unwrap_or("BRL") != fields.currency)
    {
        reasons.push(json!({"code":"fx_exposure","severity":"warning","message":format!("Exposição cambial nas alocações: há investimentos em moeda diferente da meta ({}).", fields.currency)}));
    }
    let inv_blocking = per_investment.iter().any(|v| v["level"] == "incompatible");
    let inv_attention = per_investment.iter().any(|v| v["level"] == "attention");
    let blocking = inv_blocking || reasons.iter().any(|r| r["severity"] == "blocking");
    let any_reason = inv_attention || !reasons.is_empty();
    let level = if blocking {
        "incompatible"
    } else if any_reason {
        "attention"
    } else {
        "compatible"
    };
    json!({
        "goalId": id(goal),
        "level": level,
        "compatible": !blocking,
        "currency": fields.currency,
        "riskTolerance": fields.risk_tolerance,
        "liquidityNeed": fields.liquidity_need,
        "flexibility": fields.flexibility,
        "correctionIndex": fields.correction_index,
        "customIndexBps": fields.custom_index_bps,
        "ownerKind": fields.owner_kind,
        "correction": correction_value,
        "expectedAnnualReturnBps": expected_return,
        "requiredReturnBps": required_return_bps,
        "partial": partial_currency,
        "allocatedInvestments": allocated.len(),
        "reasons": reasons,
    })
}

pub(super) fn enrich(state: &Value, result: &mut Value) -> Result<(), String> {
    let today = today_date();
    let today_text = today.to_string();
    let invmap = investment_brl(state)?;
    let eff = effective_allocations(state)?;
    result["goalAllocations"] = json!(eff.iter().map(with_alloc_aliases).collect::<Vec<_>>());

    let balances = portfolio::balances_at(state, &today_text)?;
    let mut progress = Map::new();
    let mut compat = Map::new();
    let mut investments: Vec<Value> = array(state, "investments").to_vec();
    investments.sort_by_key(|v| id(v).to_owned());

    let mut goal_compat_map = Map::new();
    for goal in array(state, "goals") {
        let gid = id(goal).to_owned();
        let allocs: Vec<Value> = eff
            .iter()
            .filter(|a| s(a, "goalId") == gid)
            .map(with_alloc_aliases)
            .collect();
        let stored_any = has_stored_allocations(state, &gid);
        let unassigned = legacy_unassigned(state, goal, stored_any);
        // Valor reservado derivado, sempre em centavos BRL (alocações).
        let current_brl = derived_current(state, goal, &eff);
        let fields = goal_display_fields(goal, today);
        let target = goal["target"].as_i64().unwrap_or(0).max(0);
        let deadline = parse_date(s(goal, "deadline"));
        let diff = deadline.map(|d| months_between(today, d));
        let months = diff.map(|d| d.max(0)).unwrap_or(0);
        // Correção da meta (Fase 3.1): série de índice quando existir e for
        // utilizável; senão premissa anual em bps (inflação cadastrada para
        // IPCA, `customIndexBps` para custom), explicitada na saída.
        let correction = correction_for_goal(state, &fields, goal, months);
        let correction_value = correction_json(&correction, today, months);
        let corrected_target = if target > 0 {
            adjusted_target(target, months, correction.bps)
        } else {
            0
        };
        // Conversão BRL -> moeda da meta pela cotação da data. Sem cotação:
        // progresso parcial explícito (valores na moeda original `null`).
        let rate_date = portfolio::exchange_rate_date(state, &fields.currency, &today_text);
        let current_original = portfolio::convert_brl_to_currency(
            state,
            &fields.currency,
            &today_text,
            current_brl,
        )?;
        let partial_currency = current_original.is_none();
        let planned = goal_planned(goal);
        let planned_brl = match planned {
            Some(n) => portfolio::convert_amount(state, &fields.currency, &today_text, n)?,
            None => None,
        };
        let target_brl = if target > 0 {
            portfolio::convert_amount(state, &fields.currency, &today_text, target)?
        } else {
            Some(0)
        };
        let corrected_target_brl = if corrected_target > 0 {
            portfolio::convert_amount(state, &fields.currency, &today_text, corrected_target)?
        } else {
            Some(0)
        };
        let basis_points: Option<i64> = match current_original {
            Some(cur) if corrected_target > 0 => Some(clamp_money(
                cur as i128 * 10_000 / corrected_target as i128,
            )),
            Some(_) => Some(0),
            None => None,
        };
        let remaining: Option<i64> = current_original
            .map(|cur| clamp_money((corrected_target as i128 - cur as i128).max(0)));
        let legacy_monthly: Option<i64> = match (diff, remaining) {
            (Some(d), Some(r)) => {
                let denom = d.max(1);
                Some(clamp_money((r as i128 + denom as i128 - 1) / denom as i128))
            }
            _ => None,
        };
        let annual_return = goal_return_bps(goal);
        let inflation = goal_inflation_bps(goal);
        let current_for_projection = current_original.unwrap_or(0);
        let (projection, required) = match (deadline, diff) {
            (Some(_), Some(d)) => {
                let m = d.max(0);
                let req = required_monthly(
                    current_for_projection,
                    target,
                    m,
                    annual_return,
                    correction.bps,
                );
                let used = planned.or(req).unwrap_or(0);
                let mut p = project_with_correction(
                    current_for_projection,
                    used,
                    m,
                    annual_return,
                    inflation,
                    correction.bps,
                    if target > 0 { Some(target) } else { None },
                    today,
                    false,
                    Some(correction_value.clone()),
                );
                if let Some(obj) = p.as_object_mut() {
                    obj.remove("series");
                }
                (p, req)
            }
            _ => (Value::Null, None),
        };
        let required_brl = match required {
            Some(n) => portfolio::convert_amount(state, &fields.currency, &today_text, n)?,
            None => None,
        };
        let required_return = if deadline.is_some() && months > 0 && corrected_target > 0 {
            required_annual_return_bps(
                current_for_projection,
                planned.unwrap_or(0),
                months,
                corrected_target,
            )
        } else {
            None
        };
        // Por investimento, com concentração entre os alocados desta meta.
        let mut allocated_by_inv: HashMap<String, i64> = HashMap::new();
        for a in &eff {
            if s(a, "goalId") == gid && s(a, "sourceKind") == "investment" {
                let entry = allocated_by_inv.entry(s(a, "sourceId").to_owned()).or_insert(0);
                *entry = (*entry as i128 + amount_of(a) as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
            }
        }
        let total_allocated_inv: i128 = allocated_by_inv
            .values()
            .map(|v| (*v).max(0) as i128)
            .sum();
        let mut per_goal = Vec::new();
        for inv in &investments {
            let allocated = allocated_by_inv.get(id(inv)).copied().unwrap_or(0);
            let brl = invmap.get(id(inv)).copied().flatten();
            let share = if allocated > 0 && total_allocated_inv > 0 {
                Some(clamp_money(
                    allocated.max(0) as i128 * 10_000 / total_allocated_inv,
                ))
            } else {
                None
            };
            let ctx = CompatCtx {
                goal_currency: fields.currency.clone(),
                risk_tolerance_level: risk_tolerance_level(&fields.risk_tolerance),
                risk_tolerance: fields.risk_tolerance.clone(),
                liquidity_need: fields.liquidity_need.clone(),
                flexibility: fields.flexibility.clone(),
                concentration_share_bps: share,
            };
            per_goal.push(compatibility(goal, inv, brl, allocated, today, &ctx));
        }
        let assessment = goal_compatibility_assessment(
            goal,
            &fields,
            &correction,
            correction_value.clone(),
            required_return,
            deadline.is_some(),
            months,
            partial_currency,
            &per_goal,
        );
        // Snapshot do objetivo: current na moeda da meta (legado preservado
        // à parte) e campos novos já resolvidos.
        if let Some(row) = result["goals"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|g| id(g) == gid)
        {
            row["current"] = current_original.map(Value::from).unwrap_or(Value::Null);
            row["currentBrl"] = json!(current_brl);
            row["legacyCurrent"] = goal["current"].clone();
            row["currency"] = json!(fields.currency.clone());
            row["riskTolerance"] = json!(fields.risk_tolerance.clone());
            row["liquidityNeed"] = json!(fields.liquidity_need.clone());
            row["flexibility"] = json!(fields.flexibility.clone());
            row["correctionIndex"] = json!(fields.correction_index.clone());
            row["customIndexBps"] = fields.custom_index_bps.map(Value::from).unwrap_or(Value::Null);
            row["ownerKind"] = json!(fields.owner_kind.clone());
            row["targetCorrected"] = json!(corrected_target);
            row["correctedTarget"] = json!(corrected_target);
            row["correction"] = correction_value.clone();
            row["exchangeRateDate"] = rate_date.clone().map(Value::from).unwrap_or(Value::Null);
            row["partial"] = json!(partial_currency);
            row["plannedMonthlyContribution"] = json!(planned);
            row["annualReturnBps"] = json!(annual_return);
            row["expectedAnnualReturnBps"] = json!(annual_return);
            row["annualInflationBps"] = json!(inflation);
            row["expectedAnnualInflationBps"] = json!(inflation);
            row["unallocatedCurrent"] = json!(unassigned);
            row["unassignedLegacyCurrent"] = json!(unassigned);
            row["allocations"] = json!(allocs.iter().map(with_alloc_aliases).collect::<Vec<_>>());
            if let Some(obj) = row.as_object_mut() {
                obj.remove("plannedContribution");
                obj.remove("monthlyContribution");
                obj.remove("inflationAnnualBps");
                obj.remove("annualReturnRateBps");
            }
        }
        goal_compat_map.insert(gid.clone(), assessment.clone());
        progress.insert(
            gid.clone(),
            json!({
                "basisPoints": basis_points,
                "remaining": remaining,
                "monthlyContribution": legacy_monthly,
                "current": current_original,
                "currentBrl": current_brl,
                "target": target,
                "targetBrl": target_brl,
                "correctedTarget": corrected_target,
                "correctedTargetBrl": corrected_target_brl,
                "currency": fields.currency.clone(),
                "partial": partial_currency,
                "exchangeRateDate": rate_date,
                "riskTolerance": fields.risk_tolerance.clone(),
                "liquidityNeed": fields.liquidity_need.clone(),
                "flexibility": fields.flexibility.clone(),
                "correctionIndex": fields.correction_index.clone(),
                "customIndexBps": fields.custom_index_bps,
                "ownerKind": fields.owner_kind.clone(),
                "correction": correction_value,
                "requiredReturnBps": required_return,
                "compatibility": assessment,
                "plannedMonthlyContribution": planned,
                "plannedMonthlyBrl": planned_brl,
                "requiredMonthlyContribution": required,
                "requiredMonthlyBrl": required_brl,
                "unassignedLegacyCurrent": unassigned,
                "unallocatedCurrent": unassigned,
                "allocations": allocs,
                "projection": projection
            }),
        );
        compat.insert(gid, json!(per_goal));
    }
    result["goalProgress"] = Value::Object(progress);
    result["goalInvestmentCompatibility"] = Value::Object(compat);
    result["goalCompatibility"] = Value::Object(goal_compat_map);

    let mut by_source: BTreeMap<(String, String), i128> = BTreeMap::new();
    for a in &eff {
        *by_source
            .entry((s(a, "sourceKind").to_owned(), s(a, "sourceId").to_owned()))
            .or_default() += amount_of(a) as i128;
    }
    let mut capacity_rows = Vec::new();
    let mut alerts = Vec::new();
    for ((kind, source_id), allocated) in by_source {
        let (capacity, known) = if kind == "account" {
            let account_row = array(state, "accounts")
                .iter()
                .find(|a| id(a) == source_id);
            match account_row {
                Some(acc) => {
                    let balance = balances.get(&source_id).copied().unwrap_or(0);
                    let ccy = acc["currency"].as_str().unwrap_or("BRL");
                    match portfolio::convert_amount(state, ccy, &today_text, balance)? {
                        Some(cap) => (cap.max(0), true),
                        None => (0, false),
                    }
                }
                None => (0, false),
            }
        } else {
            match invmap.get(&source_id) {
                Some(Some(v)) => ((*v).max(0), true),
                _ => (0, false),
            }
        };
        let deficit = (allocated - capacity as i128).max(0);
        let row = json!({
            "sourceKind": kind,
            "sourceId": source_id,
            "capacity": capacity,
            "capacityBrl": capacity,
            "capacityKnown": known,
            "allocated": clamp_money(allocated),
            "deficit": clamp_money(deficit),
            "exceedsCapacity": deficit > 0
        });
        if deficit > 0 {
            alerts.push(row.clone());
        }
        capacity_rows.push(row);
    }
    result["goalAllocationCapacity"] = json!(capacity_rows);
    result["goalAllocationAlerts"] = json!(alerts);

    // Orçamento: apenas receitas/despesas realizadas. Transferências,
    // aportes/resgates (investimento) e pagamentos de fatura (invoiceKey)
    // estão fora por construção (kind/invoiceKey). Valores em centavos BRL;
    // sem câmbio para uma conta, a linha é parcial.
    let mut realized_map: BTreeMap<(String, String, String), (i128, bool)> = BTreeMap::new();
    for tx in array(state, "transactions") {
        let kind = s(tx, "kind");
        if !matches!(kind, "income" | "expense" | "refund") {
            continue;
        }
        if matches!(s(tx, "status"), "planned" | "cancelled") {
            continue;
        }
        if !s(tx, "invoiceKey").is_empty() {
            continue;
        }
        let Some(date) = parse_date(s(tx, "date")) else {
            continue;
        };
        if date > today {
            continue;
        }
        let month = date.format("%Y-%m").to_string();
        let entry = realized_map
            .entry((
                month,
                s(tx, "categoryId").to_owned(),
                if kind == "refund" {
                    "expense".to_owned()
                } else {
                    kind.to_owned()
                },
            ))
            .or_insert((0, false));
        match portfolio::brl(state, s(tx, "accountId"), s(tx, "date"), amount_of(tx))? {
            Some(v) => {
                entry.0 = entry.0.saturating_add(if kind == "refund" {
                    -(v as i128)
                } else {
                    v as i128
                })
            }
            None => entry.1 = true,
        }
    }
    let budget_kind = |b: &Value| -> String {
        if matches!(s(b, "kind"), "income" | "expense") {
            return s(b, "kind").to_owned();
        }
        let category = s(b, "categoryId");
        let cat_kind = array(state, "categories")
            .iter()
            .find(|c| id(c) == category)
            .map(|c| s(c, "kind").to_owned())
            .unwrap_or_default();
        if cat_kind == "income" {
            "income".into()
        } else {
            "expense".into()
        }
    };
    let make_row = |budget_id: Option<&str>,
                    month: &str,
                    category: &str,
                    kind: &str,
                    planned: i64,
                    realized: i128,
                    partial: bool|
     -> Value {
        let basis_points = if planned > 0 {
            json!(clamp_money(realized * 10_000 / planned as i128))
        } else {
            Value::Null
        };
        json!({
            "budgetId": budget_id,
            "month": month,
            "categoryId": category,
            "kind": kind,
            "planned": planned,
            "actual": clamp_money(realized),
            "amount": planned,
            "realized": clamp_money(realized),
            "remaining": clamp_money(planned as i128 - realized),
            "basisPoints": basis_points,
            "overBudget": realized > planned as i128,
            "partial": partial
        })
    };
    let mut budget_rows: Vec<Value> = Vec::new();
    let mut budgeted_keys: BTreeSet<(String, String, String)> = BTreeSet::new();
    let (mut planned_income, mut planned_expense) = (0i128, 0i128);
    for b in array(state, "budgets") {
        let month = s(b, "month").to_owned();
        let category = s(b, "categoryId").to_owned();
        let kind = budget_kind(b);
        let amount = b["amount"].as_i64().unwrap_or(0).max(0);
        if kind == "income" {
            planned_income = planned_income.saturating_add(amount as i128);
        } else {
            planned_expense = planned_expense.saturating_add(amount as i128);
        }
        budgeted_keys.insert((month.clone(), category.clone(), kind.clone()));
        let (realized, partial) = realized_map
            .get(&(month.clone(), category.clone(), kind.clone()))
            .copied()
            .unwrap_or((0, false));
        budget_rows.push(make_row(
            Some(id(b)),
            &month,
            &category,
            &kind,
            amount,
            realized,
            partial,
        ));
    }
    let (mut actual_income, mut actual_expense) = (0i128, 0i128);
    for ((month, category, kind), (realized, partial)) in &realized_map {
        if kind == "income" {
            actual_income = actual_income.saturating_add(*realized);
        } else {
            actual_expense = actual_expense.saturating_add(*realized);
        }
        if !budgeted_keys.contains(&(month.clone(), category.clone(), kind.clone())) {
            budget_rows.push(make_row(
                None, month, category, kind, 0, *realized, *partial,
            ));
        }
    }
    budget_rows.sort_by(|a, b| {
        (
            s(a, "month"),
            s(a, "categoryId"),
            s(a, "kind"),
            a["budgetId"].as_str().unwrap_or(""),
        )
            .cmp(&(
                s(b, "month"),
                s(b, "categoryId"),
                s(b, "kind"),
                b["budgetId"].as_str().unwrap_or(""),
            ))
    });
    let any_partial = budget_rows.iter().any(|r| r["partial"] == true);
    for row in result["budgets"].as_array_mut().unwrap().iter_mut() {
        if let Some(found) = budget_rows
            .iter()
            .find(|r| r["budgetId"].as_str() == Some(id(row)))
        {
            row["realized"] = found["realized"].clone();
            row["actual"] = found["actual"].clone();
            row["planned"] = found["planned"].clone();
            row["kind"] = found["kind"].clone();
            row["remaining"] = found["remaining"].clone();
            row["basisPoints"] = found["basisPoints"].clone();
            row["overBudget"] = found["overBudget"].clone();
            row["partial"] = found["partial"].clone();
            row["currency"] = json!("BRL");
        }
    }
    // Totais por mês para filtros da UI; totais globais ficam para a visão
    // de todos os meses. Derivados das linhas (planejado e realizado BRL).
    let mut by_month: BTreeMap<String, (i128, i128, i128, i128, bool)> = BTreeMap::new();
    for row in &budget_rows {
        let entry = by_month
            .entry(s(row, "month").to_owned())
            .or_insert((0, 0, 0, 0, false));
        let planned = row["planned"].as_i64().unwrap_or(0) as i128;
        let actual = row["actual"].as_i64().unwrap_or(0) as i128;
        if row["kind"] == "income" {
            entry.0 = entry.0.saturating_add(planned);
            entry.2 = entry.2.saturating_add(actual);
        } else {
            entry.1 = entry.1.saturating_add(planned);
            entry.3 = entry.3.saturating_add(actual);
        }
        entry.4 = entry.4 || row["partial"] == true;
    }
    let mut totals_by_month = Map::new();
    for (month, (p_inc, p_exp, a_inc, a_exp, partial)) in by_month {
        totals_by_month.insert(
            month,
            json!({
                "plannedIncome": clamp_money(p_inc),
                "plannedExpense": clamp_money(p_exp),
                "actualIncome": clamp_money(a_inc),
                "actualExpense": clamp_money(a_exp),
                "partial": partial
            }),
        );
    }
    result["budgetReport"] = json!({
        "partial": any_partial,
        "rows": budget_rows,
        "totalsByMonth": Value::Object(totals_by_month),
        "plannedIncome": clamp_money(planned_income),
        "plannedExpense": clamp_money(planned_expense),
        "actualIncome": clamp_money(actual_income),
        "actualExpense": clamp_money(actual_expense)
    });
    Ok(())
}

fn param_i64(action: &Value, params: &Value, key: &str) -> Result<Option<i64>, String> {
    for src in [params, action] {
        if !src[key].is_null() {
            return match src[key].as_i64() {
                Some(n) => Ok(Some(n)),
                None => Err(format!("Parâmetro de simulação inválido: {key}")),
            };
        }
    }
    Ok(None)
}
fn param_bps(action: &Value, params: &Value, keys: &[&str]) -> Result<Option<i64>, String> {
    for k in keys {
        for src in [params, action] {
            if !src[*k].is_null() {
                match src[*k].as_i64() {
                    Some(n) => {
                        validate_bps(k, Some(n), true)?;
                        return Ok(Some(n));
                    }
                    None => return Err(format!("Parâmetro de simulação inválido: {k}")),
                }
            }
        }
    }
    Ok(None)
}

pub(super) fn simulate(state: &Value, action: &Value) -> Result<Value, String> {
    let params = if action["parameters"].is_object() {
        action["parameters"].clone()
    } else {
        json!({})
    };
    let goal_id_text = if !s(&params, "goalId").is_empty() {
        s(&params, "goalId").to_owned()
    } else {
        s(action, "goalId").to_owned()
    };
    let goal = if goal_id_text.is_empty() {
        None
    } else {
        Some(
            array(state, "goals")
                .iter()
                .find(|g| id(g) == goal_id_text)
                .cloned()
                .ok_or("Objetivo não encontrado para simulação")?,
        )
    };
    let today = today_date();
    let param_initial = param_i64(action, &params, "initialAmount")?;
    if let Some(n) = param_initial {
        if !(0..=MAX_MONEY).contains(&n) {
            return Err("Parâmetro de simulação inválido: initialAmount".into());
        }
    }
    let param_monthly = param_i64(action, &params, "monthlyContribution")?;
    if let Some(n) = param_monthly {
        if !(0..=MAX_MONEY).contains(&n) {
            return Err("Parâmetro de simulação inválido: monthlyContribution".into());
        }
    }
    let param_months = param_i64(action, &params, "months")?;
    if let Some(n) = param_months {
        if !(0..=1200).contains(&n) {
            return Err("Parâmetro de simulação inválido: months (0 a 1200)".into());
        }
    }
    let param_return = param_bps(
        action,
        &params,
        &[
            "annualReturnBps",
            "expectedAnnualReturnBps",
            "annualReturnRateBps",
        ],
    )?;
    let param_inflation = param_bps(
        action,
        &params,
        &[
            "annualInflationBps",
            "expectedAnnualInflationBps",
            "inflationAnnualBps",
        ],
    )?;
    let param_target = param_i64(action, &params, "targetAmount")?
        .or_else(|| param_i64(action, &params, "target").ok().flatten());
    if let Some(n) = param_target {
        if n <= 0 || n > MAX_MONEY {
            return Err("Parâmetro de simulação inválido: targetAmount".into());
        }
    }

    // Resolve com conversão para a moeda do objetivo (Fase 3.1): valores
    // do objetivo (atual convertido, meta, planejado) ficam na moeda
    // original; sem cotação, o atual entra como 0 e `partial` é sinalizado.
    let resolve = |g: Option<&Value>| -> Result<(i64, i64, i64, i64, i64, Option<i64>, i64, Value, String, bool), String> {
        let today_text = today.to_string();
        let (g_current, g_target, g_planned, g_ret, g_infl, g_months, g_currency, g_partial, g_fields) = match g {
            Some(goal) => {
                let fields = goal_display_fields(goal, today);
                let current_brl = goal_current(state, goal)?;
                let current_original = portfolio::convert_brl_to_currency(
                    state,
                    &fields.currency,
                    &today_text,
                    current_brl,
                )?;
                let partial = current_original.is_none();
                (
                    current_original.unwrap_or(0),
                    Some(goal["target"].as_i64().unwrap_or(0)).filter(|n| *n > 0),
                    goal_planned(goal),
                    goal_return_bps(goal),
                    goal_inflation_bps(goal),
                    parse_date(s(goal, "deadline")).map(|d| months_between(today, d).max(0)),
                    fields.currency.clone(),
                    partial,
                    Some(fields),
                )
            }
            None => (0, None, None, 0, 0, None, "BRL".into(), false, None),
        };
        let months = param_months.or(g_months).unwrap_or(12);
        let annual_return = param_return.unwrap_or(g_ret);
        let inflation = param_inflation.unwrap_or(g_infl);
        // Correção da meta do objetivo vinculado, salvo inflação explícita
        // por parâmetro (que mantém o comportamento genérico anterior).
        let (correction_bps, correction_value) = match (&g_fields, param_inflation) {
            (Some(fields), None) => {
                let info = correction_for_goal(state, fields, g.unwrap(), months);
                let bps = info.bps;
                (bps, correction_json(&info, today, months))
            }
            _ => (
                inflation,
                json!({
                    "index": if inflation != 0 { "annual_premise" } else { "none" },
                    "annualBps": inflation,
                    "source": if inflation != 0 { "annual_premise" } else { "none" },
                    "baseDate": today.to_string(),
                    "months": months,
                }),
            ),
        };
        let target = param_target.or(g_target);
        let monthly = match param_monthly.or(g_planned) {
            Some(n) => n,
            None => target
                .and_then(|t| required_monthly(g_current, t, months, annual_return, correction_bps))
                .unwrap_or(0),
        };
        let initial = param_initial.unwrap_or(g_current);
        let monthly = if param_monthly.is_none() && g_planned.is_none() {
            target
                .and_then(|t| required_monthly(initial, t, months, annual_return, correction_bps))
                .unwrap_or(0)
        } else {
            monthly
        };
        Ok((initial, monthly, months, annual_return, inflation, target, correction_bps, correction_value, g_currency, g_partial))
    };

    let (initial, monthly, months, annual_return, inflation, target, correction_bps, correction_value, scenario_currency, scenario_partial) = resolve(goal.as_ref())?;
    let mut scenario = project_with_correction(
        initial,
        monthly,
        months,
        annual_return,
        inflation,
        correction_bps,
        target,
        today,
        true,
        Some(correction_value.clone()),
    );
    let mut goals_out = Vec::new();
    for g in array(state, "goals") {
        let (gi, gm, gmo, gr, ginf, gt, gcorr, gcorr_value, gcurrency, _gpartial) = resolve(Some(g))?;
        let mut p = project_with_correction(gi, gm, gmo, gr, ginf, gcorr, gt, today, true, Some(gcorr_value));
        if let Some(obj) = p.as_object_mut() {
            obj.insert("goalId".into(), json!(id(g)));
            obj.insert("currency".into(), json!(gcurrency));
        }
        goals_out.push(p);
    }
    if let Some(obj) = scenario.as_object_mut() {
        obj.insert(
            "parameters".into(),
            json!({
                "initialAmount": initial,
                "monthlyContribution": monthly,
                "months": months,
                "annualReturnBps": annual_return,
                "expectedAnnualReturnBps": annual_return,
                "annualInflationBps": inflation,
                "expectedAnnualInflationBps": inflation,
                "correctionAnnualBps": correction_bps,
                "correction": correction_value,
                "currency": scenario_currency,
                "partial": scenario_partial,
                "goalId": if goal_id_text.is_empty() { Value::Null } else { json!(goal_id_text) },
                "targetAmount": target
            }),
        );
        obj.insert(
            "goalId".into(),
            if goal_id_text.is_empty() {
                Value::Null
            } else {
                json!(goal_id_text)
            },
        );
        obj.insert("goals".into(), json!(goals_out));
    }
    let mut snap = snapshot_at(state, None)?;
    snap["scenario"] = scenario.clone();
    snap["simulation"] = scenario;
    Ok(snap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn put(s: &mut Value, c: &str, item: Value) -> Value {
        execute(s, json!({"type":"put","collection":c,"item":item})).unwrap()
    }
    fn past_date(months_ago: i64) -> String {
        let d = today_date()
            .with_day(1)
            .unwrap()
            .checked_sub_months(Months::new(months_ago as u32))
            .unwrap();
        d.format("%Y-%m-%d").to_string()
    }
    fn future_date(months_ahead: i64) -> String {
        let d = today_date()
            .with_day(1)
            .unwrap()
            .checked_add_months(Months::new(months_ahead as u32))
            .unwrap();
        d.format("%Y-%m-%d").to_string()
    }
    fn month_of(date: &str) -> String {
        date[..7].to_owned()
    }

    #[test]
    fn legacy_goal_and_investment_migrate_without_double_counting() {
        let mut s = json!({});
        put(
            &mut s,
            "accounts",
            json!({"id":"a","initialBalance":100000}),
        );
        put(
            &mut s,
            "goals",
            json!({"id":"g","target":50000,"current":10000,"accountId":"a"}),
        );
        put(
            &mut s,
            "investments",
            json!({"id":"i","amount":5000,"date":"2023-01-01","goalId":"g"}),
        );
        let before = s.clone();
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(s, before, "snapshot não persiste migração");
        assert_eq!(snap["goalProgress"]["g"]["current"], 15000);
        assert_eq!(snap["goalProgress"]["g"]["remaining"], 35000);
        assert_eq!(snap["goalProgress"]["g"]["basisPoints"], 3000);
        let ids: BTreeSet<String> = snap["goalAllocations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| id(a).to_owned())
            .collect();
        assert!(ids.contains("legacy:g:account"));
        assert!(ids.contains("legacy:g:investment:i"));
        assert_eq!(snap["goals"][0]["legacyCurrent"], 10000);

        // Primeira alocação explícita materializa o legado uma única vez.
        put(
            &mut s,
            "goalAllocations",
            json!({"id":"x1","goalId":"g","sourceKind":"account","sourceId":"a","amount":20000}),
        );
        assert_eq!(
            s["goals"][0]["current"], 10000,
            "legado preservado no registro"
        );
        assert_eq!(s["goals"][0]["allocationsMigrated"], true);
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["goalProgress"]["g"]["current"], 35000);
        assert_eq!(snap["goalAllocations"].as_array().unwrap().len(), 3);

        // Excluir alocação materializada não ressuscita o legado.
        execute(
            &mut s,
            json!({"type":"delete","collection":"goalAllocations","id":"legacy:g:account"}),
        )
        .unwrap();
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["goalProgress"]["g"]["current"], 25000);
    }

    #[test]
    fn legacy_current_without_account_is_preserved_as_unassigned() {
        let mut s = json!({});
        put(
            &mut s,
            "accounts",
            json!({"id":"a","initialBalance":100000}),
        );
        put(
            &mut s,
            "goals",
            json!({"id":"g","target":50000,"current":7000}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["goalProgress"]["g"]["current"], 7000);
        assert_eq!(snap["goalProgress"]["g"]["unassignedLegacyCurrent"], 7000);
        put(
            &mut s,
            "goalAllocations",
            json!({"goalId":"g","sourceKind":"account","sourceId":"a","amount":3000}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["goalProgress"]["g"]["current"], 10000);
        assert_eq!(snap["goalProgress"]["g"]["unassignedLegacyCurrent"], 7000);
    }

    #[test]
    fn partial_allocations_capacity_and_deficit_after_expense() {
        let mut s = json!({});
        put(&mut s, "accounts", json!({"id":"a","initialBalance":10000}));
        put(&mut s, "goals", json!({"id":"g1","target":100000}));
        put(&mut s, "goals", json!({"id":"g2","target":100000}));
        put(
            &mut s,
            "goalAllocations",
            json!({"id":"a1","goalId":"g1","sourceKind":"account","sourceId":"a","amount":6000}),
        );
        let before = s.clone();
        assert!(execute(&mut s, json!({"type":"put","collection":"goalAllocations","item":{"id":"a2","goalId":"g2","sourceKind":"account","sourceId":"a","amount":5000}})).is_err());
        assert_eq!(s, before);
        put(
            &mut s,
            "goalAllocations",
            json!({"id":"a2","goalId":"g2","sourceKind":"account","sourceId":"a","amount":4000}),
        );

        // Lançamento posterior reduz o saldo: snapshot segue válido e sinaliza déficit.
        put(
            &mut s,
            "transactions",
            json!({"kind":"expense","accountId":"a","amount":3000,"date":past_date(1)}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["goalAllocationAlerts"][0]["sourceId"], "a");
        assert_eq!(snap["goalAllocationAlerts"][0]["deficit"], 3000);
        assert_eq!(snap["goalAllocationCapacity"][0]["capacity"], 7000);
        // Nova alocação excessiva é bloqueada; redução da alocação é permitida.
        assert!(execute(&mut s, json!({"type":"put","collection":"goalAllocations","item":{"id":"a3","goalId":"g1","sourceKind":"account","sourceId":"a","amount":100}})).is_err());
        put(
            &mut s,
            "goalAllocations",
            json!({"id":"a1","goalId":"g1","sourceKind":"account","sourceId":"a","amount":5000}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["goalAllocationAlerts"][0]["deficit"], 2000);
    }

    #[test]
    fn allocation_references_and_investment_capacity() {
        let mut s = json!({});
        put(
            &mut s,
            "accounts",
            json!({"id":"a","initialBalance":1000000}),
        );
        put(&mut s, "goals", json!({"id":"g","target":1000000}));
        put(
            &mut s,
            "investments",
            json!({"id":"usd","amount":10000,"currency":"USD","date":"2023-01-01"}),
        );
        assert!(execute(&mut s, json!({"type":"put","collection":"goalAllocations","item":{"goalId":"missing","sourceKind":"account","sourceId":"a","amount":100}})).is_err());
        assert!(execute(&mut s, json!({"type":"put","collection":"goalAllocations","item":{"goalId":"g","sourceKind":"account","sourceId":"missing","amount":100}})).is_err());
        assert!(execute(&mut s, json!({"type":"put","collection":"goalAllocations","item":{"goalId":"g","sourceKind":"vault","sourceId":"a","amount":100}})).is_err());
        assert!(execute(&mut s, json!({"type":"put","collection":"goalAllocations","item":{"goalId":"g","sourceKind":"account","sourceId":"a","amount":0}})).is_err());
        // Sem câmbio, não aloca investimento estrangeiro.
        assert!(execute(&mut s, json!({"type":"put","collection":"goalAllocations","item":{"goalId":"g","sourceKind":"investment","sourceId":"usd","amount":100}})).is_err());
        put(
            &mut s,
            "rates",
            json!({"currency":"USD","date":"2023-01-01","rate":"5"}),
        );
        assert!(execute(&mut s, json!({"type":"put","collection":"goalAllocations","item":{"goalId":"g","sourceKind":"investment","sourceId":"usd","amount":50001}})).is_err());
        put(
            &mut s,
            "goalAllocations",
            json!({"goalId":"g","sourceKind":"investment","sourceId":"usd","amount":50000}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["goalProgress"]["g"]["current"], 50000);
    }

    #[test]
    fn goal_validation_and_planned_alias() {
        let mut s = json!({});
        // Fase 3.1/3.5: objetivos em USD (e qualquer ISO 4217) são aceitos;
        // códigos inválidos são rejeitados com erro claro.
        assert!(execute(
            &mut s,
            json!({"type":"put","collection":"goals","item":{"target":1000,"currency":"US"}})
        )
        .is_err());
        assert!(execute(
            &mut s,
            json!({"type":"put","collection":"goals","item":{"target":1000,"currency":"US1"}})
        )
        .is_err());
        assert!(execute(&mut s, json!({"type":"put","collection":"goals","item":{"target":1000,"plannedMonthlyContribution":-1}})).is_err());
        assert!(execute(&mut s, json!({"type":"put","collection":"goals","item":{"target":1000,"annualReturnBps":100001}})).is_err());
        assert!(execute(&mut s, json!({"type":"put","collection":"goals","item":{"target":1000,"annualInflationBps":-10000}})).is_err());
        put(
            &mut s,
            "goals",
            json!({"id":"g","target":100000,"plannedContribution":1234,"inflationAnnualBps":450}),
        );
        assert_eq!(s["goals"][0]["plannedMonthlyContribution"], 1234);
        assert_eq!(s["goals"][0]["annualInflationBps"], 450);
        assert!(s["goals"][0]["plannedContribution"].is_null());
    }

    #[test]
    fn compound_projection_end_of_month_and_inflation() {
        let mut s = json!({});
        let snap = execute(&mut s, json!({"type":"simulate","parameters":{"initialAmount":100000,"monthlyContribution":10000,"months":12,"annualReturnBps":0,"annualInflationBps":0}})).unwrap();
        let sim = &snap["simulation"];
        assert_eq!(sim["finalBalance"], 220000);
        assert_eq!(sim["totalInterest"], 0);
        assert_eq!(sim["series"].as_array().unwrap().len(), 12);
        assert_eq!(sim["series"][0]["balance"], 110000);

        // 12% a.a.: juros mensais arredondados em centavos, aporte só no fim do mês.
        let snap = execute(&mut s, json!({"type":"simulate","parameters":{"initialAmount":1000000,"monthlyContribution":0,"months":12,"annualReturnBps":1200,"annualInflationBps":0}})).unwrap();
        assert_eq!(snap["simulation"]["finalBalance"], 1120001);
        assert_eq!(snap["simulation"]["series"][0]["interest"], 9489);

        let snap = execute(&mut s, json!({"type":"simulate","parameters":{"initialAmount":100000,"monthlyContribution":0,"months":12,"annualReturnBps":0,"annualInflationBps":1000,"targetAmount":100000}})).unwrap();
        let sim = &snap["simulation"];
        assert_eq!(sim["targetAdjusted"], 110000);
        assert_eq!(sim["shortfall"], 10000);
        assert_eq!(sim["reachesTarget"], false);
        assert_eq!(sim["requiredMonthlyContribution"], 834);
    }

    #[test]
    fn simulate_is_read_only_and_parameters_win() {
        let mut s = json!({});
        put(&mut s, "accounts", json!({"id":"a","initialBalance":5000}));
        put(
            &mut s,
            "goals",
            json!({"id":"g","target":120000,"current":0,"deadline":future_date(12),"plannedMonthlyContribution":9000}),
        );
        let before = s.clone();
        let snap = execute(&mut s, json!({"type":"simulate","monthlyContribution":1,"parameters":{"goalId":"g","monthlyContribution":10000,"months":12,"annualReturnBps":0,"annualInflationBps":0}})).unwrap();
        assert_eq!(s, before);
        assert_eq!(snap["scenario"], snap["simulation"]);
        assert_eq!(
            snap["simulation"]["parameters"]["monthlyContribution"],
            10000
        );
        assert_eq!(snap["simulation"]["goalId"], "g");
        assert_eq!(snap["simulation"]["goals"][0]["goalId"], "g");
        assert!(execute(
            &mut s,
            json!({"type":"simulate","parameters":{"months":1201}})
        )
        .is_err());
        assert!(execute(
            &mut s,
            json!({"type":"simulate","parameters":{"monthlyContribution":-5}})
        )
        .is_err());
        assert!(execute(
            &mut s,
            json!({"type":"simulate","parameters":{"goalId":"missing"}})
        )
        .is_err());
        assert_eq!(s, before);
    }

    #[test]
    fn budget_realized_excludes_transfers_planned_and_card_payments() {
        let mut s = json!({});
        put(
            &mut s,
            "accounts",
            json!({"id":"a","initialBalance":1000000}),
        );
        put(&mut s, "accounts", json!({"id":"card","initialBalance":0}));
        put(
            &mut s,
            "categories",
            json!({"id":"food","kind":"expense","name":"Alimentação"}),
        );
        let month = month_of(&past_date(1));
        let day = format!("{month}-10");
        put(
            &mut s,
            "budgets",
            json!({"id":"b1","month":month,"categoryId":"food","amount":5000}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"expense","accountId":"a","categoryId":"food","amount":3000,"date":day,"status":"realized"}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"expense","accountId":"a","categoryId":"food","amount":999,"date":day,"status":"planned"}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"expense","accountId":"a","categoryId":"food","amount":888,"date":day,"status":"cancelled"}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"transfer","accountId":"a","destinationAccountId":"card","categoryId":"food","amount":777,"date":day}),
        );
        put(
            &mut s,
            "investments",
            json!({"id":"i","amount":0,"date":"2023-01-01"}),
        );
        execute(&mut s, json!({"type":"investment_transfer","investmentId":"i","accountId":"a","kind":"contribution","amount":666,"date":day})).unwrap();
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        let row = &snap["budgetReport"]["rows"][0];
        assert_eq!(row["realized"], 3000);
        assert_eq!(row["remaining"], 2000);
        assert_eq!(row["basisPoints"], 6000);
        assert_eq!(row["overBudget"], false);
        assert_eq!(snap["budgets"][0]["realized"], 3000);

        assert!(execute(&mut s, json!({"type":"put","collection":"budgets","item":{"month":month,"categoryId":"food","amount":1}})).is_err());
        assert!(execute(&mut s, json!({"type":"put","collection":"budgets","item":{"month":"2023-13","categoryId":"food","amount":1}})).is_err());
        assert!(execute(&mut s, json!({"type":"put","collection":"budgets","item":{"month":month,"categoryId":"missing","amount":1}})).is_err());
        put(
            &mut s,
            "budgets",
            json!({"id":"b1","month":month,"categoryId":"food","amount":2000}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["budgetReport"]["rows"][0]["overBudget"], true);
        assert_eq!(snap["budgetReport"]["rows"][0]["remaining"], -1000);
    }

    #[test]
    fn budget_foreign_expense_is_partial_without_rate() {
        let mut s = json!({});
        put(
            &mut s,
            "accounts",
            json!({"id":"usd","initialBalance":100000,"currency":"USD"}),
        );
        put(&mut s, "categories", json!({"id":"food","kind":"expense"}));
        let month = month_of(&past_date(1));
        put(
            &mut s,
            "budgets",
            json!({"id":"b1","month":month,"categoryId":"food","amount":50000}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"expense","accountId":"usd","categoryId":"food","amount":10000,"date":format!("{month}-10")}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["budgetReport"]["partial"], true);
        assert_eq!(snap["budgetReport"]["rows"][0]["partial"], true);
        assert_eq!(snap["budgetReport"]["rows"][0]["realized"], 0);
        put(
            &mut s,
            "rates",
            json!({"currency":"USD","date":past_date(2),"rate":"5"}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["budgetReport"]["rows"][0]["realized"], 50000);
        assert_eq!(snap["budgetReport"]["rows"][0]["partial"], false);
    }

    #[test]
    fn compatibility_is_deterministic_by_horizon() {
        let mut s = json!({});
        put(
            &mut s,
            "goals",
            json!({"id":"g","target":100000,"deadline":future_date(6)}),
        );
        put(
            &mut s,
            "investments",
            json!({"id":"safe","amount":1000,"date":"2023-01-01","risk":"baixo","liquidity":"diária","maturity":past_date(1),"taxRegime":"exempt"}),
        );
        put(
            &mut s,
            "investments",
            json!({"id":"risky","amount":1000,"date":"2023-01-01","risk":"alto","liquidity":"diária","maturity":past_date(1)}),
        );
        put(
            &mut s,
            "investments",
            json!({"id":"locked","amount":10000,"currency":"USD","date":"2023-01-01","risk":"conservador","liquidity":"vencimento","maturity":future_date(24),"taxRegime":"exempt"}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        let list = snap["goalInvestmentCompatibility"]["g"].as_array().unwrap();
        let get = |iid: &str| list.iter().find(|v| v["investmentId"] == iid).unwrap();
        assert_eq!(get("safe")["level"], "compatible");
        assert_eq!(get("safe")["reasons"].as_array().unwrap().len(), 0);
        assert_eq!(get("risky")["level"], "incompatible");
        assert_eq!(
            get("risky")["reasons"][0]["code"],
            "risk_high_for_short_horizon"
        );
        let locked = get("locked");
        assert_eq!(locked["level"], "incompatible");
        let codes: Vec<&str> = locked["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["code"].as_str().unwrap())
            .collect();
        assert_eq!(
            codes,
            [
                "currency_unknown_rate",
                "maturity_after_deadline",
                "liquidity_low_for_horizon"
            ]
        );
    }

    #[test]
    fn budget_report_includes_income_unbudgeted_rows_and_totals() {
        let mut s = json!({});
        put(
            &mut s,
            "accounts",
            json!({"id":"a","initialBalance":1000000}),
        );
        put(&mut s, "accounts", json!({"id":"card","initialBalance":0}));
        put(
            &mut s,
            "categories",
            json!({"id":"salary","kind":"income","name":"Salário"}),
        );
        put(
            &mut s,
            "categories",
            json!({"id":"food","kind":"expense","name":"Alimentação"}),
        );
        put(
            &mut s,
            "categories",
            json!({"id":"fun","kind":"expense","name":"Lazer"}),
        );
        let month = month_of(&past_date(1));
        let day = format!("{month}-10");
        put(
            &mut s,
            "budgets",
            json!({"id":"bsal","month":month,"categoryId":"salary","amount":500000}),
        );
        put(
            &mut s,
            "budgets",
            json!({"id":"bfood","month":month,"categoryId":"food","amount":5000}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"income","accountId":"a","categoryId":"salary","amount":400000,"date":day,"status":"realized"}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"expense","accountId":"a","categoryId":"food","amount":3000,"date":day}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"expense","accountId":"a","categoryId":"fun","amount":1200,"date":day}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"income","accountId":"a","amount":900,"date":day}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"expense","accountId":"a","amount":400,"date":day}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"transfer","accountId":"a","destinationAccountId":"card","categoryId":"food","amount":777,"date":day}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"income","accountId":"a","categoryId":"salary","amount":555,"date":day,"status":"planned"}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        let report = &snap["budgetReport"];
        assert_eq!(report["plannedIncome"], 500000);
        assert_eq!(report["plannedExpense"], 5000);
        assert_eq!(report["actualIncome"], 400900);
        assert_eq!(report["actualExpense"], 4600);
        assert_eq!(report["partial"], false);
        let rows = report["rows"].as_array().unwrap();
        let find = |category: &str, kind: &str| {
            rows.iter()
                .find(|r| r["categoryId"] == category && r["kind"] == kind)
                .unwrap_or_else(|| panic!("row {category}/{kind} ausente em {rows:?}"))
                .clone()
        };
        let salary = find("salary", "income");
        assert_eq!(salary["budgetId"], "bsal");
        assert_eq!(salary["planned"], 500000);
        assert_eq!(salary["actual"], 400000);
        assert_eq!(salary["amount"], 500000);
        assert_eq!(salary["realized"], 400000);
        let fun = find("fun", "expense");
        assert!(fun["budgetId"].is_null());
        assert_eq!(fun["planned"], 0);
        assert_eq!(fun["actual"], 1200);
        let uncategorized_income = find("", "income");
        assert_eq!(uncategorized_income["actual"], 900);
        let uncategorized_expense = find("", "expense");
        assert_eq!(uncategorized_expense["actual"], 400);
        // Linhas ordenadas deterministicamente por mês/categoria/tipo.
        let keys: Vec<(String, String, String)> = rows
            .iter()
            .map(|r| {
                (
                    r["month"].as_str().unwrap_or("").to_owned(),
                    r["categoryId"].as_str().unwrap_or("").to_owned(),
                    r["kind"].as_str().unwrap_or("").to_owned(),
                )
            })
            .collect();
        let mut sorted = keys.clone();
        sorted.sort();
        // Mesma categoria pode ter income+expense na chave vazia; ordem por kind.
        assert_eq!(keys[0].0, sorted[0].0);
    }

    #[test]
    fn budget_totals_by_month_cover_two_months_and_partial_month() {
        let mut s = json!({});
        put(
            &mut s,
            "accounts",
            json!({"id":"a","initialBalance":1000000}),
        );
        put(
            &mut s,
            "accounts",
            json!({"id":"usd","initialBalance":100000,"currency":"USD"}),
        );
        put(&mut s, "categories", json!({"id":"salary","kind":"income"}));
        put(&mut s, "categories", json!({"id":"food","kind":"expense"}));
        let month_a = month_of(&past_date(2));
        let month_b = month_of(&past_date(1));
        let month_c = month_of(&past_date(3));
        put(
            &mut s,
            "budgets",
            json!({"id":"bsal","month":month_a,"categoryId":"salary","amount":500000}),
        );
        put(
            &mut s,
            "budgets",
            json!({"id":"bfood-b","month":month_b,"categoryId":"food","amount":5000}),
        );
        put(
            &mut s,
            "budgets",
            json!({"id":"bfood-c","month":month_c,"categoryId":"food","amount":2000}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"income","accountId":"a","categoryId":"salary","amount":400000,"date":format!("{month_a}-10")}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"expense","accountId":"a","categoryId":"food","amount":1000,"date":format!("{month_a}-11")}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"expense","accountId":"a","categoryId":"food","amount":3000,"date":format!("{month_b}-10")}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"income","accountId":"a","amount":900,"date":format!("{month_b}-11")}),
        );
        put(
            &mut s,
            "transactions",
            json!({"kind":"expense","accountId":"usd","categoryId":"food","amount":1000,"date":format!("{month_c}-10")}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        let report = &snap["budgetReport"];
        let totals = &report["totalsByMonth"];
        assert_eq!(totals[month_a.as_str()]["plannedIncome"], 500000);
        assert_eq!(totals[month_a.as_str()]["plannedExpense"], 0);
        assert_eq!(totals[month_a.as_str()]["actualIncome"], 400000);
        assert_eq!(totals[month_a.as_str()]["actualExpense"], 1000);
        assert_eq!(totals[month_a.as_str()]["partial"], false);
        assert_eq!(totals[month_b.as_str()]["plannedIncome"], 0);
        assert_eq!(totals[month_b.as_str()]["plannedExpense"], 5000);
        assert_eq!(totals[month_b.as_str()]["actualIncome"], 900);
        assert_eq!(totals[month_b.as_str()]["actualExpense"], 3000);
        assert_eq!(totals[month_b.as_str()]["partial"], false);
        assert_eq!(totals[month_c.as_str()]["plannedExpense"], 2000);
        assert_eq!(totals[month_c.as_str()]["actualExpense"], 0);
        assert_eq!(totals[month_c.as_str()]["partial"], true);
        // Totais globais (visão de todos os meses) permanecem disponíveis.
        assert_eq!(report["plannedIncome"], 500000);
        assert_eq!(report["plannedExpense"], 7000);
        assert_eq!(report["actualIncome"], 400900);
        assert_eq!(report["actualExpense"], 4000);
        assert_eq!(report["partial"], true);
    }

    #[test]
    fn embedded_goal_allocations_round_trip_and_replace() {
        let mut s = json!({});
        put(
            &mut s,
            "accounts",
            json!({"id":"a","initialBalance":100000}),
        );
        put(
            &mut s,
            "investments",
            json!({"id":"i","amount":5000,"date":"2023-01-01"}),
        );
        put(
            &mut s,
            "goals",
            json!({
                "id":"g","target":100000,"plannedMonthlyContribution":2000,
                "expectedAnnualReturnBps":600,"expectedAnnualInflationBps":450,
                "unallocatedCurrent":700,
                "allocations":[
                    {"sourceType":"account","accountId":"a","amount":10000},
                    {"sourceType":"investment","investmentId":"i","amount":5000}
                ]
            }),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        let progress = &snap["goalProgress"]["g"];
        assert_eq!(progress["current"], 15700);
        assert_eq!(progress["unallocatedCurrent"], 700);
        assert_eq!(snap["goals"][0]["expectedAnnualReturnBps"], 600);
        assert_eq!(snap["goals"][0]["annualInflationBps"], 450);
        assert_eq!(snap["goals"][0]["allocations"][0]["sourceType"], "account");
        assert_eq!(snap["goals"][0]["allocations"][0]["accountId"], "a");
        assert_eq!(snap["goalAllocations"].as_array().unwrap().len(), 2);
        assert_eq!(s["goalAllocations"].as_array().unwrap().len(), 2);

        // Reescrita sem o investimento: substituição completa, sem somar o legado.
        let goal = s["goals"][0].clone();
        let mut updated = goal.clone();
        updated["allocations"] = json!([{"sourceType":"account","accountId":"a","amount":3000}]);
        updated["unallocatedCurrent"] = json!(0);
        put(&mut s, "goals", updated);
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["goalProgress"]["g"]["current"], 3000);
        assert_eq!(snap["goalAllocations"].as_array().unwrap().len(), 1);

        // Excesso de capacidade na forma embedded é rejeitado atomicamente.
        let before = s.clone();
        let mut bad = s["goals"][0].clone();
        bad["allocations"] = json!([{"sourceType":"account","accountId":"a","amount":999999}]);
        assert!(execute(
            &mut s,
            json!({"type":"put","collection":"goals","item":bad})
        )
        .is_err());
        assert_eq!(s, before);
    }

    #[test]
    fn yearly_nominal_and_real_balances() {
        let mut s = json!({});
        let snap = execute(&mut s, json!({"type":"simulate","parameters":{"initialAmount":100000,"monthlyContribution":10000,"months":24,"annualReturnBps":0,"annualInflationBps":1000}})).unwrap();
        let sim = &snap["simulation"];
        assert_eq!(sim["finalNominalBalance"], 340000);
        assert_eq!(sim["finalRealBalance"], 280992);
        let yearly = sim["yearly"].as_array().unwrap();
        assert_eq!(yearly.len(), 3);
        assert_eq!(yearly[0]["nominalBalance"], 100000);
        assert_eq!(yearly[1]["nominalBalance"], 220000);
        assert_eq!(yearly[1]["realBalance"], 200000);
        assert_eq!(yearly[2]["finalRealBalance"], 280992);
    }

    #[test]
    fn deletions_validate_allocations_and_budgets() {
        let mut s = json!({});
        put(
            &mut s,
            "accounts",
            json!({"id":"a","initialBalance":100000}),
        );
        put(&mut s, "categories", json!({"id":"food"}));
        put(&mut s, "goals", json!({"id":"g","target":100000}));
        put(
            &mut s,
            "investments",
            json!({"id":"i","amount":5000,"date":"2023-01-01"}),
        );
        put(
            &mut s,
            "goalAllocations",
            json!({"id":"al","goalId":"g","sourceKind":"account","sourceId":"a","amount":1000}),
        );
        put(
            &mut s,
            "goalAllocations",
            json!({"id":"al2","goalId":"g","sourceKind":"investment","sourceId":"i","amount":1000}),
        );
        put(
            &mut s,
            "budgets",
            json!({"id":"b","month":"2023-01","categoryId":"food","amount":1000}),
        );
        for (collection, idv) in [
            ("accounts", "a"),
            ("investments", "i"),
            ("goals", "g"),
            ("categories", "food"),
        ] {
            assert!(
                execute(
                    &mut s,
                    json!({"type":"delete","collection":collection,"id":idv})
                )
                .is_err(),
                "{collection}"
            );
        }
        execute(
            &mut s,
            json!({"type":"delete","collection":"goalAllocations","id":"al"}),
        )
        .unwrap();
        execute(
            &mut s,
            json!({"type":"delete","collection":"goalAllocations","id":"al2"}),
        )
        .unwrap();
        execute(
            &mut s,
            json!({"type":"delete","collection":"budgets","id":"b"}),
        )
        .unwrap();
        execute(
            &mut s,
            json!({"type":"delete","collection":"goals","id":"g"}),
        )
        .unwrap();
    }
    #[test]
    fn goal_new_fields_normalization_and_retrocompat_defaults() {
        let mut s = json!({});
        // Aliases são normalizados para os valores canônicos; moeda
        // minúscula vira maiúscula (ISO 4217).
        put(
            &mut s,
            "goals",
            json!({"id":"g","target":100000,"currency":"gbp","riskTolerance":"high","liquidityNeed":"short","flexibility":"rigid","correctionIndex":"custom","customIndexBps":700,"ownerKind":"family","deadline":future_date(24)}),
        );
        let g = &s["goals"][0];
        assert_eq!(g["currency"], "GBP");
        assert_eq!(g["riskTolerance"], "alta");
        assert_eq!(g["liquidityNeed"], "curta");
        assert_eq!(g["flexibility"], "rígida");
        assert_eq!(g["correctionIndex"], "custom");
        assert_eq!(g["customIndexBps"], 700);
        assert_eq!(g["ownerKind"], "family");
        // Moeda de objetivo existente é fixa.
        let mut changed = s["goals"][0].clone();
        changed["currency"] = json!("USD");
        assert!(execute(&mut s, json!({"type":"put","collection":"goals","item":changed})).is_err());
        // Valores inválidos são rejeitados.
        for bad in [
            json!({"id":"b1","target":1000,"riskTolerance":"extreme"}),
            json!({"id":"b2","target":1000,"liquidityNeed":"weekly"}),
            json!({"id":"b3","target":1000,"flexibility":"banana"}),
            json!({"id":"b4","target":1000,"ownerKind":"company"}),
            json!({"id":"b5","target":1000,"correctionIndex":"selic"}),
            json!({"id":"b6","target":1000,"correctionIndex":"custom"}),
            json!({"id":"b7","target":1000,"correctionIndex":"custom","customIndexBps":100001}),
            json!({"id":"b8","target":1000,"currency":"GB"}),
            json!({"id":"b9","target":1000,"currency":"GB1"}),
        ] {
            assert!(
                execute(&mut s, json!({"type":"put","collection":"goals","item":bad})).is_err(),
                "{bad}"
            );
        }
        // Legado sem os campos: padrões retrocompatíveis.
        let mut legacy = json!({});
        put(
            &mut legacy,
            "goals",
            json!({"id":"old","target":50000,"deadline":future_date(6)}),
        );
        let old = &legacy["goals"][0];
        assert_eq!(old["currency"], "BRL");
        assert_eq!(old["riskTolerance"], "média");
        assert_eq!(old["liquidityNeed"], "curta");
        assert_eq!(old["flexibility"], "flexível");
        assert_eq!(old["correctionIndex"], "none");
        assert_eq!(old["ownerKind"], "member");
        // Legado com premissa de inflação mantém a correção IPCA anterior.
        put(
            &mut legacy,
            "goals",
            json!({"id":"old2","target":50000,"expectedAnnualInflationBps":450}),
        );
        let old2 = legacy["goals"].as_array().unwrap().iter().find(|g| id(g) == "old2").unwrap();
        assert_eq!(old2["correctionIndex"], "ipca");
    }

    #[test]
    fn goal_correction_ipca_premise_custom_none_and_series() {
        let mut s = json!({});
        put(
            &mut s,
            "goals",
            json!({"id":"ipca","target":100000,"deadline":future_date(12),"correctionIndex":"ipca","expectedAnnualInflationBps":1000,"expectedAnnualReturnBps":1000}),
        );
        put(
            &mut s,
            "goals",
            json!({"id":"custom","target":100000,"deadline":future_date(12),"correctionIndex":"custom","customIndexBps":2000}),
        );
        put(
            &mut s,
            "goals",
            json!({"id":"none","target":100000,"deadline":future_date(12),"correctionIndex":"none","expectedAnnualInflationBps":1000}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        let ipca = &snap["goalProgress"]["ipca"];
        assert_eq!(ipca["correctedTarget"], 110000);
        assert_eq!(ipca["correction"]["source"], "annual_premise");
        assert_eq!(ipca["correction"]["annualBps"], 1000);
        assert_eq!(ipca["correction"]["baseDate"], today_date().to_string());
        assert_eq!(ipca["projection"]["targetAdjusted"], 110000);
        let custom = &snap["goalProgress"]["custom"];
        assert_eq!(custom["correctedTarget"], 120000);
        assert_eq!(custom["correction"]["source"], "custom_bps");
        assert_eq!(custom["correction"]["annualBps"], 2000);
        assert_eq!(custom["projection"]["targetAdjusted"], 120000);
        let none = &snap["goalProgress"]["none"];
        assert_eq!(none["correctedTarget"], 100000);
        assert_eq!(none["projection"]["targetAdjusted"], 100000);

        // Série IPCA presente (Fase 4 a registrará): 100 -> 110 em 12 meses
        // anualiza 1000 bps e dispensa a premissa cadastrada (0 aqui).
        let mut with_series = json!({
            "indexSeries": [
                {"name":"IPCA","date":past_date(24),"value":100},
                {"name":"IPCA","date":past_date(12),"value":110}
            ]
        });
        put(
            &mut with_series,
            "goals",
            json!({"id":"series","target":100000,"deadline":future_date(12),"correctionIndex":"ipca"}),
        );
        let snap = execute(&mut with_series, json!({"type":"snapshot"})).unwrap();
        let series = &snap["goalProgress"]["series"];
        assert_eq!(series["correctedTarget"], 110000, "{series}");
        assert_eq!(series["correction"]["source"], "index_series");
        assert_eq!(series["correction"]["annualBps"], 1000);
        assert_eq!(series["correction"]["seriesName"], "IPCA");

        // Série insuficiente (um ponto) cai para a premissa anual.
        let mut thin = json!({
            "indexSeries": [{"name":"IPCA","date":past_date(12),"value":110}]
        });
        put(
            &mut thin,
            "goals",
            json!({"id":"thin","target":100000,"deadline":future_date(12),"correctionIndex":"ipca","expectedAnnualInflationBps":500}),
        );
        let snap = execute(&mut thin, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["goalProgress"]["thin"]["correction"]["source"], "annual_premise");
        assert_eq!(snap["goalProgress"]["thin"]["correctedTarget"], 105000);
    }

    #[test]
    fn foreign_goal_progress_converts_and_partial_without_rate() {
        let mut s = json!({});
        put(&mut s, "accounts", json!({"id":"a","initialBalance":1000000}));
        put(
            &mut s,
            "investments",
            json!({"id":"gbp","amount":10000,"currency":"GBP","date":"2023-01-01","risk":"baixo","liquidity":"diária","maturity":past_date(1),"taxRegime":"exempt"}),
        );
        put(
            &mut s,
            "investments",
            json!({"id":"brl_inv","amount":100000,"date":"2023-01-01","risk":"baixo","liquidity":"diária","maturity":past_date(1)}),
        );
        // Meta em GBP com alocação BRL (alocações são denominadas em BRL):
        // sem cotação GBP, o progresso na moeda original é parcial.
        put(
            &mut s,
            "goals",
            json!({"id":"g","target":20000,"currency":"GBP","deadline":future_date(12),"correctionIndex":"none","allocations":[{"sourceType":"investment","investmentId":"brl_inv","amount":30000},{"sourceType":"account","accountId":"a","amount":10000}]}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        let p = &snap["goalProgress"]["g"];
        assert_eq!(p["currency"], "GBP");
        assert_eq!(p["partial"], true);
        assert!(p["current"].is_null(), "{p}");
        assert!(p["basisPoints"].is_null(), "{p}");
        assert_eq!(p["currentBrl"], 40000);
        let assessment = &snap["goalCompatibility"]["g"];
        assert!(assessment["reasons"].as_array().unwrap().iter().any(|r| r["code"] == "exchange_rate_missing"), "{assessment}");
        put(
            &mut s,
            "rates",
            json!({"currency":"GBP","date":"2023-01-01","rate":"6"}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        let p = &snap["goalProgress"]["g"];
        assert_eq!(p["partial"], false);
        assert_eq!(p["current"], 6667, "{p}"); // 40000 BRL / 6 = 6666,67 -> 6667
        assert_eq!(p["targetBrl"], 120000);
        assert_eq!(p["basisPoints"], 3333, "{p}"); // 6667 * 10000 / 20000 (truncado)
        let list = snap["goalInvestmentCompatibility"]["g"].as_array().unwrap();
        let brl_inv = list.iter().find(|v| v["investmentId"] == "brl_inv").unwrap();
        assert!(brl_inv["reasons"].as_array().unwrap().iter().any(|r| r["code"] == "currency_mismatch"), "{brl_inv}");
        let gbp_inv = list.iter().find(|v| v["investmentId"] == "gbp").unwrap();
        assert_eq!(gbp_inv["level"], "compatible", "{gbp_inv}");
    }

    #[test]
    fn compatibility_covers_risk_liquidity_concentration_tax_and_required_return() {
        let mut s = json!({});
        put(&mut s, "accounts", json!({"id":"a","initialBalance":10000000}));
        // Meta conservadora, liquidez imediata, prazo longo.
        put(
            &mut s,
            "goals",
            json!({"id":"strict","target":100000,"deadline":future_date(48),"riskTolerance":"baixa","liquidityNeed":"imediata","flexibility":"flexível","correctionIndex":"none"}),
        );
        put(
            &mut s,
            "investments",
            json!({"id":"risky","amount":100000,"date":"2023-01-01","risk":"alto","liquidity":"diária","maturity":past_date(1)}),
        );
        put(
            &mut s,
            "investments",
            json!({"id":"locked","amount":100000,"date":"2023-01-01","risk":"baixo","liquidity":"vencimento","maturity":past_date(1)}),
        );
        put(
            &mut s,
            "investments",
            json!({"id":"safe","amount":100000,"date":"2023-01-01","risk":"baixo","liquidity":"diária","maturity":past_date(1),"taxRegime":"exempt"}),
        );
        // Concentração + tributação estruturada em alocações.
        put(
            &mut s,
            "investments",
            json!({"id":"big","amount":100000,"date":"2023-01-01","risk":"baixo","liquidity":"diária","maturity":past_date(1),"taxRegime":"taxable","taxRateBps":1500}),
        );
        put(
            &mut s,
            "investments",
            json!({"id":"small","amount":100000,"date":"2023-01-01","risk":"baixo","liquidity":"diária","maturity":past_date(1),"taxRegime":"exempt"}),
        );
        put(
            &mut s,
            "goals",
            json!({"id":"conc","target":100000,"deadline":future_date(24),"correctionIndex":"none","allocations":[{"sourceType":"investment","investmentId":"big","amount":90000},{"sourceType":"investment","investmentId":"small","amount":10000}]}),
        );
        // Rentabilidade necessária implausível + inflação acima do retorno.
        put(
            &mut s,
            "goals",
            json!({"id":"stretch","target":1000000,"deadline":future_date(12),"plannedMonthlyContribution":100,"correctionIndex":"ipca","expectedAnnualInflationBps":1000,"expectedAnnualReturnBps":0,"allocations":[{"sourceType":"account","accountId":"a","amount":100000}]}),
        );
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        let strict = snap["goalInvestmentCompatibility"]["strict"].as_array().unwrap();
        let get = |iid: &str| strict.iter().find(|v| v["investmentId"] == iid).unwrap();
        let codes = |v: &Value| -> Vec<String> {
            v["reasons"].as_array().unwrap().iter().map(|r| r["code"].as_str().unwrap().to_string()).collect()
        };
        assert!(codes(get("risky")).contains(&"risk_tolerance_exceeded".to_string()), "{:?}", get("risky"));
        assert_eq!(get("risky")["level"], "incompatible");
        assert!(codes(get("locked")).contains(&"liquidity_need_mismatch".to_string()), "{:?}", get("locked"));
        assert_eq!(get("safe")["level"], "compatible", "{:?}", get("safe"));

        let conc = snap["goalInvestmentCompatibility"]["conc"].as_array().unwrap();
        let big = conc.iter().find(|v| v["investmentId"] == "big").unwrap();
        let big_codes = codes(big);
        assert!(big_codes.contains(&"concentration_high".to_string()), "{big}");
        assert!(big_codes.contains(&"taxation_reduces_return".to_string()), "{big}");
        assert_eq!(big["level"], "incompatible");
        assert_eq!(big["concentrationShareBps"], 9000);
        let small = conc.iter().find(|v| v["investmentId"] == "small").unwrap();
        assert!(!codes(small).contains(&"taxation_reduces_return".to_string()), "{small}");

        let stretch = &snap["goalCompatibility"]["stretch"];
        let stretch_codes: Vec<String> = stretch["reasons"].as_array().unwrap().iter().map(|r| r["code"].as_str().unwrap().to_string()).collect();
        assert!(stretch_codes.contains(&"required_return_implausible".to_string()), "{stretch}");
        assert!(stretch_codes.contains(&"inflation_above_expected_return".to_string()), "{stretch}");
        assert!(stretch["requiredReturnBps"].as_i64().unwrap() > 5000);
        assert_eq!(stretch["level"], "incompatible");
    }

    #[test]
    fn compatibility_consumes_structured_tax_regime_with_unknown_default() {
        // Fase 4.4: investimento gravado sem taxRegime é normalizado para
        // `unknown` e a compatibilidade avisa; `exempt` não gera aviso de
        // tributação. Aliases em português são normalizados na gravação.
        let mut s = json!({});
        put(&mut s, "accounts", json!({"id":"a","initialBalance":10000000}));
        put(
            &mut s,
            "goals",
            json!({"id":"g","target":100000,"deadline":future_date(24),"correctionIndex":"none"}),
        );
        put(
            &mut s,
            "investments",
            json!({"id":"legacy","amount":100000,"date":"2023-01-01","risk":"baixo","liquidity":"diária","maturity":past_date(1)}),
        );
        put(
            &mut s,
            "investments",
            json!({"id":"free","amount":100000,"date":"2023-01-01","risk":"baixo","liquidity":"diária","maturity":past_date(1),"taxRegime":"isento"}),
        );
        let legacy = array(&s, "investments")
            .iter()
            .find(|v| id(v) == "legacy")
            .unwrap()
            .clone();
        assert_eq!(legacy["taxRegime"], "unknown");
        let free = array(&s, "investments")
            .iter()
            .find(|v| id(v) == "free")
            .unwrap()
            .clone();
        assert_eq!(free["taxRegime"], "exempt");
        assert_eq!(free["taxRateBps"], json!(0));
        let snap = execute(&mut s, json!({"type":"snapshot"})).unwrap();
        let list = snap["goalInvestmentCompatibility"]["g"].as_array().unwrap();
        let get = |iid: &str| list.iter().find(|v| v["investmentId"] == iid).unwrap();
        let codes = |v: &Value| -> Vec<String> {
            v["reasons"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["code"].as_str().unwrap().to_string())
                .collect()
        };
        assert!(codes(get("legacy")).contains(&"taxation_unknown".to_string()), "{:?}", get("legacy"));
        assert_eq!(get("legacy")["taxRegime"], "unknown");
        assert!(!codes(get("free")).iter().any(|c| c.starts_with("taxation")), "{:?}", get("free"));
        // Alíquota inválida/incoerente com o regime é recusada na gravação.
        for bad in [
            json!({"id":"x1","amount":1,"date":"2023-01-01","taxRegime":"exempt","taxRateBps":1500}),
            json!({"id":"x2","amount":1,"date":"2023-01-01","taxRegime":"unknown","taxRateBps":1500}),
            json!({"id":"x3","amount":1,"date":"2023-01-01","taxRegime":"taxable","taxRateBps":0}),
            json!({"id":"x4","amount":1,"date":"2023-01-01","taxRegime":"banana"}),
            json!({"id":"x5","amount":1,"date":"2023-01-01","taxRegime":"taxable","taxRateBps":10001}),
        ] {
            assert!(execute(&mut s, json!({"type":"put","collection":"investments","item":bad})).is_err());
        }
    }

}
