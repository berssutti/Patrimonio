//! Auditoria detalhada e histórico (Fase 8A, item 8.2 do plano de lacunas).
//!
//! A tabela `audit` (criada na migração `001`) foi estendida na migração
//! `008_audit.sql` com `user_id`, `entity_id`, `before_json`, `after_json`
//! e `created_at`, preservando os registros antigos (`created_at` e
//! `entity_id` são preenchidos a partir de `time`/`record` na migração).
//!
//! Toda escrita relevante grava **uma** linha de auditoria na **mesma
//! transação SQLite** do documento e do livro-razão:
//!
//! - `put`/`delete` genéricos (antes/depois do registro afetado, incluindo
//!   perfis/usuários);
//! - conciliação e desfazer conciliação, importação e reversão de lote,
//!   compra parcelada, geração de recorrência, transferências/avaliações
//!   de investimento e importações em lote de séries/composições (o
//!   antes/depois é o conjunto de registros alterados nas coleções
//!   afetadas, calculado por [`diff_documents`]);
//! - sincronização entre dispositivos (`replace_sync_document`) e
//!   transações Open Finance que alteram o documento
//!   (`open_finance_transaction`);
//! - backup, restauração/importação de backup, alteração de credenciais
//!   e reconstrução do livro-razão.
//!
//! Leituras e simulações **não** geram auditoria (nem tocam o livro).
//! Operações Open Finance que não alteram o documento financeiro
//! (conectar/revogar/política/execuções bloqueadas ou falhas) permanecem
//! registradas nas tabelas próprias `open_finance_*` e não são duplicadas
//! aqui; os efeitos financeiros de uma sincronização/revisão são
//! auditados com autor quando há perfil associado à sessão.
//!
//! ## Redação e limite de tamanho
//!
//! Antes/depois passam por [`redact`]: valores de chaves secretas
//! (`pinHash`, `pin`, `password`, chaves de API, tokens, segredos,
//! credenciais…) são substituídos por `"[redacted]"` — PINs e hashes nunca
//! entram na auditoria. Cada lado é limitado a [`MAX_JSON_BYTES`] bytes
//! serializados; acima disso grava-se um objeto
//! `{"truncated": true, "originalBytes": N, "preview": …}` (JSON válido,
//! com os primeiros 1024 caracteres do conteúdo redigido) em vez do valor
//! completo.
//!
//! ## Consulta
//!
//! [`list`] oferece consulta paginada com filtros (período, operação,
//! coleção, usuário, entidade e texto livre) retornando total, página e
//! antes/depois já parseados; [`export_csv`] exporta as linhas filtradas
//! (sem paginação) em CSV. A autorização (proprietário ou perfil com
//! `manageUsers`, como em Configurações) é aplicada em `vault.rs` antes
//! de qualquer leitura/exportação — perfil comum nunca lê a auditoria.

use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, String>;

/// Limite de bytes serializados por lado (antes/depois) na auditoria.
pub(crate) const MAX_JSON_BYTES: usize = 16 * 1024;

const SECRET_KEYS: &[&str] = &[
    "pinHash",
    "pin",
    "password",
    "passphrase",
    "secret",
    "apiKey",
    "api_key",
    "token",
    "accessToken",
    "access_token",
    "refreshToken",
    "refresh_token",
    "authorization",
    "syncPassword",
    "credential",
    "credentials",
    "privateKey",
];

pub(crate) fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// Substitui recursivamente os valores de chaves secretas por
/// `"[redacted]"` (comparação ignorando caixa). Não altera `hasPin` nem
/// nenhum outro campo público.
pub(crate) fn redact(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (key, child) in map {
                let secret = SECRET_KEYS
                    .iter()
                    .any(|candidate| candidate.eq_ignore_ascii_case(key));
                out.insert(
                    key.clone(),
                    if secret {
                        json!("[redacted]")
                    } else {
                        redact(child)
                    },
                );
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(redact).collect()),
        other => other.clone(),
    }
}

/// Serializa um lado (antes/depois) já redigido, respeitando
/// [`MAX_JSON_BYTES`]. O resultado é sempre JSON válido.
fn limited_json(value: &Value) -> String {
    let redacted = redact(value);
    let text = redacted.to_string();
    if text.len() <= MAX_JSON_BYTES {
        return text;
    }
    json!({
        "truncated": true,
        "originalBytes": text.len(),
        "preview": text.chars().take(1024).collect::<String>(),
    })
    .to_string()
}

