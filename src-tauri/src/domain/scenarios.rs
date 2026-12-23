//! Fase 5.3 (PLANO-LACUNAS): cenários persistidos (`scenarios`).
//!
//! Um cenário salvo guarda nome, tipo do simulador, os parâmetros enviados
//! ao motor, um resultado resumido estruturado (`summary`; o alias `result`
//! é aceito na gravação e removido), o integrante titular, a visibilidade e
//! os carimbos de criação/atualização. `visibility`, `memberId` herdado do
//! perfil, `createdBy` e `updatedAt`/`updatedBy` são carimbados por
//! `family::prepare_put` (recurso com visibilidade, como contas/objetivos/
//! vínculos empregatícios); `createdAt` carimba em `family::prepare_scenario`.
//!
//! Decisões:
//! - Módulo `simulations` (`family::module_for_collection`): sem o módulo, a
//!   coleção some do snapshot e a escrita é recusada. Escrita/exclusão exigem
//!   `can_manage` do registro existente (dono ou regra conjunta); `shared` é
//!   somente leitura para terceiros e `private`/`aggregate` de outro
//!   integrante não aparecem (nem nos agregados, que só têm totais).
//! - Salvar/carregar/excluir usa o fluxo normal de `put`/`delete`: a
//!   gravação entra na mesma transação SQL do documento, com auditoria, e a
//!   exclusão gera tombstone de sincronização. Os motores continuam puros e
//!   somente leitura — salvar um cenário não altera contas, metas nem
//!   lançamentos (testado).
//! - `parameters`/`summary` são validados genericamente (objeto, tamanho,
//!   profundidade, número de chaves/valores): os limites finos de cada
//!   simulador são aplicados pelo próprio motor ao executar/restaurar.

use super::{array, id};
use serde_json::Value;

pub(super) const MAX_NAME_CHARS: usize = 120;
pub(super) const MAX_SCENARIOS: usize = 1000;
const MAX_PARAMS_BYTES: usize = 65_536;
const MAX_SUMMARY_BYTES: usize = 32_768;
const MAX_DEPTH: usize = 6;
const MAX_NODES: usize = 600;
const MAX_KEYS_PER_OBJECT: usize = 64;
const MAX_KEY_CHARS: usize = 80;
const MAX_STRING_CHARS: usize = 500;
const MAX_ARRAY_ITEMS: usize = 100;

fn clean_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn existing_of<'a>(state: &'a Value, item: &Value) -> Option<&'a Value> {
    let item_id = id(item);
    if item_id.is_empty() {
        return None;
    }
    array(state, "scenarios").iter().find(|v| id(v) == item_id)
}

fn canonical_type(raw: &str) -> Option<&'static str> {
    let key = raw.trim().to_ascii_lowercase().replace('-', "_");
    match key.as_str() {
        "debt" | "simulate_debt" | "amortization" => Some("debt"),
        "cash_flow" | "simulate_cash_flow" | "cashflow" => Some("cash_flow"),
        "career" | "simulate_career" => Some("career"),
        "monte_carlo" | "simulate_monte_carlo" | "montecarlo" => Some("monte_carlo"),
        "retirement_mc" | "simulate_retirement_mc" | "retirement_monte_carlo" => {
            Some("retirement_mc")
        }
        "simulate" | "simulation" | "classic" => Some("simulate"),
        "retirement" | "retirement_plan" => Some("retirement"),
        "real_estate" | "real_estate_plan" => Some("real_estate"),
        _ => None,
    }
}

