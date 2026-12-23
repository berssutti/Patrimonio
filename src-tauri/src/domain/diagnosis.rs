//! Fase 1 (PLANO-LACUNAS): diagnóstico financeiro determinístico, métricas
//! do dashboard, próximos vencimentos, distribuição por classe e alertas.
//!
//! Tudo é calculado sobre o snapshot já redigido do perfil ativo (a função
//! [`enrich`] recebe `state`/`result` do `snapshot_core`, que já passou pela
//! redação de `family.rs`): nenhum dado de módulo/recurso negado ao perfil
//! entra nos cálculos, e dado ausente/fora de conversão vira `no_data`
//! (nunca uma classificação econômica enganosa).
//!
//! Limiares configuráveis vivem na coleção `diagnosisSettings` (registro
//! único `diagnosis-default` na UI). Padrões documentados:
//! - Liquidez: bom >= 3,0 meses, atenção >= 1,0 mês.
//! - Reserva de emergência: bom >= 6,0 meses, atenção >= 3,0 meses.
//! - Endividamento: bom <= 20% (/ano de renda), atenção <= 40%; serviço da
//!   dívida (parcelas em 12 meses) bom <= 15%, atenção <= 30%.
//! - Diversificação (HHI 0–10000): bom <= 2500, atenção <= 5000. A mesma
//!   escala vale para a concentração dos analíticos de investimentos
//!   (Fase 4A), cujos top 1/top 3 têm limiares próprios: top 1 bom <= 30%,
//!   atenção <= 60%; top 3 bom <= 60%, atenção <= 80%.
//! - Premissa manual de inflação (Fase 4A): campo opcional
//!   `manualInflationAnnualBps` (bps a.a.; ausente = sem premissa, nunca 0%).
//! - Poupança (média de 3 meses): bom >= 20%, atenção >= 5%.
//! - Aposentadoria (% financiado): bom >= 80%, atenção >= 50%.
//! - Imóvel (aporte planejado ÷ necessário): bom >= 100%, atenção >= 70%.
//!
//! Meses são guardados em décimos (`...MonthsX10`) e percentuais em
//! pontos-base (bps, 10000 = 100%) para manter inteiros exatos.

use super::planning;
use super::planning_advanced;
use super::{array, id, month_day, portfolio};
use chrono::{Datelike, Months, NaiveDate};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub(super) const SETTINGS_RECORD_ID: &str = "diagnosis-default";

const DEFAULTS: &[(&str, i64)] = &[
    ("liquidityGoodMonthsX10", 30),
    ("liquidityAttentionMonthsX10", 10),
    ("emergencyGoodMonthsX10", 60),
    ("emergencyAttentionMonthsX10", 30),
    ("debtGoodBps", 2000),
    ("debtAttentionBps", 4000),
    ("installmentsGoodBps", 1500),
    ("installmentsAttentionBps", 3000),
    ("diversificationGoodHhiBps", 2500),
    ("diversificationAttentionHhiBps", 5000),
    ("savingsGoodBps", 2000),
    ("savingsAttentionBps", 500),
    ("retirementGoodBps", 8000),
    ("retirementAttentionBps", 5000),
    ("homeGoodBps", 10000),
    ("homeAttentionBps", 7000),
    // Fase 4A: concentração de investimentos (top 1 / top 3 em bps da
    // carteira). O HHI reutiliza diversificationGood/AttentionHhiBps.
    ("concentrationTop1GoodBps", 3000),
    ("concentrationTop1AttentionBps", 6000),
    ("concentrationTop3GoodBps", 6000),
    ("concentrationTop3AttentionBps", 8000),
];

/// Faixa inclusiva aceita para cada limiar configurável.
fn range_for(field: &str) -> (i64, i64) {
    match field {
        f if f.contains("MonthsX10") => (0, 600),
        f if f.contains("Hhi") => (0, 10000),
        f if f.contains("concentrationTop") => (0, 10000),
        "savingsAttentionBps" => (-10000, 10000),
        _ => (0, 100000),
    }
}

/// Pares (bom, atenção) em que "bom" precisa ser >= "atenção".
const HIGHER_BETTER_PAIRS: &[(&str, &str)] = &[
    ("liquidityGoodMonthsX10", "liquidityAttentionMonthsX10"),
    ("emergencyGoodMonthsX10", "emergencyAttentionMonthsX10"),
    ("savingsGoodBps", "savingsAttentionBps"),
    ("retirementGoodBps", "retirementAttentionBps"),
    ("homeGoodBps", "homeAttentionBps"),
];
/// Pares em que "bom" precisa ser <= "atenção".
const LOWER_BETTER_PAIRS: &[(&str, &str)] = &[
    ("debtGoodBps", "debtAttentionBps"),
    ("installmentsGoodBps", "installmentsAttentionBps"),
    (
        "diversificationGoodHhiBps",
        "diversificationAttentionHhiBps",
    ),
    ("concentrationTop1GoodBps", "concentrationTop1AttentionBps"),
    ("concentrationTop3GoodBps", "concentrationTop3AttentionBps"),
];

fn int_value(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| {
        v.as_f64().and_then(|f| {
            if f.fract() == 0.0 && f >= i64::MIN as f64 && f <= i64::MAX as f64 {
                Some(f as i64)
            } else {
                None
            }
        })
    })
}

/// Valida/normaliza um registro de `diagnosisSettings` no `put`.
/// A validação usa os valores efetivos (campo informado ou padrão), então
/// um registro parcial não pode inverter bom/atenção contra o padrão.
pub(super) fn normalize_settings(item: &mut Value) -> Result<(), String> {
    if !item.is_object() {
        return Err("Configuração de diagnóstico inválida".into());
    }
    let mut effective: BTreeMap<String, i64> = DEFAULTS.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    for (field, _default) in DEFAULTS {
        if item[*field].is_null() && item.get(*field).is_some() {
            // `null` explícito volta ao padrão documentado.
            if let Some(obj) = item.as_object_mut() {
                obj.remove(*field);
            }
            continue;
        }
        if let Some(raw) = item.get(*field) {
            let n = int_value(raw)
                .ok_or_else(|| format!("Limiar de diagnóstico inválido: {field}"))?;
            let (min, max) = range_for(field);
            if !(min..=max).contains(&n) {
                return Err(format!("Limiar de diagnóstico fora do intervalo: {field}"));
            }
            item[*field] = json!(n);
            effective.insert(field.to_string(), n);
        }
    }
    for (good, attention) in HIGHER_BETTER_PAIRS {
        if effective[*good] < effective[*attention] {
            return Err(format!(
                "Limiar \"bom\" deve ser maior ou igual ao de atenção: {good}"
            ));
        }
    }
    for (good, attention) in LOWER_BETTER_PAIRS {
        if effective[*good] > effective[*attention] {
            return Err(format!(
                "Limiar \"bom\" deve ser menor ou igual ao de atenção: {good}"
            ));
        }
    }
    // Fase 4A: premissa manual de inflação anual (bps) usada para deflacionar
    // retornos quando não há série IPCA utilizável. Opcional: ausente/nulo
    // significa “sem premissa” (retorno real indisponível), nunca 0% presumido.
    if let Some(raw) = item.get("manualInflationAnnualBps").cloned() {
        match raw {
            Value::Null => {
                if let Some(obj) = item.as_object_mut() {
                    obj.remove("manualInflationAnnualBps");
                }
            }
            other => {
                let n = int_value(&other)
                    .ok_or("Premissa manual de inflação inválida (em bps ao ano)")?;
                if !(-9_999..=100_000).contains(&n) {
                    return Err(
                        "Premissa manual de inflação fora do intervalo (bps ao ano)".into(),
                    );
                }
                item["manualInflationAnnualBps"] = json!(n);
            }
        }
    }
    if let Some(raw) = item.get("retirementAssumptions").cloned() {
        match raw {
            Value::Null => {
                if let Some(obj) = item.as_object_mut() {
                    obj.remove("retirementAssumptions");
                }
            }
            other => {
                validate_retirement_assumptions(&other)?;
                item["retirementAssumptions"] = other;
            }
        }
    }
    Ok(())
}

fn validate_retirement_assumptions(v: &Value) -> Result<(), String> {
    let err = |field: &str| format!("Premissa de aposentadoria inválida: {field}");
    if !v.is_object() {
        return Err("Premissa de aposentadoria inválida".into());
    }
    let get = |field: &str| -> Result<i64, String> {
        int_value(&v[field]).ok_or_else(|| err(field))
    };
    let current_age = get("currentAge")?;
    let retirement_age = get("retirementAge")?;
    let life_expectancy = get("lifeExpectancy")?;
    let monthly_expense = get("monthlyExpense")?;
    if !(0..=120).contains(&current_age) {
        return Err(err("currentAge"));
    }
    if retirement_age <= current_age || retirement_age > 120 {
        return Err(err("retirementAge"));
    }
    if life_expectancy <= retirement_age || life_expectancy > 120 {
        return Err(err("lifeExpectancy"));
    }
    if !(0..=9_007_199_254_740_991_i64).contains(&monthly_expense) {
        return Err(err("monthlyExpense"));
    }
    for field in ["currentAmount", "monthlyContribution", "otherIncome"] {
        if !v[field].is_null() {
            let n = int_value(&v[field]).ok_or_else(|| err(field))?;
            if !(0..=9_007_199_254_740_991_i64).contains(&n) {
                return Err(err(field));
            }
        }
    }
    for field in ["annualReturnBps", "retirementReturnBps"] {
        if !v[field].is_null() {
            let n = int_value(&v[field]).ok_or_else(|| err(field))?;
            if !(-9_999..=100_000).contains(&n) {
                return Err(err(field));
            }
        }
    }
    if !v["annualInflationBps"].is_null() {
        let n = int_value(&v["annualInflationBps"]).ok_or_else(|| err("annualInflationBps"))?;
        if !(0..=100_000).contains(&n) {
            return Err(err("annualInflationBps"));
        }
    }
    Ok(())
}

struct ResolvedSettings {
    values: BTreeMap<String, i64>,
    assumptions: Option<Value>,
}

fn resolve_settings(state: &Value) -> ResolvedSettings {
    let mut values: BTreeMap<String, i64> =
        DEFAULTS.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    let mut records: Vec<&Value> = array(state, "diagnosisSettings").iter().collect();
    records.sort_by_key(|r| id(r).to_owned());
    let record = records
        .iter()
        .find(|r| id(r) == SETTINGS_RECORD_ID)
        .copied()
        .or_else(|| records.first().copied());
    let mut assumptions = None;
    if let Some(record) = record {
        for (field, _) in DEFAULTS {
            if let Some(n) = int_value(&record[*field]) {
                let (min, max) = range_for(field);
                if (min..=max).contains(&n) {
                    values.insert(field.to_string(), n);
                }
            }
        }
        if record["retirementAssumptions"].is_object() {
            assumptions = Some(record["retirementAssumptions"].clone());
        }
    }
    // Ordem bom/atenção inválida em dado gravado (ex.: merge de dispositivos)
    // volta aos padrões do par, nunca a uma comparação invertida silenciosa.
    for (good, attention) in HIGHER_BETTER_PAIRS {
        if values[*good] < values[*attention] {
            for field in [*good, *attention] {
                if let Some((_, d)) = DEFAULTS.iter().find(|(k, _)| *k == field) {
                    values.insert(field.to_string(), *d);
                }
            }
        }
    }
    for (good, attention) in LOWER_BETTER_PAIRS {
        if values[*good] > values[*attention] {
            for field in [*good, *attention] {
                if let Some((_, d)) = DEFAULTS.iter().find(|(k, _)| *k == field) {
                    values.insert(field.to_string(), *d);
                }
            }
        }
    }
    ResolvedSettings { values, assumptions }
}

impl ResolvedSettings {
    fn get(&self, field: &str) -> i64 {
        self.values.get(field).copied().unwrap_or(0)
    }
    fn to_json(&self) -> Value {
        let mut obj = Map::new();
        for (field, _) in DEFAULTS {
            obj.insert(field.to_string(), json!(self.get(field)));
        }
        Value::Object(obj)
    }
}

