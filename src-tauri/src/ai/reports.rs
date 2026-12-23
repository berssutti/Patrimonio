//! Fase 6.6 (backend): relatórios proativos determinísticos e evidências
//! clicáveis.
//!
//! Geração **sem rede e sem IA externa**: o conteúdo nasce da revisão
//! mensal determinística já existente (`tools::monthly_review_state`)
//! sobre o snapshot redigido do perfil ativo. Cada afirmação
//! relevante carrega uma evidência navegável (categoria, orçamento, meta,
//! fatura ou dimensão do diagnóstico) com campos suficientes para a UI
//! abrir os dados de origem. O botão "Explicar com IA" da 6C é opcional e
//! usará o chat comum — nada aqui depende do provedor.
//!
//! Decisões documentadas:
//! - **Escopo/módulos**: os comandos de relatório exigem o módulo `ai`
//!   do perfil (como `ai_monthly_review` e as conversas). O módulo
//!   `reports` continua governando a tela de Relatórios; sem `ai`, os
//!   relatórios proativos não são gerados nem listados. Sem perfis
//!   (legado), o escopo é `""` e o acesso é total, como no restante da IA.
//! - **Documentos/auditoria**: gerar e marcar como lido escrevem somente
//!   na tabela local `ai_reports` (dado analítico derivado, como
//!   `ai_usage`). O documento financeiro e a auditoria nunca mudam — a
//!   geração automática não é auditada, por desenho.
//! - **Consistência**: a unicidade `(user_id, type, period)` de
//!   `insert_report` mantém o primeiro conteúdo gerado para o período;
//!   regenerar o mesmo período devolve o relatório existente (sem
//!   duplicar nem reescrever), mesmo que os dados tenham mudado depois.
//! - **Agendamento**: `reportSchedule` só suporta `"monthly"`. A revisão
//!   do mês `M` vence no dia `dayOfMonth` (1..=28) do mês `M+1`;
//!   `ensure_due_reports` gera no máximo o período vencido **mais
//!   recente** (sem retrogerar meses esquecidos) e é idempotente. Não há
//!   segundo plano com o app fechado: a UI chama o comando ao
//!   desbloquear/abrir e periodicamente enquanto aberta.
//! - **Alertas da Fase 8**: nada é antecipado — os relatórios apenas
//!   referenciam as evidências determinísticas atuais.

use super::settings::ReportSchedule;
use super::{store, tools};
use crate::vault::Vault;
use chrono::{Datelike, Local, NaiveDate};
use serde_json::{json, Value};

pub const REPORT_TYPE_MONTHLY_REVIEW: &str = "monthly_review";

/// Período (`YYYY-MM`) da revisão mensal vencida para `today`, ou `None`
/// quando o agendamento está desligado. A revisão de `M` vence no dia
/// configurado de `M+1`.
pub fn due_period(schedule: &ReportSchedule, today: NaiveDate) -> Option<String> {
    if !schedule.enabled {
        return None;
    }
    let shift = if today.day() >= schedule.day_of_month { 1 } else { 2 };
    let base = today
        .with_day(1)
        .and_then(|d| d.checked_sub_months(chrono::Months::new(shift)))?;
    Some(format!("{:04}-{:02}", base.year(), base.month()))
}

fn scope_of(viewer_id: Option<&str>) -> String {
    viewer_id.unwrap_or("").to_string()
}

/// Exige o módulo `ai` quando há perfil: a visão redigida já traz o mapa
/// de módulos em `privacy.modules` (legado vem liberado).
fn require_ai_module(state: &Value) -> Result<(), String> {
    let modules = &state["privacy"]["modules"];
    if modules.is_object() && modules["ai"] == Value::Bool(false) {
        return Err("Relatórios proativos exigem o módulo de IA para este perfil.".into());
    }
    Ok(())
}

fn current_month() -> String {
    let today = Local::now().date_naive();
    format!("{:04}-{:02}", today.year(), today.month())
}

fn evidence_item(
    kind: &str,
    month: &str,
    label: &str,
    value_cents: Option<i64>,
    category_id: Option<&str>,
    goal_id: Option<&str>,
    id: Option<&str>,
    detail: Value,
) -> Value {
    json!({
        "kind": kind,
        "month": month,
        "label": label,
        "valueCents": value_cents,
        "valueBrl": value_cents.map(tools::money),
        "categoryId": category_id,
        "goalId": goal_id,
        "id": id,
        "detail": detail
    })
}

