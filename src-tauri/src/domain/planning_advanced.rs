//! Simulações avançadas (MVP06): Monte Carlo, aposentadoria e planejamento
//! imobiliário. Funções puras, sem acesso ao estado/documento.
//!
//! Convenções: valores monetários em centavos (`i64`), taxas em pontos-base
//! (bps, 10000 = 100%), erros em português citando o parâmetro inválido.
//! Arredondamentos monetários são explícitos (`.round()`/razão inteira) e os
//! resultados são saturados em `MAX_MONEY` onde aplicável.

use super::amortization::monthly_rate;
use serde_json::{json, Map, Value};

const MAX_MONEY: i64 = 9_007_199_254_740_991;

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

/// Parâmetro inteiro com padrão e faixa inclusiva. `null`/ausente = padrão.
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

/// Parâmetro opcional de dinheiro (`1..=MAX_MONEY`); `null`/ausente = `None`.
fn optional_money_param(
    params: &Map<String, Value>,
    name: &str,
    prefix: &str,
) -> Result<Option<i64>, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_i64()
            .filter(|n| (1..=MAX_MONEY).contains(n))
            .map(Some)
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

fn clamp_nonneg_money(v: i128) -> i64 {
    v.clamp(0, MAX_MONEY as i128) as i64
}

/// Arredonda `f64` para centavos saturando em `±MAX_MONEY`.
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
// 2.1 Monte Carlo
// ---------------------------------------------------------------------------

/// PRNG SplitMix64 com gerador normal via Box-Muller (par cacheado).
/// Visibilidade `pub(crate)` para o Monte Carlo de aposentadoria da Fase 5
/// (`domain::simulators`) reusar exatamente o mesmo gerador semeado.
pub(crate) struct SplitMix64 {
    state: u64,
    spare: Option<f64>,
}

impl SplitMix64 {
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            state: seed,
            spare: None,
        }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniforme em `(0, 1)`: nunca 0, evitando `log(0)` no Box-Muller.
    pub(crate) fn next_uniform(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 0.5) / 9_007_199_254_740_992.0
    }

    pub(crate) fn next_normal(&mut self) -> f64 {
        if let Some(z) = self.spare.take() {
            return z;
        }
        let u1 = self.next_uniform();
        let u2 = self.next_uniform();
        let r = (-2.0 * u1.ln()).sqrt();
        let theta = 2.0 * std::f64::consts::PI * u2;
        self.spare = Some(r * theta.sin());
        r * theta.cos()
    }
}

/// Percentil por posto mais próximo: `indice = round(p * (n - 1))`.
pub(crate) fn percentile(sorted: &[i64], p: f64) -> i64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((p * (sorted.len() - 1) as f64).round() as usize).min(sorted.len() - 1);
    sorted[idx]
}

/// Parâmetro opcional de desemprego do Monte Carlo (Fase 5.1).
///
/// Modelo mensal determinístico com a semente da simulação: estando
/// empregado no início do mês, sorteia-se a perda do emprego com
/// `probability_bps_per_month`; ao perdê-lo, sorteia-se uniformemente a
/// duração em `1..=max_duration_months`. Durante os meses desempregado o
/// aporte cai para `replacement_bps` do aporte normal. Sem o parâmetro (ou
/// com probabilidade zero) o comportamento é idêntico ao Monte Carlo
/// original — nenhum sorteio extra é consumido.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Unemployment {
    pub probability_bps_per_month: i64,
    pub max_duration_months: i64,
    pub replacement_bps: i64,
}

/// Lê `parameters.unemployment` (objeto) quando presente e não nulo.
pub(crate) fn parse_unemployment(
    params: &Map<String, Value>,
    prefix: &str,
) -> Result<Option<Unemployment>, String> {
    let raw = match params.get("unemployment") {
        None | Some(Value::Null) => return Ok(None),
        Some(v) => v,
    };
    let obj = raw
        .as_object()
        .ok_or_else(|| invalid(prefix, "unemployment"))?;
    let probability = int_param(obj, "probabilityBpsPerMonth", 0, 0, 10_000, prefix)
        .map_err(|_| invalid(prefix, "unemployment.probabilityBpsPerMonth"))?;
    let max_duration = int_param(obj, "maxDurationMonths", 6, 1, 120, prefix)
        .map_err(|_| invalid(prefix, "unemployment.maxDurationMonths"))?;
    let replacement = int_param(obj, "replacementBps", 0, 0, 10_000, prefix)
        .map_err(|_| invalid(prefix, "unemployment.replacementBps"))?;
    Ok(Some(Unemployment {
        probability_bps_per_month: probability,
        max_duration_months: max_duration,
        replacement_bps: replacement,
    }))
}

impl Unemployment {
    /// Aporte efetivo do mês, atualizando o estado emprego/desemprego.
    /// `episodes` conta entradas no desemprego; `unemployed_months` conta
    /// meses com aporte reduzido. O mês da perda já conta como desempregado.
    pub(crate) fn monthly_contribution(
        &self,
        monthly: i64,
        rng: &mut SplitMix64,
        employed: &mut bool,
        remaining_months: &mut i64,
        episodes: &mut i64,
        unemployed_months: &mut i64,
    ) -> i64 {
        let reduced = || {
            clamp_nonneg_money(
                round_ratio(monthly as i128 * self.replacement_bps as i128, 10_000),
            )
        };
        if !*employed {
            *unemployed_months += 1;
            *remaining_months -= 1;
            if *remaining_months <= 0 {
                *employed = true;
            }
            return reduced();
        }
        if self.probability_bps_per_month > 0 {
            let u = rng.next_uniform();
            if u * 10_000.0 < self.probability_bps_per_month as f64 {
                let draw = (rng.next_uniform() * self.max_duration_months as f64).floor() as i64;
                let duration = (draw + 1).clamp(1, self.max_duration_months);
                *episodes += 1;
                *unemployed_months += 1;
                *employed = false;
                *remaining_months = duration - 1;
                if *remaining_months <= 0 {
                    *employed = true;
                }
                return reduced();
            }
        }
        monthly
    }

    pub(crate) fn to_json(&self) -> Value {
        json!({
            "probabilityBpsPerMonth": self.probability_bps_per_month,
            "maxDurationMonths": self.max_duration_months,
            "replacementBps": self.replacement_bps,
        })
    }
}

