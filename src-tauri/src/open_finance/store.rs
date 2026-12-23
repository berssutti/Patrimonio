use super::model::*;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::{json, Value};
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, String>;
pub const DB_ERR: &str = "Falha ao acessar os dados de Open Finance.";

#[derive(Debug, Clone)]
pub struct ConnectionRow {
    pub id: String,
    pub provider: String,
    pub provider_connection_id: Option<String>,
    pub institution_id: String,
    pub institution_name: String,
    pub status: String,
    pub status_reason: Option<String>,
    pub authorization_url: Option<String>,
    pub last_synced_at: Option<String>,
    pub next_retry_at: Option<String>,
    pub retry_count: i64,
    pub last_error_code: Option<String>,
    pub last_error_message: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub auto_sync_enabled: bool,
    pub sync_interval_hours: i64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ConsentRow {
    pub id: String,
    pub connection_id: String,
    pub status: String,
    pub permissions: Vec<String>,
    pub granted_at: Option<String>,
    pub expires_at: Option<String>,
    pub revoked_at: Option<String>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ExternalTxRow {
    pub id: String,
    pub connection_id: String,
    pub external_id: String,
    pub account_external_id: String,
    pub local_account_id: Option<String>,
    pub local_transaction_id: Option<String>,
    pub fingerprint: String,
    pub snapshot: Value,
    pub status: String,
}

fn parse_permissions(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

pub fn gateway_url(db: &Connection) -> Result<String> {
    let url: Option<String> = db
        .query_row(
            "SELECT gateway_url FROM open_finance_settings WHERE id=1",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| DB_ERR.to_string())?;
    Ok(url.unwrap_or_default())
}

pub fn set_gateway_url(db: &Connection, url: &str) -> Result<()> {
    db.execute(
        "INSERT INTO open_finance_settings(id, gateway_url) VALUES(1, ?)
         ON CONFLICT(id) DO UPDATE SET gateway_url=excluded.gateway_url",
        [url],
    )
    .map_err(|_| DB_ERR.to_string())?;
    Ok(())
}

/// Atualiza o identificador remoto da conexão (para a Pluggy direta é o
/// `itemId`; `None` limpa o vínculo em reconexões de conexões revogadas ou
/// quando o item não existe mais).
pub fn set_provider_connection_id(
    db: &Connection,
    id: &str,
    provider_connection_id: Option<&str>,
) -> Result<()> {
    db.execute(
        "UPDATE open_finance_connections SET provider_connection_id=?, updated_at=? WHERE id=?",
        params![provider_connection_id, now_rfc3339(), id],
    )
    .map_err(|_| DB_ERR.to_string())?;
    Ok(())
}

const CONNECTION_SQL: &str = "
    SELECT c.id, c.provider, c.provider_connection_id, c.institution_id, c.institution_name,
           c.status, c.status_reason, c.authorization_url, c.last_synced_at, c.next_retry_at,
           c.retry_count, c.last_error_code, c.last_error_message, c.created_at, c.updated_at,
           COALESCE(p.auto_sync_enabled, 1), COALESCE(p.sync_interval_hours, 24)
    FROM open_finance_connections c
    LEFT JOIN open_finance_sync_policies p ON p.connection_id = c.id";

fn map_connection(row: &Row<'_>) -> rusqlite::Result<ConnectionRow> {
    Ok(ConnectionRow {
        id: row.get(0)?,
        provider: row.get(1)?,
        provider_connection_id: row.get(2)?,
        institution_id: row.get(3)?,
        institution_name: row.get(4)?,
        status: row.get(5)?,
        status_reason: row.get(6)?,
        authorization_url: row.get(7)?,
        last_synced_at: row.get(8)?,
        next_retry_at: row.get(9)?,
        retry_count: row.get(10)?,
        last_error_code: row.get(11)?,
        last_error_message: row.get(12)?,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
        auto_sync_enabled: row.get::<_, i64>(15)? != 0,
        sync_interval_hours: row.get(16)?,
    })
}

pub fn load_connection(db: &Connection, id: &str) -> Result<ConnectionRow> {
    db.query_row(
        &format!("{CONNECTION_SQL} WHERE c.id=?"),
        [id],
        map_connection,
    )
    .optional()
    .map_err(|_| DB_ERR.to_string())?
    .ok_or_else(|| "Conexão Open Finance não encontrada.".to_string())
}

pub fn list_connections(db: &Connection) -> Result<Vec<ConnectionRow>> {
    let mut stmt = db
        .prepare(&format!(
            "{CONNECTION_SQL} ORDER BY c.created_at DESC, c.rowid DESC"
        ))
        .map_err(|_| DB_ERR.to_string())?;
    let rows = stmt
        .query_map([], map_connection)
        .map_err(|_| DB_ERR.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|_| DB_ERR.to_string())?);
    }
    Ok(out)
}

pub fn load_consent(db: &Connection, connection_id: &str) -> Result<Option<ConsentRow>> {
    db.query_row(
        "SELECT id, connection_id, status, permissions, granted_at, expires_at, revoked_at
         FROM open_finance_consents WHERE connection_id=?",
        [connection_id],
        |row| {
            Ok(ConsentRow {
                id: row.get(0)?,
                connection_id: row.get(1)?,
                status: row.get(2)?,
                permissions: parse_permissions(&row.get::<_, String>(3)?),
                granted_at: row.get(4)?,
                expires_at: row.get(5)?,
                revoked_at: row.get(6)?,
            })
        },
    )
    .optional()
    .map_err(|_| DB_ERR.to_string())
}

pub fn insert_connection(
    db: &Connection,
    provider: &str,
    provider_connection_id: Option<&str>,
    institution_id: &str,
    institution_name: &str,
    status: &str,
    authorization_url: Option<&str>,
    consent_status: &str,
    consent_granted_at: Option<&str>,
    consent_expires_at: Option<&str>,
    permissions: &[String],
) -> Result<String> {
    let id = Uuid::new_v4().to_string();
    let now = now_rfc3339();
    db.execute(
        "INSERT INTO open_finance_connections(id, provider, provider_connection_id, institution_id, institution_name, status, authorization_url, created_at, updated_at)
         VALUES(?,?,?,?,?,?,?,?,?)",
        params![id, provider, provider_connection_id, institution_id, institution_name, status, authorization_url, now, now],
    )
    .map_err(|_| DB_ERR.to_string())?;
    db.execute(
        "INSERT INTO open_finance_consents(id, connection_id, status, permissions, granted_at, expires_at, revoked_at, created_at, updated_at)
         VALUES(?,?,?,?,?,?,?,?,?)",
        params![Uuid::new_v4().to_string(), id, consent_status, serde_json::to_string(permissions).unwrap_or_else(|_| "[]".into()), consent_granted_at, consent_expires_at, Option::<String>::None, now, now],
    )
    .map_err(|_| DB_ERR.to_string())?;
    db.execute(
        "INSERT INTO open_finance_sync_policies(connection_id, auto_sync_enabled, sync_interval_hours, updated_at) VALUES(?,1,24,?)",
        params![id, now],
    )
    .map_err(|_| DB_ERR.to_string())?;
    Ok(id)
}

pub fn update_connection_fields(
    db: &Connection,
    id: &str,
    status: Option<&str>,
    status_reason: Option<Option<&str>>,
    authorization_url: Option<Option<&str>>,
    last_synced_at: Option<Option<&str>>,
    next_retry_at: Option<Option<&str>>,
    retry_count: Option<i64>,
    last_error_code: Option<Option<&str>>,
    last_error_message: Option<Option<&str>>,
    institution_name: Option<&str>,
) -> Result<()> {
    // UPDATE simples e único: montado a partir dos campos pedidos.
    let mut sets: Vec<String> = vec!["updated_at=?".into()];
    let now = now_rfc3339();
    let mut values: Vec<Value> = vec![json!(now)];
    let push = |sets: &mut Vec<String>, values: &mut Vec<Value>, column: &str, value: &Value| {
        sets.push(format!("{column}=?"));
        values.push(value.clone());
    };
    if let Some(v) = status {
        push(&mut sets, &mut values, "status", &json!(v));
    }
    if let Some(v) = status_reason {
        push(&mut sets, &mut values, "status_reason", &json!(v));
    }
    if let Some(v) = authorization_url {
        push(&mut sets, &mut values, "authorization_url", &json!(v));
    }
    if let Some(v) = last_synced_at {
        push(&mut sets, &mut values, "last_synced_at", &json!(v));
    }
    if let Some(v) = next_retry_at {
        push(&mut sets, &mut values, "next_retry_at", &json!(v));
    }
    if let Some(v) = retry_count {
        push(&mut sets, &mut values, "retry_count", &json!(v));
    }
    if let Some(v) = last_error_code {
        push(&mut sets, &mut values, "last_error_code", &json!(v));
    }
    if let Some(v) = last_error_message {
        push(&mut sets, &mut values, "last_error_message", &json!(v));
    }
    if let Some(v) = institution_name {
        push(&mut sets, &mut values, "institution_name", &json!(v));
    }
    values.push(json!(id));
    let sql = format!(
        "UPDATE open_finance_connections SET {} WHERE id=?",
        sets.join(", ")
    );
    let text_values: Vec<String> = values
        .iter()
        .map(|v| match v {
            Value::Null => "\u{0}NULL".to_string(),
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            other => other.to_string(),
        })
        .collect();
    // rusqlite não tem bind dinâmico de Option<String> via Vec<String> com
    // NULL textual: montamos os parâmetros como `rusqlite::types::Value`.
    let params: Vec<rusqlite::types::Value> = values
        .iter()
        .map(|v| match v {
            Value::Null => rusqlite::types::Value::Null,
            Value::String(s) => rusqlite::types::Value::Text(s.clone()),
            Value::Number(n) => rusqlite::types::Value::Integer(n.as_i64().unwrap_or(0)),
            other => rusqlite::types::Value::Text(other.to_string()),
        })
        .collect();
    let _ = text_values;
    db.execute(&sql, rusqlite::params_from_iter(params))
        .map_err(|_| DB_ERR.to_string())?;
    Ok(())
}

pub fn update_consent(
    db: &Connection,
    connection_id: &str,
    status: Option<&str>,
    granted_at: Option<Option<&str>>,
    expires_at: Option<Option<&str>>,
    revoked_at: Option<Option<&str>>,
) -> Result<()> {
    let mut sets: Vec<String> = vec!["updated_at=?".into()];
    let mut values: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Text(now_rfc3339())];
    if let Some(v) = status {
        sets.push("status=?".into());
        values.push(rusqlite::types::Value::Text(v.to_string()));
    }
    if let Some(v) = granted_at {
        sets.push("granted_at=?".into());
        values.push(opt_text(v));
    }
    if let Some(v) = expires_at {
        sets.push("expires_at=?".into());
        values.push(opt_text(v));
    }
    if let Some(v) = revoked_at {
        sets.push("revoked_at=?".into());
        values.push(opt_text(v));
    }
    values.push(rusqlite::types::Value::Text(connection_id.to_string()));
    let sql = format!(
        "UPDATE open_finance_consents SET {} WHERE connection_id=?",
        sets.join(", ")
    );
    db.execute(&sql, rusqlite::params_from_iter(values))
        .map_err(|_| DB_ERR.to_string())?;
    Ok(())
}

