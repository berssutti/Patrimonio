//! Fase 7A (PLANO-LACUNAS): dependentes/dados familiares, planejamento
//! sucessório básico (`successionPlans`) e educação/filhos (`educationPlans`).
//!
//! Decisões (ver `docs/ARQUITETURA.md`):
//! - As duas coleções vivem só no documento JSON (sem tabela SQL nova) e no
//!   módulo **`family`**: são dados de família/dependentes, como os vínculos
//!   empregatícios. Perfil sem o módulo não as vê nem escreve; cada registro
//!   tem `visibility`/`memberId`/`createdBy` como os demais recursos por
//!   integrante (`prepare_resource`). `private`/`aggregate` de outro
//!   integrante não aparecem e não entram nos agregados.
//! - Integrantes ganham `relationship`, `birthDate`, `isDependent` e
//!   `guardianIds[]` dentro do registro existente (retrocompatível: membro
//!   antigo sem os campos exibe padrões no snapshot, sem regravá-lo).
//! - Sucessório: `distributions[]` com `assetKind` (`investment`/`asset`/
//!   `account`), `assetId`, `beneficiaryMemberId` e `percentBps`. Cada
//!   percentual vale 1–10000 bps e **a soma por ativo também ≤ 10000 bps**
//!   (o restante é parcela não distribuída); beneficiário não pode repetir
//!   no mesmo ativo. `insurances[]` guarda nome/tipo/provedor, beneficiário,
//!   percentual opcional e cobertura/prêmio em centavos. O resumo
//!   consolidado é derivado no snapshot (`successionSummary`), somente
//!   leitura, com aviso explícito de que não é orientação jurídica.
//! - Educação: `monthlyCostCents` é o custo mensal em reais de hoje no
//!   mês inicial; `annualAdjustmentBps` é aplicado a cada aniversário de
//!   12 meses como variação real (acima/abaixo da inflação geral) sobre
//!   esse custo. `totalTodayCents` é a soma das mensalidades assim
//!   ajustadas (reais de hoje). O aporte mensal necessário é a parcela
//!   constante (em reais de hoje, paga ao fim de cada mês do plano) que,
//!   com o retorno real anual opcional `expectedAnnualReturnBps`
//!   (padrão 0% = sem retorno), cobre o valor presente das mensalidades;
//!   com 0% vale exatamente `ceil(totalTodayCents / months)`.

use super::amortization::monthly_rate;
use super::{array, id};
use chrono::{Datelike, NaiveDate};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) const MAX_MONEY: i64 = 9_007_199_254_740_991;
const MAX_RELATIONSHIP_CHARS: usize = 60;
const MAX_NAME_CHARS: usize = 120;
const MAX_NOTES_CHARS: usize = 2000;
const MAX_INSTITUTION_CHARS: usize = 120;
const MAX_DISTRIBUTIONS: usize = 500;
const MAX_INSURANCES: usize = 500;
const MAX_PLANS: usize = 1000;
pub(super) const SUCCESSION_DISCLAIMER: &str = "Plano sucessório básico apenas para organização familiar: não é orientação jurídica, testamento nem substituto da orientação de profissional habilitado.";

fn clean_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_exact_date(text: &str) -> Option<NaiveDate> {
    let date = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    if date.format("%Y-%m-%d").to_string() == text {
        Some(date)
    } else {
        None
    }
}

fn int_in(v: &Value, min: i64, max: i64) -> Option<i64> {
    v.as_i64().filter(|n| (min..=max).contains(n)).or_else(|| {
        v.as_u64().and_then(|n| {
            if n <= i64::MAX as u64 && (min..=max).contains(&(n as i64)) {
                Some(n as i64)
            } else {
                None
            }
        })
    })
}

fn member_exists(state: &Value, member_id: &str) -> bool {
    !member_id.is_empty() && array(state, "members").iter().any(|m| id(m) == member_id)
}

fn existing_of<'a>(state: &'a Value, collection: &str, item: &Value) -> Option<&'a Value> {
    let item_id = id(item);
    if item_id.is_empty() {
        return None;
    }
    array(state, collection).iter().find(|v| id(v) == item_id)
}

fn remove_key(item: &mut Value, key: &str) {
    if let Some(obj) = item.as_object_mut() {
        obj.remove(key);
    }
}

// ---------------------------------------------------------------------------
// 7.1 Integrantes: relacionamento, nascimento, dependente e responsáveis
// ---------------------------------------------------------------------------

fn guardian_list(
    state: &Value,
    self_id: &str,
    raw: Option<&Value>,
    existing: Option<&Value>,
) -> Result<Vec<String>, String> {
    match raw {
        None => match existing.and_then(|e| e["guardianIds"].as_array()) {
            Some(list) => {
                let mut out: Vec<String> = Vec::new();
                for entry in list {
                    if let Some(g) = entry.as_str().filter(|s| !s.is_empty()) {
                        if g != self_id && !out.iter().any(|x| x == g) {
                            out.push(g.to_owned());
                        }
                    }
                }
                Ok(out)
            }
            None => Ok(Vec::new()),
        },
        Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            let mut out: Vec<String> = Vec::new();
            for entry in list {
                let guardian = entry
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or("Responsável inválido (guardianIds)")?;
                if guardian == self_id {
                    return Err("Integrante não pode ser responsável por si mesmo (guardianIds)".into());
                }
                if !member_exists(state, guardian) {
                    return Err("Responsável não encontrado (guardianIds)".into());
                }
                if !out.iter().any(|x| x == guardian) {
                    out.push(guardian.to_owned());
                }
            }
            Ok(out)
        }
        Some(_) => Err("Responsáveis inválidos (guardianIds)".into()),
    }
}

/// Valida/normaliza os campos familiares de um integrante no `put`.
/// Roda depois de `family::prepare_put` (que carimba `updatedAt`).
pub(super) fn normalize_member(state: &Value, item: &mut Value) -> Result<(), String> {
    if !item.is_object() {
        return Err("Integrante inválido".into());
    }
    let existing = existing_of(state, "members", item).cloned();
    let self_id = id(item).to_owned();

    // relationship: texto limpo opcional de até 60 caracteres.
    match item.get("relationship").cloned() {
        Some(Value::Null) => remove_key(item, "relationship"),
        Some(Value::String(text)) => {
            let cleaned = clean_text(&text);
            if cleaned.is_empty() {
                remove_key(item, "relationship");
            } else if cleaned.chars().count() > MAX_RELATIONSHIP_CHARS {
                return Err("Relacionamento inválido (relationship)".into());
            } else {
                item["relationship"] = json!(cleaned);
            }
        }
        Some(_) => return Err("Relacionamento inválido (relationship)".into()),
        None => {
            if let Some(prev) = existing
                .as_ref()
                .and_then(|e| e["relationship"].as_str())
                .map(clean_text)
                .filter(|t| !t.is_empty())
            {
                item["relationship"] = json!(prev);
            }
        }
    }

    // birthDate: data civil exata, não futura (ausente em legado = sem dado).
    match item.get("birthDate").cloned() {
        Some(Value::Null) => remove_key(item, "birthDate"),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                remove_key(item, "birthDate");
            } else {
                let parsed = parse_exact_date(trimmed)
                    .ok_or("Data de nascimento inválida (birthDate)")?;
                if parsed > chrono::Local::now().date_naive() {
                    return Err("Data de nascimento inválida (birthDate): data futura".into());
                }
                item["birthDate"] = json!(parsed.to_string());
            }
        }
        Some(_) => return Err("Data de nascimento inválida (birthDate)".into()),
        None => {
            if let Some(prev) = existing.as_ref().and_then(|e| e["birthDate"].as_str()) {
                if parse_exact_date(prev).is_some() {
                    item["birthDate"] = json!(prev);
                }
            }
        }
    }

    // isDependent: booleano (ausente/null em registro novo vira false).
    match item.get("isDependent").cloned() {
        Some(Value::Bool(b)) => item["isDependent"] = json!(b),
        Some(Value::Null) | None => {
            let prev = existing
                .as_ref()
                .and_then(|e| e["isDependent"].as_bool())
                .unwrap_or(false);
            item["isDependent"] = json!(prev);
        }
        Some(_) => return Err("Dependente inválido (isDependent)".into()),
    }

    // guardianIds: integrantes existentes, sem si mesmo e sem ciclos.
    let raw = item.get("guardianIds").cloned();
    let guardians = guardian_list(state, &self_id, raw.as_ref(), existing.as_ref())?;
    if !self_id.is_empty() && !guardians.is_empty() {
        // Grafo proposto: membros gravados, com este integrante substituído.
        let mut graph: HashMap<String, Vec<String>> = HashMap::new();
        for member in array(state, "members") {
            let mid = id(member).to_owned();
            if mid == self_id {
                continue;
            }
            let list: Vec<String> = member["guardianIds"]
                .as_array()
                .map(|l| {
                    l.iter()
                        .filter_map(|e| e.as_str().filter(|s| !s.is_empty()).map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            graph.insert(mid, list);
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut stack: Vec<String> = guardians.clone();
        while let Some(current) = stack.pop() {
            if current == self_id {
                return Err("Responsáveis inválidos: ciclo de responsabilidade (guardianIds)".into());
            }
            if !seen.insert(current.clone()) {
                continue;
            }
            if let Some(next) = graph.get(&current) {
                stack.extend(next.iter().cloned());
            }
        }
    }
    item["guardianIds"] = json!(guardians);
    Ok(())
}

// ---------------------------------------------------------------------------
// 7.2 Planejamento sucessório básico
// ---------------------------------------------------------------------------

fn asset_collection_for(kind: &str) -> Option<&'static str> {
    match kind {
        "investment" => Some("investments"),
        "asset" => Some("assets"),
        "account" => Some("accounts"),
        _ => None,
    }
}

fn canonical_asset_kind(raw: &str) -> Option<&'static str> {
    let key = raw.trim().to_ascii_lowercase();
    match key.as_str() {
        "investment" | "investimento" | "investments" => Some("investment"),
        "asset" | "bem" | "ativos" | "assets" => Some("asset"),
        "account" | "conta" | "accounts" => Some("account"),
        _ => None,
    }
}

fn canonical_insurance_kind(raw: &str) -> Option<&'static str> {
    let key = raw.trim().to_ascii_lowercase();
    match key.as_str() {
        "life" | "vida" | "seguro de vida" => Some("life"),
        "pension" | "previdencia" | "previdência" | "previdencia privada" => Some("pension"),
        "other" | "outro" | "outros" => Some("other"),
        _ => None,
    }
}

