//! Fase 3.4 (PLANO-LACUNAS 3.4): tags de lançamentos (`tags` + `tagIds[]`).
//!
//! Uma tag é um rótulo livre da família (`{id, name, color?, createdAt,
//! updatedAt}`): nome limpo de 1–40 caracteres, único ignorando caixa/espaços,
//! e cor opcional no formato `#RRGGBB`. Transações (e recorrências, que
//! geram transações) referenciam tags por `tagIds[]`: lista de até 20 ids
//! existentes, deduplicada na ordem informada na escrita.
//!
//! Decisões:
//! - Excluir tag **em uso** é bloqueado com erro claro (como categorias):
//!   remova a tag dos lançamentos antes. Nunca há referência pendurada
//!   silenciosa nem limpeza automática que apague marcações sem o usuário ver.
//! - Tag é recurso da família ligado ao módulo `transactions` (sem
//!   `visibility`/`memberId`, como categorias): quem tem o módulo vê e edita;
//!   quem não tem não recebe a coleção nem consegue referenciá-la.
//! - A validação de existência roda em todo caminho de escrita de
//!   lançamentos (`put`, `import_batch`, compra parcelada, geração de
//!   recorrência) via `check_transaction`/normalização, e no snapshot.

use super::{array, id};
use serde_json::{json, Value};
use std::collections::HashSet;

pub(super) const MAX_TAG_NAME_CHARS: usize = 40;
pub(super) const MAX_TAGS: usize = 500;
pub(super) const MAX_TAGS_PER_TRANSACTION: usize = 20;

fn clean_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn name_key(name: &str) -> String {
    clean_text(name).to_lowercase()
}

fn valid_color(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        Some(trimmed.to_ascii_uppercase())
    } else {
        None
    }
}

/// Valida/normaliza um registro de `tags` no `put`.
pub(super) fn normalize_tag(state: &Value, item: &mut Value) -> Result<(), String> {
    if !item.is_object() {
        return Err("Tag inválida".into());
    }
    let item_id = item["id"].as_str().unwrap_or("").to_string();

    let name = clean_text(item["name"].as_str().unwrap_or(""));
    if name.is_empty() || name.chars().count() > MAX_TAG_NAME_CHARS {
        return Err(format!(
            "Nome da tag inválido (1 a {MAX_TAG_NAME_CHARS} caracteres)"
        ));
    }
    item["name"] = json!(name.clone());

    // Unicidade ignorando caixa/espaços (edição da mesma tag é permitida).
    let key = name_key(&name);
    for other in array(state, "tags") {
        if id(other) == item_id {
            continue;
        }
        if name_key(other["name"].as_str().unwrap_or("")) == key {
            return Err(format!(
                "Tag \"{}\" já existe",
                other["name"].as_str().unwrap_or("")
            ));
        }
    }
    if item_id.is_empty() || !array(state, "tags").iter().any(|t| id(t) == item_id) {
        // Criação: limite total de tags da família.
        if array(state, "tags").len() >= MAX_TAGS {
            return Err(format!("Limite de {MAX_TAGS} tags atingido"));
        }
    }

    match item.get("color").cloned() {
        None | Some(Value::Null) => {
            if let Some(obj) = item.as_object_mut() {
                obj.remove("color");
            }
        }
        Some(v) => {
            let raw = v
                .as_str()
                .ok_or("Cor da tag inválida (use #RRGGBB)")?;
            if raw.trim().is_empty() {
                if let Some(obj) = item.as_object_mut() {
                    obj.remove("color");
                }
            } else {
                let color = valid_color(raw).ok_or("Cor da tag inválida (use #RRGGBB)")?;
                item["color"] = json!(color);
            }
        }
    }
    Ok(())
}