fn opt_text(v: Option<&str>) -> rusqlite::types::Value {
    match v {
        Some(s) => rusqlite::types::Value::Text(s.to_string()),
        None => rusqlite::types::Value::Null,
    }
}

pub fn link_local_id(
    db: &Connection,
    connection_id: &str,
    kind: &str,
    external_id: &str,
) -> Result<Option<String>> {
    db.query_row(
        "SELECT local_id FROM open_finance_links WHERE connection_id=? AND kind=? AND external_id=?",
        params![connection_id, kind, external_id],
        |r| r.get(0),
    )
    .optional()
    .map_err(|_| DB_ERR.to_string())
}

pub fn link_metadata(
    db: &Connection,
    connection_id: &str,
    kind: &str,
    external_id: &str,
) -> Result<Option<Value>> {
    let raw: Option<String> = db
        .query_row(
            "SELECT metadata FROM open_finance_links WHERE connection_id=? AND kind=? AND external_id=?",
            params![connection_id, kind, external_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| DB_ERR.to_string())?;
    Ok(raw.and_then(|text| serde_json::from_str::<Value>(&text).ok()))
}

pub fn upsert_link(
    db: &Connection,
    connection_id: &str,
    kind: &str,
    external_id: &str,
    local_id: &str,
    metadata: Option<&Value>,
) -> Result<()> {
    let now = now_rfc3339();
    db.execute(
        "INSERT INTO open_finance_links(id, connection_id, kind, external_id, local_id, metadata, created_at, updated_at)
         VALUES(?,?,?,?,?,?,?,?)
         ON CONFLICT(connection_id, kind, external_id) DO UPDATE SET local_id=excluded.local_id, metadata=excluded.metadata, updated_at=excluded.updated_at",
        params![
            Uuid::new_v4().to_string(), connection_id, kind, external_id, local_id,
            metadata.map(|m| m.to_string()), now, now
        ],
    )
    .map_err(|_| DB_ERR.to_string())?;
    Ok(())
}

pub fn load_external_tx(
    db: &Connection,
    connection_id: &str,
    external_id: &str,
) -> Result<Option<ExternalTxRow>> {
    db.query_row(
        "SELECT id, connection_id, external_id, account_external_id, local_account_id, local_transaction_id, fingerprint, snapshot, status
         FROM open_finance_external_transactions WHERE connection_id=? AND external_id=?",
        params![connection_id, external_id],
        |row| {
            Ok(ExternalTxRow {
                id: row.get(0)?,
                connection_id: row.get(1)?,
                external_id: row.get(2)?,
                account_external_id: row.get(3)?,
                local_account_id: row.get(4)?,
                local_transaction_id: row.get(5)?,
                fingerprint: row.get(6)?,
                snapshot: serde_json::from_str::<Value>(&row.get::<_, String>(7)?).unwrap_or(Value::Null),
                status: row.get(8)?,
            })
        },
    )
    .optional()
    .map_err(|_| DB_ERR.to_string())
}

pub fn list_external_txs(db: &Connection, connection_id: &str) -> Result<Vec<ExternalTxRow>> {
    let mut stmt = db
        .prepare(
            "SELECT id, connection_id, external_id, account_external_id, local_account_id, local_transaction_id, fingerprint, snapshot, status
             FROM open_finance_external_transactions WHERE connection_id=? ORDER BY external_id",
        )
        .map_err(|_| DB_ERR.to_string())?;
    let rows = stmt
        .query_map([connection_id], |row| {
            Ok(ExternalTxRow {
                id: row.get(0)?,
                connection_id: row.get(1)?,
                external_id: row.get(2)?,
                account_external_id: row.get(3)?,
                local_account_id: row.get(4)?,
                local_transaction_id: row.get(5)?,
                fingerprint: row.get(6)?,
                snapshot: serde_json::from_str::<Value>(&row.get::<_, String>(7)?)
                    .unwrap_or(Value::Null),
                status: row.get(8)?,
            })
        })
        .map_err(|_| DB_ERR.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|_| DB_ERR.to_string())?);
    }
    Ok(out)
}

