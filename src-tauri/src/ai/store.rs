use super::protocol::ChatMessage;
use super::settings::AiSettings;
use crate::vault::Vault;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use uuid::Uuid;

fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn load_settings(vault: &Vault) -> Result<AiSettings, String> {
    vault.with_ai_db(|db| {
        let raw: Option<String> = db
            .query_row("SELECT settings FROM ai_settings WHERE id=1", [], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|_| "Falha ao ler as configurações de IA.".to_string())?;
        match raw {
            None => Ok(AiSettings::default()),
            Some(text) => serde_json::from_str::<AiSettings>(&text).map_err(|_| {
                "As configurações de IA salvas estão inválidas. Revise-as em Configurações > Inteligência artificial."
                    .to_string()
            }),
        }
    })
}

pub fn save_settings(vault: &Vault, settings: &AiSettings) -> Result<(), String> {
    vault.with_ai_db(|db| {
        db.execute(
            "INSERT INTO ai_settings(id, settings) VALUES(1, ?)
             ON CONFLICT(id) DO UPDATE SET settings=excluded.settings",
            [settings.public_value().to_string()],
        )
        .map_err(|_| "Falha ao salvar as configurações de IA.".to_string())?;
        Ok(())
    })
}

#[allow(dead_code)]
pub fn list_conversations(vault: &Vault) -> Result<Value, String> {
    list_conversations_for(vault, "")
}

pub fn list_conversations_for(vault: &Vault, scope: &str) -> Result<Value, String> {
    vault.with_ai_db(|db| {
        let mut statement = db
            .prepare(
                "SELECT c.id, c.title, c.updated_at,
                        (SELECT COUNT(*) FROM ai_messages m WHERE m.conversation_id=c.id)
                 FROM ai_conversations c WHERE c.user_id=? ORDER BY c.updated_at DESC LIMIT 100",
            )
            .map_err(|_| "Falha ao listar conversas.".to_string())?;
        let rows = statement
            .query_map([scope], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "title": row.get::<_, String>(1)?,
                    "updatedAt": row.get::<_, String>(2)?,
                    "messageCount": row.get::<_, i64>(3)?
                }))
            })
            .map_err(|_| "Falha ao listar conversas.".to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|_| "Falha ao ler conversa.".to_string())?);
        }
        Ok(Value::Array(out))
    })
}

#[allow(dead_code)]
pub fn create_conversation(vault: &Vault) -> Result<Value, String> {
    create_conversation_for(vault, "")
}

pub fn create_conversation_for(vault: &Vault, scope: &str) -> Result<Value, String> {
    vault.with_ai_db(|db| insert_conversation(db, scope))
}

fn insert_conversation(db: &Connection, scope: &str) -> Result<Value, String> {
    let id = Uuid::new_v4().to_string();
    let timestamp = now();
    db.execute(
        "INSERT INTO ai_conversations(id, title, created_at, updated_at, user_id) VALUES(?, ?, ?, ?, ?)",
        params![&id, "Nova conversa", &timestamp, &timestamp, scope],
    )
    .map_err(|_| "Falha ao criar conversa.".to_string())?;
    Ok(json!({
        "id": id,
        "title": "Nova conversa",
        "updatedAt": timestamp,
        "messageCount": 0
    }))
}

pub fn conversation_exists(db: &Connection, id: &str) -> Result<bool, String> {
    let found: Option<i64> = db
        .query_row("SELECT 1 FROM ai_conversations WHERE id=?", [id], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|_| "Falha ao consultar conversa.".to_string())?;
    Ok(found.is_some())
}

pub fn conversation_exists_for(
    db: &Connection,
    id: &str,
    scope: &str,
) -> Result<bool, String> {
    let found: Option<i64> = db
        .query_row(
            "SELECT 1 FROM ai_conversations WHERE id=? AND user_id=?",
            params![id, scope],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| "Falha ao consultar conversa.".to_string())?;
    Ok(found.is_some())
}

