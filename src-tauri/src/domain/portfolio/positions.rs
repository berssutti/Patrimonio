use super::*;

pub(super) fn apply(state: &mut Value, action: &Value) -> R<()> {
    match s(action, "type") {
        "import_positions" => {
            let rows = action["rows"]
                .as_array()
                .filter(|r| !r.is_empty())
                .ok_or("Nenhuma posição informada")?;
            let batch = uid();
            let mut changes = Vec::new();
            let mut seen = HashSet::new();
            let mut currencies = HashMap::new();
            for row in rows {
                let mut v = row.clone();
                for field in [
                    "name",
                    "accountId",
                    "memberId",
                    "symbol",
                    "custodian",
                    "assetClass",
                    "currency",
                    "date",
                ] {
                    if s(&v, field).trim().is_empty() {
                        return Err(format!("Campo obrigatório: {field}"));
                    }
                }
                prepare(&mut v)?;
                // Fases 4.4/4.5: campos estruturados quando informados na
                // planilha (ausentes são derivados do registro anterior
                // na mesclagem abaixo e normalizados antes de gravar).
                normalize_investment_fields(&mut v)?;
                if currencies
                    .insert(s(&v, "symbol").to_uppercase(), currency(&v).to_string())
                    .is_some_and(|c| c != currency(&v))
                {
                    return Err("Código com moedas diferentes no lote".into());
                }
                refs(state, &v)?;
                let k = key(&v);
                if !seen.insert(k.clone()) {
                    return Err("Posição repetida no lote".into());
                }
                let old = array(state, "investments")
                    .iter()
                    .find(|x| key(x) == k)
                    .cloned();
                if let Some(ref prior) = old {
                    if currency(prior) != currency(&v) {
                        return Err("Moeda da posição não pode ser alterada".into());
                    }
                    if array(state, "investmentValuations")
                        .iter()
                        .any(|x| s(x, "investmentId") == id(prior) && s(x, "date") > s(&v, "date"))
                    {
                        return Err("Data anterior à última avaliação".into());
                    }
                    if !s(prior, "quantity").is_empty() && s(&v, "quantity").is_empty() {
                        return Err("Posição por quantidade exige quantidade e preço".into());
                    }
                    let mut merged = prior.clone();
                    merged.as_object_mut().unwrap().remove("priceDate");
                    for (field, value) in v.as_object().ok_or("Posição inválida")? {
                        merged[field] = value.clone();
                    }
                    v = merged;
                    normalize_investment_fields(&mut v)?;
                    v["id"] = prior["id"].clone();
                } else {
                    v["id"] = json!(uid());
                }
                if array(state, "investments")
                    .iter()
                    .any(|x| s(x, "symbol") == s(&v, "symbol") && currency(x) != currency(&v))
                {
                    return Err("Código já usado em outra moeda".into());
                }
                let identical = old.as_ref().is_some_and(|prior| {
                    [
                        "name",
                        "accountId",
                        "memberId",
                        "symbol",
                        "custodian",
                        "assetClass",
                        "currency",
                        "quantity",
                        "price",
                        "averageCost",
                        "amount",
                        "date",
                        "geography",
                        "taxRegime",
                        "taxRateBps",
                        "taxationNotes",
                    ]
                    .iter()
                    .all(|f| {
                        if ["quantity", "price", "averageCost"].contains(f)
                            && !s(prior, f).is_empty()
                            && !s(&v, f).is_empty()
                        {
                            decimal(s(prior, f)).ok() == decimal(s(&v, f)).ok()
                        } else {
                            prior[*f] == v[*f]
                        }
                    })
                });
                if !identical {
                    changes.push((old, v));
                }
            }
            if changes.is_empty() {
                return Ok(());
            }
            let mut entries = Vec::new();
            for (old, mut v) in changes {
                v["batch"] = json!(batch);
                v["source"] = json!("import");
                v["updatedAt"] = json!(chrono::Utc::now().to_rfc3339());
                let reset = old.as_ref().is_none_or(|x| {
                    let a = s(x, "quantity");
                    let b = s(&v, "quantity");
                    if a.is_empty() || b.is_empty() {
                        a != b
                    } else {
                        decimal(a).ok() != decimal(b).ok()
                    }
                });
                let items = state["investments"].as_array_mut().unwrap();
                if let Some(i) = items.iter().position(|x| id(x) == id(&v)) {
                    items[i] = v.clone();
                } else {
                    items.push(v.clone());
                }
                let previous_valuations: Vec<String> = array(state, "investmentValuations")
                    .iter()
                    .filter(|x| s(x, "investmentId") == id(&v))
                    .map(|x| id(x).to_owned())
                    .collect();
                record(
                    state,
                    &v,
                    if reset {
                        json!({"reset":true})
                    } else {
                        Value::Null
                    },
                );
                entries
                    .push(json!({"before":old,"after":v,"previousValuations":previous_valuations,"previousTransactions":array(state, "transactions").iter().filter(|x| s(x, "investmentId") == id(&v)).map(|x| id(x).to_owned()).collect::<Vec<_>>()}));
            }
            push(
                state,
                "positionBatches",
                json!({"id":batch,"date":today(),"count":entries.len(),"entries":entries}),
            );
            Ok(())
        }
        "undo_positions" => {
            let batch = array(state, "positionBatches")
                .iter()
                .find(|b| id(b) == s(action, "batchId"))
                .cloned()
                .ok_or("Lote não encontrado")?;
            let entries = batch["entries"].as_array().ok_or("Lote inválido")?;
            for entry in entries {
                let after = &entry["after"];
                let current = array(state, "investments")
                    .iter()
                    .find(|v| id(v) == id(after))
                    .ok_or("Posição alterada após importação; concilie antes de desfazer")?;
                if current != after
                    || array(state, "investmentValuations").iter().any(|v| {
                        s(v, "investmentId") == id(after)
                            && s(v, "batch") != id(&batch)
                            && !entry["previousValuations"]
                                .as_array()
                                .is_some_and(|ids| ids.iter().any(|x| x.as_str() == Some(id(v))))
                    })
                    || array(state, "transactions").iter().any(|v| {
                        s(v, "investmentId") == id(after)
                            && !entry["previousTransactions"]
                                .as_array()
                                .is_some_and(|ids| ids.iter().any(|x| x.as_str() == Some(id(v))))
                    })
                {
                    return Err(
                        "Posição alterada após importação; concilie antes de desfazer".into(),
                    );
                }
            }
            for entry in entries {
                let items = state["investments"].as_array_mut().unwrap();
                items.retain(|v| id(v) != id(&entry["after"]));
                if !entry["before"].is_null() {
                    items.push(entry["before"].clone());
                }
            }
            state["investmentValuations"]
                .as_array_mut()
                .unwrap()
                .retain(|v| s(v, "batch") != id(&batch));
            state["positionBatches"]
                .as_array_mut()
                .unwrap()
                .retain(|v| id(v) != id(&batch));
            Ok(())
        }
        _ => Err("Ação desconhecida".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_is_atomic_idempotent_and_reversible() {
        let mut state = json!({"investments":[],"investmentValuations":[],"positionBatches":[],"members":[{"id":"m"}],"accounts":[{"id":"a"}],"goals":[]});
        let row = json!({"name":"ETF","accountId":"a","memberId":"m","symbol":"ETF1","custodian":"C","assetClass":"ETF","currency":"BRL","amount":10000,"date":"2020-01-01"});
        let action = json!({"type":"import_positions","rows":[row.clone()]});
        apply(&mut state, &action).unwrap();
        assert_eq!(state["investments"].as_array().unwrap().len(), 1);
        apply(&mut state, &action).unwrap();
        assert_eq!(state["positionBatches"].as_array().unwrap().len(), 1);
        let batch = state["positionBatches"][0]["id"].clone();
        let before = state.clone();
        let bad = json!({"type":"import_positions","rows":[row.clone(),row]});
        assert!(apply(&mut state, &bad).is_err());
        assert_eq!(state, before);
        apply(
            &mut state,
            &json!({"type":"undo_positions","batchId":batch}),
        )
        .unwrap();
        assert!(state["investments"].as_array().unwrap().is_empty());
        assert!(state["investmentValuations"].as_array().unwrap().is_empty());
    }
    #[test]
    fn preserves_metadata_rejects_old_dates_and_dependent_undo() {
        let mut state = json!({"investments":[{"id":"i","name":"ETF","accountId":"a","memberId":"m","symbol":"ETF1","custodian":"C","assetClass":"ETF","currency":"BRL","amount":100,"date":"2020-01-01","issuer":"Emissor"}],"investmentValuations":[{"id":"v","investmentId":"i","date":"2020-01-02"}],"positionBatches":[],"members":[{"id":"m"}],"accounts":[{"id":"a"}],"goals":[]});
        let mut row = json!({"name":"ETF","accountId":"a","memberId":"m","symbol":"ETF1","custodian":"C","assetClass":"ETF","currency":"BRL","amount":200,"date":"2020-01-01"});
        assert!(apply(
            &mut state,
            &json!({"type":"import_positions","rows":[row.clone()]})
        )
        .is_err());
        row["date"] = json!("2020-01-02");
        apply(&mut state, &json!({"type":"import_positions","rows":[row]})).unwrap();
        assert_eq!(state["investments"][0]["issuer"], "Emissor");
        let batch = state["positionBatches"][0]["id"].clone();
        state["investmentValuations"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"later","investmentId":"i","date":"2020-01-02"}));
        let before = state.clone();
        assert!(apply(
            &mut state,
            &json!({"type":"undo_positions","batchId":batch})
        )
        .is_err());
        assert_eq!(state, before);
    }
    #[test]
    fn equivalent_decimals_and_inconsistent_amount() {
        let mut state = json!({"investments":[],"investmentValuations":[],"positionBatches":[],"transactions":[],"members":[{"id":"m"}],"accounts":[{"id":"a"}],"goals":[]});
        let mut row = json!({"name":"ETF","accountId":"a","memberId":"m","symbol":"ETF1","custodian":"C","assetClass":"ETF","currency":"BRL","quantity":"1.0","price":"2.0","amount":200,"date":"2020-01-01"});
        apply(
            &mut state,
            &json!({"type":"import_positions","rows":[row.clone()]}),
        )
        .unwrap();
        row["quantity"] = json!("1.00");
        row["price"] = json!("2.00");
        apply(
            &mut state,
            &json!({"type":"import_positions","rows":[row.clone()]}),
        )
        .unwrap();
        assert_eq!(state["positionBatches"].as_array().unwrap().len(), 1);
        row["price"] = json!("3");
        let before = state.clone();
        assert!(apply(
            &mut state,
            &json!({"type":"import_positions","rows":[row.clone()]})
        )
        .is_err());
        assert_eq!(state, before);
        row["amount"] = json!(300);
        apply(&mut state, &json!({"type":"import_positions","rows":[row]})).unwrap();
        assert!(state["investmentValuations"][1]["flow"].is_null());
        let batch = state["positionBatches"][1]["id"].clone();
        let investment = state["investments"][0]["id"].clone();
        state["transactions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"tx","investmentId":investment}));
        assert!(apply(
            &mut state,
            &json!({"type":"undo_positions","batchId":batch})
        )
        .is_err());
    }
}
