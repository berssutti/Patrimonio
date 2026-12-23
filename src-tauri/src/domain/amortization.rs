//! Motor de amortização PRICE/SAC compartilhado (Fase 3.3 do plano de lacunas).
//!
//! Extraído de `planning_advanced::real_estate` (planejador imobiliário) para
//! ser reutilizado também pelas contas `loan` (financiamentos/empréstimos),
//! sem alterar nenhum resultado: o algoritmo é exatamente o mesmo —
//! parcela PRICE constante arredondada ao centavo com ajuste na última
//! parcela, juros mensais arredondados sobre o saldo, e SAC com amortização
//! quase constante via arredondamento cumulativo (soma exata do principal).
//!
//! Convenções: valores monetários em centavos (`i64`), taxa anual em
//! pontos-base (bps, 10000 = 100%) convertida para mensal por equivalência
//! composta `(1+taxa)^(1/12)-1`, arredondamento ao centavo mais próximo.

use super::{array, id, month_day};
use chrono::{Months, NaiveDate};
use serde_json::{json, Value};

pub(super) const MAX_LOAN_MONEY: i64 = 9_007_199_254_740_991;

/// Campos próprios de uma conta `loan` que são removidos de contas comuns.
pub(super) const LOAN_FIELDS: &[&str] = &[
    "loanPrincipal",
    "loanAnnualRateBps",
    "loanTermMonths",
    "loanSystem",
    "loanStartDate",
    "loanDueDay",
    "loanLiabilityId",
];

fn round_money(x: f64) -> i64 {
    if x.is_nan() {
        0
    } else if x >= MAX_LOAN_MONEY as f64 {
        MAX_LOAN_MONEY
    } else if x <= -(MAX_LOAN_MONEY as f64) {
        -MAX_LOAN_MONEY
    } else {
        x.round() as i64
    }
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

/// Taxa mensal equivalente à taxa anual em bps (composição anual).
pub(crate) fn monthly_rate(annual_bps: i64) -> f64 {
    (1.0 + annual_bps as f64 / 10_000.0).powf(1.0 / 12.0) - 1.0
}

/// Uma parcela do cronograma de amortização (valores em centavos).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AmortizationRow {
    pub payment: i64,
    pub interest: i64,
    pub principal: i64,
    pub balance_after: i64,
}

/// Cronograma completo de um financiamento: uma linha por mês (1..=prazo).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Amortization {
    pub rows: Vec<AmortizationRow>,
    pub total_interest: i64,
    pub total_paid: i64,
}

/// Gera o cronograma PRICE/SAC de `principal` em `months` parcelas mensais.
///
/// `system` é `"price"` (parcelas constantes, última ajustada) ou `"sac"`
/// (amortização constante via arredondamento cumulativo). Qualquer outro
/// valor é tratado como PRICE pelo planejador, que valida antes; as contas
/// `loan` validam o sistema na escrita. Com `principal == 0` o cronograma é
/// todo zerado. Pressupõe `months >= 1` e `annual_bps >= 0` (validados pelos
/// chamadores).
pub(crate) fn amortize(principal: i64, annual_bps: i64, months: u32, system: &str) -> Amortization {
    let n = months.max(1) as i64;
    let mut rows: Vec<AmortizationRow> = Vec::with_capacity(n as usize);
    let mut total_interest: i128 = 0;
    let mut total_paid: i128 = 0;

    if principal > 0 {
        let j = monthly_rate(annual_bps);
        if system == "sac" {
            // SAC: amortização ~constante via arredondamento cumulativo, de modo
            // que a soma seja exatamente o principal e a última parcela ajuste
            // o resíduo.
            let mut saldo: i128 = principal as i128;
            let mut amortized: i128 = 0;
            for k in 1..=n {
                let interest = round_money(saldo as f64 * j) as i128;
                let amort = if k == n {
                    principal as i128 - amortized
                } else {
                    round_ratio(principal as i128 * k as i128, n as i128)
                        - round_ratio(principal as i128 * (k - 1) as i128, n as i128)
                };
                let pay = amort + interest;
                saldo -= amort;
                amortized += amort;
                total_interest += interest;
                total_paid += pay;
                rows.push(AmortizationRow {
                    payment: pay.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                    interest: interest.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                    principal: amort.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                    balance_after: saldo.max(0).clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                });
            }
        } else {
            // PRICE: parcela constante; a última (ou uma quitação antecipada
            // por arredondamento) é ajustada para zerar o saldo exato.
            let pmt_f = if j.abs() < 1e-12 {
                principal as f64 / n as f64
            } else {
                principal as f64 * j / (1.0 - (1.0 + j).powf(-(n as f64)))
            };
            let pmt = round_money(pmt_f) as i128;
            let mut saldo: i128 = principal as i128;
            for k in 1..=n {
                if saldo <= 0 {
                    rows.push(AmortizationRow {
                        payment: 0,
                        interest: 0,
                        principal: 0,
                        balance_after: 0,
                    });
                    continue;
                }
                let interest = round_money(saldo as f64 * j) as i128;
                let mut pay = if k == n { saldo + interest } else { pmt };
                if pay - interest > saldo {
                    pay = saldo + interest;
                }
                saldo -= pay - interest;
                if saldo < 0 {
                    saldo = 0;
                }
                total_interest += interest;
                total_paid += pay;
                rows.push(AmortizationRow {
                    payment: pay.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                    interest: interest.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                    principal: (pay - interest).clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                    balance_after: saldo.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
                });
            }
        }
    } else {
        for _ in 0..n {
            rows.push(AmortizationRow {
                payment: 0,
                interest: 0,
                principal: 0,
                balance_after: 0,
            });
        }
    }

    Amortization {
        rows,
        total_interest: total_interest.clamp(0, MAX_LOAN_MONEY as i128) as i64,
        total_paid: total_paid.clamp(0, MAX_LOAN_MONEY as i128) as i64,
    }
}