#[allow(dead_code)]
pub fn get_conversation(vault: &Vault, id: &str) -> Result<Value, String> {
    get_conversation_for(vault, id, "")
}

pub fn get_conversation_for(vault: &Vault, id: &str, scope: &str) -> Result<Value, String> {
    vault.with_ai_db(|db| {
        let title: Option<String> = db
            .query_row(
                "SELECT title FROM ai_conversations WHERE id=? AND user_id=?",
                params![id, scope],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| "Falha ao consultar conversa.".to_string())?;
        let Some(title) = title else {
            return Err("Conversa não encontrada.".into());
        };
        let mut statement = db
            .prepare(
                "SELECT id, role, content, meta, created_at FROM ai_messages
                 WHERE conversation_id=? ORDER BY created_at, rowid",
            )
            .map_err(|_| "Falha ao ler mensagens.".to_string())?;
        let rows = statement
            .query_map([id], |row| {
                let meta: Option<String> = row.get(3)?;
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "role": row.get::<_, String>(1)?,
                    "content": row.get::<_, String>(2)?,
                    "meta": meta.and_then(|text| serde_json::from_str::<Value>(&text).ok()),
                    "createdAt": row.get::<_, String>(4)?
                }))
            })
            .map_err(|_| "Falha ao ler mensagens.".to_string())?;
        let mut messages = Vec::new();
        for row in rows {
            messages.push(row.map_err(|_| "Falha ao ler mensagem.".to_string())?);
        }
        Ok(json!({"id": id, "title": title, "messages": messages}))
    })
}

#[allow(dead_code)]
pub fn delete_conversation(vault: &Vault, id: &str) -> Result<(), String> {
    delete_conversation_for(vault, id, "")
}

pub fn delete_conversation_for(vault: &Vault, id: &str, scope: &str) -> Result<(), String> {
    vault.with_ai_db(|db| {
        let tx = db
            .unchecked_transaction()
            .map_err(|_| "Falha ao excluir conversa.".to_string())?;
        if !conversation_exists_for(&tx, id, scope)? {
            return Err("Conversa não encontrada.".into());
        }
        tx.execute("DELETE FROM ai_tool_runs WHERE conversation_id=?", [id])
            .map_err(|_| "Falha ao excluir conversa.".to_string())?;
        tx.execute("DELETE FROM ai_messages WHERE conversation_id=?", [id])
            .map_err(|_| "Falha ao excluir conversa.".to_string())?;
        tx.execute(
            "DELETE FROM ai_conversations WHERE id=? AND user_id=?",
            params![id, scope],
        )
        .map_err(|_| "Falha ao excluir conversa.".to_string())?;
        tx.commit()
            .map_err(|_| "Falha ao excluir conversa.".to_string())?;
        Ok(())
    })
}

pub fn insert_user_message(
    db: &Connection,
    conversation_id: &str,
    text: &str,
) -> Result<Value, String> {
    let id = Uuid::new_v4().to_string();
    let timestamp = now();
    db.execute(
        "INSERT INTO ai_messages(id, conversation_id, role, content, meta, created_at)
         VALUES(?, ?, 'user', ?, NULL, ?)",
        params![&id, conversation_id, text, &timestamp],
    )
    .map_err(|_| "Falha ao salvar a mensagem.".to_string())?;
    let title: String = db
        .query_row(
            "SELECT title FROM ai_conversations WHERE id=?",
            [conversation_id],
            |row| row.get(0),
        )
        .map_err(|_| "Conversa não encontrada.".to_string())?;
    if title == "Nova conversa" {
        let clean: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let short: String = clean.chars().take(56).collect();
        let new_title = if clean.chars().count() > 56 {
            format!("{short}…")
        } else {
            short
        };
        db.execute(
            "UPDATE ai_conversations SET title=?, updated_at=? WHERE id=?",
            params![new_title, &timestamp, conversation_id],
        )
        .map_err(|_| "Falha ao atualizar conversa.".to_string())?;
    } else {
        db.execute(
            "UPDATE ai_conversations SET updated_at=? WHERE id=?",
            params![&timestamp, conversation_id],
        )
        .map_err(|_| "Falha ao atualizar conversa.".to_string())?;
    }
    Ok(json!({
        "id": id,
        "role": "user",
        "content": text,
        "createdAt": timestamp,
        "meta": null
    }))
}