/// Monta `(conteúdo em texto, evidências)` da revisão de `period` a partir
/// da revisão mensal determinística e do snapshot redigido. Puro sobre o
/// estado recebido: não toca o cofre nem o documento.
pub fn build_report(state: &Value, period: &str) -> Result<(String, Value), String> {
    if !tools::valid_month(period) {
        return Err("Período inválido. Use YYYY-MM.".into());
    }
    let review = tools::monthly_review_state(state, Some(period))?;
    let mut evidence: Vec<Value> = Vec::new();

    let net = review["netCents"].as_i64().unwrap_or(0);
    evidence.push(evidence_item(
        "monthly_summary",
        period,
        "Resumo do mês",
        Some(net),
        None,
        None,
        None,
        json!({
            "incomeCents": review["incomeCents"],
            "expenseCents": review["expenseCents"],
            "netCents": review["netCents"],
            "savingsRatePercent": review["savingsRatePercent"],
            "previousSavingsRatePercent": review["previousSavingsRatePercent"],
            "partial": review["partial"],
            "hasData": review["hasData"]
        }),
    ));

    if let Some(changes) = review["categoryChanges"].as_array() {
        for change in changes {
            let category_id = change["categoryId"].as_str();
            evidence.push(evidence_item(
                "category_change",
                period,
                change["category"].as_str().unwrap_or("Sem categoria"),
                change["deltaCents"].as_i64(),
                category_id,
                None,
                category_id,
                json!({
                    "currentCents": change["currentCents"],
                    "previousCents": change["previousCents"],
                    "deltaCents": change["deltaCents"],
                    "partial": change["partial"]
                }),
            ));
        }
    }

    if let Some(rows) = review["budgetsOver"].as_array() {
        for row in rows {
            let category_id = row["categoryId"].as_str();
            evidence.push(evidence_item(
                "budget_over",
                period,
                row["category"].as_str().unwrap_or("Sem categoria"),
                row["overCents"].as_i64(),
                category_id,
                None,
                category_id,
                json!({
                    "plannedCents": row["plannedCents"],
                    "actualCents": row["actualCents"],
                    "overCents": row["overCents"],
                    "partial": row["partial"]
                }),
            ));
        }
    }

    // Faturas em aberto: uma evidência consolidada do mês, com o detalhe
    // navegável por fatura (vencimento e restante em centavos).
    let mut open_invoices: Vec<Value> = Vec::new();
    let mut open_total: i64 = 0;
    if let Some(invoices) = state["invoices"].as_array() {
        for invoice in invoices {
            let remaining = invoice["remaining"].as_i64().unwrap_or(0);
            if remaining > 0 {
                open_total = open_total.saturating_add(remaining);
                open_invoices.push(json!({
                    "key": invoice["key"],
                    "dueDate": invoice["dueDate"],
                    "remainingCents": remaining,
                    "overdue": invoice["dueDate"].as_str().is_some_and(|due| {
                        due < Local::now().date_naive().to_string().as_str()
                    })
                }));
            }
        }
    }
    if !open_invoices.is_empty() {
        evidence.push(evidence_item(
            "invoice_open",
            period,
            "Faturas em aberto",
            Some(open_total),
            None,
            None,
            Some("invoices:open"),
            json!({
                "count": open_invoices.len(),
                "invoices": open_invoices
            }),
        ));
    }

    // Metas em atenção: projeção que não atinge a meta ou compatibilidade
    // distinta de `compatible` (mesma regra da revisão/dashboard).
    let goal_names: std::collections::HashMap<String, String> = state["goals"]
        .as_array()
        .map(|goals| {
            goals
                .iter()
                .filter_map(|goal| {
                    Some((
                        goal["id"].as_str()?.to_string(),
                        goal["name"].as_str().unwrap_or("Meta").to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    if let Some(progress) = state["goalProgress"].as_object() {
        let mut goal_ids: Vec<&String> = progress.keys().collect();
        goal_ids.sort();
        for goal_id in goal_ids {
            let value = &progress[goal_id];
            let below = value["projection"]["reachesTarget"] == false;
            let compat_attention = state["goalInvestmentCompatibility"][goal_id]
                .as_array()
                .map(|items| items.iter().any(|item| item["level"] != "compatible"))
                .unwrap_or(false);
            if !below && !compat_attention {
                continue;
            }
            let label = goal_names
                .get(goal_id)
                .cloned()
                .unwrap_or_else(|| "Meta".into());
            evidence.push(evidence_item(
                "goal_attention",
                period,
                &label,
                value["remaining"].as_i64(),
                None,
                Some(goal_id),
                Some(goal_id),
                json!({
                    "reachesTarget": value["projection"]["reachesTarget"],
                    "compatibilityAttention": compat_attention,
                    "basisPoints": value["basisPoints"],
                    "targetCents": value["target"],
                    "currentCents": value["current"]
                }),
            ));
        }
    }

    if let Some(dimensions) = review["diagnosis"]["dimensions"].as_array() {
        for dimension in dimensions {
            if !matches!(dimension["status"].as_str(), Some("critical") | Some("attention")) {
                continue;
            }
            let dim_id = dimension["id"].as_str().unwrap_or("");
            evidence.push(evidence_item(
                "diagnosis",
                period,
                dimension["label"].as_str().unwrap_or("Diagnóstico"),
                None,
                None,
                None,
                Some(dim_id),
                json!({
                    "status": dimension["status"],
                    "value": dimension["value"],
                    "unit": dimension["unit"],
                    "threshold": dimension["threshold"],
                    "explanation": dimension["explanation"],
                    "criterion": dimension["criterion"]
                }),
            ));
        }
    }

    let mut lines = vec![
        format!("Revisão mensal — {period}"),
        format!(
            "Receitas: {} · Despesas: {} · Economia: {}",
            review["incomeBrl"].as_str().unwrap_or("R$ 0,00"),
            review["expenseBrl"].as_str().unwrap_or("R$ 0,00"),
            review["netBrl"].as_str().unwrap_or("R$ 0,00")
        ),
    ];
    if let Some(highlights) = review["highlights"].as_array() {
        for highlight in highlights {
            if let Some(text) = highlight.as_str() {
                lines.push(format!("- {text}"));
            }
        }
    }
    lines.push("Análise determinística gerada localmente; nenhuma afirmação acima altera lançamentos.".to_string());
    Ok((lines.join("\n"), Value::Array(evidence)))
}

fn unread_count(vault: &Vault, scope: &str) -> Result<i64, String> {
    let listed = store::list_reports(vault, scope, true)?;
    Ok(listed.as_array().map(|list| list.len() as i64).unwrap_or(0))
}

/// Gera (ou devolve o existente) o relatório de `period` para o perfil.
/// Idempotente pelo par (perfil, tipo, período) da tabela `ai_reports`.
pub fn generate_report_for_period(
    vault: &Vault,
    viewer_id: Option<&str>,
    period: &str,
) -> Result<Value, String> {
    if !tools::valid_month(period) {
        return Err("Período inválido. Use YYYY-MM.".into());
    }
    if period > current_month().as_str() {
        return Err("Período futuro não pode ser revisado ainda.".into());
    }
    let scope = scope_of(viewer_id);
    let state = vault.ai_viewer_snapshot(viewer_id)?;
    require_ai_module(&state)?;
    let existing = store::list_reports(vault, &scope, false)?;
    if let Some(found) = existing
        .as_array()
        .and_then(|list| {
            list.iter().find(|report| {
                report["type"] == REPORT_TYPE_MONTHLY_REVIEW && report["period"] == period
            })
        })
        .cloned()
    {
        return Ok(json!({"report": found, "created": false}));
    }
    let (content, evidence) = build_report(&state, period)?;
    let id = store::insert_report(
        vault,
        &store::ReportRecord {
            report_type: REPORT_TYPE_MONTHLY_REVIEW.into(),
            period: period.to_string(),
            content,
            evidence,
            user_id: scope.clone(),
        },
    )?;
    let report = store::get_report(vault, &id, &scope)?
        .ok_or_else(|| "Relatório não encontrado após a geração.".to_string())?;
    Ok(json!({"report": report, "created": true}))
}

/// Gera o relatório vencido mais recente quando devido; devolve os novos
/// (0 ou 1) com o estado do agendamento. Chamado ao abrir/desbloquear e
/// periodicamente pela UI enquanto o app está aberto.
pub fn ensure_due_reports_on(
    vault: &Vault,
    viewer_id: Option<&str>,
    today: NaiveDate,
) -> Result<Value, String> {
    let settings = store::load_settings(vault)?;
    let schedule = settings.report_schedule_effective();
    let unread = unread_count(vault, &scope_of(viewer_id))?;
    let Some(period) = due_period(&schedule, today) else {
        return Ok(json!({
            "generated": [], "generatedCount": 0, "duePeriod": null,
            "schedule": schedule_json(&schedule), "unreadCount": unread
        }));
    };
    // A geração usa o mês corrente real para validar período não futuro;
    // `today` injetado só decide o vencimento (testes de virada de mês).
    let generated = generate_report_for_period(vault, viewer_id, &period)?;
    let created = generated["created"].as_bool().unwrap_or(false);
    let fresh = if created {
        vec![generated["report"].clone()]
    } else {
        Vec::new()
    };
    Ok(json!({
        "generated": fresh,
        "generatedCount": fresh.len(),
        "duePeriod": period,
        "schedule": schedule_json(&schedule),
        "unreadCount": unread_count(vault, &scope_of(viewer_id))?
    }))
}

pub fn ensure_due_reports(vault: &Vault, viewer_id: Option<&str>) -> Result<Value, String> {
    ensure_due_reports_on(vault, viewer_id, Local::now().date_naive())
}

fn schedule_json(schedule: &ReportSchedule) -> Value {
    json!({
        "enabled": schedule.enabled,
        "frequency": schedule.frequency,
        "dayOfMonth": schedule.day_of_month
    })
}

/// Lista os relatórios do perfil (mais recentes primeiro) com o contador
/// de não lidos e o agendamento efetivo.
pub fn list_reports_for(vault: &Vault, viewer_id: Option<&str>) -> Result<Value, String> {
    let scope = scope_of(viewer_id);
    let state = vault.ai_viewer_snapshot(viewer_id)?;
    require_ai_module(&state)?;
    let reports = store::list_reports(vault, &scope, false)?;
    let settings = store::load_settings(vault)?;
    Ok(json!({
        "reports": reports,
        "unreadCount": unread_count(vault, &scope)?,
        "schedule": schedule_json(&settings.report_schedule_effective())
    }))
}

pub fn get_report_for(vault: &Vault, viewer_id: Option<&str>, id: &str) -> Result<Value, String> {
    let scope = scope_of(viewer_id);
    let state = vault.ai_viewer_snapshot(viewer_id)?;
    require_ai_module(&state)?;
    store::get_report(vault, id, &scope)?
        .ok_or_else(|| "Relatório não encontrado (ou não pertence a este perfil).".to_string())
}

/// Marca como lido no escopo do perfil; idempotente. Escreve somente na
/// tabela `ai_reports` (sem auditoria nem documento financeiro).
pub fn mark_report_read_for(
    vault: &Vault,
    viewer_id: Option<&str>,
    id: &str,
) -> Result<Value, String> {
    let scope = scope_of(viewer_id);
    let state = vault.ai_viewer_snapshot(viewer_id)?;
    require_ai_module(&state)?;
    if store::get_report(vault, id, &scope)?.is_none() {
        return Err("Relatório não encontrado (ou não pertence a este perfil).".into());
    }
    let marked = store::mark_report_read(vault, id, &scope)?;
    Ok(json!({
        "id": id,
        "read": marked,
        "unreadCount": unread_count(vault, &scope)?
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schedule(enabled: bool, day: u32) -> ReportSchedule {
        ReportSchedule {
            enabled,
            frequency: "monthly".into(),
            day_of_month: day,
        }
    }

    fn date(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn due_period_respects_day_month_turnover_and_disabled() {
        // Dia 1: em 1º de fevereiro vence a revisão de janeiro.
        assert_eq!(
            due_period(&schedule(true, 1), date("2026-02-01")).as_deref(),
            Some("2026-01")
        );
        // Antes do dia configurado, vence o mês anterior ao anterior.
        assert_eq!(
            due_period(&schedule(true, 10), date("2026-02-05")).as_deref(),
            Some("2025-12")
        );
        assert_eq!(
            due_period(&schedule(true, 10), date("2026-02-10")).as_deref(),
            Some("2026-01")
        );
        // Virada de ano.
        assert_eq!(
            due_period(&schedule(true, 1), date("2026-01-01")).as_deref(),
            Some("2025-12")
        );
        assert_eq!(due_period(&schedule(false, 1), date("2026-02-01")), None);
    }

    fn vault_with_review_data() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::new(dir.path().join("profile")).unwrap();
        vault.create("Família Teste", "senha longa 123").unwrap();
        for (id, name) in [("m1", "Ana"), ("m2", "Beto")] {
            vault
                .execute(json!({"type":"put","collection":"members","item":{"id":id,"name":name}}))
                .unwrap();
        }
        vault.execute(json!({"type":"put","collection":"users","item":{"id":"u_owner","name":"Olivia","role":"owner","memberId":"m1","pin":"1234"}})).unwrap();
        vault.execute(json!({"type":"put","collection":"users","item":{"id":"u_ana","name":"Ana","role":"adult","memberId":"m1"}})).unwrap();
        vault.execute(json!({"type":"put","collection":"users","item":{"id":"u_noai","name":"Sem IA","role":"adult","memberId":"m1","permissions":{"modules":{"ai":false}}}})).unwrap();
        vault.execute(json!({"type":"put","collection":"accounts","item":{"id":"a1","name":"Conta","type":"checking","currency":"BRL","initialBalance":1000000,"memberId":"m1","visibility":"joint"}})).unwrap();
        vault.execute(json!({"type":"put","collection":"categories","item":{"id":"food","name":"Alimentação","kind":"expense"}})).unwrap();
        vault.execute(json!({"type":"put","collection":"categories","item":{"id":"salary","name":"Salário","kind":"income"}})).unwrap();
        vault.execute(json!({"type":"put","collection":"transactions","item":{"id":"t_inc","kind":"income","accountId":"a1","amount":500000,"date":"2026-01-05","description":"Salário","categoryId":"salary","status":"realized"}})).unwrap();
        vault.execute(json!({"type":"put","collection":"transactions","item":{"id":"t_exp","kind":"expense","accountId":"a1","amount":100000,"date":"2026-01-10","description":"Mercado","categoryId":"food","status":"realized"}})).unwrap();
        vault.execute(json!({"type":"put","collection":"budgets","item":{"id":"b1","categoryId":"food","month":"2026-01","amount":50000,"kind":"expense"}})).unwrap();
        vault.execute(json!({"type":"put","collection":"goals","item":{"id":"g1","name":"Viagem","target":10000000,"memberId":"m1","visibility":"joint"}})).unwrap();
        (dir, vault)
    }

    #[test]
    fn generated_report_has_clickable_evidence_and_is_idempotent() {
        let (_dir, vault) = vault_with_review_data();
        let document_before = vault.ai_document().unwrap();
        let first = generate_report_for_period(&vault, Some("u_ana"), "2026-01").unwrap();
        assert_eq!(first["created"], true);
        let report = &first["report"];
        assert_eq!(report["type"], "monthly_review");
        assert_eq!(report["period"], "2026-01");
        assert!(report["readAt"].is_null(), "{report}");
        let content = report["content"].as_str().unwrap();
        assert!(content.contains("2026-01"), "{content}");
        let evidence = report["evidence"].as_array().unwrap();
        assert!(!evidence.is_empty());
        let summary = evidence
            .iter()
            .find(|item| item["kind"] == "monthly_summary")
            .unwrap();
        assert_eq!(summary["month"], "2026-01");
        assert_eq!(summary["detail"]["incomeCents"], 500000);
        assert_eq!(summary["detail"]["expenseCents"], 100000);
        let budget = evidence
            .iter()
            .find(|item| item["kind"] == "budget_over")
            .expect("orçamento excedido deveria virar evidência");
        assert_eq!(budget["categoryId"], "food");
        assert_eq!(budget["valueCents"], 50000);
        assert_eq!(budget["label"], "Alimentação");
        // Toda evidência de categoria aponta para categoria visível.
        for item in evidence {
            if let Some(category_id) = item["categoryId"].as_str() {
                assert!(["food", "salary"].contains(&category_id), "{item}");
            }
            assert!(item["label"].as_str().is_some_and(|v| !v.is_empty()), "{item}");
        }
        // Idempotente: mesmo período devolve o mesmo relatório, sem criar.
        let second = generate_report_for_period(&vault, Some("u_ana"), "2026-01").unwrap();
        assert_eq!(second["created"], false);
        assert_eq!(second["report"]["id"], report["id"]);
        // Documento financeiro intocado pela geração.
        assert_eq!(vault.ai_document().unwrap(), document_before);
    }

    #[test]
    fn reports_are_isolated_per_profile_and_require_ai_module() {
        let (_dir, vault) = vault_with_review_data();
        let ana = generate_report_for_period(&vault, Some("u_ana"), "2026-01").unwrap();
        let owner = generate_report_for_period(&vault, Some("u_owner"), "2026-01").unwrap();
        assert_ne!(ana["report"]["id"], owner["report"]["id"]);

        let ana_id = ana["report"]["id"].as_str().unwrap().to_string();
        let listed = list_reports_for(&vault, Some("u_ana")).unwrap();
        assert_eq!(listed["unreadCount"], 1);
        assert_eq!(listed["reports"].as_array().unwrap().len(), 1);
        // Outro perfil não lê nem marca como lido o relatório da Ana.
        assert!(get_report_for(&vault, Some("u_owner"), &ana_id).is_err());
        assert!(mark_report_read_for(&vault, Some("u_owner"), &ana_id).is_err());
        // Sem o módulo `ai`, nada de relatórios.
        assert!(generate_report_for_period(&vault, Some("u_noai"), "2026-01").is_err());
        assert!(list_reports_for(&vault, Some("u_noai")).is_err());

        let marked = mark_report_read_for(&vault, Some("u_ana"), &ana_id).unwrap();
        assert_eq!(marked["read"], true);
        assert_eq!(marked["unreadCount"], 0);
        // Ler de novo é idempotente e a leitura persiste.
        let again = mark_report_read_for(&vault, Some("u_ana"), &ana_id).unwrap();
        assert_eq!(again["read"], false);
        let fetched = get_report_for(&vault, Some("u_ana"), &ana_id).unwrap();
        assert!(fetched["readAt"].as_str().is_some_and(|v| !v.is_empty()), "{fetched}");
    }

    #[test]
    fn ensure_due_reports_generates_latest_due_once() {
        let (_dir, vault) = vault_with_review_data();
        // Desligado por padrão (sem reportSchedule): nada é gerado.
        let none = ensure_due_reports(&vault, Some("u_ana")).unwrap();
        assert_eq!(none["generatedCount"], 0);
        assert_eq!(none["schedule"]["enabled"], false);

        save_schedule(&vault, true, 1);
        let today = Local::now().date_naive();
        let expected = due_period(&schedule(true, 1), today).unwrap();
        let first = ensure_due_reports(&vault, Some("u_ana")).unwrap();
        assert_eq!(first["generatedCount"], 1);
        assert_eq!(first["generated"][0]["period"], expected);
        assert_eq!(first["duePeriod"], expected);
        // Segunda chamada no mesmo período: idempotente, sem duplicar.
        let second = ensure_due_reports(&vault, Some("u_ana")).unwrap();
        assert_eq!(second["generatedCount"], 0);
        assert_eq!(second["unreadCount"], 1);
    }

    fn save_schedule(vault: &Vault, enabled: bool, day: u32) {
        let mut settings = store::load_settings(vault).unwrap();
        settings.report_schedule = Some(ReportSchedule {
            enabled,
            frequency: "monthly".into(),
            day_of_month: day,
        });
        store::save_settings(vault, &settings).unwrap();
    }

    #[test]
    fn future_or_invalid_period_is_rejected_without_writing() {
        let (_dir, vault) = vault_with_review_data();
        assert!(generate_report_for_period(&vault, Some("u_ana"), "2999-01").is_err());
        assert!(generate_report_for_period(&vault, Some("u_ana"), "2026-13").is_err());
        assert!(generate_report_for_period(&vault, Some("u_ana"), "2026/01").is_err());
        let listed = list_reports_for(&vault, Some("u_ana")).unwrap();
        assert_eq!(listed["reports"].as_array().unwrap().len(), 0);
    }
}
