//! Fase 5.1 (PLANO-LACUNAS): motor de simuladores.
//!
//! Funções puras e determinísticas, sem gravar documento nem auditoria:
//! amortização de dívidas com amortização extra (sobre o motor PRICE/SAC
//! de `domain::amortization`), cenário de fluxo de caixa com choques
//! combináveis, comparação de carreira (com fallback para
//! `employmentProfiles` e para a renda derivada dos lançamentos) e Monte
//! Carlo de aposentadoria com retiradas. O Monte Carlo de acumulação com
//! desemprego opcional vive em `planning_advanced::monte_carlo` (parâmetro
//! `unemployment`), reusando o mesmo PRNG semeado.
//!
//! Convenções: valores monetários em centavos (`i64`), taxas em
//! pontos-base (bps, 10000 = 100%), erros em português citando o parâmetro.
//! As ações são somente leitura em `domain::execute_as` (módulo
//! `simulations`, snapshot redigido do perfil ativo) e nunca alteram
//! `state` nem geram auditoria em `vault.rs`.
//!
//! Entradas e saídas (contrato em `src/contract.ts`):
//! - `simulate_debt` → `debtSimulation`
//! - `simulate_cash_flow` → `cashFlowScenario`
//! - `simulate_career` → `careerComparison`
//! - `simulate_monte_carlo` → `monteCarloExtended` (mesmo núcleo de
//!   `monte_carlo`, aceitando `unemployment`)
//! - `simulate_retirement_mc` → `retirementMonteCarlo`

use super::amortization::monthly_rate;
use super::planning_advanced::{parse_unemployment, percentile, SplitMix64};
use chrono::{Datelike, NaiveDate};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const MAX_MONEY: i64 = 9_007_199_254_740_991;
const MAX_BPS_RETURN: i64 = 100_000;
const MIN_BPS_RETURN: i64 = -9_999;

// ---------------------------------------------------------------------------
// Helpers de parâmetros e aritmética
// ---------------------------------------------------------------------------

fn invalid(prefix: &str, name: &str) -> String {
    format!("{prefix}: {name}")
}

fn params_of(action: &Value, prefix: &str) -> Result<Map<String, Value>, String> {
    match &action["parameters"] {
        Value::Null => Ok(Map::new()),
        Value::Object(map) => Ok(map.clone()),
        _ => Err(invalid(prefix, "parameters")),
    }
}

fn int_param(
    params: &Map<String, Value>,
    name: &str,
    default: i64,
    min: i64,
    max: i64,
    prefix: &str,
) -> Result<i64, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_i64()
            .filter(|n| (min..=max).contains(n))
            .ok_or_else(|| invalid(prefix, name)),
    }
}

/// Parâmetro opcional com aliases: o primeiro nome presente e não nulo vale.
fn opt_int_param(
    params: &Map<String, Value>,
    names: &[&str],
    min: i64,
    max: i64,
    prefix: &str,
) -> Result<Option<i64>, String> {
    for name in names {
        match params.get(*name) {
            None | Some(Value::Null) => continue,
            Some(v) => {
                return v
                    .as_i64()
                    .filter(|n| (min..=max).contains(n))
                    .map(Some)
                    .ok_or_else(|| invalid(prefix, name))
            }
        }
    }
    Ok(None)
}

fn opt_string_param(params: &Map<String, Value>, name: &str, prefix: &str) -> Result<Option<String>, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .map(|s| Some(s.trim().to_owned()))
            .ok_or_else(|| invalid(prefix, name)),
    }
}

fn seed_param(params: &Map<String, Value>, prefix: &str) -> Result<u64, String> {
    match params.get("seed") {
        None | Some(Value::Null) => Ok(42),
        Some(v) => {
            if let Some(n) = v.as_i64() {
                if n >= 0 {
                    Ok(n as u64)
                } else {
                    Err(invalid(prefix, "seed"))
                }
            } else if let Some(n) = v.as_u64() {
                Ok(n)
            } else {
                Err(invalid(prefix, "seed"))
            }
        }
    }
}

fn clamp_money(v: i128) -> i64 {
    v.clamp(-(MAX_MONEY as i128), MAX_MONEY as i128) as i64
}

fn clamp_nonneg_money(v: i128) -> i64 {
    v.clamp(0, MAX_MONEY as i128) as i64
}

fn round_money(x: f64) -> i64 {
    if x.is_nan() {
        0
    } else if x >= MAX_MONEY as f64 {
        MAX_MONEY
    } else if x <= -(MAX_MONEY as f64) {
        -MAX_MONEY
    } else {
        x.round() as i64
    }
}

fn round_nonneg_money(x: f64) -> i64 {
    round_money(x).max(0)
}

/// Razão inteira `num / den` arredondada (meio para cima), `den != 0`.
fn round_ratio(num: i128, den: i128) -> i128 {
    if den == 0 {
        return 0;
    }
    let (num, den) = if den < 0 { (-num, -den) } else { (num, den) };
    let q = num.div_euclid(den);
    let r = num.rem_euclid(den);
    if 2 * r >= den {
        q + 1
    } else {
        q
    }
}

/// Fator de capitalização de `annual_bps` por `months` meses: `(1+taxa)^(m/12)`.
fn annual_factor(annual_bps: i64, months: i64) -> f64 {
    (1.0 + annual_bps as f64 / 10_000.0).powf(months as f64 / 12.0)
}

// ---------------------------------------------------------------------------
// Leitura do snapshot redigido (fallbacks sem gravar nada)
// ---------------------------------------------------------------------------

fn snap_arr<'a>(snap: &'a Value, name: &str) -> &'a [Value] {
    snap[name].as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn snap_id(v: &Value) -> &str {
    v["id"].as_str().unwrap_or("")
}

fn snap_today(snap: &Value) -> NaiveDate {
    NaiveDate::parse_from_str(snap["asOf"].as_str().unwrap_or(""), "%Y-%m-%d")
        .unwrap_or_else(|_| chrono::Local::now().date_naive())
}

/// Meses de referência para médias: últimos 3 meses fechados (anteriores ao
/// mês de `asOf`); sem meses fechados, os últimos meses disponíveis. Mesma
/// regra do diagnóstico (`domain::diagnosis`).
fn reference_months<'a>(snap: &'a Value) -> Vec<&'a Value> {
    let as_of = snap_today(snap).format("%Y-%m").to_string();
    let mut rows: Vec<&Value> = snap_arr(snap, "monthlyHistory")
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
    pool[start..].to_vec()
}

/// Média mensal derivada do histórico (centavos BRL); `None` sem histórico
/// ou com soma não positiva.
fn derived_avg_monthly(snap: &Value, field: &str) -> Option<i64> {
    let rows = reference_months(snap);
    if rows.is_empty() {
        return None;
    }
    let sum: i128 = rows.iter().map(|h| h[field].as_i64().unwrap_or(0) as i128).sum();
    if sum <= 0 {
        return None;
    }
    Some(round_ratio(sum, rows.len() as i128) as i64)
}

/// Perfil empregatício visível no snapshot para o integrante (determinístico
/// por `id` quando houver mais de um).
fn employment_profile_for_member<'a>(snap: &'a Value, member_id: &str) -> Option<&'a Value> {
    if member_id.is_empty() {
        return None;
    }
    let mut found: Vec<&Value> = snap_arr(snap, "employmentProfiles")
        .iter()
        .filter(|p| p["memberId"].as_str() == Some(member_id))
        .collect();
    found.sort_by(|a, b| snap_id(a).cmp(snap_id(b)));
    found.into_iter().next()
}

/// Renda mensal derivada para um integrante: salário do perfil
/// empregatício quando > 0; senão, média dos últimos 90 dias de lançamentos
/// de receita atribuídos (pela cotação BRL do snapshot) dividida por 3.
/// Retorna `(valor, fonte, parcial)`; fonte `none` com valor 0 quando não há
/// base alguma.
fn derived_income_for_member(snap: &Value, member_id: &str) -> (i64, &'static str, bool) {
    if let Some(profile) = employment_profile_for_member(snap, member_id) {
        if let Some(salary) = profile["monthlySalary"].as_i64().filter(|n| *n > 0) {
            return (salary, "employment_profile", false);
        }
    }
    if member_id.is_empty() {
        return (0, "none", false);
    }
    let today = snap_today(snap);
    let from = today
        .checked_sub_days(chrono::Days::new(89))
        .unwrap_or(today);
    let mut accounts: HashMap<String, &Value> = HashMap::new();
    for account in snap_arr(snap, "accounts") {
        accounts.insert(snap_id(account).to_owned(), account);
    }
    let member_of_account = |account: &Value| -> String {
        if let Some(first) = account["memberIds"]
            .as_array()
            .and_then(|list| list.first())
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            return first.to_owned();
        }
        account["memberId"].as_str().unwrap_or("").to_owned()
    };
    let mut total: i128 = 0;
    let mut partial = false;
    for tx in snap_arr(snap, "transactions") {
        if tx["kind"].as_str() != Some("income") {
            continue;
        }
        if matches!(tx["status"].as_str(), Some("planned" | "cancelled")) {
            continue;
        }
        let Some(date) = NaiveDate::parse_from_str(tx["date"].as_str().unwrap_or(""), "%Y-%m-%d").ok()
        else {
            continue;
        };
        if date < from || date > today {
            continue;
        }
        let attributed = tx["memberId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                accounts
                    .get(tx["accountId"].as_str().unwrap_or(""))
                    .map(|a| member_of_account(a))
                    .filter(|s| !s.is_empty())
            });
        if attributed.as_deref() != Some(member_id) {
            continue;
        }
        match tx["amountBrl"].as_i64() {
            Some(brl) if brl > 0 => total += brl as i128,
            _ => partial = true,
        }
    }
    if total <= 0 {
        (0, "none", partial)
    } else {
        (
            round_ratio(total, 3) as i64,
            "transactions_90d",
            partial,
        )
    }
}

/// Valor em BRL dos investimentos em moeda estrangeira (carteira visível).
fn foreign_investments_brl(snap: &Value) -> i64 {
    let mut total: i128 = 0;
    for row in snap["portfolio"]["rows"].as_array().cloned().unwrap_or_default() {
        if row["kind"].as_str() != Some("investment") {
            continue;
        }
        let currency = row["currency"].as_str().unwrap_or("BRL");
        if currency == "BRL" {
            continue;
        }
        if let Some(brl) = row["brl"].as_i64().filter(|n| *n > 0) {
            total += brl as i128;
        }
    }
    clamp_nonneg_money(total)
}

fn months_between(from: NaiveDate, to: NaiveDate) -> i64 {
    (to.year() - from.year()) as i64 * 12 + to.month() as i64 - from.month() as i64
}

// ---------------------------------------------------------------------------
// 5.1a Amortização de dívidas com amortização extra
// ---------------------------------------------------------------------------

struct DebtRun {
    months_to_payoff: i64,
    total_interest: i64,
    total_paid: i64,
    total_extra: i64,
    first_payment: i64,
    last_payment: i64,
    schedule: Vec<Value>,
}

/// Cronograma mensal com extras, seguindo as mesmas convenções de
/// `amortization::amortize` (juros mensais equivalentes arredondados sobre o
/// saldo; PRICE com parcela constante calculada do principal/prazo originais
/// e ajuste final; SAC com amortização quase constante por arredondamento
/// cumulativo). Com extras zero o resultado é idêntico ao de `amortize`.
fn run_debt(
    principal: i64,
    annual_bps: i64,
    months: i32,
    system: &str,
    extra_monthly: i64,
    extra_annual: i64,
    extra_once: i64,
    extra_once_month: i64,
) -> DebtRun {
    let n = months.max(1) as i64;
    let j = monthly_rate(annual_bps);
    let price_payment: i128 = if system == "sac" || principal <= 0 {
        0
    } else if j.abs() < 1e-12 {
        round_money(principal as f64 / n as f64) as i128
    } else {
        round_money(
            principal as f64 * j / (1.0 - (1.0 + j).powf(-(n as f64))),
        ) as i128
    };
    let mut balance: i128 = principal as i128;
    let mut total_interest: i128 = 0;
    let mut total_paid: i128 = 0;
    let mut total_extra: i128 = 0;
    let mut schedule: Vec<Value> = Vec::new();
    let mut payoff_month: i64 = n;
    for month in 1..=n {
        if balance <= 0 {
            payoff_month = month - 1;
            break;
        }
        let interest = round_money(balance as f64 * j) as i128;
        let scheduled: i128 = if month == n {
            balance
        } else if system == "sac" {
            round_ratio(principal as i128 * month as i128, n as i128)
                - round_ratio(principal as i128 * (month - 1) as i128, n as i128)
        } else {
            price_payment - interest
        }
        .clamp(0, balance);
        let extra_due: i128 = extra_monthly as i128
            + if month % 12 == 0 { extra_annual as i128 } else { 0 }
            + if month == extra_once_month { extra_once as i128 } else { 0 };
        let principal_paid = (scheduled + extra_due).min(balance).max(0);
        let extra_applied = (principal_paid - scheduled).max(0);
        let payment = interest + principal_paid;
        balance -= principal_paid;
        total_interest += interest;
        total_paid += payment;
        total_extra += extra_applied;
        schedule.push(json!({
            "month": month,
            "payment": clamp_money(payment),
            "interest": clamp_money(interest),
            "principal": clamp_money(principal_paid),
            "scheduledPrincipal": clamp_money(scheduled),
            "extraPrincipal": clamp_money(extra_applied),
            "balanceAfter": clamp_money(balance),
        }));
        if balance <= 0 {
            payoff_month = month;
            break;
        }
        payoff_month = month;
    }
    DebtRun {
        months_to_payoff: if schedule.is_empty() { 0 } else { payoff_month },
        total_interest: clamp_money(total_interest),
        total_paid: clamp_money(total_paid),
        total_extra: clamp_money(total_extra),
        first_payment: schedule
            .first()
            .and_then(|r| r["payment"].as_i64())
            .unwrap_or(0),
        last_payment: schedule
            .last()
            .and_then(|r| r["payment"].as_i64())
            .unwrap_or(0),
        schedule,
    }
}