fn required_text(
    entry: &Value,
    field: &str,
    max_chars: usize,
    context: &str,
) -> Result<String, String> {
    let raw = entry[field]
        .as_str()
        .ok_or_else(|| format!("{field} inválido {context}"))?;
    let cleaned = clean_text(raw);
    if cleaned.is_empty() || cleaned.chars().count() > max_chars {
        return Err(format!("{field} inválido {context}"));
    }
    Ok(cleaned)
}

fn optional_text(
    entry: &Value,
    field: &str,
    max_chars: usize,
    context: &str,
) -> Result<Option<String>, String> {
    match entry.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let raw = v
                .as_str()
                .ok_or_else(|| format!("{field} inválido {context}"))?;
            let cleaned = clean_text(raw);
            if cleaned.is_empty() {
                Ok(None)
            } else if cleaned.chars().count() > max_chars {
                Err(format!("{field} inválido {context}"))
            } else {
                Ok(Some(cleaned))
            }
        }
    }
}

fn optional_int(
    entry: &Value,
    field: &str,
    min: i64,
    max: i64,
    context: &str,
) -> Result<Option<i64>, String> {
    match entry.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => int_in(v, min, max)
            .map(Some)
            .ok_or_else(|| format!("{field} inválido {context}")),
    }
}

fn normalize_distributions(state: &Value, item: &Value, existing: Option<&Value>) -> Result<Vec<Value>, String> {
    let raw: Vec<Value> = match item.get("distributions").cloned() {
        Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) => list,
        Some(_) => return Err("distributions inválido no plano sucessório".into()),
        None => existing
            .and_then(|e| e["distributions"].as_array())
            .cloned()
            .unwrap_or_default(),
    };
    if raw.len() > MAX_DISTRIBUTIONS {
        return Err("distributions inválido no plano sucessório (limite excedido)".into());
    }
    let mut out: Vec<Value> = Vec::new();
    let mut per_asset: HashMap<(String, String), i64> = HashMap::new();
    let mut seen: HashSet<(String, String, String)> = HashSet::new();
    for entry in &raw {
        if !entry.is_object() {
            return Err("distributions inválido no plano sucessório".into());
        }
        let kind_raw = entry["assetKind"].as_str().or_else(|| entry["kind"].as_str()).unwrap_or("");
        let kind = canonical_asset_kind(kind_raw)
            .ok_or("Tipo de ativo inválido (distributions.assetKind)")?;
        let asset_id = required_text(entry, "assetId", 120, "no plano sucessório (distributions.assetId)")?;
        let collection = asset_collection_for(kind).unwrap();
        let record = array(state, collection)
            .iter()
            .find(|r| id(r) == asset_id)
            .ok_or("Ativo não encontrado (distributions.assetId)")?;
        if kind == "asset" && record["kind"].as_str() != Some("asset") {
            return Err("Ativo não encontrado (distributions.assetId): bem inválido para distribuição".into());
        }
        if kind == "account" && record["type"].as_str() == Some("loan") {
            return Err("Ativo não encontrado (distributions.assetId): financiamento não é distribuível".into());
        }
        let beneficiary = required_text(
            entry,
            "beneficiaryMemberId",
            120,
            "no plano sucessório (distributions.beneficiaryMemberId)",
        )?;
        if !member_exists(state, &beneficiary) {
            return Err("Beneficiário não encontrado (distributions.beneficiaryMemberId)".into());
        }
        let percent = entry["percentBps"]
            .as_i64()
            .filter(|n| (1..=10_000).contains(n))
            .ok_or("Percentual inválido (distributions.percentBps): informe de 1 a 10000 bps")?;
        let key = (kind.to_owned(), asset_id.clone());
        let total = per_asset.entry(key.clone()).or_insert(0);
        *total = total.saturating_add(percent);
        if *total > 10_000 {
            return Err("Percentual total por ativo excede 100% (distributions.percentBps)".into());
        }
        if !seen.insert((kind.to_owned(), asset_id.clone(), beneficiary.clone())) {
            return Err("Beneficiário duplicado no mesmo ativo (distributions)".into());
        }
        out.push(json!({
            "assetKind": kind,
            "assetId": asset_id,
            "beneficiaryMemberId": beneficiary,
            "percentBps": percent,
        }));
    }
    Ok(out)
}

fn normalize_insurances(state: &Value, item: &Value, existing: Option<&Value>) -> Result<Vec<Value>, String> {
    let raw: Vec<Value> = match item.get("insurances").cloned() {
        Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) => list,
        Some(_) => return Err("insurances inválido no plano sucessório".into()),
        None => existing
            .and_then(|e| e["insurances"].as_array())
            .cloned()
            .unwrap_or_default(),
    };
    if raw.len() > MAX_INSURANCES {
        return Err("insurances inválido no plano sucessório (limite excedido)".into());
    }
    let mut out: Vec<Value> = Vec::new();
    for entry in &raw {
        if !entry.is_object() {
            return Err("insurances inválido no plano sucessório".into());
        }
        let name = required_text(entry, "name", MAX_NAME_CHARS, "no seguro/previdência do plano sucessório")?;
        let kind = match entry.get("kind") {
            None | Some(Value::Null) => "other",
            Some(v) => canonical_insurance_kind(v.as_str().unwrap_or(""))
                .ok_or("Tipo de seguro inválido (insurances.kind): use life, pension ou other")?,
        };
        let beneficiary = required_text(
            entry,
            "beneficiaryMemberId",
            120,
            "no seguro/previdência do plano sucessório (insurances.beneficiaryMemberId)",
        )?;
        if !member_exists(state, &beneficiary) {
            return Err("Beneficiário não encontrado (insurances.beneficiaryMemberId)".into());
        }
        let mut record = json!({
            "name": name,
            "kind": kind,
            "beneficiaryMemberId": beneficiary,
        });
        if let Some(provider) = optional_text(entry, "provider", MAX_NAME_CHARS, "no seguro/previdência do plano sucessório")? {
            record["provider"] = json!(provider);
        }
        if let Some(pct) = optional_int(entry, "percentBps", 1, 10_000, "no seguro/previdência do plano sucessório")? {
            record["percentBps"] = json!(pct);
        }
        if let Some(coverage) = optional_int(entry, "coverageCents", 0, MAX_MONEY, "no seguro/previdência do plano sucessório")? {
            record["coverageCents"] = json!(coverage);
        }
        let premium = optional_int(entry, "monthlyPremiumCents", 0, MAX_MONEY, "no seguro/previdência do plano sucessório")?
            .or_else(|| optional_int(entry, "premiumMonthlyCents", 0, MAX_MONEY, "no seguro/previdência do plano sucessório").ok().flatten());
        if let Some(premium) = premium {
            record["monthlyPremiumCents"] = json!(premium);
        }
        out.push(record);
    }
    Ok(out)
}