/// Entrada de uma linha de auditoria a gravar na transação corrente.
pub(crate) struct AuditInput<'a> {
    pub(crate) operation: &'a str,
    pub(crate) collection: Option<&'a str>,
    pub(crate) entity_id: Option<&'a str>,
    pub(crate) before: Option<&'a Value>,
    pub(crate) after: Option<&'a Value>,
    pub(crate) user_id: &'a str,
}

/// Grava uma linha de auditoria. Deve ser chamada dentro da transação que
/// persiste a alteração correspondente; erro aqui aborta a transação.
pub(crate) fn record(db: &Connection, input: &AuditInput<'_>) -> Result<()> {
    db.execute(
        "INSERT INTO audit(operation, collection, record, user_id, entity_id, \
         before_json, after_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            input.operation,
            input.collection,
            input.entity_id,
            input.user_id,
            input.entity_id,
            input.before.map(limited_json),
            input.after.map(limited_json),
            now_iso(),
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Atalho para operações sem antes/depois estruturado (backup, restauração,
/// credenciais, reconstrução do livro…).
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_simple(
    db: &Connection,
    operation: &str,
    collection: Option<&str>,
    entity_id: Option<&str>,
    user_id: &str,
    before: Option<&Value>,
    after: Option<&Value>,
) -> Result<()> {
    record(
        db,
        &AuditInput {
            operation,
            collection,
            entity_id,
            before,
            after,
            user_id,
        },
    )
}

fn arr<'a>(state: &'a Value, name: &str) -> &'a [Value] {
    state[name].as_array().map(Vec::as_slice).unwrap_or(&[])
}

/// Chave estável de um registro dentro da sua coleção para o diff:
/// `id` nas coleções comuns; `symbol|date` em preços, `currency|date` em
/// cotações e `id|date` em bens/dívidas (que têm histórico por data);
/// registros sem chave natural usam o próprio JSON serializado.
fn match_key(collection: &str, record: &Value) -> String {
    let field = |key: &str| record[key].as_str().unwrap_or("").to_owned();
    match collection {
        "prices" => format!("{}|{}", field("symbol"), field("date")),
        "rates" => format!("{}|{}", field("currency"), field("date")),
        "assets" => {
            let id = field("id");
            if id.is_empty() {
                record.to_string()
            } else {
                format!("{}|{}", id, field("date"))
            }
        }
        _ => {
            let id = field("id");
            if id.is_empty() {
                record.to_string()
            } else {
                id
            }
        }
    }
}

/// Resultado do diff entre dois documentos.
pub(crate) struct Diff {
    pub(crate) before: Value,
    pub(crate) after: Value,
    pub(crate) collection: Option<String>,
    pub(crate) entity_id: Option<String>,
}

/// Calcula o antes/depois de uma alteração comparando documento anterior
/// e posterior coleção a coleção (espelho de `domain::COLLECTIONS` em
/// `family::ALL_COLLECTIONS`). Um único registro alterado vira o próprio
/// objeto; vários registros viram mapas `coleção → [registros]`; nenhuma
/// alteração vira `null` nos dois lados.
pub(crate) fn diff_documents(before: &Value, after: &Value) -> Diff {
    let mut changes: Vec<(String, String, Option<Value>, Option<Value>)> = Vec::new();
    for collection in crate::family::ALL_COLLECTIONS {
        let mut before_map: BTreeMap<String, Value> = BTreeMap::new();
        for record in arr(before, collection) {
            before_map.insert(match_key(collection, record), record.clone());
        }
        let mut after_map: BTreeMap<String, Value> = BTreeMap::new();
        for record in arr(after, collection) {
            after_map.insert(match_key(collection, record), record.clone());
        }
        let mut keys: Vec<&String> = before_map.keys().chain(after_map.keys()).collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            let old = before_map.get(key);
            let new = after_map.get(key);
            if old != new {
                changes.push((
                    collection.to_owned(),
                    key.clone(),
                    old.cloned(),
                    new.cloned(),
                ));
            }
        }
    }
    if changes.is_empty() {
        return Diff {
            before: Value::Null,
            after: Value::Null,
            collection: None,
            entity_id: None,
        };
    }
    if changes.len() == 1 {
        let (collection, key, old, new) = changes.into_iter().next().unwrap();
        let entity_id = new
            .as_ref()
            .or(old.as_ref())
            .and_then(|record| record["id"].as_str())
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .unwrap_or(key);
        let only_collection = collection.clone();
        return Diff {
            before: old.unwrap_or(Value::Null),
            after: new.unwrap_or(Value::Null),
            collection: Some(only_collection),
            entity_id: Some(entity_id),
        };
    }
    let mut before_obj = serde_json::Map::new();
    let mut after_obj = serde_json::Map::new();
    let mut collections: Vec<String> = changes.iter().map(|c| c.0.clone()).collect();
    collections.sort();
    collections.dedup();
    for collection in &collections {
        let befores: Vec<Value> = changes
            .iter()
            .filter(|c| &c.0 == collection)
            .filter_map(|c| c.2.clone())
            .collect();
        let afters: Vec<Value> = changes
            .iter()
            .filter(|c| &c.0 == collection)
            .filter_map(|c| c.3.clone())
            .collect();
        if !befores.is_empty() {
            before_obj.insert(collection.clone(), Value::Array(befores));
        }
        if !afters.is_empty() {
            after_obj.insert(collection.clone(), Value::Array(afters));
        }
    }
    Diff {
        collection: if collections.len() == 1 {
            collections.into_iter().next()
        } else {
            None
        },
        entity_id: None,
        before: Value::Object(before_obj),
        after: Value::Object(after_obj),
    }
}