pub fn upsert_external_tx(
    db: &Connection,
    connection_id: &str,
    tx: &ExtTransaction,
    local_account_id: Option<&str>,
    local_transaction_id: Option<&str>,
    fingerprint: &str,
    status: &str,
    run_id: Option<&str>,
) -> Result<()> {
    let now = now_rfc3339();
    db.execute(
        "INSERT INTO open_finance_external_transactions(id, connection_id, external_id, account_external_id, local_account_id, local_transaction_id, fingerprint, snapshot, status, last_seen_run_id, created_at, updated_at)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?)
         ON CONFLICT(connection_id, external_id) DO UPDATE SET
           account_external_id=excluded.account_external_id,
           local_account_id=COALESCE(excluded.local_account_id, open_finance_external_transactions.local_account_id),
           local_transaction_id=COALESCE(excluded.local_transaction_id, open_finance_external_transactions.local_transaction_id),
           fingerprint=excluded.fingerprint, snapshot=excluded.snapshot, status=excluded.status,
           last_seen_run_id=excluded.last_seen_run_id, updated_at=excluded.updated_at",
        params![
            Uuid::new_v4().to_string(), connection_id, tx.external_id, tx.account_external_id,
            local_account_id, local_transaction_id, fingerprint,
            serde_json::to_string(tx).unwrap_or_default(), status, run_id, now, now
        ],
    )
    .map_err(|_| DB_ERR.to_string())?;
    Ok(())
}