/// Limiares efetivos de concentração para os analíticos de investimentos
/// (Fase 4A): HHI do diagnóstico + top 1/top 3 configuráveis, com padrões
/// documentados em [`DEFAULTS`] quando o campo está ausente/inválido.
pub(super) fn investment_thresholds(state: &Value) -> Value {
    let settings = resolve_settings(state);
    json!({
        "hhiGoodBps": settings.get("diversificationGoodHhiBps"),
        "hhiAttentionBps": settings.get("diversificationAttentionHhiBps"),
        "top1GoodBps": settings.get("concentrationTop1GoodBps"),
        "top1AttentionBps": settings.get("concentrationTop1AttentionBps"),
        "top3GoodBps": settings.get("concentrationTop3GoodBps"),
        "top3AttentionBps": settings.get("concentrationTop3AttentionBps"),
    })
}

// ---------------------------------------------------------------------------
// Helpers aritméticos e de leitura do snapshot
// ---------------------------------------------------------------------------

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn round_div(num: i128, den: i128) -> i128 {
    if den == 0 {
        return 0;
    }
    let (num, den) = if den < 0 { (-num, -den) } else { (num, den) };
    let q = num / den;
    let r = (num % den).abs();
    if 2 * r >= den {
        q + num.signum()
    } else {
        q
    }
}

fn bps_of(part: i128, total: i128) -> i64 {
    if total <= 0 {
        return 0;
    }
    round_div(part.saturating_mul(10_000), total).clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

fn months_x10_of(part: i128, per_month: i128) -> i64 {
    if per_month <= 0 {
        return 0;
    }
    round_div(part.saturating_mul(10), per_month).clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

fn history_sorted(result: &Value) -> Vec<Value> {
    let mut rows: Vec<Value> = result["monthlyHistory"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    rows.sort_by(|a, b| s(a, "month").cmp(s(b, "month")));
    rows
}

/// Últimos 3 meses fechados; sem meses fechados, os últimos meses disponíveis.
fn reference_months<'a>(history: &'a [Value], as_of: &str) -> Vec<&'a Value> {
    let current_month = &as_of[..7.min(as_of.len())];
    let completed: Vec<&Value> = history
        .iter()
        .filter(|h| s(h, "month") < current_month)
        .collect();
    let pool: Vec<&Value> = if completed.is_empty() {
        history.iter().collect()
    } else {
        completed
    };
    let start = pool.len().saturating_sub(3);
    pool[start..].to_vec()
}

fn avg_monthly(history: &[Value], field: &str) -> Option<i64> {
    if history.is_empty() {
        return None;
    }
    let sum: i128 = history
        .iter()
        .map(|h| h[field].as_i64().unwrap_or(0) as i128)
        .sum();
    if sum <= 0 {
        return None;
    }
    Some(round_div(sum, history.len() as i128) as i64)
}

fn status_higher(value: i64, good: i64, attention: i64) -> &'static str {
    if value >= good {
        "good"
    } else if value >= attention {
        "attention"
    } else {
        "critical"
    }
}

fn status_lower(value: i64, good: i64, attention: i64) -> &'static str {
    if value <= good {
        "good"
    } else if value <= attention {
        "attention"
    } else {
        "critical"
    }
}

fn status_rank(status: &str) -> i32 {
    match status {
        "critical" => 3,
        "attention" => 2,
        "good" => 1,
        _ => 0,
    }
}

fn worse(a: &str, b: &str) -> String {
    if status_rank(b) > status_rank(a) {
        b.to_owned()
    } else {
        a.to_owned()
    }
}

fn dim(
    id: &str,
    label: &str,
    status: &str,
    value: Value,
    unit: &str,
    threshold: Value,
    explanation: &str,
    criterion: &str,
    details: Value,
) -> Value {
    json!({
        "id": id,
        "label": label,
        "status": status,
        "value": value,
        "unit": unit,
        "threshold": threshold,
        "explanation": explanation,
        "criterion": criterion,
        "details": details,
    })
}

fn no_data(
    id: &str,
    label: &str,
    unit: &str,
    threshold: Value,
    explanation: &str,
    criterion: &str,
    details: Value,
) -> Value {
    dim(id, label, "no_data", Value::Null, unit, threshold, explanation, criterion, details)
}

fn threshold_months(good_x10: i64, attention_x10: i64) -> Value {
    json!({"good": good_x10 as f64 / 10.0, "attention": attention_x10 as f64 / 10.0})
}

fn threshold_percent(good_bps: i64, attention_bps: i64) -> Value {
    json!({"good": good_bps as f64 / 100.0, "attention": attention_bps as f64 / 100.0})
}

fn percent_value(bps: i64) -> Value {
    json!(bps as f64 / 100.0)
}

fn goal_by_kind<'a>(result: &'a Value, kind: &str) -> Option<&'a Value> {
    let mut goals: Vec<&Value> = array(result, "goals")
        .iter()
        .filter(|g| {
            let k = s(g, "goalKind");
            (if k.is_empty() { "other" } else { k }) == kind
        })
        .collect();
    goals.sort_by(|a, b| {
        let da = if s(a, "deadline").is_empty() { "9999-12-31" } else { s(a, "deadline") };
        let db = if s(b, "deadline").is_empty() { "9999-12-31" } else { s(b, "deadline") };
        da.cmp(db).then_with(|| id(a).cmp(id(b)))
    });
    goals.first().copied()
}

fn progress_of<'a>(result: &'a Value, goal_id: &str) -> Option<&'a Value> {
    result["goalProgress"].as_object().and_then(|m| m.get(goal_id))
}

// ---------------------------------------------------------------------------
// Dimensões
// ---------------------------------------------------------------------------

struct LiquidFunds {
    positive_cash_brl: i128,
    cash_partial: bool,
    immediate_investments_brl: i128,
    unknown_liquidity_brl: i128,
    investments_partial: bool,
}

fn liquid_funds(result: &Value) -> LiquidFunds {
    let mut out = LiquidFunds {
        positive_cash_brl: 0,
        cash_partial: false,
        immediate_investments_brl: 0,
        unknown_liquidity_brl: 0,
        investments_partial: false,
    };
    for row in result["portfolio"]["rows"].as_array().cloned().unwrap_or_default() {
        match s(&row, "kind") {
            "account" => match row["brl"].as_i64() {
                Some(v) if v > 0 => out.positive_cash_brl += v as i128,
                Some(_) => {}
                None => out.cash_partial = true,
            },
            "investment" => match row["brl"].as_i64() {
                Some(v) if v >= 0 => {
                    if planning::liquidity_level(s(&row, "liquidity")) == Some(1) {
                        out.immediate_investments_brl += v as i128;
                    } else {
                        out.unknown_liquidity_brl += v as i128;
                    }
                }
                Some(_) => {}
                None => out.investments_partial = true,
            },
            _ => {}
        }
    }
    out
}

fn dim_liquidity(
    settings: &ResolvedSettings,
    avg_expense: Option<i64>,
    funds: &LiquidFunds,
) -> Value {
    let good = settings.get("liquidityGoodMonthsX10");
    let attention = settings.get("liquidityAttentionMonthsX10");
    let label = "Liquidez";
    let unit = "meses de despesas";
    let criterion = format!(
        "Caixa positivo + investimentos de liquidez imediata divididos pela despesa mensal média (últimos 3 meses fechados). Bom >= {} meses; atenção >= {} meses.",
        good as f64 / 10.0,
        attention as f64 / 10.0
    );
    let threshold = threshold_months(good, attention);
    let immediate_total = funds.positive_cash_brl + funds.immediate_investments_brl;
    let details = json!({
        "cashBrl": funds.positive_cash_brl.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        "immediateInvestmentsBrl": funds.immediate_investments_brl.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        "unknownLiquidityBrl": funds.unknown_liquidity_brl.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        "avgMonthlyExpenseBrl": avg_expense,
    });
    let Some(avg) = avg_expense.filter(|n| *n > 0) else {
        return no_data(label_id("liquidity"), label, unit, threshold,
            "Sem despesa mensal média calculável (sem despesas realizadas nos últimos meses), não há base para medir a liquidez.",
            &criterion, details);
    };
    if funds.investments_partial {
        return no_data(label_id("liquidity"), label, unit, threshold,
            "Há investimentos sem cotação em BRL; o total de liquidez imediata seria parcial e não classifica.",
            &criterion, details);
    }
    if immediate_total == 0 && funds.unknown_liquidity_brl > 0 {
        return no_data(label_id("liquidity"), label, unit, threshold,
            "Não há caixa nem investimento com liquidez imediata informada; investimentos sem liquidez informada não foram presumidos como imediatos.",
            &criterion, details);
    }
    let months_x10 = months_x10_of(immediate_total, avg as i128);
    let status = status_higher(months_x10, good, attention);
    let explanation = format!(
        "Recursos imediatos de {} para despesas médias mensais de {} equivalem a {:.1} meses de despesas.{}{}",
        money_brl(immediate_total),
        money_brl(avg as i128),
        months_x10 as f64 / 10.0,
        if funds.unknown_liquidity_brl > 0 {
            " Investimentos sem liquidez imediata informada ficaram fora do cálculo."
        } else {
            ""
        },
        if funds.cash_partial {
            " Há contas sem cotação em BRL fora do total de caixa."
        } else {
            ""
        }
    );
    dim(
        "liquidity",
        label,
        status,
        json!(months_x10 as f64 / 10.0),
        unit,
        threshold,
        &explanation,
        &criterion,
        details,
    )
}

fn label_id(s: &str) -> &'static str {
    // ids fixos das dimensões (evita literais repetidos nos ramos no_data)
    match s {
        "liquidity" => "liquidity",
        "emergency" => "emergency",
        "debt" => "debt",
        "diversification" => "diversification",
        "savings_capacity" => "savings_capacity",
        "retirement" => "retirement",
        "home" => "home",
        _ => "liquidity",
    }
}

fn money_brl(cents: i128) -> String {
    let v = cents.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
    let sign = if v < 0 { "-" } else { "" };
    let abs = (v as i128).abs();
    let reais = abs / 100;
    let cent = abs % 100;
    let digits = reais.to_string();
    let mut grouped = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    format!("{sign}R$ {grouped},{cent:02}")
}

fn dim_emergency(
    result: &Value,
    settings: &ResolvedSettings,
    avg_expense: Option<i64>,
    funds: &LiquidFunds,
) -> Value {
    let good = settings.get("emergencyGoodMonthsX10");
    let attention = settings.get("emergencyAttentionMonthsX10");
    let label = "Reserva de emergência";
    let unit = "meses de despesas";
    let criterion = format!(
        "Recursos da reserva (valor do objetivo de reserva, se houver; senão caixa positivo + liquidez imediata) divididos pela despesa mensal média. Bom >= {} meses; atenção >= {} meses.",
        good as f64 / 10.0,
        attention as f64 / 10.0
    );
    let threshold = threshold_months(good, attention);
    let goal = goal_by_kind(result, "emergency");
    let goal_progress = goal.and_then(|g| progress_of(result, id(g)));
    let (resource, goal_details): (i128, Value) = match (goal, goal_progress) {
        (Some(g), Some(p)) => (
            p["current"].as_i64().unwrap_or(0).max(0) as i128,
            json!({
                "goalId": id(g),
                "goalCurrentBrl": p["current"],
                "goalTargetBrl": p["target"],
                "goalProgressBps": p["basisPoints"],
            }),
        ),
        _ => (
            funds.positive_cash_brl + funds.immediate_investments_brl,
            json!({"goalId": Value::Null}),
        ),
    };
    let mut details = json!({
        "reserveBrl": resource.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        "avgMonthlyExpenseBrl": avg_expense,
    });
    if let Some(obj) = details.as_object_mut() {
        if let Some(g) = goal_details.as_object() {
            for (k, v) in g {
                obj.insert(k.clone(), v.clone());
            }
        }
    }
    let Some(avg) = avg_expense.filter(|n| *n > 0) else {
        return no_data("emergency", label, unit, threshold,
            "Sem despesa mensal média calculável, não há base para medir a reserva em meses de despesas.",
            &criterion, details);
    };
    if goal.is_none() && funds.investments_partial {
        return no_data("emergency", label, unit, threshold,
            "Há investimentos sem cotação em BRL; os recursos líquidos seriam parciais e não classificam a reserva.",
            &criterion, details);
    }
    let months_x10 = months_x10_of(resource, avg as i128);
    let status = status_higher(months_x10, good, attention);
    let base = if goal.is_some() {
        format!(
            "O objetivo de reserva soma {} frente a despesas médias mensais de {} ({:.1} meses).",
            money_brl(resource),
            money_brl(avg as i128),
            months_x10 as f64 / 10.0
        )
    } else {
        format!(
            "Os recursos líquidos imediatos ({} ) equivalem a {:.1} meses de despesas médias ({}).",
            money_brl(resource),
            months_x10 as f64 / 10.0,
            money_brl(avg as i128)
        )
    };
    dim(
        "emergency",
        label,
        status,
        json!(months_x10 as f64 / 10.0),
        unit,
        threshold,
        &base,
        &criterion,
        details,
    )
}