struct Filters {
    from_bound: Option<String>,
    to_bound: Option<String>,
    operation: Option<String>,
    collection: Option<String>,
    user_id: Option<String>,
    entity_id: Option<String>,
    text: Option<String>,
    page: i64,
    page_size: i64,
}

fn day_prefix(value: &str) -> Option<String> {
    let day = value.get(..10)?;
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    Some(day.to_owned())
}

/// Converte um dia local (`AAAA-MM-DD`) no instante UTC correspondente ao
/// início (00:00:00) ou fim (23:59:59) desse dia. A auditoria grava
/// `created_at` em UTC; os filtros da interface são datas locais do usuário,
/// então sem essa conversão o período ficava deslocado pelo fuso (por
/// exemplo, à noite em UTC-3 o registro já cai no dia seguinte em UTC).
fn local_day_utc(day: &str, end_of_day: bool) -> Option<String> {
    use chrono::TimeZone;
    let date = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    let naive = if end_of_day {
        date.and_hms_opt(23, 59, 59)?
    } else {
        date.and_hms_opt(0, 0, 0)?
    };
    let local = chrono::Local.from_local_datetime(&naive).earliest()?;
    Some(
        local
            .with_timezone(&chrono::Utc)
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string(),
    )
}

fn parse_filters(raw: &Value) -> Result<Filters> {
    let text_field = |key: &str| -> Option<String> {
        raw[key]
            .as_str()
            .map(str::trim)
            .filter(|candidate| !candidate.is_empty())
            .map(str::to_owned)
    };
    let from_bound = match text_field("from") {
        Some(from) if from.len() == 10 => Some(
            local_day_utc(&from, false)
                .ok_or("Filtro de período inválido (data inicial).")?,
        ),
        Some(from) => {
            day_prefix(&from).ok_or("Filtro de período inválido (data inicial).")?;
            Some(from)
        }
        None => None,
    };
    let to_bound = match text_field("to") {
        Some(to) if to.len() == 10 => Some(
            local_day_utc(&to, true)
                .ok_or("Filtro de período inválido (data final).")?,
        ),
        Some(to) => {
            day_prefix(&to).ok_or("Filtro de período inválido (data final).")?;
            Some(to)
        }
        None => None,
    };
    if let (Some(from), Some(to)) = (&from_bound, &to_bound) {
        if from.as_str() > to.as_str() {
            return Err("Período inválido: a data inicial é posterior à final.".into());
        }
    }
    let page = raw["page"].as_i64().unwrap_or(1).max(1);
    let page_size = raw["pageSize"].as_i64().unwrap_or(25).clamp(1, 100);
    Ok(Filters {
        from_bound,
        to_bound,
        operation: text_field("operation"),
        collection: text_field("collection"),
        user_id: text_field("userId"),
        entity_id: text_field("entityId"),
        text: text_field("text"),
        page,
        page_size,
    })
}