// ---------------------------------------------------------------------------
// Contas `loan`: termos, cronograma datado e saldo devedor
// ---------------------------------------------------------------------------
//
// Campos gravados na conta (`type = "loan"`), todos em centavos/bps inteiros:
// - `loanPrincipal`: principal em centavos da moeda da conta (> 0);
// - `loanAnnualRateBps`: taxa anual nominal em bps (0..=100000);
// - `loanTermMonths`: prazo total em meses (1..=600);
// - `loanSystem`: `"price"` ou `"sac"` (ausente = `"price"`);
// - `loanStartDate`: desembolso/contratação (`YYYY-MM-DD`);
// - `loanDueDay`: dia de vencimento mensal (1..=31, limitado ao fim do mês);
// - `loanLiabilityId`: vínculo opcional com um passivo manual (`assets` com
//   `kind = "liability"`). Quando vinculado, o passivo manual sai dos totais
//   do patrimônio e só o saldo devedor calculado do financiamento conta —
//   nunca os dois. Ao quitar (saldo zero), o vínculo continua excluindo o
//   passivo manual até ser desfeito editando a conta.

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LoanTerms {
    pub principal: i64,
    pub annual_bps: i64,
    pub months: u32,
    pub system: String,
    pub start: NaiveDate,
    pub due_day: u32,
}

fn int_in(v: &Value, min: i64, max: i64) -> Option<i64> {
    v.as_i64()
        .filter(|n| (min..=max).contains(n))
        .or_else(|| {
            v.as_u64().and_then(|n| {
                if n <= i64::MAX as u64 && (min..=max).contains(&(n as i64)) {
                    Some(n as i64)
                } else {
                    None
                }
            })
        })
}

/// Lê os termos de uma conta `loan` já gravada. Tolerante a documento antigo
/// ou mesclado: qualquer campo inválido/ausente retorna `None` (a conta é
/// exibida sem cronograma e sem saldo devedor derivado, nunca com número
/// inventado).
pub(crate) fn loan_terms(account: &Value) -> Option<LoanTerms> {
    if account["type"].as_str() != Some("loan") {
        return None;
    }
    let principal = int_in(&account["loanPrincipal"], 1, MAX_LOAN_MONEY)?;
    let annual_bps = match account.get("loanAnnualRateBps") {
        None | Some(Value::Null) => 0,
        Some(v) => int_in(v, 0, 100_000)?,
    };
    let months = int_in(&account["loanTermMonths"], 1, 600)? as u32;
    let system = match account.get("loanSystem") {
        None | Some(Value::Null) => "price".to_owned(),
        Some(v) => match v.as_str() {
            Some(s @ ("price" | "sac")) => s.to_owned(),
            _ => return None,
        },
    };
    let start_text = account["loanStartDate"].as_str()?;
    let start = NaiveDate::parse_from_str(start_text, "%Y-%m-%d").ok()?;
    if start.to_string() != start_text {
        return None;
    }
    let due_day = int_in(&account["loanDueDay"], 1, 31)? as u32;
    Some(LoanTerms {
        principal,
        annual_bps,
        months,
        system,
        start,
        due_day,
    })
}