pub fn simulate_debt(snap: &Value, action: &Value) -> Result<Value, String> {
    const PREFIX: &str = "Parâmetro de dívida inválido";
    let params = params_of(action, PREFIX)?;
    let account_id = opt_string_param(&params, "accountId", PREFIX)?
        .filter(|s| !s.is_empty());

    // Base pela conta `loan` do snapshot redigido (saldo devedor atual e
    // prazo restante), quando informada; parâmetros explícitos sempre vencem.
    let mut account_base: Option<(i64, i64, i64, String, String)> = None;
    if let Some(ref acc_id) = account_id {
        let account = snap_arr(snap, "accounts")
            .iter()
            .find(|a| snap_id(a) == acc_id && a["type"].as_str() == Some("loan"))
            .ok_or_else(|| invalid(PREFIX, "accountId"))?;
        let principal_on_record = account["loanPrincipal"].as_i64().unwrap_or(0);
        let outstanding = account["outstandingBalance"]
            .as_i64()
            .filter(|n| *n > 0)
            .unwrap_or(principal_on_record);
        let total_inst = account["totalInstallments"].as_i64();
        let paid_inst = account["paidInstallments"].as_i64();
        let remaining_months = match (total_inst, paid_inst) {
            (Some(t), Some(p)) if t > p && t - p >= 1 => t - p,
            _ => account["loanTermMonths"].as_i64().unwrap_or(0),
        };
        let currency = account["currency"]
            .as_str()
            .unwrap_or("BRL")
            .to_ascii_uppercase();
        account_base = Some((
            outstanding,
            account["loanAnnualRateBps"].as_i64().unwrap_or(0),
            remaining_months,
            account["loanSystem"]
                .as_str()
                .unwrap_or("price")
                .to_owned(),
            currency,
        ));
    }

    let principal = opt_int_param(
        &params,
        &["principal", "balance", "outstandingBalance"],
        1,
        MAX_MONEY,
        PREFIX,
    )?
    .or_else(|| account_base.as_ref().map(|b| b.0).filter(|n| *n >= 1))
    .ok_or_else(|| invalid(PREFIX, "principal"))?;
    let annual_bps = opt_int_param(&params, &["annualRateBps", "loanAnnualRateBps"], 0, 100_000, PREFIX)?
        .or_else(|| account_base.as_ref().map(|b| b.1))
        .unwrap_or(0);
    let months = opt_int_param(&params, &["months", "termMonths"], 1, 600, PREFIX)?
        .or_else(|| account_base.as_ref().map(|b| b.2).filter(|n| *n >= 1))
        .ok_or_else(|| invalid(PREFIX, "months"))?;
    let system: String = match params.get("system") {
        None | Some(Value::Null) => account_base
            .as_ref()
            .map(|b| b.3.clone())
            .unwrap_or_else(|| "price".to_owned()),
        Some(v) => match v.as_str() {
            Some(s @ ("price" | "sac")) => s.to_owned(),
            _ => return Err(invalid(PREFIX, "system")),
        },
    };
    if !matches!(system.as_str(), "price" | "sac") {
        return Err(invalid(PREFIX, "system"));
    }
    let extra_monthly = int_param(&params, "extraMonthly", 0, 0, MAX_MONEY, PREFIX)?;
    let extra_annual = int_param(&params, "extraAnnual", 0, 0, MAX_MONEY, PREFIX)?;
    let extra_once = int_param(&params, "extraOnce", 0, 0, MAX_MONEY, PREFIX)?;
    let extra_once_month = int_param(&params, "extraOnceMonth", 1, 1, 600, PREFIX)?;
    if extra_once > 0 && extra_once_month > months {
        return Err(invalid(PREFIX, "extraOnceMonth"));
    }

    let baseline = run_debt(principal, annual_bps, months as i32, &system, 0, 0, 0, 1);
    let scenario = run_debt(
        principal,
        annual_bps,
        months as i32,
        &system,
        extra_monthly,
        extra_annual,
        extra_once,
        extra_once_month,
    );
    let currency = account_base
        .as_ref()
        .map(|b| b.4.clone())
        .unwrap_or_else(|| "BRL".to_owned());

    Ok(json!({
        "parameters": {
            "principal": principal,
            "annualRateBps": annual_bps,
            "months": months,
            "system": system,
            "currency": currency,
            "accountId": account_id,
            "source": if account_base.is_some() { "account" } else { "parameters" },
            "extraMonthly": extra_monthly,
            "extraAnnual": extra_annual,
            "extraOnce": extra_once,
            "extraOnceMonth": extra_once_month,
        },
        "baseline": {
            "monthsToPayoff": baseline.months_to_payoff,
            "totalInterest": baseline.total_interest,
            "totalPaid": baseline.total_paid,
            "totalExtraPaid": 0,
            "firstPayment": baseline.first_payment,
            "lastPayment": baseline.last_payment,
        },
        "scenario": {
            "monthsToPayoff": scenario.months_to_payoff,
            "totalInterest": scenario.total_interest,
            "totalPaid": scenario.total_paid,
            "totalExtraPaid": scenario.total_extra,
            "firstPayment": scenario.first_payment,
            "lastPayment": scenario.last_payment,
        },
        "savings": {
            "interestSaved": clamp_money(baseline.total_interest as i128 - scenario.total_interest as i128),
            "monthsSaved": (baseline.months_to_payoff - scenario.months_to_payoff).max(0),
            "totalPaidDifference": clamp_money(baseline.total_paid as i128 - scenario.total_paid as i128),
        },
        "schedule": scenario.schedule,
        "assumptions": [
            "Taxa anual convertida para mensal por equivalência composta; juros mensais arredondados ao centavo sobre o saldo, como no motor de financiamentos.",
            "Amortização extra reduz o saldo devedor no mês em que é aplicada (mensal, anual a cada 12 meses e única no mês informado) e não altera a parcela contratual; o excesso sobre o saldo é ignorado."
        ],
        "limitations": [
            "Não considera seguros, taxas administrativas, reajustes da prestação, inadimplência nem tributos; a parcela contratual é mantida até a quitação antecipada pelo cronograma."
        ],
    }))
}

// ---------------------------------------------------------------------------
// 5.1b Cenário de fluxo de caixa (choques combináveis)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct ChildEvent {
    start_month: i64,
    one_time_cost: i64,
    monthly_cost: i64,
    education_monthly_cost: i64,
    education_start_month: i64,
    education_end_month: Option<i64>,
}

#[derive(Clone, Debug)]
struct CashFlowParams {
    months: i64,
    base_income: i64,
    base_expense: i64,
    initial_cash: i64,
    initial_investments: i64,
    annual_return_bps: i64,
    annual_inflation_bps: i64,
    annual_income_growth_bps: i64,
    salary_increase_bps: i64,
    salary_increase_month: i64,
    expense_reduction_bps: i64,
    expense_change_month: i64,
    income_loss: Option<(i64, i64, i64)>, // início, duração, reposição bps
    children: Vec<ChildEvent>,
    fx: Option<(i64, i64, i64)>, // mês, variação bps, valor estrangeiro BRL
    market: Option<(i64, i64, i64, i64)>, // queda bps, início, duração, recuperação
}

struct CashFlowRun {
    final_real: i64,
    total_income: i64,
    total_expense: i64,
    total_child_one_time: i64,
    total_child_monthly: i64,
    total_child_education: i64,
    total_net_flows: i64,
    min_balance_real: i64,
    negative_months: i64,
    yearly: Vec<Value>,
}

fn run_cash_flow(p: &CashFlowParams, scenario: bool) -> CashFlowRun {
    let monthly_return = monthly_rate(p.annual_return_bps);
    let mut balance: i128 = p.initial_cash as i128 + p.initial_investments as i128;
    let mut loss_balance: i128 = 0;
    let mut loss_created_month: i64 = -1;
    let mut total_income: i128 = 0;
    let mut total_expense: i128 = 0;
    let mut total_one_time: i128 = 0;
    let mut total_child_monthly: i128 = 0;
    let mut total_education: i128 = 0;
    let mut min_balance: i128 = balance;
    let mut negative_months: i64 = 0;
    let mut yearly: Vec<Value> = Vec::new();
    let nominal_of = |real: i128, month: i64| -> i64 {
        round_money(real as f64 * annual_factor(p.annual_inflation_bps, month))
    };

    for month in 1..=p.months {
        // Choque de mercado: perda única no mês do choque sobre o saldo
        // então vigente; a perda (em reais de hoje) é recuperada em fatias
        // iguais após a duração, crescendo com o mesmo retorno real.
        if scenario {
            if let Some((drop_bps, start, _duration, _recovery)) = p.market {
                if month == start && balance > 0 && drop_bps > 0 {
                    let loss = round_ratio(balance * drop_bps as i128, 10_000);
                    balance -= loss;
                    loss_balance += loss;
                    loss_created_month = month;
                }
            }
        }
        let grown = round_money(balance as f64 * (1.0 + monthly_return)) as i128;
        balance = grown.clamp(-(MAX_MONEY as i128), MAX_MONEY as i128);
        if loss_created_month >= 0 && loss_created_month < month {
            loss_balance = round_money(loss_balance as f64 * (1.0 + monthly_return)) as i128;
        }

        // Renda: base × crescimento anual × (aumento permanente) ×
        // (perda temporária com reposição).
        let growth_years = ((month - 1) / 12) as f64;
        let mut income = round_money(
            p.base_income as f64
                * (1.0 + p.annual_income_growth_bps as f64 / 10_000.0).powf(growth_years),
        ) as i128;
        let mut expense = p.base_expense as i128;
        if scenario {
            if month >= p.salary_increase_month {
                income = round_money(
                    income as f64 * (1.0 + p.salary_increase_bps as f64 / 10_000.0),
                ) as i128;
            }
            if month >= p.expense_change_month && p.expense_reduction_bps != 0 {
                expense = round_money(
                    expense as f64 * (1.0 - p.expense_reduction_bps as f64 / 10_000.0),
                ) as i128;
            }
            if let Some((start, duration, replacement_bps)) = p.income_loss {
                if month >= start && month < start + duration {
                    income = round_ratio(income * replacement_bps as i128, 10_000);
                }
            }
        }
        income = income.clamp(0, MAX_MONEY as i128);
        expense = expense.clamp(0, MAX_MONEY as i128);

        // Filhos: custo único no nascimento, mensalidade a partir dele e
        // educação na janela informada.
        let (mut child_one_time, mut child_monthly, mut child_education) = (0i128, 0i128, 0i128);
        if scenario {
            for child in &p.children {
                if month == child.start_month {
                    child_one_time += child.one_time_cost as i128;
                }
                if month >= child.start_month {
                    child_monthly += child.monthly_cost as i128;
                }
                let in_education = month >= child.education_start_month
                    && child
                        .education_end_month
                        .map(|end| month <= end)
                        .unwrap_or(true);
                if in_education && child.education_monthly_cost > 0 {
                    child_education += child.education_monthly_cost as i128;
                }
            }
        }

        let net = income - expense - child_one_time - child_monthly - child_education;
        balance = (balance + net).clamp(-(MAX_MONEY as i128), MAX_MONEY as i128);
        total_income += income;
        total_expense += expense;
        total_one_time += child_one_time;
        total_child_monthly += child_monthly;
        total_education += child_education;

        // Variação cambial: ganho/perda único sobre o valor estrangeiro.
        if scenario {
            if let Some((fx_month, variation_bps, foreign_brl)) = p.fx {
                if month == fx_month {
                    let delta = round_money(
                        foreign_brl as f64 * variation_bps as f64 / 10_000.0,
                    ) as i128;
                    balance = (balance + delta).clamp(-(MAX_MONEY as i128), MAX_MONEY as i128);
                }
            }
        }

        // Recuperação do choque de mercado: fatias iguais da perda restante
        // nos meses de recuperação após a duração.
        if scenario {
            if let Some((_drop, start, duration, recovery)) = p.market {
                let recovery_start = start + duration;
                if recovery > 0 && month >= recovery_start && month < recovery_start + recovery {
                    let remaining = recovery_start + recovery - month;
                    let restore = if remaining <= 1 {
                        loss_balance
                    } else {
                        round_ratio(loss_balance, remaining as i128)
                    };
                    let restore = restore.clamp(0, loss_balance.max(0));
                    loss_balance -= restore;
                    balance = (balance + restore)
                        .clamp(-(MAX_MONEY as i128), MAX_MONEY as i128);
                }
            }
        }

        if balance < min_balance {
            min_balance = balance;
        }
        if balance < 0 {
            negative_months += 1;
        }
        if month % 12 == 0 || month == p.months {
            yearly.push(json!({
                "month": month,
                "year": (month + 11) / 12,
                "income": clamp_money(income),
                "expense": clamp_money(expense),
                "childOneTimeCost": clamp_money(child_one_time),
                "childMonthlyCost": clamp_money(child_monthly),
                "childEducationCost": clamp_money(child_education),
                "net": clamp_money(net),
                "balanceReal": clamp_money(balance),
                "balanceNominal": nominal_of(balance, month),
            }));
        }
    }

    CashFlowRun {
        final_real: clamp_money(balance),
        total_income: clamp_money(total_income),
        total_expense: clamp_money(total_expense),
        total_child_one_time: clamp_money(total_one_time),
        total_child_monthly: clamp_money(total_child_monthly),
        total_child_education: clamp_money(total_education),
        total_net_flows: clamp_money(
            total_income - total_expense - total_one_time - total_child_monthly - total_education,
        ),
        min_balance_real: clamp_money(min_balance),
        negative_months,
        yearly,
    }
}

fn parse_child_event(raw: &Value, months: i64, prefix: &str) -> Result<ChildEvent, String> {
    let obj = raw
        .as_object()
        .ok_or_else(|| invalid(prefix, "children"))?;
    let get = |name: &str, default: i64, min: i64, max: i64| -> Result<i64, String> {
        int_param(obj, name, default, min, max, prefix)
            .map_err(|_| invalid(prefix, &format!("children.{name}")))
    };
    let start = get("startMonth", 1, 1, 600)?;
    if start > months {
        return Err(invalid(prefix, "children.startMonth"));
    }
    let education_start = get("educationStartMonth", start, 1, 600)?;
    let education_end = match obj.get("educationEndMonth") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_i64()
                .filter(|n| (1..=600).contains(n))
                .ok_or_else(|| invalid(prefix, "children.educationEndMonth"))?,
        ),
    };
    if let Some(end) = education_end {
        if end < education_start {
            return Err(invalid(prefix, "children.educationEndMonth"));
        }
    }
    Ok(ChildEvent {
        start_month: start,
        one_time_cost: get("oneTimeCost", 0, 0, MAX_MONEY)?,
        monthly_cost: get("monthlyCost", 0, 0, MAX_MONEY)?,
        education_monthly_cost: get("educationMonthlyCost", 0, 0, MAX_MONEY)?,
        education_start_month: education_start,
        education_end_month: education_end,
    })
}

