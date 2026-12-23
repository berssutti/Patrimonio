//! Fase 5.2 (PLANO-LACUNAS): vínculos empregatícios (`employmentProfiles`).
//!
//! Um registro por integrante/emprego declarado: empregador, cargo, salário
//! mensal em centavos, horas semanais (em décimos, `weeklyHoursX10`),
//! benefícios mensais em centavos, contrapartida de previdência do empregador
//! (em bps do salário ou valor mensal absoluto), expectativa de reajuste/
//! promoção anual em bps e promoção pontual opcional (`promotionRaiseBps` a
//! partir de `promotionYear`). `visibility`, `memberId` e `createdBy` são
//! carimbados por `family::prepare_put` (recurso com visibilidade, como
//! contas/objetivos); `createdAt`/`updatedAt` carimbam aqui/`prepare_put`.
//!
//! Decisões:
//! - Módulo `family` (`family::module_for_collection`): o vínculo é dado de
//!   RH/família do integrante. Os simuladores da Fase 5 leem apenas o
//!   snapshot redigido, então um perfil com o módulo `simulations` mas sem
//!   `family` não vê estes registros e cai para a renda derivada dos
//!   lançamentos — nunca vaza salário de outro integrante.
//! - Edição parcial preserva os campos já gravados (como nos demais
//!   recursos): campo ausente na gravação mantém o valor anterior; campo
//!   presente (inclusive inválido) é sempre validado.
//! - Sem perfil para o integrante, os simuladores usam a renda derivada dos
//!   lançamentos (ver `domain::simulators`).

use super::{array, id};
use serde_json::{json, Value};

pub(super) const MAX_MONEY: i64 = 9_007_199_254_740_991;
pub(super) const MAX_EMPLOYER_CHARS: usize = 120;
pub(super) const MAX_ROLE_CHARS: usize = 80;
/// Horas semanais em décimos: 0,1 h a 168 h por semana.
pub(super) const MAX_WEEKLY_HOURS_X10: i64 = 1680;

fn clean_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn existing_of<'a>(state: &'a Value, item: &Value) -> Option<&'a Value> {
    let item_id = id(item);
    if item_id.is_empty() {
        return None;
    }
    array(state, "employmentProfiles")
        .iter()
        .find(|v| id(v) == item_id)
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

/// Inteiro obrigatório com preservação: presente (não nulo) valida; ausente
/// mantém o gravado; sem nenhum dos dois, `fallback` quando informado.
fn int_field(
    item: &Value,
    existing: Option<&Value>,
    field: &str,
    min: i64,
    max: i64,
    fallback: Option<i64>,
) -> Result<Option<i64>, String> {
    let err = || format!("{field} inválido no vínculo empregatício");
    match item.get(field) {
        // `null` explícito limpa o campo para o padrão (`fallback`); em
        // campo obrigatório sem padrão o chamador transforma `None` em erro.
        Some(Value::Null) => Ok(fallback),
        Some(v) => int_in(v, min, max).map(Some).ok_or_else(err),
        None => match existing.and_then(|e| int_in(&e[field], min, max)) {
            Some(v) => Ok(Some(v)),
            None => Ok(fallback),
        },
    }
}

fn text_field(
    item: &Value,
    existing: Option<&Value>,
    field: &str,
    max_chars: usize,
    required: bool,
) -> Result<Option<String>, String> {
    let err = || format!("{field} inválido no vínculo empregatício");
    let raw: Option<String> = match item.get(field) {
        None => existing
            .and_then(|e| e[field].as_str())
            .map(str::to_owned),
        Some(Value::Null) => None,
        Some(v) => Some(
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(err)?,
        ),
    };
    let cleaned = raw.map(|t| clean_text(&t));
    match cleaned {
        Some(text) if !text.is_empty() && text.chars().count() <= max_chars => Ok(Some(text)),
        Some(text) if text.is_empty() && !required => Ok(None),
        None if !required => Ok(None),
        _ => Err(err()),
    }
}