/// Primeira data de vencimento: o primeiro `due_day` **estritamente depois**
/// do desembolso; as seguintes, mês a mês no mesmo dia (limitado ao fim do
/// mês, ex.: dia 31 em fevereiro vira o último dia).
fn first_due_date(terms: &LoanTerms) -> NaiveDate {
    let mut due = month_day(terms.start, terms.due_day);
    if due <= terms.start {
        let next = terms
            .start
            .checked_add_months(Months::new(1))
            .unwrap_or(terms.start);
        due = month_day(next, terms.due_day);
    }
    due
}

/// Uma parcela datada do cronograma de um financiamento.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LoanInstallment {
    pub number: u32,
    pub due_date: NaiveDate,
    pub amount: i64,
    pub interest: i64,
    pub principal: i64,
    pub balance_after: i64,
}

/// Cronograma datado completo: parcela 1 na primeira data de vencimento e
/// uma por mês até o prazo.
pub(crate) fn loan_schedule(terms: &LoanTerms) -> Vec<LoanInstallment> {
    let amortized = amortize(terms.principal, terms.annual_bps, terms.months, &terms.system);
    let mut due = first_due_date(terms);
    let mut out = Vec::with_capacity(amortized.rows.len());
    for (index, row) in amortized.rows.iter().enumerate() {
        if index > 0 {
            due = due
                .checked_add_months(Months::new(1))
                .map(|d| month_day(d, terms.due_day))
                .unwrap_or(due);
        }
        out.push(LoanInstallment {
            number: index as u32 + 1,
            due_date: due,
            amount: row.payment,
            interest: row.interest,
            principal: row.principal,
            balance_after: row.balance_after,
        });
    }
    out
}

/// Parcelas vencidas até `date` (vencimento `<= date`), apenas a partir do
/// desembolso.
fn paid_count(schedule: &[LoanInstallment], terms: &LoanTerms, date: NaiveDate) -> usize {
    if date < terms.start {
        return 0;
    }
    schedule.iter().filter(|i| i.due_date <= date).count()
}

/// Saldo devedor em `date`: zero antes do desembolso, o principal entre o
/// desembolso e a primeira parcela, o saldo após a última parcela vencida
/// até a data e zero após a quitação pelo cronograma.
pub(crate) fn outstanding_at(terms: &LoanTerms, date: NaiveDate) -> i64 {
    outstanding_in_schedule(terms, &loan_schedule(terms), date)
}

fn outstanding_in_schedule(terms: &LoanTerms, schedule: &[LoanInstallment], date: NaiveDate) -> i64 {
    if date < terms.start {
        return 0;
    }
    let paid = paid_count(schedule, terms, date);
    if paid == 0 {
        terms.principal
    } else {
        schedule
            .get(paid - 1)
            .map(|i| i.balance_after)
            .unwrap_or(0)
    }
}

fn remove_loan_fields(item: &mut Value) {
    if let Some(obj) = item.as_object_mut() {
        for field in LOAN_FIELDS {
            obj.remove(*field);
        }
    }
}