pub fn simulate_cash_flow(snap: &Value, action: &Value) -> Result<Value, String> {
    const PREFIX: &str = "Parâmetro de fluxo de caixa inválido";
    let params = params_of(action, PREFIX)?;
    let months = int_param(&params, "months", 120, 1, 600, PREFIX)?;
    let member_id = opt_string_param(&params, "memberId", PREFIX)?
        .unwrap_or_default();

    // Base derivada do snapshot redigido quando o chamador omite valores.
    let derived_income_all = derived_avg_monthly(snap, "income");
    let derived_expense_all = derived_avg_monthly(snap, "expense");
    let (member_income, member_income_source, member_income_partial) =
        derived_income_for_member(snap, &member_id);
    let explicit_income = opt_int_param(&params, &["monthlyIncome"], 0, MAX_MONEY, PREFIX)?;
    let (base_income, income_source) = match explicit_income {
        Some(v) => (v, "parameter"),
        None if !member_id.is_empty() && member_income_source != "none" => {
            (member_income, member_income_source)
        }
        None => match derived_income_all {
            Some(v) => (v, "derived_history"),
            None => (0, "none"),
        },
    };
    let explicit_expense = opt_int_param(&params, &["monthlyExpense"], 0, MAX_MONEY, PREFIX)?;
    let (base_expense, expense_source) = match explicit_expense {
        Some(v) => (v, "parameter"),
        None => match derived_expense_all {
            Some(v) => (v, "derived_history"),
            None => (0, "none"),
        },
    };
    let initial_cash = int_param(
        &params,
        "initialCash",
        snap["summary"]["cash"].as_i64().unwrap_or(0),
        -MAX_MONEY,
        MAX_MONEY,
        PREFIX,
    )?;
    let initial_investments = int_param(
        &params,
        "initialInvestments",
        snap["summary"]["investments"].as_i64().unwrap_or(0).max(0),
        0,
        MAX_MONEY,
        PREFIX,
    )?;
    let foreign_snapshot = foreign_investments_brl(snap);
    let foreign_amount = opt_int_param(&params, &["foreignInvestmentsAmount"], 0, MAX_MONEY, PREFIX)?
        .unwrap_or(foreign_snapshot);

    let annual_return_bps = int_param(&params, "annualReturnBps", 0, MIN_BPS_RETURN, MAX_BPS_RETURN, PREFIX)?;
    let annual_inflation_bps = int_param(&params, "annualInflationBps", 0, 0, 100_000, PREFIX)?;
    let annual_income_growth_bps = int_param(&params, "annualIncomeGrowthBps", 0, MIN_BPS_RETURN, MAX_BPS_RETURN, PREFIX)?;
    let salary_increase_bps = int_param(&params, "salaryIncreaseBps", 0, MIN_BPS_RETURN, MAX_BPS_RETURN, PREFIX)?;
    let salary_increase_month = int_param(&params, "salaryIncreaseMonth", 1, 1, 600, PREFIX)?;
    let expense_reduction_bps = int_param(&params, "expenseReductionBps", 0, 0, 10_000, PREFIX)?;
    let expense_change_month = int_param(&params, "expenseChangeMonth", 1, 1, 600, PREFIX)?;

    let income_loss = match params.get("incomeLoss") {
        None | Some(Value::Null) => None,
        Some(raw) => {
            let obj = raw
                .as_object()
                .ok_or_else(|| invalid(PREFIX, "incomeLoss"))?;
            let start = int_param(obj, "startMonth", 1, 1, 600, PREFIX)
                .map_err(|_| invalid(PREFIX, "incomeLoss.startMonth"))?;
            if start > months {
                return Err(invalid(PREFIX, "incomeLoss.startMonth"));
            }
            let duration = int_param(obj, "durationMonths", 1, 1, 600, PREFIX)
                .map_err(|_| invalid(PREFIX, "incomeLoss.durationMonths"))?;
            let replacement = int_param(obj, "replacementBps", 0, 0, 10_000, PREFIX)
                .map_err(|_| invalid(PREFIX, "incomeLoss.replacementBps"))?;
            Some((start, duration, replacement))
        }
    };

    let children: Vec<ChildEvent> = match params.get("children") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) => {
            if list.len() > 20 {
                return Err(invalid(PREFIX, "children"));
            }
            list.iter()
                .map(|raw| parse_child_event(raw, months, PREFIX))
                .collect::<Result<Vec<_>, _>>()?
        }
        Some(_) => return Err(invalid(PREFIX, "children")),
    };

    let fx = match params.get("fxShock") {
        None | Some(Value::Null) => None,
        Some(raw) => {
            let obj = raw
                .as_object()
                .ok_or_else(|| invalid(PREFIX, "fxShock"))?;
            let variation = match obj.get("variationBps") {
                Some(v) => v
                    .as_i64()
                    .filter(|n| (-10_000..=100_000).contains(n))
                    .ok_or_else(|| invalid(PREFIX, "fxShock.variationBps"))?,
                None => return Err(invalid(PREFIX, "fxShock.variationBps")),
            };
            let month = int_param(obj, "month", 1, 1, 600, PREFIX)
                .map_err(|_| invalid(PREFIX, "fxShock.month"))?;
            if month > months {
                return Err(invalid(PREFIX, "fxShock.month"));
            }
            Some((month, variation, foreign_amount))
        }
    };

    let market = match params.get("marketShock") {
        None | Some(Value::Null) => None,
        Some(raw) => {
            let obj = raw
                .as_object()
                .ok_or_else(|| invalid(PREFIX, "marketShock"))?;
            let drop = match obj.get("dropBps") {
                Some(v) => v
                    .as_i64()
                    .filter(|n| (0..=10_000).contains(n))
                    .ok_or_else(|| invalid(PREFIX, "marketShock.dropBps"))?,
                None => return Err(invalid(PREFIX, "marketShock.dropBps")),
            };
            let start = int_param(obj, "startMonth", 1, 1, 600, PREFIX)
                .map_err(|_| invalid(PREFIX, "marketShock.startMonth"))?;
            if start > months {
                return Err(invalid(PREFIX, "marketShock.startMonth"));
            }
            let duration = int_param(obj, "durationMonths", 1, 1, 600, PREFIX)
                .map_err(|_| invalid(PREFIX, "marketShock.durationMonths"))?;
            let recovery = int_param(obj, "recoveryMonths", 0, 0, 600, PREFIX)
                .map_err(|_| invalid(PREFIX, "marketShock.recoveryMonths"))?;
            Some((drop, start, duration, recovery))
        }
    };

    let cfg = CashFlowParams {
        months,
        base_income,
        base_expense,
        initial_cash,
        initial_investments,
        annual_return_bps,
        annual_inflation_bps,
        annual_income_growth_bps,
        salary_increase_bps,
        salary_increase_month,
        expense_reduction_bps,
        expense_change_month,
        income_loss,
        children,
        fx,
        market,
    };
    let scenario = run_cash_flow(&cfg, true);
    let baseline = run_cash_flow(&cfg, false);
    let final_nominal = round_money(
        scenario.final_real as f64 * annual_factor(annual_inflation_bps, months),
    );
    let baseline_final_nominal = round_money(
        baseline.final_real as f64 * annual_factor(annual_inflation_bps, months),
    );

    // Série unificada base × cenário por ano amostrado.
    let baseline_by_month: HashMap<i64, i64> = baseline
        .yearly
        .iter()
        .filter_map(|y| Some((y["month"].as_i64()?, y["balanceReal"].as_i64()?)))
        .collect();
    let yearly: Vec<Value> = scenario
        .yearly
        .iter()
        .map(|y| {
            let month = y["month"].as_i64().unwrap_or(0);
            let base_real = baseline_by_month.get(&month).copied().unwrap_or(0);
            let real = y["balanceReal"].as_i64().unwrap_or(0);
            json!({
                "month": month,
                "year": y["year"],
                "income": y["income"],
                "expense": y["expense"],
                "childOneTimeCost": y["childOneTimeCost"],
                "childMonthlyCost": y["childMonthlyCost"],
                "childEducationCost": y["childEducationCost"],
                "net": y["net"],
                "balanceReal": real,
                "balanceNominal": y["balanceNominal"],
                "baselineReal": base_real,
                "differenceReal": clamp_money(real as i128 - base_real as i128),
            })
        })
        .collect();

    Ok(json!({
        "parameters": {
            "months": months,
            "memberId": member_id,
            "monthlyIncome": base_income,
            "monthlyExpense": base_expense,
            "initialCash": initial_cash,
            "initialInvestments": initial_investments,
            "annualReturnBps": annual_return_bps,
            "annualInflationBps": annual_inflation_bps,
            "annualIncomeGrowthBps": annual_income_growth_bps,
            "salaryIncreaseBps": salary_increase_bps,
            "salaryIncreaseMonth": salary_increase_month,
            "expenseReductionBps": expense_reduction_bps,
            "expenseChangeMonth": expense_change_month,
            "incomeLoss": income_loss.map(|(s, d, r)| json!({"startMonth": s, "durationMonths": d, "replacementBps": r})),
            "children": cfg.children.iter().map(|c| json!({
                "startMonth": c.start_month,
                "oneTimeCost": c.one_time_cost,
                "monthlyCost": c.monthly_cost,
                "educationMonthlyCost": c.education_monthly_cost,
                "educationStartMonth": c.education_start_month,
                "educationEndMonth": c.education_end_month,
            })).collect::<Vec<_>>(),
            "fxShock": cfg.fx.map(|(m, v, f)| json!({"month": m, "variationBps": v, "foreignInvestmentsAmount": f})),
            "marketShock": cfg.market.map(|(d, s, du, r)| json!({"dropBps": d, "startMonth": s, "durationMonths": du, "recoveryMonths": r})),
        },
        "basis": {
            "monthlyIncomeSource": income_source,
            "monthlyExpenseSource": expense_source,
            "memberIncomeSource": member_income_source,
            "memberIncomePartial": member_income_partial,
            "foreignInvestmentsBrl": foreign_snapshot,
            "foreignInvestmentsSource": if params.get("foreignInvestmentsAmount").is_some_and(|v| !v.is_null()) { "parameter" } else { "portfolio" },
        },
        "scenario": {
            "finalReal": scenario.final_real,
            "finalNominal": final_nominal,
            "totalIncome": scenario.total_income,
            "totalExpense": scenario.total_expense,
            "totalNetFlows": scenario.total_net_flows,
            "childOneTimeTotal": scenario.total_child_one_time,
            "childMonthlyTotal": scenario.total_child_monthly,
            "childEducationTotal": scenario.total_child_education,
            "minBalanceReal": scenario.min_balance_real,
            "negativeMonths": scenario.negative_months,
        },
        "baseline": {
            "finalReal": baseline.final_real,
            "finalNominal": baseline_final_nominal,
            "totalIncome": baseline.total_income,
            "totalExpense": baseline.total_expense,
            "totalNetFlows": baseline.total_net_flows,
            "minBalanceReal": baseline.min_balance_real,
            "negativeMonths": baseline.negative_months,
        },
        "difference": {
            "finalReal": clamp_money(scenario.final_real as i128 - baseline.final_real as i128),
            "finalNominal": clamp_money(final_nominal as i128 - baseline_final_nominal as i128),
            "cumulativeNetFlows": clamp_money(scenario.total_net_flows as i128 - baseline.total_net_flows as i128),
        },
        "yearly": yearly,
        "assumptions": [
            "Fluxos em reais de hoje (termos reais): renda e despesas constantes em poder de compra salvo crescimento/aumento/redução informados; o retorno anual informado é real e a inflação só converte a série para valores nominais.",
            "Choque de mercado: queda percentual única sobre o saldo no mês do choque; a perda fica retida pela duração e retorna em fatias iguais ao longo da recuperação, crescendo com o mesmo retorno real. Novos aportes durante o choque não são chocados.",
            "Choque cambial: variação percentual única sobre o valor em reais dos investimentos estrangeiros (informado ou da carteira visível) no mês indicado.",
            "A base sem choques repete saldo inicial, retorno e fluxos-base, sem aumentos, perdas, filhos nem choques."
        ],
        "limitations": [
            "Modelo educacional determinístico: não prevê salários, preços, câmbio ou mercado; impostos, benefícios trabalhistas, crédito e mudanças de comportamento não são modelados.",
            "Saldo pode ficar negativo no modelo (financiamento implícito, sem juros de cheque especial)."
        ],
    }))
}

// ---------------------------------------------------------------------------
// 5.1c Comparação de carreira
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Proposal {
    label: String,
    source: String,
    monthly_salary: i64,
    weekly_hours_x10: i64,
    benefits_monthly: i64,
    pension_match_bps: i64,
    pension_match_monthly: Option<i64>,
    commuting_monthly: i64,
    expected_annual_raise_bps: i64,
    promotion_raise_bps: Option<i64>,
    promotion_year: Option<i64>,
}

fn proposal_field_i64(
    explicit: &Map<String, Value>,
    base: Option<&Value>,
    names: &[&str],
    min: i64,
    max: i64,
    prefix: &str,
    field_for_error: &str,
) -> Result<Option<i64>, String> {
    for name in names {
        match explicit.get(*name) {
            None | Some(Value::Null) => continue,
            Some(v) => {
                return v
                    .as_i64()
                    .filter(|n| (min..=max).contains(n))
                    .map(Some)
                    .ok_or_else(|| invalid(prefix, field_for_error))
            }
        }
    }
    if let Some(base) = base {
        for name in names {
            if let Some(v) = base.get(*name).and_then(Value::as_i64) {
                if (min..=max).contains(&v) {
                    return Ok(Some(v));
                }
            }
        }
        // `weeklyHoursX10` legado pode vir só como `weeklyHours` no perfil.
        if names.contains(&"weeklyHoursX10") {
            if let Some(v) = base.get("weeklyHours").and_then(Value::as_i64) {
                let x10 = v.saturating_mul(10);
                if (min..=max).contains(&x10) {
                    return Ok(Some(x10));
                }
            }
        }
    }
    Ok(None)
}

fn resolve_proposal(
    snap: &Value,
    raw: &Value,
    top_member_id: &str,
    top_profile_id: &str,
    is_current: bool,
    prefix: &str,
) -> Result<Proposal, String> {
    let empty = Map::new();
    let explicit = if raw.is_null() {
        Some(&empty)
    } else {
        raw.as_object()
    };
    let explicit = match explicit {
        Some(map) => map,
        None => return Err(invalid(prefix, if is_current { "current" } else { "alternative" })),
    };

    // Base: perfil explícito, perfil do integrante ou renda derivada.
    let mut base_profile: Option<Value> = None;
    let mut source = "parameters";
    let explicit_profile_id = opt_string_param(explicit, "employmentProfileId", prefix)?
        .filter(|s| !s.is_empty());
    let profile_id = explicit_profile_id
        .clone()
        .or_else(|| if is_current && !top_profile_id.is_empty() { Some(top_profile_id.to_owned()) } else { None });
    if let Some(pid) = profile_id {
        base_profile = snap_arr(snap, "employmentProfiles")
            .iter()
            .find(|p| snap_id(p) == pid)
            .cloned();
        if base_profile.is_none() {
            return Err(invalid(prefix, "employmentProfileId"));
        }
        source = "employment_profile";
    }
    let member_id = opt_string_param(explicit, "memberId", prefix)?
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| top_member_id.to_owned());
    if base_profile.is_none() && !member_id.is_empty() {
        if let Some(profile) = employment_profile_for_member(snap, &member_id) {
            base_profile = Some(profile.clone());
            source = "employment_profile";
        }
    }
    let derived_salary = if base_profile.is_none() && !member_id.is_empty() {
        let (amount, src, _partial) = derived_income_for_member(snap, &member_id);
        if src == "transactions_90d" && amount > 0 {
            source = "derived_transactions";
            Some(amount)
        } else {
            None
        }
    } else {
        None
    };
    let base_ref = base_profile.as_ref();

    let label = opt_string_param(explicit, "label", prefix)?
        .filter(|s| !s.is_empty())
        .or_else(|| {
            base_ref
                .and_then(|p| p["employer"].as_str())
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_owned())
        })
        .unwrap_or_else(|| if is_current { "Atual".to_owned() } else { "Alternativa".to_owned() });
    if label.chars().count() > 60 {
        return Err(invalid(prefix, "label"));
    }

    let monthly_salary = proposal_field_i64(
        explicit, base_ref, &["monthlySalary"], 0, MAX_MONEY, prefix, "monthlySalary",
    )?
    .or(derived_salary)
    .ok_or_else(|| invalid(prefix, "monthlySalary"))?;
    let weekly_hours_x10 = proposal_field_i64(
        explicit,
        base_ref,
        &["weeklyHoursX10"],
        1,
        1680,
        prefix,
        "weeklyHoursX10",
    )?
    .unwrap_or(400);
    // `weeklyHours` inteiro ou decimal de uma casa (ex.: 40.5) também é
    // aceito na proposta e prevalece sobre `weeklyHoursX10` quando presente.
    let weekly_hours_x10 = match explicit.get("weeklyHours") {
        None | Some(Value::Null) => weekly_hours_x10,
        Some(v) => {
            let tenths = match v {
                Value::Number(n) => n
                    .as_f64()
                    .filter(|f| ((f * 10.0).fract()).abs() < 1e-9)
                    .map(|f| (f * 10.0).round() as i64)
                    .filter(|n| (1..=1680).contains(n)),
                _ => None,
            };
            tenths.ok_or_else(|| invalid(prefix, "weeklyHours"))?
        }
    };
    let benefits_monthly = proposal_field_i64(
        explicit, base_ref, &["benefitsMonthly"], 0, MAX_MONEY, prefix, "benefitsMonthly",
    )?
    .unwrap_or(0);
    let pension_match_bps = proposal_field_i64(
        explicit, base_ref, &["pensionMatchBps"], 0, 10_000, prefix, "pensionMatchBps",
    )?
    .unwrap_or(0);
    let pension_match_monthly = proposal_field_i64(
        explicit,
        base_ref,
        &["pensionMatchMonthly"],
        0,
        MAX_MONEY,
        prefix,
        "pensionMatchMonthly",
    )?;
    let commuting_monthly = proposal_field_i64(
        explicit,
        base_ref,
        &["commutingMonthlyCost", "commutingMonthly"],
        0,
        MAX_MONEY,
        prefix,
        "commutingMonthlyCost",
    )?
    .unwrap_or(0);
    let expected_annual_raise_bps = proposal_field_i64(
        explicit,
        base_ref,
        &["expectedAnnualRaiseBps", "promotionExpectationBps"],
        MIN_BPS_RETURN,
        MAX_BPS_RETURN,
        prefix,
        "expectedAnnualRaiseBps",
    )?
    .unwrap_or(0);
    let promotion_raise_bps = proposal_field_i64(
        explicit,
        base_ref,
        &["promotionRaiseBps"],
        MIN_BPS_RETURN,
        MAX_BPS_RETURN,
        prefix,
        "promotionRaiseBps",
    )?;
    let promotion_year = proposal_field_i64(
        explicit, base_ref, &["promotionYear"], 1, 40, prefix, "promotionYear",
    )?;
    if promotion_raise_bps.is_some() != promotion_year.is_some()
        && (explicit.contains_key("promotionRaiseBps") || explicit.contains_key("promotionYear"))
    {
        return Err(invalid(prefix, "promotionYear"));
    }

    Ok(Proposal {
        label,
        source: source.to_owned(),
        monthly_salary,
        weekly_hours_x10,
        benefits_monthly,
        pension_match_bps,
        pension_match_monthly,
        commuting_monthly,
        expected_annual_raise_bps,
        promotion_raise_bps,
        promotion_year,
    })
}

fn proposal_json(p: &Proposal) -> Value {
    json!({
        "label": p.label,
        "source": p.source,
        "monthlySalary": p.monthly_salary,
        "weeklyHoursX10": p.weekly_hours_x10,
        "benefitsMonthly": p.benefits_monthly,
        "pensionMatchBps": p.pension_match_bps,
        "pensionMatchMonthly": p.pension_match_monthly,
        "commutingMonthlyCost": p.commuting_monthly,
        "expectedAnnualRaiseBps": p.expected_annual_raise_bps,
        "promotionRaiseBps": p.promotion_raise_bps,
        "promotionYear": p.promotion_year,
    })
}

struct ProposalOutcome {
    json: Value,
    ten_year_wealth: i64,
    ten_year_wealth_nominal: i64,
    ten_year_cash: i64,
    annual_cash_year1: i64,
    annual_total_comp_year1: i64,
    hourly_salary: i64,
    hourly_total: i64,
}

