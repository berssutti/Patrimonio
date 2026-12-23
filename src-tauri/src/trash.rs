//! Lixeira de movimentações (release 0.12.0 — plano 1.0).
//!
//! A fonte da lixeira é a auditoria detalhada: cada exclusão genérica
//! (`operation = "delete"`, `collection = "transactions"`) guarda o registro
//! anterior redigido em `before_json` (geralmente `{"transactions": [...]}`
//! porque o diff inclui também o tombstone de sincronização). A listagem
//! mostra apenas exclusões cujo id de movimentação **não existe mais** no
//! documento e deduplica pelo id da movimentação (a exclusão mais recente
//! vence). Restaurar reenvia o registro pelo fluxo normal de `put`
//! (`Vault::trash_restore_for`), com autorização, validação do domínio,
//! `updatedAt` novo (maior que o tombstone), livro-razão e auditoria.
//!
//! Limitações intencionais desta entrega:
//! - somente `transactions` (a coleção mais crítica para exclusão acidental);
//! - restrito a proprietário/`manageUsers` (como a auditoria), pois lê o
//!   antes/depois completo das exclusões; um registro de conta/cartão privada
//!   de outro integrante pode aparecer na lista, mas a restauração passa pela
//!   autorização normal do perfil e é recusada se o perfil não o gerenciar;
//! - registros de exclusão anteriores ao esquema 8 (sem `before_json`) não
//!   são recuperáveis.

use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, String>;

const MAX_SCAN: usize = 1000;
const MAX_ITEMS: usize = 100;

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

/// Extrai a movimentação excluída do `before` da auditoria. Aceita tanto o
/// objeto direto (alteração única) quanto o mapa `{"transactions": [...]}`.
pub(crate) fn extract_transaction(before: &Value, entity_id: &str) -> Option<Value> {
    if before.is_object() && before["accountId"].is_string() && before["date"].is_string() {
        return Some(before.clone());
    }
    let list = before["transactions"].as_array()?;
    if !entity_id.is_empty() {
        if let Some(found) = list
            .iter()
            .find(|tx| tx["id"].as_str() == Some(entity_id))
        {
            return Some(found.clone());
        }
    }
    list.first().cloned()
}

fn parse_before(raw: Option<String>) -> Value {
    raw.and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null)
}

fn account_and_category_names(
    document: &Value,
) -> (
    HashMap<String, String>,
    HashMap<String, String>,
    HashMap<String, String>,
) {
    let names = |collection: &str| -> HashMap<String, String> {
        document[collection]
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| {
                (
                    text(item, "id").to_owned(),
                    text(item, "name").to_owned(),
                )
            })
            .collect()
    };
    let currencies = document["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|account| {
            let currency = text(account, "currency");
            (
                text(account, "id").to_owned(),
                if currency.is_empty() { "BRL" } else { currency }.to_owned(),
            )
        })
        .collect();
    (names("accounts"), names("categories"), currencies)
}