pub fn monte_carlo(action: &Value) -> Result<Value, String> {
    const PREFIX: &str = "Parâmetro de Monte Carlo inválido";
    let params = params_of(action, PREFIX)?;
    let initial = int_param(&params, "initialAmount", 0, 0, MAX_MONEY, PREFIX)?;
    let monthly = int_param(&params, "monthlyContribution", 0, 0, MAX_MONEY, PREFIX)?;
    let months = int_param(&params, "months", 120, 1, 1200, PREFIX)?;
    let annual_return = int_param(&params, "annualReturnBps", 0, -9_999, 100_000, PREFIX)?;
    let annual_vol = int_param(&params, "annualVolatilityBps", 1_000, 0, 10_000, PREFIX)?;
    let simulations = int_param(&params, "simulations", 1_000, 100, 20_000, PREFIX)?;
    let seed = seed_param(&params, PREFIX)?;
    let target = optional_money_param(&params, "targetAmount", PREFIX)?;
    // Fase 5.1: desemprego opcional; ausente preserva o resultado original.
    let unemployment = parse_unemployment(&params, PREFIX)?;

    // Meses amostrados para a série anual: 0, 12, 24, ... e o mês final.
    let mut sample_months: Vec<i64> = vec![0];
    let mut m = 12;
    while m <= months {
        sample_months.push(m);
        m += 12;
    }
    if *sample_months.last().unwrap_or(&0) != months {
        sample_months.push(months);
    }

    let mean_monthly = monthly_rate(annual_return);
    let sigma_m = (annual_vol as f64 / 10_000.0) / (12.0f64).sqrt();
    let n_sims = simulations as usize;

    let mut rng = SplitMix64::new(seed);
    let mut unemployment_episodes: i64 = 0;
    let mut unemployment_months: i64 = 0;
    let mut finals: Vec<i64> = Vec::with_capacity(n_sims);
    let mut samples: Vec<Vec<i64>> = sample_months
        .iter()
        .map(|_| Vec::with_capacity(n_sims))
        .collect();

    for _ in 0..n_sims {
        let mut balance: i128 = initial as i128;
        samples[0].push(balance as i64);
        let mut next_sample = 1usize;
        let mut employed = true;
        let mut unemployment_remaining: i64 = 0;
        for month in 1..=months {
            // Com volatilidade zero o retorno é exatamente a média mensal e o
            // PRNG nem é avançado para o retorno: resultado idêntico ao cálculo
            // determinístico `round(saldo * (1 + m)) + aporte` (aporte ao fim do
            // mês). O sorteio de desemprego, quando habilitado, usa o mesmo
            // PRNG semeado e só é consumido com ele habilitado.
            let ret = if sigma_m == 0.0 {
                mean_monthly.clamp(-0.999_999, 10.0)
            } else {
                (mean_monthly + sigma_m * rng.next_normal()).clamp(-0.999_999, 10.0)
            };
            let contribution = match &unemployment {
                Some(u) => u.monthly_contribution(
                    monthly,
                    &mut rng,
                    &mut employed,
                    &mut unemployment_remaining,
                    &mut unemployment_episodes,
                    &mut unemployment_months,
                ),
                None => monthly,
            };
            let grown = round_money(balance as f64 * (1.0 + ret)) as i128;
            balance = (grown + contribution as i128).clamp(0, MAX_MONEY as i128);
            if next_sample < sample_months.len() && month == sample_months[next_sample] {
                samples[next_sample].push(balance as i64);
                next_sample += 1;
            }
        }
        finals.push(balance as i64);
    }

    finals.sort_unstable();
    for s in samples.iter_mut() {
        s.sort_unstable();
    }

    let sum: i128 = finals.iter().map(|v| *v as i128).sum();
    let mean_final = clamp_nonneg_money(round_ratio(sum, simulations as i128));

    let (success_bps, success_count, shortfall_bps, median_shortfall) = match target {
        Some(t) => {
            let count = finals.iter().filter(|v| **v >= t).count() as i64;
            let bps = round_ratio(10_000i128 * count as i128, simulations as i128) as i64;
            let mut shorts: Vec<i64> = finals
                .iter()
                .map(|v| (t as i128 - *v as i128).max(0) as i64)
                .collect();
            shorts.sort_unstable();
            (
                Some(bps),
                Some(count),
                Some(10_000 - bps),
                Some(percentile(&shorts, 0.5)),
            )
        }
        None => (None, None, None, None),
    };

    let yearly: Vec<Value> = sample_months
        .iter()
        .zip(samples.iter())
        .map(|(&month, vals)| {
            let year = if month == 0 { 0 } else { (month + 11) / 12 };
            json!({
                "year": year,
                "month": month,
                "p10": percentile(vals, 0.10),
                "p50": percentile(vals, 0.50),
                "p90": percentile(vals, 0.90),
            })
        })
        .collect();

    Ok(json!({
        "parameters": {
            "initialAmount": initial,
            "monthlyContribution": monthly,
            "months": months,
            "annualReturnBps": annual_return,
            "annualVolatilityBps": annual_vol,
            "simulations": simulations,
            "seed": seed,
            "targetAmount": target,
            "unemployment": unemployment.as_ref().map(|u| u.to_json()),
        },
        "unemployment": unemployment.as_ref().map(|u| {
            let mut summary = u.to_json();
            if let Some(obj) = summary.as_object_mut() {
                obj.insert("episodes".into(), json!(unemployment_episodes));
                obj.insert("unemployedMonths".into(), json!(unemployment_months));
            }
            summary
        }),
        "successBps": success_bps,
        "successCount": success_count,
        "shortfallProbabilityBps": shortfall_bps,
        "medianShortfall": median_shortfall,
        "percentiles": {
            "p5": percentile(&finals, 0.05),
            "p10": percentile(&finals, 0.10),
            "p25": percentile(&finals, 0.25),
            "p50": percentile(&finals, 0.50),
            "p75": percentile(&finals, 0.75),
            "p90": percentile(&finals, 0.90),
            "p95": percentile(&finals, 0.95),
        },
        "meanFinal": mean_final,
        "minFinal": finals.first().copied().unwrap_or(0),
        "maxFinal": finals.last().copied().unwrap_or(0),
        "yearly": yearly,
        "assumptions": [
            "Retornos mensais independentes com distribuição normal; retorno e volatilidade reais informados pelo usuário; aportes constantes em poder de compra.",
            if unemployment.is_some() {
                "Desemprego: probabilidade mensal de perda do emprego, duração uniforme sorteada entre 1 e o máximo informado e aporte reduzido à taxa de reposição nesses meses; mesma semente reproduz a simulação."
            } else {
                "Sem parâmetro de desemprego: aportes mensais constantes em todas as simulações."
            }
        ],
        "limitations": [
            "Não representa previsão de mercado; não considera impostos, custos ou mudanças nos aportes; caudas gordas e correlação entre meses não são modeladas."
        ],
    }))
}

// ---------------------------------------------------------------------------
// 2.2 Aposentadoria
// ---------------------------------------------------------------------------