/// Limites estruturais recursivos de `parameters`/`summary`: profundidade,
/// total de nós, chaves por objeto, tamanho de chaves/textos e de arrays;
/// números precisam ser finitos. `field` nomeia o campo no erro.
fn validate_json_limits(
    value: &Value,
    field: &str,
    depth: usize,
    nodes: &mut usize,
) -> Result<(), String> {
    let err = || format!("{field} inválido no cenário salvo");
    *nodes += 1;
    if depth > MAX_DEPTH || *nodes > MAX_NODES {
        return Err(err());
    }
    match value {
        Value::Null | Value::Bool(_) => Ok(()),
        Value::Number(n) => {
            if n.as_f64().map(|f| f.is_finite()).unwrap_or(false) {
                Ok(())
            } else {
                Err(err())
            }
        }
        Value::String(text) => {
            if text.chars().count() <= MAX_STRING_CHARS {
                Ok(())
            } else {
                Err(err())
            }
        }
        Value::Array(list) => {
            if list.len() > MAX_ARRAY_ITEMS {
                return Err(err());
            }
            for entry in list {
                validate_json_limits(entry, field, depth + 1, nodes)?;
            }
            Ok(())
        }
        Value::Object(map) => {
            if map.len() > MAX_KEYS_PER_OBJECT {
                return Err(err());
            }
            for (key, entry) in map {
                if key.is_empty() || key.chars().count() > MAX_KEY_CHARS {
                    return Err(err());
                }
                validate_json_limits(entry, field, depth + 1, nodes)?;
            }
            Ok(())
        }
    }
}

fn validate_object_field(
    value: &Value,
    field: &str,
    max_bytes: usize,
) -> Result<(), String> {
    if !value.is_object() {
        return Err(format!("{field} inválido no cenário salvo"));
    }
    if serde_json::to_string(value).map(|s| s.len()).unwrap_or(usize::MAX) > max_bytes {
        return Err(format!("{field} inválido no cenário salvo (tamanho máximo excedido)"));
    }
    let mut nodes = 0usize;
    validate_json_limits(value, field, 0, &mut nodes)
}