fn where_clause(filters: &Filters) -> (String, Vec<String>) {
    let mut clauses: Vec<String> = Vec::new();
    let mut params: Vec<String> = Vec::new();
    let push = |clauses: &mut Vec<String>, params: &mut Vec<String>, sql: &str, value: &str| {
        clauses.push(sql.to_owned());
        params.push(value.to_owned());
    };
    // Normaliza o separador legado (espaço de CURRENT_TIMESTAMP) para `T`,
    // permitindo comparar tanto registros antigos quanto os novos em ISO.
    let timestamp_sql = "replace(COALESCE(created_at, time), ' ', 'T')";
    if let Some(from) = &filters.from_bound {
        push(
            &mut clauses,
            &mut params,
            &format!("{timestamp_sql} >= ?"),
            from,
        );
    }
    if let Some(to) = &filters.to_bound {
        push(
            &mut clauses,
            &mut params,
            &format!("{timestamp_sql} <= ?"),
            to,
        );
    }
    if let Some(operation) = &filters.operation {
        push(&mut clauses, &mut params, "operation = ?", operation);
    }
    if let Some(collection) = &filters.collection {
        push(&mut clauses, &mut params, "collection = ?", collection);
    }
    if let Some(user_id) = &filters.user_id {
        push(&mut clauses, &mut params, "user_id = ?", user_id);
    }
    if let Some(entity_id) = &filters.entity_id {
        push(
            &mut clauses,
            &mut params,
            "COALESCE(entity_id, record) = ?",
            entity_id,
        );
    }
    if let Some(text) = &filters.text {
        clauses.push(
            "(instr(lower(COALESCE(entity_id, record, '')), lower(?)) > 0 \
              OR instr(lower(operation), lower(?)) > 0 \
              OR instr(lower(COALESCE(collection, '')), lower(?)) > 0 \
              OR instr(lower(COALESCE(before_json, '')), lower(?)) > 0 \
              OR instr(lower(COALESCE(after_json, '')), lower(?)) > 0)"
                .to_owned(),
        );
        for _ in 0..5 {
            params.push(text.clone());
        }
    }
    let sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    (sql, params)
}

fn parse_json_text(text: Option<String>) -> Value {
    match text {
        Some(serialized) => {
            serde_json::from_str(&serialized).unwrap_or(Value::Null)
        }
        None => Value::Null,
    }
}