/// Valida/normaliza um `successionPlans` no `put` (depois do `prepare_put`).
pub(super) fn normalize_succession_plan(state: &Value, item: &mut Value) -> Result<(), String> {
    if !item.is_object() {
        return Err("Plano sucessório inválido".into());
    }
    let existing = existing_of(state, "successionPlans", item).cloned();
    if existing.is_none() && array(state, "successionPlans").len() >= MAX_PLANS {
        return Err("Limite de planos sucessórios excedido".into());
    }
    // name obrigatório (edição parcial preserva)
    let name_raw: Option<String> = match item.get("name") {
        None => existing.as_ref().and_then(|e| e["name"].as_str()).map(str::to_owned),
        Some(Value::Null) => None,
        Some(v) => Some(v.as_str().ok_or("name inválido no plano sucessório")?.to_owned()),
    };
    let name = name_raw
        .map(|t| clean_text(&t))
        .filter(|t| !t.is_empty() && t.chars().count() <= MAX_NAME_CHARS)
        .ok_or("name inválido no plano sucessório")?;
    item["name"] = json!(name);

    // notes opcional (preserva quebras de linha, teto de caracteres)
    match item.get("notes").cloned() {
        Some(Value::Null) => remove_key(item, "notes"),
        Some(Value::String(text)) => {
            let trimmed = text.trim().replace("\r\n", "\n");
            if trimmed.is_empty() {
                remove_key(item, "notes");
            } else if trimmed.chars().count() > MAX_NOTES_CHARS {
                return Err("notes inválido no plano sucessório".into());
            } else {
                item["notes"] = json!(trimmed);
            }
        }
        Some(_) => return Err("notes inválido no plano sucessório".into()),
        None => {
            if let Some(prev) = existing.as_ref().and_then(|e| e["notes"].as_str()).filter(|t| !t.trim().is_empty()) {
                item["notes"] = json!(prev);
            }
        }
    }

    // memberId do titular: opcional (plano da família); quando presente,
    // precisa ser integrante existente. prepare_put já herdou o do perfil.
    match item.get("memberId").cloned() {
        Some(Value::String(text)) => {
            let member_id = text.trim().to_owned();
            if member_id.is_empty() {
                remove_key(item, "memberId");
            } else if !member_exists(state, &member_id) {
                return Err("Integrante não encontrado (memberId) no plano sucessório".into());
            } else {
                item["memberId"] = json!(member_id);
            }
        }
        Some(Value::Null) | None => match existing.as_ref().and_then(|e| e["memberId"].as_str()).filter(|s| !s.trim().is_empty()) {
            Some(member_id) => item["memberId"] = json!(member_id),
            None => remove_key(item, "memberId"),
        },
        Some(_) => return Err("memberId inválido no plano sucessório".into()),
    }

    let distributions = normalize_distributions(state, item, existing.as_ref())?;
    item["distributions"] = json!(distributions);
    let insurances = normalize_insurances(state, item, existing.as_ref())?;
    item["insurances"] = json!(insurances);
    Ok(())
}

// ---------------------------------------------------------------------------
// 7.3 Educação e filhos
// ---------------------------------------------------------------------------

fn months_inclusive(start: NaiveDate, end: NaiveDate) -> i64 {
    (end.year() - start.year()) as i64 * 12 + end.month() as i64 - start.month() as i64 + 1
}

fn round_div_signed(num: i128, den: i128) -> i128 {
    if den == 0 {
        return 0;
    }
    let (num, den) = if den < 0 { (-num, -den) } else { (num, den) };
    let q = num.div_euclid(den);
    let r = num.rem_euclid(den);
    if 2 * r >= den { q + 1 } else { q }
}

/// Projeção de um plano de educação (reais de hoje; ver doc do módulo).
pub(super) fn education_projection(plan: &Value) -> Value {
    let empty = json!({
        "months": 0,
        "totalTodayCents": 0,
        "firstMonthlyCostCents": plan["monthlyCostCents"].as_i64().unwrap_or(0),
        "lastMonthlyCostCents": plan["monthlyCostCents"].as_i64().unwrap_or(0),
        "requiredMonthlyCents": 0,
        "expectedAnnualReturnBps": plan["expectedAnnualReturnBps"].as_i64().unwrap_or(0),
        "annualAdjustmentBps": plan["annualAdjustmentBps"].as_i64().unwrap_or(0),
        "goalImpact": Value::Null,
        "budgetImpact": Value::Null,
    });
    let (Some(start_s), Some(end_s)) = (plan["startDate"].as_str(), plan["endDate"].as_str()) else {
        return empty;
    };
    let (Some(start), Some(end)) = (parse_exact_date(start_s), parse_exact_date(end_s)) else {
        return empty;
    };
    if end < start {
        return empty;
    }
    let months = months_inclusive(start, end);
    if months <= 0 {
        return empty;
    }
    let monthly = plan["monthlyCostCents"].as_i64().unwrap_or(0).max(0);
    let adjustment = plan["annualAdjustmentBps"].as_i64().unwrap_or(0);
    let return_bps = plan["expectedAnnualReturnBps"].as_i64().unwrap_or(0);
    let m = monthly_rate(return_bps);
    let mut charges: Vec<i64> = Vec::new();
    let mut total: i128 = 0;
    let mut present: f64 = 0.0;
    for k in 0..months {
        let years = (k / 12) as i32;
        let factor = (1.0 + adjustment as f64 / 10_000.0).powi(years);
        let charge = (monthly as f64 * factor).round() as i64;
        charges.push(charge);
        total += charge as i128;
        if m.abs() < 1e-12 {
            present += charge as f64;
        } else {
            present += charge as f64 / (1.0 + m).powi(k as i32);
        }
    }
    let required: i64 = if months <= 0 {
        0
    } else if m.abs() < 1e-12 {
        ((total + months as i128 - 1) / months as i128) as i64
    } else {
        let annuity = (1.0 - (1.0 + m).powf(-(months as f64))) / m;
        if annuity > 0.0 && present > 0.0 {
            (present / annuity).ceil() as i64
        } else {
            0
        }
    };
    json!({
        "months": months,
        "totalTodayCents": total.clamp(0, MAX_MONEY as i128) as i64,
        "firstMonthlyCostCents": charges.first().copied().unwrap_or(0),
        "lastMonthlyCostCents": charges.last().copied().unwrap_or(0),
        "requiredMonthlyCents": required.max(0),
        "expectedAnnualReturnBps": return_bps,
        "annualAdjustmentBps": adjustment,
        "goalImpact": Value::Null,
        "budgetImpact": Value::Null,
    })
}

