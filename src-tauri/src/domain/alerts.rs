//! Fase 8B (PLANO-LACUNAS 8.3): alertas determinísticos persistidos.
//!
//! Desenho (decisão registrada no checklist da fase): a coleção `alerts`
//! do documento guarda **somente o estado** de cada alerta (lido/dispensado
//! e datas), nunca a lista completa — as condições são recalculadas a cada
//! snapshot sobre a visão já redigida do perfil ativo (`diagnosis::enrich`
//! gera diagnóstico/orçamento/metas/faturas; o cofre anexa falha de
//! sincronização e relatórios proativos não lidos). O snapshot mescla
//! condição + estado persistido por **chave estável** (`id`): a mesma
//! condição sempre gera o mesmo id, então ler/dispensar nunca duplica e
//! uma condição nova (outro mês, outra fatura, nova falha com outro
//! timestamp, outro relatório) é um alerta novo.
//!
//! Consequências intencionais:
//! - Leituras/snapshots **não** escrevem o documento nem a auditoria: um
//!   alerta não lido é sintetizado com `status: "unread"` e
//!   `firstSeenAt: null` até a primeira ação de estado gravá-lo.
//! - O estado é **da família** (documento compartilhado, sincronizado e
//!   com backup como as demais coleções): marcar lido/dispensar num
//!   perfil vale para os demais, mas a *visibilidade* de cada alerta
//!   segue módulo/recurso do perfil — condição calculada sobre dado
//!   negado nem é gerada, e o registro persistido é filtrado na redação
//!   por módulo/entidade visível.
//! - Ações de estado (`alert_read`/`alert_dismiss`/`alert_reopen`) passam
//!   pelo fluxo normal do cofre (autorização em `family.rs`, auditoria na
//!   mesma transação, livro inalterado porque alertas não afetam saldos)
//!   e validam que a condição existe na visão do perfil antes de gravar —
//!   alerta de recurso invisível é indistinguível de inexistente.
//! - `put`/`delete` genéricos sobre `alerts` são recusados no domínio:
//!   estado só muda pelas ações dedicadas.

use super::{array, id};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(super) const MAX_ALERT_RECORDS: usize = 1000;
pub(super) const MAX_ID_CHARS: usize = 200;
pub(super) const MAX_TEXT_CHARS: usize = 500;