#[allow(clippy::too_many_arguments)]
pub fn insert_assistant_message(
    db: &Connection,
    conversation_id: &str,
    message_id: &str,
    content: &str,
    meta: &Value,
    runs: &[(String, Value, Value)],
) -> Result<Value, String> {
    let timestamp = now();
    let tx = db
        .unchecked_transaction()
        .map_err(|_| "Falha ao salvar a resposta.".to_string())?;
    if !conversation_exists(&tx, conversation_id)? {
        return Err("A conversa foi excluída antes de a resposta ser salva.".into());
    }
    tx.execute(
        "INSERT INTO ai_messages(id, conversation_id, role, content, meta, created_at)
         VALUES(?, ?, 'assistant', ?, ?, ?)",
        params![
            message_id,
            conversation_id,
            content,
            meta.to_string(),
            &timestamp
        ],
    )
    .map_err(|_| "Falha ao salvar a resposta.".to_string())?;
    for (tool, args, result) in runs {
        tx.execute(
            "INSERT INTO ai_tool_runs(id, conversation_id, message_id, tool, args, result, created_at)
             VALUES(?, ?, ?, ?, ?, ?, ?)",
            params![
                Uuid::new_v4().to_string(),
                conversation_id,
                message_id,
                tool,
                args.to_string(),
                result.to_string(),
                &timestamp
            ],
        )
        .map_err(|_| "Falha ao salvar a evidência da ferramenta.".to_string())?;
    }
    tx.execute(
        "UPDATE ai_conversations SET updated_at=? WHERE id=?",
        params![&timestamp, conversation_id],
    )
    .map_err(|_| "Falha ao atualizar conversa.".to_string())?;
    tx.commit()
        .map_err(|_| "Falha ao salvar a resposta.".to_string())?;
    Ok(json!({
        "id": message_id,
        "role": "assistant",
        "content": content,
        "createdAt": timestamp,
        "meta": meta
    }))
}

/// Histórico textual para dar contexto ao modelo. Evidências completas ficam
/// no banco local e não são reenviadas automaticamente em turnos futuros.
pub fn history_messages(
    db: &Connection,
    conversation_id: &str,
    limit: usize,
) -> Result<Vec<ChatMessage>, String> {
    let mut statement = db
        .prepare(
            "SELECT role, content FROM ai_messages
             WHERE conversation_id=? ORDER BY created_at DESC, rowid DESC LIMIT ?",
        )
        .map_err(|_| "Falha ao ler histórico.".to_string())?;
    let rows = statement
        .query_map(params![conversation_id, limit as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|_| "Falha ao ler histórico.".to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (role, content) = row.map_err(|_| "Falha ao ler histórico.".to_string())?;
        out.push(if role == "assistant" {
            ChatMessage::assistant(content, Vec::new())
        } else {
            ChatMessage::user(content)
        });
    }
    out.reverse();
    Ok(out)
}

#[allow(dead_code)]
pub fn save_user_turn(vault: &Vault, conversation_id: &str, text: &str) -> Result<Value, String> {
    save_user_turn_for(vault, conversation_id, text, "")
}

pub fn save_user_turn_for(
    vault: &Vault,
    conversation_id: &str,
    text: &str,
    scope: &str,
) -> Result<Value, String> {
    vault.with_ai_db(|db| {
        if !conversation_exists_for(db, conversation_id, scope)? {
            return Err("Conversa não encontrada.".into());
        }
        insert_user_message(db, conversation_id, text)
    })
}

pub fn finish_assistant_turn(
    vault: &Vault,
    conversation_id: &str,
    content: &str,
    meta: &Value,
    runs: &[(String, Value, Value)],
) -> Result<Value, String> {
    vault.with_ai_db(|db| {
        let message_id = Uuid::new_v4().to_string();
        insert_assistant_message(db, conversation_id, &message_id, content, meta, runs)
    })
}

fn ai_table_exists(db: &Connection, name: &str) -> bool {
    db.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?",
        [name],
        |row| row.get::<_, i64>(0),
    )
    .map(|count| count > 0)
    .unwrap_or(false)
}