fn dim_debt(
    state: &Value,
    result: &Value,
    settings: &ResolvedSettings,
    today: NaiveDate,
    avg_income: Option<i64>,
) -> Value {
    let good = settings.get("debtGoodBps");
    let attention = settings.get("debtAttentionBps");
    let svc_good = settings.get("installmentsGoodBps");
    let svc_attention = settings.get("installmentsAttentionBps");
    let label = "Endividamento";
    let unit = "% da renda anual";
    let criterion = format!(
        "(Passivos + faturas abertas) ÷ renda anual (média dos últimos 3 meses fechados × 12; sem renda, patrimônio líquido) e parcelas dos próximos 12 meses ÷ renda anual. Bom <= {}% e parcelas <= {}%; atenção <= {}% e parcelas <= {}%.",
        good as f64 / 100.0,
        svc_good as f64 / 100.0,
        attention as f64 / 100.0,
        svc_attention as f64 / 100.0
    );
    let threshold = json!({
        "good": good as f64 / 100.0,
        "attention": attention as f64 / 100.0,
        "installmentsGood": svc_good as f64 / 100.0,
        "installmentsAttention": svc_attention as f64 / 100.0,
    });

    let liabilities = result["portfolio"]["liabilities"].as_i64().unwrap_or(0).max(0) as i128;
    let partial = result["portfolio"]["partial"].as_bool().unwrap_or(false);
    let mut open_invoices: i128 = 0;
    let mut open_count: i64 = 0;
    if let Some(invoices) = result["invoices"].as_array() {
        for inv in invoices {
            let remaining = inv["remaining"].as_i64().unwrap_or(0);
            if remaining > 0 {
                open_count += 1;
                let converted = portfolio::brl(
                    state,
                    s(inv, "accountId"),
                    s(inv, "dueDate"),
                    remaining,
                )
                .ok()
                .flatten()
                .unwrap_or(remaining);
                open_invoices += converted.max(0) as i128;
            }
        }
    }
    let debt_total = liabilities + open_invoices;

    let horizon_end = today.checked_add_months(Months::new(12)).unwrap_or(today);
    let mut installments_next12: i128 = 0;
    let mut installments_partial = false;
    let mut installments_count: i64 = 0;
    for tx in array(result, "transactions") {
        if s(tx, "kind") != "expense" || s(tx, "status") == "cancelled" {
            continue;
        }
        let is_installment = !s(tx, "purchaseId").is_empty() || !tx["installmentNumber"].is_null();
        if !is_installment {
            continue;
        }
        let Ok(date) = NaiveDate::parse_from_str(s(tx, "date"), "%Y-%m-%d") else {
            continue;
        };
        if date <= today || date > horizon_end {
            continue;
        }
        installments_count += 1;
        match tx["amountBrl"].as_i64() {
            Some(v) => installments_next12 += v.max(0) as i128,
            None => installments_partial = true,
        }
    }
    // Fase 3.3: parcelas de financiamentos/empréstimos dos próximos 12 meses
    // entram no serviço da dívida pelo cronograma calculado.
    for account in array(result, "accounts") {
        if s(account, "type") != "loan" {
            continue;
        }
        let currency = account["currency"].as_str().unwrap_or("BRL").to_owned();
        for installment in account["loanSchedule"].as_array().cloned().unwrap_or_default() {
            let due_text = s(&installment, "dueDate");
            let Ok(due) = NaiveDate::parse_from_str(due_text, "%Y-%m-%d") else {
                continue;
            };
            if due <= today || due > horizon_end {
                continue;
            }
            let amount = installment["amount"].as_i64().unwrap_or(0);
            if amount <= 0 {
                continue;
            }
            installments_count += 1;
            match portfolio::convert_amount(state, &currency, due_text, amount)
                .ok()
                .flatten()
            {
                Some(v) => installments_next12 += v.max(0) as i128,
                None => installments_partial = true,
            }
        }
    }

    let net_worth = result["summary"]["netWorth"].as_i64().unwrap_or(0) as i128;
    let (denominator, denominator_note): (Option<i128>, &str) = match avg_income.filter(|n| *n > 0) {
        Some(income) => (Some(income as i128 * 12), "renda anual média"),
        None if net_worth > 0 => (Some(net_worth), "patrimônio líquido (sem renda recente)"),
        _ => (None, ""),
    };
    let mut details = json!({
        "liabilitiesBrl": liabilities as i64,
        "openInvoicesBrl": open_invoices.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        "openInvoicesCount": open_count,
        "installmentsNext12Brl": installments_next12.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        "installmentsNext12Count": installments_count,
        "installmentsPartial": installments_partial,
        "avgMonthlyIncomeBrl": avg_income,
        "denominator": denominator_note,
    });
    if partial {
        return no_data("debt", label, unit, threshold,
            "Há posições sem cotação em BRL; passivos e patrimônio seriam parciais e não classificam o endividamento.",
            &criterion, details);
    }
    let Some(den) = denominator.filter(|n| *n > 0) else {
        if debt_total == 0 && installments_next12 == 0 && !installments_partial {
            return dim("debt", label, "good", percent_value(0), unit, threshold,
                "Nenhum passivo, fatura aberta ou parcela futura foi encontrado.",
                &criterion, details);
        }
        return no_data("debt", label, unit, threshold,
            "Sem renda recente nem patrimônio líquido positivo para relativizar as dívidas.",
            &criterion, details);
    };
    let debt_bps = bps_of(debt_total, den);
    let svc_bps = bps_of(installments_next12, den);
    if let Some(obj) = details.as_object_mut() {
        obj.insert("debtBps".into(), json!(debt_bps));
        obj.insert("installmentsBps".into(), json!(svc_bps));
    }
    let mut status = status_lower(debt_bps, good, attention).to_owned();
    if !installments_partial {
        status = worse(&status, status_lower(svc_bps, svc_good, svc_attention));
    }
    let explanation = format!(
        "Dívidas e faturas abertas somam {} ({} da {}), e as parcelas dos próximos 12 meses somam {} ({}).{}",
        money_brl(debt_total),
        format!("{:.1}%", debt_bps as f64 / 100.0),
        denominator_note,
        money_brl(installments_next12),
        format!("{:.1}%", svc_bps as f64 / 100.0),
        if installments_partial {
            " Há parcelas futuras sem conversão para BRL fora do total de parcelas."
        } else {
            ""
        }
    );
    dim("debt", label, &status, percent_value(debt_bps), unit, threshold, &explanation, &criterion, details)
}

fn hhi_bps(amounts: &[i128]) -> i64 {
    let total: i128 = amounts.iter().sum();
    if total <= 0 {
        return 0;
    }
    let squares: i128 = amounts.iter().map(|a| a * a).sum();
    round_div(squares.saturating_mul(10_000), total * total).clamp(0, 10_000) as i64
}