pub fn update_external_tx_seen(
    db: &Connection,
    connection_id: &str,
    external_id: &str,
    fingerprint: Option<&str>,
    snapshot: Option<&ExtTransaction>,
    local_transaction_id: Option<&str>,
    status: Option<&str>,
    run_id: Option<&str>,
) -> Result<()> {
    let mut sets: Vec<String> = vec!["updated_at=?".into()];
    let mut values: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Text(now_rfc3339())];
    if let Some(v) = fingerprint {
        sets.push("fingerprint=?".into());
        values.push(rusqlite::types::Value::Text(v.to_string()));
    }
    if let Some(v) = snapshot {
        sets.push("snapshot=?".into());
        values.push(rusqlite::types::Value::Text(
            serde_json::to_string(v).unwrap_or_default(),
        ));
    }
    if let Some(v) = local_transaction_id {
        sets.push("local_transaction_id=?".into());
        values.push(rusqlite::types::Value::Text(v.to_string()));
    }
    if let Some(v) = status {
        sets.push("status=?".into());
        values.push(rusqlite::types::Value::Text(v.to_string()));
    }
    if let Some(v) = run_id {
        sets.push("last_seen_run_id=?".into());
        values.push(rusqlite::types::Value::Text(v.to_string()));
    }
    values.push(rusqlite::types::Value::Text(connection_id.to_string()));
    values.push(rusqlite::types::Value::Text(external_id.to_string()));
    let sql = format!(
        "UPDATE open_finance_external_transactions SET {} WHERE connection_id=? AND external_id=?",
        sets.join(", ")
    );
    db.execute(&sql, rusqlite::params_from_iter(values))
        .map_err(|_| DB_ERR.to_string())?;
    Ok(())
}