pub fn current_month() -> String {
    Utc::now().format("%Y-%m").to_string()
}

fn limit_micros(limit_usd: f64) -> i64 {
    if limit_usd.is_finite() && limit_usd > 0.0 {
        (limit_usd * 1_000_000.0).round() as i64
    } else {
        0
    }
}

/// Resumo de um mês (`YYYY-MM`): tokens, custo estimado, limite e bloqueio.
/// Tolerante a banco ainda sem `ai_usage` (pré-migração): devolve zeros.
pub fn monthly_summary_for_month(vault: &Vault, settings: &AiSettings, month: &str) -> Value {
    let zero = || {
        json!({
            "month": month,
            "calls": 0,
            "inputTokens": 0,
            "outputTokens": 0,
            "costUsdMicros": 0,
            "costUsd": 0.0,
            "estimatedCalls": 0,
            "limitUsd": settings.monthly_limit_usd,
            "blocked": false
        })
    };
    let result = vault.with_ai_db(|db| -> Result<Value, String> {
        if !ai_table_exists(db, "ai_usage") {
            return Ok(zero());
        }
        let row = db
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0), \
                        COALESCE(SUM(cost_usd_micros), 0), COALESCE(SUM(estimated), 0) \
                 FROM ai_usage WHERE month=?",
                [month],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, i64>(4)?,
                    ))
                },
            )
            .map_err(|_| "Falha ao ler o consumo de IA.".to_string())?;
        let limit = limit_micros(settings.monthly_limit_usd);
        Ok(json!({
            "month": month,
            "calls": row.0,
            "inputTokens": row.1,
            "outputTokens": row.2,
            "costUsdMicros": row.3,
            "costUsd": super::usage::micros_to_usd(row.3),
            "estimatedCalls": row.4,
            "limitUsd": settings.monthly_limit_usd,
            "blocked": limit > 0 && row.3 > 0 && row.3 >= limit
        }))
    });
    result.unwrap_or_else(|_| zero())
}

pub fn monthly_summary(vault: &Vault, settings: &AiSettings) -> Value {
    monthly_summary_for_month(vault, settings, &current_month())
}

/// Bloqueia uma nova chamada quando o consumo estimado do mês corrente já
/// atingiu `monthlyLimitUsd` (0 = sem limite). A mensagem indica como
/// aumentar o limite; a virada do mês zera o total (outro `month`).
pub fn ensure_within_monthly_limit(vault: &Vault, settings: &AiSettings) -> Result<(), String> {
    if settings.monthly_limit_usd <= 0.0 {
        return Ok(());
    }
    let summary = monthly_summary(vault, settings);
    if summary["blocked"].as_bool().unwrap_or(false) {
        return Err(format!(
            "Limite mensal de IA atingido: consumo estimado de USD {:.6} em {} (limite de USD {}). Aumente o limite mensal em Configurações > Inteligência artificial para continuar.",
            summary["costUsd"].as_f64().unwrap_or(0.0),
            summary["month"].as_str().unwrap_or(""),
            settings.monthly_limit_usd
        ));
    }
    Ok(())
}