/// Valida/normaliza um registro de `scenarios` no `put`.
/// Roda depois de `family::prepare_put` (que resolve `visibility`,
/// `memberId` herdado do perfil/`createdBy` e carimba `updatedAt`).
pub(super) fn normalize_scenario(state: &Value, item: &mut Value) -> Result<(), String> {
    if !item.is_object() {
        return Err("Cenário salvo inválido".into());
    }
    let existing = existing_of(state, item).cloned();
    if existing.is_none()
        && array(state, "scenarios").len() >= MAX_SCENARIOS
    {
        return Err("Limite de cenários salvos excedido".into());
    }

    // nome limpo de 1 a 120 caracteres (edição parcial preserva o gravado)
    let name_raw: Option<String> = match item.get("name") {
        None => existing
            .as_ref()
            .and_then(|e| e["name"].as_str())
            .map(str::to_owned),
        Some(Value::Null) => None,
        Some(v) => Some(
            v.as_str()
                .map(str::to_owned)
                .ok_or("name inválido no cenário salvo")?,
        ),
    };
    let name = name_raw
        .map(|t| clean_text(&t))
        .filter(|t| !t.is_empty() && t.chars().count() <= MAX_NAME_CHARS)
        .ok_or("name inválido no cenário salvo")?;
    item["name"] = Value::String(name);

    // tipo do simulador: canônico suportado (aliases normalizados);
    // edição parcial preserva o gravado.
    let type_raw: Option<String> = match item.get("type") {
        None => existing
            .as_ref()
            .and_then(|e| e["type"].as_str())
            .map(str::to_owned),
        Some(v) => Some(
            v.as_str()
                .map(str::to_owned)
                .ok_or("type inválido no cenário salvo")?,
        ),
    };
    let canonical = type_raw
        .and_then(|t: String| canonical_type(&t))
        .ok_or("type inválido no cenário salvo (simulador não suportado)")?;
    item["type"] = Value::String(canonical.to_owned());

    // memberId: quando presente precisa ser integrante existente; ausente
    // na edição preserva o gravado (prepare_put já herdou o do perfil na
    // criação quando o chamador não informou nenhum).
    match item.get("memberId").cloned() {
        Some(Value::String(text)) => {
            let member_id = text.trim().to_owned();
            if member_id.is_empty()
                || !array(state, "members").iter().any(|m| id(m) == member_id)
            {
                return Err("Integrante não encontrado (memberId) no cenário salvo".into());
            }
            item["memberId"] = Value::String(member_id);
        }
        Some(Value::Null) | None => match existing
            .as_ref()
            .and_then(|e| e["memberId"].as_str())
            .filter(|s| !s.trim().is_empty())
        {
            Some(member_id) => item["memberId"] = Value::String(member_id.to_owned()),
            None => {
                if let Some(obj) = item.as_object_mut() {
                    obj.remove("memberId");
                }
            }
        },
        Some(_) => return Err("memberId inválido no cenário salvo".into()),
    }

    // parameters: objeto obrigatório com limites de tamanho/estrutura;
    // edição parcial preserva o gravado.
    let parameters = match item.get("parameters").cloned() {
        Some(v) if !v.is_null() => v,
        _ => match existing.as_ref().map(|e| e["parameters"].clone()) {
            Some(v) if v.is_object() => v,
            _ => return Err("parameters inválido no cenário salvo".into()),
        },
    };
    validate_object_field(&parameters, "parameters", MAX_PARAMS_BYTES)?;
    item["parameters"] = parameters;

    // summary (resultado resumido): objeto opcional; o alias `result` é
    // aceito quando `summary` não vem e sempre removido ao gravar.
    let summary_input = item.get("summary").cloned();
    let result_input = item.get("result").cloned();
    let summary = match (summary_input, result_input) {
        (Some(v), _) if !v.is_null() => v,
        (_, Some(v)) if !v.is_null() => v,
        _ => match existing.as_ref().map(|e| e["summary"].clone()) {
            Some(v) if v.is_object() => v,
            _ => Value::Object(Default::default()),
        },
    };
    if !summary.is_object() {
        return Err("summary inválido no cenário salvo".into());
    }
    validate_object_field(&summary, "summary", MAX_SUMMARY_BYTES)?;
    item["summary"] = summary;
    if let Some(obj) = item.as_object_mut() {
        obj.remove("result");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> Value {
        serde_json::json!({
            "members": [{"id": "m1", "name": "Ana"}, {"id": "m2", "name": "Beto"}],
            "scenarios": [{
                "id": "sc1", "name": "Dívida antiga", "type": "debt",
                "parameters": {"principal": 100000},
                "summary": {"totalInterest": 5000},
                "memberId": "m1", "visibility": "joint",
                "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z"
            }]
        })
    }

    fn base() -> Value {
        serde_json::json!({
            "id": "sc-new", "name": "  Cenário   de teste ", "type": "simulate_debt",
            "parameters": {"principal": 1200000, "annualRateBps": 1200, "months": 24},
            "summary": {"totalInterest": 90000, "monthsSaved": 3},
            "memberId": "m2"
        })
    }

    #[test]
    fn normalize_creates_canonical_record_and_result_alias() {
        let st = state();
        let mut item = base();
        item.as_object_mut().unwrap().remove("summary");
        item["result"] = serde_json::json!({"totalInterest": 90000});
        normalize_scenario(&st, &mut item).unwrap();
        assert_eq!(item["name"], "Cenário de teste");
        assert_eq!(item["type"], "debt");
        assert_eq!(item["summary"]["totalInterest"], 90000);
        assert!(item.get("result").is_none());
        assert_eq!(item["memberId"], "m2");
    }

    #[test]
    fn normalize_preserves_existing_on_partial_edit_and_defaults_summary() {
        let st = state();
        let mut item = serde_json::json!({"id": "sc1", "name": "Renomeado"});
        normalize_scenario(&st, &mut item).unwrap();
        assert_eq!(item["type"], "debt");
        assert_eq!(item["parameters"]["principal"], 100000);
        assert_eq!(item["summary"]["totalInterest"], 5000);
        assert_eq!(item["memberId"], "m1");

        let mut fresh = base();
        fresh.as_object_mut().unwrap().remove("summary");
        normalize_scenario(&st, &mut fresh).unwrap();
        assert_eq!(fresh["summary"], serde_json::json!({}));
    }

    #[test]
    fn normalize_accepts_all_supported_types_and_aliases() {
        let st = state();
        for (raw, canonical) in [
            ("cash-flow", "cash_flow"),
            ("simulate_cash_flow", "cash_flow"),
            ("career", "career"),
            ("simulate_career", "career"),
            ("monte_carlo", "monte_carlo"),
            ("simulate_monte_carlo", "monte_carlo"),
            ("retirement_mc", "retirement_mc"),
            ("simulate_retirement_mc", "retirement_mc"),
            ("simulate", "simulate"),
            ("retirement_plan", "retirement"),
            ("real_estate_plan", "real_estate"),
        ] {
            let mut item = base();
            item["type"] = serde_json::json!(raw);
            normalize_scenario(&st, &mut item).unwrap();
            assert_eq!(item["type"], canonical, "{raw}");
        }
    }

    #[test]
    fn normalize_rejects_invalid_fields() {
        let st = state();
        let cases: Vec<(Value, &str)> = vec![
            (serde_json::json!({"name": "   "}), "name"),
            (serde_json::json!({"name": "x".repeat(121)}), "name"),
            (serde_json::json!({"name": 7}), "name"),
            (serde_json::json!({"type": "lottery"}), "type"),
            (serde_json::json!({"type": 3}), "type"),
            (serde_json::json!({"memberId": ""}), "memberId"),
            (serde_json::json!({"memberId": "m99"}), "memberId"),
            (serde_json::json!({"memberId": 7}), "memberId"),
            (serde_json::json!({"parameters": []}), "parameters"),
            (serde_json::json!({"parameters": "x"}), "parameters"),
            (serde_json::json!({"summary": []}), "summary"),
            (serde_json::json!({"summary": {"big": "x".repeat(501)}}), "summary"),
        ];
        for (over, needle) in cases {
            let mut item = base();
            for (k, v) in over.as_object().unwrap() {
                item[k] = v.clone();
            }
            let err = normalize_scenario(&st, &mut item).unwrap_err();
            assert!(err.contains(needle), "{err} deveria conter {needle} ({over})");
        }
        for field in ["name", "type", "parameters"] {
            let mut item = base();
            item.as_object_mut().unwrap().remove(field);
            assert!(normalize_scenario(&st, &mut item).is_err(), "{field}");
        }
        // parameters grande demais (muitos nós) é recusado.
        let many: Vec<Value> = (0..700).map(|n| serde_json::json!(n)).collect();
        let mut item = base();
        item["parameters"] = serde_json::json!({"list": many});
        assert!(normalize_scenario(&st, &mut item).unwrap_err().contains("parameters"));
    }

    // -- Integração: persistência, visibilidade, permissões e efeitos -----------

    fn exec_fixture() -> (Value, crate::family::Viewer, crate::family::Viewer, crate::family::Viewer) {
        let mut s = serde_json::json!({});
        let put = |s: &mut Value, collection: &str, item: Value| {
            crate::domain::execute(
                s,
                serde_json::json!({"type": "put", "collection": collection, "item": item}),
            )
            .unwrap();
        };
        put(&mut s, "members", serde_json::json!({"id": "m1", "name": "Ana"}));
        put(&mut s, "members", serde_json::json!({"id": "m2", "name": "Beto"}));
        put(&mut s, "users", serde_json::json!({"id": "u1", "name": "Ana", "role": "owner", "memberId": "m1"}));
        put(&mut s, "users", serde_json::json!({"id": "u2", "name": "Beto", "role": "adult", "memberId": "m2"}));
        put(&mut s, "users", serde_json::json!({"id": "u4", "name": "Sem Simulações", "role": "adult", "memberId": "m2", "permissions": {"modules": {"simulations": false}}}));
        put(&mut s, "accounts", serde_json::json!({"id": "a1", "name": "Conta", "initialBalance": 100000, "memberId": "m1", "visibility": "joint"}));
        put(&mut s, "goals", serde_json::json!({"id": "g1", "name": "Reserva", "target": 500000, "current": 10000, "memberId": "m1", "visibility": "joint"}));
        let owner = crate::family::viewer_for(&s, "u1").unwrap();
        let adult = crate::family::viewer_for(&s, "u2").unwrap();
        let no_sim = crate::family::viewer_for(&s, "u4").unwrap();
        (s, owner, adult, no_sim)
    }

    fn put_scenario(s: &mut Value, viewer: &crate::family::Viewer, item: Value) -> Result<Value, String> {
        crate::domain::execute_as(
            s,
            serde_json::json!({"type": "put", "collection": "scenarios", "item": item}),
            Some(viewer),
        )
    }

    fn scenario_ids(snap: &Value) -> Vec<&str> {
        snap["scenarios"]
            .as_array()
            .map(|list| list.iter().filter_map(|r| r["id"].as_str()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn scenarios_persist_with_visibility_and_no_financial_effect() {
        let (mut s, owner, adult, no_sim) = exec_fixture();
        let before = crate::domain::execute_as(&mut s.clone(), serde_json::json!({"type": "snapshot"}), Some(&owner)).unwrap();

        // Privado da Ana (dona) e conjunto do Beto.
        put_scenario(&mut s, &owner, serde_json::json!({
            "id": "sc-priv", "name": "Dívida privada", "type": "debt",
            "parameters": {"principal": 1200000, "months": 24},
            "summary": {"totalInterest": 90000}, "memberId": "m1", "visibility": "private"
        })).unwrap();
        put_scenario(&mut s, &adult, serde_json::json!({
            "id": "sc-joint", "name": "Fluxo conjunto", "type": "simulate_cash_flow",
            "parameters": {"months": 12}, "memberId": "m2", "visibility": "joint"
        })).unwrap();
        // Agregado e compartilhado da Ana.
        put_scenario(&mut s, &owner, serde_json::json!({
            "id": "sc-agg", "name": "Carreira agregada", "type": "career",
            "parameters": {}, "memberId": "m1", "visibility": "aggregate"
        })).unwrap();
        put_scenario(&mut s, &owner, serde_json::json!({
            "id": "sc-shared", "name": "Monte Carlo compartilhado", "type": "monte_carlo",
            "parameters": {"simulations": 100}, "memberId": "m1", "visibility": "shared"
        })).unwrap();

        // Persistência + carimbos: createdAt/updatedAt presentes, createdBy da dona.
        let record = s["scenarios"].as_array().unwrap().iter().find(|r| r["id"] == "sc-priv").unwrap().clone();
        assert!(!record["createdAt"].as_str().unwrap_or("").is_empty());
        assert!(!record["updatedAt"].as_str().unwrap_or("").is_empty());
        assert_eq!(record["createdBy"], "u1");
        assert_eq!(record["type"], "debt");

        // Nenhum efeito financeiro: patrimônio, saldos e metas iguais ao snapshot anterior.
        let after = crate::domain::execute_as(&mut s.clone(), serde_json::json!({"type": "snapshot"}), Some(&owner)).unwrap();
        assert_eq!(after["summary"]["netWorth"], before["summary"]["netWorth"]);
        assert_eq!(after["summary"]["balances"], before["summary"]["balances"]);
        assert_eq!(after["goals"].as_array().unwrap().len(), before["goals"].as_array().unwrap().len());
        assert_eq!(after["transactions"].as_array().unwrap().len(), before["transactions"].as_array().unwrap().len());

        // Dona vê todos; adulto vê conjunto + compartilhado (privado e agregado escondidos).
        assert_eq!(scenario_ids(&after).len(), 4);
        let adult_view = crate::domain::execute_as(&mut s.clone(), serde_json::json!({"type": "snapshot"}), Some(&adult)).unwrap();
        let mut adult_ids = scenario_ids(&adult_view);
        adult_ids.sort_unstable();
        assert_eq!(adult_ids, vec!["sc-joint", "sc-shared"]);
        assert_eq!(adult_view["privacy"]["hidden"]["scenarios"], 2);

        // Compartilhado é somente leitura para terceiros; conjunto é gerenciável.
        let err = put_scenario(&mut s.clone(), &adult, serde_json::json!({
            "id": "sc-shared", "name": "Não pode editar", "type": "monte_carlo", "parameters": {}
        })).unwrap_err();
        assert!(err.contains("Sem permissão"), "{err}");
        put_scenario(&mut s, &adult, serde_json::json!({
            "id": "sc-joint", "name": "Fluxo conjunto editado", "type": "cash_flow", "parameters": {"months": 24}
        })).unwrap();

        // Sem o módulo `simulations`: some do snapshot e a escrita é recusada.
        let no_sim_view = crate::domain::execute_as(&mut s.clone(), serde_json::json!({"type": "snapshot"}), Some(&no_sim)).unwrap();
        assert!(no_sim_view["scenarios"].as_array().unwrap().is_empty());
        let err = put_scenario(&mut s.clone(), &no_sim, serde_json::json!({
            "id": "sc-no", "name": "Sem módulo", "type": "debt", "parameters": {}
        })).unwrap_err();
        assert!(err.contains("Módulo indisponível"), "{err}");

        // Integrante referenciado por cenário não pode ser excluído.
        let err = crate::domain::execute_as(&mut s.clone(), serde_json::json!({"type": "delete", "collection": "members", "id": "m2"}), Some(&owner)).unwrap_err();
        assert!(err.contains("vínculos"), "{err}");

        // Exclusão remove o registro e gera tombstone de sincronização.
        crate::domain::execute_as(&mut s, serde_json::json!({"type": "delete", "collection": "scenarios", "id": "sc-joint"}), Some(&adult)).unwrap();
        assert!(!s["scenarios"].as_array().unwrap().iter().any(|r| r["id"] == "sc-joint"));
        assert!(s["syncTombstones"].as_array().unwrap().iter().any(|t| t["collection"] == "scenarios" && t["recordId"] == "sc-joint"));

        // Excluir privado alheio é recusado.
        let err = crate::domain::execute_as(&mut s.clone(), serde_json::json!({"type": "delete", "collection": "scenarios", "id": "sc-priv"}), Some(&adult)).unwrap_err();
        assert!(err.contains("Sem permissão"), "{err}");
    }

    #[test]
    fn scenarios_merge_by_id_and_tombstone() {
        let local = serde_json::json!({"scenarios": [{
            "id": "sc1", "name": "Local", "type": "debt", "parameters": {},
            "summary": {}, "memberId": "m1", "visibility": "joint",
            "updatedAt": "2026-01-02T00:00:00Z"
        }]});
        let remote = serde_json::json!({"scenarios": [{
            "id": "sc2", "name": "Remoto", "type": "career", "parameters": {},
            "summary": {}, "memberId": "m2", "visibility": "joint",
            "updatedAt": "2026-01-01T00:00:00Z"
        }]});
        let (merged, _report) = crate::device_sync::merge_documents(&local, &remote).unwrap();
        assert_eq!(merged["scenarios"].as_array().unwrap().len(), 2);

        let tombstoned = serde_json::json!({
            "scenarios": [],
            "syncTombstones": [{
                "id": "tb1", "collection": "scenarios", "recordId": "sc1",
                "deletedAt": "2026-01-03T00:00:00Z", "deviceId": "d1"
            }]
        });
        let (merged2, _report2) = crate::device_sync::merge_documents(&local, &tombstoned).unwrap();
        assert!(merged2["scenarios"].as_array().unwrap().is_empty());
    }
}