/// Valida/normaliza um registro de `employmentProfiles` no `put`.
/// Roda depois de `family::prepare_put` (que resolve `visibility`,
/// `memberId` herdado do perfil/`createdBy` e carimba `updatedAt`).
pub(super) fn normalize_employment_profile(state: &Value, item: &mut Value) -> Result<(), String> {
    if !item.is_object() {
        return Err("Vínculo empregatício inválido".into());
    }
    let existing = existing_of(state, item).cloned();

    // memberId: integrante existente (herdado do perfil na criação quando
    // omitido; preservado na edição quando omitido).
    let member_id = match item.get("memberId") {
        Some(Value::String(text)) if !text.trim().is_empty() => text.trim().to_owned(),
        Some(Value::Null) | None => existing
            .as_ref()
            .and_then(|e| e["memberId"].as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .ok_or("Integrante do vínculo empregatício inválido (memberId)")?,
        _ => return Err("Integrante do vínculo empregatício inválido (memberId)".into()),
    };
    if !array(state, "members").iter().any(|m| id(m) == member_id) {
        return Err("Integrante não encontrado (memberId)".into());
    }
    item["memberId"] = json!(member_id);

    // empregador (obrigatório) e cargo (opcional)
    let employer = text_field(item, existing.as_ref(), "employer", MAX_EMPLOYER_CHARS, true)?;
    item["employer"] = json!(employer.unwrap_or_default());
    match text_field(item, existing.as_ref(), "role", MAX_ROLE_CHARS, false)? {
        Some(role) => item["role"] = json!(role),
        None => {
            if let Some(obj) = item.as_object_mut() {
                obj.remove("role");
            }
        }
    }

    // salário mensal em centavos (obrigatório, pode ser zero)
    let salary = int_field(item, existing.as_ref(), "monthlySalary", 0, MAX_MONEY, None)?
        .ok_or("monthlySalary inválido no vínculo empregatício")?;
    item["monthlySalary"] = json!(salary);

    // horas semanais em décimos. Aceita `weeklyHoursX10` (inteiro) ou
    // `weeklyHours` (inteiro ou decimal com uma casa, ex.: 40 ou 40.5);
    // o campo gravado é sempre `weeklyHoursX10`.
    let hours_x10: i64 = {
        let from_x10: Option<Result<i64, String>> = match item.get("weeklyHoursX10") {
            Some(v) if !v.is_null() => Some(
                int_in(v, 1, MAX_WEEKLY_HOURS_X10)
                    .ok_or_else(|| "weeklyHoursX10 inválido no vínculo empregatício".to_string()),
            ),
            _ => None,
        };
        let from_plain = item.get("weeklyHours").filter(|v| !v.is_null()).map(|v| {
            let tenths = match v {
                Value::Number(n) => n
                    .as_f64()
                    .filter(|f| f.fract().abs() < 1e-9 || ((f * 10.0).fract()).abs() < 1e-9)
                    .map(|f| (f * 10.0).round() as i64)
                    .filter(|n| (1..=MAX_WEEKLY_HOURS_X10).contains(n)),
                _ => None,
            };
            tenths.ok_or("weeklyHours inválido no vínculo empregatício".to_string())
        });
        let resolved = match (from_x10, from_plain) {
            (Some(Ok(v)), _) => Some(v),
            (Some(Err(e)), _) => return Err(e),
            (None, Some(Ok(v))) => Some(v),
            (None, Some(Err(e))) => return Err(e),
            (None, None) => existing
                .as_ref()
                .and_then(|e| int_in(&e["weeklyHoursX10"], 1, MAX_WEEKLY_HOURS_X10)),
        };
        resolved.ok_or("weeklyHoursX10 inválido no vínculo empregatício")?
    };
    item["weeklyHoursX10"] = json!(hours_x10);
    if let Some(obj) = item.as_object_mut() {
        obj.remove("weeklyHours");
    }

    // benefícios mensais em centavos (padrão 0)
    let benefits = int_field(item, existing.as_ref(), "benefitsMonthly", 0, MAX_MONEY, Some(0))?
        .unwrap_or(0);
    item["benefitsMonthly"] = json!(benefits);

    // contrapartida de previdência: bps do salário (padrão 0) e/ou valor
    // mensal absoluto em centavos (opcional; quando informado, prevalece
    // nos simuladores sobre o cálculo em bps).
    let match_bps = int_field(item, existing.as_ref(), "pensionMatchBps", 0, 10_000, Some(0))?
        .unwrap_or(0);
    item["pensionMatchBps"] = json!(match_bps);
    match item.get("pensionMatchMonthly").cloned() {
        Some(Value::Null) => {
            if let Some(obj) = item.as_object_mut() {
                obj.remove("pensionMatchMonthly");
            }
        }
        Some(v) => {
            let value = int_in(&v, 0, MAX_MONEY)
                .ok_or("pensionMatchMonthly inválido no vínculo empregatício")?;
            item["pensionMatchMonthly"] = json!(value);
        }
        None => {
            if let Some(prev) = existing
                .as_ref()
                .and_then(|e| int_in(&e["pensionMatchMonthly"], 0, MAX_MONEY))
            {
                item["pensionMatchMonthly"] = json!(prev);
            }
        }
    }

    // expectativa de reajuste/promocao anual em bps (padrão 0); o alias
    // `promotionExpectationBps` é aceito e removido.
    if item.get("expectedAnnualRaiseBps").is_none()
        && item.get("promotionExpectationBps").is_some()
    {
        let alias = item["promotionExpectationBps"].clone();
        item["expectedAnnualRaiseBps"] = alias;
    }
    let raise = int_field(
        item,
        existing.as_ref(),
        "expectedAnnualRaiseBps",
        -9_999,
        100_000,
        Some(0),
    )?
    .unwrap_or(0);
    item["expectedAnnualRaiseBps"] = json!(raise);

    // promoção pontual opcional: percentual extra a partir do ano informado.
    let promo_bps = match item.get("promotionRaiseBps").cloned() {
        Some(Value::Null) => None,
        Some(v) => Some(
            int_in(&v, -9_999, 100_000)
                .ok_or("promotionRaiseBps inválido no vínculo empregatício")?,
        ),
        None => existing
            .as_ref()
            .and_then(|e| int_in(&e["promotionRaiseBps"], -9_999, 100_000)),
    };
    let promo_year = match item.get("promotionYear").cloned() {
        Some(Value::Null) => None,
        Some(v) => Some(
            int_in(&v, 1, 40).ok_or("promotionYear inválido no vínculo empregatício")?,
        ),
        None => existing
            .as_ref()
            .and_then(|e| int_in(&e["promotionYear"], 1, 40)),
    };
    match (promo_bps, promo_year) {
        (Some(bps), Some(year)) => {
            item["promotionRaiseBps"] = json!(bps);
            item["promotionYear"] = json!(year);
        }
        (None, None) => {
            if let Some(obj) = item.as_object_mut() {
                obj.remove("promotionRaiseBps");
                obj.remove("promotionYear");
            }
        }
        _ => {
            return Err(
                "Promoção pontual inválida: informe promotionRaiseBps e promotionYear"
                    .into(),
            )
        }
    }

    if let Some(obj) = item.as_object_mut() {
        obj.remove("promotionExpectationBps");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> Value {
        json!({
            "members": [{"id": "m1", "name": "Ana"}, {"id": "m2", "name": "Beto"}],
            "employmentProfiles": [{
                "id": "ep1", "memberId": "m1", "employer": "Empresa Antiga",
                "role": "Analista", "monthlySalary": 500000, "weeklyHoursX10": 400,
                "benefitsMonthly": 50000, "pensionMatchBps": 500,
                "expectedAnnualRaiseBps": 300, "visibility": "joint",
                "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z"
            }]
        })
    }

    fn base() -> Value {
        json!({
            "id": "ep-new", "memberId": "m2", "employer": "  Tech   Exemplo ",
            "role": " Engenheiro  de Software ", "monthlySalary": 1200000,
            "weeklyHours": 40, "benefitsMonthly": 150000, "pensionMatchBps": 1000,
            "expectedAnnualRaiseBps": 500
        })
    }

    #[test]
    fn normalize_creates_canonical_record() {
        let st = state();
        let mut item = base();
        normalize_employment_profile(&st, &mut item).unwrap();
        assert_eq!(item["employer"], "Tech Exemplo");
        assert_eq!(item["role"], "Engenheiro de Software");
        assert_eq!(item["monthlySalary"], 1200000);
        assert_eq!(item["weeklyHoursX10"], 400);
        assert!(item.get("weeklyHours").is_none());
        assert_eq!(item["pensionMatchBps"], 1000);
        assert!(item.get("visibility").is_some() || item.get("promotionYear").is_none());
    }

    #[test]
    fn normalize_accepts_decimal_hours_and_alias_raise() {
        let st = state();
        let mut item = base();
        item["weeklyHours"] = json!(40.5);
        item.as_object_mut().unwrap().remove("expectedAnnualRaiseBps");
        item["promotionExpectationBps"] = json!(700);
        normalize_employment_profile(&st, &mut item).unwrap();
        assert_eq!(item["weeklyHoursX10"], 405);
        assert_eq!(item["expectedAnnualRaiseBps"], 700);
        assert!(item.get("promotionExpectationBps").is_none());
    }

    #[test]
    fn normalize_preserves_existing_on_partial_edit() {
        let st = state();
        let mut item = json!({"id": "ep1", "memberId": "m1", "employer": "Nova Empresa"});
        normalize_employment_profile(&st, &mut item).unwrap();
        assert_eq!(item["monthlySalary"], 500000);
        assert_eq!(item["weeklyHoursX10"], 400);
        assert_eq!(item["benefitsMonthly"], 50000);
        assert_eq!(item["role"], "Analista");
    }

    #[test]
    fn normalize_defaults_optional_money_and_raise() {
        let st = state();
        let mut item = json!({
            "id": "ep-min", "memberId": "m1", "employer": "Autônomo",
            "monthlySalary": 0, "weeklyHoursX10": 200
        });
        normalize_employment_profile(&st, &mut item).unwrap();
        assert_eq!(item["benefitsMonthly"], 0);
        assert_eq!(item["pensionMatchBps"], 0);
        assert_eq!(item["expectedAnnualRaiseBps"], 0);
        assert!(item.get("role").is_none());
        assert!(item.get("pensionMatchMonthly").is_none());
    }

    #[test]
    fn normalize_rejects_invalid_fields() {
        let st = state();
        let cases: Vec<(Value, &str)> = vec![
            (json!({"memberId": ""}), "memberId"),
            (json!({"memberId": "m99"}), "não encontrado"),
            (json!({"memberId": 7}), "memberId"),
            (json!({"employer": "   "}), "employer"),
            (json!({"employer": "x".repeat(121)}), "employer"),
            (json!({"monthlySalary": -1}), "monthlySalary"),
            (json!({"monthlySalary": 1.5}), "monthlySalary"),
            (json!({"weeklyHoursX10": 0}), "weeklyHoursX10"),
            (json!({"weeklyHoursX10": 1681}), "weeklyHoursX10"),
            (json!({"weeklyHours": 40.55}), "weeklyHours"),
            (json!({"weeklyHours": 0}), "weeklyHours"),
            (json!({"benefitsMonthly": -5}), "benefitsMonthly"),
            (json!({"pensionMatchBps": 10001}), "pensionMatchBps"),
            (json!({"pensionMatchMonthly": -1}), "pensionMatchMonthly"),
            (json!({"expectedAnnualRaiseBps": 100001}), "expectedAnnualRaiseBps"),
            (json!({"promotionRaiseBps": 2000}), "promotionYear"),
            (json!({"promotionYear": 3}), "promotionRaiseBps e promotionYear"),
            (json!({"promotionRaiseBps": 2000, "promotionYear": 0}), "promotionYear"),
            (json!({"promotionRaiseBps": 2000, "promotionYear": 41}), "promotionYear"),
        ];
        for (over, needle) in cases {
            let mut item = base();
            for (k, v) in over.as_object().unwrap() {
                item[k] = v.clone();
            }
            // Casos de ausência simulam remoção do campo.
            let err = normalize_employment_profile(&st, &mut item).unwrap_err();
            assert!(err.contains(needle), "{err} deveria conter {needle} ({over})");
        }
        // memberId/salário/horas ausentes na criação também são recusados.
        for field in ["memberId", "monthlySalary", "employer"] {
            let mut item = base();
            item.as_object_mut().unwrap().remove(field);
            assert!(normalize_employment_profile(&st, &mut item).is_err(), "{field}");
        }
        let mut item = base();
        item.as_object_mut().unwrap().remove("weeklyHours");
        assert!(normalize_employment_profile(&st, &mut item).is_err());
    }

    #[test]
    fn normalize_promotion_pair_and_absolute_match() {
        let st = state();
        let mut item = base();
        item["promotionRaiseBps"] = json!(2000);
        item["promotionYear"] = json!(3);
        item["pensionMatchMonthly"] = json!(80000);
        normalize_employment_profile(&st, &mut item).unwrap();
        assert_eq!(item["promotionRaiseBps"], 2000);
        assert_eq!(item["promotionYear"], 3);
        assert_eq!(item["pensionMatchMonthly"], 80000);
        // null explícito limpa o absoluto mesmo havendo bps.
        let mut cleared = base();
        cleared["pensionMatchMonthly"] = Value::Null;
        normalize_employment_profile(&st, &mut cleared).unwrap();
        assert!(cleared.get("pensionMatchMonthly").is_none());
    }
}