fn evaluate_proposal(
    p: &Proposal,
    years: i64,
    annual_return_bps: i64,
    annual_inflation_bps: i64,
) -> ProposalOutcome {
    let monthly_return = monthly_rate(annual_return_bps);
    let mut wealth: i128 = 0;
    let mut cash: i128 = 0;
    let mut yearly: Vec<Value> = Vec::new();
    let mut year1 = (0i128, 0i128, 0i128, 0i128, 0i128);
    for year in 1..=years {
        let raise_factor = (1.0 + p.expected_annual_raise_bps as f64 / 10_000.0)
            .powf((year - 1) as f64);
        let promo_factor = match (p.promotion_raise_bps, p.promotion_year) {
            (Some(bps), Some(from_year)) if year >= from_year => {
                1.0 + bps as f64 / 10_000.0
            }
            _ => 1.0,
        };
        let factor = raise_factor * promo_factor;
        let salary_m = round_nonneg_money(p.monthly_salary as f64 * factor) as i128;
        let benefits_m = round_nonneg_money(p.benefits_monthly as f64 * factor) as i128;
        let pension_m: i128 = match p.pension_match_monthly {
            Some(abs) => round_nonneg_money(abs as f64 * factor) as i128,
            None => round_ratio(salary_m * p.pension_match_bps as i128, 10_000),
        };
        let commuting_m = p.commuting_monthly as i128;
        let net_cash_m = salary_m + benefits_m - commuting_m;
        let net_wealth_m = net_cash_m + pension_m;
        for _ in 0..12 {
            wealth = (round_money(wealth as f64 * (1.0 + monthly_return)) as i128 + net_wealth_m)
                .clamp(0, MAX_MONEY as i128 * 4);
            cash = (round_money(cash as f64 * (1.0 + monthly_return)) as i128 + net_cash_m)
                .clamp(0, MAX_MONEY as i128 * 4);
        }
        if year == 1 {
            year1 = (salary_m, benefits_m, pension_m, commuting_m, net_cash_m);
        }
        let wealth_i = clamp_money(wealth);
        yearly.push(json!({
            "year": year,
            "monthlySalary": clamp_money(salary_m),
            "monthlyBenefits": clamp_money(benefits_m),
            "monthlyPensionMatch": clamp_money(pension_m),
            "monthlyCommutingCost": clamp_money(commuting_m),
            "monthlyNetCash": clamp_money(net_cash_m),
            "monthlyNetWealth": clamp_money(net_wealth_m),
            "cumulativeWealthReal": wealth_i,
            "cumulativeWealthNominal": round_money(wealth_i as f64 * annual_factor(annual_inflation_bps, year * 12)),
            "cumulativeCashReal": clamp_money(cash),
        }));
    }
    let annual_hours_x10: i128 = p.weekly_hours_x10 as i128 * 52;
    let hourly = |monthly: i128| -> i64 {
        if annual_hours_x10 <= 0 {
            0
        } else {
            round_ratio(monthly * 12 * 10, annual_hours_x10) as i64
        }
    };
    let (salary1, benefits1, pension1, _commuting1, net_cash1) = year1;
    let total_comp1 = salary1 + benefits1 + pension1;
    let ten_year_wealth = clamp_money(wealth);
    ProposalOutcome {
        json: json!({
            "label": p.label,
            "source": p.source,
            "monthlySalary": p.monthly_salary,
            "weeklyHoursX10": p.weekly_hours_x10,
            "benefitsMonthly": p.benefits_monthly,
            "pensionMatchBps": p.pension_match_bps,
            "pensionMatchMonthly": p.pension_match_monthly,
            "commutingMonthlyCost": p.commuting_monthly,
            "expectedAnnualRaiseBps": p.expected_annual_raise_bps,
            "promotionRaiseBps": p.promotion_raise_bps,
            "promotionYear": p.promotion_year,
            "monthlyPensionMatchYear1": clamp_money(pension1),
            "monthlyTotalCompYear1": clamp_money(total_comp1),
            "monthlyNetCashYear1": clamp_money(net_cash1),
            "hourlySalaryCents": hourly(salary1),
            "hourlyTotalCompCents": hourly(total_comp1),
            "annualCashCents": clamp_money(net_cash1 * 12),
            "annualTotalCompCents": clamp_money(total_comp1 * 12),
            "annualCommutingCents": clamp_money(p.commuting_monthly as i128 * 12),
            "wealthImpactCents": ten_year_wealth,
            "wealthImpactNominalCents": round_money(ten_year_wealth as f64 * annual_factor(annual_inflation_bps, years * 12)),
            "cashImpactCents": clamp_money(cash),
            "yearly": yearly.clone(),
        }),
        ten_year_wealth,
        ten_year_wealth_nominal: round_money(
            ten_year_wealth as f64 * annual_factor(annual_inflation_bps, years * 12),
        ),
        ten_year_cash: clamp_money(cash),
        annual_cash_year1: clamp_money(net_cash1 * 12),
        annual_total_comp_year1: clamp_money(total_comp1 * 12),
        hourly_salary: hourly(salary1),
        hourly_total: hourly(total_comp1),
    }
}

fn goal_impact(snap: &Value, monthly_cash_diff: i64) -> Value {
    let today = snap_today(snap);
    let mut entries: Vec<Value> = Vec::new();
    let mut skipped = 0i64;
    for goal in snap_arr(snap, "goals") {
        let goal_id = snap_id(goal);
        if goal_id.is_empty() {
            continue;
        }
        let progress = &snap["goalProgress"][goal_id];
        let current_brl = progress["currentBrl"].as_i64();
        let target_brl = progress["correctedTargetBrl"]
            .as_i64()
            .or_else(|| progress["targetBrl"].as_i64());
        let (Some(current_brl), Some(target_brl)) = (current_brl, target_brl) else {
            skipped += 1;
            continue;
        };
        let planned = progress["plannedMonthlyBrl"]
            .as_i64()
            .or_else(|| goal["plannedMonthlyContribution"].as_i64())
            .unwrap_or(0)
            .max(0);
        let with_alternative = (planned as i128 + monthly_cash_diff as i128).max(0) as i64;
        let deadline = NaiveDate::parse_from_str(goal["deadline"].as_str().unwrap_or(""), "%Y-%m-%d").ok();
        let (months_to_deadline, projected_current, projected_alt, reaches_current, reaches_alt) =
            match deadline {
                Some(d) => {
                    let m = months_between(today, d).max(0);
                    let pc = clamp_money(current_brl as i128 + planned as i128 * m as i128);
                    let pa = clamp_money(current_brl as i128 + with_alternative as i128 * m as i128);
                    (Some(m), Some(pc), Some(pa), Some(pc >= target_brl), Some(pa >= target_brl))
                }
                None => (None, None, None, None, None),
            };
        entries.push(json!({
            "goalId": goal_id,
            "name": goal["name"].as_str(),
            "currentBrl": current_brl,
            "targetBrl": target_brl,
            "plannedMonthlyBrl": planned,
            "plannedMonthlyWithAlternativeBrl": with_alternative,
            "monthsToDeadline": months_to_deadline,
            "projectedWithCurrentBrl": projected_current,
            "projectedWithAlternativeBrl": projected_alt,
            "reachesWithCurrent": reaches_current,
            "reachesWithAlternative": reaches_alt,
        }));
    }
    let available = !entries.is_empty();
    json!({
        "available": available,
        "reason": if available {
            Value::Null
        } else {
            json!("Sem objetivos visíveis com valores em reais no snapshot redigido.")
        },
        "monthlyCashDifferenceCents": monthly_cash_diff,
        "skippedGoals": skipped,
        "goals": entries,
    })
}

pub fn simulate_career(snap: &Value, action: &Value) -> Result<Value, String> {
    const PREFIX: &str = "Parâmetro de carreira inválido";
    let params = params_of(action, PREFIX)?;
    let top_member_id = opt_string_param(&params, "memberId", PREFIX)?.unwrap_or_default();
    let top_profile_id = opt_string_param(&params, "employmentProfileId", PREFIX)?
        .unwrap_or_default();
    let years = int_param(&params, "years", 10, 1, 40, PREFIX)?;
    let annual_return_bps = int_param(&params, "annualReturnBps", 0, MIN_BPS_RETURN, MAX_BPS_RETURN, PREFIX)?;
    let annual_inflation_bps = int_param(&params, "annualInflationBps", 0, 0, 100_000, PREFIX)?;

    let current_raw = params.get("current").cloned().unwrap_or(Value::Null);
    let alternative_raw = params.get("alternative").cloned().unwrap_or(Value::Null);
    let current = resolve_proposal(snap, &current_raw, &top_member_id, &top_profile_id, true, PREFIX)?;
    let alternative = resolve_proposal(
        snap,
        &alternative_raw,
        &top_member_id,
        "",
        false,
        PREFIX,
    )?;

    let cur = evaluate_proposal(&current, years, annual_return_bps, annual_inflation_bps);
    let alt = evaluate_proposal(&alternative, years, annual_return_bps, annual_inflation_bps);
    let wealth_diff = clamp_money(alt.ten_year_wealth as i128 - cur.ten_year_wealth as i128);
    let monthly_cash_diff = clamp_money(
        (alt.annual_cash_year1 as i128 - cur.annual_cash_year1 as i128) / 12,
    );
    let better = if wealth_diff > 0 {
        "alternative"
    } else if wealth_diff < 0 {
        "current"
    } else {
        "tie"
    };

    Ok(json!({
        "parameters": {
            "memberId": if top_member_id.is_empty() { Value::Null } else { json!(top_member_id) },
            "employmentProfileId": if top_profile_id.is_empty() { Value::Null } else { json!(top_profile_id) },
            "years": years,
            "annualReturnBps": annual_return_bps,
            "annualInflationBps": annual_inflation_bps,
            "current": proposal_json(&current),
            "alternative": proposal_json(&alternative),
        },
        "current": cur.json,
        "alternative": alt.json,
        "comparison": {
            "annualCashDifferenceCents": clamp_money(alt.annual_cash_year1 as i128 - cur.annual_cash_year1 as i128),
            "annualTotalCompDifferenceCents": clamp_money(alt.annual_total_comp_year1 as i128 - cur.annual_total_comp_year1 as i128),
            "hourlySalaryDifferenceCents": clamp_money(alt.hourly_salary as i128 - cur.hourly_salary as i128),
            "hourlyTotalCompDifferenceCents": clamp_money(alt.hourly_total as i128 - cur.hourly_total as i128),
            "wealthImpactDifferenceCents": wealth_diff,
            "wealthImpactDifferenceNominalCents": clamp_money(alt.ten_year_wealth_nominal as i128 - cur.ten_year_wealth_nominal as i128),
            "cashImpactDifferenceCents": clamp_money(alt.ten_year_cash as i128 - cur.ten_year_cash as i128),
            "betterOption": better,
        },
        "goalImpact": goal_impact(snap, monthly_cash_diff),
        "assumptions": [
            "Contrapartida de previdência entra no impacto patrimonial (investida), mas não no caixa mensal disponível; quando informada em valor absoluto (`pensionMatchMonthly`), ela prevalece sobre o cálculo em bps do salário.",
            "Reajuste anual esperado e promoção pontual incidem sobre salário, benefícios e contrapartida a partir do ano indicado; custos de deslocamento ficam constantes em reais de hoje.",
            "Impacto patrimonial acumula o fluxo mensal ao fim do mês com o retorno real informado (padrão zero); valores nominais vêm da inflação informada."
        ],
        "limitations": [
            "Não considera impostos sobre salário/benefícios, custo de vida por proposta, estabilidade, satisfação pessoal nem probabilidades reais de promoção — as premissas são informadas pelo usuário.",
            "O impacto nos objetivos soma o aporte planejado à diferença mensal de caixa do primeiro ano, sem retorno, até o prazo de cada meta visível."
        ],
    }))
}

// ---------------------------------------------------------------------------
// 5.1d Monte Carlo de aposentadoria com retiradas
// ---------------------------------------------------------------------------

pub fn simulate_retirement_monte_carlo(action: &Value) -> Result<Value, String> {
    const PREFIX: &str = "Parâmetro de Monte Carlo de aposentadoria inválido";
    let params = params_of(action, PREFIX)?;
    let current_age = int_param(&params, "currentAge", 30, 0, 120, PREFIX)?;
    let retirement_age = int_param(&params, "retirementAge", 65, 0, 120, PREFIX)?;
    let life_expectancy = int_param(&params, "lifeExpectancy", 90, 0, 120, PREFIX)?;
    if retirement_age <= current_age {
        return Err(invalid(PREFIX, "retirementAge"));
    }
    if life_expectancy <= retirement_age {
        return Err(invalid(PREFIX, "lifeExpectancy"));
    }
    let current_amount = int_param(&params, "currentAmount", 0, 0, MAX_MONEY, PREFIX)?;
    let monthly_contribution = int_param(&params, "monthlyContribution", 0, 0, MAX_MONEY, PREFIX)?;
    let monthly_expense = int_param(&params, "monthlyExpense", 0, 0, MAX_MONEY, PREFIX)?;
    let other_income = int_param(&params, "otherIncome", 0, 0, MAX_MONEY, PREFIX)?;
    let annual_return = int_param(&params, "annualReturnBps", 400, MIN_BPS_RETURN, MAX_BPS_RETURN, PREFIX)?;
    let retirement_return = int_param(&params, "retirementReturnBps", annual_return, MIN_BPS_RETURN, MAX_BPS_RETURN, PREFIX)?;
    let annual_vol = int_param(&params, "annualVolatilityBps", 1000, 0, 10_000, PREFIX)?;
    let retirement_vol = int_param(&params, "retirementVolatilityBps", annual_vol, 0, 10_000, PREFIX)?;
    let annual_inflation_bps = int_param(&params, "annualInflationBps", 0, 0, 100_000, PREFIX)?;
    let simulations = int_param(&params, "simulations", 1000, 100, 20_000, PREFIX)?;
    let seed = seed_param(&params, PREFIX)?;
    let unemployment: Option<super::planning_advanced::Unemployment> =
        parse_unemployment(&params, PREFIX)?;

    let months_to_ret = (retirement_age - current_age) * 12;
    let months_in_ret = (life_expectancy - retirement_age) * 12;
    let withdrawal = (monthly_expense as i128 - other_income as i128).max(0) as i64;
    let mean_acc = monthly_rate(annual_return);
    let mean_ret = monthly_rate(retirement_return);
    let sigma_acc = (annual_vol as f64 / 10_000.0) / (12.0f64).sqrt();
    let sigma_ret = (retirement_vol as f64 / 10_000.0) / (12.0f64).sqrt();

    let mut rng = SplitMix64::new(seed);
    let mut episodes: i64 = 0;
    let mut unemployed_months: i64 = 0;
    let mut finals: Vec<i64> = Vec::with_capacity(simulations as usize);
    let mut depletion_ages: Vec<i64> = Vec::new();
    let mut lasts_count: i64 = 0;

    for _ in 0..simulations {
        let mut balance: i128 = current_amount as i128;
        let mut employed = true;
        let mut unemployment_remaining: i64 = 0;
        let mut depleted_age: Option<i64> = None;
        for _month in 1..=months_to_ret {
            let ret = if sigma_acc == 0.0 {
                mean_acc.clamp(-0.999_999, 10.0)
            } else {
                (mean_acc + sigma_acc * rng.next_normal()).clamp(-0.999_999, 10.0)
            };
            let contribution = match &unemployment {
                Some(u) => u.monthly_contribution(
                    monthly_contribution,
                    &mut rng,
                    &mut employed,
                    &mut unemployment_remaining,
                    &mut episodes,
                    &mut unemployed_months,
                ),
                None => monthly_contribution,
            };
            let grown = round_money(balance as f64 * (1.0 + ret)) as i128;
            balance = (grown + contribution as i128).clamp(0, MAX_MONEY as i128);
        }
        let mut depletion_month: Option<i64> = None;
        for k in 1..=months_in_ret {
            let ret = if sigma_ret == 0.0 {
                mean_ret.clamp(-0.999_999, 10.0)
            } else {
                (mean_ret + sigma_ret * rng.next_normal()).clamp(-0.999_999, 10.0)
            };
            let grown = round_money(balance as f64 * (1.0 + ret)) as i128;
            let next = grown - withdrawal as i128;
            if next < 0 {
                depletion_month = Some(k);
                balance = 0;
                break;
            }
            balance = next.clamp(0, MAX_MONEY as i128);
        }
        match depletion_month {
            Some(k) => {
                let age = retirement_age + (k - 1) / 12;
                depleted_age = Some(age);
                depletion_ages.push(age);
            }
            None => lasts_count += 1,
        }
        let _ = depleted_age;
        finals.push(balance as i64);
    }

    finals.sort_unstable();
    depletion_ages.sort_unstable();
    let total_months = months_to_ret + months_in_ret;
    let inflation_factor = annual_factor(annual_inflation_bps, total_months);
    let lasts_bps = round_ratio(10_000i128 * lasts_count as i128, simulations as i128) as i64;
    let sum: i128 = finals.iter().map(|v| *v as i64 as i128).sum();
    let pct = |p: f64| percentile(&finals, p);
    let depletion_pct = |p: f64| -> Option<i64> {
        if depletion_ages.is_empty() {
            None
        } else {
            Some(percentile(&depletion_ages, p))
        }
    };

    Ok(json!({
        "parameters": {
            "currentAge": current_age,
            "retirementAge": retirement_age,
            "lifeExpectancy": life_expectancy,
            "currentAmount": current_amount,
            "monthlyContribution": monthly_contribution,
            "monthlyExpense": monthly_expense,
            "otherIncome": other_income,
            "annualReturnBps": annual_return,
            "retirementReturnBps": retirement_return,
            "annualVolatilityBps": annual_vol,
            "retirementVolatilityBps": retirement_vol,
            "annualInflationBps": annual_inflation_bps,
            "simulations": simulations,
            "seed": seed,
            "unemployment": unemployment.as_ref().map(|u| u.to_json()),
        },
        "unemployment": unemployment.as_ref().map(|u| {
            let mut summary = u.to_json();
            if let Some(obj) = summary.as_object_mut() {
                obj.insert("episodes".into(), json!(episodes));
                obj.insert("unemployedMonths".into(), json!(unemployed_months));
            }
            summary
        }),
        "lastsBps": lasts_bps,
        "depletedBps": 10_000 - lasts_bps,
        "lastsCount": lasts_count,
        "depletedCount": simulations - lasts_count,
        "percentiles": {
            "p5": pct(0.05), "p10": pct(0.10), "p25": pct(0.25),
            "p50": pct(0.50), "p75": pct(0.75), "p90": pct(0.90), "p95": pct(0.95),
        },
        "percentilesNominal": {
            "p50": round_nonneg_money(pct(0.50) as f64 * inflation_factor),
        },
        "meanFinal": clamp_nonneg_money(round_ratio(sum, simulations as i128)),
        "minFinal": finals.first().copied().unwrap_or(0),
        "maxFinal": finals.last().copied().unwrap_or(0),
        "depletionAgePercentiles": {
            "p10": depletion_pct(0.10),
            "p50": depletion_pct(0.50),
            "p90": depletion_pct(0.90),
        },
        "medianDepletionAge": depletion_pct(0.50),
        "assumptions": [
            "Retornos mensais independentes com distribuição normal em termos reais, na acumulação e nas retiradas; aportes ao fim do mês até aposentar e retiradas ao fim do mês depois, como no planejador determinístico.",
            "Os recursos duram quando o saldo não fica negativo até a expectativa de vida; a idade de esgotamento é a idade no mês em que a retirada excede o saldo crescido."
        ],
        "limitations": [
            "Não é previsão de mercado nem de longevidade individual; não considera impostos, custos, mudanças de gasto/renda ou mortalidade. Com volatilidade zero e sem desemprego, coincide com o planejador determinístico de aposentadoria."
        ],
    }))
}