pub fn upsert_bill(
    db: &Connection,
    connection_id: &str,
    card_external_id: &str,
    bill: &Value,
) -> Result<()> {
    let bill_id = bill["externalId"]
        .as_str()
        .or(bill["id"].as_str())
        .or(bill["closingDate"].as_str())
        .unwrap_or("bill")
        .to_string();
    let amount = bill["amount"]
        .as_i64()
        .or(bill["total"].as_i64())
        .or(bill["balance"].as_i64());
    let closing = bill["closingDate"].as_str().map(str::to_string);
    let due = bill["dueDate"].as_str().map(str::to_string);
    db.execute(
        "INSERT INTO open_finance_external_bills(id, connection_id, card_external_id, bill_external_id, amount, closing_date, due_date, snapshot, updated_at)
         VALUES(?,?,?,?,?,?,?,?,?)
         ON CONFLICT(connection_id, card_external_id, bill_external_id) DO UPDATE SET amount=excluded.amount, closing_date=excluded.closing_date, due_date=excluded.due_date, snapshot=excluded.snapshot, updated_at=excluded.updated_at",
        params![Uuid::new_v4().to_string(), connection_id, card_external_id, bill_id, amount, closing, due, bill.to_string(), now_rfc3339()],
    )
    .map_err(|_| DB_ERR.to_string())?;
    Ok(())
}

pub fn list_bills(
    db: &Connection,
    connection_id: &str,
    card_external_id: &str,
) -> Result<Vec<Value>> {
    let mut stmt = db
        .prepare(
            "SELECT amount, closing_date, due_date, snapshot FROM open_finance_external_bills
             WHERE connection_id=? AND card_external_id=?",
        )
        .map_err(|_| DB_ERR.to_string())?;
    let rows = stmt
        .query_map(params![connection_id, card_external_id], |row| {
            Ok(json!({
                "amount": row.get::<_, Option<i64>>(0)?,
                "closingDate": row.get::<_, Option<String>>(1)?,
                "dueDate": row.get::<_, Option<String>>(2)?,
                "snapshot": serde_json::from_str::<Value>(&row.get::<_, String>(3)?).unwrap_or(Value::Null),
            }))
        })
        .map_err(|_| DB_ERR.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|_| DB_ERR.to_string())?);
    }
    Ok(out)
}

pub fn insert_run(
    db: &Connection,
    run_id: Option<&str>,
    connection_id: &str,
    trigger: &str,
    status: &str,
    started_at: &str,
    finished_at: Option<&str>,
    duration_ms: Option<i64>,
    counts: &RunCounts,
    error_code: Option<&str>,
    error_message: Option<&str>,
) -> Result<String> {
    let id = run_id
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    db.execute(
        "INSERT INTO open_finance_sync_runs(id, connection_id, trigger, status, started_at, finished_at, duration_ms, counts, error_code, error_message)
         VALUES(?,?,?,?,?,?,?,?,?,?)",
        params![id, connection_id, trigger, status, started_at, finished_at, duration_ms, serde_json::to_string(counts).unwrap_or_else(|_| "{}".into()), error_code, error_message],
    )
    .map_err(|_| DB_ERR.to_string())?;
    // Mantém apenas as 100 execuções mais recentes por conexão.
    db.execute(
        "DELETE FROM open_finance_sync_runs WHERE connection_id=? AND id NOT IN (
           SELECT id FROM open_finance_sync_runs WHERE connection_id=? ORDER BY started_at DESC, rowid DESC LIMIT 100)",
        params![connection_id, connection_id],
    )
    .map_err(|_| DB_ERR.to_string())?;
    Ok(id)
}