pub fn retirement(action: &Value) -> Result<Value, String> {
    const PREFIX: &str = "Parâmetro de aposentadoria inválido";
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
    let monthly_contribution =
        int_param(&params, "monthlyContribution", 0, 0, MAX_MONEY, PREFIX)?;
    let monthly_expense = int_param(&params, "monthlyExpense", 0, 0, MAX_MONEY, PREFIX)?;
    let other_income = int_param(&params, "otherIncome", 0, 0, MAX_MONEY, PREFIX)?;
    let annual_return = int_param(&params, "annualReturnBps", 400, -9_999, 100_000, PREFIX)?;
    let retirement_return =
        int_param(&params, "retirementReturnBps", annual_return, -9_999, 100_000, PREFIX)?;
    let inflation = int_param(&params, "annualInflationBps", 0, 0, 100_000, PREFIX)?;

    let months_to_ret = (retirement_age - current_age) * 12;
    let months_in_ret = (life_expectancy - retirement_age) * 12;
    let withdrawal = (monthly_expense as i128 - other_income as i128).max(0) as i64;

    let i_a = monthly_rate(annual_return);
    let i_r = monthly_rate(retirement_return);

    // Meta em reais de hoje: valor presente das retiradas mensais.
    let target_today: i64 = if withdrawal == 0 {
        0
    } else if i_r.abs() < 1e-12 {
        clamp_nonneg_money(withdrawal as i128 * months_in_ret as i128)
    } else {
        let disc = (1.0 + i_r).powf(-(months_in_ret as f64));
        round_nonneg_money(withdrawal as f64 * (1.0 - disc) / i_r)
    };

    // Acumulação mensal (aporte ao fim do mês, arredondamento mensal).
    let mut acc_balances: Vec<i64> = Vec::with_capacity(months_to_ret as usize + 1);
    acc_balances.push(current_amount);
    let mut bal: i128 = current_amount as i128;
    for _ in 0..months_to_ret {
        let grown = round_money(bal as f64 * (1.0 + i_a)) as i128;
        bal = (grown + monthly_contribution as i128).clamp(0, MAX_MONEY as i128);
        acc_balances.push(bal as i64);
    }
    let projected_today = *acc_balances.last().unwrap_or(&current_amount);

    let infl_factor_ret = annual_factor(inflation, months_to_ret);
    let target_nominal = round_nonneg_money(target_today as f64 * infl_factor_ret);
    let projected_nominal = round_nonneg_money(projected_today as f64 * infl_factor_ret);

    let gap = (target_today as i128 - projected_today as i128).max(0);
    let surplus = (projected_today as i128 - target_today as i128).max(0);

    let funded_ratio: i64 = if target_today > 0 {
        round_ratio(
            10_000i128 * projected_today as i128,
            target_today as i128,
        )
        .clamp(0, i64::MAX as i128) as i64
    } else {
        10_000
    };

    // Aporte mensal (termos reais) que atinge a meta, pela fórmula da anuidade
    // com arredondamento para cima. `null` se o valor não for finito ou
    // exceder MAX_MONEY.
    let required: Option<i64> = {
        let pow_n = (1.0 + i_a).powf(months_to_ret as f64);
        let fv_current = current_amount as f64 * pow_n;
        if !pow_n.is_finite() {
            // Transborda em f64: com patrimônio inicial o valor futuro já
            // supera qualquer meta finita; sem ele, o resultado não é finito.
            if current_amount > 0 {
                Some(0)
            } else {
                None
            }
        } else if (target_today as f64) <= fv_current {
            Some(0)
        } else if i_a.abs() < 1e-12 {
            let v = ((target_today - current_amount) as f64 / months_to_ret as f64).ceil();
            if !v.is_finite() || v < 0.0 || v > MAX_MONEY as f64 {
                None
            } else {
                Some(v as i64)
            }
        } else {
            let pmt = (target_today as f64 - fv_current) * i_a / (pow_n - 1.0);
            if !pmt.is_finite() || pmt < 0.0 || pmt > MAX_MONEY as f64 {
                None
            } else {
                Some(pmt.ceil() as i64)
            }
        }
    };

    // Decumulação: retiradas ao fim de cada mês; se o saldo ficar negativo,
    // os recursos acabam naquele mês.
    let mut ret_balances: Vec<i64> = Vec::with_capacity(months_in_ret as usize + 1);
    ret_balances.push(projected_today);
    let mut depletion: Option<i64> = None;
    {
        let mut b: i128 = projected_today as i128;
        for k in 1..=months_in_ret {
            let grown = round_money(b as f64 * (1.0 + i_r)) as i128;
            let next = grown - withdrawal as i128;
            if next < 0 {
                depletion = Some(k);
                ret_balances.push(0);
                for _ in k..months_in_ret {
                    ret_balances.push(0);
                }
                break;
            }
            b = next.clamp(0, MAX_MONEY as i128);
            ret_balances.push(b as i64);
        }
    }
    let lasts = depletion.is_none();
    let depletion_age = depletion.map(|k| retirement_age + (k - 1) / 12);

    let total_contributions =
        clamp_nonneg_money(monthly_contribution as i128 * months_to_ret as i128);

    let initial_withdrawal_rate: Option<i64> = if projected_today > 0 {
        Some(
            round_ratio(
                10_000i128 * withdrawal as i128 * 12,
                projected_today as i128,
            )
            .clamp(0, i64::MAX as i128) as i64,
        )
    } else {
        None
    };

    // Série anual: mês 0, múltiplos de 12 e o mês final.
    let total_months = months_to_ret + months_in_ret;
    let mut sample_ts: Vec<i64> = vec![0];
    let mut t = 12;
    while t < total_months {
        sample_ts.push(t);
        t += 12;
    }
    if total_months > 0 {
        sample_ts.push(total_months);
    }

    let yearly: Vec<Value> = sample_ts
        .iter()
        .map(|&month| {
            let age = current_age + month / 12;
            let (balance_real, phase, depleted) = if month <= months_to_ret {
                (
                    acc_balances[month as usize],
                    "accumulation",
                    false,
                )
            } else {
                let idx = (month - months_to_ret) as usize;
                let depleted = depletion
                    .map(|k| month >= months_to_ret + k)
                    .unwrap_or(false);
                (ret_balances[idx], "retirement", depleted)
            };
            let balance_nominal =
                round_nonneg_money(balance_real as f64 * annual_factor(inflation, month));
            json!({
                "age": age,
                "year": age - current_age,
                "phase": phase,
                "balanceReal": balance_real,
                "balanceNominal": balance_nominal,
                "depleted": depleted,
            })
        })
        .collect();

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
            "annualInflationBps": inflation,
        },
        "monthsToRetirement": months_to_ret,
        "monthsInRetirement": months_in_ret,
        "monthlyWithdrawalToday": withdrawal,
        "targetToday": target_today,
        "targetNominal": target_nominal,
        "projectedToday": projected_today,
        "projectedNominal": projected_nominal,
        "gapToday": clamp_nonneg_money(gap),
        "surplusToday": clamp_nonneg_money(surplus),
        "requiredMonthlyContribution": required,
        "fundedRatioBps": funded_ratio,
        "initialWithdrawalRateBps": initial_withdrawal_rate,
        "totalContributions": total_contributions,
        "lastsThroughLifeExpectancy": lasts,
        "depletionMonths": depletion,
        "depletionAge": depletion_age,
        "yearly": yearly,
        "assumptions": [
            "Valores em termos reais (poder de compra de hoje) na acumulação e na aposentadoria; a inflação é usada apenas para converter para valores nominais.",
            "Aportes constantes em termos reais, ao fim de cada mês, até a aposentadoria; retiradas ao fim de cada mês durante a aposentadoria."
        ],
        "limitations": [
            "Retornos reais constantes são hipóteses, não previsões; não considera impostos, custos, mudanças de renda ou de despesas, nem mortalidade individual.",
            "requiredMonthlyContribution é null quando o aporte necessário não é finito ou excede o limite monetário."
        ],
    }))
}

// ---------------------------------------------------------------------------
// 2.3 Planejamento imobiliário (comprar x alugar)
// ---------------------------------------------------------------------------