/// Normaliza/valida os campos de financiamento de uma conta no `put`.
///
/// Em contas que não são `loan`, remove qualquer campo de financiamento
/// residual (ex.: ao trocar o tipo de volta para conta corrente). Em contas
/// `loan`: valida rigorosamente principal/taxa/prazo/sistema/início/dia,
/// fixa `initialBalance` em zero (o saldo devedor é calculado, não vem de
/// lançamentos) e valida o vínculo opcional com o passivo manual.
pub(crate) fn normalize_loan_account(state: &Value, item: &mut Value) -> Result<(), String> {
    let err = |field: &str| format!("{field} inválido no financiamento");
    let existing = array(state, "accounts")
        .iter()
        .find(|a| id(a) == id(item))
        .cloned();
    if item["type"].as_str() != Some("loan") {
        // Trocar o tipo de um financiamento vinculado exige desvincular antes
        // (editar mantendo `loan` e limpando `loanLiabilityId`).
        if let Some(previous) = &existing {
            if previous["type"].as_str() == Some("loan")
                && previous["loanLiabilityId"]
                    .as_str()
                    .map(|s| !s.is_empty())
                    .unwrap_or(false)
            {
                return Err(
                    "Desvincule o passivo manual do financiamento antes de mudar o tipo da conta"
                        .into(),
                );
            }
        }
        remove_loan_fields(item);
        return Ok(());
    }
    // Converter uma conta com movimentações/vínculos em financiamento é
    // recusado: o saldo devedor é calculado pelo cronograma e a conta `loan`
    // não aceita lançamentos (ver `check_transaction`).
    if existing.is_some() {
        let item_id = id(item).to_owned();
        let referenced = [
            ("transactions", &["accountId", "destinationAccountId"][..]),
            ("recurrences", &["accountId"][..]),
            ("cards", &["accountId"][..]),
            ("investments", &["accountId"][..]),
        ]
        .iter()
        .any(|(table, fields)| {
            array(state, table)
                .iter()
                .any(|v| fields.iter().any(|f| v[*f].as_str() == Some(item_id.as_str())))
        });
        if referenced {
            return Err(
                "Conta com movimentações vinculadas não pode virar financiamento/empréstimo".into(),
            );
        }
    }

    // Apelidos tolerados na entrada (ex.: payloads de outras telas/integrações):
    // o valor é copiado para o campo canônico e o apelido é removido, para o
    // registro gravado ter uma única forma (`loan*`).
    let aliases: &[(&str, &[&str])] = &[
        ("loanPrincipal", &["principal"]),
        (
            "loanAnnualRateBps",
            &["annualRateBps", "interestRateBps", "financingAnnualRateBps"],
        ),
        ("loanTermMonths", &["termMonths", "financingMonths", "months"]),
        ("loanSystem", &["system", "amortizationSystem"]),
        ("loanStartDate", &["startDate"]),
        ("loanDueDay", &["dueDay"]),
        ("loanLiabilityId", &["liabilityId", "linkedLiabilityId"]),
    ];
    for (canonical, names) in aliases {
        if item[*canonical].is_null() {
            for name in *names {
                if !item[*name].is_null() {
                    item[*canonical] = item[*name].clone();
                    break;
                }
            }
        }
        if let Some(obj) = item.as_object_mut() {
            for name in *names {
                obj.remove(*name);
            }
        }
    }

    let principal = int_in(&item["loanPrincipal"], 1, MAX_LOAN_MONEY).ok_or(err("loanPrincipal"))?;
    item["loanPrincipal"] = json!(principal);

    let annual_bps = match item.get("loanAnnualRateBps") {
        None | Some(Value::Null) => 0,
        Some(v) => int_in(v, 0, 100_000).ok_or(err("loanAnnualRateBps"))?,
    };
    item["loanAnnualRateBps"] = json!(annual_bps);

    let months = int_in(&item["loanTermMonths"], 1, 600).ok_or(err("loanTermMonths"))?;
    item["loanTermMonths"] = json!(months);

    let system = match item.get("loanSystem") {
        None | Some(Value::Null) => "price".to_owned(),
        Some(v) => match v.as_str() {
            Some(s @ ("price" | "sac")) => s.to_owned(),
            _ => return Err(err("loanSystem")),
        },
    };
    item["loanSystem"] = json!(system);

    let start_text = item["loanStartDate"]
        .as_str()
        .ok_or(err("loanStartDate"))?
        .to_owned();
    let start = NaiveDate::parse_from_str(&start_text, "%Y-%m-%d").map_err(|_| err("loanStartDate"))?;
    if start.to_string() != start_text {
        return Err(err("loanStartDate"));
    }

    let due_day = int_in(&item["loanDueDay"], 1, 31).ok_or(err("loanDueDay"))?;
    item["loanDueDay"] = json!(due_day);

    // O saldo devedor é calculado pelo cronograma: saldo inicial (`initialBalance`)
    // não se aplica e movimentações na conta são recusadas no domínio.
    match item.get("initialBalance") {
        None | Some(Value::Null) => {}
        Some(v) if v.as_i64() == Some(0) => {}
        _ => return Err("Conta de financiamento não possui saldo inicial".into()),
    }
    item["initialBalance"] = json!(0);

    // Vínculo opcional com o passivo manual (`assets` kind liability).
    // Ausente/nulo/vazio = sem vínculo: desfaz qualquer vínculo anterior ao
    // regravarem-se os campos da conta (a remoção é a forma de desvincular).
    let link_value = item.get("loanLiabilityId").cloned();
    let has_link = match &link_value {
        None | Some(Value::Null) => false,
        Some(v) => v.as_str().map(|s| !s.is_empty()).unwrap_or(true),
    };
    if !has_link {
        if let Some(obj) = item.as_object_mut() {
            obj.remove("loanLiabilityId");
        }
    } else if let Some(v) = link_value {
        {
            let link = v.as_str().filter(|s| !s.is_empty()).ok_or_else(|| {
                "loanLiabilityId inválido no financiamento".to_owned()
            })?;
            let link = link.to_owned();
            let item_id = id(item);
            let liability = array(state, "assets").iter().find(|a| {
                id(a) == link && a["kind"].as_str() == Some("liability")
            });
            let Some(liability) = liability else {
                return Err("Passivo manual vinculado não encontrado: loanLiabilityId".into());
            };
            let liability_currency = liability["currency"]
                .as_str()
                .unwrap_or("BRL")
                .to_ascii_uppercase();
            let loan_currency = item["currency"].as_str().unwrap_or("BRL").to_ascii_uppercase();
            if liability_currency != loan_currency {
                return Err(
                    "Passivo manual vinculado deve estar na mesma moeda do financiamento: loanLiabilityId"
                        .into(),
                );
            }
            if array(state, "accounts").iter().any(|a| {
                id(a) != item_id
                    && a["type"].as_str() == Some("loan")
                    && a["loanLiabilityId"].as_str() == Some(link.as_str())
            }) {
                return Err("Passivo manual já vinculado a outro financiamento: loanLiabilityId".into());
            }
            item["loanLiabilityId"] = json!(link);
        }
    }
    Ok(())
}