pub fn has_pending_review(
    db: &Connection,
    connection_id: &str,
    kind: &str,
    external_id: &str,
    fingerprint_after: Option<&str>,
) -> Result<bool> {
    let mut sql = "SELECT COUNT(*) FROM open_finance_reviews WHERE connection_id=? AND kind=? AND external_id=? AND status='pending'".to_string();
    let mut params: Vec<rusqlite::types::Value> = vec![
        rusqlite::types::Value::Text(connection_id.to_string()),
        rusqlite::types::Value::Text(kind.to_string()),
        rusqlite::types::Value::Text(external_id.to_string()),
    ];
    if let Some(fp) = fingerprint_after {
        sql.push_str(" AND fingerprint_after=?");
        params.push(rusqlite::types::Value::Text(fp.to_string()));
    }
    let count: i64 = db
        .query_row(&sql, rusqlite::params_from_iter(params), |r| r.get(0))
        .map_err(|_| DB_ERR.to_string())?;
    Ok(count > 0)
}

pub fn has_rejected_review(
    db: &Connection,
    connection_id: &str,
    kind: &str,
    external_id: &str,
) -> Result<bool> {
    let count: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM open_finance_reviews WHERE connection_id=? AND kind=? AND external_id=? AND status='rejected'",
            params![connection_id, kind, external_id],
            |r| r.get(0),
        )
        .map_err(|_| DB_ERR.to_string())?;
    Ok(count > 0)
}

pub fn insert_review(
    db: &Connection,
    connection_id: &str,
    kind: &str,
    external_id: &str,
    local_id: Option<&str>,
    title: &str,
    summary: &str,
    before: &Value,
    after: Option<&Value>,
    after_snapshot: Option<&Value>,
    fingerprint_after: Option<&str>,
) -> Result<Option<String>> {
    if has_pending_review(db, connection_id, kind, external_id, None)? {
        return Ok(None);
    }
    let id = Uuid::new_v4().to_string();
    db.execute(
        "INSERT INTO open_finance_reviews(id, connection_id, kind, external_id, local_id, title, summary, before_json, after_json, after_snapshot, fingerprint_after, status, created_at)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,'pending',?)",
        params![
            id, connection_id, kind, external_id, local_id, title, summary,
            before.to_string(),
            after.map(|v| v.to_string()),
            after_snapshot.map(|v| v.to_string()),
            fingerprint_after, now_rfc3339()
        ],
    )
    .map_err(|_| DB_ERR.to_string())?;
    db.execute(
        "DELETE FROM open_finance_reviews WHERE connection_id=? AND status!='pending' AND id NOT IN (
           SELECT id FROM open_finance_reviews WHERE connection_id=? ORDER BY created_at DESC, rowid DESC LIMIT 100)",
        params![connection_id, connection_id],
    )
    .map_err(|_| DB_ERR.to_string())?;
    Ok(Some(id))
}

#[derive(Debug, Clone)]
pub struct ReviewRow {
    pub id: String,
    pub connection_id: String,
    pub kind: String,
    pub external_id: String,
    pub local_id: Option<String>,
    pub title: String,
    pub summary: String,
    pub before: Value,
    pub after: Value,
    pub after_snapshot: Option<Value>,
    pub fingerprint_after: Option<String>,
    pub status: String,
    pub created_at: String,
    pub resolved_at: Option<String>,
}

fn map_review(row: &Row<'_>) -> rusqlite::Result<ReviewRow> {
    let after_raw: Option<String> = row.get(8)?;
    let after_snap_raw: Option<String> = row.get(9)?;
    Ok(ReviewRow {
        id: row.get(0)?,
        connection_id: row.get(1)?,
        kind: row.get(2)?,
        external_id: row.get(3)?,
        local_id: row.get(4)?,
        title: row.get(5)?,
        summary: row.get(6)?,
        before: serde_json::from_str::<Value>(&row.get::<_, String>(7)?).unwrap_or(Value::Null),
        after: after_raw
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or(Value::Null),
        after_snapshot: after_snap_raw
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok()),
        fingerprint_after: row.get(10)?,
        status: row.get(11)?,
        created_at: row.get(12)?,
        resolved_at: row.get(13)?,
    })
}

const REVIEW_COLUMNS: &str = "id, connection_id, kind, external_id, local_id, title, summary, before_json, after_json, after_snapshot, fingerprint_after, status, created_at, resolved_at";