fn dim_diversification(result: &Value, settings: &ResolvedSettings) -> Value {
    let good = settings.get("diversificationGoodHhiBps");
    let attention = settings.get("diversificationAttentionHhiBps");
    let label = "Diversificação";
    let unit = "HHI (0–10000)";
    let criterion = format!(
        "HHI (soma dos quadrados das participações × 10000) por classe de ativo e por emissor/custódia; vale o maior dos dois. Bom <= {}; atenção <= {}.",
        good, attention
    );
    let threshold = json!({"good": good, "attention": attention});
    let rows: Vec<Value> = result["portfolio"]["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|r| s(r, "kind") == "investment")
        .collect();
    let mut by_class: BTreeMap<String, i128> = BTreeMap::new();
    let mut by_issuer: BTreeMap<String, i128> = BTreeMap::new();
    let mut partial = false;
    let mut total: i128 = 0;
    for row in &rows {
        match row["brl"].as_i64() {
            Some(v) if v > 0 => {
                total += v as i128;
                let class = {
                    let c = s(row, "assetClass").trim();
                    if c.is_empty() { "Sem classe informada".to_owned() } else { c.to_owned() }
                };
                *by_class.entry(class).or_default() += v as i128;
                let issuer_raw = s(row, "issuer");
                let issuer = if !issuer_raw.trim().is_empty() {
                    issuer_raw.trim().to_owned()
                } else if !s(row, "custodian").trim().is_empty() {
                    s(row, "custodian").trim().to_owned()
                } else if !s(row, "symbol").trim().is_empty() {
                    s(row, "symbol").trim().to_owned()
                } else {
                    id(row).to_owned()
                };
                *by_issuer.entry(issuer).or_default() += v as i128;
            }
            Some(_) => {}
            None => partial = true,
        }
    }
    let details = json!({
        "investmentsBrl": total.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        "byClass": by_class.iter().map(|(k, v)| json!({"key": k, "amountBrl": *v as i64})).collect::<Vec<_>>(),
        "byIssuer": by_issuer.iter().map(|(k, v)| json!({"key": k, "amountBrl": *v as i64})).collect::<Vec<_>>(),
    });
    if partial {
        return no_data("diversification", label, unit, threshold,
            "Há investimentos sem cotação em BRL; as participações seriam parciais e o HHI não classifica.",
            &criterion, details);
    }
    if total <= 0 {
        return no_data("diversification", label, unit, threshold,
            "Nenhum investimento com valor em BRL para medir a concentração.",
            &criterion, details);
    }
    let class_hhi = hhi_bps(&by_class.values().copied().collect::<Vec<_>>());
    let issuer_hhi = hhi_bps(&by_issuer.values().copied().collect::<Vec<_>>());
    let value = class_hhi.max(issuer_hhi);
    let mut details = details;
    if let Some(obj) = details.as_object_mut() {
        obj.insert("classHhiBps".into(), json!(class_hhi));
        obj.insert("issuerHhiBps".into(), json!(issuer_hhi));
    }
    let status = status_lower(value, good, attention);
    let concentrated = if class_hhi >= issuer_hhi { "classe de ativo" } else { "emissor/custódia" };
    let explanation = format!(
        "O maior HHI é {} ({}) entre {} classe(s) e {} emissor(es)/custódia(s).",
        value,
        concentrated,
        by_class.len(),
        by_issuer.len()
    );
    dim("diversification", label, status, json!(value), unit, threshold, &explanation, &criterion, details)
}

fn dim_savings_capacity(history: &[Value], settings: &ResolvedSettings) -> Value {
    let good = settings.get("savingsGoodBps");
    let attention = settings.get("savingsAttentionBps");
    let label = "Capacidade de poupança";
    let unit = "%";
    let criterion = format!(
        "Média das taxas de poupança mensais ((receita − despesa) ÷ receita) dos últimos 3 meses com receita realizada. Bom >= {}%; atenção >= {}%.",
        good as f64 / 100.0,
        attention as f64 / 100.0
    );
    let threshold = threshold_percent(good, attention);
    let mut rates: Vec<i64> = Vec::new();
    for h in history {
        let income = h["income"].as_i64().unwrap_or(0);
        if income <= 0 {
            continue;
        }
        let expense = h["expense"].as_i64().unwrap_or(0);
        rates.push(bps_of((income - expense) as i128, income as i128));
    }
    let details = json!({"monthsUsed": rates.len(), "monthlyRatesBps": rates});
    if rates.is_empty() {
        return no_data("savings_capacity", label, unit, threshold,
            "Nenhum mês dos últimos três (fechados) teve receita realizada para calcular a taxa de poupança.",
            &criterion, details);
    }
    let avg_bps = round_div(
        rates.iter().map(|r| *r as i128).sum(),
        rates.len() as i128,
    ) as i64;
    let status = status_higher(avg_bps, good, attention);
    let explanation = format!(
        "A taxa de poupança média de {} mês(es) é {:.1}%.",
        rates.len(),
        avg_bps as f64 / 100.0
    );
    dim("savings_capacity", label, status, percent_value(avg_bps), unit, threshold, &explanation, &criterion, details)
}

fn planner_params_from(source: &Value, defaults: &Value) -> Option<Value> {
    // Premissas só contam quando monthlyExpense foi informado explicitamente:
    // sem gasto desejado, o planejador devolveria meta zero (enganoso).
    if source["monthlyExpense"].is_null() {
        return None;
    }
    let mut params = Map::new();
    for field in [
        "currentAge",
        "retirementAge",
        "lifeExpectancy",
        "monthlyExpense",
        "otherIncome",
        "annualReturnBps",
        "retirementReturnBps",
        "annualInflationBps",
    ] {
        if let Some(n) = int_value(&source[field]) {
            params.insert(field.into(), json!(n));
        }
    }
    for field in ["currentAmount", "monthlyContribution"] {
        if let Some(n) = int_value(&source[field]) {
            params.insert(field.into(), json!(n));
        } else if let Some(n) = int_value(&defaults[field]) {
            params.insert(field.into(), json!(n));
        }
    }
    Some(Value::Object(params))
}

fn dim_retirement(
    result: &Value,
    settings: &ResolvedSettings,
    resolved: &ResolvedSettings,
) -> Value {
    let good = settings.get("retirementGoodBps");
    let attention = settings.get("retirementAttentionBps");
    let label = "Aposentadoria";
    let unit = "% financiado";
    let criterion = format!(
        "Planejador de aposentadoria (percentual financiado = projetado ÷ necessário em reais de hoje) quando houver premissas; sem premissas, progresso do objetivo de aposentadoria. Bom >= {}%; atenção >= {}%.",
        good as f64 / 100.0,
        attention as f64 / 100.0
    );
    let threshold = threshold_percent(good, attention);
    let goal = goal_by_kind(result, "retirement");
    let investments = result["summary"]["investments"].as_i64().unwrap_or(0).max(0);
    let planned_contribution = goal
        .and_then(|g| progress_of(result, id(g)))
        .and_then(|p| p["plannedMonthlyContribution"].as_i64())
        .unwrap_or(0)
        .max(0);

    let mut source: Option<Value> = None;
    let mut source_name = "";
    if let Some(assumptions) = &resolved.assumptions {
        if let Some(params) = planner_params_from(
            assumptions,
            &json!({"currentAmount": investments, "monthlyContribution": planned_contribution}),
        ) {
            source = Some(params);
            source_name = "premissas configuradas no diagnóstico";
        }
    }
    if source.is_none() {
        if let Some(g) = goal {
            if let Some(params) = planner_params_from(
                g,
                &json!({"currentAmount": investments, "monthlyContribution": planned_contribution}),
            ) {
                // No objetivo, o valor reservado é o ponto de partida natural.
                let current = progress_of(result, id(g))
                    .and_then(|p| p["current"].as_i64())
                    .unwrap_or(investments)
                    .max(0);
                let mut params = params;
                if params.get("currentAmount").is_none() {
                    params["currentAmount"] = json!(current);
                }
                source = Some(params);
                source_name = "premissas do objetivo de aposentadoria";
            }
        }
    }

    if let Some(params) = source {
        let action = json!({"type": "retirement_plan", "parameters": params});
        match planning_advanced::retirement(&action) {
            Ok(plan) => {
                let funded = plan["fundedRatioBps"].as_i64().unwrap_or(0);
                let lasts = plan["lastsThroughLifeExpectancy"].as_bool().unwrap_or(false);
                let status = status_higher(funded, good, attention);
                let details = json!({
                    "source": source_name,
                    "fundedRatioBps": funded,
                    "lastsThroughLifeExpectancy": lasts,
                    "targetTodayBrl": plan["targetToday"],
                    "projectedTodayBrl": plan["projectedToday"],
                    "requiredMonthlyContributionBrl": plan["requiredMonthlyContribution"],
                    "goalId": goal.map(id),
                });
                let explanation = format!(
                    "Com {}, o planejador aponta {:.1}% financiado{}; os recursos {} até a expectativa de vida com as premissas atuais.",
                    source_name,
                    funded as f64 / 100.0,
                    if plan["targetToday"].as_i64().unwrap_or(0) == 0 {
                        " (meta zero: sem retirada necessária nas premissas)"
                    } else {
                        ""
                    },
                    if lasts { "duram" } else { "não duram" }
                );
                return dim("retirement", label, status, percent_value(funded), unit, threshold, &explanation, &criterion, details);
            }
            Err(_) => {
                return no_data("retirement", label, unit, threshold,
                    "As premissas de aposentadoria configuradas estão incompletas ou inválidas para o planejador.",
                    &criterion, json!({"source": source_name}));
            }
        }
    }

    match goal {
        Some(g) => match progress_of(result, id(g)) {
            Some(p) => {
                let bps = p["basisPoints"].as_i64().unwrap_or(0);
                let target = p["target"].as_i64().unwrap_or(0);
                let details = json!({
                    "source": "progresso do objetivo",
                    "goalId": id(g),
                    "goalProgressBps": bps,
                    "goalCurrentBrl": p["current"],
                    "goalTargetBrl": p["target"],
                });
                if target <= 0 {
                    return no_data("retirement", label, unit, threshold,
                        "O objetivo de aposentadoria não tem meta válida para medir o progresso.",
                        &criterion, details);
                }
                let status = status_higher(bps, good, attention);
                let explanation = format!(
                    "Sem premissas completas de aposentadoria (idades/gasto), vale o progresso do objetivo: {:.1}% da meta.",
                    bps as f64 / 100.0
                );
                dim("retirement", label, status, percent_value(bps), unit, threshold, &explanation, &criterion, details)
            }
            None => no_data("retirement", label, unit, threshold,
                "Objetivo de aposentadoria sem progresso calculável.",
                &criterion, json!({"goalId": id(g)})),
        },
        None => no_data("retirement", label, unit, threshold,
            "Nenhuma premissa de aposentadoria configurada e nenhum objetivo marcado como aposentadoria.",
            &criterion, json!({"source": Value::Null})),
    }
}

fn dim_home(result: &Value, settings: &ResolvedSettings) -> Value {
    let good = settings.get("homeGoodBps");
    let attention = settings.get("homeAttentionBps");
    let label = "Compra de imóvel";
    let unit = "% do aporte necessário";
    let criterion = format!(
        "Aporte mensal planejado ÷ aporte mensal necessário do objetivo de imóvel (projeção do objetivo até o prazo). Bom >= {}%; atenção >= {}%. Alerta de compatibilidade bloqueante torna a dimensão crítica.",
        good as f64 / 100.0,
        attention as f64 / 100.0
    );
    let threshold = threshold_percent(good, attention);
    let Some(goal) = goal_by_kind(result, "home") else {
        return no_data("home", label, unit, threshold,
            "Nenhum objetivo marcado como compra de imóvel (goalKind = home).",
            &criterion, json!({"goalId": Value::Null}));
    };
    let goal_id = id(goal).to_owned();
    let Some(progress) = progress_of(result, &goal_id) else {
        return no_data("home", label, unit, threshold,
            "Objetivo de imóvel sem progresso calculável.",
            &criterion, json!({"goalId": goal_id}));
    };
    let planned = progress["plannedMonthlyContribution"].as_i64();
    let required = progress["requiredMonthlyContribution"].as_i64();
    let compat_levels: Vec<String> = result["goalInvestmentCompatibility"][&goal_id]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|c| s(c, "level").to_owned())
        .collect();
    let has_blocking = compat_levels.iter().any(|l| l == "incompatible");
    let has_attention = compat_levels.iter().any(|l| l == "attention" || l == "incompatible");
    let details = json!({
        "goalId": goal_id,
        "plannedMonthlyBrl": planned,
        "requiredMonthlyBrl": required,
        "goalProgressBps": progress["basisPoints"],
        "compatibilityBlocking": has_blocking,
        "compatibilityAttention": has_attention,
    });
    let Some(planned_cents) = planned else {
        return no_data("home", label, unit, threshold,
            "O objetivo de imóvel não tem aporte mensal planejado informado; sem ele não há comparação com o necessário.",
            &criterion, details);
    };
    let Some(required_cents) = required.filter(|n| *n > 0) else {
        if progress["requiredMonthlyContribution"].as_i64() == Some(0) {
            let mut status = "good";
            if has_blocking {
                status = "critical";
            } else if has_attention {
                status = "attention";
            }
            return dim("home", label, status, percent_value(10_000), unit, threshold,
                "O aporte necessário calculado é zero (meta já coberta pelo valor atual nas premissas do objetivo).",
                &criterion, details);
        }
        return no_data("home", label, unit, threshold,
            "Sem prazo/meta válidos no objetivo de imóvel, o aporte necessário não pôde ser calculado.",
            &criterion, details);
    };
    let ratio_bps = bps_of(planned_cents.max(0) as i128, required_cents as i128);
    let mut details = details;
    if let Some(obj) = details.as_object_mut() {
        obj.insert("plannedVsRequiredBps".into(), json!(ratio_bps));
    }
    let mut status = status_higher(ratio_bps, good, attention).to_owned();
    if has_blocking {
        status = "critical".to_owned();
    } else if has_attention && status == "good" {
        status = "attention".to_owned();
    }
    let explanation = format!(
        "Aporte planejado de {} contra {} necessário por mês ({:.1}%).{}",
        money_brl(planned_cents.max(0) as i128),
        money_brl(required_cents as i128),
        ratio_bps as f64 / 100.0,
        if has_blocking {
            " Há investimento vinculado incompatível com o prazo do objetivo."
        } else if has_attention {
            " Há investimento vinculado em atenção de compatibilidade."
        } else {
            ""
        }
    );
    dim("home", label, &status, percent_value(ratio_bps), unit, threshold, &explanation, &criterion, details)
}

// ---------------------------------------------------------------------------
// Métricas do dashboard
// ---------------------------------------------------------------------------

fn money_metric(value: Option<i64>, previous: Option<i64>, reason: Option<&str>) -> Value {
    let variation = match (value, previous) {
        (Some(current), Some(prev)) => {
            let delta = current.saturating_sub(prev);
            let percent_bps = if prev != 0 {
                Some(bps_of(delta as i128, (prev as i128).abs()))
            } else {
                None
            };
            json!({
                "kind": "percent",
                "percentBps": percent_bps,
                "percent": percent_bps.map(|bps| bps as f64 / 100.0),
                "deltaCents": delta,
            })
        }
        _ => Value::Null,
    };
    json!({
        "value": value,
        "previousValue": previous,
        "variation": variation,
        "available": value.is_some(),
        "reason": reason,
    })
}

fn rate_metric(value_bps: Option<i64>, previous_bps: Option<i64>, reason: Option<&str>) -> Value {
    let variation = match (value_bps, previous_bps) {
        (Some(current), Some(prev)) => json!({
            "kind": "percentage_points",
            "changeBps": current.saturating_sub(prev),
            "changePoints": current.saturating_sub(prev) as f64 / 100.0,
        }),
        _ => Value::Null,
    };
    json!({
        "valueBps": value_bps,
        "previousValueBps": previous_bps,
        "variation": variation,
        "available": value_bps.is_some(),
        "reason": reason,
    })
}

fn previous_month_key(month: &str) -> String {
    let first = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d");
    match first {
        Ok(d) => d
            .checked_sub_months(Months::new(1))
            .map(|x| format!("{:04}-{:02}", x.year(), x.month()))
            .unwrap_or_default(),
        Err(_) => String::new(),
    }
}