pub fn real_estate(action: &Value) -> Result<Value, String> {
    const PREFIX: &str = "Parâmetro imobiliário inválido";
    let params = params_of(action, PREFIX)?;

    let property_price = match params.get("propertyPrice") {
        None | Some(Value::Null) => {
            return Err(invalid(PREFIX, "propertyPrice"));
        }
        Some(v) => v
            .as_i64()
            .filter(|n| (1..=MAX_MONEY).contains(n))
            .ok_or_else(|| invalid(PREFIX, "propertyPrice"))?,
    };
    let down_payment = int_param(&params, "downPayment", 0, 0, MAX_MONEY, PREFIX)?;
    if down_payment > property_price {
        return Err(invalid(PREFIX, "downPayment"));
    }
    let financing_months = int_param(&params, "financingMonths", 360, 1, 600, PREFIX)?;
    let financing_rate_bps =
        int_param(&params, "financingAnnualRateBps", 0, 0, 100_000, PREFIX)?;
    let system: String = match params.get("system") {
        None | Some(Value::Null) => "price".to_owned(),
        Some(v) => match v.as_str() {
            Some(s @ ("price" | "sac")) => s.to_owned(),
            _ => return Err(invalid(PREFIX, "system")),
        },
    };
    let monthly_rent = int_param(&params, "monthlyRent", 0, 0, MAX_MONEY, PREFIX)?;
    let inflation = int_param(&params, "annualInflationBps", 0, 0, 100_000, PREFIX)?;
    let investment_return =
        int_param(&params, "annualInvestmentReturnBps", 0, -9_999, 100_000, PREFIX)?;
    let appreciation =
        int_param(&params, "annualAppreciationBps", inflation, -9_999, 100_000, PREFIX)?;
    let rent_adjustment =
        int_param(&params, "annualRentAdjustmentBps", inflation, -9_999, 100_000, PREFIX)?;
    let upfront_bps = int_param(&params, "upfrontCostsBps", 0, 0, 10_000, PREFIX)?;
    let ownership_bps = int_param(&params, "ownershipAnnualCostsBps", 0, 0, 10_000, PREFIX)?;
    let selling_bps = int_param(&params, "sellingCostsBps", 0, 0, 10_000, PREFIX)?;
    let horizon = int_param(&params, "horizonMonths", financing_months, 1, 600, PREFIX)?;

    let loan: i64 = property_price - down_payment;
    let upfront_costs = clamp_nonneg_money(round_ratio(
        property_price as i128 * upfront_bps as i128,
        10_000,
    ));
    let c0 = down_payment as i128 + upfront_costs as i128;

    // Financiamento (valores nominais, centavos, mês a mês).
    let n_fin = financing_months as usize;
    // Índices 1..=financing_months; índice 0 sem uso (exceto saldo devedor).
    let mut parcela: Vec<i128> = vec![0; n_fin + 1];
    let mut debt_after: Vec<i128> = vec![0; n_fin + 1];
    debt_after[0] = loan as i128;
    let mut total_interest: i128 = 0;

    if loan > 0 {
        // Motor PRICE/SAC compartilhado com as contas `loan` (Fase 3.3);
        // algoritmo idêntico ao anterior, apenas extraído para
        // `domain::amortization`.
        let amortized = super::amortization::amortize(
            loan,
            financing_rate_bps,
            financing_months as u32,
            &system,
        );
        for (index, row) in amortized.rows.iter().enumerate() {
            parcela[index + 1] = row.payment as i128;
            debt_after[index + 1] = row.balance_after as i128;
        }
        total_interest = amortized.total_interest as i128;
    }

    let total_paid: i128 = parcela.iter().sum();
    let financing = json!({
        "system": system,
        "financedAmount": loan,
        "monthlyPaymentFirst": if loan > 0 { clamp_nonneg_money(parcela[1]) } else { 0 },
        "monthlyPaymentLast": if loan > 0 { clamp_nonneg_money(parcela[n_fin]) } else { 0 },
        "totalPaid": if loan > 0 { clamp_nonneg_money(total_paid) } else { 0 },
        "totalInterest": if loan > 0 { clamp_nonneg_money(total_interest) } else { 0 },
        "totalAmortized": loan,
        "upfrontCosts": upfront_costs,
        "loanToValueBps": if loan > 0 {
            round_ratio(10_000i128 * loan as i128, property_price as i128) as i64
        } else {
            0
        },
    });

    // Comparação comprar x alugar (mensal, k = 1..=horizon).
    let h = horizon as usize;
    let r_m = monthly_rate(investment_return);
    let mut property_value: Vec<f64> = vec![0.0; h + 1];
    let mut renter_wealth: Vec<f64> = vec![0.0; h + 1];
    property_value[0] = property_price as f64;
    renter_wealth[0] = c0 as f64;
    let mut total_rent_today = 0.0f64;
    let mut total_ownership_today = 0.0f64;
    let mut breakeven: Option<i64> = None;

    for k in 1..=h {
        let v = property_price as f64 * annual_factor(appreciation, k as i64);
        property_value[k] = v;
        let own_cost = v * ownership_bps as f64 / 10_000.0 / 12.0;
        let pay: f64 = if k <= n_fin {
            parcela[k] as f64
        } else {
            0.0
        };
        let buyer_outflow = pay + own_cost;
        // Aluguel reajustado uma vez ao ano: o fator muda a cada 12 meses.
        let rent_k = monthly_rent as f64
            * (1.0 + rent_adjustment as f64 / 10_000.0)
                .powf(((k - 1) / 12) as f64);
        let deflator = annual_factor(inflation, k as i64);
        total_rent_today += rent_k / deflator;
        total_ownership_today += own_cost / deflator;

        renter_wealth[k] =
            renter_wealth[k - 1] * (1.0 + r_m) + (buyer_outflow - rent_k);

        let debt_k: i128 = if k <= n_fin { debt_after[k] } else { 0 };
        if breakeven.is_none() && v - debt_k as f64 >= renter_wealth[k] {
            breakeven = Some(k as i64);
        }
    }

    let debt_at = |k: usize| -> i128 {
        if k == 0 {
            loan as i128
        } else if k <= n_fin {
            debt_after[k]
        } else {
            0
        }
    };

    // Série em reais de hoje: k = 0, 12, 24, ... e o mês H.
    let mut sample_ks: Vec<usize> = vec![0];
    let mut k = 12usize;
    while k < h {
        sample_ks.push(k);
        k += 12;
    }
    if h > 0 {
        sample_ks.push(h);
    }

    let yearly: Vec<Value> = sample_ks
        .iter()
        .map(|&month| {
            let year = if month == 0 {
                0
            } else {
                ((month as i64 + 11) / 12) as i64
            };
            let (buy, rent, prop_today, debt_today) = if month == 0 {
                // Coerente com buy(k)=V(k)-saldoDevedor(k): V(0)-loan = downPayment.
                (
                    down_payment,
                    clamp_nonneg_money(c0),
                    property_price,
                    loan,
                )
            } else {
                let deflator = annual_factor(inflation, month as i64);
                let debt_k = debt_at(month);
                let buy = round_money(
                    (property_value[month] - debt_k as f64) / deflator,
                );
                let rent = round_money(renter_wealth[month] / deflator);
                let prop = round_nonneg_money(property_value[month] / deflator);
                let debt = round_nonneg_money(debt_k as f64 / deflator);
                (buy, rent, prop, debt)
            };
            let diff = (buy as i128 - rent as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
            json!({
                "month": month as i64,
                "year": year,
                "buyNetWorth": buy,
                "rentNetWorth": rent,
                "difference": diff,
                "propertyValue": prop_today,
                "debtBalance": debt_today,
            })
        })
        .collect();

    let deflator_h = annual_factor(inflation, horizon);
    let v_h = property_value[h];
    let debt_h = debt_at(h) as f64;
    let buy_final = round_money(
        (v_h * (1.0 - selling_bps as f64 / 10_000.0) - debt_h) / deflator_h,
    );
    let rent_final = round_money(renter_wealth[h] / deflator_h);
    let diff_today =
        (buy_final as i128 - rent_final as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
    let better = if diff_today > 0 {
        "buy"
    } else if diff_today < 0 {
        "rent"
    } else {
        "tie"
    };
    let breakeven_year = breakeven.map(|m| (m + 11) / 12);

    Ok(json!({
        "parameters": {
            "propertyPrice": property_price,
            "downPayment": down_payment,
            "financingMonths": financing_months,
            "financingAnnualRateBps": financing_rate_bps,
            "system": system,
            "monthlyRent": monthly_rent,
            "annualInflationBps": inflation,
            "annualInvestmentReturnBps": investment_return,
            "annualAppreciationBps": appreciation,
            "annualRentAdjustmentBps": rent_adjustment,
            "upfrontCostsBps": upfront_bps,
            "ownershipAnnualCostsBps": ownership_bps,
            "sellingCostsBps": selling_bps,
            "horizonMonths": horizon,
        },
        "financing": financing,
        "buyNetWorthToday": buy_final,
        "rentNetWorthToday": rent_final,
        "differenceToday": diff_today,
        "betterOption": better,
        "breakevenMonth": breakeven,
        "breakevenYear": breakeven_year,
        "totalRentPaidToday": round_nonneg_money(total_rent_today),
        "totalOwnershipCostsToday": round_nonneg_money(total_ownership_today),
        "totalUpfrontCosts": upfront_costs,
        "yearly": yearly,
        "assumptions": [
            "O locatário investe o mesmo caixa inicial do comprador (entrada + custos iniciais) e aplica/saca mensalmente a diferença entre o desembolso do comprador e o aluguel.",
            "O aluguel é reajustado uma vez ao ano; o valor do imóvel é capitalizado mensalmente; a série e os finais são convertidos para reais de hoje pela inflação.",
            "Custos de venda são aplicados apenas ao patrimônio final do comprador no horizonte."
        ],
        "limitations": [
            "Não representa previsão de mercado; o patrimônio do locatário pode ficar negativo no modelo (financiado implicitamente).",
            "Não considera impostos sobre ganho de capital, seguros detalhados, vacância, liquidez do imóvel nem mudanças nas premissas ao longo do tempo."
        ],
    }))
}

// ---------------------------------------------------------------------------
// Testes
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn mc(params: Value) -> Result<Value, String> {
        monte_carlo(&json!({"type": "monte_carlo", "parameters": params}))
    }
    fn ret(params: Value) -> Result<Value, String> {
        retirement(&json!({"type": "retirement_plan", "parameters": params}))
    }
    fn re(params: Value) -> Result<Value, String> {
        real_estate(&json!({"type": "real_estate_plan", "parameters": params}))
    }

    // -- Monte Carlo --------------------------------------------------------

    #[test]
    fn monte_carlo_defaults() {
        let out = mc(json!({})).unwrap();
        let p = &out["parameters"];
        assert_eq!(p["initialAmount"], 0);
        assert_eq!(p["monthlyContribution"], 0);
        assert_eq!(p["months"], 120);
        assert_eq!(p["annualReturnBps"], 0);
        assert_eq!(p["annualVolatilityBps"], 1000);
        assert_eq!(p["simulations"], 1000);
        assert_eq!(p["seed"], 42);
        assert!(p["targetAmount"].is_null());
        assert!(out["successBps"].is_null());
        assert!(out["successCount"].is_null());
        assert!(out["shortfallProbabilityBps"].is_null());
        assert!(out["medianShortfall"].is_null());
        assert!(out["percentiles"]["p50"].is_number());
        assert_eq!(out["yearly"][0]["month"], 0);
        assert_eq!(out["yearly"][0]["p50"], 0);
    }

    #[test]
    fn monte_carlo_validation() {
        let cases: Vec<(Value, &str)> = vec![
            (json!({"initialAmount": -1}), "initialAmount"),
            (json!({"initialAmount": 1.5}), "initialAmount"),
            (json!({"monthlyContribution": -5}), "monthlyContribution"),
            (json!({"months": 0}), "months"),
            (json!({"months": 1201}), "months"),
            (json!({"months": "12"}), "months"),
            (json!({"annualReturnBps": -10000}), "annualReturnBps"),
            (json!({"annualReturnBps": 100001}), "annualReturnBps"),
            (json!({"annualVolatilityBps": -1}), "annualVolatilityBps"),
            (json!({"annualVolatilityBps": 10001}), "annualVolatilityBps"),
            (json!({"simulations": 99}), "simulations"),
            (json!({"simulations": 20001}), "simulations"),
            (json!({"seed": -1}), "seed"),
            (json!({"seed": 2.5}), "seed"),
            (json!({"targetAmount": 0}), "targetAmount"),
            (json!({"targetAmount": -10}), "targetAmount"),
        ];
        for (params, name) in cases {
            let err = mc(params).unwrap_err();
            assert_eq!(
                err,
                format!("Parâmetro de Monte Carlo inválido: {name}"),
                "caso {name}"
            );
        }
        // targetAmount null explícito é válido (sem meta).
        assert!(mc(json!({"targetAmount": null, "simulations": 100})).is_ok());
        // seed grande (u64) é aceita.
        let out = mc(json!({"seed": 18446744073709551615u64, "simulations": 100})).unwrap();
        assert_eq!(out["parameters"]["seed"], 18446744073709551615u64);
    }

    #[test]
    fn monte_carlo_volatility_zero_is_deterministic() {
        let out = mc(json!({
            "initialAmount": 100000, "monthlyContribution": 10000, "months": 12,
            "annualReturnBps": 0, "annualVolatilityBps": 0, "simulations": 100,
            "targetAmount": 220000
        }))
        .unwrap();
        // 100000 + 12 * 10000, sem juros.
        for key in ["p5", "p10", "p25", "p50", "p75", "p90", "p95"] {
            assert_eq!(out["percentiles"][key], 220000, "{key}");
        }
        assert_eq!(out["meanFinal"], 220000);
        assert_eq!(out["minFinal"], 220000);
        assert_eq!(out["maxFinal"], 220000);
        assert_eq!(out["successBps"], 10000);
        assert_eq!(out["successCount"], 100);
        assert_eq!(out["shortfallProbabilityBps"], 0);
        assert_eq!(out["medianShortfall"], 0);
        assert_eq!(out["yearly"][0], json!({"year": 0, "month": 0, "p10": 100000, "p50": 100000, "p90": 100000}));
        assert_eq!(out["yearly"][1]["p10"], 220000);
        assert_eq!(out["yearly"][1]["p50"], 220000);
        assert_eq!(out["yearly"][1]["p90"], 220000);
    }

    #[test]
    fn monte_carlo_volatility_zero_matches_monthly_compounding() {
        let out = mc(json!({
            "initialAmount": 100000, "monthlyContribution": 5000, "months": 36,
            "annualReturnBps": 1200, "annualVolatilityBps": 0, "simulations": 100
        }))
        .unwrap();
        // Recalcula a fórmula determinística mês a mês.
        let m = (1.0 + 1200f64 / 10_000.0).powf(1.0 / 12.0) - 1.0;
        let mut balance: i128 = 100000;
        for _ in 0..36 {
            balance = (balance as f64 * (1.0 + m)).round() as i128 + 5000;
        }
        assert_eq!(out["percentiles"]["p10"], out["percentiles"]["p50"]);
        assert_eq!(out["percentiles"]["p50"], out["percentiles"]["p90"]);
        assert_eq!(out["percentiles"]["p50"].as_i64(), Some(balance as i64));
        assert_eq!(out["meanFinal"].as_i64(), Some(balance as i64));
    }

    #[test]
    fn monte_carlo_volatility_zero_target_missed() {
        let out = mc(json!({
            "initialAmount": 0, "monthlyContribution": 1000, "months": 12,
            "annualReturnBps": 0, "annualVolatilityBps": 0, "simulations": 100,
            "targetAmount": 20000
        }))
        .unwrap();
        assert_eq!(out["percentiles"]["p50"], 12000);
        assert_eq!(out["successBps"], 0);
        assert_eq!(out["successCount"], 0);
        assert_eq!(out["shortfallProbabilityBps"], 10000);
        assert_eq!(out["medianShortfall"], 8000);
    }

    #[test]
    fn monte_carlo_same_seed_same_output_and_dispersion() {
        let params = json!({
            "initialAmount": 100000, "monthlyContribution": 10000, "months": 120,
            "annualReturnBps": 300, "annualVolatilityBps": 2500, "simulations": 500,
            "seed": 7, "targetAmount": 1500000
        });
        let a = mc(params.clone()).unwrap();
        let b = mc(params).unwrap();
        assert_eq!(a, b, "mesma seed deve reproduzir exatamente a saída");

        let p = &a["percentiles"];
        let (p10, p50, p90) = (
            p["p10"].as_i64().unwrap(),
            p["p50"].as_i64().unwrap(),
            p["p90"].as_i64().unwrap(),
        );
        assert!(p10 <= p50 && p50 <= p90, "percentis ordenados: {p10} {p50} {p90}");
        assert!(p10 < p90, "volatilidade > 0 deve gerar dispersão");
        assert!(a["minFinal"].as_i64().unwrap() < p10);
        assert!(a["maxFinal"].as_i64().unwrap() > p90);
        let success = a["successBps"].as_i64().unwrap();
        assert!(success > 0 && success < 10000, "sucesso intermediário: {success}");
        assert_eq!(
            a["shortfallProbabilityBps"].as_i64().unwrap(),
            10_000 - success
        );

        // Seed diferente: dispersão diferente (percentis não devem coincidir todos).
        let other = mc(json!({
            "initialAmount": 100000, "monthlyContribution": 10000, "months": 120,
            "annualReturnBps": 300, "annualVolatilityBps": 2500, "simulations": 500,
            "seed": 8, "targetAmount": 1500000
        }))
        .unwrap();
        assert_ne!(a["percentiles"], other["percentiles"]);
    }

    #[test]
    fn monte_carlo_unemployment_changes_probability_and_is_deterministic() {
        let base = json!({
            "initialAmount": 0, "monthlyContribution": 100000, "months": 120,
            "annualReturnBps": 300, "annualVolatilityBps": 1500, "simulations": 500,
            "seed": 7, "targetAmount": 12000000
        });
        let without = mc(base.clone()).unwrap();
        assert!(without["unemployment"].is_null());
        assert!(without["parameters"]["unemployment"].is_null());
        let success_without = without["successBps"].as_i64().unwrap();

        let mut with_params = base;
        with_params["unemployment"] = json!({
            "probabilityBpsPerMonth": 1000, "maxDurationMonths": 12, "replacementBps": 0
        });
        let with_a = mc(with_params.clone()).unwrap();
        let with_b = mc(with_params).unwrap();
        assert_eq!(with_a, with_b, "mesma semente reproduz com desemprego");
        let episodes = with_a["unemployment"]["episodes"].as_i64().unwrap();
        let months = with_a["unemployment"]["unemployedMonths"].as_i64().unwrap();
        assert!(episodes > 0 && months >= episodes);
        let success_with = with_a["successBps"].as_i64().unwrap();
        assert!(
            success_with < success_without,
            "desemprego deve reduzir a probabilidade: {success_with} < {success_without}"
        );

        // Volatilidade zero + desemprego: continua determinístico por semente.
        let zero_vol = json!({
            "initialAmount": 0, "monthlyContribution": 100000, "months": 24,
            "annualReturnBps": 0, "annualVolatilityBps": 0, "simulations": 100,
            "seed": 3,
            "unemployment": {"probabilityBpsPerMonth": 5000, "maxDurationMonths": 6, "replacementBps": 5000}
        });
        let z1 = mc(zero_vol.clone()).unwrap();
        let z2 = mc(zero_vol).unwrap();
        assert_eq!(z1, z2);
        assert!(z1["unemployment"]["unemployedMonths"].as_i64().unwrap() > 0);
        assert!(z1["percentiles"]["p50"].as_i64().unwrap() < 24 * 100000);

        // Validação do objeto aninhado.
        for (bad, name) in [
            (json!({"unemployment": 3}), "unemployment"),
            (
                json!({"unemployment": {"probabilityBpsPerMonth": 10001}}),
                "unemployment.probabilityBpsPerMonth",
            ),
            (
                json!({"unemployment": {"maxDurationMonths": 0}}),
                "unemployment.maxDurationMonths",
            ),
            (
                json!({"unemployment": {"maxDurationMonths": 121}}),
                "unemployment.maxDurationMonths",
            ),
            (
                json!({"unemployment": {"replacementBps": -1}}),
                "unemployment.replacementBps",
            ),
        ] {
            let err = mc(bad).unwrap_err();
            assert!(err.contains(name), "{err} deveria citar {name}");
        }
    }

    #[test]
    fn monte_carlo_yearly_includes_final_month_not_multiple_of_12() {
        let out = mc(json!({
            "initialAmount": 0, "monthlyContribution": 1000, "months": 25,
            "annualReturnBps": 0, "annualVolatilityBps": 0, "simulations": 100
        }))
        .unwrap();
        let months: Vec<i64> = out["yearly"]
            .as_array()
            .unwrap()
            .iter()
            .map(|y| y["month"].as_i64().unwrap())
            .collect();
        let years: Vec<i64> = out["yearly"]
            .as_array()
            .unwrap()
            .iter()
            .map(|y| y["year"].as_i64().unwrap())
            .collect();
        assert_eq!(months, vec![0, 12, 24, 25]);
        assert_eq!(years, vec![0, 1, 2, 3]);
        assert_eq!(out["yearly"][3]["p50"], 25000);
    }

    // -- Aposentadoria -------------------------------------------------------

    #[test]
    fn retirement_defaults_and_validation() {
        let out = ret(json!({})).unwrap();
        let p = &out["parameters"];
        assert_eq!(p["currentAge"], 30);
        assert_eq!(p["retirementAge"], 65);
        assert_eq!(p["lifeExpectancy"], 90);
        assert_eq!(p["annualReturnBps"], 400);
        assert_eq!(p["retirementReturnBps"], 400);
        assert_eq!(out["monthsToRetirement"], 420);
        assert_eq!(out["monthsInRetirement"], 300);
        assert_eq!(out["fundedRatioBps"], 10000);
        assert!(out["lastsThroughLifeExpectancy"].as_bool().unwrap());

        let cases: Vec<(Value, &str)> = vec![
            (json!({"currentAge": -1}), "currentAge"),
            (json!({"currentAge": 121}), "currentAge"),
            (json!({"currentAge": 70}), "retirementAge"), // padrão 65 <= 70
            (json!({"currentAge": 65, "retirementAge": 65}), "retirementAge"),
            (json!({"lifeExpectancy": 60}), "lifeExpectancy"), // padrão 65 >= 60
            (json!({"retirementAge": 65, "lifeExpectancy": 65}), "lifeExpectancy"),
            (json!({"currentAmount": -1}), "currentAmount"),
            (json!({"monthlyExpense": 1.5}), "monthlyExpense"),
            (json!({"annualReturnBps": -10000}), "annualReturnBps"),
            (json!({"annualInflationBps": -1}), "annualInflationBps"),
            (json!({"otherIncome": "x"}), "otherIncome"),
        ];
        for (params, name) in cases {
            let err = ret(params).unwrap_err();
            assert_eq!(
                err,
                format!("Parâmetro de aposentadoria inválido: {name}"),
                "caso {name}"
            );
        }
    }

    #[test]
    fn retirement_zero_return_present_value_and_required() {
        // Retorno zero: meta = W * meses de aposentadoria.
        let out = ret(json!({
            "currentAge": 30, "retirementAge": 65, "lifeExpectancy": 90,
            "currentAmount": 0, "monthlyContribution": 0,
            "monthlyExpense": 100000, "otherIncome": 0,
            "annualReturnBps": 0, "retirementReturnBps": 0, "annualInflationBps": 0
        }))
        .unwrap();
        assert_eq!(out["monthlyWithdrawalToday"], 100000);
        assert_eq!(out["targetToday"], 30_000_000); // 100000 * 300
        assert_eq!(out["targetNominal"], 30_000_000);
        assert_eq!(out["projectedToday"], 0);
        assert_eq!(out["gapToday"], 30_000_000);
        assert_eq!(out["surplusToday"], 0);
        assert_eq!(out["fundedRatioBps"], 0);
        // ceil(30_000_000 / 420) = 71429
        assert_eq!(out["requiredMonthlyContribution"], 71429);
        assert!(71_429i64 * 420 >= 30_000_000);
        assert!(71_428i64 * 420 < 30_000_000);
        // Sem patrimônio: acaba no primeiro mês.
        assert!(out["initialWithdrawalRateBps"].is_null());
        assert_eq!(out["depletionMonths"], 1);
        assert_eq!(out["depletionAge"], 65);
        assert_eq!(out["lastsThroughLifeExpectancy"], false);
    }

    #[test]
    fn retirement_other_income_covers_expense() {
        let out = ret(json!({
            "currentAge": 30, "retirementAge": 65, "lifeExpectancy": 90,
            "currentAmount": 1200000, "monthlyContribution": 10000,
            "monthlyExpense": 50000, "otherIncome": 80000,
            "annualReturnBps": 0, "retirementReturnBps": 0
        }))
        .unwrap();
        assert_eq!(out["monthlyWithdrawalToday"], 0);
        assert_eq!(out["targetToday"], 0);
        assert_eq!(out["fundedRatioBps"], 10000);
        assert_eq!(out["requiredMonthlyContribution"], 0);
        assert_eq!(out["projectedToday"], 1200000 + 10000 * 420);
        assert_eq!(out["initialWithdrawalRateBps"], 0); // W=0, projetado > 0
        assert_eq!(out["lastsThroughLifeExpectancy"], true);
        assert!(out["depletionMonths"].is_null());
        assert!(out["depletionAge"].is_null());
    }

    #[test]
    fn retirement_exactly_funded_lasts_through_life_expectancy() {
        // 120 meses de aposentadoria x 100000 = 12_000_000.
        let out = ret(json!({
            "currentAge": 30, "retirementAge": 65, "lifeExpectancy": 75,
            "currentAmount": 12_000_000, "monthlyContribution": 0,
            "monthlyExpense": 100000, "otherIncome": 0,
            "annualReturnBps": 0, "retirementReturnBps": 0
        }))
        .unwrap();
        assert_eq!(out["targetToday"], 12_000_000);
        assert_eq!(out["projectedToday"], 12_000_000);
        assert_eq!(out["gapToday"], 0);
        assert_eq!(out["surplusToday"], 0);
        assert_eq!(out["fundedRatioBps"], 10000);
        assert_eq!(out["requiredMonthlyContribution"], 0);
        // round(10000 * 100000 * 12 / 12_000_000) = 1000
        assert_eq!(out["initialWithdrawalRateBps"], 1000);
        assert_eq!(out["lastsThroughLifeExpectancy"], true);
        assert!(out["depletionMonths"].is_null());
        assert_eq!(out["yearly"].as_array().unwrap().last().unwrap()["age"], 75);
        assert_eq!(
            out["yearly"].as_array().unwrap().last().unwrap()["balanceReal"],
            0
        );
    }

    #[test]
    fn retirement_depletes_before_life_expectancy() {
        // Metade do necessário: 6_000_000 / 100_000 = 60 meses; acaba no 61º.
        let out = ret(json!({
            "currentAge": 30, "retirementAge": 65, "lifeExpectancy": 75,
            "currentAmount": 6_000_000, "monthlyContribution": 0,
            "monthlyExpense": 100000, "otherIncome": 0,
            "annualReturnBps": 0, "retirementReturnBps": 0
        }))
        .unwrap();
        assert_eq!(out["depletionMonths"], 61);
        assert_eq!(out["depletionAge"], 70); // 65 + (61 - 1) / 12
        assert_eq!(out["lastsThroughLifeExpectancy"], false);
        assert_eq!(out["fundedRatioBps"], 5000);
        // ceil((12_000_000 - 6_000_000) / 420) = ceil(14285.71) = 14286
        assert_eq!(out["requiredMonthlyContribution"], 14286);
        // O ponto final está zerado e marcado como esgotado.
        let last = out["yearly"].as_array().unwrap().last().unwrap();
        assert_eq!(last["balanceReal"], 0);
        assert_eq!(last["depleted"], true);
        assert_eq!(last["phase"], "retirement");
    }

    #[test]
    fn retirement_required_contribution_reaches_goal_with_return() {
        let base = json!({
            "currentAge": 30, "retirementAge": 65, "lifeExpectancy": 90,
            "currentAmount": 0, "monthlyContribution": 0,
            "monthlyExpense": 200000, "otherIncome": 50000,
            "annualReturnBps": 600, "retirementReturnBps": 600,
            "annualInflationBps": 0
        });
        let out = ret(base.clone()).unwrap();
        let required = out["requiredMonthlyContribution"].as_i64().unwrap();
        assert!(required > 0);
        let target = out["targetToday"].as_i64().unwrap();

        let mut with_required = base;
        with_required["monthlyContribution"] = json!(required);
        let funded = ret(with_required).unwrap();
        let projected = funded["projectedToday"].as_i64().unwrap();
        // A fórmula analítica com ceil atinge a meta a menos do desvio de
        // arredondamento mensal (poucos centavos).
        assert!(
            projected >= target - 10_000,
            "projetado {projected} deve atingir (aprox.) a meta {target}"
        );
        assert_eq!(funded["totalContributions"], required * 420);
    }

    #[test]
    fn retirement_nominal_values_inflate_from_retirement_date() {
        let out = ret(json!({
            "currentAge": 30, "retirementAge": 65, "lifeExpectancy": 90,
            "currentAmount": 100000, "monthlyContribution": 0,
            "monthlyExpense": 100000,
            "annualReturnBps": 0, "retirementReturnBps": 0,
            "annualInflationBps": 500
        }))
        .unwrap();
        // 35 anos de inflação a 5% a.a.
        let factor = 1.05f64.powi(35);
        let expected_projected = (100000f64 * factor).round() as i64;
        let expected_target = (30_000_000f64 * factor).round() as i64;
        assert!((out["projectedNominal"].as_i64().unwrap() - expected_projected).abs() <= 2);
        assert!((out["targetNominal"].as_i64().unwrap() - expected_target).abs() <= 2);
        // Série: começa na idade atual em valores reais e nominais iguais.
        let first = &out["yearly"][0];
        assert_eq!(first["age"], 30);
        assert_eq!(first["year"], 0);
        assert_eq!(first["phase"], "accumulation");
        assert_eq!(first["balanceReal"], 100000);
        assert_eq!(first["balanceNominal"], 100000);
        assert_eq!(first["depleted"], false);
    }

    #[test]
    fn retirement_yearly_series_bounds_and_phases() {
        let out = ret(json!({
            "currentAge": 30, "retirementAge": 65, "lifeExpectancy": 90,
            "currentAmount": 500000, "monthlyContribution": 10000,
            "monthlyExpense": 100000,
            "annualReturnBps": 400, "retirementReturnBps": 400
        }))
        .unwrap();
        let yearly = out["yearly"].as_array().unwrap();
        assert_eq!(yearly.first().unwrap()["age"], 30);
        assert_eq!(yearly.last().unwrap()["age"], 90);
        // Um ponto por ano de 30 a 90, inclusive.
        assert_eq!(yearly.len(), 61);
        for (i, point) in yearly.iter().enumerate() {
            let age = point["age"].as_i64().unwrap();
            assert_eq!(age, 30 + i as i64);
            assert_eq!(point["year"].as_i64().unwrap(), i as i64);
            let expected_phase = if age <= 65 { "accumulation" } else { "retirement" };
            assert_eq!(point["phase"], expected_phase, "idade {age}");
        }
        // O ponto da aposentadoria usa o projetado calculado.
        let at_retirement = &yearly[35];
        assert_eq!(at_retirement["age"], 65);
        assert_eq!(at_retirement["balanceReal"], out["projectedToday"]);
    }

    // -- Imobiliário ---------------------------------------------------------

    #[test]
    fn real_estate_validation() {
        let cases: Vec<(Value, &str)> = vec![
            (json!({}), "propertyPrice"),
            (json!({"propertyPrice": 0}), "propertyPrice"),
            (json!({"propertyPrice": -1}), "propertyPrice"),
            (json!({"propertyPrice": 1.5}), "propertyPrice"),
            (json!({"propertyPrice": 100000, "downPayment": 100001}), "downPayment"),
            (json!({"propertyPrice": 100000, "downPayment": -1}), "downPayment"),
            (json!({"propertyPrice": 100000, "financingMonths": 0}), "financingMonths"),
            (json!({"propertyPrice": 100000, "financingMonths": 601}), "financingMonths"),
            (
                json!({"propertyPrice": 100000, "financingAnnualRateBps": -1}),
                "financingAnnualRateBps",
            ),
            (json!({"propertyPrice": 100000, "system": "fixed"}), "system"),
            (json!({"propertyPrice": 100000, "system": 3}), "system"),
            (json!({"propertyPrice": 100000, "monthlyRent": -1}), "monthlyRent"),
            (json!({"propertyPrice": 100000, "upfrontCostsBps": 10001}), "upfrontCostsBps"),
            (
                json!({"propertyPrice": 100000, "ownershipAnnualCostsBps": -1}),
                "ownershipAnnualCostsBps",
            ),
            (json!({"propertyPrice": 100000, "sellingCostsBps": 10001}), "sellingCostsBps"),
            (json!({"propertyPrice": 100000, "horizonMonths": 0}), "horizonMonths"),
            (json!({"propertyPrice": 100000, "horizonMonths": 601}), "horizonMonths"),
            (
                json!({"propertyPrice": 100000, "annualInvestmentReturnBps": -10000}),
                "annualInvestmentReturnBps",
            ),
        ];
        for (params, name) in cases {
            let err = re(params).unwrap_err();
            assert_eq!(
                err,
                format!("Parâmetro imobiliário inválido: {name}"),
                "caso {name}"
            );
        }
    }

    #[test]
    fn real_estate_cash_purchase_no_financing() {
        let out = re(json!({
            "propertyPrice": 50_000_000, "downPayment": 50_000_000,
            "monthlyRent": 0, "horizonMonths": 120
        }))
        .unwrap();
        let f = &out["financing"];
        assert_eq!(f["financedAmount"], 0);
        assert_eq!(f["monthlyPaymentFirst"], 0);
        assert_eq!(f["monthlyPaymentLast"], 0);
        assert_eq!(f["totalPaid"], 0);
        assert_eq!(f["totalInterest"], 0);
        assert_eq!(f["totalAmortized"], 0);
        assert_eq!(f["loanToValueBps"], 0);
        // Sem custos/valorização/retorno, comprar à vista empata com alugar a 0.
        assert_eq!(out["buyNetWorthToday"], 50_000_000);
        assert_eq!(out["rentNetWorthToday"], 50_000_000);
        assert_eq!(out["differenceToday"], 0);
        assert_eq!(out["betterOption"], "tie");
        assert_eq!(out["breakevenMonth"], 1);
        let first = &out["yearly"][0];
        assert_eq!(first["buyNetWorth"], 50_000_000);
        assert_eq!(first["rentNetWorth"], 50_000_000);
        assert_eq!(first["propertyValue"], 50_000_000);
        assert_eq!(first["debtBalance"], 0);
    }

    #[test]
    fn real_estate_price_zero_rate() {
        let out = re(json!({
            "propertyPrice": 2_000_000, "downPayment": 800_000,
            "financingMonths": 12, "financingAnnualRateBps": 0, "system": "price"
        }))
        .unwrap();
        let f = &out["financing"];
        assert_eq!(f["system"], "price");
        assert_eq!(f["financedAmount"], 1_200_000);
        assert_eq!(f["monthlyPaymentFirst"], 100_000);
        assert_eq!(f["monthlyPaymentLast"], 100_000);
        assert_eq!(f["totalPaid"], 1_200_000);
        assert_eq!(f["totalInterest"], 0);
        assert_eq!(f["totalAmortized"], 1_200_000);
        assert_eq!(f["loanToValueBps"], 6000);
        // Horizonte padrão = prazo do financiamento.
        assert_eq!(out["parameters"]["horizonMonths"], 12);
        assert_eq!(out["yearly"].as_array().unwrap().last().unwrap()["month"], 12);
    }

    #[test]
    fn real_estate_sac_zero_rate() {
        let out = re(json!({
            "propertyPrice": 2_000_000, "downPayment": 800_000,
            "financingMonths": 12, "financingAnnualRateBps": 0, "system": "sac"
        }))
        .unwrap();
        let f = &out["financing"];
        assert_eq!(f["system"], "sac");
        assert_eq!(f["monthlyPaymentFirst"], 100_000);
        assert_eq!(f["monthlyPaymentLast"], 100_000);
        assert_eq!(f["totalPaid"], 1_200_000);
        assert_eq!(f["totalInterest"], 0);
        assert_eq!(f["totalAmortized"], 1_200_000);
    }

    #[test]
    fn real_estate_price_vs_sac_with_interest() {
        let common = |system: &str| {
            json!({
                "propertyPrice": 2_000_000, "downPayment": 800_000,
                "financingMonths": 12, "financingAnnualRateBps": 1200,
                "system": system, "horizonMonths": 12
            })
        };
        let price = re(common("price")).unwrap();
        let sac = re(common("sac")).unwrap();

        let pf = &price["financing"];
        let sf = &sac["financing"];
        // PRICE: parcelas (quase) constantes — a última absorve o resíduo do
        // arredondamento mensal de juros/parcela (até ~0,5 centavo por mês).
        let p_first = pf["monthlyPaymentFirst"].as_i64().unwrap();
        let p_last = pf["monthlyPaymentLast"].as_i64().unwrap();
        assert!((p_first - p_last).abs() <= 20, "PRICE {p_first} vs {p_last}");
        // SAC: parcela decrescente de forma material.
        let s_first = sf["monthlyPaymentFirst"].as_i64().unwrap();
        let s_last = sf["monthlyPaymentLast"].as_i64().unwrap();
        assert!(s_first > s_last + 1000, "SAC {s_first} vs {s_last}");
        assert!(s_first > p_first, "primeira parcela SAC maior que a PRICE");
        // Totais amortizados = principal; pagos - juros ≈ principal.
        for fin in [&pf, &sf] {
            assert_eq!(fin["financedAmount"], 1_200_000);
            assert_eq!(fin["totalAmortized"], 1_200_000);
            let paid = fin["totalPaid"].as_i64().unwrap();
            let interest = fin["totalInterest"].as_i64().unwrap();
            assert!(
                (paid - interest - 1_200_000).abs() <= 2,
                "pagos {paid} juros {interest}"
            );
            assert!(interest > 0);
        }
        // SAC paga menos juros que PRICE no mesmo prazo.
        assert!(
            sf["totalInterest"].as_i64().unwrap() < pf["totalInterest"].as_i64().unwrap()
        );
    }

    #[test]
    fn real_estate_buy_wins_with_high_rent() {
        let out = re(json!({
            "propertyPrice": 1_200_000, "downPayment": 200_000,
            "financingMonths": 10, "financingAnnualRateBps": 0,
            "monthlyRent": 200_000, "horizonMonths": 10
        }))
        .unwrap();
        // Comprador: 1_200_000. Locatário: 200_000 + 10 * (100_000 - 200_000).
        assert_eq!(out["buyNetWorthToday"], 1_200_000);
        assert_eq!(out["rentNetWorthToday"], -800_000);
        assert_eq!(out["differenceToday"], 2_000_000);
        assert_eq!(out["betterOption"], "buy");
        assert_eq!(out["breakevenMonth"], 1);
        assert_eq!(out["breakevenYear"], 1);
        assert_eq!(out["totalRentPaidToday"], 2_000_000);
        assert_eq!(out["totalOwnershipCostsToday"], 0);
        assert_eq!(out["totalUpfrontCosts"], 0);
    }

    #[test]
    fn real_estate_rent_wins_with_investment_return() {
        // Sem valorização, aluguel zero e retorno do locatário de 12% a.a.:
        // os juros sobre o caixa inicial e as parcelas superam o imóvel parado.
        let out = re(json!({
            "propertyPrice": 1_200_000, "downPayment": 600_000,
            "financingMonths": 12, "financingAnnualRateBps": 0,
            "monthlyRent": 0, "annualInvestmentReturnBps": 1200,
            "annualAppreciationBps": 0, "horizonMonths": 120
        }))
        .unwrap();
        assert_eq!(out["buyNetWorthToday"], 1_200_000);
        assert!(out["rentNetWorthToday"].as_i64().unwrap() > 1_200_000);
        assert!(out["differenceToday"].as_i64().unwrap() < 0);
        assert_eq!(out["betterOption"], "rent");
    }

    #[test]
    fn real_estate_breakeven_after_upfront_costs_are_absorbed() {
        // Custos iniciais altos deixam o locatário à frente no início; a
        // valorização de 12% a.a. do imóvel faz o comprador ultrapassar depois.
        let out = re(json!({
            "propertyPrice": 10_000_000, "downPayment": 1_000_000,
            "financingMonths": 360, "financingAnnualRateBps": 0,
            "monthlyRent": 0, "annualInvestmentReturnBps": 0,
            "annualAppreciationBps": 1200, "annualInflationBps": 0,
            "upfrontCostsBps": 1000, "horizonMonths": 120
        }))
        .unwrap();
        assert_eq!(out["financing"]["upfrontCosts"], 1_000_000);
        assert_eq!(out["totalUpfrontCosts"], 1_000_000);
        // Mês 0: comprador = entrada (imóvel - dívida); locatário = entrada + custos.
        let first = &out["yearly"][0];
        assert_eq!(first["buyNetWorth"], 1_000_000);
        assert_eq!(first["rentNetWorth"], 2_000_000);
        assert_eq!(first["difference"], -1_000_000);
        assert_eq!(first["propertyValue"], 10_000_000);
        assert_eq!(first["debtBalance"], 9_000_000);
        let breakeven = out["breakevenMonth"].as_i64().unwrap();
        assert!(
            (2..=24).contains(&breakeven),
            "breakeven esperado nos primeiros 2 anos: {breakeven}"
        );
        assert_eq!(
            out["breakevenYear"].as_i64().unwrap(),
            (breakeven + 11) / 12
        );
        assert_eq!(out["betterOption"], "buy");
        assert!(out["differenceToday"].as_i64().unwrap() > 0);
    }

    #[test]
    fn real_estate_series_in_todays_money_with_inflation() {
        // Valorização = inflação (padrão): o imóvel vale sempre o preço de hoje
        // em reais de hoje; o caixa parado do locatário perde valor real.
        let out = re(json!({
            "propertyPrice": 10_000_000, "downPayment": 10_000_000,
            "monthlyRent": 0, "annualInflationBps": 1000,
            "annualInvestmentReturnBps": 0, "horizonMonths": 24
        }))
        .unwrap();
        assert_eq!(out["parameters"]["annualAppreciationBps"], 1000);
        assert_eq!(out["parameters"]["annualRentAdjustmentBps"], 1000);
        let yearly = out["yearly"].as_array().unwrap();
        for point in yearly {
            assert_eq!(point["propertyValue"], 10_000_000, "mês {point}");
            assert_eq!(point["buyNetWorth"], 10_000_000, "mês {point}");
        }
        let last = yearly.last().unwrap();
        assert_eq!(last["month"], 24);
        assert_eq!(last["year"], 2);
        // 10_000_000 / 1.10^2 = 8_264_462.81 -> 8264463
        assert_eq!(last["rentNetWorth"], 8_264_463);
        assert_eq!(out["buyNetWorthToday"], 10_000_000);
        assert_eq!(out["rentNetWorthToday"], 8_264_463);
        assert_eq!(out["betterOption"], "buy");
    }

    #[test]
    fn real_estate_rent_adjusts_annually_and_ownership_costs() {
        // Reajuste de 12% a.a. uma vez ao ano: meses 1-12 sem reajuste,
        // mês 13 já com um reajuste cheio. Sem inflação, nominais = reais.
        let out = re(json!({
            "propertyPrice": 12_000_000, "downPayment": 12_000_000,
            "monthlyRent": 100_000, "annualRentAdjustmentBps": 1200,
            "annualAppreciationBps": 0, "ownershipAnnualCostsBps": 0,
            "horizonMonths": 13
        }))
        .unwrap();
        // 12 * 100_000 + 112_000 = 1_312_000
        assert_eq!(out["totalRentPaidToday"], 1_312_000);
        // Locatário: 12_000_000 - 1_312_000 (retorno 0, sem parcelas).
        assert_eq!(out["rentNetWorthToday"], 10_688_000);
        assert_eq!(out["buyNetWorthToday"], 12_000_000);

        // Custo anual de propriedade de 1% a.a. sobre imóvel parado:
        // 12_000_000 * 1% / 12 * 12 meses = 120_000.
        let out = re(json!({
            "propertyPrice": 12_000_000, "downPayment": 12_000_000,
            "monthlyRent": 0, "ownershipAnnualCostsBps": 100,
            "annualAppreciationBps": 0, "horizonMonths": 12
        }))
        .unwrap();
        assert_eq!(out["totalOwnershipCostsToday"], 120_000);
        // O desembolso mensal do comprador vai para o caixa do locatário.
        assert_eq!(out["rentNetWorthToday"], 12_000_000 + 120_000);
    }

    #[test]
    fn real_estate_selling_costs_only_at_horizon() {
        let base = json!({
            "propertyPrice": 12_000_000, "downPayment": 12_000_000,
            "monthlyRent": 0, "horizonMonths": 12
        });
        let plain = re(base.clone()).unwrap();
        let mut with_selling = base;
        with_selling["sellingCostsBps"] = json!(500); // 5%
        let discounted = re(with_selling).unwrap();
        // 12_000_000 * 0.95 = 11_400_000 no final...
        assert_eq!(discounted["buyNetWorthToday"], 11_400_000);
        assert_eq!(plain["buyNetWorthToday"], 12_000_000);
        // ...mas a série intermediária (antes do horizonte) não abate a venda.
        for point in discounted["yearly"].as_array().unwrap() {
            assert_eq!(point["buyNetWorth"], 12_000_000);
        }
    }
}