pub(super) const STATUSES: &[&str] = &["unread", "read", "dismissed"];
pub(super) const KINDS: &[&str] = &[
    "diagnosis",
    "budget_over",
    "goal_attention",
    "invoice_open",
    "sync_failure",
    "report_new",
    "backup_missing",
];
pub(super) const SEVERITIES: &[&str] = &["critical", "warning"];

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn clean(text: &str, max: usize) -> String {
    let joined: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(max).collect()
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Entidade de origem normalizada de uma condição (para navegação e para
/// a redação por recurso). Campos legados (`dimensionId` etc.) prevalecem
/// quando já vêm preenchidos pelo gerador.
pub(super) fn entity_of(alert: &Value) -> (String, String) {
    let kind = s(alert, "kind").to_owned();
    let explicit_kind = s(alert, "entityKind");
    let explicit_id = s(alert, "entityId");
    if !explicit_kind.is_empty() && (!explicit_id.is_empty() || explicit_kind == "invoice") {
        return (explicit_kind.to_owned(), explicit_id.to_owned());
    }
    let (k, legacy) = match kind.as_str() {
        "diagnosis" => ("dimension", s(alert, "dimensionId")),
        "budget_over" => ("budget", s(alert, "budgetId")),
        "goal_attention" => ("goal", s(alert, "goalId")),
        "invoice_open" => ("invoice", s(alert, "invoiceKey")),
        "sync_failure" => ("sync", ""),
        "report_new" => ("ai_report", s(alert, "reportId")),
        "backup_missing" => ("backup", ""),
        _ => ("alert", ""),
    };
    let entity_id = if !legacy.is_empty() {
        legacy.to_owned()
    } else if kind == "budget_over" {
        s(alert, "categoryId").to_owned()
    } else if kind == "invoice_open" {
        alert["invoiceKeys"]
            .as_array()
            .and_then(|keys| keys.first())
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    } else if kind == "report_new" {
        s(alert, "id").trim_start_matches("report:").to_owned()
    } else {
        String::new()
    };
    (k.to_owned(), entity_id)
}

/// Aplica o estado persistido (mesma chave estável) a uma condição
/// recém-calculada. Registro ausente ou malformado (ex.: mesclado de outro
/// dispositivo) degrada para `unread`, nunca derruba o snapshot.
pub(crate) fn apply_persisted(alert: &mut Value, persisted: &[Value]) {
    let alert_id = s(alert, "id").to_owned();
    let record = persisted.iter().find(|r| {
        id(r) == alert_id || s(r, "key") == alert_id
    });
    let status = record
        .and_then(|r| r["status"].as_str())
        .filter(|st| STATUSES.contains(st))
        .unwrap_or("unread")
        .to_owned();
    let text_of = |key: &str| -> Value {
        record
            .and_then(|r| r[key].as_str())
            .filter(|v| !v.is_empty())
            .map(|v| json!(v.to_owned()))
            .unwrap_or(Value::Null)
    };
    let (entity_kind, entity_id) = entity_of(alert);
    if let Some(obj) = alert.as_object_mut() {
        obj.insert("key".into(), json!(alert_id));
        obj.insert("status".into(), json!(status));
        obj.insert("entityKind".into(), json!(entity_kind));
        obj.insert("entityId".into(), json!(entity_id));
        obj.insert("firstSeenAt".into(), {
            let v = text_of("firstSeenAt");
            if v.is_null() { text_of("createdAt") } else { v }
        });
        obj.insert("readAt".into(), text_of("readAt"));
        obj.insert("dismissedAt".into(), text_of("dismissedAt"));
        obj.insert("createdAt".into(), text_of("createdAt"));
        obj.insert("updatedAt".into(), text_of("updatedAt"));
    }
}

fn severity_rank(alert: &Value) -> i32 {
    if s(alert, "severity") == "critical" { 0 } else { 1 }
}

fn status_rank(alert: &Value) -> i32 {
    match s(alert, "status") {
        "unread" => 0,
        "read" => 1,
        _ => 2,
    }
}

/// Reconstrói `alerts` (todas as condições atuais), `dashboardAlerts`
/// (somente as não dispensadas — compatibilidade com o card e com a
/// ferramenta de IA) e `alertSummary` a partir da lista unificada.
pub(crate) fn rebuild(result: &mut Value) {
    let mut deduped: BTreeMap<String, Value> = BTreeMap::new();
    for alert in result["alerts"].as_array().cloned().unwrap_or_default() {
        let key = s(&alert, "id").to_owned();
        if !key.is_empty() {
            deduped.entry(key).or_insert(alert);
        }
    }
    let mut all: Vec<Value> = deduped.into_values().collect();
    all.sort_by(|a, b| {
        severity_rank(a)
            .cmp(&severity_rank(b))
            .then_with(|| status_rank(a).cmp(&status_rank(b)))
            .then_with(|| s(a, "id").cmp(s(b, "id")))
    });
    let count = |pred: &dyn Fn(&Value) -> bool| all.iter().filter(|a| pred(a)).count();
    let summary = json!({
        "total": all.len(),
        "unread": count(&|a| s(a, "status") == "unread"),
        "read": count(&|a| s(a, "status") == "read"),
        "dismissed": count(&|a| s(a, "status") == "dismissed"),
        "critical": count(&|a| s(a, "severity") == "critical"),
        "warning": count(&|a| s(a, "severity") == "warning"),
        "activeUnreadCritical": count(&|a| {
            s(a, "status") == "unread" && s(a, "severity") == "critical"
        }),
    });
    let active: Vec<Value> = all
        .iter()
        .filter(|a| s(a, "status") != "dismissed")
        .cloned()
        .collect();
    result["alerts"] = json!(all);
    result["dashboardAlerts"] = json!(active);
    result["alertSummary"] = summary;
}

/// Mescla as condições geradas pelo diagnóstico com o estado persistido
/// e publica as três visões do snapshot. Chamado ao fim de
/// `snapshot_core`, sobre o estado já redigido pelo perfil.
pub(super) fn enrich(state: &Value, result: &mut Value) {
    let persisted: Vec<Value> = array(state, "alerts").to_vec();
    let mut conditions = result["dashboardAlerts"].as_array().cloned().unwrap_or_default();
    for condition in conditions.iter_mut() {
        apply_persisted(condition, &persisted);
    }
    result["alerts"] = json!(conditions);
    rebuild(result);
}

/// Valida/normaliza um registro persistido de alerta (usado pelas ações
/// de estado; registros vindos de merge tolerante são lidos defensivamente
/// em [`apply_persisted`]).
pub(super) fn normalize_record(item: &mut Value) -> Result<(), String> {
    if !item.is_object() {
        return Err("Alerta inválido".into());
    }
    let alert_id = clean(s(item, "id"), MAX_ID_CHARS);
    if alert_id.is_empty() {
        return Err("Alerta sem identificador".into());
    }
    item["id"] = json!(alert_id.clone());
    item["key"] = json!(alert_id);
    let kind = s(item, "kind").to_owned();
    if !KINDS.contains(&kind.as_str()) {
        return Err("Tipo de alerta inválido".into());
    }
    let severity = s(item, "severity").to_owned();
    if !SEVERITIES.contains(&severity.as_str()) {
        return Err("Severidade de alerta inválida".into());
    }
    let status = s(item, "status").to_owned();
    if !STATUSES.contains(&status.as_str()) {
        return Err("Estado do alerta inválido".into());
    }
    for field in ["title", "message"] {
        let value = clean(s(item, field), MAX_TEXT_CHARS);
        if value.is_empty() {
            return Err("Alerta sem título/mensagem".into());
        }
        item[field] = json!(value);
    }
    let (entity_kind, entity_id) = entity_of(item);
    item["entityKind"] = json!(clean(&entity_kind, 60));
    item["entityId"] = json!(clean(&entity_id, MAX_ID_CHARS));
    for field in ["readAt", "dismissedAt", "firstSeenAt", "createdAt"] {
        if item[field].is_null() {
            if let Some(obj) = item.as_object_mut() {
                obj.remove(field);
            }
        }
    }
    Ok(())
}

/// Grava (upsert por chave estável) o novo estado de um alerta no
/// documento. Só toca a coleção `alerts`: saldos, lançamentos e livro não
/// mudam. Preserva `createdAt`/`firstSeenAt` do primeiro registro.
pub(super) fn set_status(
    state: &mut Value,
    condition: &Value,
    status: &str,
    device_id: Option<&str>,
) -> Result<(), String> {
    let alert_id = s(condition, "id").to_owned();
    if alert_id.is_empty() {
        return Err("Alerta não encontrado".into());
    }
    let now = now();
    let existing: Option<Value> = array(state, "alerts")
        .iter()
        .find(|r| id(r) == alert_id || s(r, "key") == alert_id)
        .cloned();
    let mut record = json!({
        "id": alert_id,
        "kind": s(condition, "kind"),
        "severity": s(condition, "severity"),
        "title": s(condition, "title"),
        "message": s(condition, "message"),
        "entityKind": "",
        "entityId": "",
        "status": status,
        "updatedAt": now,
    });
    if let Some(device) = device_id.filter(|d| !d.is_empty()) {
        record["updatedBy"] = json!(device.to_owned());
    }
    let carry = |record: &mut Value, key: &str, value: &Value| {
        if !value.is_null() {
            record[key] = value.clone();
        }
    };
    if let Some(old) = &existing {
        carry(&mut record, "createdAt", &old["createdAt"]);
        carry(&mut record, "firstSeenAt", &old["firstSeenAt"]);
        carry(&mut record, "readAt", &old["readAt"]);
        carry(&mut record, "dismissedAt", &old["dismissedAt"]);
    }
    if record["createdAt"].is_null() {
        record["createdAt"] = json!(now.clone());
    }
    if record["firstSeenAt"].is_null() {
        record["firstSeenAt"] = json!(now.clone());
    }
    match status {
        "read" => {
            record["readAt"] = json!(now.clone());
            if let Some(obj) = record.as_object_mut() {
                obj.remove("dismissedAt");
            }
        }
        "dismissed" => {
            record["dismissedAt"] = json!(now.clone());
        }
        "unread" => {
            if let Some(obj) = record.as_object_mut() {
                obj.remove("readAt");
                obj.remove("dismissedAt");
            }
        }
        _ => return Err("Estado do alerta inválido".into()),
    }
    normalize_record(&mut record)?;
    let items = state["alerts"].as_array_mut().ok_or("Coleção de alertas inválida")?;
    if let Some(index) = items.iter().position(|r| id(r) == alert_id) {
        items[index] = record;
    } else {
        if items.len() >= MAX_ALERT_RECORDS {
            // Teto de segurança: libera espaço dos dispensados mais antigos
            // (condição resolvida); sem dispensado, libera os mais antigos.
            let mut removable: Vec<usize> = items
                .iter()
                .enumerate()
                .filter(|(_, r)| s(r, "status") == "dismissed")
                .map(|(i, _)| i)
                .collect();
            if removable.is_empty() {
                removable = (0..items.len()).collect();
            }
            removable.sort_by_key(|&i| s(&items[i], "updatedAt").to_owned());
            let excess = items.len() + 1 - MAX_ALERT_RECORDS;
            let drop: std::collections::HashSet<usize> =
                removable.into_iter().take(excess).collect();
            let mut kept: Vec<Value> = items
                .iter()
                .enumerate()
                .filter(|(i, _)| !drop.contains(i))
                .map(|(_, v)| v.clone())
                .collect();
            kept.push(record);
            *items = kept;
        } else {
            items.push(record);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::execute;

    fn put(state: &mut Value, collection: &str, item: Value) -> Result<Value, String> {
        execute(state, json!({"type": "put", "collection": collection, "item": item}))
    }

    fn state_with_low_liquidity() -> Value {
        let mut state = json!({});
        put(&mut state, "accounts", json!({"id":"a","initialBalance":1000,"currency":"BRL","name":"Conta"})).unwrap();
        put(&mut state, "categories", json!({"id":"inc","kind":"income","name":"Salário"})).unwrap();
        put(&mut state, "categories", json!({"id":"exp","kind":"expense","name":"Despesa"})).unwrap();
        let today = chrono::Local::now().date_naive();
        for months_ago in [3_i64, 2, 1] {
            let d = today
                .checked_sub_months(chrono::Months::new(months_ago as u32))
                .unwrap();
            let date = d.format("%Y-%m-05").to_string();
            put(&mut state, "transactions", json!({"id":format!("inc{months_ago}"),"kind":"income","accountId":"a","amount":100000,"date":date,"description":"Salário","status":"realized","categoryId":"inc"})).unwrap();
            put(&mut state, "transactions", json!({"id":format!("exp{months_ago}"),"kind":"expense","accountId":"a","amount":90000,"date":date,"description":"Mercado","status":"realized","categoryId":"exp"})).unwrap();
        }
        state
    }

    fn alerts_of(state: &Value) -> Vec<Value> {
        let snap = execute(&mut state.clone(), json!({"type": "snapshot"})).unwrap();
        snap["alerts"].as_array().cloned().unwrap_or_default()
    }

    #[test]
    fn generates_diagnosis_alert_unread_without_persisting() {
        let mut state = state_with_low_liquidity();
        let before = state.clone();
        let snap = execute(&mut state, json!({"type": "snapshot"})).unwrap();
        assert_eq!(state, before, "snapshot não grava o documento");
        let alerts = snap["alerts"].as_array().unwrap();
        assert!(!alerts.is_empty(), "liquidez baixa deve alertar: {snap}");
        let diagnosis = alerts.iter().find(|a| a["kind"] == "diagnosis").expect("diagnosis");
        assert_eq!(diagnosis["status"], "unread");
        assert_eq!(diagnosis["key"], diagnosis["id"]);
        assert!(diagnosis["entityKind"].as_str().is_some());
        assert!(snap["alertSummary"]["unread"].as_i64().unwrap_or(0) >= 1);
    }

    #[test]
    fn mark_read_persists_single_record_and_dedupes() {
        let mut state = state_with_low_liquidity();
        let snap = execute(&mut state.clone(), json!({"type": "snapshot"})).unwrap();
        let alert = snap["alerts"][0].clone();
        let snap = execute(&mut state, json!({"type": "alert_read", "alert": alert})).unwrap();
        assert_eq!(state["alerts"].as_array().unwrap().len(), 1);
        let found = snap["alerts"].as_array().unwrap().iter()
            .find(|a| a["id"] == alert["id"]).unwrap();
        assert_eq!(found["status"], "read");
        assert!(found["readAt"].as_str().is_some());
        assert!(found["firstSeenAt"].as_str().is_some());
        // Reação idempotente: continua um único registro.
        execute(&mut state, json!({"type": "alert_read", "alert": alert})).unwrap();
        assert_eq!(state["alerts"].as_array().unwrap().len(), 1);
        // Dispensar sai do dashboardAlerts mas fica em alerts.
        let snap = execute(&mut state, json!({"type": "alert_dismiss", "alert": found.clone()})).unwrap();
        let all = snap["alerts"].as_array().unwrap();
        assert_eq!(all.iter().find(|a| a["id"] == found["id"]).unwrap()["status"], "dismissed");
        assert!(!snap["dashboardAlerts"].as_array().unwrap().iter().any(|a| a["id"] == found["id"]));
        assert_eq!(state["alerts"].as_array().unwrap().len(), 1);
        // Reabrir volta a unread no mesmo registro.
        let snap = execute(&mut state, json!({"type": "alert_reopen", "alert": found.clone()})).unwrap();
        assert_eq!(snap["alerts"].as_array().unwrap().iter().find(|a| a["id"] == found["id"]).unwrap()["status"], "unread");
        assert_eq!(state["alerts"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn direct_put_delete_on_alerts_is_refused() {
        let mut state = state_with_low_liquidity();
        assert!(put(&mut state, "alerts", json!({"id":"diagnosis:liquidity","kind":"diagnosis","severity":"critical","title":"X","message":"Y","status":"read"})).is_err());
        assert!(execute(&mut state, json!({"type": "delete", "collection": "alerts", "id": "diagnosis:liquidity"})).is_err());
    }

    #[test]
    fn unknown_alert_is_rejected_without_changes() {
        let mut state = state_with_low_liquidity();
        let before = state.clone();
        assert!(execute(&mut state, json!({"type": "alert_read", "alert": {"id":"diagnosis:inexistente","kind":"diagnosis","severity":"warning","title":"X","message":"Y"}})).is_err());
        assert_eq!(state, before);
    }

    #[test]
    fn merge_syncs_alert_status_by_id_and_updated_at() {
        let local = json!({"alerts": [{"id":"diagnosis:liquidity","key":"diagnosis:liquidity","kind":"diagnosis","severity":"critical","title":"Liquidez","message":"x","status":"unread","updatedAt":"2026-01-01T00:00:00Z"}]});
        let remote = json!({"alerts": [
            {"id":"diagnosis:liquidity","key":"diagnosis:liquidity","kind":"diagnosis","severity":"critical","title":"Liquidez","message":"x","status":"dismissed","updatedAt":"2026-02-01T00:00:00Z"},
            {"id":"goal:g1","key":"goal:g1","kind":"goal_attention","severity":"warning","title":"Meta","message":"y","status":"read","updatedAt":"2026-01-15T00:00:00Z"},
        ]});
        let (merged, report) = crate::device_sync::merge_documents(&local, &remote).unwrap();
        assert_eq!(merged["alerts"].as_array().unwrap().len(), 2);
        let liq = merged["alerts"].as_array().unwrap().iter().find(|a| a["id"] == "diagnosis:liquidity").unwrap();
        assert_eq!(liq["status"], "dismissed");
        assert_eq!(report["added"], 1);
        assert_eq!(report["updated"], 1);
    }

    #[test]
    fn status_change_does_not_alter_financial_data() {
        let mut state = state_with_low_liquidity();
        let snap_before = execute(&mut state.clone(), json!({"type": "snapshot"})).unwrap();
        let alert = snap_before["alerts"][0].clone();
        let tx_before = state["transactions"].clone();
        let balances_before = snap_before["summary"].clone();
        let snap = execute(&mut state, json!({"type": "alert_read", "alert": alert})).unwrap();
        assert_eq!(state["transactions"], tx_before);
        assert_eq!(snap["summary"], balances_before);
    }

    #[test]
    fn alerts_of_helper_reads_snapshot() {
        let state = state_with_low_liquidity();
        assert!(!alerts_of(&state).is_empty());
    }

    #[test]
    fn generates_budget_goal_and_invoice_alerts() {
        let mut state = state_with_low_liquidity();
        let today = chrono::Local::now().date_naive();
        let month = today.format("%Y-%m").to_string();
        let day = today.format("%Y-%m-05").to_string();
        // Orçamento excedido no mês corrente.
        put(&mut state, "budgets", json!({"id":"b1","categoryId":"exp","month":month,"amount":1000})).unwrap();
        put(&mut state, "transactions", json!({"id":"bigexp","kind":"expense","accountId":"a","amount":500000,"date":day,"description":"Grande","status":"realized","categoryId":"exp"})).unwrap();
        // Meta em atenção (projeção não atinge até o prazo).
        let deadline = today.checked_add_days(chrono::Days::new(60)).unwrap().format("%Y-%m-%d").to_string();
        put(&mut state, "goals", json!({"id":"g1","name":"Reserva","target":100000000,"current":0,"deadline":deadline,"plannedMonthlyContribution":100,"expectedAnnualReturnBps":0,"expectedAnnualInflationBps":0})).unwrap();
        // Fatura em aberto (conta de crédito + cartão).
        put(&mut state, "accounts", json!({"id":"cardacc","initialBalance":0,"currency":"BRL","type":"credit","name":"Cartão"})).unwrap();
        put(&mut state, "cards", json!({"id":"card1","accountId":"cardacc","name":"Meu cartão","limit":1000000,"closingDay":10,"dueDay":17})).unwrap();
        put(&mut state, "transactions", json!({"id":"buy1","kind":"expense","accountId":"cardacc","amount":25000,"date":day,"description":"Compra","status":"realized","cardId":"card1"})).unwrap();

        let snap = execute(&mut state.clone(), json!({"type": "snapshot"})).unwrap();
        assert!(snap["goalProgress"].get("g1").is_some(), "goalProgress: {}", snap["goalProgress"]);
        let alerts = snap["alerts"].as_array().cloned().unwrap_or_default();
        let kinds: Vec<&str> = alerts.iter().filter_map(|a| a["kind"].as_str()).collect();
        assert!(kinds.contains(&"budget_over"), "budget_over em {kinds:?}");
        assert!(kinds.contains(&"goal_attention"), "goal_attention em {kinds:?}; goalProgress={}", snap["goalProgress"]["g1"]);
        assert!(kinds.contains(&"invoice_open"), "invoice_open em {kinds:?}");
        let budget = alerts.iter().find(|a| a["kind"] == "budget_over").unwrap();
        assert_eq!(budget["entityKind"], "budget");
        assert_eq!(budget["month"], month.as_str());
        let invoice = alerts.iter().find(|a| a["kind"] == "invoice_open").unwrap();
        assert!(invoice["invoiceKeys"].as_array().map(|v| !v.is_empty()).unwrap_or(false));
        // IDs estáveis entre snapshots (deduplicação).
        let again = alerts_of(&state);
        let ids: Vec<&Value> = alerts.iter().map(|a| &a["id"]).collect();
        let ids2: Vec<&Value> = again.iter().map(|a| &a["id"]).collect();
        assert_eq!(ids, ids2);
    }

    #[test]
    fn import_batch_limits_rows_and_fields() {
        let mut state = state_with_low_liquidity();
        let income_date = "2026-01-10";
        // Lote vazio.
        assert!(execute(&mut state, json!({"type":"import_batch","accountId":"a","rows":[]})).is_err());
        // Linha com data não estrita.
        assert!(execute(&mut state, json!({"type":"import_batch","accountId":"a","rows":[{"date":"2026-1-10","kind":"income","amount":100,"description":"x"}]})).is_err());
        // Descrição longa demais.
        let long = "x".repeat(1001);
        assert!(execute(&mut state, json!({"type":"import_batch","accountId":"a","rows":[{"date":income_date,"kind":"income","amount":100,"description":long}]})).is_err());
        // Acima de 50.000 linhas.
        let many: Vec<Value> = (0..50_001).map(|i| json!({"date":income_date,"kind":"income","amount":100,"description":format!("l{i}")})).collect();
        let err = execute(&mut state, json!({"type":"import_batch","accountId":"a","rows":many})).unwrap_err();
        assert!(err.contains("50.000"), "{err}");
        // Lote válido continua entrando.
        assert!(execute(&mut state, json!({"type":"import_batch","accountId":"a","rows":[{"date":income_date,"kind":"income","amount":100,"description":"ok"}]})).is_ok());
    }

    #[test]
    fn profile_without_overview_sees_no_alerts_and_cannot_dismiss() {
        use crate::domain::execute_as;
        let mut state = state_with_low_liquidity();
        put(&mut state, "members", json!({"id":"m1","name":"Ana"})).unwrap();
        put(&mut state, "members", json!({"id":"m2","name":"Bruno"})).unwrap();
        put(&mut state, "users", json!({"id":"owner","name":"Ana","role":"owner","memberId":"m1"})).unwrap();
        // Adulto sem o módulo overview.
        let mut perms = crate::family::default_permissions("adult");
        perms["modules"]["overview"] = json!(false);
        put(&mut state, "users", json!({"id":"adult","name":"Bruno","role":"adult","memberId":"m2","permissions":perms})).unwrap();

        let owner = crate::family::viewer_for(&state, "owner").unwrap();
        let adult = crate::family::viewer_for(&state, "adult").unwrap();
        let snap_owner = execute_as(&mut state.clone(), json!({"type":"snapshot"}), Some(&owner)).unwrap();
        assert!(snap_owner["alerts"].as_array().map(|v| !v.is_empty()).unwrap_or(false));
        let snap_adult = execute_as(&mut state.clone(), json!({"type":"snapshot"}), Some(&adult)).unwrap();
        assert!(snap_adult.get("alerts").is_none(), "sem overview, alerts some: {}", snap_adult);
        assert!(snap_adult.get("dashboardAlerts").is_none());
        assert!(snap_adult.get("alertSummary").is_none());
        // Dispensar sem o módulo é recusado e nada é gravado.
        let alert = snap_owner["alerts"][0].clone();
        let before = state.clone();
        assert!(execute_as(&mut state, json!({"type":"alert_dismiss","alert":alert}), Some(&adult)).is_err());
        assert_eq!(state, before);
    }

    #[test]
    fn private_goal_alert_not_visible_to_other_profile() {
        use crate::domain::execute_as;
        let mut state = state_with_low_liquidity();
        put(&mut state, "members", json!({"id":"m1","name":"Ana"})).unwrap();
        put(&mut state, "members", json!({"id":"m2","name":"Bruno"})).unwrap();
        put(&mut state, "users", json!({"id":"owner","name":"Ana","role":"owner","memberId":"m1"})).unwrap();
        put(&mut state, "users", json!({"id":"adult","name":"Bruno","role":"adult","memberId":"m2"})).unwrap();
        // Meta privada da Ana em atenção.
        let deadline = chrono::Local::now().date_naive().checked_add_days(chrono::Days::new(60)).unwrap().format("%Y-%m-%d").to_string();
        put(&mut state, "goals", json!({"id":"gpriv","name":"Segredo","target":100000000,"current":0,"memberId":"m1","visibility":"private","deadline":deadline,"plannedMonthlyContribution":100,"expectedAnnualReturnBps":0,"expectedAnnualInflationBps":0})).unwrap();
        let owner = crate::family::viewer_for(&state, "owner").unwrap();
        let adult = crate::family::viewer_for(&state, "adult").unwrap();
        let snap_owner = execute_as(&mut state.clone(), json!({"type":"snapshot"}), Some(&owner)).unwrap();
        assert!(snap_owner["alerts"].as_array().unwrap().iter().any(|a| a["id"] == "goal:gpriv"),
            "dono vê a meta privada: {:?}", snap_owner["alerts"]);
        let snap_adult = execute_as(&mut state.clone(), json!({"type":"snapshot"}), Some(&adult)).unwrap();
        assert!(!snap_adult["alerts"].as_array().cloned().unwrap_or_default().iter().any(|a| a["id"] == "goal:gpriv"),
            "outro perfil não vê alerta da meta privada");
        let leaked = serde_json::to_string(&snap_adult).unwrap();
        assert!(!leaked.contains("Segredo"));
    }
}