pub fn load_review(db: &Connection, id: &str) -> Result<ReviewRow> {
    db.query_row(
        &format!("SELECT {REVIEW_COLUMNS} FROM open_finance_reviews WHERE id=?"),
        [id],
        map_review,
    )
    .optional()
    .map_err(|_| DB_ERR.to_string())?
    .ok_or_else(|| "Revisão não encontrada.".to_string())
}

pub fn resolve_review_row(db: &Connection, id: &str, status: &str) -> Result<()> {
    db.execute(
        "UPDATE open_finance_reviews SET status=?, resolved_at=? WHERE id=?",
        params![status, now_rfc3339(), id],
    )
    .map_err(|_| DB_ERR.to_string())?;
    Ok(())
}

pub fn count_successful_runs(db: &Connection, connection_id: &str) -> Result<i64> {
    db.query_row(
        "SELECT COUNT(*) FROM open_finance_sync_runs WHERE connection_id=? AND status IN ('success','partial')",
        [connection_id],
        |r| r.get(0),
    )
    .map_err(|_| DB_ERR.to_string())
}

pub fn set_sync_policy(
    db: &Connection,
    connection_id: &str,
    enabled: bool,
    hours: i64,
) -> Result<()> {
    db.execute(
        "INSERT INTO open_finance_sync_policies(connection_id, auto_sync_enabled, sync_interval_hours, updated_at)
         VALUES(?,?,?,?)
         ON CONFLICT(connection_id) DO UPDATE SET auto_sync_enabled=excluded.auto_sync_enabled, sync_interval_hours=excluded.sync_interval_hours, updated_at=excluded.updated_at",
        params![connection_id, if enabled { 1 } else { 0 }, hours, now_rfc3339()],
    )
    .map_err(|_| DB_ERR.to_string())?;
    db.execute(
        "UPDATE open_finance_connections SET updated_at=? WHERE id=?",
        params![now_rfc3339(), connection_id],
    )
    .map_err(|_| DB_ERR.to_string())?;
    Ok(())
}

/// Recupera conexões presas em `syncing` sem sincronização em andamento
/// neste processo (app bloqueado/fechado no meio da chamada de rede):
/// voltam para `active`, com `status_reason` limpo e o restante preservado
/// (inclusive `updated_at`). Conexões com guard ativo no runtime ficam intactas.
pub fn recover_stale_syncing(
    db: &Connection,
    active_syncing: &std::collections::HashSet<String>,
) -> Result<()> {
    let ids: Vec<String> = {
        let mut stmt = db
            .prepare("SELECT id FROM open_finance_connections WHERE status='syncing'")
            .map_err(|_| DB_ERR.to_string())?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|_| DB_ERR.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|_| DB_ERR.to_string())?);
        }
        out
    };
    for id in ids {
        if active_syncing.contains(&id) {
            continue;
        }
        db.execute(
            "UPDATE open_finance_connections SET status='active', status_reason=NULL
             WHERE id=? AND status='syncing'",
            [&id],
        )
        .map_err(|_| DB_ERR.to_string())?;
    }
    Ok(())
}

/// Marca consentimentos vencidos (detectado em `overview`/`sync`).
pub fn expire_overdue_consents(db: &Connection) -> Result<()> {
    let now = now_rfc3339();
    let expired: Vec<(String, String)> = {
        let mut stmt = db
            .prepare(
                "SELECT c.connection_id, c.expires_at FROM open_finance_consents c
                 WHERE c.status='active' AND c.expires_at IS NOT NULL AND c.expires_at<=?",
            )
            .map_err(|_| DB_ERR.to_string())?;
        let rows = stmt
            .query_map([&now], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|_| DB_ERR.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|_| DB_ERR.to_string())?);
        }
        out
    };
    for (connection_id, _expires) in expired {
        db.execute(
            "UPDATE open_finance_consents SET status='expired', updated_at=? WHERE connection_id=? AND status='active'",
            params![now, connection_id],
        )
        .map_err(|_| DB_ERR.to_string())?;
        db.execute(
            "UPDATE open_finance_connections SET status='reconnect_required', status_reason='consent_expired', last_error_code='CONSENT_EXPIRED', last_error_message='O consentimento expirou.', updated_at=?
             WHERE id=? AND status IN ('active','error')",
            params![now, connection_id],
        )
        .map_err(|_| DB_ERR.to_string())?;
    }
    Ok(())
}