/// Grava uma chamada concluída em `ai_usage`, numa transação única.
pub fn record_usage(vault: &Vault, record: &super::usage::UsageRecord) -> Result<(), String> {
    if record.created_at.len() < 7 {
        return Err("Registro de uso de IA sem data válida.".into());
    }
    let month = &record.created_at[..7];
    vault.with_ai_db(|db| {
        let tx = db
            .unchecked_transaction()
            .map_err(|_| "Falha ao registrar o uso de IA.".to_string())?;
        tx.execute(
            "INSERT INTO ai_usage(id, created_at, month, provider, protocol, model, activity, \
             input_tokens, output_tokens, cost_usd_micros, estimated, price_known, conversation_id, user_id) \
             VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                Uuid::new_v4().to_string(),
                record.created_at,
                month,
                record.provider,
                record.protocol,
                record.model,
                record.activity,
                record.input_tokens,
                record.output_tokens,
                record.cost_usd_micros,
                record.estimated as i64,
                record.price_known as i64,
                record.conversation_id,
                record.user_id,
            ],
        )
        .map_err(|_| "Falha ao registrar o uso de IA.".to_string())?;
        tx.commit()
            .map_err(|_| "Falha ao registrar o uso de IA.".to_string())?;
        Ok(())
    })
}

/// Relatório proativo da 6B (fundação 6A): inserção deduplicada por
/// (usuário, tipo, período) numa transação única; devolve o id (novo ou o
/// já existente para o mesmo período). Consumido pela 6B.
#[allow(dead_code)]
pub struct ReportRecord {
    pub report_type: String,
    pub period: String,
    pub content: String,
    pub evidence: Value,
    pub user_id: String,
}

#[allow(dead_code)]
pub fn insert_report(vault: &Vault, report: &ReportRecord) -> Result<String, String> {
    vault.with_ai_db(|db| {
        let tx = db
            .unchecked_transaction()
            .map_err(|_| "Falha ao salvar o relatório.".to_string())?;
        let id = Uuid::new_v4().to_string();
        let timestamp = now();
        tx.execute(
            "INSERT INTO ai_reports(id, type, period, content, evidence_json, created_at, read_at, user_id) \
             VALUES(?, ?, ?, ?, ?, ?, NULL, ?) \
             ON CONFLICT(user_id, type, period) DO NOTHING",
            params![
                &id,
                report.report_type,
                report.period,
                report.content,
                report.evidence.to_string(),
                &timestamp,
                report.user_id,
            ],
        )
        .map_err(|_| "Falha ao salvar o relatório.".to_string())?;
        let found: String = tx
            .query_row(
                "SELECT id FROM ai_reports WHERE user_id=? AND type=? AND period=?",
                params![report.user_id, report.report_type, report.period],
                |row| row.get(0),
            )
            .map_err(|_| "Falha ao salvar o relatório.".to_string())?;
        tx.commit()
            .map_err(|_| "Falha ao salvar o relatório.".to_string())?;
        Ok(found)
    })
}

#[allow(dead_code)]
pub fn list_reports(vault: &Vault, user_id: &str, unread_only: bool) -> Result<Value, String> {
    vault.with_ai_db(|db| {
        let sql = if unread_only {
            "SELECT id, type, period, content, evidence_json, created_at, read_at FROM ai_reports \
             WHERE user_id=? AND read_at IS NULL ORDER BY created_at DESC, rowid DESC"
        } else {
            "SELECT id, type, period, content, evidence_json, created_at, read_at FROM ai_reports \
             WHERE user_id=? ORDER BY created_at DESC, rowid DESC"
        };
        let mut statement = db
            .prepare(sql)
            .map_err(|_| "Falha ao listar relatórios.".to_string())?;
        let rows = statement
            .query_map([user_id], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "type": row.get::<_, String>(1)?,
                    "period": row.get::<_, String>(2)?,
                    "content": row.get::<_, String>(3)?,
                    "evidence": serde_json::from_str::<Value>(&row.get::<_, String>(4)?).unwrap_or(Value::Array(vec![])),
                    "createdAt": row.get::<_, String>(5)?,
                    "readAt": row.get::<_, Option<String>>(6)?
                }))
            })
            .map_err(|_| "Falha ao listar relatórios.".to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|_| "Falha ao ler relatório.".to_string())?);
        }
        Ok(Value::Array(out))
    })
}