// ---------------------------------------------------------------------------
// 7.4 Perda de renda de um integrante (Fase 7A)
// ---------------------------------------------------------------------------

/// Despesa mensal atribuída ao integrante nos últimos 90 dias (centavos BRL):
/// mesma atribuição da renda derivada — `memberId` do lançamento (exigido
/// como titular em conta multi-titular) ou o titular único da conta.
fn attributed_expense_for_member(snap: &Value, member_id: &str) -> (i64, bool) {
    if member_id.is_empty() {
        return (0, false);
    }
    let today = snap_today(snap);
    let from = today.checked_sub_days(chrono::Days::new(89)).unwrap_or(today);
    let mut accounts: HashMap<String, &Value> = HashMap::new();
    for account in snap_arr(snap, "accounts") {
        accounts.insert(snap_id(account).to_owned(), account);
    }
    let holders_of = |account: &Value| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        if let Some(list) = account["memberIds"].as_array() {
            for entry in list {
                if let Some(s) = entry.as_str().filter(|v| !v.is_empty()) {
                    if !out.iter().any(|x| x == s) {
                        out.push(s.to_owned());
                    }
                }
            }
        }
        if out.is_empty() {
            if let Some(s) = account["memberId"].as_str().filter(|v| !v.is_empty()) {
                out.push(s.to_owned());
            }
        }
        out
    };
    let mut total: i128 = 0;
    let mut partial = false;
    for tx in snap_arr(snap, "transactions") {
        if tx["kind"].as_str() != Some("expense") {
            continue;
        }
        if matches!(tx["status"].as_str(), Some("planned" | "cancelled")) {
            continue;
        }
        let Some(date) = NaiveDate::parse_from_str(tx["date"].as_str().unwrap_or(""), "%Y-%m-%d").ok() else {
            continue;
        };
        if date < from || date > today {
            continue;
        }
        let attributed: Option<String> = match accounts.get(tx["accountId"].as_str().unwrap_or("")) {
            Some(account) => {
                let holders = holders_of(account);
                let from_tx = tx["memberId"].as_str().filter(|s| !s.is_empty());
                match from_tx {
                    Some(m) if holders.len() > 1 => {
                        if holders.iter().any(|h| h == m) { Some(m.to_owned()) } else { None }
                    }
                    Some(m) => Some(m.to_owned()),
                    None if holders.len() == 1 => Some(holders[0].clone()),
                    None => None,
                }
            }
            None => tx["memberId"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
        };
        if attributed.as_deref() != Some(member_id) {
            continue;
        }
        match tx["amountBrl"].as_i64() {
            Some(brl) if brl > 0 => total += brl as i128,
            _ => partial = true,
        }
    }
    if total <= 0 {
        (0, partial)
    } else {
        (round_ratio(total, 3) as i64, partial)
    }
}

fn ceil_nonneg(num: i128, den: i128) -> Option<i64> {
    if den <= 0 {
        None
    } else if num <= 0 {
        Some(0)
    } else {
        Some(((num + den - 1) / den).clamp(0, MAX_MONEY as i128) as i64)
    }
}

/// Simulação de perda de renda de um integrante (somente leitura).
///
/// Renda do integrante: parâmetro → vínculo empregatício visível →
/// lançamentos dos últimos 90 dias (`derived_income_for_member`). Renda da
/// casa: parâmetro → média de `monthlyHistory` → soma das rendas derivadas
/// dos integrantes; a renda dos demais é a diferença (nunca negativa).
/// Despesa da casa: parâmetro → média do histórico. Reserva: parâmetro →
/// objetivo(s) `emergency` visíveis (valor atual em BRL, como no
/// diagnóstico) → caixa positivo + investimentos de liquidez imediata.
/// Meses cobertos = meses completos de falta mensal pagos pela reserva.
pub fn simulate_income_loss(snap: &Value, action: &Value) -> Result<Value, String> {
    const PREFIX: &str = "Parâmetro de perda de renda inválido";
    let params = params_of(action, PREFIX)?;
    let member_id = opt_string_param(&params, "memberId", PREFIX)?
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid(PREFIX, "memberId"))?;
    let member = snap_arr(snap, "members")
        .iter()
        .find(|m| snap_id(m) == member_id)
        .ok_or_else(|| invalid(PREFIX, "memberId"))?;
    let member_name = member["name"].as_str().unwrap_or("").to_owned();

    let duration = int_param(&params, "durationMonths", 6, 1, 600, PREFIX)?;
    let start_month = int_param(&params, "startMonth", 1, 1, 600, PREFIX)?;
    let replacement_bps = opt_int_param(&params, &["replacementBps"], 0, 10_000, PREFIX)?.unwrap_or(0);
    let expense_reduction_bps = int_param(&params, "expenseReductionBps", 0, 0, 10_000, PREFIX)?;

    // Renda do integrante.
    let (derived_income, derived_source, derived_partial) = derived_income_for_member(snap, &member_id);
    let explicit_income = opt_int_param(&params, &["monthlyIncome", "memberMonthlyIncome"], 0, MAX_MONEY, PREFIX)?;
    let (member_income, member_income_source, member_income_partial) = match explicit_income {
        Some(v) => (v, "parameter", false),
        None => (derived_income, derived_source, derived_partial),
    };

    // Renda total da casa.
    let explicit_household = opt_int_param(
        &params,
        &["householdIncome", "totalMonthlyIncome", "monthlyHouseholdIncome"],
        0,
        MAX_MONEY,
        PREFIX,
    )?;
    let (household_income, household_income_source) = match explicit_household {
        Some(v) => (v, "parameter"),
        None => match derived_avg_monthly(snap, "income") {
            Some(v) => (v, "derived_history"),
            None => {
                let mut sum: i128 = 0;
                for m in snap_arr(snap, "members") {
                    let (amount, source, _) = derived_income_for_member(snap, snap_id(m));
                    if source != "none" && amount > 0 {
                        sum += amount as i128;
                    }
                }
                if sum > 0 {
                    (clamp_nonneg_money(sum), "sum_member_incomes")
                } else {
                    (0, "none")
                }
            }
        },
    };

    // Despesa mensal da casa.
    let explicit_expense = opt_int_param(&params, &["monthlyExpense", "householdExpense"], 0, MAX_MONEY, PREFIX)?;
    let (household_expense, household_expense_source) = match explicit_expense {
        Some(v) => (v, "parameter"),
        None => match derived_avg_monthly(snap, "expense") {
            Some(v) => (v, "derived_history"),
            None => (0, "none"),
        },
    };

    // Reserva de emergência.
    let explicit_reserve = opt_int_param(
        &params,
        &["emergencyReserveCents", "reserveCents", "emergencyReserve"],
        0,
        MAX_MONEY,
        PREFIX,
    )?;
    let mut reserve_partial = false;
    let (reserve, reserve_source, emergency_goal_ids): (i64, &'static str, Vec<String>) = match explicit_reserve {
        Some(v) => (v, "parameter", Vec::new()),
        None => {
            let emergency_goals: Vec<&Value> = snap_arr(snap, "goals")
                .iter()
                .filter(|g| g["goalKind"].as_str() == Some("emergency"))
                .collect();
            if !emergency_goals.is_empty() {
                let mut sum: i128 = 0;
                let mut ids: Vec<String> = Vec::new();
                let mut partial = false;
                for goal in &emergency_goals {
                    let gid = snap_id(goal).to_owned();
                    ids.push(gid.clone());
                    let progress = &snap["goalProgress"][&gid];
                    let current = progress["currentBrl"].as_i64().or_else(|| {
                        if matches!(progress["currency"].as_str(), None | Some("BRL")) {
                            progress["current"].as_i64()
                        } else {
                            None
                        }
                    });
                    match current {
                        Some(v) if v > 0 => sum += v as i128,
                        Some(_) => {}
                        None => partial = true,
                    }
                }
                reserve_partial = partial;
                (clamp_nonneg_money(sum), "emergency_goal", ids)
            } else {
                // Recursos líquidos como no diagnóstico: caixa positivo +
                // investimentos de liquidez imediata (sem presumir o resto).
                let mut liquid: i128 = 0;
                for row in snap["portfolio"]["rows"].as_array().cloned().unwrap_or_default() {
                    match row["kind"].as_str().unwrap_or("") {
                        "account" => match row["brl"].as_i64() {
                            Some(v) if v > 0 => liquid += v as i128,
                            Some(_) => {}
                            None => reserve_partial = true,
                        },
                        "investment" => match row["brl"].as_i64() {
                            Some(v) if v > 0
                                && super::planning::liquidity_level(row["liquidity"].as_str().unwrap_or("")) == Some(1) =>
                            {
                                liquid += v as i128
                            }
                            Some(_) => {}
                            None => reserve_partial = true,
                        },
                        _ => {}
                    }
                }
                (clamp_nonneg_money(liquid), "liquid_funds", Vec::new())
            }
        }
    };

    let (attributed_expense, attributed_partial) = attributed_expense_for_member(snap, &member_id);
    // Parcela da despesa compartilhada pela divisão registrada (proporção
    // da parte do integrante no relatório sobre a visão redigida).
    let member_share_monthly: Option<i64> = snap["expenseSplit"]["members"]
        .as_array()
        .and_then(|rows| {
            let total_share: i128 = rows.iter().map(|r| r["share"].as_i64().unwrap_or(0) as i128).sum();
            if total_share <= 0 {
                return None;
            }
            let mine = rows
                .iter()
                .find(|r| r["memberId"].as_str() == Some(member_id.as_str()))
                .map(|r| r["share"].as_i64().unwrap_or(0))?;
            Some(round_ratio(household_expense as i128 * mine as i128, total_share) as i64)
        });

    let other_income = (household_income as i128 - member_income as i128).max(0) as i64;
    let member_income_during = round_ratio(member_income as i128 * replacement_bps as i128, 10_000) as i64;
    let income_during = clamp_nonneg_money(other_income as i128 + member_income_during as i128);
    let expense_during = round_ratio(
        household_expense as i128 * (10_000 - expense_reduction_bps) as i128,
        10_000,
    ) as i64;
    let lost_monthly = (member_income as i128 - member_income_during as i128).max(0) as i64;
    let shortfall_monthly = (expense_during as i128 - income_during as i128).max(0) as i64;
    let surplus_monthly = clamp_money(income_during as i128 - expense_during as i128);
    let total_lost = clamp_nonneg_money(lost_monthly as i128 * duration as i128);
    let total_shortfall = clamp_nonneg_money(shortfall_monthly as i128 * duration as i128);
    let covered_months: Option<i64> = if shortfall_monthly <= 0 {
        None
    } else {
        Some((reserve as i128 / shortfall_monthly as i128) as i64)
    };
    let covers_duration = shortfall_monthly <= 0 || (reserve as i128) >= total_shortfall as i128;
    let remaining_reserve = (reserve as i128 - total_shortfall as i128).max(0) as i64;
    let uncovered = (total_shortfall as i128 - reserve as i128).max(0) as i64;

    // Impacto nos objetivos visíveis: durante a perda, o total aportável é
    // o menor entre o planejado conjunto e o superávit do mês (zero se
    // houver falta), rateado proporcionalmente ao planejado de cada meta.
    let today = snap_today(snap);
    let mut goals_sorted: Vec<&Value> = snap_arr(snap, "goals").iter().collect();
    goals_sorted.sort_by(|a, b| snap_id(a).cmp(snap_id(b)));
    let planned_of = |goal: &Value, progress: &Value| -> Option<i64> {
        progress["plannedMonthlyBrl"].as_i64().or_else(|| {
            if matches!(progress["currency"].as_str(), None | Some("BRL")) {
                goal["plannedMonthlyContribution"].as_i64()
            } else {
                None
            }
        })
    };
    let total_planned: i128 = goals_sorted
        .iter()
        .map(|g| {
            let gid = snap_id(g);
            planned_of(g, &snap["goalProgress"][gid]).unwrap_or(0).max(0) as i128
        })
        .sum();
    let affordable: i128 = (income_during as i128 - expense_during as i128)
        .clamp(0, total_planned.max(0));
    let loss_end = start_month + duration - 1;
    let mut goal_rows: Vec<Value> = Vec::new();
    for goal in &goals_sorted {
        let gid = snap_id(goal);
        if gid.is_empty() {
            continue;
        }
        let progress = &snap["goalProgress"][gid];
        let planned = planned_of(goal, progress).unwrap_or(0).max(0);
        let current = progress["currentBrl"].as_i64().or_else(|| {
            if matches!(progress["currency"].as_str(), None | Some("BRL")) {
                progress["current"].as_i64()
            } else {
                None
            }
        });
        let target = progress["correctedTargetBrl"].as_i64()
            .or_else(|| progress["targetBrl"].as_i64())
            .or_else(|| {
                if matches!(progress["currency"].as_str(), None | Some("BRL")) {
                    goal["target"].as_i64()
                } else {
                    None
                }
            });
        let months_remaining: Option<i64> = NaiveDate::parse_from_str(
            goal["deadline"].as_str().unwrap_or(""),
            "%Y-%m-%d",
        )
        .ok()
        .map(|d| months_between(today, d).max(0));
        let during = if total_planned > 0 {
            round_ratio(planned as i128 * affordable, total_planned).clamp(0, planned as i128) as i64
        } else {
            0
        };
        let (baseline_proj, scenario_proj, overlap, delay, required_after) =
            match (current, months_remaining) {
                (Some(cur), Some(m)) => {
                    let overlap = if start_month > m {
                        0
                    } else {
                        (loss_end.min(m) - start_month + 1).max(0)
                    };
                    let baseline = cur as i128 + planned as i128 * m as i128;
                    let scenario = cur as i128
                        + planned as i128 * (m - overlap) as i128
                        + during as i128 * overlap as i128;
                    let delay = match target {
                        Some(t) if scenario < t as i128 => {
                            ceil_nonneg(t as i128 - scenario, planned as i128)
                        }
                        Some(_) => Some(0),
                        None => None,
                    };
                    let remaining_after = m - overlap;
                    let required_after = match target {
                        Some(t) if scenario >= t as i128 => Some(0),
                        Some(t) => ceil_nonneg(t as i128 - scenario, remaining_after as i128),
                        None => None,
                    };
                    (
                        Some(clamp_money(baseline)),
                        Some(clamp_money(scenario)),
                        overlap,
                        delay,
                        required_after,
                    )
                }
                _ => (None, None, 0, None, None),
            };
        let affected = match (baseline_proj, scenario_proj) {
            (Some(b), Some(sc)) => sc < b,
            _ => false,
        };
        goal_rows.push(json!({
            "goalId": gid,
            "name": goal["name"].as_str(),
            "plannedMonthlyCents": planned,
            "plannedMonthlyBrl": planned_of(goal, progress),
            "currentBrl": current,
            "targetBrl": target,
            "monthsRemaining": months_remaining,
            "lossMonthsWithinDeadline": overlap,
            "monthlyDuringLossCents": if overlap > 0 { during } else { planned },
            "baselineProjectedCents": baseline_proj,
            "scenarioProjectedCents": scenario_proj,
            "projectedGapCents": match (target, scenario_proj) {
                (Some(t), Some(sc)) => Some(clamp_nonneg_money(t as i128 - sc as i128)),
                _ => None,
            },
            "delayMonths": delay,
            "requiredMonthlyAfterLossCents": required_after,
            "affected": affected,
        }));
    }

    Ok(json!({
        "parameters": {
            "memberId": member_id,
            "memberName": member_name,
            "durationMonths": duration,
            "startMonth": start_month,
            "replacementBps": replacement_bps,
            "expenseReductionBps": expense_reduction_bps,
            "monthlyIncome": member_income,
            "householdIncome": household_income,
            "monthlyExpense": household_expense,
            "emergencyReserveCents": reserve,
        },
        "basis": {
            "memberIncomeSource": member_income_source,
            "memberIncomePartial": member_income_partial,
            "householdIncomeSource": household_income_source,
            "householdExpenseSource": household_expense_source,
            "otherIncomeCents": other_income,
            "emergencyReserveSource": reserve_source,
            "emergencyReservePartial": reserve_partial,
            "emergencyGoalIds": emergency_goal_ids,
            "attributedExpenseMonthlyCents": attributed_expense,
            "attributedExpensePartial": attributed_partial,
            "memberExpenseShareMonthlyCents": member_share_monthly,
        },
        "loss": {
            "monthlyIncome": member_income,
            "monthlyIncomeDuringLoss": member_income_during,
            "monthlyLostIncome": lost_monthly,
            "householdIncomeDuringLoss": income_during,
            "monthlyExpenseDuringLoss": expense_during,
            "monthlyShortfall": shortfall_monthly,
            "monthlySurplus": surplus_monthly,
            "totalLostIncome": total_lost,
            "totalShortfall": total_shortfall,
            "durationMonths": duration,
            "startMonth": start_month,
        },
        "reserve": {
            "availableCents": reserve,
            "source": reserve_source,
            "partial": reserve_partial,
            "coveredMonths": covered_months,
            "coversDuration": covers_duration,
            "remainingAfterDurationCents": remaining_reserve,
            "uncoveredAfterReserveCents": uncovered,
        },
        "goals": goal_rows,
        "assumptions": [
            "A renda dos demais integrantes permanece constante durante a perda; a reposição informada (padrão 0%) é a parcela da renda do integrante mantida durante a janela (seguro-desemprego, pensão ou outra), sem tributos nem custos de transição.",
            "As despesas da casa permanecem constantes em reais de hoje, salvo a redução informada; a despesa atribuída ao integrante (últimos 90 dias) e sua parcela na divisão registrada são apenas informativas na base — o cálculo usa o gasto mensal da casa visível.",
            "A reserva é consumida mês a mês pela falta mensal, sem retorno, resgate ou crédito; meses cobertos são os meses completos de falta que ela paga.",
            "Nos objetivos, durante a perda o total aportável é o superávit do mês (zero em caso de falta), rateado pelo planejado de cada meta; fora da janela vale o aporte planejado, sem retorno nem correção além da meta já corrigida no snapshot."
        ],
        "limitations": [
            "Modelo educacional determinístico sobre a visão redigida do perfil: não prevê demissão, recolocação, benefícios trabalhistas, renegociação de despesas/dívidas nem mudanças de comportamento; valores omitidos derivados do histórico podem não refletir o mês atual.",
            "Simular não altera contas, metas, lançamentos nem auditoria; nenhum efeito é aplicado aos dados reais."
        ],
    }))
}