/// Normaliza `tagIds[]` de um lançamento/recorrência na escrita: ausente/nulo
/// vira `[]`; lista é validada (textos não vazios, até o limite), deduplicada
/// na ordem informada e cada id precisa existir em `tags`.
pub(super) fn normalize_tag_ids(state: &Value, item: &mut Value) -> Result<(), String> {
    if !item.is_object() {
        return Err("Lançamento inválido".into());
    }
    match item.get("tagIds").cloned() {
        None | Some(Value::Null) => {
            item["tagIds"] = json!([]);
            Ok(())
        }
        Some(Value::Array(list)) => {
            if list.len() > MAX_TAGS_PER_TRANSACTION {
                return Err(format!(
                    "Lançamento excede o limite de {MAX_TAGS_PER_TRANSACTION} tags"
                ));
            }
            let known: HashSet<String> = array(state, "tags")
                .iter()
                .map(|t| id(t).to_string())
                .collect();
            let mut seen: HashSet<String> = HashSet::new();
            let mut cleaned: Vec<String> = Vec::new();
            for entry in &list {
                let tag_id = entry
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or("Tag inválida no lançamento")?;
                if !known.contains(tag_id) {
                    return Err(format!("Tag não encontrada: {tag_id}"));
                }
                if seen.insert(tag_id.to_string()) {
                    cleaned.push(tag_id.to_string());
                }
            }
            item["tagIds"] = json!(cleaned);
            Ok(())
        }
        Some(_) => Err("Tags do lançamento inválidas".into()),
    }
}

/// Validação somente leitura de `tagIds[]` (usada no snapshot e no
/// `check_transaction`): quando presente, precisa ser uma lista de textos
/// referenciando tags existentes. Duplicatas/limite são matéria da escrita
/// (`normalize_tag_ids`); aqui apenas a integridade referencial é exigida,
/// para um documento mesclado entre dispositivos continuar abrindo quando
/// só houver duplicata (a exibição deduplica).
pub(super) fn validate_tag_ids(state: &Value, item: &Value) -> Result<(), String> {
    match item.get("tagIds") {
        None | Some(Value::Null) => Ok(()),
        Some(Value::Array(list)) => {
            for entry in list {
                let tag_id = entry
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("Tag inválida no lançamento")?;
                if !array(state, "tags").iter().any(|t| id(t) == tag_id) {
                    return Err(format!("Tag não encontrada: {tag_id}"));
                }
            }
            Ok(())
        }
        Some(_) => Err("Tags do lançamento inválidas".into()),
    }
}

/// `tagIds[]` para exibição no snapshot: deduplicado na ordem gravada,
/// ausente/nulo vira `[]`. Entradas inválidas já foram recusadas por
/// `validate_tag_ids` antes desta leitura.
pub(super) fn display_tag_ids(item: &Value) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    if let Some(list) = item["tagIds"].as_array() {
        for entry in list {
            if let Some(tag_id) = entry.as_str().filter(|s| !s.is_empty()) {
                if seen.insert(tag_id.to_string()) {
                    out.push(tag_id.to_string());
                }
            }
        }
    }
    out
}