#[allow(dead_code)]
pub fn mark_report_read(vault: &Vault, id: &str, user_id: &str) -> Result<bool, String> {
    vault.with_ai_db(|db| {
        let changed = db
            .execute(
                "UPDATE ai_reports SET read_at=? WHERE id=? AND user_id=? AND read_at IS NULL",
                params![now(), id, user_id],
            )
            .map_err(|_| "Falha ao marcar relatório como lido.".to_string())?;
        Ok(changed > 0)
    })
}

/// Um relatório do escopo informado (6B); `None` quando não existe ou
/// pertence a outro perfil — o chamador não distingue os dois casos.
pub fn get_report(vault: &Vault, id: &str, user_id: &str) -> Result<Option<Value>, String> {
    vault.with_ai_db(|db| {
        let row = db
            .query_row(
                "SELECT id, type, period, content, evidence_json, created_at, read_at \
                 FROM ai_reports WHERE id=? AND user_id=?",
                params![id, user_id],
                |row| {
                    Ok(json!({
                        "id": row.get::<_, String>(0)?,
                        "type": row.get::<_, String>(1)?,
                        "period": row.get::<_, String>(2)?,
                        "content": row.get::<_, String>(3)?,
                        "evidence": serde_json::from_str::<Value>(&row.get::<_, String>(4)?).unwrap_or(Value::Array(vec![])),
                        "createdAt": row.get::<_, String>(5)?,
                        "readAt": row.get::<_, Option<String>>(6)?
                    }))
                },
            )
            .optional()
            .map_err(|_| "Falha ao ler o relatório.".to_string())?;
        Ok(row)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_vault() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::new(dir.path().join("profile")).unwrap();
        vault.create("Família Teste", "senha longa 123").unwrap();
        (dir, vault)
    }

    #[test]
    fn conversations_are_scoped_by_user_id() {
        let (_dir, vault) = test_vault();
        let legacy = create_conversation(&vault).unwrap();
        let c1 = create_conversation_for(&vault, "u1").unwrap();
        let c2 = create_conversation_for(&vault, "u2").unwrap();
        let legacy_id = legacy["id"].as_str().unwrap();
        let id1 = c1["id"].as_str().unwrap();
        let id2 = c2["id"].as_str().unwrap();

        let list1 = list_conversations_for(&vault, "u1").unwrap();
        assert_eq!(list1.as_array().unwrap().len(), 1);
        assert_eq!(list1[0]["id"], id1);
        let list2 = list_conversations_for(&vault, "u2").unwrap();
        assert_eq!(list2.as_array().unwrap().len(), 1);
        assert_eq!(list2[0]["id"], id2);
        let list_legacy = list_conversations(&vault).unwrap();
        assert_eq!(list_legacy.as_array().unwrap().len(), 1);
        assert_eq!(list_legacy[0]["id"], legacy_id);

        assert!(get_conversation_for(&vault, id1, "u1").is_ok());
        let err = get_conversation_for(&vault, id1, "u2").unwrap_err();
        assert!(err.contains("Conversa não encontrada"), "{err}");
        assert!(get_conversation(&vault, id1).is_err());
        assert!(get_conversation(&vault, legacy_id).is_ok());

        // Excluir no escopo errado não apaga a conversa do dono.
        assert!(delete_conversation_for(&vault, id1, "u2").is_err());
        assert!(get_conversation_for(&vault, id1, "u1").is_ok());
        delete_conversation_for(&vault, id1, "u1").unwrap();
        assert!(get_conversation_for(&vault, id1, "u1").is_err());

        delete_conversation(&vault, legacy_id).unwrap();
        assert!(get_conversation(&vault, legacy_id).is_err());
    }

    fn usage_record(created_at: &str, cost_micros: i64) -> super::super::usage::UsageRecord {
        super::super::usage::UsageRecord {
            created_at: created_at.to_string(),
            provider: "openai".into(),
            protocol: "openai".into(),
            model: "gpt-4.1-mini".into(),
            activity: "chat_simple".into(),
            input_tokens: 1000,
            output_tokens: 500,
            cost_usd_micros: cost_micros,
            estimated: false,
            price_known: true,
            conversation_id: Some("c1".into()),
            user_id: "u1".into(),
        }
    }

    #[test]
    fn monthly_usage_sums_per_month_and_blocks_at_limit() {
        let (_dir, vault) = test_vault();
        let mut settings = AiSettings::default();
        settings.monthly_limit_usd = 1.0;
        record_usage(&vault, &usage_record("2026-01-15T10:00:00.000Z", 600_000)).unwrap();
        record_usage(&vault, &usage_record("2026-01-20T10:00:00.000Z", 300_000)).unwrap();
        record_usage(&vault, &usage_record("2026-02-01T10:00:00.000Z", 5_000_000)).unwrap();

        let january = monthly_summary_for_month(&vault, &settings, "2026-01");
        assert_eq!(january["calls"], 2);
        assert_eq!(january["inputTokens"], 2000);
        assert_eq!(january["outputTokens"], 1000);
        assert_eq!(january["costUsdMicros"], 900_000);
        assert_eq!(january["costUsd"], 0.9);
        assert_eq!(january["blocked"], false);

        // Fevereiro já estourou o limite de USD 1,00 sozinho.
        let february = monthly_summary_for_month(&vault, &settings, "2026-02");
        assert_eq!(february["blocked"], true);

        // Limite 0 = sem limite.
        settings.monthly_limit_usd = 0.0;
        assert_eq!(
            monthly_summary_for_month(&vault, &settings, "2026-02")["blocked"],
            false
        );
        assert!(ensure_within_monthly_limit(&vault, &settings).is_ok());

        // Com limite e consumo do mês corrente estourado, bloqueia com a
        // orientação de aumentar o limite (reset natural pela virada de mês
        // é a troca de `month` já conferida acima).
        settings.monthly_limit_usd = 0.000_001;
        // Garante pelo menos 1 micro no mês corrente.
        let this_month = format!("{}-15T10:00:00.000Z", current_month());
        record_usage(&vault, &usage_record(&this_month, 10)).unwrap();
        let error = ensure_within_monthly_limit(&vault, &settings).unwrap_err();
        assert!(error.contains("Limite mensal de IA atingido"), "{error}");
        assert!(error.contains("Aumente o limite mensal"), "{error}");
    }

    #[test]
    fn reports_are_deduplicated_and_marked_read_per_user() {
        let (_dir, vault) = test_vault();
        let report = ReportRecord {
            report_type: "monthly_review".into(),
            period: "2026-01".into(),
            content: "Revisão de janeiro".into(),
            evidence: json!([{"kind": "budget", "id": "b1"}]),
            user_id: "u1".into(),
        };
        let first = insert_report(&vault, &report).unwrap();
        // Mesmo (usuário, tipo, período) não duplica.
        let again = insert_report(&vault, &report).unwrap();
        assert_eq!(first, again);
        let other_user = ReportRecord {
            user_id: "u2".into(),
            ..ReportRecord {
                report_type: report.report_type.clone(),
                period: report.period.clone(),
                content: report.content.clone(),
                evidence: report.evidence.clone(),
                user_id: "u1".into(),
            }
        };
        let other_id = insert_report(&vault, &other_user).unwrap();
        assert_ne!(first, other_id);

        let mine = list_reports(&vault, "u1", false).unwrap();
        assert_eq!(mine.as_array().unwrap().len(), 1);
        assert_eq!(mine[0]["evidence"][0]["kind"], "budget");
        assert!(mine[0]["readAt"].is_null());

        // Outro usuário não marca como lido.
        assert!(!mark_report_read(&vault, &first, "u2").unwrap());
        assert!(mark_report_read(&vault, &first, "u1").unwrap());
        assert_eq!(list_reports(&vault, "u1", true).unwrap().as_array().unwrap().len(), 0);
        assert_eq!(list_reports(&vault, "u2", true).unwrap().as_array().unwrap().len(), 1);
        // Marcar de novo é idempotente (read_at já preenchido).
        assert!(!mark_report_read(&vault, &first, "u1").unwrap());
    }
}