fn dashboard_metrics(result: &Value, history: &[Value]) -> Value {
    let as_of = s(result, "asOf");
    let month = if as_of.len() >= 7 { &as_of[..7] } else { "" }.to_owned();
    let prev_key = previous_month_key(&month);
    let current = history.iter().find(|h| s(h, "month") == month);
    let previous = history.iter().find(|h| s(h, "month") == prev_key);
    let portfolio = &result["portfolio"];
    let partial_position = portfolio["partial"].as_bool().unwrap_or(false);

    let position_value = |key: &str| -> Option<i64> {
        if key == "netWorth" {
            portfolio[key].as_i64()
        } else if partial_position {
            None
        } else {
            portfolio[key].as_i64()
        }
    };
    let previous_position = |entry: Option<&Value>, key: &str| -> Option<i64> {
        let entry = entry?;
        if key != "netWorth" && entry["partial"].as_bool().unwrap_or(false) {
            return None;
        }
        entry[key].as_i64()
    };

    let income = current.map(|h| h["income"].as_i64().unwrap_or(0)).unwrap_or(0);
    let expense = current.map(|h| h["expense"].as_i64().unwrap_or(0)).unwrap_or(0);
    let prev_income = previous.and_then(|h| h["income"].as_i64());
    let prev_expense = previous.and_then(|h| h["expense"].as_i64());
    let rate_bps = |inc: i64, exp: i64| -> Option<i64> {
        if inc > 0 {
            Some(bps_of((inc - exp) as i128, inc as i128))
        } else {
            None
        }
    };
    let savings_rate = rate_bps(income, expense);
    let prev_savings_rate = match (prev_income, prev_expense) {
        (Some(i), Some(e)) if i > 0 => rate_bps(i, e),
        _ => None,
    };
    let no_previous = "Sem registro no mês anterior; variação indisponível.";
    let partial_reason = "Posição parcial por falta de cotação em BRL.";

    json!({
        "month": month,
        "previousMonth": prev_key,
        "partial": partial_position
            || result["summary"]["flowPartial"].as_bool().unwrap_or(false)
            || current.map(|h| h["partial"].as_bool().unwrap_or(false)).unwrap_or(false),
        "rounding": "Valores em centavos BRL; percentuais e taxas arredondados para 0,1 ponto (bps inteiro). Variação da taxa de poupança em pontos percentuais, nunca em %.",
        "metrics": {
            "netWorth": money_metric(
                position_value("netWorth"),
                previous_position(previous, "netWorth"),
                if previous.is_none() { Some(no_previous) } else { None },
            ),
            "investments": money_metric(
                position_value("investments"),
                previous_position(previous, "investments"),
                if partial_position {
                    Some(partial_reason)
                } else if previous.is_none() {
                    Some(no_previous)
                } else {
                    None
                },
            ),
            "availableBalance": money_metric(
                position_value("cash"),
                previous_position(previous, "cash"),
                if partial_position {
                    Some(partial_reason)
                } else if previous.is_none() {
                    Some(no_previous)
                } else {
                    None
                },
            ),
            "income": money_metric(Some(income), prev_income, if previous.is_none() { Some(no_previous) } else { None }),
            "expense": money_metric(Some(expense), prev_expense, if previous.is_none() { Some(no_previous) } else { None }),
            "savings": money_metric(
                Some(income.saturating_sub(expense)),
                match (prev_income, prev_expense) {
                    (Some(i), Some(e)) => Some(i.saturating_sub(e)),
                    _ => None,
                },
                if previous.is_none() { Some(no_previous) } else { None },
            ),
            "savingsRate": rate_metric(
                savings_rate,
                prev_savings_rate,
                if savings_rate.is_none() {
                    Some("Sem receita realizada no mês para calcular a taxa de poupança.")
                } else if prev_savings_rate.is_none() {
                    Some(no_previous)
                } else {
                    None
                },
            ),
        },
    })
}

// ---------------------------------------------------------------------------
// Próximos vencimentos, distribuição e alertas
// ---------------------------------------------------------------------------

fn account_currency<'a>(result: &'a Value, account_id: &str) -> &'a str {
    array(result, "accounts")
        .iter()
        .find(|a| id(a) == account_id)
        .map(|a| a["currency"].as_str().unwrap_or("BRL"))
        .unwrap_or("BRL")
}

fn upcoming_bills(state: &Value, result: &Value, today: NaiveDate) -> Vec<Value> {
    let mut items: Vec<Value> = Vec::new();
    let today_text = today.to_string();

    for tx in array(result, "transactions") {
        if s(tx, "kind") != "expense" || s(tx, "status") == "cancelled" {
            continue;
        }
        let date_text = s(tx, "date");
        if date_text < today_text.as_str() {
            continue;
        }
        if s(tx, "status") != "planned" && date_text == today_text.as_str() {
            // Despesa realizada hoje não é vencimento futuro; parcelas
            // futuras realizadas também entram pela data >= hoje acima,
            // então mantemos apenas realizadas estritamente futuras.
            if s(tx, "status") == "realized" {
                continue;
            }
        }
        let is_installment = !s(tx, "purchaseId").is_empty() || !tx["installmentNumber"].is_null();
        let kind = if is_installment { "installment" } else { "planned_expense" };
        let currency = account_currency(result, s(tx, "accountId")).to_owned();
        let amount_brl = tx["amountBrl"].as_i64();
        items.push(json!({
            "id": format!("tx:{}", id(tx)),
            "date": date_text,
            "kind": kind,
            "title": if s(tx, "description").is_empty() { "Despesa prevista" } else { s(tx, "description") },
            "amountCents": tx["amount"].as_i64().unwrap_or(0),
            "amountBrl": amount_brl,
            "currency": currency,
            "partial": amount_brl.is_none(),
            "overdue": false,
        }));
    }

    for inv in result["invoices"].as_array().cloned().unwrap_or_default() {
        let remaining = inv["remaining"].as_i64().unwrap_or(0);
        if remaining <= 0 {
            continue;
        }
        let due = s(&inv, "dueDate").to_owned();
        let card_name = array(result, "cards")
            .iter()
            .find(|c| id(c) == s(&inv, "cardId"))
            .map(|c| s(c, "name"))
            .filter(|n| !n.is_empty())
            .unwrap_or("Fatura do cartão");
        let currency = account_currency(result, s(&inv, "accountId")).to_owned();
        let converted = portfolio::brl(state, s(&inv, "accountId"), &due, remaining)
            .ok()
            .flatten();
        items.push(json!({
            "id": format!("invoice:{}", s(&inv, "key")),
            "date": due,
            "kind": "invoice",
            "title": card_name,
            "amountCents": remaining,
            "amountBrl": converted,
            "currency": currency,
            "partial": converted.is_none() && currency != "BRL",
            "overdue": due < today_text,
        }));
    }

    // Recorrências projetadas nos próximos 12 meses (sem duplicar lançamentos
    // já gerados para a mesma data).
    let horizon_end = today.checked_add_months(Months::new(12)).unwrap_or(today);
    let generated: Vec<(String, String)> = array(result, "transactions")
        .iter()
        .filter(|t| s(t, "status") != "cancelled")
        .map(|t| (s(t, "recurrenceId").to_owned(), s(t, "date").to_owned()))
        .collect();
    for rec in array(result, "recurrences") {
        if s(rec, "kind") != "expense" && s(rec, "kind") != "income" {
            continue;
        }
        let Ok(start) = NaiveDate::parse_from_str(s(rec, "date"), "%Y-%m-%d") else {
            continue;
        };
        let anchor = (rec["anchorDay"].as_u64().unwrap_or(start.day() as u64) as u32).max(1);
        let mut date = start;
        let mut guard = 0;
        while date <= horizon_end && guard < 600 {
            guard += 1;
            let date_text = date.to_string();
            if date >= today
                && !generated.iter().any(|(rid, d)| rid == id(rec) && d == &date_text)
            {
                let currency = account_currency(result, s(rec, "accountId")).to_owned();
                let amount = rec["amount"].as_i64().unwrap_or(0);
                let amount_brl = if currency == "BRL" {
                    Some(amount)
                } else {
                    portfolio::brl(state, s(rec, "accountId"), &date_text, amount)
                        .ok()
                        .flatten()
                };
                items.push(json!({
                    "id": format!("recurrence:{}:{}", id(rec), date_text),
                    "date": date_text,
                    "kind": "recurrence",
                    "title": if s(rec, "description").is_empty() { "Recorrência" } else { s(rec, "description") },
                    "amountCents": amount,
                    "amountBrl": amount_brl,
                    "currency": currency,
                    "partial": amount_brl.is_none(),
                    "overdue": false,
                }));
            }
            date = match s(rec, "frequency") {
                "weekly" => match date.checked_add_days(chrono::Days::new(7)) {
                    Some(d) => d,
                    None => break,
                },
                "annual" => match date.checked_add_months(Months::new(12)) {
                    Some(d) => month_day(d, anchor),
                    None => break,
                },
                _ => match date.checked_add_months(Months::new(1)) {
                    Some(d) => month_day(d, anchor),
                    None => break,
                },
            };
        }
    }

    for row in result["portfolio"]["rows"].as_array().cloned().unwrap_or_default() {
        if s(&row, "kind") != "liability" || row["excludedFromTotals"] == true {
            // Passivo manual vinculado a financiamento (Fase 3.3) não gera
            // vencimento próprio: valem as parcelas do cronograma abaixo.
            continue;
        }
        let due = s(&row, "dueDate");
        if NaiveDate::parse_from_str(due, "%Y-%m-%d").is_err() {
            continue;
        }
        let amount_brl = row["brl"].as_i64().map(|v| v.abs());
        items.push(json!({
            "id": format!("liability:{}", id(&row)),
            "date": due,
            "kind": "liability",
            "title": if s(&row, "name").is_empty() { "Dívida" } else { s(&row, "name") },
            "amountCents": row["amount"].as_i64().unwrap_or(0).abs(),
            "amountBrl": amount_brl,
            "currency": row["currency"].as_str().unwrap_or("BRL"),
            "partial": amount_brl.is_none(),
            "overdue": due < today_text.as_str(),
        }));
    }

    // Fase 3.3: parcelas previstas de financiamentos/empréstimos nos próximos
    // 12 meses, a partir do cronograma calculado no snapshot (`loanSchedule`).
    for account in array(result, "accounts") {
        if s(account, "type") != "loan" {
            continue;
        }
        let currency = account["currency"].as_str().unwrap_or("BRL").to_owned();
        let title = if s(account, "name").is_empty() {
            "Financiamento/empréstimo"
        } else {
            s(account, "name")
        };
        for installment in account["loanSchedule"].as_array().cloned().unwrap_or_default() {
            let due_text = s(&installment, "dueDate").to_owned();
            let Ok(due) = NaiveDate::parse_from_str(&due_text, "%Y-%m-%d") else {
                continue;
            };
            if due < today || due > horizon_end {
                continue;
            }
            let amount = installment["amount"].as_i64().unwrap_or(0);
            if amount <= 0 {
                continue;
            }
            let amount_brl =
                portfolio::convert_amount(state, &currency, &due_text, amount)
                    .ok()
                    .flatten();
            items.push(json!({
                "id": format!("loan:{}:{}", id(account), installment["number"].as_i64().unwrap_or(0)),
                "date": due_text,
                "kind": "loan_installment",
                "title": title,
                "amountCents": amount,
                "amountBrl": amount_brl,
                "currency": currency,
                "partial": amount_brl.is_none() && currency != "BRL",
                "overdue": false,
            }));
        }
    }

    items.sort_by(|a, b| {
        s(a, "date")
            .cmp(s(b, "date"))
            .then_with(|| s(a, "kind").cmp(s(b, "kind")))
            .then_with(|| s(a, "id").cmp(s(b, "id")))
    });
    items
}