/// Valida/normaliza um `educationPlans` no `put` (depois do `prepare_put`).
pub(super) fn normalize_education_plan(state: &Value, item: &mut Value) -> Result<(), String> {
    if !item.is_object() {
        return Err("Plano de educação inválido".into());
    }
    let existing = existing_of(state, "educationPlans", item).cloned();
    if existing.is_none() && array(state, "educationPlans").len() >= MAX_PLANS {
        return Err("Limite de planos de educação excedido".into());
    }

    // memberId: filho/integrante existente (obrigatório).
    let member_id = match item.get("memberId") {
        Some(Value::String(text)) if !text.trim().is_empty() => text.trim().to_owned(),
        Some(Value::Null) | None => existing
            .as_ref()
            .and_then(|e| e["memberId"].as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .ok_or("Integrante do plano de educação inválido (memberId)")?,
        _ => return Err("Integrante do plano de educação inválido (memberId)".into()),
    };
    if !member_exists(state, &member_id) {
        return Err("Integrante não encontrado (memberId)".into());
    }
    item["memberId"] = json!(member_id);

    // institution opcional
    match optional_text(item, "institution", MAX_INSTITUTION_CHARS, "no plano de educação")? {
        Some(text) => item["institution"] = json!(text),
        None => {
            if item.get("institution").is_some() {
                remove_key(item, "institution");
            } else if let Some(prev) = existing.as_ref().and_then(|e| e["institution"].as_str()).filter(|t| !t.trim().is_empty()) {
                item["institution"] = json!(prev);
            }
        }
    }

    // startDate/endDate obrigatórias, exatas, fim >= início
    let date_field = |item: &Value, field: &str, existing: Option<&Value>| -> Result<NaiveDate, String> {
        match item.get(field) {
            Some(Value::String(text)) => {
                parse_exact_date(text.trim()).ok_or_else(|| format!("{field} inválido no plano de educação"))
            }
            None | Some(Value::Null) => existing
                .and_then(|e| e[field].as_str())
                .and_then(parse_exact_date)
                .ok_or_else(|| format!("{field} inválido no plano de educação")),
            Some(_) => Err(format!("{field} inválido no plano de educação")),
        }
    };
    let start = date_field(item, "startDate", existing.as_ref())?;
    let end = date_field(item, "endDate", existing.as_ref())?;
    if end < start {
        return Err("Período de educação inválido: fim anterior ao início (endDate)".into());
    }
    item["startDate"] = json!(start.to_string());
    item["endDate"] = json!(end.to_string());

    // monthlyCostCents obrigatório, inteiro positivo em centavos
    let monthly = match item.get("monthlyCostCents").cloned() {
        Some(v) if !v.is_null() => int_in(&v, 1, MAX_MONEY)
            .ok_or("Custo mensal inválido (monthlyCostCents)")?,
        _ => existing
            .as_ref()
            .and_then(|e| int_in(&e["monthlyCostCents"], 1, MAX_MONEY))
            .ok_or("Custo mensal inválido (monthlyCostCents)")?,
    };
    item["monthlyCostCents"] = json!(monthly);

    // annualAdjustmentBps (padrão 0, alías adjustmentBps consumido)
    if item.get("annualAdjustmentBps").is_none() && item.get("adjustmentBps").is_some() {
        let alias = item["adjustmentBps"].clone();
        item["annualAdjustmentBps"] = alias;
    }
    let adjustment = match item.get("annualAdjustmentBps").cloned() {
        Some(v) if !v.is_null() => int_in(&v, -9_999, 100_000)
            .ok_or("Reajuste anual inválido (annualAdjustmentBps)")?,
        _ => existing
            .as_ref()
            .and_then(|e| int_in(&e["annualAdjustmentBps"], -9_999, 100_000))
            .unwrap_or(0),
    };
    item["annualAdjustmentBps"] = json!(adjustment);
    remove_key(item, "adjustmentBps");

    // expectedAnnualReturnBps opcional (padrão 0% real, alías removidos)
    if item.get("expectedAnnualReturnBps").is_none() && item.get("expectedReturnBps").is_some() {
        let alias = item["expectedReturnBps"].clone();
        item["expectedAnnualReturnBps"] = alias;
    }
    let expected_return = match item.get("expectedAnnualReturnBps").cloned() {
        Some(v) if !v.is_null() => int_in(&v, -9_999, 100_000)
            .ok_or("Retorno esperado inválido (expectedAnnualReturnBps)")?,
        _ => existing
            .as_ref()
            .and_then(|e| int_in(&e["expectedAnnualReturnBps"], -9_999, 100_000))
            .unwrap_or(0),
    };
    item["expectedAnnualReturnBps"] = json!(expected_return);
    remove_key(item, "expectedReturnBps");

    // goalId opcional: objetivo existente; null/vazio desvincula
    match item.get("goalId").cloned() {
        Some(Value::Null) => remove_key(item, "goalId"),
        Some(Value::String(text)) => {
            let goal_id = text.trim().to_owned();
            if goal_id.is_empty() {
                remove_key(item, "goalId");
            } else if !array(state, "goals").iter().any(|g| id(g) == goal_id) {
                return Err("Objetivo não encontrado (goalId)".into());
            } else {
                item["goalId"] = json!(goal_id);
            }
        }
        Some(_) => return Err("goalId inválido no plano de educação".into()),
        None => {
            if let Some(prev) = existing.as_ref().and_then(|e| e["goalId"].as_str()).filter(|s| !s.trim().is_empty()) {
                item["goalId"] = json!(prev);
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Enriquecimento do snapshot: padrões de membros, resumos e projeções
// ---------------------------------------------------------------------------

fn asset_name(result: &Value, kind: &str, asset_id: &str) -> Option<String> {
    let collection = asset_collection_for(kind)?;
    let record = array(result, collection).iter().find(|r| id(r) == asset_id)?;
    let label = record["name"].as_str().filter(|s| !s.is_empty())
        .or_else(|| record["symbol"].as_str())
        .unwrap_or(asset_id);
    Some(label.to_owned())
}

fn avg_monthly_expense(result: &Value) -> Option<i64> {
    let as_of = result["asOf"].as_str().unwrap_or("").get(..7).unwrap_or("").to_owned();
    let mut rows: Vec<&Value> = array(result, "monthlyHistory")
        .iter()
        .filter(|h| h["month"].as_str().is_some())
        .collect();
    rows.sort_by(|a, b| a["month"].as_str().cmp(&b["month"].as_str()));
    let completed: Vec<&Value> = rows
        .iter()
        .copied()
        .filter(|h| h["month"].as_str().unwrap_or("") < as_of.as_str())
        .collect();
    let pool = if completed.is_empty() { rows } else { completed };
    let start = pool.len().saturating_sub(3);
    let pool = &pool[start..];
    if pool.is_empty() {
        return None;
    }
    let sum: i128 = pool.iter().map(|h| h["expense"].as_i64().unwrap_or(0) as i128).sum();
    if sum <= 0 {
        None
    } else {
        Some(round_div_signed(sum, pool.len() as i128) as i64)
    }
}

pub(super) fn enrich(result: &mut Value) -> Result<(), String> {
    // 7.1: padrões retrocompatíveis exibidos sem regravar o documento.
    if let Some(members) = result["members"].as_array_mut() {
        for member in members.iter_mut() {
            if !member.is_object() {
                continue;
            }
            let obj = member.as_object_mut().unwrap();
            if !obj.contains_key("relationship") {
                obj.insert("relationship".into(), Value::Null);
            }
            if !obj.contains_key("birthDate") {
                obj.insert("birthDate".into(), Value::Null);
            }
            if !obj.contains_key("isDependent") {
                obj.insert("isDependent".into(), json!(false));
            }
            if !obj.contains_key("guardianIds") || !obj["guardianIds"].is_array() {
                obj.insert("guardianIds".into(), json!([]));
            }
        }
    }

    let member_names: HashMap<String, String> = array(result, "members")
        .iter()
        .map(|m| (id(m).to_owned(), m["name"].as_str().unwrap_or("").to_owned()))
        .collect();

    // Valores BRL da carteira visível, por (kind canônico, id).
    let mut values: HashMap<(String, String), Option<i64>> = HashMap::new();
    if let Some(rows) = result["portfolio"]["rows"].as_array() {
        for row in rows {
            let kind = match row["kind"].as_str().unwrap_or("") {
                "investment" => "investment",
                "asset" => "asset",
                "account" => "account",
                _ => continue,
            };
            values.insert(
                (kind.to_owned(), id(row).to_owned()),
                row["brl"].as_i64(),
            );
        }
    }

    // 7.2: resumo sucessório consolidado (somente leitura).
    let mut plans_summary: Vec<Value> = Vec::new();
    let mut tot_estimated: i128 = 0;
    let mut tot_unvalued: i64 = 0;
    let mut tot_coverage: i128 = 0;
    let mut tot_expected_coverage: i128 = 0;
    let mut tot_premium: i128 = 0;
    let plans_snapshot: Vec<Value> = array(result, "successionPlans").to_vec();
    for plan in &plans_snapshot {
        let mut by_asset: BTreeMap<(String, String), Value> = BTreeMap::new();
        let mut by_beneficiary: BTreeMap<String, Value> = BTreeMap::new();
        let mut dist_rows: Vec<Value> = Vec::new();
        let distributions = plan["distributions"].as_array().cloned().unwrap_or_default();
        for dist in &distributions {
            let kind = dist["assetKind"].as_str().unwrap_or("").to_owned();
            let asset_id = dist["assetId"].as_str().unwrap_or("").to_owned();
            let beneficiary = dist["beneficiaryMemberId"].as_str().unwrap_or("").to_owned();
            let percent = dist["percentBps"].as_i64().unwrap_or(0);
            let value_brl = values.get(&(kind.clone(), asset_id.clone())).cloned().flatten();
            let estimated = value_brl.map(|v| round_div_signed(v as i128 * percent as i128, 10_000) as i64);
            if estimated.is_none() {
                tot_unvalued += 1;
            }
            if let Some(est) = estimated {
                tot_estimated += est as i128;
            }
            dist_rows.push(json!({
                "assetKind": kind,
                "assetId": asset_id,
                "assetName": asset_name(result, &kind, &asset_id),
                "beneficiaryMemberId": beneficiary,
                "beneficiaryName": member_names.get(&beneficiary).cloned().unwrap_or_default(),
                "percentBps": percent,
                "valueBrl": value_brl,
                "estimatedValueCents": estimated,
            }));
            let akey = (kind.clone(), asset_id.clone());
            let entry = by_asset.entry(akey).or_insert_with(|| json!({
                "assetKind": kind.clone(),
                "assetId": asset_id.clone(),
                "assetName": asset_name(result, &kind, &asset_id),
                "valueBrl": value_brl,
                "assignedPercentBps": 0,
                "remainingPercentBps": 10_000,
                "estimatedAssignedCents": 0,
                "unvaluedDistributions": 0,
            }));
            let assigned = entry["assignedPercentBps"].as_i64().unwrap_or(0) + percent;
            entry["assignedPercentBps"] = json!(assigned);
            entry["remainingPercentBps"] = json!((10_000 - assigned).max(0));
            match estimated {
                Some(est) => {
                    let cur = entry["estimatedAssignedCents"].as_i64().unwrap_or(0);
                    entry["estimatedAssignedCents"] = json!(cur.saturating_add(est));
                }
                None => {
                    let cur = entry["unvaluedDistributions"].as_i64().unwrap_or(0);
                    entry["unvaluedDistributions"] = json!(cur + 1);
                }
            }
            let bentry = by_beneficiary.entry(beneficiary.clone()).or_insert_with(|| json!({
                "memberId": beneficiary.clone(),
                "name": member_names.get(&beneficiary).cloned().unwrap_or_default(),
                "distributions": 0,
                "estimatedValueCents": 0,
                "unvaluedDistributions": 0,
            }));
            let count = bentry["distributions"].as_i64().unwrap_or(0) + 1;
            bentry["distributions"] = json!(count);
            match estimated {
                Some(est) => {
                    let cur = bentry["estimatedValueCents"].as_i64().unwrap_or(0);
                    bentry["estimatedValueCents"] = json!(cur.saturating_add(est));
                }
                None => {
                    let cur = bentry["unvaluedDistributions"].as_i64().unwrap_or(0);
                    bentry["unvaluedDistributions"] = json!(cur + 1);
                }
            }
        }
        let mut insurance_rows: Vec<Value> = Vec::new();
        let insurances = plan["insurances"].as_array().cloned().unwrap_or_default();
        for ins in &insurances {
            let beneficiary = ins["beneficiaryMemberId"].as_str().unwrap_or("").to_owned();
            let coverage = ins["coverageCents"].as_i64();
            let percent = ins["percentBps"].as_i64();
            let expected = coverage.map(|cov| match percent {
                Some(pct) => round_div_signed(cov as i128 * pct as i128, 10_000) as i64,
                None => cov,
            });
            if let Some(cov) = coverage {
                tot_coverage += cov as i128;
            }
            if let Some(exp) = expected {
                tot_expected_coverage += exp as i128;
            }
            if let Some(premium) = ins["monthlyPremiumCents"].as_i64() {
                tot_premium += premium as i128;
            }
            let mut row = json!({
                "name": ins["name"].as_str().unwrap_or(""),
                "kind": ins["kind"].as_str().unwrap_or("other"),
                "provider": ins["provider"].as_str(),
                "beneficiaryMemberId": beneficiary,
                "beneficiaryName": member_names.get(&beneficiary).cloned().unwrap_or_default(),
                "percentBps": percent,
                "coverageCents": coverage,
                "monthlyPremiumCents": ins["monthlyPremiumCents"].as_i64(),
                "expectedCoverageCents": expected,
            });
            if let Some(obj) = row.as_object_mut() {
                if ins["provider"].is_null() {
                    obj.remove("provider");
                }
            }
            insurance_rows.push(row);
        }
        plans_summary.push(json!({
            "planId": id(plan),
            "name": plan["name"].as_str().unwrap_or(""),
            "memberId": plan["memberId"].as_str(),
            "distributions": dist_rows,
            "byAsset": by_asset.into_values().collect::<Vec<_>>(),
            "byBeneficiary": by_beneficiary.into_values().collect::<Vec<_>>(),
            "insurances": insurance_rows,
        }));
    }
    result["successionSummary"] = json!({
        "disclaimer": SUCCESSION_DISCLAIMER,
        "plans": plans_summary,
        "totals": {
            "plans": array(result, "successionPlans").len(),
            "estimatedAssetsCents": tot_estimated.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
            "unvaluedDistributions": tot_unvalued,
            "totalCoverageCents": tot_coverage.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
            "totalExpectedCoverageCents": tot_expected_coverage.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
            "totalMonthlyPremiumCents": tot_premium.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        },
    });

    // 7.3: projeções de educação + impacto em objetivo/orçamento.
    let avg_expense = avg_monthly_expense(result);
    let mut edu_rows: Vec<Value> = Vec::new();
    let mut tot_today: i128 = 0;
    let mut tot_required: i128 = 0;
    let mut tot_monthly: i128 = 0;
    {
        let plans_snapshot: Vec<Value> = array(result, "educationPlans").to_vec();
        let mut projections: Vec<Value> = Vec::new();
        for plan in &plans_snapshot {
            if !plan.is_object() {
                projections.push(Value::Null);
                continue;
            }
            let mut projection = education_projection(plan);
            let first = projection["firstMonthlyCostCents"].as_i64().unwrap_or(0);
            let required = projection["requiredMonthlyCents"].as_i64().unwrap_or(0);
            tot_monthly += first as i128;
            tot_required += required as i128;
            tot_today += projection["totalTodayCents"].as_i64().unwrap_or(0) as i128;
            // Orçamento: participação no gasto mensal médio visível.
            let budget_impact = json!({
                "avgMonthlyExpenseCents": avg_expense,
                "firstMonthlyCostPercentBps": avg_expense.filter(|n| *n > 0).map(|avg| round_div_signed(first as i128 * 10_000, avg as i128) as i64),
                "requiredMonthlyPercentBps": avg_expense.filter(|n| *n > 0).map(|avg| round_div_signed(required as i128 * 10_000, avg as i128) as i64),
            });
            if let Some(obj) = projection.as_object_mut() {
                obj.insert("budgetImpact".into(), budget_impact);
            }
            // Objetivo vinculado (somente se visível na visão redigida).
            let goal_id = plan["goalId"].as_str().unwrap_or("").to_owned();
            if !goal_id.is_empty() {
                let goal = array(result, "goals").iter().find(|g| id(g) == goal_id).cloned();
                let impact = match goal {
                    Some(g) => {
                        let progress = &result["goalProgress"][&goal_id];
                        let planned = progress["plannedMonthlyBrl"].as_i64()
                            .or_else(|| g["plannedMonthlyContribution"].as_i64());
                        json!({
                            "goalId": goal_id,
                            "goalName": g["name"].as_str().unwrap_or(""),
                            "goalVisible": true,
                            "plannedMonthlyCents": planned,
                            "requiredMonthlyCents": required,
                            "gapMonthlyCents": planned.map(|p| required.saturating_sub(p)),
                            "goalCurrentBrl": progress["currentBrl"].as_i64(),
                            "goalTargetBrl": progress["correctedTargetBrl"].as_i64().or_else(|| progress["targetBrl"].as_i64()),
                            "goalBasisPoints": progress["basisPoints"].as_i64(),
                        })
                    }
                    None => json!({
                        "goalId": goal_id,
                        "goalVisible": false,
                        "plannedMonthlyCents": Value::Null,
                        "requiredMonthlyCents": required,
                        "gapMonthlyCents": Value::Null,
                    }),
                };
                if let Some(obj) = projection.as_object_mut() {
                    obj.insert("goalImpact".into(), impact);
                }
            }
            edu_rows.push(json!({
                "planId": id(plan),
                "memberId": plan["memberId"].as_str().unwrap_or(""),
                "goalId": plan["goalId"].as_str(),
                "months": projection["months"],
                "totalTodayCents": projection["totalTodayCents"],
                "firstMonthlyCostCents": first,
                "requiredMonthlyCents": required,
            }));
            projections.push(projection);
        }
        if let Some(plans) = result["educationPlans"].as_array_mut() {
            for (plan, projection) in plans.iter_mut().zip(projections) {
                if plan["expectedAnnualReturnBps"].is_null() {
                    plan["expectedAnnualReturnBps"] = json!(0);
                }
                if !projection.is_null() {
                    plan["projection"] = projection;
                }
            }
        }
    }
    result["educationSummary"] = json!({
        "plans": edu_rows,
        "totals": {
            "plans": array(result, "educationPlans").len(),
            "totalTodayCents": tot_today.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
            "requiredMonthlyCents": tot_required.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
            "firstMonthlyCostsCents": tot_monthly.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        },
        "assumptions": [
            "Custo mensal em reais de hoje no mês inicial; o reajuste anual incide a cada 12 meses, composto, como variação real sobre esse custo. O custo total de hoje é a soma das mensalidades assim ajustadas.",
            "Aporte mensal necessário é constante em reais de hoje, pago ao fim de cada mês do plano, com retorno real anual opcional (expectedAnnualReturnBps; padrão 0% real = sem retorno, quando vale ceil(total/meses))."
        ],
        "limitations": [
            "Projeção educacional determinística: não prevê reajustes reais de mensalidades, bolsas, impostos nem mudanças de instituição; não altera objetivos, orçamento ou qualquer dado real."
        ],
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> Value {
        json!({
            "members": [
                {"id": "m1", "name": "Ana"},
                {"id": "m2", "name": "Beto"},
                {"id": "m3", "name": "Clara"}
            ],
            "accounts": [{"id": "a1", "name": "Conta", "initialBalance": 50000}],
            "investments": [{"id": "inv1", "name": "Tesouro", "amount": 1000000, "date": "2026-01-01"}],
            "assets": [{"id": "house1", "kind": "asset", "name": "Casa", "amount": 50000000, "date": "2026-01-01"}],
            "goals": [{"id": "g1", "name": "Escola", "target": 1000000, "current": 0}],
            "successionPlans": [{
                "id": "sp1", "name": "Plano antigo", "notes": "notas",
                "memberId": "m1", "visibility": "joint",
                "distributions": [{"assetKind": "investment", "assetId": "inv1", "beneficiaryMemberId": "m2", "percentBps": 6000}],
                "insurances": [],
                "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z"
            }],
            "educationPlans": [{
                "id": "ed1", "memberId": "m3", "institution": "Escola Velha",
                "startDate": "2030-01-01", "endDate": "2030-12-31",
                "monthlyCostCents": 100000, "annualAdjustmentBps": 0,
                "expectedAnnualReturnBps": 0, "goalId": "g1", "visibility": "joint",
                "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z"
            }]
        })
    }

    #[test]
    fn member_defaults_and_valid_fields() {
        let st = state();
        let mut item = json!({
            "id": "m3", "name": "Clara", "relationship": "  filha ",
            "birthDate": "2015-05-20", "isDependent": true, "guardianIds": ["m1", "m2", "m1"]
        });
        normalize_member(&st, &mut item).unwrap();
        assert_eq!(item["relationship"], "filha");
        assert_eq!(item["birthDate"], "2015-05-20");
        assert_eq!(item["isDependent"], true);
        assert_eq!(item["guardianIds"], json!(["m1", "m2"]));

        let mut plain = json!({"id": "m-new", "name": "Bebê"});
        normalize_member(&st, &mut plain).unwrap();
        assert_eq!(plain["isDependent"], false);
        assert_eq!(plain["guardianIds"], json!([]));
        assert!(plain.get("relationship").is_none());
        assert!(plain.get("birthDate").is_none());
    }

    #[test]
    fn member_preserves_on_partial_edit_and_clear() {
        let mut st = state();
        st["members"][2]["relationship"] = json!("filha");
        st["members"][2]["isDependent"] = json!(true);
        st["members"][2]["guardianIds"] = json!(["m1"]);
        let mut item = json!({"id": "m3", "name": "Clara Maria"});
        normalize_member(&st, &mut item).unwrap();
        assert_eq!(item["relationship"], "filha");
        assert_eq!(item["isDependent"], true);
        assert_eq!(item["guardianIds"], json!(["m1"]));

        let mut cleared = json!({"id": "m3", "name": "Clara", "relationship": "", "birthDate": null, "guardianIds": null});
        normalize_member(&st, &mut cleared).unwrap();
        assert!(cleared.get("relationship").is_none());
        assert_eq!(cleared["guardianIds"], json!([]));
    }

    #[test]
    fn member_rejects_invalid_relationship_dates_guardians_and_cycles() {
        let st = state();
        let cases: Vec<(Value, &str)> = vec![
            (json!({"relationship": 7}), "relationship"),
            (json!({"relationship": "x".repeat(61)}), "relationship"),
            (json!({"birthDate": "20/05/2015"}), "birthDate"),
            (json!({"birthDate": "2015-02-30"}), "birthDate"),
            (json!({"birthDate": "2999-01-01"}), "birthDate"),
            (json!({"birthDate": 20150520}), "birthDate"),
            (json!({"isDependent": "sim"}), "isDependent"),
            (json!({"guardianIds": ["m3"]}), "si mesmo"),
            (json!({"guardianIds": ["m99"]}), "não encontrado"),
            (json!({"guardianIds": "m1"}), "guardianIds"),
            (json!({"guardianIds": [2]}), "guardianIds"),
        ];
        for (over, needle) in cases {
            let mut item = json!({"id": "m3", "name": "Clara"});
            for (k, v) in over.as_object().unwrap() {
                item[k] = v.clone();
            }
            let err = normalize_member(&st, &mut item).unwrap_err();
            assert!(err.contains(needle), "{err} deveria conter {needle} ({over})");
        }
        // Ciclo: m2 já tem m3 como responsável; m3 não pode ter m2.
        let mut cyc = state();
        cyc["members"][1]["guardianIds"] = json!(["m3"]);
        let mut item = json!({"id": "m3", "name": "Clara", "guardianIds": ["m2"]});
        let err = normalize_member(&cyc, &mut item).unwrap_err();
        assert!(err.contains("ciclo"), "{err}");
    }

    fn succession_base() -> Value {
        json!({
            "id": "sp-new", "name": "  Plano   familiar ", "notes": " conversar com todos ",
            "memberId": "m1",
            "distributions": [
                {"assetKind": "investment", "assetId": "inv1", "beneficiaryMemberId": "m2", "percentBps": 6000},
                {"assetKind": "investment", "assetId": "inv1", "beneficiaryMemberId": "m3", "percentBps": 4000},
                {"assetKind": "asset", "assetId": "house1", "beneficiaryMemberId": "m2", "percentBps": 10000},
                {"assetKind": "account", "assetId": "a1", "beneficiaryMemberId": "m1", "percentBps": 5000}
            ],
            "insurances": [{
                "name": " Seguro de vida ", "kind": "vida", "provider": "Seguradora X",
                "beneficiaryMemberId": "m1", "percentBps": 10000,
                "coverageCents": 50000000, "monthlyPremiumCents": 20000
            }]
        })
    }

    #[test]
    fn succession_normalizes_and_insurance_aliases() {
        let st = state();
        let mut item = succession_base();
        normalize_succession_plan(&st, &mut item).unwrap();
        assert_eq!(item["name"], "Plano familiar");
        assert_eq!(item["insurances"][0]["kind"], "life");
        assert_eq!(item["insurances"][0]["coverageCents"], 50000000);
        assert_eq!(item["distributions"].as_array().unwrap().len(), 4);
        // Edição parcial preserva distribuições/seguros gravados.
        let mut partial = json!({"id": "sp1", "name": "Plano renomeado"});
        normalize_succession_plan(&st, &mut partial).unwrap();
        assert_eq!(partial["distributions"][0]["percentBps"], 6000);
    }

    #[test]
    fn succession_rejects_percent_sums_and_references() {
        let st = state();
        let mut mutations: Vec<Box<dyn Fn(&mut Value)>> = Vec::new();
        mutations.push(Box::new(|i: &mut Value| i["distributions"][0]["percentBps"] = json!(10001)));
        mutations.push(Box::new(|i: &mut Value| i["distributions"][0]["percentBps"] = json!(0)));
        mutations.push(Box::new(|i: &mut Value| i["distributions"][1]["beneficiaryMemberId"] = json!("m2")));
        mutations.push(Box::new(|i: &mut Value| i["distributions"][0]["assetId"] = json!("nope")));
        mutations.push(Box::new(|i: &mut Value| i["distributions"][0]["beneficiaryMemberId"] = json!("nope")));
        mutations.push(Box::new(|i: &mut Value| i["insurances"][0]["beneficiaryMemberId"] = json!("nope")));
        mutations.push(Box::new(|i: &mut Value| i["insurances"][0]["percentBps"] = json!(10001)));
        mutations.push(Box::new(|i: &mut Value| i["insurances"][0]["coverageCents"] = json!(-1)));
        mutations.push(Box::new(|i: &mut Value| i["insurances"][0]["monthlyPremiumCents"] = json!(1.5)));
        mutations.push(Box::new(|i: &mut Value| i["memberId"] = json!("nope")));
        mutations.push(Box::new(|i: &mut Value| i["distributions"][0]["assetKind"] = json!("crypto")));
        for mutate in mutations {
            let mut item = succession_base();
            mutate(&mut item);
            assert!(normalize_succession_plan(&st, &mut item).is_err(), "{item}");
        }
        // Soma por ativo > 100% (6000 + 5000).
        let mut item = succession_base();
        item["distributions"][1]["percentBps"] = json!(5000);
        let err = normalize_succession_plan(&st, &mut item).unwrap_err();
        assert!(err.contains("100%"), "{err}");
    }

    fn education_base() -> Value {
        json!({
            "id": "ed-new", "memberId": "m3", "institution": " Escola  Nova ",
            "startDate": "2030-01-01", "endDate": "2031-12-31",
            "monthlyCostCents": 100000, "annualAdjustmentBps": 1000,
            "expectedAnnualReturnBps": 0, "goalId": "g1"
        })
    }

    #[test]
    fn education_normalizes_and_projects_hand_case() {
        let st = state();
        let mut item = education_base();
        normalize_education_plan(&st, &mut item).unwrap();
        assert_eq!(item["institution"], "Escola Nova");
        // 24 meses: ano 1 = 12×100000; ano 2 = 12×110000 (reajuste de 10%).
        let projection = education_projection(&item);
        assert_eq!(projection["months"], 24);
        assert_eq!(projection["totalTodayCents"], 1200000 + 1320000);
        assert_eq!(projection["firstMonthlyCostCents"], 100000);
        assert_eq!(projection["lastMonthlyCostCents"], 110000);
        // Retorno 0%: aporte necessário = ceil(total/meses) = 105000.
        assert_eq!(projection["requiredMonthlyCents"], 105000);
    }

    #[test]
    fn education_rejects_invalid_fields_and_default_return() {
        let st = state();
        let mut item = education_base();
        item.as_object_mut().unwrap().remove("expectedAnnualReturnBps");
        normalize_education_plan(&st, &mut item).unwrap();
        assert_eq!(item["expectedAnnualReturnBps"], 0);

        let cases: Vec<(Value, &str)> = vec![
            (json!({"memberId": "nope"}), "memberId"),
            (json!({"startDate": "2030-13-01"}), "startDate"),
            (json!({"endDate": "2029-12-31"}), "endDate"),
            (json!({"monthlyCostCents": 0}), "monthlyCostCents"),
            (json!({"monthlyCostCents": -100}), "monthlyCostCents"),
            (json!({"annualAdjustmentBps": 100001}), "annualAdjustmentBps"),
            (json!({"expectedAnnualReturnBps": -10000}), "expectedAnnualReturnBps"),
            (json!({"goalId": "nope"}), "goalId"),
            (json!({"institution": "x".repeat(121)}), "institution"),
        ];
        for (over, needle) in cases {
            let mut item = education_base();
            for (k, v) in over.as_object().unwrap() {
                item[k] = v.clone();
            }
            let err = normalize_education_plan(&st, &mut item).unwrap_err();
            assert!(err.contains(needle), "{err} deveria conter {needle} ({over})");
        }
        // Edição parcial preserva; goalId null desvincula.
        let st2 = state();
        let mut partial = json!({"id": "ed1", "monthlyCostCents": 120000, "goalId": null});
        normalize_education_plan(&st2, &mut partial).unwrap();
        assert_eq!(partial["memberId"], "m3");
        assert_eq!(partial["startDate"], "2030-01-01");
        assert!(partial.get("goalId").is_none());
    }

    fn exec_fixture() -> (Value, crate::family::Viewer, crate::family::Viewer, crate::family::Viewer) {
        let mut s = json!({});
        let put = |s: &mut Value, collection: &str, item: Value| {
            crate::domain::execute(s, json!({"type": "put", "collection": collection, "item": item})).unwrap();
        };
        put(&mut s, "members", json!({"id": "m1", "name": "Ana"}));
        put(&mut s, "members", json!({"id": "m2", "name": "Beto"}));
        put(&mut s, "members", json!({"id": "m3", "name": "Clara", "relationship": "filha", "birthDate": "2015-05-20", "isDependent": true, "guardianIds": ["m1"]}));
        put(&mut s, "users", json!({"id": "u1", "name": "Ana", "role": "owner", "memberId": "m1"}));
        put(&mut s, "users", json!({"id": "u2", "name": "Beto", "role": "adult", "memberId": "m2"}));
        put(&mut s, "users", json!({"id": "u4", "name": "Sem Família", "role": "adult", "memberId": "m2", "permissions": {"modules": {"family": false}}}));
        put(&mut s, "accounts", json!({"id": "a1", "name": "Conta", "initialBalance": 5000000, "memberId": "m1", "visibility": "joint"}));
        put(&mut s, "investments", json!({"id": "inv1", "name": "Tesouro", "amount": 1000000, "date": "2026-01-01", "accountId": "a1", "memberId": "m1"}));
        // `assets` não é gravável por put genérico (fluxo do patrimônio):
        // o bem entra direto no documento sintético do teste.
        s["assets"] = json!([{"id": "house1", "kind": "asset", "name": "Casa", "amount": 50000000, "date": "2026-01-01", "memberId": "m1"}]);
        put(&mut s, "goals", json!({"id": "g1", "name": "Escola", "target": 1200000, "current": 0, "memberId": "m1", "visibility": "joint", "plannedMonthlyContribution": 50000}));
        let owner = crate::family::viewer_for(&s, "u1").unwrap();
        let adult = crate::family::viewer_for(&s, "u2").unwrap();
        let no_family = crate::family::viewer_for(&s, "u4").unwrap();
        (s, owner, adult, no_family)
    }

    fn snap_ids(snap: &Value, collection: &str) -> Vec<String> {
        snap[collection]
            .as_array()
            .map(|l| l.iter().filter_map(|r| r["id"].as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    }

    #[test]
    fn family_plans_persist_summary_projection_and_protections() {
        let (mut s, owner, adult, no_family) = exec_fixture();
        let today = chrono::Local::now().date_naive();
        let start = (today + chrono::Duration::days(370)).format("%Y-%m-%d").to_string();
        let end = (today + chrono::Duration::days(370 + 335)).format("%Y-%m-%d").to_string();

        // Planos privados da Ana, conjunto do Beto e agregado do Beto.
        crate::domain::execute_as(&mut s, json!({"type": "put", "collection": "successionPlans", "item": {
            "id": "sp-priv", "name": "Privado", "notes": "segredo", "memberId": "m1", "visibility": "private",
            "distributions": [{"assetKind": "investment", "assetId": "inv1", "beneficiaryMemberId": "m2", "percentBps": 6000}],
            "insurances": [{"name": "Vida", "kind": "life", "beneficiaryMemberId": "m1", "percentBps": 5000, "coverageCents": 10000000, "monthlyPremiumCents": 1000}]
        }}), Some(&owner)).unwrap();
        crate::domain::execute_as(&mut s, json!({"type": "put", "collection": "successionPlans", "item": {
            "id": "sp-joint", "name": "Conjunto", "memberId": "m2", "visibility": "joint",
            "distributions": [{"assetKind": "asset", "assetId": "house1", "beneficiaryMemberId": "m1", "percentBps": 10000}]
        }}), Some(&adult)).unwrap();
        crate::domain::execute_as(&mut s, json!({"type": "put", "collection": "educationPlans", "item": {
            "id": "ed-priv", "memberId": "m3", "institution": "Escola", "startDate": start, "endDate": end,
            "monthlyCostCents": 100000, "annualAdjustmentBps": 0, "goalId": "g1", "visibility": "private"
        }}), Some(&owner)).unwrap();

        let owner_view = crate::domain::execute_as(&mut s.clone(), json!({"type": "snapshot"}), Some(&owner)).unwrap();
        assert_eq!(snap_ids(&owner_view, "successionPlans").len(), 2);
        assert!(owner_view["successionSummary"]["disclaimer"].as_str().unwrap().contains("não é orientação jurídica"));
        let totals = &owner_view["successionSummary"]["totals"];
        // Investimento R$ 10.000 × 60% = R$ 6.000; casa R$ 500.000 × 100%.
        assert_eq!(totals["estimatedAssetsCents"], 600000 + 50000000);
        assert_eq!(totals["totalExpectedCoverageCents"], 5000000);
        // Educação: 12 meses × R$ 1.000 = R$ 12.000; aporte 0% = R$ 1.000/mês.
        let edu = owner_view["educationPlans"].as_array().unwrap()[0].clone();
        assert_eq!(edu["projection"]["months"], 12);
        assert_eq!(edu["projection"]["totalTodayCents"], 1200000);
        assert_eq!(edu["projection"]["requiredMonthlyCents"], 100000);
        assert_eq!(edu["projection"]["goalImpact"]["plannedMonthlyCents"], 50000);
        assert_eq!(edu["projection"]["goalImpact"]["gapMonthlyCents"], 50000);

        // Adulto: privado da Ana escondido; conjunto visível.
        let adult_view = crate::domain::execute_as(&mut s.clone(), json!({"type": "snapshot"}), Some(&adult)).unwrap();
        assert_eq!(snap_ids(&adult_view, "successionPlans"), vec!["sp-joint"]);
        assert_eq!(adult_view["privacy"]["hidden"]["successionPlans"], 1);
        assert!(snap_ids(&adult_view, "educationPlans").is_empty());
        assert_eq!(adult_view["privacy"]["hidden"]["educationPlans"], 1);
        assert!(!adult_view.to_string().contains("segredo"));

        // Compartilhado somente leitura / conjunto gerenciável (sanidade).
        let err = crate::domain::execute_as(&mut s.clone(), json!({"type": "put", "collection": "successionPlans", "item": {
            "id": "sp-priv", "name": "Invasão"
        }}), Some(&adult)).unwrap_err();
        assert!(err.contains("Sem permissão"), "{err}");

        // Sem o módulo family: coleções somem e a escrita é recusada.
        let nf_view = crate::domain::execute_as(&mut s.clone(), json!({"type": "snapshot"}), Some(&no_family)).unwrap();
        assert!(snap_ids(&nf_view, "successionPlans").is_empty());
        assert!(snap_ids(&nf_view, "educationPlans").is_empty());
        let err = crate::domain::execute_as(&mut s.clone(), json!({"type": "put", "collection": "educationPlans", "item": {
            "id": "ed-x", "memberId": "m3", "startDate": start, "endDate": end, "monthlyCostCents": 1000
        }}), Some(&no_family)).unwrap_err();
        assert!(err.contains("Módulo indisponível"), "{err}");

        // Proteções de exclusão: responsável, beneficiário, filho e vínculos.
        for collection in ["members", "investments", "assets", "goals", "accounts"] {
            let target = match collection {
                "members" => "m1",
                "investments" => "inv1",
                "assets" => "house1",
                "goals" => "g1",
                _ => "a1",
            };
            let err = crate::domain::execute_as(
                &mut s.clone(),
                json!({"type": "delete", "collection": collection, "id": target}),
                Some(&owner),
            )
            .unwrap_err();
            assert!(err.contains("vínculos"), "{collection}: {err}");
        }
        // m3 é filho no plano de educação e dependente de m1.
        assert!(crate::domain::execute_as(&mut s.clone(), json!({"type": "delete", "collection": "members", "id": "m3"}), Some(&owner)).is_err());
        // Excluir o plano de educação libera o objetivo apenas se sem outros vínculos.
        crate::domain::execute_as(&mut s, json!({"type": "delete", "collection": "educationPlans", "id": "ed-priv"}), Some(&owner)).unwrap();
        assert!(s["syncTombstones"].as_array().unwrap().iter().any(|t| t["collection"] == "educationPlans"));

        // Integrante legado no snapshot ganha padrões sem regravá-lo.
        let mut raw = json!({"members": [{"id": "mx", "name": "Legado"}]});
        let snap = crate::domain::execute(&mut raw, json!({"type": "snapshot"})).unwrap();
        assert_eq!(snap["members"][0]["isDependent"], false);
        assert_eq!(snap["members"][0]["guardianIds"], json!([]));
        assert!(raw["members"][0].get("isDependent").is_none());
    }

    #[test]
    fn family_plans_merge_by_id_and_tombstone() {
        let local = json!({
            "successionPlans": [{"id": "sp1", "name": "Local", "distributions": [], "insurances": [], "updatedAt": "2026-01-02T00:00:00Z"}],
            "educationPlans": [{"id": "ed1", "memberId": "m3", "startDate": "2030-01-01", "endDate": "2030-12-31", "monthlyCostCents": 100000, "updatedAt": "2026-01-02T00:00:00Z"}]
        });
        let remote = json!({
            "successionPlans": [{"id": "sp2", "name": "Remoto", "distributions": [], "insurances": [], "updatedAt": "2026-01-01T00:00:00Z"}],
            "educationPlans": [{"id": "ed2", "memberId": "m3", "startDate": "2031-01-01", "endDate": "2031-12-31", "monthlyCostCents": 50000, "updatedAt": "2026-01-01T00:00:00Z"}]
        });
        let (merged, _report) = crate::device_sync::merge_documents(&local, &remote).unwrap();
        assert_eq!(merged["successionPlans"].as_array().unwrap().len(), 2);
        assert_eq!(merged["educationPlans"].as_array().unwrap().len(), 2);

        let tombstoned = json!({
            "successionPlans": [],
            "educationPlans": [],
            "syncTombstones": [
                {"id": "tb1", "collection": "successionPlans", "recordId": "sp1", "deletedAt": "2026-01-03T00:00:00Z", "deviceId": "d1"},
                {"id": "tb2", "collection": "educationPlans", "recordId": "ed1", "deletedAt": "2026-01-03T00:00:00Z", "deviceId": "d1"}
            ]
        });
        let (merged2, _report2) = crate::device_sync::merge_documents(&local, &tombstoned).unwrap();
        assert!(merged2["successionPlans"].as_array().unwrap().is_empty());
        assert!(merged2["educationPlans"].as_array().unwrap().is_empty());
    }
}