#[cfg(test)]
mod tests {
    use crate::domain::amortization::amortize;
    use super::*;

    fn empty_snap() -> Value {
        json!({
            "asOf": "2026-03-15",
            "summary": {"cash": 0, "investments": 0, "netWorth": 0},
            "monthlyHistory": [],
            "portfolio": {"rows": []},
            "accounts": [], "transactions": [], "employmentProfiles": [],
            "goals": [], "goalProgress": {},
        })
    }

    fn debt(params: Value) -> Result<Value, String> {
        let snap = empty_snap();
        simulate_debt(&snap, &json!({"type": "simulate_debt", "parameters": params}))
    }

    fn cashflow(snap: &Value, params: Value) -> Result<Value, String> {
        simulate_cash_flow(snap, &json!({"type": "simulate_cash_flow", "parameters": params}))
    }

    fn career(snap: &Value, params: Value) -> Result<Value, String> {
        simulate_career(snap, &json!({"type": "simulate_career", "parameters": params}))
    }

    // -- Dívida ---------------------------------------------------------------

    #[test]
    fn debt_baseline_matches_amortization_engine() {
        for system in ["price", "sac"] {
            let out = debt(json!({
                "principal": 1200000, "annualRateBps": 1200, "months": 12, "system": system
            }))
            .unwrap();
            let engine = amortize(1_200_000, 1200, 12, system);
            assert_eq!(out["baseline"]["totalInterest"], engine.total_interest, "{system}");
            assert_eq!(out["baseline"]["totalPaid"], engine.total_paid, "{system}");
            assert_eq!(out["savings"]["interestSaved"], 0);
            assert_eq!(out["savings"]["monthsSaved"], 0);
            assert_eq!(out["schedule"].as_array().unwrap().len(), 12);
        }
    }

    #[test]
    fn debt_extra_monthly_price_saves_interest_and_months() {
        let base = debt(json!({
            "principal": 1200000, "annualRateBps": 1200, "months": 24, "system": "price"
        }))
        .unwrap();
        let extra = debt(json!({
            "principal": 1200000, "annualRateBps": 1200, "months": 24, "system": "price",
            "extraMonthly": 50000
        }))
        .unwrap();
        assert!(extra["scenario"]["totalInterest"].as_i64().unwrap()
            < base["baseline"]["totalInterest"].as_i64().unwrap());
        assert!(extra["savings"]["monthsSaved"].as_i64().unwrap() > 0);
        assert!(extra["savings"]["interestSaved"].as_i64().unwrap() > 0);
        assert_eq!(extra["scenario"]["totalExtraPaid"].as_i64().unwrap() > 0, true);
        // O cronograma zera exatamente no mês da quitação e nunca abaixo de zero.
        let last = extra["schedule"].as_array().unwrap().last().unwrap();
        assert_eq!(last["balanceAfter"], 0);
        assert_eq!(
            last["month"].as_i64().unwrap(),
            extra["scenario"]["monthsToPayoff"].as_i64().unwrap()
        );
    }

    #[test]
    fn debt_extra_annual_and_once_hand_case_zero_rate() {
        // Sem juros: principal 120000 dividido em 12 × 10000; extra anual de
        // 20000 no mês 12 não chega a ser pago (quita antes/menos), e extra
        // único de 20000 no mês 1 reduz 2 meses.
        let out = debt(json!({
            "principal": 120000, "annualRateBps": 0, "months": 12, "system": "sac",
            "extraOnce": 20000, "extraOnceMonth": 1
        }))
        .unwrap();
        assert_eq!(out["baseline"]["monthsToPayoff"], 12);
        assert_eq!(out["scenario"]["monthsToPayoff"], 10);
        assert_eq!(out["scenario"]["totalExtraPaid"], 20000);
        assert_eq!(out["scenario"]["totalInterest"], 0);
        assert_eq!(out["savings"]["monthsSaved"], 2);

        let annual = debt(json!({
            "principal": 120000, "annualRateBps": 0, "months": 12, "system": "price",
            "extraAnnual": 10000
        }))
        .unwrap();
        // Anual só no mês 12, mas o saldo zera nesse mês pela parcela final:
        // o extra aplicado é zero e o prazo não muda.
        assert_eq!(annual["scenario"]["monthsToPayoff"], 12);
        assert_eq!(annual["scenario"]["totalExtraPaid"], 0);
    }

    #[test]
    fn debt_from_loan_account_uses_outstanding_and_remaining_term() {
        let mut snap = empty_snap();
        snap["accounts"] = json!([{
            "id": "loan1", "type": "loan", "currency": "BRL",
            "loanPrincipal": 600000, "loanAnnualRateBps": 1200, "loanTermMonths": 24,
            "loanSystem": "sac", "outstandingBalance": 300000,
            "paidInstallments": 12, "totalInstallments": 24
        }]);
        let out = simulate_debt(
            &snap,
            &json!({"type": "simulate_debt", "parameters": {"accountId": "loan1", "extraMonthly": 10000}}),
        )
        .unwrap();
        assert_eq!(out["parameters"]["principal"], 300000);
        assert_eq!(out["parameters"]["months"], 12);
        assert_eq!(out["parameters"]["annualRateBps"], 1200);
        assert_eq!(out["parameters"]["system"], "sac");
        assert_eq!(out["parameters"]["source"], "account");
        // Parâmetro explícito vence a base da conta.
        let over = simulate_debt(
            &snap,
            &json!({"type": "simulate_debt", "parameters": {"accountId": "loan1", "principal": 100000}}),
        )
        .unwrap();
        assert_eq!(over["parameters"]["principal"], 100000);
        assert_eq!(over["parameters"]["months"], 12);
    }

    #[test]
    fn debt_validation_limits() {
        let cases: Vec<(Value, &str)> = vec![
            (json!({"annualRateBps": 1200, "months": 12}), "principal"),
            (json!({"principal": 0, "months": 12}), "principal"),
            (json!({"principal": -1, "months": 12}), "principal"),
            (json!({"principal": 100.5, "months": 12}), "principal"),
            (json!({"principal": 100000}), "months"),
            (json!({"principal": 100000, "months": 0}), "months"),
            (json!({"principal": 100000, "months": 601}), "months"),
            (json!({"principal": 100000, "months": 12, "annualRateBps": -1}), "annualRateBps"),
            (json!({"principal": 100000, "months": 12, "annualRateBps": 100001}), "annualRateBps"),
            (json!({"principal": 100000, "months": 12, "system": "fixed"}), "system"),
            (json!({"principal": 100000, "months": 12, "extraMonthly": -1}), "extraMonthly"),
            (json!({"principal": 100000, "months": 12, "extraOnce": 100, "extraOnceMonth": 13}), "extraOnceMonth"),
            (json!({"accountId": "nao-existe", "principal": 100000, "months": 12}), "accountId"),
        ];
        for (params, name) in cases {
            let err = debt(params).unwrap_err();
            assert!(err.contains(name), "{err} deveria citar {name}");
        }
    }

    // -- Fluxo de caixa ---------------------------------------------------------

    #[test]
    fn cashflow_hand_case_with_raise_and_expense_cut() {
        let snap = empty_snap();
        let out = cashflow(&snap, json!({
            "months": 12, "monthlyIncome": 500000, "monthlyExpense": 400000,
            "initialCash": 0, "initialInvestments": 0, "annualReturnBps": 0,
            "salaryIncreaseBps": 1000, "salaryIncreaseMonth": 7,
            "expenseReductionBps": 1000, "expenseChangeMonth": 7
        }))
        .unwrap();
        // Meses 1-6: 500000-400000=100000. Meses 7-12: 550000-360000=190000.
        // Cenário: 600000 + 1140000 = 1740000. Base: 1200000.
        assert_eq!(out["scenario"]["finalReal"], 1740000);
        assert_eq!(out["baseline"]["finalReal"], 1200000);
        assert_eq!(out["difference"]["finalReal"], 540000);
        assert_eq!(out["scenario"]["totalIncome"], 6 * 500000 + 6 * 550000);
        assert_eq!(out["scenario"]["totalExpense"], 6 * 400000 + 6 * 360000);
    }

    #[test]
    fn cashflow_income_loss_window() {
        let snap = empty_snap();
        let out = cashflow(&snap, json!({
            "months": 12, "monthlyIncome": 400000, "monthlyExpense": 300000,
            "initialCash": 100000, "initialInvestments": 0, "annualReturnBps": 0,
            "incomeLoss": {"startMonth": 4, "durationMonths": 3, "replacementBps": 2500}
        }))
        .unwrap();
        // Perda nos meses 4-6: renda 100000 (25%), líquido -200000 × 3.
        // Demais 9 meses: +100000 × 9. Final: 100000 + 900000 - 600000 = 400000.
        assert_eq!(out["scenario"]["finalReal"], 400000);
        assert_eq!(out["baseline"]["finalReal"], 100000 + 12 * 100000);
        assert_eq!(out["difference"]["finalReal"], -900000);
    }

    #[test]
    fn cashflow_child_costs_one_time_monthly_and_education() {
        let snap = empty_snap();
        let out = cashflow(&snap, json!({
            "months": 24, "monthlyIncome": 500000, "monthlyExpense": 400000,
            "initialCash": 0, "initialInvestments": 0, "annualReturnBps": 0,
            "children": [{
                "startMonth": 13, "oneTimeCost": 100000, "monthlyCost": 50000,
                "educationMonthlyCost": 80000, "educationStartMonth": 13,
                "educationEndMonth": 24
            }]
        }))
        .unwrap();
        // 12 meses × 100000 = 1200000; meses 13-24: 100000-50000-80000=-30000 ×12
        // menos único 100000 no mês 13.
        assert_eq!(out["scenario"]["childOneTimeTotal"], 100000);
        assert_eq!(out["scenario"]["childMonthlyTotal"], 12 * 50000);
        assert_eq!(out["scenario"]["childEducationTotal"], 12 * 80000);
        assert_eq!(out["scenario"]["finalReal"], 1200000 - 12 * 30000 - 100000);
    }

    #[test]
    fn cashflow_fx_and_market_shocks_combined() {
        let snap = empty_snap();
        let out = cashflow(&snap, json!({
            "months": 12, "monthlyIncome": 0, "monthlyExpense": 0,
            "initialCash": 1000000, "initialInvestments": 0, "annualReturnBps": 0,
            "fxShock": {"month": 2, "variationBps": 2000},
            "foreignInvestmentsAmount": 500000,
            "marketShock": {"dropBps": 5000, "startMonth": 3, "durationMonths": 1, "recoveryMonths": 2}
        }))
        .unwrap();
        // Mês 1: 1000000. Mês 2: +20% de 500000 = +100000 → 1100000.
        // Mês 3: -50% de 1100000 = -550000 → 550000 (perda 550000).
        // Mês 4 (recuperação 1/2): +275000 → 825000. Mês 5: +275000 → 1100000.
        assert_eq!(out["scenario"]["finalReal"], 1100000);
        assert_eq!(out["baseline"]["finalReal"], 1000000);
        assert_eq!(out["difference"]["finalReal"], 100000);
    }