fn connection_counts(db: &Connection, connection_id: &str) -> Result<ConnectionCounts> {
    let count = |sql: &str| -> Result<i64> {
        db.query_row(sql, [connection_id], |r| r.get(0))
            .map_err(|_| DB_ERR.to_string())
    };
    Ok(ConnectionCounts {
        accounts: count(
            "SELECT COUNT(*) FROM open_finance_links WHERE connection_id=? AND kind='account'",
        )?,
        cards: count(
            "SELECT COUNT(*) FROM open_finance_links WHERE connection_id=? AND kind='card'",
        )?,
        investments: count(
            "SELECT COUNT(*) FROM open_finance_links WHERE connection_id=? AND kind='investment'",
        )?,
        transactions: count(
            "SELECT COUNT(*) FROM open_finance_external_transactions WHERE connection_id=?",
        )?,
        loans: count(
            "SELECT COUNT(*) FROM open_finance_links WHERE connection_id=? AND kind='loan'",
        )?,
    })
}

pub fn connection_out(db: &Connection, row: &ConnectionRow) -> Result<ConnectionOut> {
    let consent = load_consent(db, &row.id)?.unwrap_or(ConsentRow {
        id: String::new(),
        connection_id: row.id.clone(),
        status: "pending".into(),
        permissions: vec![],
        granted_at: None,
        expires_at: None,
        revoked_at: None,
    });
    let next_auto = if row.auto_sync_enabled {
        let base = row
            .last_synced_at
            .clone()
            .unwrap_or_else(|| row.updated_at.clone());
        add_hours_rfc3339(&base, row.sync_interval_hours)
            .or_else(|| add_hours_rfc3339(&row.created_at, row.sync_interval_hours))
    } else {
        None
    };
    Ok(ConnectionOut {
        id: row.id.clone(),
        provider: row.provider.clone(),
        institution_id: row.institution_id.clone(),
        institution_name: row.institution_name.clone(),
        status: row.status.clone(),
        status_reason: row.status_reason.clone(),
        permissions: consent.permissions.clone(),
        created_at: row.created_at.clone(),
        updated_at: row.updated_at.clone(),
        last_synced_at: row.last_synced_at.clone(),
        next_retry_at: row.next_retry_at.clone(),
        retry_count: row.retry_count,
        authorization_url: row.authorization_url.clone(),
        last_error_code: row.last_error_code.clone(),
        last_error_message: row.last_error_message.clone(),
        auto_sync_enabled: row.auto_sync_enabled,
        sync_interval_hours: row.sync_interval_hours,
        next_auto_sync_at: next_auto,
        consent: ConsentOut {
            id: consent.id,
            status: consent.status,
            permissions: consent.permissions,
            granted_at: consent.granted_at,
            expires_at: consent.expires_at,
            revoked_at: consent.revoked_at,
        },
        counts: connection_counts(db, &row.id)?,
    })
}

pub fn list_runs(db: &Connection) -> Result<Vec<RunOut>> {
    let mut stmt = db
        .prepare(
            "SELECT id, connection_id, trigger, status, started_at, finished_at, duration_ms, counts, error_code, error_message
             FROM open_finance_sync_runs ORDER BY started_at DESC, rowid DESC LIMIT 100",
        )
        .map_err(|_| DB_ERR.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            let counts_raw: String = row.get(7)?;
            Ok(RunOut {
                id: row.get(0)?,
                connection_id: row.get(1)?,
                trigger: row.get(2)?,
                status: row.get(3)?,
                started_at: row.get(4)?,
                finished_at: row.get(5)?,
                duration_ms: row.get(6)?,
                counts: serde_json::from_str(&counts_raw).unwrap_or_default(),
                error_code: row.get(8)?,
                error_message: row.get(9)?,
            })
        })
        .map_err(|_| DB_ERR.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|_| DB_ERR.to_string())?);
    }
    Ok(out)
}

pub fn list_reviews(db: &Connection) -> Result<Vec<ReviewOut>> {
    let mut stmt = db
        .prepare(&format!(
            "SELECT {REVIEW_COLUMNS} FROM open_finance_reviews ORDER BY created_at DESC, rowid DESC LIMIT 100"
        ))
        .map_err(|_| DB_ERR.to_string())?;
    let rows = stmt
        .query_map([], map_review)
        .map_err(|_| DB_ERR.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let r = row.map_err(|_| DB_ERR.to_string())?;
        out.push(ReviewOut {
            id: r.id,
            connection_id: r.connection_id,
            kind: r.kind,
            external_id: r.external_id,
            local_id: r.local_id,
            title: r.title,
            summary: r.summary,
            before: r.before,
            after: r.after,
            status: r.status,
            created_at: r.created_at,
            resolved_at: r.resolved_at,
        });
    }
    Ok(out)
}