fn investment_distribution_by(
    result: &Value,
    source_field: &str,
    output_key: &str,
    fallback: &str,
) -> Vec<Value> {
    let mut groups: BTreeMap<String, (i128, i64, bool)> = BTreeMap::new();
    let mut total: i128 = 0;
    for row in result["portfolio"]["rows"].as_array().cloned().unwrap_or_default() {
        if s(&row, "kind") != "investment" {
            continue;
        }
        let class = {
            let c = s(&row, source_field).trim();
            if c.is_empty() { fallback.to_owned() } else { c.to_owned() }
        };
        let entry = groups.entry(class).or_insert((0, 0, false));
        entry.1 += 1;
        match row["brl"].as_i64() {
            Some(v) => {
                entry.0 += v.max(0) as i128;
                total += v.max(0) as i128;
            }
            None => entry.2 = true,
        }
    }
    let mut rows: Vec<Value> = groups
        .into_iter()
        .map(|(class, (amount, count, partial))| {
            let share = if total > 0 {
                bps_of(amount, total)
            } else {
                0
            };
            let mut obj = serde_json::Map::new();
            obj.insert(
                output_key.into(),
                Value::String(class),
            );
            obj.insert(
                "amountBrl".into(),
                if partial && amount == 0 {
                    Value::Null
                } else {
                    json!(amount as i64)
                },
            );
            obj.insert("shareBps".into(), json!(share));
            obj.insert("count".into(), json!(count));
            obj.insert("partial".into(), json!(partial));
            Value::Object(obj)
        })
        .collect();
    rows.sort_by(|a, b| {
        let av = a["amountBrl"].as_i64().unwrap_or(0);
        let bv = b["amountBrl"].as_i64().unwrap_or(0);
        bv.cmp(&av)
            .then_with(|| s(a, output_key).cmp(s(b, output_key)))
    });
    rows
}

fn investment_distribution(result: &Value) -> Vec<Value> {
    investment_distribution_by(result, "assetClass", "assetClass", "Sem classe informada")
}

/// Fase 4.5: distribuição por `geography` (padrão retrocompatível para
/// registro antigo sem o campo: grupo explícito "Não informado").
fn investment_distribution_geography(result: &Value) -> Vec<Value> {
    investment_distribution_by(result, "geography", "geography", "Não informado")
}