    #[test]
    fn cashflow_fallback_from_history_zero_and_nominal_inflation() {
        let mut snap = empty_snap();
        snap["summary"] = json!({"cash": 200000, "investments": 300000, "netWorth": 500000});
        snap["monthlyHistory"] = json!([
            {"month": "2026-01", "income": 600000, "expense": 450000},
            {"month": "2026-02", "income": 630000, "expense": 420000},
            {"month": "2026-03", "income": 9999999, "expense": 9999999}
        ]);
        // Março é o mês corrente (asOf 2026-03-15): médias usam jan+fev.
        let out = cashflow(&snap, json!({"months": 12, "annualReturnBps": 0, "annualInflationBps": 0})).unwrap();
        assert_eq!(out["basis"]["monthlyIncomeSource"], "derived_history");
        assert_eq!(out["parameters"]["monthlyIncome"], 615000);
        assert_eq!(out["parameters"]["monthlyExpense"], 435000);
        assert_eq!(out["basis"]["monthlyExpenseSource"], "derived_history");
        assert_eq!(out["scenario"]["finalReal"], 500000 + 12 * 180000);

        // Nominal: 12 meses a 5% de inflação sobre o saldo final real.
        let nominal = cashflow(&snap, json!({
            "months": 12, "monthlyIncome": 0, "monthlyExpense": 0,
            "initialCash": 100000, "initialInvestments": 0,
            "annualReturnBps": 0, "annualInflationBps": 500
        }))
        .unwrap();
        assert_eq!(nominal["scenario"]["finalReal"], 100000);
        assert_eq!(nominal["scenario"]["finalNominal"], 105000);
    }

    #[test]
    fn cashflow_validation_limits() {
        let snap = empty_snap();
        let cases: Vec<(Value, &str)> = vec![
            (json!({"months": 0}), "months"),
            (json!({"months": 601}), "months"),
            (json!({"monthlyIncome": -1}), "monthlyIncome"),
            (json!({"monthlyExpense": 1.5}), "monthlyExpense"),
            (json!({"annualReturnBps": -10000}), "annualReturnBps"),
            (json!({"annualInflationBps": -1}), "annualInflationBps"),
            (json!({"expenseReductionBps": 10001}), "expenseReductionBps"),
            (json!({"incomeLoss": {"startMonth": 13, "durationMonths": 2, "replacementBps": 0}, "months": 12}), "incomeLoss.startMonth"),
            (json!({"incomeLoss": {"startMonth": 1, "durationMonths": 0}}), "incomeLoss.durationMonths"),
            (json!({"incomeLoss": {"startMonth": 1, "durationMonths": 1, "replacementBps": 10001}}), "incomeLoss.replacementBps"),
            (json!({"children": [{"startMonth": 99}], "months": 12}), "children.startMonth"),
            (json!({"children": [{"startMonth": 1, "educationStartMonth": 6, "educationEndMonth": 3}]}), "children.educationEndMonth"),
            (json!({"fxShock": {"month": 1}}), "fxShock.variationBps"),
            (json!({"fxShock": {"month": 99, "variationBps": 1000}, "months": 12}), "fxShock.month"),
            (json!({"marketShock": {"startMonth": 1}}), "marketShock.dropBps"),
            (json!({"marketShock": {"dropBps": 10001, "startMonth": 1}}), "marketShock.dropBps"),
        ];
        for (params, name) in cases {
            let err = cashflow(&snap, params).unwrap_err();
            assert!(err.contains(name), "{err} deveria citar {name}");
        }
    }

    // -- Carreira -----------------------------------------------------------------

    fn career_snap() -> Value {
        let mut snap = empty_snap();
        snap["employmentProfiles"] = json!([{
            "id": "ep1", "memberId": "m1", "employer": "Atual Inc",
            "monthlySalary": 800000, "weeklyHoursX10": 400,
            "benefitsMonthly": 100000, "pensionMatchBps": 1000,
            "expectedAnnualRaiseBps": 0, "visibility": "joint"
        }]);
        snap["goals"] = json!([{
            "id": "g1", "name": "Reserva", "deadline": "2027-03-15",
            "plannedMonthlyContribution": 100000
        }]);
        snap["goalProgress"] = json!({
            "g1": {
                "currentBrl": 0, "correctedTargetBrl": 1500000,
                "plannedMonthlyBrl": 100000
            }
        });
        snap
    }

    #[test]
    fn career_hand_case_hourly_annual_match_and_ten_years() {
        let snap = career_snap();
        let out = career(&snap, json!({
            "years": 10, "annualReturnBps": 0,
            "current": {"employmentProfileId": "ep1"},
            "alternative": {
                "label": "Nova", "monthlySalary": 900000, "weeklyHoursX10": 400,
                "benefitsMonthly": 100000, "pensionMatchBps": 1000,
                "commutingMonthlyCost": 50000
            }
        }))
        .unwrap();
        let cur = &out["current"];
        let alt = &out["alternative"];
        // Atual: salário 800000, benefícios 100000, contrapartida 10% = 80000.
        assert_eq!(cur["monthlyPensionMatchYear1"], 80000);
        assert_eq!(cur["monthlyTotalCompYear1"], 980000);
        // Hora do salário: 800000*12 / (40*52) centavos = 4615,38 → 4615.
        assert_eq!(cur["hourlySalaryCents"], 4615);
        // Hora total: 980000*12/2080 = 5653,8 → 5654.
        assert_eq!(cur["hourlyTotalCompCents"], 5654);
        assert_eq!(cur["annualCashCents"], 12 * 900000);
        // Alternativa: contrapartida 90000; líquido mensal = 900000+100000-50000 = 950000.
        assert_eq!(alt["monthlyPensionMatchYear1"], 90000);
        assert_eq!(alt["annualCashCents"], 12 * 950000);
        // 10 anos sem retorno: atual 980000*120; alternativa 1040000*120.
        assert_eq!(cur["wealthImpactCents"], 980000 * 120);
        assert_eq!(alt["wealthImpactCents"], 1040000 * 120);
        assert_eq!(out["comparison"]["wealthImpactDifferenceCents"], 60000 * 120);
        assert_eq!(out["comparison"]["betterOption"], "alternative");
        // Objetivo: faltam 12 meses; planejado 100000 não atinge 1200000,
        // com +50000/mês de caixa atinge exatamente.
        let goal = &out["goalImpact"]["goals"][0];
        assert_eq!(goal["monthsToDeadline"], 12);
        assert_eq!(goal["reachesWithCurrent"], false);
        assert_eq!(goal["reachesWithAlternative"], true);
        assert_eq!(goal["plannedMonthlyWithAlternativeBrl"], 150000);
    }

    #[test]
    fn career_promotion_and_raise_change_later_years() {
        let snap = empty_snap();
        let out = career(&snap, json!({
            "years": 3, "annualReturnBps": 0,
            "current": {"monthlySalary": 100000, "weeklyHoursX10": 400},
            "alternative": {
                "monthlySalary": 100000, "weeklyHoursX10": 400,
                "promotionRaiseBps": 2000, "promotionYear": 2
            }
        }))
        .unwrap();
        let yearly = out["alternative"]["yearly"].as_array().unwrap();
        assert_eq!(yearly[0]["monthlySalary"], 100000);
        assert_eq!(yearly[1]["monthlySalary"], 120000);
        assert_eq!(yearly[2]["monthlySalary"], 120000);
        assert_eq!(out["alternative"]["wealthImpactCents"], 12 * (100000 + 120000 + 120000));
    }

    #[test]
    fn career_fallback_profile_and_derived_transactions() {
        let mut snap = career_snap();
        snap["transactions"] = json!([
            {"id": "t1", "kind": "income", "accountId": "a1", "memberId": "m2",
             "amount": 300000, "amountBrl": 300000, "date": "2026-03-10"},
            {"id": "t2", "kind": "income", "accountId": "a1", "memberId": "m2",
             "amount": 300000, "amountBrl": 300000, "date": "2026-02-10"},
            {"id": "t3", "kind": "income", "accountId": "a1", "memberId": "m2",
             "amount": 300000, "amountBrl": 300000, "date": "2026-01-10"}
        ]);
        snap["accounts"] = json!([{"id": "a1", "memberId": "m2", "memberIds": ["m2"]}]);
        // Atual pelo perfil do integrante (top-level memberId).
        let out = career(&snap, json!({
            "memberId": "m1", "years": 1,
            "alternative": {"monthlySalary": 800000, "weeklyHoursX10": 400}
        }))
        .unwrap();
        assert_eq!(out["parameters"]["current"]["source"], "employment_profile");
        assert_eq!(out["current"]["monthlySalary"], 800000);

        // Sem perfil para m2: renda derivada dos lançamentos (900000/3).
        let out2 = career(&snap, json!({
            "memberId": "m2", "years": 1,
            "alternative": {"monthlySalary": 300000, "weeklyHoursX10": 400}
        }))
        .unwrap();
        assert_eq!(out2["parameters"]["current"]["source"], "derived_transactions");
        assert_eq!(out2["current"]["monthlySalary"], 300000);
    }

    #[test]
    fn career_validation_limits() {
        let snap = empty_snap();
        let cases: Vec<(Value, &str)> = vec![
            (json!({"years": 0}), "years"),
            (json!({"years": 41}), "years"),
            (json!({"current": {}, "alternative": {"monthlySalary": 100000}}), "monthlySalary"),
            (json!({
                "current": {"monthlySalary": -1},
                "alternative": {"monthlySalary": 100000}
            }), "monthlySalary"),
            (json!({
                "current": {"monthlySalary": 100000, "weeklyHoursX10": 0},
                "alternative": {"monthlySalary": 100000}
            }), "weeklyHoursX10"),
            (json!({
                "current": {"monthlySalary": 100000, "pensionMatchBps": 10001},
                "alternative": {"monthlySalary": 100000}
            }), "pensionMatchBps"),
            (json!({
                "current": {"monthlySalary": 100000, "employmentProfileId": "nope"},
                "alternative": {"monthlySalary": 100000}
            }), "employmentProfileId"),
        ];
        for (params, name) in cases {
            let err = career(&snap, params).unwrap_err();
            assert!(err.contains(name), "{err} deveria citar {name}");
        }
    }

    // -- Monte Carlo aposentadoria ----------------------------------------------

    fn ret_mc(params: Value) -> Result<Value, String> {
        simulate_retirement_monte_carlo(&json!({
            "type": "simulate_retirement_mc", "parameters": params
        }))
    }

    #[test]
    fn retirement_mc_zero_vol_matches_deterministic_plan() {
        let params = json!({
            "currentAge": 30, "retirementAge": 65, "lifeExpectancy": 75,
            "currentAmount": 12000000, "monthlyContribution": 0,
            "monthlyExpense": 100000, "otherIncome": 0,
            "annualReturnBps": 0, "retirementReturnBps": 0,
            "annualVolatilityBps": 0, "retirementVolatilityBps": 0,
            "simulations": 100, "seed": 7
        });
        let mc = ret_mc(params.clone()).unwrap();
        assert_eq!(mc["lastsBps"], 10000);
        assert_eq!(mc["percentiles"]["p50"], 0);

        let mut short = params;
        short["currentAmount"] = json!(6000000);
        let mc2 = ret_mc(short).unwrap();
        assert_eq!(mc2["lastsBps"], 0);
        // Mesma expectativa do plano determinístico: esgota aos 70 anos.
        assert_eq!(mc2["medianDepletionAge"], 70);
    }

    #[test]
    fn retirement_mc_deterministic_seed_and_unemployment_effect() {
        let params = json!({
            "currentAge": 30, "retirementAge": 65, "lifeExpectancy": 90,
            "currentAmount": 1000000, "monthlyContribution": 70000,
            "monthlyExpense": 300000, "otherIncome": 0,
            "annualReturnBps": 400, "retirementReturnBps": 400,
            "annualVolatilityBps": 1500, "retirementVolatilityBps": 1000,
            "simulations": 500, "seed": 99
        });
        let a = ret_mc(params.clone()).unwrap();
        let b = ret_mc(params.clone()).unwrap();
        assert_eq!(a, b, "mesma semente deve reproduzir exatamente a saída");

        let mut with_unemployment = params;
        with_unemployment["unemployment"] = json!({
            "probabilityBpsPerMonth": 500, "maxDurationMonths": 12, "replacementBps": 0
        });
        let u = ret_mc(with_unemployment).unwrap();
        assert!(u["unemployment"]["episodes"].as_i64().unwrap() > 0);
        assert!(u["unemployment"]["unemployedMonths"].as_i64().unwrap() > 0);
        // Perder aportes reduz a chance de os recursos durarem.
        assert!(
            u["lastsBps"].as_i64().unwrap() < a["lastsBps"].as_i64().unwrap(),
            "com desemprego {} deve ser menor que sem {}",
            u["lastsBps"], a["lastsBps"]
        );
        assert!(u["depletionAgePercentiles"]["p50"].as_i64().unwrap_or(0) > 0
            || u["lastsBps"].as_i64().unwrap() == 10000);
    }

    #[test]
    fn retirement_mc_validation() {
        let cases: Vec<(Value, &str)> = vec![
            (json!({"currentAge": 65, "retirementAge": 65}), "retirementAge"),
            (json!({"lifeExpectancy": 65}), "lifeExpectancy"),
            (json!({"annualVolatilityBps": 10001}), "annualVolatilityBps"),
            (json!({"simulations": 99}), "simulations"),
            (json!({"seed": -1}), "seed"),
            (json!({
                "unemployment": {"probabilityBpsPerMonth": 10001}
            }), "unemployment.probabilityBpsPerMonth"),
            (json!({
                "unemployment": {"maxDurationMonths": 0}
            }), "unemployment.maxDurationMonths"),
        ];
        for (params, name) in cases {
            let err = ret_mc(params).unwrap_err();
            assert!(err.contains(name), "{err} deveria citar {name}");
        }
    }

    // -- 7.4 Perda de renda de um integrante ------------------------------------

    fn income_loss_snap() -> Value {
        let mut snap = empty_snap();
        snap["members"] = json!([
            {"id": "m1", "name": "Ana"},
            {"id": "m2", "name": "Beto"}
        ]);
        snap["employmentProfiles"] = json!([{
            "id": "ep1", "memberId": "m1", "employer": "Atual",
            "monthlySalary": 600000, "weeklyHoursX10": 400, "visibility": "joint"
        }]);
        snap["monthlyHistory"] = json!([
            {"month": "2025-12", "income": 900000, "expense": 500000},
            {"month": "2026-01", "income": 900000, "expense": 500000},
            {"month": "2026-02", "income": 900000, "expense": 500000}
        ]);
        snap["portfolio"] = json!({"rows": [
            {"id": "a1", "kind": "account", "brl": 1200000, "currency": "BRL"}
        ]});
        snap["goals"] = json!([{
            "id": "g1", "name": "Reserva", "target": 1200000,
            "deadline": "2027-03-15", "plannedMonthlyContribution": 100000,
            "goalKind": "other"
        }]);
        snap["goalProgress"] = json!({
            "g1": {
                "currentBrl": 0, "targetBrl": 1200000, "correctedTargetBrl": 1200000,
                "plannedMonthlyBrl": 100000, "currency": "BRL"
            }
        });
        snap
    }

    fn income_loss(snap: &Value, params: Value) -> Result<Value, String> {
        simulate_income_loss(snap, &json!({"type": "simulate_income_loss", "parameters": params}))
    }