/// Enriquece as contas `loan` do snapshot com saldo devedor atual calculado,
/// próxima parcela e cronograma completo datado (tudo na moeda da conta,
/// com `outstandingBrl` convertido quando há cotação; sem cotação, `null`).
pub(crate) fn enrich_loan_accounts(state: &Value, result: &mut Value) -> Result<(), String> {
    let today_text = result["asOf"].as_str().unwrap_or("").to_owned();
    let today = NaiveDate::parse_from_str(&today_text, "%Y-%m-%d")
        .unwrap_or_else(|_| chrono::Local::now().date_naive());
    let today_string = today.to_string();
    let Some(accounts) = result["accounts"].as_array_mut() else {
        return Ok(());
    };
    for account in accounts.iter_mut() {
        let Some(terms) = loan_terms(account) else {
            continue;
        };
        let schedule = loan_schedule(&terms);
        let paid = paid_count(&schedule, &terms, today);
        let outstanding = outstanding_in_schedule(&terms, &schedule, today);
        let next = schedule.get(paid);
        let currency = account["currency"].as_str().unwrap_or("BRL").to_owned();
        let outstanding_brl =
            super::portfolio::convert_amount(state, &currency, &today_string, outstanding)?;
        if let Some(obj) = account.as_object_mut() {
            obj.insert("outstandingBalance".into(), json!(outstanding));
            obj.insert("outstandingBrl".into(), outstanding_brl.map(Value::from).unwrap_or(Value::Null));
            obj.insert("paidInstallments".into(), json!(paid));
            obj.insert("totalInstallments".into(), json!(terms.months));
            obj.insert("settled".into(), json!(paid >= schedule.len() && !schedule.is_empty()));
            obj.insert(
                "nextDueDate".into(),
                next.map(|i| json!(i.due_date.to_string())).unwrap_or(Value::Null),
            );
            obj.insert(
                "nextPaymentAmount".into(),
                next.map(|i| json!(i.amount)).unwrap_or(Value::Null),
            );
            obj.insert(
                "nextPaymentNumber".into(),
                next.map(|i| json!(i.number)).unwrap_or(Value::Null),
            );
            obj.insert(
                "finalDueDate".into(),
                schedule.last().map(|i| json!(i.due_date.to_string())).unwrap_or(Value::Null),
            );
            obj.insert(
                "loanSchedule".into(),
                Value::Array(
                    schedule
                        .iter()
                        .map(|i| {
                            json!({
                                "number": i.number,
                                "dueDate": i.due_date.to_string(),
                                "amount": i.amount,
                                "interest": i.interest,
                                "principal": i.principal,
                                "balanceAfter": i.balance_after,
                            })
                        })
                        .collect(),
                ),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn price_zero_rate_splits_principal_evenly_with_last_adjustment() {
        let a = amortize(1_200_000, 0, 12, "price");
        assert_eq!(a.rows.len(), 12);
        assert_eq!(a.total_interest, 0);
        assert_eq!(a.total_paid, 1_200_000);
        assert!(a.rows.iter().all(|r| r.payment == 100_000 && r.interest == 0));
        assert_eq!(a.rows.last().unwrap().balance_after, 0);
        // Valor não divisível: parcelas quase iguais somando o principal.
        let b = amortize(100_001, 0, 3, "price");
        assert_eq!(b.rows.iter().map(|r| r.payment).sum::<i64>(), 100_001);
        assert_eq!(b.rows.last().unwrap().balance_after, 0);
    }

    #[test]
    fn sac_zero_rate_matches_price_totals() {
        let a = amortize(1_200_000, 0, 12, "sac");
        assert_eq!(a.total_interest, 0);
        assert_eq!(a.total_paid, 1_200_000);
        assert!(a.rows.iter().all(|r| r.payment == 100_000));
        let b = amortize(100_001, 0, 3, "sac");
        assert_eq!(b.rows.iter().map(|r| r.principal).sum::<i64>(), 100_001);
        assert_eq!(b.rows.iter().map(|r| r.payment).sum::<i64>(), 100_001);
        assert_eq!(b.rows.last().unwrap().balance_after, 0);
    }

    #[test]
    fn price_vs_sac_with_interest_known_case() {
        // Mesmo caso do planejador imobiliário: principal 1_200_000, 12 meses, 12% a.a.
        let price = amortize(1_200_000, 1200, 12, "price");
        let sac = amortize(1_200_000, 1200, 12, "sac");
        let p_first = price.rows[0].payment;
        let p_last = price.rows.last().unwrap().payment;
        assert!((p_first - p_last).abs() <= 20, "PRICE {p_first} vs {p_last}");
        // Primeira parcela SAC = 100000 de amortização + juros mensais
        // equivalentes (1.12^(1/12)-1 ≈ 0,9489%) sobre 1_200_000 = 11387.
        assert_eq!(sac.rows[0].principal, 100_000);
        assert_eq!(sac.rows[0].interest, 11_387);
        assert_eq!(sac.rows[0].payment, 111_387);
        // SAC decresce e paga menos juros que PRICE; ambos amortizam o principal.
        assert!(sac.rows[0].payment > sac.rows.last().unwrap().payment + 1000);
        assert!(sac.total_interest < price.total_interest);
        for a in [&price, &sac] {
            assert_eq!(a.rows.iter().map(|r| r.principal).sum::<i64>(), 1_200_000);
            assert_eq!(a.rows.last().unwrap().balance_after, 0);
            assert!((a.total_paid - a.total_interest - 1_200_000).abs() <= 2);
            assert!(a.total_interest > 0);
        }
    }

    #[test]
    fn amortization_matches_real_estate_planner_financing() {
        // Consistência com o planejador imobiliário: mesmos parâmetros,
        // mesmas parcelas totais do financiamento.
        for system in ["price", "sac"] {
            let out = crate::domain::planning_advanced::real_estate(&json!({
                "type": "real_estate_plan",
                "parameters": {
                    "propertyPrice": 2_000_000, "downPayment": 800_000,
                    "financingMonths": 12, "financingAnnualRateBps": 1200,
                    "system": system, "horizonMonths": 12
                }
            }))
            .unwrap();
            let a = amortize(1_200_000, 1200, 12, system);
            let f = &out["financing"];
            assert_eq!(f["financedAmount"], 1_200_000);
            assert_eq!(f["monthlyPaymentFirst"].as_i64().unwrap(), a.rows[0].payment, "{system}");
            assert_eq!(
                f["monthlyPaymentLast"].as_i64().unwrap(),
                a.rows.last().unwrap().payment,
                "{system}"
            );
            assert_eq!(f["totalPaid"].as_i64().unwrap(), a.total_paid, "{system}");
            assert_eq!(f["totalInterest"].as_i64().unwrap(), a.total_interest, "{system}");
        }
    }

    #[test]
    fn zero_principal_is_all_zero() {
        let a = amortize(0, 1200, 12, "price");
        assert_eq!(a.rows.len(), 12);
        assert!(a.rows.iter().all(|r| r.payment == 0 && r.balance_after == 0));
        assert_eq!(a.total_interest, 0);
        assert_eq!(a.total_paid, 0);
    }

    #[test]
    fn schedule_dates_first_due_strictly_after_start_and_clamped() {
        let terms = LoanTerms {
            principal: 300_000,
            annual_bps: 0,
            months: 3,
            system: "price".into(),
            start: date("2026-01-15"),
            due_day: 10,
        };
        let s = loan_schedule(&terms);
        assert_eq!(s[0].due_date, date("2026-02-10"));
        assert_eq!(s[1].due_date, date("2026-03-10"));
        assert_eq!(s[2].due_date, date("2026-04-10"));

        let mut terms2 = terms.clone();
        terms2.start = date("2026-01-05");
        terms2.due_day = 31;
        let s2 = loan_schedule(&terms2);
        assert_eq!(s2[0].due_date, date("2026-01-31"));
        assert_eq!(s2[1].due_date, date("2026-02-28")); // 2026 não é bissexto
        assert_eq!(s2[2].due_date, date("2026-03-31"));

        // Desembolso no próprio dia de vencimento: a primeira é no mês seguinte.
        let mut terms3 = terms.clone();
        terms3.start = date("2026-01-10");
        assert_eq!(loan_schedule(&terms3)[0].due_date, date("2026-02-10"));
    }

    #[test]
    fn outstanding_by_date_before_start_between_payments_and_after_settlement() {
        let terms = LoanTerms {
            principal: 300_000,
            annual_bps: 0,
            months: 3,
            system: "price".into(),
            start: date("2026-01-05"),
            due_day: 10,
        };
        assert_eq!(outstanding_at(&terms, date("2026-01-04")), 0);
        assert_eq!(outstanding_at(&terms, date("2026-01-05")), 300_000);
        assert_eq!(outstanding_at(&terms, date("2026-01-09")), 300_000);
        assert_eq!(outstanding_at(&terms, date("2026-01-10")), 200_000);
        assert_eq!(outstanding_at(&terms, date("2026-02-09")), 200_000);
        assert_eq!(outstanding_at(&terms, date("2026-02-10")), 100_000);
        assert_eq!(outstanding_at(&terms, date("2026-03-10")), 0);
        assert_eq!(outstanding_at(&terms, date("2027-01-01")), 0);
    }

    #[test]
    fn loan_terms_tolerates_invalid_documents() {
        assert!(loan_terms(&json!({"type":"checking","loanPrincipal":100})).is_none());
        let ok = json!({
            "type":"loan","loanPrincipal":100000,"loanAnnualRateBps":1200,
            "loanTermMonths":12,"loanSystem":"sac","loanStartDate":"2026-01-10","loanDueDay":15
        });
        let terms = loan_terms(&ok).unwrap();
        assert_eq!(terms.system, "sac");
        assert_eq!(terms.due_day, 15);
        for bad in [
            json!({"type":"loan","loanPrincipal":0,"loanTermMonths":12,"loanStartDate":"2026-01-10","loanDueDay":15}),
            json!({"type":"loan","loanPrincipal":100,"loanTermMonths":0,"loanStartDate":"2026-01-10","loanDueDay":15}),
            json!({"type":"loan","loanPrincipal":100,"loanTermMonths":12,"loanSystem":"fixed","loanStartDate":"2026-01-10","loanDueDay":15}),
            json!({"type":"loan","loanPrincipal":100,"loanTermMonths":12,"loanStartDate":"10/01/2026","loanDueDay":15}),
            json!({"type":"loan","loanPrincipal":100,"loanTermMonths":12,"loanStartDate":"2026-01-10","loanDueDay":32}),
            json!({"type":"loan","loanPrincipal":100,"loanTermMonths":12,"loanAnnualRateBps":-1,"loanStartDate":"2026-01-10","loanDueDay":15}),
        ] {
            assert!(loan_terms(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn normalize_loan_account_validates_fields_and_link() {
        let state = json!({
            "assets": [
                {"id":"liab1","kind":"liability","currency":"BRL","amount":500000,"date":"2026-01-01"},
                {"id":"bem1","kind":"asset","currency":"BRL","amount":500000,"date":"2026-01-01"},
                {"id":"liab_usd","kind":"liability","currency":"USD","amount":500000,"date":"2026-01-01"}
            ],
            "accounts": [
                {"id":"other_loan","type":"loan","loanLiabilityId":"liab1"}
            ]
        });
        let base = |over: Value| {
            let mut item = json!({
                "id":"loan1","type":"loan","currency":"BRL","loanPrincipal":1200000,
                "loanAnnualRateBps":1200,"loanTermMonths":12,"loanSystem":"sac",
                "loanStartDate":"2026-01-10","loanDueDay":15
            });
            for (k, v) in over.as_object().unwrap() {
                item[k] = v.clone();
            }
            item
        };
        let mut ok = base(json!({}));
        normalize_loan_account(&state, &mut ok).unwrap();
        assert_eq!(ok["initialBalance"], 0);
        assert_eq!(ok["loanSystem"], "sac");

        for (over, needle) in [
            (json!({"loanPrincipal":0}), "loanPrincipal"),
            (json!({"loanPrincipal":-5}), "loanPrincipal"),
            (json!({"loanPrincipal":1.5}), "loanPrincipal"),
            (json!({"loanTermMonths":601}), "loanTermMonths"),
            (json!({"loanTermMonths":0}), "loanTermMonths"),
            (json!({"loanAnnualRateBps":100001}), "loanAnnualRateBps"),
            (json!({"loanAnnualRateBps":-1}), "loanAnnualRateBps"),
            (json!({"loanSystem":"fixed"}), "loanSystem"),
            (json!({"loanStartDate":"2026-02-30"}), "loanStartDate"),
            (json!({"loanDueDay":0}), "loanDueDay"),
            (json!({"loanDueDay":32}), "loanDueDay"),
            (json!({"initialBalance":100}), "saldo inicial"),
        ] {
            let mut item = base(over.clone());
            let err = normalize_loan_account(&state, &mut item).unwrap_err();
            assert!(err.contains(needle), "{err} não contém {needle} ({over})");
        }
        // Vínculo: inexistente, bem (não passivo), outra moeda e duplicado.
        for (link, needle) in [
            ("nao_existe", "não encontrado"),
            ("bem1", "não encontrado"),
            ("liab_usd", "mesma moeda"),
            ("liab1", "já vinculado"),
        ] {
            let mut item = base(json!({"loanLiabilityId": link}));
            let err = normalize_loan_account(&state, &mut item).unwrap_err();
            assert!(err.contains(needle), "{err}");
        }
        // Vínculo válido em passivo livre.
        let mut linked = base(json!({"loanLiabilityId":"liab_usd","currency":"USD"}));
        normalize_loan_account(&state, &mut linked).unwrap();
        assert_eq!(linked["loanLiabilityId"], "liab_usd");
        // Limpar o vínculo (null/vazio) remove o campo.
        let mut cleared = base(json!({"loanLiabilityId":""}));
        normalize_loan_account(&state, &mut cleared).unwrap();
        assert!(cleared.get("loanLiabilityId").is_none());

        // Apelidos são copiados para os campos canônicos e removidos.
        let mut aliased = json!({"id":"loan_alias","type":"loan","currency":"BRL",
            "principal":600000,"annualRateBps":600,"termMonths":24,"system":"sac",
            "startDate":"2026-02-01","dueDay":20});
        normalize_loan_account(&state, &mut aliased).unwrap();
        assert_eq!(aliased["loanPrincipal"], 600000);
        assert_eq!(aliased["loanAnnualRateBps"], 600);
        assert_eq!(aliased["loanTermMonths"], 24);
        assert_eq!(aliased["loanSystem"], "sac");
        assert_eq!(aliased["loanStartDate"], "2026-02-01");
        assert_eq!(aliased["loanDueDay"], 20);
        assert!(aliased.get("principal").is_none() && aliased.get("system").is_none());

        // Conta comum: campos de financiamento são removidos.
        let mut common = json!({"id":"c1","type":"checking","loanPrincipal":100,"loanLiabilityId":"liab1"});
        normalize_loan_account(&state, &mut common).unwrap();
        assert!(common.get("loanPrincipal").is_none());
        assert!(common.get("loanLiabilityId").is_none());
    }
}