fn dashboard_alerts(result: &Value, diagnosis: &Value, metrics: &Value, today: NaiveDate) -> Vec<Value> {
    let mut alerts: Vec<Value> = Vec::new();
    for dimension in diagnosis["dimensions"].as_array().cloned().unwrap_or_default() {
        match s(&dimension, "status") {
            "critical" => alerts.push(json!({
                "id": format!("diagnosis:{}", s(&dimension, "id")),
                "kind": "diagnosis",
                "severity": "critical",
                "title": s(&dimension, "label"),
                "message": dimension["explanation"],
                "dimensionId": s(&dimension, "id"),
            })),
            "attention" => alerts.push(json!({
                "id": format!("diagnosis:{}", s(&dimension, "id")),
                "kind": "diagnosis",
                "severity": "warning",
                "title": s(&dimension, "label"),
                "message": dimension["explanation"],
                "dimensionId": s(&dimension, "id"),
            })),
            _ => {}
        }
    }

    let month = s(metrics, "month");
    let category_name = |category_id: &str| -> String {
        array(result, "categories")
            .iter()
            .find(|c| id(c) == category_id)
            .map(|c| s(c, "name").to_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Sem categoria".to_owned())
    };
    if let Some(rows) = result["budgetReport"]["rows"].as_array() {
        for row in rows {
            if s(row, "month") != month || s(row, "kind") != "expense" || row["overBudget"] != true {
                continue;
            }
            let planned = row["planned"].as_i64().unwrap_or(0);
            let actual = row["actual"].as_i64().unwrap_or(0);
            let budget_key = row["budgetId"]
                .as_str()
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{}:{}", s(row, "categoryId"), s(row, "month")));
            alerts.push(json!({
                "id": format!("budget:{}", budget_key),
                "kind": "budget_over",
                "severity": "warning",
                "title": "Orçamento excedido",
                "message": format!("{}: realizado de {} contra {} planejado.", category_name(s(row, "categoryId")), money_brl(actual as i128), money_brl(planned as i128)),
                "categoryId": s(row, "categoryId"),
                "budgetId": row["budgetId"],
                "month": s(row, "month"),
                "entityKind": "budget",
                "entityId": budget_key,
                "amountCents": (actual - planned).max(0),
            }));
        }
    }

    let goal_name = |goal_id: &str| -> Option<String> {
        array(result, "goals")
            .iter()
            .find(|g| id(g) == goal_id)
            .map(|g| s(g, "name").to_owned())
            .filter(|n| !n.is_empty())
    };
    if let Some(progress) = result["goalProgress"].as_object() {
        for (goal_id, value) in progress {
            let below = value["projection"]["reachesTarget"] == false;
            let compat = result["goalInvestmentCompatibility"][goal_id]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let incompatible = compat.iter().any(|c| s(c, "level") == "incompatible");
            let attention = compat.iter().any(|c| s(c, "level") == "attention");
            if !below && !incompatible && !attention {
                continue;
            }
            let Some(name) = goal_name(goal_id) else {
                continue;
            };
            alerts.push(json!({
                "id": format!("goal:{}", goal_id),
                "kind": "goal_attention",
                "severity": if incompatible { "critical" } else { "warning" },
                "title": "Meta em atenção",
                "message": format!("{}: {}{}{}", name,
                    if below { "projeção não atinge a meta com as premissas atuais" } else { "" },
                    if below && (attention || incompatible) { "; " } else { "" },
                    if incompatible { "investimento vinculado incompatível" } else if attention { "investimento vinculado em atenção" } else { "" }),
                "goalId": goal_id,
                "entityKind": "goal",
                "entityId": goal_id,
            }));
        }
    }

    let today_text = today.to_string();
    let mut open_count = 0i64;
    let mut overdue = false;
    let mut open_amount_brl: i128 = 0;
    let mut open_keys: Vec<String> = Vec::new();
    for invoice in result["invoices"].as_array().cloned().unwrap_or_default() {
        let remaining = invoice["remaining"].as_i64().unwrap_or(0);
        if remaining > 0 {
            open_count += 1;
            if !s(&invoice, "key").is_empty() {
                open_keys.push(s(&invoice, "key").to_owned());
            }
            open_amount_brl += None::<i64>
                .map(|_| 0i128)
                .unwrap_or(remaining as i128);
            if s(&invoice, "dueDate") < today_text.as_str() {
                overdue = true;
            }
        }
    }
    if open_count > 0 {
        // Agregado único com chave estável (compatibilidade): as chaves
        // das faturas visíveis acompanham para navegação direta.
        let first_key = open_keys.first().cloned().unwrap_or_default();
        alerts.push(json!({
            "id": "invoices:open",
            "kind": "invoice_open",
            "severity": if overdue { "critical" } else { "warning" },
            "title": if overdue { "Fatura vencida em aberto" } else { "Faturas em aberto" },
            "message": format!("{} fatura(s) em aberto somam {} (moeda das contas dos cartões).", open_count, money_brl(open_amount_brl)),
            "count": open_count,
            "invoiceKey": first_key.clone(),
            "invoiceKeys": open_keys,
            "entityKind": "invoice",
            "entityId": first_key,
            "amountCents": open_amount_brl.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
        }));
    }

    alerts.sort_by(|a, b| {
        let rank = |v: &Value| if s(v, "severity") == "critical" { 0 } else { 1 };
        rank(a).cmp(&rank(b)).then_with(|| s(a, "id").cmp(s(b, "id")))
    });
    alerts
}

// ---------------------------------------------------------------------------
// Ponto de entrada do snapshot
// ---------------------------------------------------------------------------

pub(super) fn enrich(state: &Value, result: &mut Value) -> Result<(), String> {
    let as_of_text = s(result, "asOf").to_owned();
    let today = NaiveDate::parse_from_str(&as_of_text, "%Y-%m-%d")
        .unwrap_or_else(|_| chrono::Local::now().date_naive());
    let settings = resolve_settings(state);
    let history = history_sorted(result);
    let reference = reference_months(&history, &as_of_text);
    let reference_owned: Vec<Value> = reference.iter().map(|h| (*h).clone()).collect();
    let avg_expense = avg_monthly(&reference_owned, "expense");
    let avg_income = avg_monthly(&reference_owned, "income");
    let funds = liquid_funds(result);

    let dimensions = vec![
        dim_liquidity(&settings, avg_expense, &funds),
        dim_emergency(result, &settings, avg_expense, &funds),
        dim_debt(state, result, &settings, today, avg_income),
        dim_diversification(result, &settings),
        dim_savings_capacity(&reference_owned, &settings),
        dim_retirement(result, &settings, &settings),
        dim_home(result, &settings),
    ];
    let count = |status: &str| dimensions.iter().filter(|d| s(d, "status") == status).count();
    let overall = if count("critical") > 0 {
        "critical"
    } else if count("attention") > 0 {
        "attention"
    } else if count("good") > 0 {
        "good"
    } else {
        "no_data"
    };
    let diagnosis = json!({
        "asOf": as_of_text,
        "settings": settings.to_json(),
        "dimensions": dimensions,
        "summary": {
            "good": count("good"),
            "attention": count("attention"),
            "critical": count("critical"),
            "noData": count("no_data"),
            "overall": overall,
        },
    });

    let metrics = dashboard_metrics(result, &history_owned(&history));
    let upcoming = upcoming_bills(state, result, today);
    let distribution = investment_distribution(result);
    let geography_distribution = investment_distribution_geography(result);
    let alerts = dashboard_alerts(result, &diagnosis, &metrics, today);

    result["diagnosis"] = diagnosis;
    result["dashboardMetrics"] = metrics;
    result["upcomingBills"] = json!(upcoming);
    result["investmentDistributionByClass"] = json!(distribution);
    result["investmentDistributionByGeography"] = json!(geography_distribution);
    result["dashboardAlerts"] = json!(alerts);
    Ok(())
}

fn history_owned(history: &[Value]) -> Vec<Value> {
    history.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::execute;

    fn past_date(months_ago: i64) -> String {
        let today = chrono::Local::now().date_naive();
        today
            .checked_sub_months(Months::new(months_ago as u32))
            .unwrap()
            .to_string()
    }

    fn past_month_day(months_ago: i64, day: u32) -> String {
        let today = chrono::Local::now().date_naive().with_day(1).unwrap();
        let base = today.checked_sub_months(Months::new(months_ago as u32)).unwrap();
        base.with_day(day.min(28)).unwrap().to_string()
    }

    fn future_date(months_ahead: i64) -> String {
        let today = chrono::Local::now().date_naive();
        today
            .checked_add_months(Months::new(months_ahead as u32))
            .unwrap()
            .to_string()
    }

    fn put(state: &mut Value, collection: &str, item: Value) -> Value {
        execute(state, json!({"type": "put", "collection": collection, "item": item})).unwrap()
    }

    fn snapshot(state: &mut Value) -> Value {
        execute(state, json!({"type": "snapshot"})).unwrap()
    }

    fn dim_of<'a>(snap: &'a Value, dimension_id: &str) -> &'a Value {
        snap["diagnosis"]["dimensions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["id"] == dimension_id)
            .unwrap()
    }

    /// Base: conta BRL, salário/despesa mensais nos últimos meses fechados.
    fn base_state() -> Value {
        let mut state = json!({});
        put(&mut state, "accounts", json!({"id":"a","initialBalance":0,"currency":"BRL"}));
        put(&mut state, "categories", json!({"id":"inc","kind":"income","name":"Salário"}));
        put(&mut state, "categories", json!({"id":"exp","kind":"expense","name":"Despesa"}));
        put(&mut state, "members", json!({"id":"m1","name":"Ana"}));
        for months_ago in [3, 2, 1] {
            put(&mut state, "transactions", json!({"id":format!("inc-{months_ago}"),"kind":"income","accountId":"a","amount":300000,"date":past_month_day(months_ago, 5),"categoryId":"inc"}));
            put(&mut state, "transactions", json!({"id":format!("exp-{months_ago}"),"kind":"expense","accountId":"a","amount":100000,"date":past_month_day(months_ago, 10),"categoryId":"exp"}));
        }
        state
    }

    #[test]
    fn liquidity_and_emergency_good_with_cash_and_daily_investment() {
        let mut state = base_state();
        put(&mut state, "investments", json!({"id":"inv1","name":"Tesouro","symbol":"T1","assetClass":"Renda fixa","issuer":"Tesouro","currency":"BRL","amount":600000,"date":past_date(3),"accountId":"a","liquidity":"diária"}));
        let snap = snapshot(&mut state);
        // caixa: 3×200000 = 600000; imediato: +600000; despesa média 100000
        assert_eq!(dim_of(&snap, "liquidity")["status"], "good");
        assert_eq!(dim_of(&snap, "liquidity")["value"], json!(12.0));
        assert_eq!(dim_of(&snap, "emergency")["status"], "good");
        assert_eq!(dim_of(&snap, "emergency")["details"]["reserveBrl"], json!(1200000));
    }

    #[test]
    fn liquidity_attention_and_critical_by_cash_level() {
        let mut state = base_state();
        // reduz caixa com despesa extra antiga: caixa ≈ 100000 (1 mês)
        put(&mut state, "transactions", json!({"id":"extra","kind":"expense","accountId":"a","amount":500000,"date":past_month_day(1, 20),"categoryId":"exp"}));
        let snap = snapshot(&mut state);
        // despesa média agora (100000+100000+600000)/3 ≈ 266667; caixa 100000 -> 0,4 mês
        assert_eq!(dim_of(&snap, "liquidity")["status"], "critical");
        assert_eq!(dim_of(&snap, "emergency")["status"], "critical");
    }

    #[test]
    fn no_data_without_expenses_or_income_history() {
        let mut state = json!({});
        put(&mut state, "accounts", json!({"id":"a","initialBalance":500000,"currency":"BRL"}));
        let snap = snapshot(&mut state);
        assert_eq!(dim_of(&snap, "liquidity")["status"], "no_data");
        assert_eq!(dim_of(&snap, "emergency")["status"], "no_data");
        assert_eq!(dim_of(&snap, "savings_capacity")["status"], "no_data");
        assert_eq!(dim_of(&snap, "diversification")["status"], "no_data");
        assert_eq!(dim_of(&snap, "retirement")["status"], "no_data");
        assert_eq!(dim_of(&snap, "home")["status"], "no_data");
        // Sem dívidas/renda: endividamento zero conhecido é "good".
        assert_eq!(dim_of(&snap, "debt")["status"], "good");
        assert_eq!(snap["diagnosis"]["dimensions"].as_array().unwrap().len(), 7);
    }

    #[test]
    fn debt_attention_critical_from_liability_and_installments() {
        let mut state = base_state();
        // renda anual ≈ 300000×12; passivo 900000 => 25% (atenção)
        put(&mut state, "assets", json!({"id":"loan","kind":"liability","name":"Empréstimo","amount":900000,"currency":"BRL","date":past_date(1),"dueDate":future_date(2)}));
        let snap = snapshot(&mut state);
        assert_eq!(dim_of(&snap, "debt")["status"], "attention", "{}", dim_of(&snap, "debt"));
        assert_eq!(dim_of(&snap, "debt")["details"]["debtBps"], json!(2500));

        let mut state2 = base_state();
        put(&mut state2, "assets", json!({"id":"loan","kind":"liability","name":"Empréstimo","amount":3600000,"currency":"BRL","date":past_date(1)}));
        let snap2 = snapshot(&mut state2);
        assert_eq!(dim_of(&snap2, "debt")["status"], "critical");
    }

    #[test]
    fn diversification_hhi_good_attention_and_critical() {
        let mut state = base_state();
        for (i, class) in ["A", "B", "C", "D"].iter().enumerate() {
            put(&mut state, "investments", json!({"id":format!("inv{i}"),"name":format!("Inv {class}"),"symbol":format!("S{i}"),"assetClass":class,"issuer":format!("Emissor {class}"),"currency":"BRL","amount":100000,"date":past_date(1),"accountId":"a","liquidity":"diária"}));
        }
        let snap = snapshot(&mut state);
        assert_eq!(dim_of(&snap, "diversification")["status"], "good");
        assert_eq!(dim_of(&snap, "diversification")["value"], json!(2500));

        let mut state2 = base_state();
        put(&mut state2, "investments", json!({"id":"one","name":"Único","symbol":"U","assetClass":"Ações","issuer":"Uma","currency":"BRL","amount":100000,"date":past_date(1),"accountId":"a"}));
        let snap2 = snapshot(&mut state2);
        assert_eq!(dim_of(&snap2, "diversification")["status"], "critical");
        assert_eq!(dim_of(&snap2, "diversification")["value"], json!(10000));
    }

    #[test]
    fn savings_capacity_states() {
        // base: renda 300000, despesa 100000 => 66,7% good
        let mut state = base_state();
        let snap = snapshot(&mut state);
        assert_eq!(dim_of(&snap, "savings_capacity")["status"], "good");

        let mut state2 = json!({});
        put(&mut state2, "accounts", json!({"id":"a","initialBalance":0,"currency":"BRL"}));
        put(&mut state2, "categories", json!({"id":"inc","kind":"income"}));
        put(&mut state2, "categories", json!({"id":"exp","kind":"expense"}));
        for months_ago in [2, 1] {
            put(&mut state2, "transactions", json!({"id":format!("inc-{months_ago}"),"kind":"income","accountId":"a","amount":100000,"date":past_month_day(months_ago, 5),"categoryId":"inc"}));
            put(&mut state2, "transactions", json!({"id":format!("exp-{months_ago}"),"kind":"expense","accountId":"a","amount":90000,"date":past_month_day(months_ago, 10),"categoryId":"exp"}));
        }
        let snap2 = snapshot(&mut state2);
        assert_eq!(dim_of(&snap2, "savings_capacity")["status"], "attention"); // 10%

        let mut state3 = json!({});
        put(&mut state3, "accounts", json!({"id":"a","initialBalance":1000000,"currency":"BRL"}));
        put(&mut state3, "categories", json!({"id":"inc","kind":"income"}));
        put(&mut state3, "categories", json!({"id":"exp","kind":"expense"}));
        put(&mut state3, "transactions", json!({"id":"inc","kind":"income","accountId":"a","amount":100000,"date":past_month_day(1, 5),"categoryId":"inc"}));
        put(&mut state3, "transactions", json!({"id":"exp","kind":"expense","accountId":"a","amount":200000,"date":past_month_day(1, 10),"categoryId":"exp"}));
        let snap3 = snapshot(&mut state3);
        assert_eq!(dim_of(&snap3, "savings_capacity")["status"], "critical"); // -100%
    }

    #[test]
    fn retirement_no_data_then_goal_progress_then_planner_assumptions() {
        let mut state = base_state();
        let snap = snapshot(&mut state);
        assert_eq!(dim_of(&snap, "retirement")["status"], "no_data");

        // Objetivo de aposentadoria com 90% de progresso (sem premissas do planejador).
        let mut state2 = base_state();
        put(&mut state2, "goals", json!({"id":"ret","name":"Aposentadoria","target":1000000,"current":900000,"memberId":"m1","goalKind":"retirement","deadline":future_date(120)}));
        let snap2 = snapshot(&mut state2);
        assert_eq!(dim_of(&snap2, "retirement")["status"], "good", "{}", dim_of(&snap2, "retirement"));
        assert_eq!(dim_of(&snap2, "retirement")["details"]["source"], json!("progresso do objetivo"));

        // Premissas nas configurações: planejador com meta não financiada => critical/attention.
        let mut state3 = base_state();
        put(&mut state3, "diagnosisSettings", json!({"id":"diagnosis-default","retirementAssumptions":{"currentAge":30,"retirementAge":31,"lifeExpectancy":32,"monthlyExpense":100000,"otherIncome":0,"annualReturnBps":0,"retirementReturnBps":0}}));
        let snap3 = snapshot(&mut state3);
        let ret = dim_of(&snap3, "retirement");
        assert_eq!(ret["details"]["source"], json!("premissas configuradas no diagnóstico"), "{ret}");
        assert_eq!(ret["value"], json!(0.0)); // projetado cobre só o caixa acumulado curto? funded baixo
        assert_ne!(ret["status"], "good");
    }

    #[test]
    fn home_dimension_planned_vs_required_and_no_data_cases() {
        let mut state = base_state();
        // sem objetivo home
        assert_eq!(dim_of(&snapshot(&mut state), "home")["status"], "no_data");

        let mut state2 = base_state();
        put(&mut state2, "goals", json!({"id":"home1","name":"Imóvel","target":10000000,"current":0,"memberId":"m1","goalKind":"home","deadline":future_date(12),"plannedMonthlyContribution":1000000}));
        let snap2 = snapshot(&mut state2);
        assert_eq!(dim_of(&snap2, "home")["status"], "good", "{}", dim_of(&snap2, "home"));

        let mut state3 = base_state();
        put(&mut state3, "goals", json!({"id":"home1","name":"Imóvel","target":10000000,"current":0,"memberId":"m1","goalKind":"home","deadline":future_date(12),"plannedMonthlyContribution":1000}));
        let snap3 = snapshot(&mut state3);
        assert_eq!(dim_of(&snap3, "home")["status"], "critical", "{}", dim_of(&snap3, "home"));

        // sem aporte planejado => no_data
        let mut state4 = base_state();
        put(&mut state4, "goals", json!({"id":"home1","name":"Imóvel","target":10000000,"current":0,"memberId":"m1","goalKind":"home","deadline":future_date(12)}));
        assert_eq!(dim_of(&snapshot(&mut state4), "home")["status"], "no_data");
    }

    #[test]
    fn emergency_goal_current_overrides_cash() {
        let mut state = base_state();
        put(&mut state, "goals", json!({"id":"em","name":"Reserva","target":600000,"current":600000,"memberId":"m1","goalKind":"emergency"}));
        let snap = snapshot(&mut state);
        let em = dim_of(&snap, "emergency");
        assert_eq!(em["details"]["goalId"], json!("em"));
        assert_eq!(em["details"]["reserveBrl"], json!(600000));
        assert_eq!(em["value"], json!(6.0));
        assert_eq!(em["status"], "good");
    }

    #[test]
    fn custom_thresholds_change_status_and_are_validated() {
        let mut state = base_state();
        put(&mut state, "diagnosisSettings", json!({"id":"diagnosis-default","liquidityGoodMonthsX10":130,"liquidityAttentionMonthsX10":120}));
        let snap = snapshot(&mut state);
        // liquidez 6,0 meses < atenção 12 => critical com limiar customizado
        assert_eq!(dim_of(&snap, "liquidity")["status"], "critical");
        assert_eq!(dim_of(&snap, "liquidity")["threshold"]["good"], json!(13.0));

        // validação: par invertido, fora da faixa e não inteiro
        assert!(execute(&mut state, json!({"type":"put","collection":"diagnosisSettings","item":{"id":"diagnosis-default","liquidityGoodMonthsX10":5,"liquidityAttentionMonthsX10":50}})).is_err());
        assert!(execute(&mut state, json!({"type":"put","collection":"diagnosisSettings","item":{"id":"diagnosis-default","debtGoodBps":200000}})).is_err());
        assert!(execute(&mut state, json!({"type":"put","collection":"diagnosisSettings","item":{"id":"diagnosis-default","savingsGoodBps":-1}})).is_err());
        assert!(execute(&mut state, json!({"type":"put","collection":"diagnosisSettings","item":{"id":"diagnosis-default","retirementAssumptions":{"currentAge":30}}})).is_err());
    }

    #[test]
    fn concentration_thresholds_and_manual_inflation_are_validated() {
        let mut state = base_state();
        // Padrões documentados da Fase 4A aparecem nos limiares efetivos.
        let snap = snapshot(&mut state);
        assert_eq!(snap["diagnosis"]["settings"]["concentrationTop1GoodBps"], json!(3000));
        assert_eq!(snap["diagnosis"]["settings"]["concentrationTop3AttentionBps"], json!(8000));
        assert_eq!(investment_thresholds(&state)["top1GoodBps"], json!(3000));

        let snap = put(&mut state, "diagnosisSettings", json!({"id":"diagnosis-default","concentrationTop1GoodBps":4000,"concentrationTop1AttentionBps":7000,"concentrationTop3GoodBps":6500,"concentrationTop3AttentionBps":8500,"manualInflationAnnualBps":450}));
        assert_eq!(snap["diagnosisSettings"][0]["concentrationTop1GoodBps"], json!(4000));
        assert_eq!(snap["diagnosisSettings"][0]["manualInflationAnnualBps"], json!(450));

        // Par invertido (bom > atenção), fora de 0–10000 bps e premissa
        // inválida são recusados sem alterar o documento.
        let before = state.clone();
        assert!(execute(&mut state, json!({"type":"put","collection":"diagnosisSettings","item":{"id":"diagnosis-default","concentrationTop1GoodBps":9000,"concentrationTop1AttentionBps":5000}})).is_err());
        assert!(execute(&mut state, json!({"type":"put","collection":"diagnosisSettings","item":{"id":"diagnosis-default","concentrationTop3GoodBps":20000}})).is_err());
        assert!(execute(&mut state, json!({"type":"put","collection":"diagnosisSettings","item":{"id":"diagnosis-default","manualInflationAnnualBps":200000}})).is_err());
        assert!(execute(&mut state, json!({"type":"put","collection":"diagnosisSettings","item":{"id":"diagnosis-default","manualInflationAnnualBps":"alto"}})).is_err());
        assert_eq!(state, before);

        // Premissa nula explícita volta a “sem premissa” (campo removido).
        let snap = put(&mut state, "diagnosisSettings", json!({"id":"diagnosis-default","manualInflationAnnualBps":Value::Null}));
        assert!(snap["diagnosisSettings"][0].get("manualInflationAnnualBps").is_none());
    }

    #[test]
    fn goal_kind_validation_and_preservation() {
        let mut state = base_state();
        assert!(execute(&mut state, json!({"type":"put","collection":"goals","item":{"id":"g","name":"X","target":1000,"current":0,"goalKind":"trip"}})).is_err());
        for kind in ["emergency", "home", "retirement", "other"] {
            let snap = put(&mut state, "goals", json!({"id":format!("g-{kind}"),"name":"X","target":1000,"current":0,"goalKind":kind}));
            assert_eq!(snap["goals"].as_array().unwrap().last().unwrap()["goalKind"], json!(kind));
        }
        // sem goalKind => other
        let snap = put(&mut state, "goals", json!({"id":"g-legacy","name":"Y","target":1000,"current":0}));
        let legacy = snap["goals"].as_array().unwrap().iter().find(|g| g["id"] == "g-legacy").unwrap();
        assert_eq!(legacy["goalKind"], json!("other"));
    }

    #[test]
    fn dashboard_metrics_variations_and_unavailable_previous() {
        let mut state = base_state();
        // Mês corrente: sem lançamentos no mês atual; métricas usam histórico.
        let snap = snapshot(&mut state);
        let metrics = &snap["dashboardMetrics"];
        assert!(metrics["month"].as_str().unwrap().len() == 7);
        // mês anterior ao corrente tem receita 300000 (mês passado)
        let income_metric = &metrics["metrics"]["income"];
        assert_eq!(income_metric["previousValue"], json!(300000));
        assert!(income_metric["variation"].is_null() || income_metric["variation"]["kind"] == "percent");
        let rate = &metrics["metrics"]["savingsRate"];
        // mês corrente pode não ter receita => indisponível explícito
        if rate["available"] != true {
            assert!(rate["reason"].as_str().unwrap().contains("receita"));
        }

        // Cofre com um único mês passado: mês anterior às métricas (mês
        // passado) tem a receita; o mês corrente zera e a variação é calculada.
        let mut state2 = json!({});
        put(&mut state2, "accounts", json!({"id":"a","initialBalance":0,"currency":"BRL"}));
        put(&mut state2, "transactions", json!({"id":"t","kind":"income","accountId":"a","amount":100000,"date":past_month_day(1, 5)}));
        let snap2 = snapshot(&mut state2);
        let m2 = &snap2["dashboardMetrics"]["metrics"]["income"];
        assert_eq!(m2["value"], json!(0));
        assert_eq!(m2["previousValue"], json!(100000));
        assert_eq!(m2["variation"]["percentBps"], json!(-10000));

        // Sem nenhum lançamento: mês anterior indisponível (variação nula).
        let mut state3 = json!({});
        put(&mut state3, "accounts", json!({"id":"a","initialBalance":0,"currency":"BRL"}));
        let snap3 = snapshot(&mut state3);
        let m3 = &snap3["dashboardMetrics"]["metrics"]["income"];
        assert_eq!(m3["previousValue"], Value::Null);
        assert_eq!(m3["variation"], Value::Null);
        assert!(m3["reason"].as_str().unwrap().contains("mês anterior"));
    }

    #[test]
    fn upcoming_bills_include_all_kinds() {
        let mut state = base_state();
        put(&mut state, "accounts", json!({"id":"credit","initialBalance":0,"currency":"BRL","type":"credit"}));
        put(&mut state, "cards", json!({"id":"card","accountId":"credit","name":"Cartão","limit":1000000,"closingDay":15,"dueDay":25}));
        // compra no cartão (fatura aberta) em mês passado
        put(&mut state, "transactions", json!({"id":"buy","kind":"expense","accountId":"credit","amount":50000,"date":past_month_day(1, 10),"cardId":"card","categoryId":"exp"}));
        // despesa planejada futura
        put(&mut state, "transactions", json!({"id":"planned","kind":"expense","accountId":"a","amount":70000,"date":future_date(1),"status":"planned","categoryId":"exp","description":"Planejada"}));
        // parcela futura (compra parcelada manually via installment_purchase em data passada geraria parcelas futuras)
        execute(&mut state, json!({"type":"installment_purchase","item":{"id":"inst-buy","kind":"expense","accountId":"credit","cardId":"card","amount":30000,"date":past_month_day(1, 20),"installmentCount":3,"description":"Parcelada"}})).unwrap();
        // recorrência futura
        put(&mut state, "recurrences", json!({"id":"rec1","kind":"expense","accountId":"a","amount":40000,"date":future_date(1),"frequency":"monthly","categoryId":"exp","description":"Recorrente"}));
        // dívida com dueDate
        put(&mut state, "assets", json!({"id":"loan","kind":"liability","name":"Empréstimo","amount":80000,"currency":"BRL","date":past_date(1),"dueDate":future_date(1)}));

        let snap = snapshot(&mut state);
        let kinds: Vec<&str> = snap["upcomingBills"].as_array().unwrap().iter().map(|i| i["kind"].as_str().unwrap()).collect();
        assert!(kinds.contains(&"invoice"), "{kinds:?}");
        assert!(kinds.contains(&"planned_expense"), "{kinds:?}");
        assert!(kinds.contains(&"installment"), "{kinds:?} {}", snap["upcomingBills"]);
        assert!(kinds.contains(&"recurrence"), "{kinds:?}");
        assert!(kinds.contains(&"liability"), "{kinds:?}");
        // ordenado por data
        let dates: Vec<&str> = snap["upcomingBills"].as_array().unwrap().iter().map(|i| i["date"].as_str().unwrap()).collect();
        let mut sorted = dates.clone();
        sorted.sort();
        assert_eq!(dates, sorted);
    }

    #[test]
    fn distribution_and_alerts_present() {
        let mut state = base_state();
        put(&mut state, "investments", json!({"id":"i1","name":"A","symbol":"A1","assetClass":"Renda fixa","currency":"BRL","amount":300000,"date":past_date(1),"accountId":"a","liquidity":"diária"}));
        put(&mut state, "investments", json!({"id":"i2","name":"B","symbol":"B1","assetClass":"Ações","currency":"BRL","amount":100000,"date":past_date(1),"accountId":"a"}));
        let snap = snapshot(&mut state);
        let dist = snap["investmentDistributionByClass"].as_array().unwrap();
        assert_eq!(dist.len(), 2);
        assert_eq!(dist[0]["assetClass"], json!("Renda fixa"));
        assert_eq!(dist[0]["amountBrl"], json!(300000));
        assert_eq!(dist[0]["shareBps"], json!(7500));
        assert!(snap["dashboardAlerts"].is_array());
    }

    #[test]
    fn liability_due_date_validation() {
        let mut state = base_state();
        assert!(execute(&mut state, json!({"type":"put","collection":"assets","item":{"id":"d1","kind":"liability","name":"D","amount":1000,"currency":"BRL","date":past_date(1),"dueDate":"2026-13-40"}})).is_err());
        let snap = put(&mut state, "assets", json!({"id":"d1","kind":"liability","name":"D","amount":1000,"currency":"BRL","date":past_date(1),"dueDate":future_date(3)}));
        assert!(snap["upcomingBills"].as_array().unwrap().iter().any(|i| i["kind"] == "liability"));
    }

    #[test]
    fn diagnosis_settings_stamped_for_device_sync() {
        // Checklist de coleção nova: escrita carimba updatedAt para o merge
        // entre dispositivos convergir (backup cobre o documento inteiro).
        let mut state = base_state();
        put(&mut state, "diagnosisSettings", json!({"id":"diagnosis-default","debtGoodBps":1500}));
        let record = &state["diagnosisSettings"][0];
        assert_eq!(record["id"], "diagnosis-default");
        assert!(record["updatedAt"].as_str().unwrap().len() > 10);
        // Merge genérico por id: dois lados com limiares diferentes unem sem perda.
        let mut other = base_state();
        put(&mut other, "diagnosisSettings", json!({"id":"diagnosis-default","debtGoodBps":1800}));
        assert_eq!(other["diagnosisSettings"][0]["debtGoodBps"], json!(1800));
    }

    #[test]
    fn loan_installments_in_upcoming_bills_and_debt_service() {
        let mut state = base_state();
        let start = past_month_day(2, 10);
        put(&mut state, "accounts", json!({"id":"loan1","name":"Financiamento","type":"loan","currency":"BRL","loanPrincipal":1200000,"loanAnnualRateBps":0,"loanTermMonths":12,"loanSystem":"price","loanStartDate":start,"loanDueDay":10}));
        // Passivo manual vinculado (com vencimento próprio) não deve gerar
        // vencimento duplicado: valem as parcelas do cronograma.
        put(&mut state, "assets", json!({"id":"liab-linked","kind":"liability","name":"Manual vinculado","amount":500000,"currency":"BRL","date":past_date(1),"dueDate":future_date(1)}));
        let mut loan = state["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == "loan1")
            .unwrap()
            .clone();
        loan["loanLiabilityId"] = json!("liab-linked");
        put(&mut state, "accounts", loan);

        let snap = snapshot(&mut state);
        let bills = snap["upcomingBills"].as_array().unwrap();
        let loan_bills: Vec<&Value> = bills.iter().filter(|b| b["kind"] == "loan_installment").collect();
        assert!(!loan_bills.is_empty(), "{bills:?}");
        assert!(loan_bills.iter().all(|b| b["amountCents"] == 100000), "{loan_bills:?}");
        assert!(!bills.iter().any(|b| b["kind"] == "liability"), "{bills:?}");
        // Serviço da dívida (próximas 12 parcelas) inclui o financiamento.
        let debt = dim_of(&snap, "debt");
        assert!(
            debt["details"]["installmentsNext12Count"].as_i64().unwrap() >= 1,
            "{debt}"
        );
        assert!(
            debt["details"]["installmentsNext12Brl"].as_i64().unwrap() >= 100000,
            "{debt}"
        );
        // E o saldo devedor (sem o manual vinculado) entra nos passivos.
        let acc = snap["accounts"].as_array().unwrap().iter().find(|a| a["id"] == "loan1").unwrap();
        assert_eq!(snap["portfolio"]["liabilities"], acc["outstandingBalance"]);
    }

    #[test]
    fn settings_defaults_documented_in_snapshot() {
        let mut state = base_state();
        let snap = snapshot(&mut state);
        let settings = &snap["diagnosis"]["settings"];
        assert_eq!(settings["liquidityGoodMonthsX10"], json!(30));
        assert_eq!(settings["emergencyGoodMonthsX10"], json!(60));
        assert_eq!(settings["debtGoodBps"], json!(2000));
        assert_eq!(settings["savingsGoodBps"], json!(2000));
        assert_eq!(settings["retirementGoodBps"], json!(8000));
        assert_eq!(settings["homeGoodBps"], json!(10000));
    }
}