/// Lista as movimentações excluídas que ainda podem ser restauradas.
pub(crate) fn list(db: &Connection, document: &Value) -> Result<Value> {
    let existing: HashSet<String> = document["transactions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|tx| text(tx, "id").to_owned())
        .filter(|id| !id.is_empty())
        .collect();
    let (accounts, categories, currencies) = account_and_category_names(document);
    let mut statement = db
        .prepare(
            "SELECT id, COALESCE(entity_id, record, ''), before_json, user_id, \
             COALESCE(created_at, time, '') FROM audit \
             WHERE operation='delete' AND collection='transactions' \
             ORDER BY COALESCE(created_at, time) DESC, id DESC LIMIT ?1",
        )
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map([MAX_SCAN as i64], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut seen: HashSet<String> = HashSet::new();
    let mut items: Vec<Value> = Vec::new();
    for row in rows {
        let (audit_id, entity_id, before_json, user_id, deleted_at) =
            row.map_err(|e| e.to_string())?;
        let before = parse_before(before_json);
        let Some(tx) = extract_transaction(&before, &entity_id) else {
            continue;
        };
        let tx_id = text(&tx, "id").to_owned();
        if tx_id.is_empty() || existing.contains(&tx_id) || !seen.insert(tx_id.clone()) {
            continue;
        }
        let account_id = text(&tx, "accountId").to_owned();
        let category_id = text(&tx, "categoryId").to_owned();
        items.push(json!({
            "auditId": audit_id,
            "transactionId": tx_id,
            "date": tx["date"],
            "description": tx["description"],
            "kind": tx["kind"],
            "status": tx["status"],
            "amount": tx["amount"],
            "accountId": account_id,
            "accountName": accounts.get(&account_id),
            "currency": currencies.get(&account_id).cloned().unwrap_or_else(|| "BRL".into()),
            "categoryId": category_id,
            "categoryName": categories.get(&category_id),
            "deletedAt": deleted_at,
            "deletedBy": user_id,
        }));
        if items.len() >= MAX_ITEMS {
            break;
        }
    }
    Ok(json!({
        "items": items,
        "total": items.len(),
        "limit": MAX_ITEMS,
        "truncatedScan": false,
    }))
}

/// Lê a movimentação de uma linha de exclusão específica da auditoria, para
/// restauração. Recusa operação/coleção diferentes ou `before` sem registro.
pub(crate) fn deleted_transaction(db: &Connection, audit_id: i64) -> Result<Value> {
    let row = db
        .query_row(
            "SELECT operation, collection, COALESCE(entity_id, record, ''), before_json \
             FROM audit WHERE id=?1",
            [audit_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .map_err(|_| "Registro da lixeira não encontrado.".to_string())?;
    let (operation, collection, entity_id, before_json) = row;
    if operation != "delete" || collection.as_deref() != Some("transactions") {
        return Err("Esta entrada da lixeira não é uma exclusão de movimentação.".into());
    }
    let before = parse_before(before_json);
    extract_transaction(&before, &entity_id)
        .ok_or_else(|| "A auditoria não guardou o conteúdo desta movimentação.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::Vault;
    use serde_json::json;

    #[test]
    fn extract_accepts_direct_record_and_collection_map() {
        let record = json!({"id":"t1","accountId":"a1","date":"2026-01-01","amount":100});
        assert_eq!(extract_transaction(&record, "t1").unwrap(), record);
        let map = json!({"transactions": [record.clone()], "syncTombstones": [{"id":"x"}]});
        assert_eq!(extract_transaction(&map, "t1").unwrap(), record);
        assert!(extract_transaction(&map, "other").is_some());
        assert!(extract_transaction(&json!({"syncTombstones": []}), "t1").is_none());
    }

    #[test]
    fn deleted_transaction_appears_in_trash_and_can_be_restored() {
        let tmp = tempfile::tempdir().unwrap();
        let mut vault = Vault::new(tmp.path().join("cofre")).unwrap();
        vault.create("Família", "senha longa 123").unwrap();
        vault
            .execute(json!({"type":"put","collection":"accounts","item":{"id":"a1","name":"Conta","initialBalance":10000}}))
            .unwrap();
        vault
            .execute(json!({"type":"put","collection":"transactions","item":{"id":"t1","kind":"expense","accountId":"a1","amount":2500,"date":"2026-01-02","description":"Mercado"}}))
            .unwrap();
        vault
            .execute(json!({"type":"delete","collection":"transactions","id":"t1"}))
            .unwrap();
        let listed = vault.trash_list_for(None).unwrap();
        assert_eq!(listed["total"], 1);
        let entry = &listed["items"][0];
        assert_eq!(entry["transactionId"], "t1");
        assert_eq!(entry["description"], "Mercado");
        assert_eq!(entry["accountName"], "Conta");
        let audit_id = entry["auditId"].as_i64().unwrap();
        let before_balance = vault.execute(json!({"type":"snapshot"})).unwrap()["summary"]["balances"]["a1"].clone();
        assert_eq!(before_balance, 10000);
        // Restaura e confere saldo, livro e auditoria.
        let restored = vault.trash_restore_for(None, audit_id).unwrap();
        assert_eq!(restored["summary"]["balances"]["a1"], 7500);
        assert_eq!(restored["ledger"]["ok"], true);
        assert!(restored["transactions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tx| tx["id"] == "t1"));
        // Sai da lixeira depois de restaurada.
        assert_eq!(vault.trash_list_for(None).unwrap()["total"], 0);
        // Restaurar de novo é recusado (já existe).
        assert!(vault.trash_restore_for(None, audit_id).is_err());
        // A restauração é auditada como put.
        let puts = vault
            .audit_list_for(None, &json!({"operation":"put","collection":"transactions","entityId":"t1"}))
            .unwrap();
        assert_eq!(puts["total"], 2);
    }

    #[test]
    fn trash_requires_admin_and_rejects_non_delete_entries() {
        let tmp = tempfile::tempdir().unwrap();
        let mut vault = Vault::new(tmp.path().join("cofre")).unwrap();
        vault.create("Família", "senha longa 123").unwrap();
        vault
            .execute(json!({"type":"put","collection":"members","item":{"id":"m1","name":"Ana"}}))
            .unwrap();
        vault
            .execute(json!({"type":"put","collection":"users","item":{"id":"u1","name":"Ana","role":"owner","memberId":"m1"}}))
            .unwrap();
        vault
            .execute(json!({"type":"put","collection":"users","item":{"id":"u2","name":"Bruno","role":"adult","memberId":"m1"}}))
            .unwrap();
        assert!(vault.trash_list_for(Some("u2")).is_err());
        assert!(vault.trash_list_for(Some("u1")).is_ok());
        let audit = vault
            .audit_list_for(Some("u1"), &json!({"operation":"put","collection":"members"}))
            .unwrap();
        let put_id = audit["items"][0]["id"].as_i64().unwrap();
        assert!(vault.trash_restore_for(Some("u1"), put_id).is_err());
    }
}