/// Consulta paginada da auditoria. Devolve
/// `{items, total, page, pageSize, pages}` com antes/depois parseados;
/// registros legados sem as colunas novas aparecem com `userId: ""`,
/// `entityId` = `record` e `before`/`after` nulos.
pub(crate) fn list(db: &Connection, raw_filters: &Value) -> Result<Value> {
    let filters = parse_filters(raw_filters)?;
    let (where_sql, params) = where_clause(&filters);
    let count_sql = format!("SELECT COUNT(*) FROM audit {where_sql}");
    let total: i64 = db
        .query_row(&count_sql, rusqlite::params_from_iter(params.iter()), |row| {
            row.get(0)
        })
        .map_err(|e| e.to_string())?;
    let pages = if total == 0 {
        0
    } else {
        (total + filters.page_size - 1) / filters.page_size
    };
    let offset = (filters.page - 1) * filters.page_size;
    let sql = format!(
        "SELECT id, operation, collection, record, user_id, \
         COALESCE(entity_id, record), COALESCE(created_at, time), \
         before_json, after_json FROM audit {where_sql} \
         ORDER BY COALESCE(created_at, time) DESC, id DESC LIMIT ? OFFSET ?"
    );
    let mut all_params: Vec<&dyn rusqlite::ToSql> =
        params.iter().map(|value| value as &dyn rusqlite::ToSql).collect();
    all_params.push(&filters.page_size);
    all_params.push(&offset);
    let mut statement = db.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = statement
        .query_map(all_params.as_slice(), |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut items = Vec::new();
    for row in rows {
        let (id, operation, collection, record, user_id, entity_id, created_at, before, after) =
            row.map_err(|e| e.to_string())?;
        items.push(json!({
            "id": id,
            "operation": operation,
            "collection": collection,
            "record": record,
            "entityId": entity_id,
            "userId": user_id,
            "createdAt": created_at,
            "before": parse_json_text(before),
            "after": parse_json_text(after),
        }));
    }
    Ok(json!({
        "items": items,
        "total": total,
        "page": filters.page,
        "pageSize": filters.page_size,
        "pages": pages,
    }))
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r')
    {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_owned()
    }
}

/// Exporta em CSV todas as linhas que casam com os filtros (sem
/// paginação), mais recentes primeiro. Antes/depois saem como JSON
/// (já redigido na gravação).
pub(crate) fn export_csv(db: &Connection, raw_filters: &Value) -> Result<String> {
    let filters = parse_filters(raw_filters)?;
    let (where_sql, params) = where_clause(&filters);
    let sql = format!(
        "SELECT id, COALESCE(created_at, time), operation, \
         COALESCE(collection, ''), COALESCE(entity_id, record, ''), \
         user_id, COALESCE(before_json, ''), COALESCE(after_json, '') \
         FROM audit {where_sql} \
         ORDER BY COALESCE(created_at, time) DESC, id DESC"
    );
    let mut statement = db.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = statement
        .query_map(
            rusqlite::params_from_iter(params.iter()),
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                ))
            },
        )
        .map_err(|e| e.to_string())?;
    let mut out = String::from(
        "id,created_at,operation,collection,entity_id,user_id,before_json,after_json\n",
    );
    for row in rows {
        let (id, created_at, operation, collection, entity_id, user_id, before, after) =
            row.map_err(|e| e.to_string())?;
        let fields = [
            id.to_string(),
            created_at.unwrap_or_default(),
            operation,
            collection,
            entity_id,
            user_id,
            before,
            after,
        ];
        let line: Vec<String> = fields.iter().map(|field| csv_escape(field)).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::Vault;
    use serde_json::json;

    fn vault_with_users() -> (tempfile::TempDir, Vault) {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        v.create("Família", "senha longa 123").unwrap();
        v.execute(json!({"type":"put","collection":"members","item":{"id":"m1","name":"Ana"}}))
            .unwrap();
        v.execute(json!({"type":"put","collection":"members","item":{"id":"m2","name":"Bruno"}}))
            .unwrap();
        // Primeiro perfil (proprietário) e segundo (adulto) em modo legado.
        v.execute(json!({"type":"put","collection":"users","item":{"id":"u1","name":"Ana","role":"owner","memberId":"m1"}}))
            .unwrap();
        v.execute(json!({"type":"put","collection":"users","item":{"id":"u2","name":"Bruno","role":"adult","memberId":"m2","pin":"135790"}}))
            .unwrap();
        (tmp, v)
    }

    fn items(result: &Value) -> &Vec<Value> {
        result["items"].as_array().unwrap()
    }

    #[test]
    fn audit_captures_author_before_after_and_date() {
        let (_tmp, mut v) = vault_with_users();
        v.execute_for(
            json!({"type":"put","collection":"accounts","item":{"id":"acc","name":"Conta","initialBalance":10000,"memberId":"m1"}}),
            Some("u1"),
        )
        .unwrap();
        v.execute_for(
            json!({"type":"put","collection":"accounts","item":{"id":"acc","name":"Conta","initialBalance":25000,"memberId":"m1"}}),
            Some("u1"),
        )
        .unwrap();
        v.execute_for(
            json!({"type":"put","collection":"categories","item":{"id":"cat","name":"Mercado"}}),
            Some("u2"),
        )
        .unwrap();
        // Legado (sem perfil): execute grava autor vazio.
        v.execute(json!({"type":"put","collection":"members","item":{"id":"m3","name":"Cida"}}))
            .unwrap();

        let edits = v
            .audit_list_for(
                Some("u1"),
                &json!({"operation":"put","collection":"accounts","entityId":"acc"}),
            )
            .unwrap();
        assert_eq!(edits["total"], 2);
        let newest = &items(&edits)[0];
        assert_eq!(newest["userId"], "u1");
        assert_eq!(newest["entityId"], "acc");
        assert_eq!(newest["before"]["initialBalance"], 10000);
        assert_eq!(newest["after"]["initialBalance"], 25000);
        assert!(newest["createdAt"].as_str().unwrap().len() >= 10);
        let creation = &items(&edits)[1];
        assert_eq!(creation["before"], Value::Null);
        assert_eq!(creation["after"]["initialBalance"], 10000);

        let adult = v
            .audit_list_for(Some("u1"), &json!({"userId":"u2","collection":"categories"}))
            .unwrap();
        assert_eq!(adult["total"], 1);
        assert_eq!(items(&adult)[0]["entityId"], "cat");

        let legacy = v
            .audit_list_for(Some("u1"), &json!({"entityId":"m3"}))
            .unwrap();
        assert_eq!(legacy["total"], 1);
        assert_eq!(items(&legacy)[0]["userId"], "");

        // Exclusão: antes com o registro; depois só o tombstone de sync
        // gerado pela exclusão (o registro sai da coleção).
        v.execute_for(
            json!({"type":"delete","collection":"categories","id":"cat"}),
            Some("u2"),
        )
        .unwrap();
        let deletion = v
            .audit_list_for(Some("u1"), &json!({"operation":"delete","entityId":"cat"}))
            .unwrap();
        assert_eq!(deletion["total"], 1);
        assert_eq!(items(&deletion)[0]["before"]["categories"][0]["name"], "Mercado");
        assert!(items(&deletion)[0]["after"]["categories"].is_null());
        assert!(items(&deletion)[0]["after"]["syncTombstones"].is_array());
    }

    #[test]
    fn audit_redacts_pin_hash_and_secrets() {
        // Redação direta, incluindo aninhados e variações de caixa.
        let cleaned = redact(&json!({
            "pinHash": "$argon2id$abc",
            "pin": "135790",
            "nested": {"apiKey": "sk-live-123", "name": "Ana"},
            "items": [{"Token": "tok-1"}, {"password": "x"}]
        }));
        let text = cleaned.to_string();
        assert!(!text.contains("argon2id"));
        assert!(!text.contains("135790"));
        assert!(!text.contains("sk-live-123"));
        assert!(!text.contains("tok-1"));
        assert!(text.contains("[redacted]"));
        assert!(text.contains("Ana"));

        // Perfil criado com PIN: nem o PIN nem o hash entram no antes/depois.
        let (_tmp, mut v) = vault_with_users();
        let _ = &mut v;
        let raw: Vec<String> = v
            .with_of_db(|db| {
                let doc = crate::vault::Vault::ai_document(&v).unwrap();
                let hash = doc["users"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|u| u["id"] == "u2")
                    .unwrap()["pinHash"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                let mut statement = db
                    .prepare(
                        "SELECT COALESCE(before_json,'') || COALESCE(after_json,'') \
                         FROM audit WHERE entity_id='u2'",
                    )
                    .unwrap();
                let rows = statement
                    .query_map([], |row| row.get::<_, String>(0))
                    .unwrap()
                    .collect::<std::result::Result<Vec<_>, _>>()
                    .unwrap();
                assert!(!rows.is_empty(), "criação do perfil deve ser auditada");
                let joined = rows.join("\n");
                assert!(!joined.contains(&hash), "hash do PIN vazou: {joined}");
                assert!(!joined.contains("135790"), "PIN em claro vazou: {joined}");
                assert!(joined.contains("[redacted]"), "{joined}");
                Ok(vec![joined])
            })
            .unwrap();
        assert!(!raw.is_empty());
    }

    #[test]
    fn audit_filters_pagination_and_csv() {
        let (_tmp, mut v) = vault_with_users();
        for index in 0..6 {
            v.execute(json!({"type":"put","collection":"categories","item":{"id":format!("c{index}"),"name":format!("Categoria {index}")}}))
                .unwrap();
        }
        v.execute(json!({"type":"delete","collection":"categories","id":"c5"})).unwrap();

        let page1 = v
            .audit_list_for(Some("u1"), &json!({"operation":"put","collection":"categories","page":1,"pageSize":2}))
            .unwrap();
        assert_eq!(page1["total"], 6);
        assert_eq!(page1["pages"], 3);
        assert_eq!(items(&page1).len(), 2);
        let page3 = v
            .audit_list_for(Some("u1"), &json!({"operation":"put","collection":"categories","page":3,"pageSize":2}))
            .unwrap();
        assert_eq!(items(&page3).len(), 2);
        assert_ne!(items(&page1)[0]["id"], items(&page3)[0]["id"]);

        let by_text = v
            .audit_list_for(Some("u1"), &json!({"text":"Categoria 3"}))
            .unwrap();
        assert_eq!(by_text["total"], 1);
        assert_eq!(items(&by_text)[0]["entityId"], "c3");

        let today = chrono::Local::now().date_naive().to_string();
        let by_period = v
            .audit_list_for(Some("u1"), &json!({"from":today,"to":today,"collection":"categories"}))
            .unwrap();
        assert_eq!(by_period["total"], 7);
        let empty_period = v
            .audit_list_for(Some("u1"), &json!({"from":"1999-01-01","to":"1999-01-02"}))
            .unwrap();
        assert_eq!(empty_period["total"], 0);
        assert!(v
            .audit_list_for(Some("u1"), &json!({"from":"2026-01-02","to":"2026-01-01"}))
            .is_err());
        assert!(v.audit_list_for(Some("u1"), &json!({"from":"não-é-data"})).is_err());

        let csv = v
            .audit_csv_for(Some("u1"), &json!({"operation":"put","collection":"categories"}))
            .unwrap();
        let mut lines = csv.lines();
        assert_eq!(
            lines.next().unwrap(),
            "id,created_at,operation,collection,entity_id,user_id,before_json,after_json"
        );
        // Os JSONs com vírgulas são citados e as aspas internas escapadas.
        assert!(csv.contains("Categoria 0"));
        assert!(csv.contains("\"\"id\"\""));
        assert_eq!(csv.lines().count(), 7);
    }

    #[test]
    fn audit_before_after_is_limited_and_stays_valid_json() {
        let big = json!({"id":"big","notes":"x".repeat(MAX_JSON_BYTES * 2)});
        let serialized = limited_json(&big);
        let parsed: Value = serde_json::from_str(&serialized).unwrap();
        assert_eq!(parsed["truncated"], true);
        assert!(parsed["originalBytes"].as_u64().unwrap() > MAX_JSON_BYTES as u64);
        assert!(serialized.len() < MAX_JSON_BYTES);
        // Valor pequeno passa intacto (redigido).
        let small = limited_json(&json!({"id":"ok","pin":"123456"}));
        let parsed_small: Value = serde_json::from_str(&small).unwrap();
        assert_eq!(parsed_small["id"], "ok");
        assert_eq!(parsed_small["pin"], "[redacted]");
    }

    #[test]
    fn audit_and_ledger_require_admin_profile() {
        let (_tmp, mut v) = vault_with_users();
        // Perfil comum (adulto sem manageUsers) não lê auditoria nem o livro.
        assert!(v.audit_list_for(Some("u2"), &json!({})).is_err());
        assert!(v.audit_csv_for(Some("u2"), &json!({})).is_err());
        assert!(v.ledger_status_for(Some("u2")).is_err());
        assert!(v.ledger_rebuild_for(Some("u2")).is_err());
        // Sem perfil escolhido (com perfis cadastrados) também não.
        assert!(v.audit_list_for(None, &json!({})).is_err());
        assert!(v.ledger_status_for(None).is_err());
        // Proprietário lê tudo.
        assert!(v.audit_list_for(Some("u1"), &json!({})).is_ok());
        assert!(v.audit_csv_for(Some("u1"), &json!({})).is_ok());
        assert!(v.ledger_status_for(Some("u1")).is_ok());
        assert!(v.ledger_rebuild_for(Some("u1")).is_ok());
    }

    #[test]
    fn reads_and_simulations_do_not_audit_or_touch_ledger() {
        let (_tmp, mut v) = vault_with_users();
        v.execute_for(
            json!({"type":"put","collection":"accounts","item":{"id":"acc","initialBalance":10000,"memberId":"m1"}}),
            Some("u1"),
        )
        .unwrap();
        let (audit_before, entries_before, postings_before) = v
            .with_of_db(|db| {
                Ok((
                    db.query_row("SELECT COUNT(*) FROM audit", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())?,
                    db.query_row("SELECT COUNT(*) FROM journal_entries", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())?,
                    db.query_row("SELECT COUNT(*) FROM postings", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())?,
                ))
            })
            .unwrap();
        v.execute_for(json!({"type":"snapshot"}), Some("u1")).unwrap();
        v.execute(json!({"type":"snapshot"})).unwrap();
        v.execute(json!({"type":"simulate","parameters":{"initialAmount":100000,"monthlyContribution":10000,"months":12,"annualReturnBps":0,"annualInflationBps":0}}))
            .unwrap();
        v.execute(json!({"type":"simulate_debt","parameters":{"principal":1200000,"annualRateBps":1200,"months":12}}))
            .unwrap();
        let (audit_after, entries_after, postings_after) = v
            .with_of_db(|db| {
                Ok((
                    db.query_row("SELECT COUNT(*) FROM audit", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())?,
                    db.query_row("SELECT COUNT(*) FROM journal_entries", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())?,
                    db.query_row("SELECT COUNT(*) FROM postings", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())?,
                ))
            })
            .unwrap();
        assert_eq!(audit_after, audit_before);
        assert_eq!(entries_after, entries_before);
        assert_eq!(postings_after, postings_before);
    }

    #[test]
    fn import_undo_sync_open_finance_and_backup_are_audited() {
        let (tmp, mut v) = vault_with_users();
        v.execute_for(
            json!({"type":"put","collection":"accounts","item":{"id":"acc","initialBalance":100000,"memberId":"m1"}}),
            Some("u1"),
        )
        .unwrap();

        // Importação e reversão de lote (com autor do perfil ativo).
        let snap = v
            .execute_for(
                json!({"type":"import_batch","accountId":"acc","rows":[{"date":"2024-01-05","kind":"expense","amount":4321,"description":"Extrato"}]}),
                Some("u1"),
            )
            .unwrap();
        let batch_id = snap["importBatches"].as_array().unwrap()[0]["id"].as_str().unwrap().to_owned();
        let imported = v
            .audit_list_for(Some("u1"), &json!({"operation":"import_batch","entityId":batch_id}))
            .unwrap();
        assert_eq!(imported["total"], 1);
        assert_eq!(items(&imported)[0]["userId"], "u1");
        assert!(items(&imported)[0]["after"]["transactions"].is_array());
        v.execute_for(
            json!({"type":"undo_import","batchId":batch_id}),
            Some("u1"),
        )
        .unwrap();
        let undone = v
            .audit_list_for(Some("u1"), &json!({"operation":"undo_import","entityId":batch_id}))
            .unwrap();
        assert_eq!(undone["total"], 1);
        assert!(items(&undone)[0]["before"]["transactions"].is_array());
        assert_eq!(items(&undone)[0]["after"]["transactions"], Value::Null);

        // Sincronização entre dispositivos substitui o documento com auditoria.
        let mut synced = v.ai_document().unwrap();
        synced["accounts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"acc-sync","initialBalance":777,"memberId":"m1"}));
        v.set_audit_user(Some("u1"));
        v.replace_sync_document(&synced, "run-sync-1").unwrap();
        v.set_audit_user(None);
        let sync_audit = v
            .audit_list_for(Some("u1"), &json!({"operation":"device_sync","entityId":"run-sync-1"}))
            .unwrap();
        assert_eq!(sync_audit["total"], 1);
        assert_eq!(items(&sync_audit)[0]["userId"], "u1");
        assert!(v.ledger_status_for(Some("u1")).unwrap()["ok"] == true);

        // Transação Open Finance que altera o documento: livro + auditoria.
        v.set_audit_user(Some("u1"));
        v.open_finance_transaction(|_db, doc| {
            doc["transactions"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"of-tx","date":"2024-02-01","accountId":"acc","kind":"income","amount":9000}));
            Ok(())
        })
        .unwrap();
        v.set_audit_user(None);
        let of_audit = v
            .audit_list_for(Some("u1"), &json!({"operation":"open_finance"}))
            .unwrap();
        assert_eq!(of_audit["total"], 1);
        assert_eq!(items(&of_audit)[0]["userId"], "u1");
        assert_eq!(items(&of_audit)[0]["entityId"], "of-tx");
        assert!(v.ledger_status_for(Some("u1")).unwrap()["ok"] == true);

        // Backup é auditado no próprio cofre; a restauração, no restaurado.
        let backup_path = tmp.path().join("auditoria.patrimonio");
        v.set_audit_user(Some("u1"));
        v.backup(&backup_path).unwrap();
        let backup_audit = v
            .audit_list_for(Some("u1"), &json!({"operation":"backup"}))
            .unwrap();
        assert_eq!(backup_audit["total"], 1);
        assert_eq!(items(&backup_audit)[0]["userId"], "u1");
        v.execute_for(
            json!({"type":"put","collection":"accounts","item":{"id":"depois","initialBalance":1,"memberId":"m1"}}),
            Some("u1"),
        )
        .unwrap();
        v.set_audit_user(Some("u1"));
        v.restore(&backup_path, "senha longa 123").unwrap();
        v.set_audit_user(None);
        v.unlock("senha longa 123").unwrap();
        let restore_audit = v
            .audit_list_for(Some("u1"), &json!({"operation":"restore"}))
            .unwrap();
        assert_eq!(restore_audit["total"], 1);
        assert_eq!(items(&restore_audit)[0]["userId"], "u1");
        let doc = v.ai_document().unwrap();
        assert!(doc["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a["id"] != "depois"));
    }
}