    #[test]
    fn income_loss_hand_case_profile_reserve_and_goal_impact() {
        let snap = income_loss_snap();
        let out = income_loss(&snap, json!({
            "memberId": "m1", "durationMonths": 6, "replacementBps": 0
        }))
        .unwrap();
        // Ana: perfil 600000; casa 900000 (histórico) → demais 300000.
        // Durante a perda: renda 300000, despesa 500000, falta 200000/mês.
        assert_eq!(out["basis"]["memberIncomeSource"], "employment_profile");
        assert_eq!(out["loss"]["monthlyIncome"], 600000);
        assert_eq!(out["loss"]["householdIncomeDuringLoss"], 300000);
        assert_eq!(out["loss"]["monthlyExpenseDuringLoss"], 500000);
        assert_eq!(out["loss"]["monthlyShortfall"], 200000);
        assert_eq!(out["loss"]["totalLostIncome"], 3600000);
        // Reserva líquida (sem meta emergency): caixa R$ 12.000 → 6 meses.
        assert_eq!(out["reserve"]["source"], "liquid_funds");
        assert_eq!(out["reserve"]["availableCents"], 1200000);
        assert_eq!(out["reserve"]["coveredMonths"], 6);
        assert_eq!(out["reserve"]["coversDuration"], true);
        assert_eq!(out["reserve"]["remainingAfterDurationCents"], 0);
        // Meta: base 12×100000 atinge 1200000; no cenário só 6 meses aportam.
        let goal = &out["goals"][0];
        assert_eq!(goal["monthsRemaining"], 12);
        assert_eq!(goal["baselineProjectedCents"], 1200000);
        assert_eq!(goal["scenarioProjectedCents"], 600000);
        assert_eq!(goal["projectedGapCents"], 600000);
        assert_eq!(goal["delayMonths"], 6);
        assert_eq!(goal["requiredMonthlyAfterLossCents"], 100000);
        assert_eq!(goal["affected"], true);
        // Determinismo: mesma entrada, mesma saída.
        let again = income_loss(&snap, json!({
            "memberId": "m1", "durationMonths": 6, "replacementBps": 0
        }))
        .unwrap();
        assert_eq!(out, again);
        // Não muta o snapshot de entrada.
        let before = snap.clone();
        let _ = income_loss(&snap, json!({"memberId": "m1"})).unwrap();
        assert_eq!(snap, before);
    }

    #[test]
    fn income_loss_fallback_transactions_replacement_and_emergency_goal() {
        let mut snap = income_loss_snap();
        snap["employmentProfiles"] = json!([]);
        snap["accounts"] = json!([{"id": "a1", "memberId": "m1", "memberIds": ["m1"]}]);
        snap["transactions"] = json!([
            {"id": "t1", "kind": "income", "accountId": "a1", "memberId": "m1",
             "amount": 300000, "amountBrl": 300000, "date": "2026-03-10"},
            {"id": "t2", "kind": "income", "accountId": "a1", "memberId": "m1",
             "amount": 300000, "amountBrl": 300000, "date": "2026-02-10"},
            {"id": "t3", "kind": "income", "accountId": "a1", "memberId": "m1",
             "amount": 300000, "amountBrl": 300000, "date": "2026-01-10"}
        ]);
        // Meta emergency visível (R$ 3.000) vence o caixa pela regra do
        // diagnóstico; reposição de 50% mantém metade da renda derivada.
        snap["goals"].as_array_mut().unwrap().push(json!({
            "id": "em1", "name": "Reserva", "target": 600000, "goalKind": "emergency"
        }));
        snap["goalProgress"]["em1"] = json!({
            "currentBrl": 300000, "targetBrl": 600000, "correctedTargetBrl": 600000,
            "currency": "BRL"
        });
        let out = income_loss(&snap, json!({
            "memberId": "m1", "durationMonths": 3, "replacementBps": 5000,
            "expenseReductionBps": 2000
        }))
        .unwrap();
        assert_eq!(out["basis"]["memberIncomeSource"], "transactions_90d");
        assert_eq!(out["loss"]["monthlyIncome"], 300000);
        assert_eq!(out["loss"]["monthlyIncomeDuringLoss"], 150000);
        // Casa: histórico 900000 − 300000 = 600000 dos demais; despesa 500000×80%.
        assert_eq!(out["loss"]["householdIncomeDuringLoss"], 750000);
        assert_eq!(out["loss"]["monthlyExpenseDuringLoss"], 400000);
        assert_eq!(out["loss"]["monthlyShortfall"], 0);
        assert_eq!(out["reserve"]["coveredMonths"], Value::Null);
        assert_eq!(out["reserve"]["coversDuration"], true);
        assert_eq!(out["reserve"]["source"], "emergency_goal");
        assert_eq!(out["reserve"]["availableCents"], 300000);
    }

    #[test]
    fn income_loss_without_any_income_and_validation() {
        let mut snap = income_loss_snap();
        snap["employmentProfiles"] = json!([]);
        snap["monthlyHistory"] = json!([]);
        let out = income_loss(&snap, json!({
            "memberId": "m2", "monthlyExpense": 400000, "emergencyReserveCents": 1000000,
            "durationMonths": 4
        }))
        .unwrap();
        assert_eq!(out["basis"]["memberIncomeSource"], "none");
        assert_eq!(out["loss"]["monthlyIncome"], 0);
        assert_eq!(out["loss"]["monthlyShortfall"], 400000);
        // ⌊1000000 / 400000⌋ = 2 meses completos; faltam 600000 após a janela.
        assert_eq!(out["reserve"]["coveredMonths"], 2);
        assert_eq!(out["reserve"]["coversDuration"], false);
        assert_eq!(out["reserve"]["uncoveredAfterReserveCents"], 600000);

        let cases: Vec<(Value, &str)> = vec![
            (json!({}), "memberId"),
            (json!({"memberId": ""}), "memberId"),
            (json!({"memberId": "zz"}), "memberId"),
            (json!({"memberId": 7}), "memberId"),
            (json!({"memberId": "m1", "durationMonths": 0}), "durationMonths"),
            (json!({"memberId": "m1", "durationMonths": 601}), "durationMonths"),
            (json!({"memberId": "m1", "startMonth": 0}), "startMonth"),
            (json!({"memberId": "m1", "replacementBps": 10001}), "replacementBps"),
            (json!({"memberId": "m1", "expenseReductionBps": -1}), "expenseReductionBps"),
            (json!({"memberId": "m1", "monthlyIncome": -1}), "monthlyIncome"),
            (json!({"memberId": "m1", "monthlyExpense": 1.5}), "monthlyExpense"),
            (json!({"memberId": "m1", "emergencyReserveCents": -100}), "emergencyReserveCents"),
        ];
        for (params, name) in cases {
            let err = income_loss(&snap, params).unwrap_err();
            assert!(err.contains(name), "{err} deveria citar {name}");
        }
    }

    // -- Integração: ações somente leitura, perfil/módulo e redação -------------

    fn exec_fixture() -> (Value, crate::family::Viewer, crate::family::Viewer, crate::family::Viewer) {
        let mut s = json!({});
        let put = |s: &mut Value, collection: &str, item: Value| {
            crate::domain::execute(s, json!({"type": "put", "collection": collection, "item": item})).unwrap();
        };
        put(&mut s, "members", json!({"id": "m1", "name": "Ana"}));
        put(&mut s, "members", json!({"id": "m2", "name": "Beto"}));
        put(&mut s, "users", json!({"id": "u1", "name": "Ana", "role": "owner", "memberId": "m1"}));
        put(&mut s, "users", json!({"id": "u2", "name": "Beto", "role": "adult", "memberId": "m2", "permissions": {"modules": {"simulations": false}}}));
        put(&mut s, "users", json!({"id": "u3", "name": "Carla", "role": "dependent", "memberId": "m1"}));
        let owner = crate::family::viewer_for(&s, "u1").unwrap();
        let adult_no_sim = crate::family::viewer_for(&s, "u2").unwrap();
        let dependent = crate::family::viewer_for(&s, "u3").unwrap();
        put(&mut s, "accounts", json!({"id": "acc1", "name": "Conta", "initialBalance": 100000, "memberId": "m1", "visibility": "joint"}));
        let today = chrono::Local::now().date_naive().to_string();
        put(&mut s, "transactions", json!({"id": "t1", "kind": "income", "accountId": "acc1", "amount": 600000, "date": today}));
        // Perfil privado da Ana criado pela dona; perfil conjunto do Beto pelo dono do registro.
        crate::domain::execute_as(
            &mut s,
            json!({"type": "put", "collection": "employmentProfiles", "item": {
                "id": "ep1", "memberId": "m1", "employer": "Privada SA",
                "monthlySalary": 800000, "weeklyHoursX10": 400, "visibility": "private"
            }}),
            Some(&owner),
        )
        .unwrap();
        let adult = crate::family::viewer_for(&s, "u2").unwrap();
        crate::domain::execute_as(
            &mut s,
            json!({"type": "put", "collection": "employmentProfiles", "item": {
                "id": "ep2", "memberId": "m2", "employer": "Conjunta SA",
                "monthlySalary": 500000, "weeklyHoursX10": 400, "visibility": "joint"
            }}),
            Some(&adult),
        )
        .unwrap();
        (s, owner, adult_no_sim, dependent)
    }

    #[test]
    fn read_only_simulator_actions_do_not_mutate_state() {
        let (mut s, owner, adult_no_sim, dependent) = exec_fixture();
        let before = s.clone();
        let actions: Vec<(Value, &str)> = vec![
            (json!({"type": "simulate_debt", "parameters": {"principal": 1200000, "annualRateBps": 1200, "months": 12, "extraMonthly": 10000}}), "debtSimulation"),
            (json!({"type": "simulate_cash_flow", "parameters": {"months": 12, "memberId": "m1"}}), "cashFlowScenario"),
            (json!({"type": "simulate_career", "parameters": {"memberId": "m1", "alternative": {"monthlySalary": 900000, "weeklyHoursX10": 400}}}), "careerComparison"),
            (json!({"type": "simulate_monte_carlo", "parameters": {"simulations": 100, "seed": 11, "unemployment": {"probabilityBpsPerMonth": 200, "maxDurationMonths": 6, "replacementBps": 0}}}), "monteCarloExtended"),
            (json!({"type": "simulate_retirement_mc", "parameters": {"simulations": 100, "seed": 11}}), "retirementMonteCarlo"),
            (json!({"type": "simulate_income_loss", "parameters": {"memberId": "m2", "durationMonths": 3}}), "incomeLossSimulation"),
        ];
        for (action, key) in &actions {
            let result = crate::domain::execute_as(&mut s, action.clone(), Some(&owner)).unwrap();
            assert!(result[key].is_object(), "{key} ausente em {action}");
            assert_eq!(s, before, "ação somente leitura não pode mutar o estado: {key}");
        }
        // O fallback de carreira enxerga o perfil privado da própria Ana.
        let career = crate::domain::execute_as(&mut s, actions[2].0.clone(), Some(&owner)).unwrap();
        assert_eq!(career["careerComparison"]["parameters"]["current"]["source"], "employment_profile");
        // Perfil somente leitura continua podendo simular (leitura liberada).
        let dep = crate::domain::execute_as(&mut s, actions[0].0.clone(), Some(&dependent)).unwrap();
        assert!(dep["debtSimulation"].is_object());
        // Sem o módulo `simulations`, toda ação nova é recusada no backend.
        for (action, _key) in &actions {
            let err = crate::domain::execute_as(&mut s.clone(), action.clone(), Some(&adult_no_sim))
                .unwrap_err();
            assert!(err.contains("Módulo indisponível"), "{err}");
        }
        assert_eq!(s, before);
    }

    #[test]
    fn employment_profiles_redaction_module_and_member_protection() {
        let (mut s, owner, adult_no_sim, _dependent) = exec_fixture();
        // Beto (sem simulations, mas com family) vê só o próprio perfil conjunto.
        let view = crate::domain::execute_as(&mut s.clone(), json!({"type": "snapshot"}), Some(&adult_no_sim)).unwrap();
        let ids: Vec<&str> = view["employmentProfiles"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p["id"].as_str())
            .collect();
        assert_eq!(ids, vec!["ep2"]);
        assert_eq!(view["privacy"]["hidden"]["employmentProfiles"], 1);
        // Não edita o perfil privado da Ana.
        let err = crate::domain::execute_as(
            &mut s.clone(),
            json!({"type": "put", "collection": "employmentProfiles", "item": {
                "id": "ep1", "memberId": "m1", "employer": "Privada SA",
                "monthlySalary": 1, "weeklyHoursX10": 400
            }}),
            Some(&adult_no_sim),
        )
        .unwrap_err();
        assert!(err.contains("Sem permissão"), "{err}");

        // Carimbos: createdAt preservado na edição; updatedAt presente.
        let record = snap_arr(&s, "employmentProfiles")
            .iter()
            .find(|p| snap_id(p) == "ep1")
            .cloned()
            .unwrap();
        assert!(!record["createdAt"].as_str().unwrap_or("").is_empty());
        assert!(!record["updatedAt"].as_str().unwrap_or("").is_empty());
        assert_eq!(record["createdBy"], "u1");
        let created_at = record["createdAt"].clone();
        crate::domain::execute_as(
            &mut s,
            json!({"type": "put", "collection": "employmentProfiles", "item": {
                "id": "ep1", "memberId": "m1", "employer": "Privada SA 2",
                "monthlySalary": 810000, "weeklyHoursX10": 400, "visibility": "private"
            }}),
            Some(&owner),
        )
        .unwrap();
        let edited = snap_arr(&s, "employmentProfiles")
            .iter()
            .find(|p| snap_id(p) == "ep1")
            .cloned()
            .unwrap();
        assert_eq!(edited["createdAt"], created_at);
        assert_eq!(edited["monthlySalary"], 810000);
        assert_eq!(edited["visibility"], "private");

        // Módulo `family` desligado: coleção some do snapshot e a escrita é recusada.
        crate::domain::execute(
            &mut s,
            json!({"type": "put", "collection": "users", "item": {
                "id": "u4", "name": "Sem Família", "role": "adult", "memberId": "m2",
                "permissions": {"modules": {"family": false}}
            }}),
        )
        .unwrap();
        let no_family = crate::family::viewer_for(&s, "u4").unwrap();
        let view2 = crate::domain::execute_as(&mut s.clone(), json!({"type": "snapshot"}), Some(&no_family)).unwrap();
        assert!(view2["employmentProfiles"].as_array().unwrap().is_empty());
        assert_eq!(view2["privacy"]["hidden"]["employmentProfiles"], 2);
        let err = crate::domain::execute_as(
            &mut s.clone(),
            json!({"type": "put", "collection": "employmentProfiles", "item": {
                "id": "ep9", "memberId": "m2", "employer": "X",
                "monthlySalary": 1000, "weeklyHoursX10": 400
            }}),
            Some(&no_family),
        )
        .unwrap_err();
        assert!(err.contains("Módulo indisponível"), "{err}");

        // Integrante referenciado só pelo perfil não pode ser excluído.
        crate::domain::execute(&mut s, json!({"type": "put", "collection": "members", "item": {"id": "m3", "name": "Caio"}})).unwrap();
        crate::domain::execute(&mut s, json!({"type": "put", "collection": "employmentProfiles", "item": {
            "id": "ep3", "memberId": "m3", "employer": "Só Vínculo",
            "monthlySalary": 1000, "weeklyHoursX10": 400
        }})).unwrap();
        assert!(crate::domain::execute(
            &mut s,
            json!({"type": "delete", "collection": "members", "id": "m3"})
        )
        .is_err());
        // E o perfil privado do outro integrante não aparece para ele no snapshot de carreira.
        let career = crate::domain::execute_as(
            &mut s,
            json!({"type": "simulate_career", "parameters": {"memberId": "m1", "alternative": {"monthlySalary": 900000, "weeklyHoursX10": 400}}}),
            Some(&adult_no_sim),
        );
        assert!(career.is_err(), "Beto sem simulations não pode usar o simulador");
    }

    #[test]
    fn employment_profiles_sync_merge_and_tombstone() {
        let local = json!({"employmentProfiles": [{
            "id": "ep1", "memberId": "m1", "employer": "A", "monthlySalary": 500000,
            "weeklyHoursX10": 400, "updatedAt": "2026-01-01T00:00:00Z"
        }]});
        let remote = json!({"employmentProfiles": [
            {"id": "ep1", "memberId": "m1", "employer": "A", "monthlySalary": 550000,
             "weeklyHoursX10": 400, "updatedAt": "2026-02-01T00:00:00Z"},
            {"id": "ep2", "memberId": "m2", "employer": "B", "monthlySalary": 700000,
             "weeklyHoursX10": 440, "updatedAt": "2026-01-15T00:00:00Z"}
        ]});
        let (merged, report) = crate::device_sync::merge_documents(&local, &remote).unwrap();
        assert_eq!(merged["employmentProfiles"].as_array().unwrap().len(), 2);
        assert_eq!(report["added"], 1);
        assert_eq!(report["updated"], 1);

        let remote_deleted = json!({
            "employmentProfiles": [],
            "syncTombstones": [{
                "id": "tb1", "collection": "employmentProfiles", "recordId": "ep1",
                "deletedAt": "2026-03-01T00:00:00Z", "deviceId": "dev-2"
            }]
        });
        let (merged2, _report2) = crate::device_sync::merge_documents(&merged, &remote_deleted).unwrap();
        let remaining: Vec<&str> = merged2["employmentProfiles"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p["id"].as_str())
            .collect();
        assert_eq!(remaining, vec!["ep2"]);
    }
}
