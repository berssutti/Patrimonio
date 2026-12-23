use chrono::NaiveDate;
use serde_json::{json, Value};

/// Flows are positive for contributions and negative for withdrawals. The optional
/// valuation is the portfolio value immediately before the flow.
pub fn performance(
    start: &str,
    end: &str,
    opening: i64,
    closing: i64,
    flows: &[(String, i64, Option<i64>)],
) -> Value {
    let parse = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d");
    let (start, end) = match (parse(start), parse(end)) {
        (Ok(a), Ok(b)) if b > a && opening >= 0 && closing >= 0 => (a, b),
        _ => {
            return json!({"gain":null,"twr":null,"xirr":null,"reason":"Datas ou saldos inválidos"})
        }
    };
    let mut ordered = Vec::new();
    let mut net: i128 = 0;
    for (date, amount, valuation) in flows {
        let date = match parse(date) {
            Ok(d) if d >= start && d <= end => d,
            _ => {
                return json!({"gain":null,"twr":null,"xirr":null,"reason":"Data de fluxo inválida"})
            }
        };
        net += *amount as i128;
        ordered.push((date, *amount, *valuation));
    }
    ordered.sort_by_key(|f| f.0);
    let gain = i64::try_from(closing as i128 - opening as i128 - net).ok();
    let mut base = opening as f64;
    let mut factor = 1.0;
    let mut twr_valid = true;
    let mut invested = opening > 0;
    for (_, amount, valuation) in &ordered {
        match valuation {
            Some(0) if base == 0.0 && *amount > 0 => {
                invested = true;
                base = *amount as f64;
            }
            Some(v) if *v >= 0 && base > 0.0 && (*v as i128 + *amount as i128) >= 0 => {
                factor *= *v as f64 / base;
                base = *v as f64 + *amount as f64;
            }
            _ => twr_valid = false,
        }
    }
    let twr = if invested && twr_valid && base == 0.0 && closing == 0 {
        Some(factor - 1.0)
    } else if twr_valid && base > 0.0 {
        Some(factor * closing as f64 / base - 1.0)
    } else {
        None
    };
    // XIRR has date granularity. Opposing amounts on the same date form
    // one net payment, including initial and terminal balances.
    let mut days = std::collections::BTreeMap::<NaiveDate, i128>::new();
    days.insert(start, -(opening as i128));
    for (day, amount, _) in &ordered {
        *days.entry(*day).or_default() -= *amount as i128;
    }
    *days.entry(end).or_default() += closing as i128;
    let cash: Vec<_> = days
        .into_iter()
        .filter(|(_, v)| *v != 0)
        .map(|(d, v)| (d, v as f64))
        .collect();
    // Multiple sign changes can admit several roots; do not present an arbitrary one.
    let mut signs = Vec::new();
    for (_, v) in &cash {
        if *v != 0.0 {
            let s = *v > 0.0;
            if signs.last() != Some(&s) {
                signs.push(s);
            }
        }
    }
    let xirr = if signs.len() == 2 {
        let npv = |rate: f64| {
            cash.iter()
                .map(|(d, v)| v / (1.0 + rate).powf((*d - start).num_days() as f64 / 365.0))
                .sum::<f64>()
        };
        let (mut lo, mut hi) = (-0.999999, 1.0);
        while npv(lo).signum() == npv(hi).signum() && hi < 1.0e12 {
            hi = hi * 2.0 + 1.0;
        }
        if npv(lo).signum() == npv(hi).signum() {
            None
        } else {
            for _ in 0..200 {
                let mid = (lo + hi) / 2.0;
                if npv(mid).signum() == npv(lo).signum() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            Some((lo + hi) / 2.0)
        }
    } else {
        None
    };
    let reason = if gain.is_none() {
        Some("Ganho excede o limite permitido")
    } else if twr.is_none() || xirr.is_none() {
        Some("Dados insuficientes ou retorno ambíguo")
    } else {
        None
    };
    json!({"gain":gain,"twr":twr,"xirr":xirr,"reason":reason})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distributed_income_and_full_redemption() {
        let dividend = performance(
            "2023-01-01",
            "2024-01-01",
            10000,
            10000,
            &[("2023-06-01".into(), -1000, Some(11000))],
        );
        assert!((dividend["twr"].as_f64().unwrap() - 0.1).abs() < 1e-10);
        let redemption = performance(
            "2023-01-01",
            "2024-01-01",
            10000,
            0,
            &[("2023-06-01".into(), -11000, Some(11000))],
        );
        assert!((redemption["twr"].as_f64().unwrap() - 0.1).abs() < 1e-10);
    }
    #[test]
    fn annual_return() {
        let p = performance("2023-01-01", "2024-01-01", 100000, 110000, &[]);
        assert_eq!(p["gain"], 10000);
        assert!((p["twr"].as_f64().unwrap() - 0.1).abs() < 1e-10);
        assert!((p["xirr"].as_f64().unwrap() - 0.1).abs() < 1e-10);
    }
    #[test]
    fn contribution_without_gain() {
        let p = performance(
            "2023-01-01",
            "2024-01-01",
            100000,
            130000,
            &[("2023-06-01".into(), 30000, Some(100000))],
        );
        assert_eq!(p["gain"], 0);
        assert_eq!(p["twr"], 0.0);
        assert!(p["xirr"].as_f64().unwrap().abs() < 1e-10);
    }
    #[test]
    fn missing_boundary_and_ambiguous_cashflows() {
        let p = performance(
            "2023-01-01",
            "2024-01-01",
            100,
            100,
            &[
                ("2023-06-01".into(), 10, None),
                ("2023-07-01".into(), -10, Some(110)),
                ("2023-08-01".into(), 10, Some(100)),
            ],
        );
        assert!(p["twr"].is_null());
        assert!(p["xirr"].is_null());
    }
}
