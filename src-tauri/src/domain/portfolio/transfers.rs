use super::*;

pub(super) fn apply(state: &mut Value, action: &Value) -> R<()> {
    let investment_id = s(action, "investmentId");
    let d = s(action, "date");
    date(d)?;
    if array(state, "investmentValuations")
        .iter()
        .any(|v| s(v, "investmentId") == investment_id && s(v, "date") > d)
    {
        return Err("A data deve ser posterior à última avaliação".into());
    }
    let index = array(state, "investments")
        .iter()
        .position(|v| id(v) == investment_id)
        .ok_or("Investimento não encontrado")?;
    let mut v = state["investments"][index].clone();
    // Fase 4.4: origem informada na operação (avaliação/aporte/resgate/
    // provento) passa a ser a origem da posição e da avaliação gerada.
    {
        let raw = s(action, "source");
        if !raw.trim().is_empty() {
            let cleaned = clean_label(raw);
            if cleaned.chars().count() > 120 {
                return Err("Origem da atualização deve ter no máximo 120 caracteres".into());
            }
            v["source"] = json!(cleaned);
        }
    }
    if !s(&v, "quantity").is_empty() {
        let (amount, price, pd) = marked(state, &v, &v, d)?;
        v["amount"] = json!(amount);
        v["price"] = json!(price);
        v["priceDate"] = json!(pd);
    }
    let current = v["amount"]
        .as_i64()
        .filter(|n| *n >= 0)
        .ok_or("Posição inválida")?;
    let amount = if s(action, "type") == "investment_valuation" && !s(&v, "quantity").is_empty() {
        0
    } else {
        action["amount"]
            .as_i64()
            .filter(|n| *n >= 0)
            .ok_or("Valor inválido")?
    };
    let flow = if s(action, "type") == "investment_valuation" {
        if !s(&v, "quantity").is_empty() {
            let price = decimal(s(action, "price"))?;
            if price == 0 {
                return Err("Preço inválido".into());
            }
            v["price"] = json!(fmt(price));
            v["priceDate"] = json!(d);
            v["amount"] = json!(value(decimal(s(&v, "quantity"))?, price)?);
        } else {
            v["amount"] = json!(amount);
        }
        Value::Null
    } else {
        if amount == 0 {
            return Err("Valor deve ser positivo".into());
        }
        let fee = action["fee"].as_i64().unwrap_or(0);
        if fee < 0 {
            return Err("Taxa inválida".into());
        }
        let direction = s(action, "kind");
        let dividend = direction == "dividend";
        if !matches!(direction, "contribution" | "redemption" | "dividend") {
            return Err("Operação inválida".into());
        }
        let account = array(state, "accounts")
            .iter()
            .find(|a| id(a) == s(action, "accountId"))
            .ok_or("Conta não encontrada")?;
        let rate = if s(action, "rate").is_empty() {
            None
        } else {
            let r = decimal(s(action, "rate"))?;
            if r == 0 {
                return Err("Câmbio inválido".into());
            }
            Some(r)
        };
        let gross = if direction == "contribution" {
            amount.checked_add(fee)
        } else {
            amount.checked_sub(fee)
        }
        .filter(|x| *x > 0)
        .ok_or("Taxa inválida")?;
        let cash = if currency(account) == currency(&v) {
            gross
        } else if currency(account) == "BRL" && currency(&v) != "BRL" {
            convert(gross, rate.ok_or("Informe câmbio efetivo")?)?
        } else {
            return Err("Moedas de conta e investimento incompatíveis".into());
        };
        let mut tx = json!({"id":uid(),"kind":if direction == "contribution" {"investment_contribution"} else {"investment_redemption"},"accountId":id(account),"investmentId":investment_id,"amount":cash,"date":d});
        if dividend {
            tx["dividend"] = json!(true);
        }
        check_transaction(state, &tx)?;
        if !dividend {
            if !s(&v, "quantity").is_empty() {
                let old = decimal(s(&v, "quantity"))?;
                let q = decimal(s(action, "quantity"))?;
                if q == 0 {
                    return Err("Quantidade inválida".into());
                }
                let new = if direction == "contribution" {
                    old.checked_add(q)
                } else {
                    old.checked_sub(q)
                }
                .filter(|x| *x >= 0)
                .ok_or("Resgate maior que a posição")?;
                if direction == "contribution" && !s(&v, "averageCost").is_empty() {
                    let cost = decimal(s(&v, "averageCost"))?;
                    let existing = mul(old, cost, SCALE)?;
                    let added = (gross as i128)
                        .checked_mul(SCALE / 100)
                        .ok_or("Valor excessivo")?;
                    v["averageCost"] = json!(fmt(mul(
                        existing.checked_add(added).ok_or("Valor excessivo")?,
                        SCALE,
                        new
                    )?));
                }
                v["quantity"] = json!(fmt(new));
                v["amount"] = json!(value(new, decimal(s(&v, "price"))?)?);
            } else {
                v["amount"] = json!(if direction == "contribution" {
                    current.checked_add(amount)
                } else {
                    current.checked_sub(amount)
                }
                .filter(|n| *n >= 0)
                .ok_or("Resgate maior que a posição")?);
            }
        }
        tx["portfolioV2"] = json!(true);
        push(state, "transactions", tx);
        let mut f = json!({"amount":if direction == "contribution" {gross} else {-gross}});
        if let Some(r) = rate.filter(|_| currency(&v) != "BRL") {
            f["rate"] = json!(fmt(r));
        }
        f
    };
    v["date"] = json!(d);
    v["updatedAt"] = json!(chrono::Utc::now().to_rfc3339());
    state["investments"][index] = v.clone();
    record(state, &v, flow);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contribution_redemption_and_dividend() {
        let d = today();
        let mut state = json!({"accounts":[{"id":"a","currency":"BRL"}],"investments":[{"id":"i","currency":"BRL","amount":10000,"quantity":"10","price":"10","averageCost":"8"}],"investmentValuations":[],"transactions":[]});
        apply(&mut state, &json!({"type":"investment_transfer","investmentId":"i","accountId":"a","kind":"contribution","amount":2000,"fee":100,"quantity":"2","date":d})).unwrap();
        assert_eq!(state["investments"][0]["quantity"], "12");
        assert_eq!(state["investmentValuations"][0]["flow"]["amount"], 2100);
        apply(&mut state, &json!({"type":"investment_transfer","investmentId":"i","accountId":"a","kind":"redemption","amount":1000,"quantity":"1","date":d})).unwrap();
        assert_eq!(state["investments"][0]["quantity"], "11");
        let before = state["investments"][0]["amount"].clone();
        apply(&mut state, &json!({"type":"investment_transfer","investmentId":"i","accountId":"a","kind":"dividend","amount":100,"date":d})).unwrap();
        assert_eq!(state["investments"][0]["amount"], before);
        assert_eq!(state["transactions"][2]["dividend"], true);
    }
}