/// A tag está referenciada por algum lançamento ou recorrência?
pub(super) fn tag_in_use(state: &Value, tag_id: &str) -> bool {
    [&array(state, "transactions")[..], &array(state, "recurrences")[..]]
        .iter()
        .flat_map(|list| list.iter())
        .any(|item| {
            item["tagIds"]
                .as_array()
                .map(|list| list.iter().any(|e| e.as_str() == Some(tag_id)))
                .unwrap_or(false)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::execute;
    use serde_json::json;

    fn state_with_account() -> Value {
        let mut state = json!({});
        execute(
            &mut state,
            json!({"type":"put","collection":"accounts","item":{"id":"a1","initialBalance":100000}}),
        )
        .unwrap();
        state
    }

    fn put_tag(state: &mut Value, item: Value) -> Result<Value, String> {
        execute(state, json!({"type":"put","collection":"tags","item": item}))
    }

    fn put_tx(state: &mut Value, item: Value) -> Result<Value, String> {
        execute(
            state,
            json!({"type":"put","collection":"transactions","item": item}),
        )
    }

    #[test]
    fn tag_crud_normalizes_name_color_uniqueness_and_stamps() {
        let mut state = state_with_account();
        // Documento antigo sem a coleção abre com `tags: []`.
        let snap = execute(&mut state, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["tags"], json!([]));

        let snap = put_tag(
            &mut state,
            json!({"id":"t-home","name":"  Casa   Nova ","color":"#a1b2c3"}),
        )
        .unwrap();
        assert_eq!(snap["tags"][0]["name"], "Casa Nova");
        assert_eq!(snap["tags"][0]["color"], "#A1B2C3");
        assert!(snap["tags"][0]["createdAt"].as_str().is_some());
        assert!(snap["tags"][0]["updatedAt"].as_str().is_some());
        assert!(snap["tags"][0]["visibility"].is_null() || snap["tags"][0].get("visibility").is_none());

        // Unicidade ignorando caixa/espaços; nome vazio/longo e cor inválida.
        assert!(put_tag(&mut state.clone(), json!({"id":"x","name":"casa nova"})).is_err());
        assert!(put_tag(&mut state.clone(), json!({"id":"x","name":"  "})).is_err());
        assert!(put_tag(
            &mut state.clone(),
            json!({"id":"x","name":"y".repeat(41)})
        )
        .is_err());
        assert!(put_tag(&mut state.clone(), json!({"id":"x","name":"Ok","color":"vermelho"})).is_err());
        assert!(put_tag(&mut state.clone(), json!({"id":"x","name":"Ok","color":"#12345"})).is_err());
        assert!(put_tag(&mut state.clone(), json!({"id":"x","name":"Ok","color":42})).is_err());

        // Sem cor: campo removido. Editar mantendo o nome é válido.
        let snap = put_tag(
            &mut state,
            json!({"id":"t-home","name":"Casa Nova"}),
        )
        .unwrap();
        assert!(snap["tags"][0].get("color").is_none());
        let created_at = snap["tags"][0]["createdAt"].clone();
        let snap = put_tag(
            &mut state,
            json!({"id":"t-home","name":"Casa","color":"#00ff00"}),
        )
        .unwrap();
        assert_eq!(snap["tags"][0]["createdAt"], created_at);
        assert_eq!(snap["tags"][0]["color"], "#00FF00");
    }

    #[test]
    fn transaction_tag_ids_are_validated_deduplicated_and_limited() {
        let mut state = state_with_account();
        put_tag(&mut state, json!({"id":"tag-a","name":"Viagem"})).unwrap();
        put_tag(&mut state, json!({"id":"tag-b","name":"Trabalho"})).unwrap();

        // Válidas, com duplicata: deduplica preservando a ordem.
        let snap = put_tx(
            &mut state,
            json!({"id":"tx1","kind":"expense","accountId":"a1","amount":1000,"date":"2026-01-10","description":"Hotel","status":"realized","tagIds":["tag-a","tag-b","tag-a"]}),
        )
        .unwrap();
        assert_eq!(snap["transactions"][0]["tagIds"], json!(["tag-a", "tag-b"]));
        assert_eq!(state["transactions"][0]["tagIds"], json!(["tag-a", "tag-b"]));

        // Referência inexistente, não-texto, vazio e não-lista são recusados
        // sem alterar o documento.
        for bad in [
            json!(["tag-inexistente"]),
            json!([42]),
            json!([""]),
            json!("tag-a"),
        ] {
            let before = state.clone();
            let mut item = json!({"id":"tx-bad","kind":"expense","accountId":"a1","amount":1000,"date":"2026-01-10","description":"Bad","status":"realized"});
            item["tagIds"] = bad.clone();
            assert!(put_tx(&mut state, item).is_err(), "{bad}");
            assert_eq!(state, before);
        }

        // Limite por lançamento.
        let many: Vec<Value> = (0..21).map(|i| json!(format!("tag-{i}"))).collect();
        let mut limited = state.clone();
        for (i, _) in many.iter().enumerate() {
            put_tag(&mut limited, json!({"id": format!("tag-{i}"), "name": format!("Tag {i}")})).unwrap();
        }
        let mut item = json!({"id":"tx-many","kind":"expense","accountId":"a1","amount":1000,"date":"2026-01-10","description":"Many","status":"realized"});
        item["tagIds"] = Value::Array(many);
        assert!(put_tx(&mut limited, item).is_err());

        // Sem tagIds: snapshot expõe [] (retrocompatível).
        let snap = put_tx(
            &mut state,
            json!({"id":"tx2","kind":"income","accountId":"a1","amount":500,"date":"2026-01-11","description":"Salário","status":"realized"}),
        )
        .unwrap();
        let tx2 = snap["transactions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == "tx2")
            .unwrap();
        assert_eq!(tx2["tagIds"], json!([]));

        // Importação com tag válida grava; com tag inexistente aborta o lote.
        let ok = execute(
            &mut state,
            json!({"type":"import_batch","accountId":"a1","rows":[{"date":"2026-01-12","kind":"expense","amount":700,"description":"Passagem","tagIds":["tag-a"]}]}),
        )
        .unwrap();
        assert!(ok["transactions"].as_array().unwrap().iter().any(|t| {
            t["description"] == "Passagem" && t["tagIds"] == json!(["tag-a"])
        }));
        let before = state.clone();
        assert!(execute(
            &mut state,
            json!({"type":"import_batch","accountId":"a1","rows":[{"date":"2026-01-13","kind":"expense","amount":800,"description":"Bad","tagIds":["nope"]}]}),
        )
        .is_err());
        assert_eq!(state, before);
    }

    #[test]
    fn delete_tag_in_use_is_blocked_until_references_are_removed() {
        let mut state = state_with_account();
        put_tag(&mut state, json!({"id":"tag-a","name":"Viagem"})).unwrap();
        put_tag(&mut state, json!({"id":"tag-free","name":"Livre"})).unwrap();
        put_tx(
            &mut state,
            json!({"id":"tx1","kind":"expense","accountId":"a1","amount":1000,"date":"2026-01-10","description":"Hotel","status":"realized","tagIds":["tag-a"]}),
        )
        .unwrap();

        // Em uso: erro claro, tag preservada.
        let err = execute(
            &mut state,
            json!({"type":"delete","collection":"tags","id":"tag-a"}),
        )
        .unwrap_err();
        assert!(err.contains("em uso"), "{err}");
        assert!(state["tags"].as_array().unwrap().iter().any(|t| t["id"] == "tag-a"));

        // Tag livre exclui normalmente (e gera tombstone genérico).
        let snap = execute(
            &mut state,
            json!({"type":"delete","collection":"tags","id":"tag-free"}),
        )
        .unwrap();
        assert_eq!(snap["tags"].as_array().unwrap().len(), 1);
        assert!(state["syncTombstones"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["collection"] == "tags" && t["recordId"] == "tag-free"));

        // Sem referência, a exclusão passa.
        put_tx(
            &mut state,
            json!({"id":"tx1","kind":"expense","accountId":"a1","amount":1000,"date":"2026-01-10","description":"Hotel","status":"realized","tagIds":[]}),
        )
        .unwrap();
        assert!(execute(
            &mut state,
            json!({"type":"delete","collection":"tags","id":"tag-a"})
        )
        .is_ok());
    }

    #[test]
    fn snapshot_rejects_dangling_tag_reference_from_existing_data() {
        let mut state = state_with_account();
        put_tag(&mut state, json!({"id":"tag-a","name":"Viagem"})).unwrap();
        // Documento gravado antes da regra / mesclado com referência pendurada.
        state["transactions"] = json!([{
            "id":"legacy","kind":"expense","accountId":"a1","amount":100,
            "date":"2026-01-01","description":"Legado","status":"realized",
            "tagIds":["tag-a","tag-removed"]
        }]);
        assert!(execute(&mut state, json!({"type":"snapshot"})).is_err());
    }

    #[test]
    fn merge_syncs_tags_by_id_and_updated_at() {
        let local = json!({"tags": [{"id":"tag-1","name":"Viagem","updatedAt":"2026-01-01T00:00:00Z"}]});
        let remote = json!({"tags": [
            {"id":"tag-1","name":"Viagem 2026","updatedAt":"2026-02-01T00:00:00Z"},
            {"id":"tag-2","name":"Trabalho","updatedAt":"2026-01-15T00:00:00Z"},
        ]});
        let (merged, report) = crate::device_sync::merge_documents(&local, &remote).unwrap();
        assert_eq!(merged["tags"].as_array().unwrap().len(), 2);
        assert_eq!(merged["tags"][0]["name"], "Viagem 2026");
        assert_eq!(report["added"], 1);
        assert_eq!(report["updated"], 1);
    }
}
