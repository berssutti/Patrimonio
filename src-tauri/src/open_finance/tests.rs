use super::sync::{backoff_minutes, map_account_type};
use super::*;
use crate::vault::Vault;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpListener;

fn test_vault() -> (tempfile::TempDir, SharedVault, OpenFinanceRuntime) {
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::new(dir.path().join("profile")).unwrap();
    vault.create("Família Teste", "senha longa 123").unwrap();
    (
        dir,
        Arc::new(Mutex::new(vault)),
        OpenFinanceRuntime::default(),
    )
}

fn all_perms() -> Vec<String> {
    PERMISSIONS.iter().map(|p| p.to_string()).collect()
}

fn conn_of(overview: &Value, id: &str) -> Value {
    overview["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"].as_str() == Some(id))
        .cloned()
        .expect("conexão no overview")
}

fn connect_demo(vault: &SharedVault, runtime: &OpenFinanceRuntime, institution: &str) -> String {
    let payload = connect(vault, runtime, "demo", institution, all_perms()).unwrap();
    assert_eq!(payload["connection"]["status"], "active");
    assert!(payload["authorizationUrl"].is_null());
    payload["connection"]["id"].as_str().unwrap().to_string()
}

fn snapshot_of(vault: &SharedVault) -> Value {
    vault
        .lock()
        .unwrap()
        .execute(json!({"type": "snapshot"}))
        .unwrap()
}

fn document_of(vault: &SharedVault) -> Value {
    vault.lock().unwrap().of_document().unwrap()
}

fn raw_tx<'a>(doc: &'a Value, external_id: &str) -> Option<&'a Value> {
    doc["transactions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["externalId"].as_str() == Some(external_id))
}

fn balance_by_account_name(snap: &Value, name: &str) -> i64 {
    let account = snap["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("conta {name} ausente"));
    let id = account["id"].as_str().unwrap();
    snap["summary"]["balances"][id].as_i64().unwrap()
}

#[derive(Default)]
struct StubProvider {
    queue: Mutex<VecDeque<std::result::Result<NormalizedSnapshot, ProviderError>>>,
}

impl StubProvider {
    fn new(items: Vec<std::result::Result<NormalizedSnapshot, ProviderError>>) -> Self {
        Self {
            queue: Mutex::new(items.into()),
        }
    }
    fn remaining(&self) -> usize {
        self.queue.lock().unwrap().len()
    }
}

impl FinancialProvider for StubProvider {
    fn provider_id(&self) -> &str {
        "demo"
    }
    fn catalog(&self) -> std::result::Result<Vec<Institution>, ProviderError> {
        Ok(DemoProvider::institutions())
    }
    fn create_connection(
        &self,
        _institution_id: &str,
        _permissions: &[String],
    ) -> std::result::Result<ProviderConnectionCreated, ProviderError> {
        Ok(ProviderConnectionCreated {
            provider_connection_id: "stub".into(),
            authorization_url: None,
            status: "active".into(),
        })
    }
    fn authorization_status(
        &self,
        _conn: &ProviderConnectionRef,
    ) -> std::result::Result<ProviderAuthStatus, ProviderError> {
        Ok(ProviderAuthStatus::default())
    }
    fn reconnect(
        &self,
        _conn: &ProviderConnectionRef,
    ) -> std::result::Result<ProviderConnectionCreated, ProviderError> {
        Ok(ProviderConnectionCreated::default())
    }
    fn revoke(&self, _conn: &ProviderConnectionRef) -> std::result::Result<(), ProviderError> {
        Ok(())
    }
    fn sync_snapshot(
        &self,
        _conn: &ProviderConnectionRef,
        _sync_sequence: u64,
    ) -> std::result::Result<NormalizedSnapshot, ProviderError> {
        self.queue
            .lock()
            .unwrap()
            .pop_front()
            .expect("stub sem resposta enfileirada")
    }
}

fn acc(external_id: &str, name: &str, balance: i64) -> ExtAccount {
    ExtAccount {
        external_id: external_id.into(),
        name: name.into(),
        kind: "checking".into(),
        currency: "BRL".into(),
        balance: Some(balance),
        owner: None,
        number: None,
    }
}

fn etx(
    external_id: &str,
    account: &str,
    days: i64,
    description: &str,
    amount: i64,
    direction: &str,
    operation: &str,
) -> ExtTransaction {
    ExtTransaction {
        external_id: external_id.into(),
        account_external_id: account.into(),
        card_external_id: None,
        date: days_ago(days),
        description: description.into(),
        amount,
        direction: direction.into(),
        operation_type: Some(operation.into()),
        ..Default::default()
    }
}

fn snap(accounts: Vec<ExtAccount>, transactions: Vec<ExtTransaction>) -> NormalizedSnapshot {
    NormalizedSnapshot {
        institution_name: Some("Stub".into()),
        accounts,
        transactions,
        window_from: Some(days_ago(365)),
        complete: true,
        warnings: vec![],
        ..Default::default()
    }
}

#[test]
fn overview_empty_and_gateway_validation_token_only_in_memory() {
    let (_dir, vault, runtime) = test_vault();
    let ov = overview(&vault, &runtime).unwrap();
    assert_eq!(ov["settings"]["gatewayUrl"], "");
    assert_eq!(ov["settings"]["hasGatewayToken"], false);
    assert_eq!(ov["providers"][0]["id"], "demo");
    assert_eq!(ov["providers"][0]["configured"], true);
    assert_eq!(ov["providers"][1]["configured"], false);
    assert!(ov["connections"].as_array().unwrap().is_empty());

    assert!(configure_gateway(&vault, &runtime, "http://example.com", Some("tok".into())).is_err());
    assert!(configure_gateway(&vault, &runtime, "not-a-url", None).is_err());
    assert!(configure_gateway(
        &vault,
        &runtime,
        "https://gw.example.com",
        Some("token com espaço".into())
    )
    .is_err());

    let ov = configure_gateway(
        &vault,
        &runtime,
        "http://127.0.0.1:8080",
        Some("segredo-token-123".into()),
    )
    .unwrap();
    assert_eq!(ov["settings"]["gatewayUrl"], "http://127.0.0.1:8080");
    assert_eq!(ov["settings"]["hasGatewayToken"], true);
    assert_eq!(ov["providers"][1]["configured"], true);
    assert!(!ov.to_string().contains("segredo-token-123"));
    {
        let backup = _dir.path().join("token-test.patrimonio");
        vault.lock().unwrap().backup(&backup).unwrap();
        let bytes = std::fs::read(&backup).unwrap();
        assert!(!bytes.windows(9).any(|w| w == b"segredo-t"));
    }

    // Token nunca persistido no cofre.
    {
        let guard = vault.lock().unwrap();
        let stored: String = guard
            .with_of_db(|db| {
                db.query_row(
                    "SELECT gateway_url FROM open_finance_settings WHERE id=1",
                    [],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())
            })
            .unwrap();
        assert!(!stored.contains("segredo"));
    }

    // Mesma origem sem novo token mantém o token da sessão.
    configure_gateway(&vault, &runtime, "http://127.0.0.1:8080", None).unwrap();
    let ov = overview(&vault, &runtime).unwrap();
    assert_eq!(ov["settings"]["hasGatewayToken"], true);

    let ov = clear_gateway_token(&vault, &runtime).unwrap();
    assert_eq!(ov["settings"]["hasGatewayToken"], false);

    // Mudança de origem descarta o token anterior.
    configure_gateway(
        &vault,
        &runtime,
        "https://gw.example.com",
        Some("outro-token".into()),
    )
    .unwrap();
    let ov = configure_gateway(&vault, &runtime, "https://other.example.com", None).unwrap();
    assert_eq!(ov["settings"]["hasGatewayToken"], false);

    runtime.clear();
    let ov = overview(&vault, &runtime).unwrap();
    assert_eq!(ov["settings"]["hasGatewayToken"], false);
}

#[test]
fn demo_catalog_and_connect_validation() {
    let (_dir, vault, runtime) = test_vault();
    let cat = catalog(&vault, &runtime, "demo").unwrap();
    assert_eq!(cat["provider"], "demo");
    let institutions = cat["institutions"].as_array().unwrap();
    assert_eq!(institutions.len(), 2);
    assert_eq!(institutions[0]["id"], "banco-horizonte");
    assert_eq!(institutions[1]["id"], "banco-aurora");
    assert!(catalog(&vault, &runtime, "gateway").is_err());
    assert!(catalog(&vault, &runtime, "inexistente").is_err());
    assert!(connect(&vault, &runtime, "demo", "banco-horizonte", vec![]).is_err());
    assert!(connect(
        &vault,
        &runtime,
        "demo",
        "banco-horizonte",
        vec!["root".into()]
    )
    .is_err());
    assert!(connect(&vault, &runtime, "demo", "banco-inexistente", all_perms()).is_err());
    assert!(connect(&vault, &runtime, "gateway", "x", all_perms()).is_err());
}

#[test]
fn demo_sync_idempotent_balances_transfers_refund_and_change_review() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-horizonte");

    let ov = sync(&vault, &runtime, &id, false, Some("manual")).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["status"], "active");
    assert_eq!(conn["counts"]["accounts"], 2);
    assert_eq!(conn["counts"]["cards"], 1);
    assert_eq!(conn["counts"]["investments"], 1);
    assert_eq!(conn["counts"]["transactions"], 10);
    let run = &ov["runs"][0];
    assert_eq!(run["status"], "success");
    assert_eq!(run["counts"]["transactionsImported"], 10);
    assert!(run["counts"]["autoTransfers"].as_i64().unwrap() >= 2);
    assert_eq!(run["counts"]["autoRefunds"], 1);

    let snap = snapshot_of(&vault);
    assert_eq!(
        balance_by_account_name(&snap, "Conta Corrente Horizonte"),
        250000
    );
    assert_eq!(balance_by_account_name(&snap, "Poupança Horizonte"), 80000);
    assert_eq!(balance_by_account_name(&snap, "Cartão Horizonte"), -8990);
    let doc = document_of(&vault);
    let mercado = raw_tx(&doc, "demo-horizonte-tx-mercado").unwrap();
    assert_eq!(mercado["amount"], 23456);
    let transfers = doc["transactions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["kind"].as_str() == Some("transfer"))
        .count();
    assert!(transfers >= 2, "transferências: {transfers}");
    let refunds = doc["transactions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["kind"].as_str() == Some("refund"))
        .count();
    assert_eq!(refunds, 1);
    let tx_count = doc["transactions"].as_array().unwrap().len();

    // Segunda sincronização: a compra muda no provedor e vira revisão,
    // sem sobrescrever o local e sem duplicar lançamentos.
    let ov = sync(&vault, &runtime, &id, false, Some("manual")).unwrap();
    let run = &ov["runs"][0];
    assert_eq!(run["counts"]["transactionsImported"], 0);
    assert_eq!(run["counts"]["transactionsChanged"], 1);
    assert_eq!(run["counts"]["reviewsCreated"], 1);
    let doc = document_of(&vault);
    assert_eq!(doc["transactions"].as_array().unwrap().len(), tx_count);
    assert_eq!(
        raw_tx(&doc, "demo-horizonte-tx-mercado").unwrap()["amount"],
        23456
    );
    let pending: Vec<_> = ov["reviews"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["status"].as_str() == Some("pending"))
        .collect();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["kind"], "transaction_changed");
    assert_eq!(pending[0]["before"]["amount"], 23456);
    assert_eq!(pending[0]["after"]["amount"], 25990);

    // Terceira sincronização não duplica a revisão pendente.
    let ov = sync(&vault, &runtime, &id, false, Some("manual")).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["reviewsCreated"], 0);
    let pending = ov["reviews"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["status"].as_str() == Some("pending"))
        .count();
    assert_eq!(pending, 1);
}

#[test]
fn review_approve_applies_change() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-horizonte");
    sync(&vault, &runtime, &id, false, None).unwrap();
    let ov = sync(&vault, &runtime, &id, false, None).unwrap();
    let review_id = ov["reviews"][0]["id"].as_str().unwrap().to_string();
    let ov = review_resolve(&vault, &runtime, &review_id, "approve").unwrap();
    assert_eq!(ov["reviews"][0]["status"], "approved");
    let doc = document_of(&vault);
    assert_eq!(
        raw_tx(&doc, "demo-horizonte-tx-mercado").unwrap()["amount"],
        25990
    );
    // Sincronização seguinte não recria a revisão.
    let ov = sync(&vault, &runtime, &id, false, None).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["transactionsChanged"], 0);
    let pending = ov["reviews"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["status"].as_str() == Some("pending"))
        .count();
    assert_eq!(pending, 0);
}

#[test]
fn review_reject_keeps_local_and_does_not_recreate() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-horizonte");
    sync(&vault, &runtime, &id, false, None).unwrap();
    let ov = sync(&vault, &runtime, &id, false, None).unwrap();
    let review_id = ov["reviews"][0]["id"].as_str().unwrap().to_string();
    let ov = review_resolve(&vault, &runtime, &review_id, "reject").unwrap();
    assert_eq!(ov["reviews"][0]["status"], "rejected");
    let doc = document_of(&vault);
    assert_eq!(
        raw_tx(&doc, "demo-horizonte-tx-mercado").unwrap()["amount"],
        23456
    );
    let ov = sync(&vault, &runtime, &id, false, None).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["transactionsChanged"], 0);
    assert_eq!(ov["runs"][0]["counts"]["reviewsCreated"], 0);
}

#[test]
fn review_approve_blocked_when_local_edited() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-horizonte");
    sync(&vault, &runtime, &id, false, None).unwrap();
    let ov = sync(&vault, &runtime, &id, false, None).unwrap();
    let review_id = ov["reviews"][0]["id"].as_str().unwrap().to_string();

    let mut doc = document_of(&vault);
    let mut edited = raw_tx(&doc, "demo-horizonte-tx-mercado").unwrap().clone();
    edited["amount"] = json!(11111);
    vault
        .lock()
        .unwrap()
        .execute(json!({"type": "put", "collection": "transactions", "item": edited}))
        .unwrap();
    doc = document_of(&vault);
    assert_eq!(
        raw_tx(&doc, "demo-horizonte-tx-mercado").unwrap()["amount"],
        11111
    );

    assert!(review_resolve(&vault, &runtime, &review_id, "approve").is_err());
    let ov = overview(&vault, &runtime).unwrap();
    assert_eq!(ov["reviews"][0]["status"], "pending");
    let doc = document_of(&vault);
    assert_eq!(
        raw_tx(&doc, "demo-horizonte-tx-mercado").unwrap()["amount"],
        11111
    );
}

#[test]
fn backoff_and_force_with_stub() {
    assert_eq!(backoff_minutes(1), 5);
    assert_eq!(backoff_minutes(2), 10);
    assert_eq!(backoff_minutes(3), 20);
    assert_eq!(backoff_minutes(4), 40);
    assert_eq!(backoff_minutes(5), 60);
    assert_eq!(backoff_minutes(9), 60);

    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    let good = snap(
        vec![acc("acc-1", "Conta Stub", 90000)],
        vec![etx("tx-1", "acc-1", 1, "Despesa", 10000, "debit", "PIX")],
    );
    let stub = StubProvider::new(vec![
        Err(ProviderError::new(
            ProviderErrorKind::Transient,
            "NETWORK_ERROR",
            "falha temporária",
        )),
        Ok(good),
    ]);
    let result = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub);
    assert!(result.is_err());
    let ov = overview(&vault, &runtime).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["status"], "error");
    assert_eq!(conn["retryCount"], 1);
    assert!(!conn["nextRetryAt"].is_null());
    assert_eq!(ov["runs"][0]["status"], "failed");
    assert_eq!(ov["runs"][0]["errorCode"], "NETWORK_ERROR");

    // Sem force, não chama o provedor de novo.
    let result = sync_with_provider(&vault, &runtime, &id, false, "retry", &stub);
    assert!(result.is_err());
    assert_eq!(stub.remaining(), 1);
    assert_eq!(
        overview(&vault, &runtime).unwrap()["runs"][0]["status"],
        "blocked"
    );

    // Com force, ignora a espera e limpa o retry em caso de sucesso.
    let ov = sync_with_provider(&vault, &runtime, &id, true, "retry", &stub).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["status"], "active");
    assert_eq!(conn["retryCount"], 0);
    assert!(conn["nextRetryAt"].is_null());
    assert_eq!(ov["runs"][0]["status"], "success");
}

fn expire_demo_consent(vault: &SharedVault, connection_id: &str) {
    let guard = vault.lock().unwrap();
    guard
        .with_of_db(|db| {
            db.execute(
                "UPDATE open_finance_consents SET expires_at='2000-01-01T00:00:00.000Z' WHERE connection_id=?",
                [connection_id],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
        })
        .unwrap();
}

#[test]
fn expired_consent_detected_in_overview_and_sync() {
    // Detectado no overview...
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    expire_demo_consent(&vault, &id);
    let ov = overview(&vault, &runtime).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["status"], "reconnect_required");
    assert_eq!(conn["consent"]["status"], "expired");
    assert!(sync(&vault, &runtime, &id, true, None).is_err());

    // ...e diretamente no sync.
    let (_dir2, vault2, runtime2) = test_vault();
    let id2 = connect_demo(&vault2, &runtime2, "banco-aurora");
    expire_demo_consent(&vault2, &id2);
    assert!(sync(&vault2, &runtime2, &id2, false, None).is_err());
    let ov = overview(&vault2, &runtime2).unwrap();
    let conn = conn_of(&ov, &id2);
    assert_eq!(conn["consent"]["status"], "expired");
    assert_eq!(conn["status"], "reconnect_required");
    assert_eq!(ov["runs"][0]["status"], "blocked");
}

#[test]
fn revoke_and_reconnect_demo() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    sync(&vault, &runtime, &id, false, None).unwrap();
    let ov = revoke(&vault, &runtime, &id).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["status"], "revoked");
    assert_eq!(conn["consent"]["status"], "revoked");
    assert!(!conn["consent"]["revokedAt"].is_null());
    assert!(sync(&vault, &runtime, &id, true, None).is_err());

    let payload = reconnect(&vault, &runtime, &id).unwrap();
    assert_eq!(payload["connection"]["status"], "active");
    assert!(payload["authorizationUrl"].is_null());
    assert_eq!(payload["connection"]["consent"]["status"], "active");
    let ov = sync(&vault, &runtime, &id, false, None).unwrap();
    assert_eq!(conn_of(&ov, &id)["status"], "active");
}

#[test]
fn partial_sync_preserves_received_data() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    let mut partial = snap(
        vec![acc("acc-1", "Conta Stub", 90000)],
        vec![etx(
            "tx-1",
            "acc-1",
            1,
            "Despesa parcial",
            10000,
            "debit",
            "PIX",
        )],
    );
    partial.complete = false;
    partial.warnings = vec!["investimentos indisponíveis".into()];
    let stub = StubProvider::new(vec![Ok(partial)]);
    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["status"], "active");
    assert_eq!(conn["lastErrorCode"], "PARTIAL_SYNC");
    assert_eq!(ov["runs"][0]["status"], "partial");
    assert!(ov["runs"][0]["counts"]["warnings"].as_i64().unwrap() >= 1);
    assert_eq!(
        balance_by_account_name(&snapshot_of(&vault), "Conta Stub"),
        90000
    );
}

#[test]
fn duplicate_matches_local_unreconciled_entry() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    let first = snap(
        vec![acc("acc-1", "Conta Stub", 90000)],
        vec![etx(
            "tx-1",
            "acc-1",
            2,
            "Mercado Teste",
            10000,
            "debit",
            "CARD_PURCHASE",
        )],
    );
    let second = snap(
        vec![acc("acc-1", "Conta Stub", 75000)],
        vec![
            etx(
                "tx-1",
                "acc-1",
                2,
                "Mercado Teste",
                10000,
                "debit",
                "CARD_PURCHASE",
            ),
            etx(
                "tx-2",
                "acc-1",
                1,
                "Padaria",
                5000,
                "debit",
                "CARD_PURCHASE",
            ),
        ],
    );
    let stub = StubProvider::new(vec![Ok(first), Ok(second)]);
    sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();

    // Lançamento manual idêntico ao que o banco passará a mostrar como tx-2.
    let account_id = document_of(&vault)["accounts"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    vault
        .lock()
        .unwrap()
        .execute(json!({
            "type": "put", "collection": "transactions",
            "item": {"id": "manual-1", "kind": "expense", "accountId": account_id,
                     "amount": 5000, "date": days_ago(1), "description": "Padaria", "status": "realized"}
        }))
        .unwrap();

    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["autoMatches"], 1);
    let snap = snapshot_of(&vault);
    let padaria_realized = snap["transactions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| {
            t["description"].as_str() == Some("Padaria")
                && t["status"].as_str() != Some("cancelled")
        })
        .count();
    assert_eq!(padaria_realized, 1);
    assert_eq!(balance_by_account_name(&snap, "Conta Stub"), 75000);
}

#[test]
fn bill_payment_single_leg_becomes_transfer() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    let purchase = ExtTransaction {
        external_id: "card-tx-1".into(),
        account_external_id: "card-1".into(),
        card_external_id: Some("card-1".into()),
        date: days_ago(6),
        description: "Compra loja".into(),
        amount: 10000,
        direction: "debit".into(),
        operation_type: Some("PURCHASE".into()),
        ..Default::default()
    };
    let payment = ExtTransaction {
        external_id: "card-tx-2".into(),
        account_external_id: "card-1".into(),
        card_external_id: Some("card-1".into()),
        date: days_ago(1),
        description: "Pagamento de fatura".into(),
        amount: 10000,
        direction: "credit".into(),
        operation_type: Some("BILL_PAYMENT".into()),
        ..Default::default()
    };
    let snapshot = NormalizedSnapshot {
        institution_name: Some("Stub".into()),
        accounts: vec![acc("acc-1", "Conta Stub", 50000)],
        cards: vec![ExtCard {
            external_id: "card-1".into(),
            name: "Cartão Stub".into(),
            currency: "BRL".into(),
            limit: Some(100000),
            balance: Some(10000),
            brand: Some("VISA".into()),
            last4: Some("1111".into()),
            closing_day: Some(25),
            due_day: Some(5),
            bills: vec![
                json!({"externalId": "bill-1", "amount": 10000, "closingDate": days_ago(10), "dueDate": days_ago(-5)}),
            ],
        }],
        transactions: vec![purchase, payment],
        window_from: Some(days_ago(365)),
        complete: true,
        warnings: vec![],
        ..Default::default()
    };
    let stub = StubProvider::new(vec![Ok(snapshot)]);
    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["autoTransfers"], 1);
    let doc = document_of(&vault);
    let transfers: Vec<_> = doc["transactions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["kind"].as_str() == Some("transfer"))
        .collect();
    assert_eq!(transfers.len(), 1);
    assert_eq!(transfers[0]["amount"], 10000);
}

#[test]
fn unmatched_card_credit_is_not_income() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    let credit = ExtTransaction {
        external_id: "card-cred-1".into(),
        account_external_id: "card-1".into(),
        card_external_id: Some("card-1".into()),
        date: days_ago(1),
        description: "Crédito em conta".into(),
        amount: 3000,
        direction: "credit".into(),
        operation_type: Some("CREDIT".into()),
        ..Default::default()
    };
    let snapshot = NormalizedSnapshot {
        institution_name: Some("Stub".into()),
        accounts: vec![acc("acc-1", "Conta Stub", 50000)],
        cards: vec![ExtCard {
            external_id: "card-1".into(),
            name: "Cartão Stub".into(),
            currency: "BRL".into(),
            limit: Some(100000),
            balance: Some(0),
            brand: None,
            last4: None,
            closing_day: Some(25),
            due_day: Some(5),
            bills: vec![],
        }],
        transactions: vec![credit],
        window_from: Some(days_ago(365)),
        complete: true,
        warnings: vec![],
        ..Default::default()
    };
    let stub = StubProvider::new(vec![Ok(snapshot)]);
    sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    let doc = document_of(&vault);
    let tx = raw_tx(&doc, "card-cred-1").unwrap();
    // Cancelado: não entra em saldos nem em receitas do período.
    assert_eq!(tx["status"], "cancelled");
}

#[test]
fn transaction_missing_review_and_approve_removes_local() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    let first = snap(
        vec![acc("acc-1", "Conta Stub", 90000)],
        vec![etx("tx-1", "acc-1", 3, "Despesa", 10000, "debit", "PIX")],
    );
    let second = snap(vec![acc("acc-1", "Conta Stub", 90000)], vec![]);
    let stub = StubProvider::new(vec![Ok(first), Ok(second)]);
    sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    let missing: Vec<_> = ov["reviews"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| {
            r["kind"].as_str() == Some("transaction_missing")
                && r["status"].as_str() == Some("pending")
        })
        .collect();
    assert_eq!(missing.len(), 1);
    let review_id = missing[0]["id"].as_str().unwrap().to_string();
    review_resolve(&vault, &runtime, &review_id, "approve").unwrap();
    let doc = document_of(&vault);
    assert!(raw_tx(&doc, "tx-1").is_none());
}

#[test]
fn sync_policy_and_next_auto_sync() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    assert!(set_sync_policy(&vault, &runtime, &id, true, Some(7)).is_err());
    let ov = set_sync_policy(&vault, &runtime, &id, true, Some(6)).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["syncIntervalHours"], 6);
    assert!(!conn["nextAutoSyncAt"].is_null());

    let ov = sync(&vault, &runtime, &id, false, None).unwrap();
    let last_synced = conn_of(&ov, &id)["lastSyncedAt"]
        .as_str()
        .unwrap()
        .to_string();
    let ov = set_sync_policy(&vault, &runtime, &id, true, Some(12)).unwrap();
    let conn = conn_of(&ov, &id);
    let last = parse_rfc3339(&last_synced).unwrap();
    let next = parse_rfc3339(conn["nextAutoSyncAt"].as_str().unwrap()).unwrap();
    assert_eq!((next - last).num_hours(), 12);

    let ov = set_sync_policy(&vault, &runtime, &id, false, None).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["autoSyncEnabled"], false);
    assert!(conn["nextAutoSyncAt"].is_null());
}

struct FakeGateway {
    requests: Arc<Mutex<Vec<String>>>,
}

fn start_fake_gateway(
    responses: Vec<(u16, String)>,
) -> (String, FakeGateway, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let recorded = requests.clone();
    let handle = std::thread::spawn(move || {
        for (status, body) in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut raw: Vec<u8> = Vec::new();
            let mut buffer = [0u8; 4096];
            let header_end;
            loop {
                let read = stream.read(&mut buffer).unwrap();
                assert!(read > 0, "requisição vazia");
                raw.extend_from_slice(&buffer[..read]);
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
            }
            let headers = String::from_utf8_lossy(&raw[..header_end]).to_string();
            let length: usize = headers
                .lines()
                .find_map(|line| {
                    let lower = line.to_ascii_lowercase();
                    lower
                        .strip_prefix("content-length:")
                        .and_then(|v| v.trim().parse().ok())
                })
                .unwrap_or(0);
            while raw.len() < header_end + length {
                let read = stream.read(&mut buffer).unwrap();
                assert!(read > 0);
                raw.extend_from_slice(&buffer[..read]);
            }
            recorded
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&raw).to_string());
            let reason = if status == 200 { "OK" } else { "Error" };
            write!(
                stream,
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        }
    });
    (
        format!("http://127.0.0.1:{port}"),
        FakeGateway { requests },
        handle,
    )
}

#[test]
fn gateway_http_flow_with_fake_server() {
    let snapshot_body = json!({
        "institutionName": "Gateway Bank",
        "accounts": [{"externalId": "acc-1", "name": "Conta Gateway", "kind": "checking", "currency": "BRL", "balance": 150000}],
        "cards": [],
        "investments": [],
        "transactions": [
            {"externalId": "gw-tx-1", "accountExternalId": "acc-1", "date": days_ago(2), "description": "Salário", "amount": 150000, "direction": "credit", "operationType": "SALARY"},
            {"externalId": "gw-tx-2", "accountExternalId": "acc-1", "date": days_ago(1), "description": "Mercado", "amount": 10000, "direction": "debit", "operationType": "PIX"}
        ],
        "windowFrom": days_ago(365),
        "complete": true,
        "warnings": []
    })
    .to_string();
    let rate_limit = json!({"error": {"code": "RATE_LIMIT", "message": "muitas requisições", "kind": "rate_limit"}}).to_string();
    let consent_expired = json!({"error": {"code": "CONSENT_EXPIRED", "message": "consentimento vencido", "kind": "consent_expired"}}).to_string();
    let (url, gateway, server) = start_fake_gateway(vec![
        (200, json!({"institutions": [{"id": "gw-bank", "name": "Gateway Bank", "provider": "gateway", "isSandbox": true, "supports": ["accounts", "transactions", "cards", "investments"], "note": ""}]}).to_string()),
        (200, json!({"id": "remote-1", "status": "pending_authorization", "authorizationUrl": "https://gateway.example/authorize"}).to_string()),
        (200, json!({"id": "remote-1", "status": "active", "authorizationUrl": null, "expiresAt": "2030-01-01T00:00:00.000Z", "reason": null}).to_string()),
        (200, snapshot_body.clone()),
        (429, rate_limit),
        (200, snapshot_body.clone()),
        (401, consent_expired),
        (200, json!({"id": "remote-1", "status": "pending_authorization", "authorizationUrl": "https://gateway.example/reauthorize"}).to_string()),
        (200, json!({"id": "remote-1", "status": "active", "authorizationUrl": null, "expiresAt": "2030-06-01T00:00:00.000Z", "reason": null}).to_string()),
        (200, json!({"ok": true}).to_string()),
    ]);

    let (_dir, vault, runtime) = test_vault();
    configure_gateway(&vault, &runtime, &url, Some("gw-token".into())).unwrap();

    let catalog = catalog(&vault, &runtime, "gateway").unwrap();
    assert_eq!(catalog["institutions"][0]["id"], "gw-bank");

    let payload = connect(&vault, &runtime, "gateway", "gw-bank", all_perms()).unwrap();
    assert_eq!(
        payload["authorizationUrl"],
        "https://gateway.example/authorize"
    );
    assert_eq!(payload["connection"]["status"], "pending_authorization");
    let id = payload["connection"]["id"].as_str().unwrap().to_string();

    // Sincronizar antes da autorização é recusado sem tocar o gateway.
    assert!(sync(&vault, &runtime, &id, false, None).is_err());
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);

    let status = authorization_status(&vault, &runtime, &id).unwrap();
    assert_eq!(status["changed"], true);
    assert_eq!(status["connection"]["status"], "active");
    assert_eq!(status["connection"]["consent"]["status"], "active");

    let ov = sync(&vault, &runtime, &id, false, None).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["counts"]["accounts"], 1);
    assert_eq!(conn["counts"]["transactions"], 2);
    assert_eq!(
        balance_by_account_name(&snapshot_of(&vault), "Conta Gateway"),
        150000
    );

    // 429: erro transitório com backoff.
    assert!(sync(&vault, &runtime, &id, false, None).is_err());
    let ov = overview(&vault, &runtime).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["status"], "error");
    assert_eq!(conn["lastErrorCode"], "RATE_LIMIT");
    assert_eq!(conn["retryCount"], 1);
    assert!(!conn["nextRetryAt"].is_null());
    assert_eq!(ov["runs"][0]["errorCode"], "RATE_LIMIT");

    // Backoff respeitado sem force; com force sincroniza novamente.
    assert!(sync(&vault, &runtime, &id, false, None).is_err());
    let ov = sync(&vault, &runtime, &id, true, Some("retry")).unwrap();
    assert_eq!(conn_of(&ov, &id)["status"], "active");
    assert_eq!(ov["runs"][0]["counts"]["transactionsImported"], 0);

    // Erro de consentimento vencido leva a reconexão obrigatória.
    assert!(sync(&vault, &runtime, &id, true, None).is_err());
    let ov = overview(&vault, &runtime).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["status"], "reconnect_required");
    assert_eq!(conn["consent"]["status"], "expired");
    assert_eq!(ov["runs"][0]["errorCode"], "CONSENT_EXPIRED");

    // Reconexão pelo gateway volta a pendente e a nova autorização ativa.
    let payload = reconnect(&vault, &runtime, &id).unwrap();
    assert_eq!(
        payload["authorizationUrl"],
        "https://gateway.example/reauthorize"
    );
    assert_eq!(payload["connection"]["status"], "pending_authorization");
    assert_eq!(payload["connection"]["statusReason"], "reconnect");
    let status = authorization_status(&vault, &runtime, &id).unwrap();
    assert_eq!(status["connection"]["status"], "active");

    // Revogação local chama o DELETE do gateway e preserva os dados.
    let ov = revoke(&vault, &runtime, &id).unwrap();
    assert_eq!(conn_of(&ov, &id)["status"], "revoked");
    assert_eq!(conn_of(&ov, &id)["counts"]["transactions"], 2);

    server.join().unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 10);
    assert!(requests.iter().all(|r| r
        .to_ascii_lowercase()
        .contains("authorization: bearer gw-token")));
    assert!(requests[1].starts_with("POST /v1/connections "));
    assert!(requests[3].starts_with("POST /v1/connections/remote-1/sync"));
    assert!(requests[7].starts_with("POST /v1/connections/remote-1/reconnect"));
    assert!(requests[9].starts_with("DELETE /v1/connections/remote-1"));
}

fn stub_investment(balance: i64) -> ExtInvestment {
    ExtInvestment {
        external_id: "inv-1".into(),
        name: "CDB Stub".into(),
        kind_type: "FIXED_INCOME".into(),
        subtype: Some("CDB".into()),
        code: Some("CDBSTB".into()),
        isin: None,
        currency: "BRL".into(),
        balance: Some(balance),
        quantity: None,
        unit_price: None,
        amount_original: None,
        amount_withdrawal: None,
        due_date: None,
        rate_type: Some("CDI".into()),
        rate: Some("100".into()),
        fixed_annual_rate: None,
        issuer: Some("Banco Stub".into()),
        owner: None,
        reference_date: Some(today_local().to_string()),
    }
}

#[test]
fn investment_created_then_revalued_by_snapshot() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    let mut first = snap(vec![acc("acc-1", "Conta Stub", 100000)], vec![]);
    first.investments = vec![stub_investment(100000)];
    let mut second = snap(vec![acc("acc-1", "Conta Stub", 100000)], vec![]);
    second.investments = vec![stub_investment(110000)];
    let stub = StubProvider::new(vec![Ok(first), Ok(second)]);

    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["investmentsCreated"], 1);
    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["investmentsUpdated"], 1);

    let doc = document_of(&vault);
    assert_eq!(doc["investments"][0]["amount"], 110000);
    let valuations: Vec<_> = doc["investmentValuations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["amount"].as_i64() == Some(110000))
        .collect();
    assert_eq!(valuations.len(), 1);
}

struct BlockingProvider {
    started_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    release_rx: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

impl FinancialProvider for BlockingProvider {
    fn provider_id(&self) -> &str {
        "demo"
    }
    fn catalog(&self) -> std::result::Result<Vec<Institution>, ProviderError> {
        Ok(vec![])
    }
    fn create_connection(
        &self,
        _institution_id: &str,
        _permissions: &[String],
    ) -> std::result::Result<ProviderConnectionCreated, ProviderError> {
        Ok(ProviderConnectionCreated {
            status: "active".into(),
            ..Default::default()
        })
    }
    fn authorization_status(
        &self,
        _conn: &ProviderConnectionRef,
    ) -> std::result::Result<ProviderAuthStatus, ProviderError> {
        Ok(ProviderAuthStatus::default())
    }
    fn reconnect(
        &self,
        _conn: &ProviderConnectionRef,
    ) -> std::result::Result<ProviderConnectionCreated, ProviderError> {
        Ok(ProviderConnectionCreated::default())
    }
    fn revoke(&self, _conn: &ProviderConnectionRef) -> std::result::Result<(), ProviderError> {
        Ok(())
    }
    fn sync_snapshot(
        &self,
        _conn: &ProviderConnectionRef,
        _sync_sequence: u64,
    ) -> std::result::Result<NormalizedSnapshot, ProviderError> {
        if let Some(tx) = self.started_tx.lock().unwrap().take() {
            let _ = tx.send(());
        }
        if let Some(rx) = self.release_rx.lock().unwrap().take() {
            let _ = rx.recv();
        }
        Ok(snap(vec![acc("acc-1", "Conta Stub", 90000)], vec![]))
    }
}

#[test]
fn concurrent_sync_on_same_connection_is_rejected() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let provider = std::sync::Arc::new(BlockingProvider {
        started_tx: Mutex::new(Some(started_tx)),
        release_rx: Mutex::new(Some(release_rx)),
    });
    let thread_vault = vault.clone();
    let thread_runtime = runtime.clone();
    let thread_id = id.clone();
    let thread_provider = provider.clone();
    let handle = std::thread::spawn(move || {
        sync_with_provider(
            &thread_vault,
            &thread_runtime,
            &thread_id,
            false,
            "manual",
            thread_provider.as_ref(),
        )
    });
    started_rx.recv().unwrap();

    // Segunda sincronização da mesma conexão é recusada na hora, sem rede.
    let second = sync_with_provider(&vault, &runtime, &id, false, "manual", provider.as_ref());
    assert!(second.is_err());

    release_tx.send(()).unwrap();
    let first = handle.join().unwrap();
    assert!(first.is_ok());
}

#[test]
fn runs_and_reviews_are_limited_to_100_in_overview() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    {
        let guard = vault.lock().unwrap();
        guard
            .with_of_db(|db| {
                for index in 0..105 {
                    let started = format!("2026-01-01T00:{:02}:{:02}.000Z", index / 60, index % 60);
                    store::insert_run(
                        db,
                        None,
                        &id,
                        "manual",
                        "success",
                        &started,
                        Some(&started),
                        Some(1),
                        &RunCounts::default(),
                        None,
                        None,
                    )?;
                    let before = json!({"amount": 100, "description": "x"});
                    store::insert_review(
                        db,
                        &id,
                        "transaction_changed",
                        &format!("ext-{index}"),
                        None,
                        "Transação alterada",
                        "x",
                        &before,
                        None,
                        None,
                        None,
                    )?;
                }
                Ok::<(), String>(())
            })
            .unwrap();
    }
    let ov = overview(&vault, &runtime).unwrap();
    assert_eq!(ov["runs"].as_array().unwrap().len(), 100);
    assert_eq!(ov["reviews"].as_array().unwrap().len(), 100);
}

#[test]
fn stale_syncing_recovers_in_overview_but_active_guard_preserves_syncing() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    {
        let guard = vault.lock().unwrap();
        guard
            .with_of_db(|db| {
                db.execute(
                    "UPDATE open_finance_connections
                     SET status='syncing', status_reason='motivo-preso', retry_count=2,
                         last_synced_at='2026-01-01T00:00:00.000Z'
                     WHERE id=?",
                    [&id],
                )
                .map(|_| ())
                .map_err(|e| e.to_string())
            })
            .unwrap();
    }
    assert!(!runtime.is_syncing(&id));

    // Com o guard ativo, o overview continua mostrando `syncing`.
    let _guard = runtime
        .try_acquire_sync(&id)
        .expect("guard de sync adquirido para o teste");
    assert!(runtime.is_syncing(&id));
    let ov = overview(&vault, &runtime).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["status"], "syncing");
    assert_eq!(conn["statusReason"], "motivo-preso");
    drop(_guard);
    assert!(!runtime.is_syncing(&id));

    // Sem guard (sync órfã de um processo encerrado), volta a `active`
    // preservando retry e última sincronização.
    let ov = overview(&vault, &runtime).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["status"], "active");
    assert!(conn["statusReason"].is_null());
    assert_eq!(conn["retryCount"], 2);
    assert_eq!(conn["lastSyncedAt"], "2026-01-01T00:00:00.000Z");
}

#[test]
fn institution_name_sanitization() {
    assert_eq!(sanitize_institution_name(None), "");
    assert_eq!(sanitize_institution_name(Some("   ")), "");
    assert_eq!(
        sanitize_institution_name(Some("  Banco\n\tExemplo  ")),
        "Banco Exemplo"
    );
    assert_eq!(sanitize_institution_name(Some("601")), "601");
    let long = "a".repeat(200);
    assert_eq!(sanitize_institution_name(Some(&long)).chars().count(), 120);
}

#[test]
fn gateway_connect_persists_institution_name() {
    let (url, gateway, server) = start_fake_gateway(vec![
        (
            200,
            json!({"id": "remote-9", "status": "pending_authorization", "authorizationUrl": "https://gateway.example/auth"})
                .to_string(),
        ),
        (
            200,
            json!({"id": "remote-10", "status": "pending_authorization", "authorizationUrl": "https://gateway.example/auth2"})
                .to_string(),
        ),
    ]);
    let (_dir, vault, runtime) = test_vault();
    configure_gateway(&vault, &runtime, &url, Some("gw-token".into())).unwrap();

    let payload = connect_with_name(
        &vault,
        &runtime,
        "gateway",
        "601",
        all_perms(),
        Some("  Banco Exemplo\n"),
    )
    .unwrap();
    assert_eq!(payload["connection"]["institutionName"], "Banco Exemplo");
    assert_eq!(payload["connection"]["status"], "pending_authorization");
    let id = payload["connection"]["id"].as_str().unwrap().to_string();
    let ov = overview(&vault, &runtime).unwrap();
    assert_eq!(conn_of(&ov, &id)["institutionName"], "Banco Exemplo");

    // Nome vazio/ausente cai no comportamento anterior (o próprio id).
    let payload =
        connect_with_name(&vault, &runtime, "gateway", "602", all_perms(), Some("   ")).unwrap();
    assert_eq!(payload["connection"]["institutionName"], "602");

    server.join().unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].contains("\"institutionId\":\"601\""));
}

#[test]
fn negative_card_balance_becomes_positive_local_credit() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    let snapshot = NormalizedSnapshot {
        institution_name: Some("Stub".into()),
        accounts: vec![acc("acc-1", "Conta Stub", 50000)],
        cards: vec![ExtCard {
            external_id: "card-1".into(),
            name: "Cartão Stub".into(),
            currency: "BRL".into(),
            limit: Some(100000),
            // Dívida negativa: crédito/estorno excedente no provedor.
            balance: Some(-5000),
            brand: None,
            last4: None,
            closing_day: Some(25),
            due_day: Some(5),
            bills: vec![],
        }],
        transactions: vec![],
        window_from: Some(days_ago(365)),
        complete: true,
        warnings: vec![],
        ..Default::default()
    };
    let stub = StubProvider::new(vec![Ok(snapshot)]);
    sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    assert_eq!(
        balance_by_account_name(&snapshot_of(&vault), "Cartão Stub"),
        5000
    );
    assert_eq!(
        balance_by_account_name(&snapshot_of(&vault), "Conta Stub"),
        50000
    );
}

fn eloan(external_id: &str, principal: i64, rate_bps: &str, term: i64, outstanding: i64) -> ExtLoan {
    ExtLoan {
        external_id: external_id.into(),
        name: Some("Financiamento Stub".into()),
        account_external_id: Some("acc-1".into()),
        kind_type: Some("FINANCING".into()),
        principal: Some(principal),
        outstanding_balance: Some(outstanding),
        annual_rate_bps: Some(rate_bps.into()),
        term_months: Some(term),
        paid_installments: None,
        system: Some("price".into()),
        currency: "BRL".into(),
        start_date: Some(days_ago(30)),
        due_day: Some(15),
        next_due_date: Some(days_ago(-5)),
        final_due_date: Some("2029-01-15".into()),
        status: Some("ACTIVE".into()),
    }
}

fn snap_with_loans(loans: Vec<ExtLoan>) -> NormalizedSnapshot {
    NormalizedSnapshot {
        institution_name: Some("Stub".into()),
        accounts: vec![acc("acc-1", "Conta Stub", 50000)],
        loans,
        window_from: Some(days_ago(365)),
        complete: true,
        warnings: vec![],
        ..Default::default()
    }
}

fn loan_accounts(doc: &Value) -> Vec<Value> {
    doc["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["type"].as_str() == Some("loan"))
        .cloned()
        .collect()
}

#[test]
fn loan_sync_creates_loan_account_once_and_is_idempotent() {
    let (_dir, vault, runtime) = test_vault();
    // Permissões incluem `loans` via all_perms()/PERMISSIONS.
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    let loan = eloan("loan-1", 1_200_000, "1200", 12, 1_050_000);
    let stub = StubProvider::new(vec![
        Ok(snap_with_loans(vec![loan.clone()])),
        Ok(snap_with_loans(vec![loan.clone()])),
    ]);
    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    let conn = conn_of(&ov, &id);
    assert_eq!(conn["counts"]["loans"], 1);
    assert_eq!(ov["runs"][0]["counts"]["loansCreated"], 1);
    let doc = document_of(&vault);
    let loans = loan_accounts(&doc);
    assert_eq!(loans.len(), 1);
    assert_eq!(loans[0]["name"], "Financiamento Stub");
    assert_eq!(loans[0]["loanPrincipal"], 1_200_000);
    assert_eq!(loans[0]["loanAnnualRateBps"], 1200);
    assert_eq!(loans[0]["loanTermMonths"], 12);
    assert_eq!(loans[0]["loanStartDate"], json!(days_ago(30)));
    assert_eq!(loans[0]["loanDueDay"], 15);

    // Reimportação idêntica: nada criado/duplicado, nenhuma revisão.
    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["loansCreated"], 0);
    assert_eq!(ov["runs"][0]["counts"]["loansUpdated"], 0);
    assert_eq!(ov["runs"][0]["counts"]["reviewsCreated"], 0);
    assert_eq!(loan_accounts(&document_of(&vault)).len(), 1);
    assert_eq!(conn_of(&ov, &id)["counts"]["loans"], 1);

    // Saldo devedor calculado entra nos passivos sem virar caixa.
    let snap = snapshot_of(&vault);
    let loan_row = snap["portfolio"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"].as_str() == Some("loan"))
        .expect("linha loan no patrimônio");
    assert!(loan_row["outstandingBalance"].as_i64().unwrap() > 0);
}

#[test]
fn loan_sync_without_terms_falls_back_to_linked_liability_and_updates_safely() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    // Sem taxa/prazo/início: não há cronograma confiável → passivo manual.
    let mut loan = eloan("loan-2", 800_000, "1200", 12, 700_000);
    loan.annual_rate_bps = None;
    loan.term_months = None;
    loan.start_date = None;
    let mut loan2 = loan.clone();
    loan2.outstanding_balance = Some(650_000);
    let stub = StubProvider::new(vec![
        Ok(snap_with_loans(vec![loan])),
        Ok(snap_with_loans(vec![loan2])),
    ]);
    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["loansCreated"], 1);
    assert!(ov["runs"][0]["counts"]["warnings"].as_i64().unwrap() >= 1);
    let doc = document_of(&vault);
    assert_eq!(loan_accounts(&doc).len(), 0);
    let liabilities: Vec<_> = doc["assets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["kind"].as_str() == Some("liability"))
        .collect();
    assert_eq!(liabilities.len(), 1);
    assert_eq!(liabilities[0]["amount"], 700_000);

    // Novo saldo do provedor atualiza o passivo sem duplicar nem revisar.
    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["loansCreated"], 0);
    assert_eq!(ov["runs"][0]["counts"]["loansUpdated"], 1);
    assert_eq!(ov["runs"][0]["counts"]["reviewsCreated"], 0);
    let doc = document_of(&vault);
    let liabilities: Vec<_> = doc["assets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["kind"].as_str() == Some("liability"))
        .collect();
    assert_eq!(liabilities.len(), 1);
    assert_eq!(liabilities[0]["amount"], 650_000);
}

#[test]
fn loan_terms_change_becomes_review_approve_applies_reject_keeps() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    let first = eloan("loan-3", 1_200_000, "1200", 12, 1_050_000);
    let changed = eloan("loan-3", 900_000, "1000", 24, 900_000);
    // 1ª sync cria; 2ª detecta mudança (revisão); 3ª não duplica a revisão.
    let stub = StubProvider::new(vec![
        Ok(snap_with_loans(vec![first.clone()])),
        Ok(snap_with_loans(vec![changed.clone()])),
        Ok(snap_with_loans(vec![changed.clone()])),
    ]);
    sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["reviewsCreated"], 1);
    // Local não foi sobrescrito.
    let doc = document_of(&vault);
    assert_eq!(loan_accounts(&doc)[0]["loanPrincipal"], 1_200_000);
    let pending: Vec<_> = ov["reviews"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["kind"].as_str() == Some("loan_changed") && r["status"].as_str() == Some("pending"))
        .collect();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["before"]["principal"], 1_200_000);
    assert_eq!(pending[0]["after"]["principal"], 900_000);

    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["reviewsCreated"], 0);

    // Aprovar aplica os novos termos na mesma conta vinculada.
    let review_id = pending[0]["id"].as_str().unwrap().to_string();
    review_resolve(&vault, &runtime, &review_id, "approve").unwrap();
    let doc = document_of(&vault);
    let loans = loan_accounts(&doc);
    assert_eq!(loans.len(), 1);
    assert_eq!(loans[0]["loanPrincipal"], 900_000);
    assert_eq!(loans[0]["loanAnnualRateBps"], 1000);
    assert_eq!(loans[0]["loanTermMonths"], 24);
    assert_eq!(conn_of(&overview(&vault, &runtime).unwrap(), &id)["counts"]["loans"], 1);
    let _ = ov; // (overview já consultado acima)
}

#[test]
fn loan_review_reject_keeps_local_terms_and_does_not_recreate() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    let first = eloan("loan-4", 1_200_000, "1200", 12, 1_050_000);
    let changed = eloan("loan-4", 900_000, "1000", 24, 900_000);
    let stub = StubProvider::new(vec![
        Ok(snap_with_loans(vec![first])),
        Ok(snap_with_loans(vec![changed.clone()])),
        Ok(snap_with_loans(vec![changed])),
    ]);
    sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    let review = ov["reviews"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"].as_str() == Some("loan_changed"))
        .unwrap()
        .clone();
    review_resolve(&vault, &runtime, review["id"].as_str().unwrap(), "reject").unwrap();
    let doc = document_of(&vault);
    assert_eq!(loan_accounts(&doc)[0]["loanPrincipal"], 1_200_000);

    // Rejeitada é reconhecida como vista: não recria revisão.
    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["reviewsCreated"], 0);
}

#[test]
fn loan_sync_requires_loans_permission() {
    let (_dir, vault, runtime) = test_vault();
    // Conexão só com `accounts`: snapshot com loans é ignorado no desktop.
    let payload = connect(
        &vault,
        &runtime,
        "demo",
        "banco-aurora",
        vec!["accounts".into()],
    )
    .unwrap();
    let id = payload["connection"]["id"].as_str().unwrap().to_string();
    let stub = StubProvider::new(vec![Ok(snap_with_loans(vec![eloan(
        "loan-5",
        1_200_000,
        "1200",
        12,
        1_050_000,
    )]))]);
    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    assert_eq!(ov["runs"][0]["counts"]["loansCreated"], 0);
    assert_eq!(loan_accounts(&document_of(&vault)).len(), 0);
    assert_eq!(conn_of(&ov, &id)["counts"]["loans"], 0);
}

#[test]
fn demo_provider_includes_credit_operation() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-horizonte");
    let ov = sync(&vault, &runtime, &id, false, Some("manual")).unwrap();
    assert_eq!(conn_of(&ov, &id)["counts"]["loans"], 1);
    let doc = document_of(&vault);
    assert_eq!(loan_accounts(&doc).len(), 1);
    // Segunda sincronização demo não duplica a operação de crédito.
    sync(&vault, &runtime, &id, false, Some("manual")).unwrap();
    assert_eq!(loan_accounts(&document_of(&vault)).len(), 1);
}

#[test]
fn loan_review_approve_switches_liability_to_loan_account() {
    let (_dir, vault, runtime) = test_vault();
    let id = connect_demo(&vault, &runtime, "banco-aurora");
    // Primeiro sem taxa/prazo/início (passivo manual); depois completo.
    let mut incomplete = eloan("loan-6", 800_000, "1200", 12, 700_000);
    incomplete.annual_rate_bps = None;
    incomplete.term_months = None;
    incomplete.start_date = None;
    let complete = eloan("loan-6", 800_000, "1200", 12, 700_000);
    let stub = StubProvider::new(vec![
        Ok(snap_with_loans(vec![incomplete])),
        Ok(snap_with_loans(vec![complete])),
    ]);
    sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    let doc = document_of(&vault);
    assert_eq!(loan_accounts(&doc).len(), 0);
    assert_eq!(
        doc["assets"].as_array().unwrap().iter().filter(|a| a["kind"].as_str() == Some("liability")).count(),
        1
    );

    let ov = sync_with_provider(&vault, &runtime, &id, false, "manual", &stub).unwrap();
    let review = ov["reviews"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"].as_str() == Some("loan_changed") && r["status"].as_str() == Some("pending"))
        .expect("revisão de troca de categoria")
        .clone();
    review_resolve(&vault, &runtime, review["id"].as_str().unwrap(), "approve").unwrap();

    let doc = document_of(&vault);
    let loans = loan_accounts(&doc);
    assert_eq!(loans.len(), 1);
    assert_eq!(loans[0]["loanPrincipal"], 800_000);
    assert_eq!(
        doc["assets"].as_array().unwrap().iter().filter(|a| a["kind"].as_str() == Some("liability")).count(),
        0
    );
    assert!(doc["syncTombstones"].as_array().unwrap().iter().any(|t| {
        t["collection"] == "assets"
    }));
    assert_eq!(conn_of(&overview(&vault, &runtime).unwrap(), &id)["counts"]["loans"], 1);
}

#[test]
fn map_account_type_preserves_payment_and_international() {
    assert_eq!(map_account_type("payment"), "payment");
    assert_eq!(map_account_type("pagamento"), "payment");
    assert_eq!(map_account_type("conta_pagamento"), "payment");
    assert_eq!(map_account_type("conta de pagamento"), "payment");
    assert_eq!(map_account_type(" Payment "), "payment");
    assert_eq!(map_account_type("international"), "international");
    assert_eq!(map_account_type("internacional"), "international");
    assert_eq!(map_account_type("conta_internacional"), "international");
    assert_eq!(map_account_type("savings"), "savings");
    assert_eq!(map_account_type("poupança"), "savings");
    assert_eq!(map_account_type("credit"), "credit");
    assert_eq!(map_account_type("checking"), "checking");
    assert_eq!(map_account_type("desconhecido-xyz"), "checking");
    assert_eq!(map_account_type(""), "checking");
}

// ---------- Pluggy direto (sem gateway externo) ----------

struct FakePluggy {
    base_url: String,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for FakePluggy {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl FakePluggy {
    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn start_fake_pluggy(routes: Vec<(&str, u16, Value)>) -> FakePluggy {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let recorded = requests.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();
    let mut routes: Vec<(String, u16, String)> = routes
        .into_iter()
        .map(|(key, status, body)| (key.to_string(), status, body.to_string()))
        .collect();
    let handle = std::thread::spawn(move || loop {
        if stop_flag.load(Ordering::SeqCst) {
            break;
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                handle_fake_pluggy_request(&mut stream, &mut routes, &recorded);
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => break,
        }
    });
    FakePluggy {
        base_url: format!("http://127.0.0.1:{port}"),
        requests,
        stop,
        handle: Some(handle),
    }
}

fn handle_fake_pluggy_request(
    stream: &mut std::net::TcpStream,
    routes: &mut Vec<(String, u16, String)>,
    recorded: &Arc<Mutex<Vec<String>>>,
) {
    use std::time::Duration;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut raw: Vec<u8> = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let read = match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        raw.extend_from_slice(&buffer[..read]);
        if raw.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    if raw.is_empty() {
        return;
    }
    let header_end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|position| position + 4)
        .unwrap_or(raw.len());
    let headers = String::from_utf8_lossy(&raw[..header_end]).to_string();
    let length: usize = headers
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .strip_prefix("content-length:")
                .and_then(|value| value.trim().parse().ok())
        })
        .unwrap_or(0);
    while raw.len() < header_end + length {
        let read = match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        raw.extend_from_slice(&buffer[..read]);
    }
    let request_text = String::from_utf8_lossy(&raw).to_string();
    recorded.lock().unwrap().push(request_text.clone());
    let first_line = request_text.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let path = target.split('?').next().unwrap_or("/");
    let key = format!("{method} {path}");
    let found = routes.iter().position(|(route_key, _, _)| route_key == &key);
    let (status, body) = if let Some(index) = found {
        let (_, status, body) = routes.remove(index);
        (status, body)
    } else if method == "POST" && path == "/auth" {
        (200, json!({"apiKey": "pluggy-api-key-teste"}).to_string())
    } else {
        (
            500,
            json!({"error": "unmatched", "key": key}).to_string(),
        )
    };
    let reason = if (200..300).contains(&status) {
        "OK"
    } else {
        "Error"
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.flush();
}

fn direct_runtime(base_url: &str) -> OpenFinanceRuntime {
    let key_store: Arc<dyn crate::ai::keyring::KeyStore> =
        Arc::new(crate::ai::keyring::MemoryKeyStore::new());
    OpenFinanceRuntime::with_key_store(key_store).with_pluggy_base_url(base_url)
}

#[test]
fn pluggy_direct_credentials_use_os_keystore_not_vault_or_backup() {
    use crate::ai::keyring::{KeyStore, MemoryKeyStore, UnavailableKeyStore};

    let (dir, vault, _) = test_vault();
    let shared_store = Arc::new(MemoryKeyStore::new());
    let key_store: Arc<dyn KeyStore> = shared_store.clone();
    let runtime = OpenFinanceRuntime::with_key_store(key_store);
    let ov = overview(&vault, &runtime).unwrap();
    assert_eq!(ov["settings"]["hasPluggyCredentials"], false);
    assert_eq!(ov["providers"][2]["id"], "pluggy");
    assert_eq!(ov["providers"][2]["configured"], false);
    assert!(catalog(&vault, &runtime, "pluggy").is_err());
    assert!(configure_pluggy(&vault, &runtime, None, None).is_err());
    assert!(configure_pluggy(
        &vault,
        &runtime,
        Some("".into()),
        Some("segredo-sem-id".into())
    )
    .is_err());
    assert!(configure_pluggy(
        &vault,
        &runtime,
        Some("id com espaco".into()),
        Some("segredo".into())
    )
    .is_err());

    let ov = configure_pluggy(
        &vault,
        &runtime,
        Some("client-id-teste".into()),
        Some("client-secret-super".into()),
    )
    .unwrap();
    assert_eq!(ov["settings"]["hasPluggyCredentials"], true);
    assert_eq!(ov["providers"][2]["configured"], true);
    assert!(!ov.to_string().contains("client-id-teste"));
    assert!(!ov.to_string().contains("client-secret-super"));
    assert_eq!(
        shared_store
            .get(PLUGGY_CLIENT_ID_KEY)
            .unwrap()
            .unwrap()
            .as_str(),
        "client-id-teste"
    );
    assert_eq!(
        shared_store
            .get(PLUGGY_CLIENT_SECRET_KEY)
            .unwrap()
            .unwrap()
            .as_str(),
        "client-secret-super"
    );

    // Segredo não entra no arquivo de backup `.patrimonio`.
    let backup_path = dir.path().join("pluggy-backup.patrimonio");
    vault.lock().unwrap().backup(&backup_path).unwrap();
    let bytes = std::fs::read(&backup_path).unwrap();
    assert!(!bytes
        .windows(b"client-secret-super".len())
        .any(|window| window == b"client-secret-super"));

    // Trocar apenas o secret preserva o Client ID existente.
    configure_pluggy(&vault, &runtime, None, Some("novo-secret".into())).unwrap();
    assert_eq!(
        shared_store
            .get(PLUGGY_CLIENT_ID_KEY)
            .unwrap()
            .unwrap()
            .as_str(),
        "client-id-teste"
    );
    assert_eq!(
        shared_store
            .get(PLUGGY_CLIENT_SECRET_KEY)
            .unwrap()
            .unwrap()
            .as_str(),
        "novo-secret"
    );

    // `clear()` (bloqueio do espaço) limpa só a memória; o cofre do SO
    // continua fornecendo as credenciais em uma nova instância.
    runtime.clear();
    let ov = overview(&vault, &runtime).unwrap();
    assert_eq!(ov["settings"]["hasPluggyCredentials"], true);
    let shared_again: Arc<dyn KeyStore> = shared_store.clone();
    let runtime2 = OpenFinanceRuntime::with_key_store(shared_again);
    let ov = overview(&vault, &runtime2).unwrap();
    assert_eq!(ov["settings"]["hasPluggyCredentials"], true);

    let ov = clear_pluggy_credentials(&vault, &runtime2).unwrap();
    assert_eq!(ov["settings"]["hasPluggyCredentials"], false);
    assert!(shared_store.get(PLUGGY_CLIENT_ID_KEY).unwrap().is_none());
    assert!(shared_store.get(PLUGGY_CLIENT_SECRET_KEY).unwrap().is_none());

    // Cofre indisponível: funciona na memória da sessão e avisa no overview.
    let unavailable: Arc<dyn KeyStore> = Arc::new(UnavailableKeyStore);
    let runtime3 = OpenFinanceRuntime::with_key_store(unavailable);
    let ov = configure_pluggy(
        &vault,
        &runtime3,
        Some("id-memoria".into()),
        Some("secret-memoria".into()),
    )
    .unwrap();
    assert_eq!(ov["settings"]["hasPluggyCredentials"], true);
    assert_eq!(ov["settings"]["pluggyKeyStore"]["available"], false);
    assert!(ov["settings"]["pluggyKeyStore"]["warning"].is_string());
    runtime3.clear();
    assert_eq!(
        overview(&vault, &runtime3).unwrap()["settings"]["hasPluggyCredentials"],
        false
    );
}

#[test]
fn pluggy_direct_full_flow_with_fake_server() {
    use crate::ai::keyring::{KeyStore, MemoryKeyStore};

    let connector = json!({
        "id": 201,
        "name": "Banco Pluggy",
        "isSandbox": false,
        "isOpenFinance": true,
        "products": ["ACCOUNTS", "TRANSACTIONS", "CREDIT_CARDS", "INVESTMENTS", "LOANS"]
    });
    let item = json!({
        "id": "item-1",
        "status": "UPDATED",
        "executionStatus": "SUCCESS",
        "consentExpiresAt": "2030-01-01T00:00:00.000Z",
        "connector": {"id": 201, "name": "Banco Pluggy"}
    });
    let accounts = json!({
        "results": [
            {
                "id": "acc-1", "type": "BANK", "subtype": "CHECKING_ACCOUNT",
                "name": "Conta Corrente", "balance": 1500.50, "currencyCode": "BRL",
                "owner": "Titular", "number": "123"
            },
            {
                "id": "acc-save", "type": "BANK", "subtype": "SAVINGS_ACCOUNT",
                "name": "Poupança", "balance": 200.25, "currencyCode": "BRL",
                "owner": "Titular", "number": "456"
            },
            {
                "id": "card-1", "type": "CREDIT", "subtype": "CREDIT_CARD",
                "name": "Cartão Exemplo", "balance": -250.00, "currencyCode": "BRL",
                "number": "xxxx1234",
                "creditData": {
                    "brand": "Visa", "creditLimit": 5000,
                    "balanceCloseDate": "2026-12-03T00:00:00.000Z",
                    "balanceDueDate": "2026-12-10T00:00:00.000Z"
                }
            }
        ],
        "totalPages": 1
    });
    let bill = json!({
        "results": [{
            "id": "bill-1",
            "dueDate": "2026-12-10T00:00:00.000Z",
            "billClosingDate": "2026-12-03T00:00:00.000Z",
            "totalAmount": 250.00,
            "totalAmountCurrencyCode": "BRL",
            "payments": [{
                "id": "pay-1",
                "paymentDate": "2026-11-10T00:00:00.000Z",
                "amount": 100.005
            }]
        }],
        "totalPages": 1
    });
    let tx_page_1 = json!({
        "results": [
            {
                "id": "tx-1", "date": "2026-12-20T00:00:00.000Z", "amount": -45.70,
                "type": "DEBIT", "status": "POSTED", "description": "Mercado",
                "operationType": "PIX"
            },
            {
                "id": "tx-pending", "date": "2026-12-21T00:00:00.000Z", "amount": -1.00,
                "type": "DEBIT", "status": "PENDING", "description": "Pendente"
            }
        ],
        "next": "https://api.pluggy.ai/v2/transactions?after=cursor-1"
    });
    let tx_page_2 = json!({
        "results": [{
            "id": "tx-2", "date": "2026-12-19T00:00:00.000Z", "amount": 19.99,
            "type": "CREDIT", "status": "POSTED", "description": "Estorno"
        }],
        "next": null
    });
    let card_txs = json!({
        "results": [
            {
                "id": "card-tx-1", "date": "2026-12-18T00:00:00.000Z", "amount": 120.50,
                "type": "CREDIT", "status": "POSTED", "description": "Compra",
                "creditCardMetadata": {"installmentNumber": 1, "totalInstallments": 2, "billId": "bill-1"}
            }
        ],
        "next": null
    });
    let loans = json!({
        "results": [{
            "id": "loan-1",
            "name": "Financiamento Imobiliário",
            "accountId": "acc-1",
            "type": "FINANCING",
            "balance": -10500.50,
            "currencyCode": "BRL",
            "status": "ACTIVE",
            "creditData": {
                "principalAmount": 12000,
                "interestRate": 12.5,
                "totalInstallments": 12,
                "disbursementDate": "2026-01-10T00:00:00.000Z",
                "nextDueDate": "2027-01-15T00:00:00.000Z",
                "system": "SAC"
            }
        }],
        "totalPages": 1
    });
    let investments = json!({
        "results": [{
            "id": "inv-1", "name": "CDB Exemplo", "type": "FIXED_INCOME",
            "subtype": "CDB", "balance": 1000, "currencyCode": "BRL",
            "annualRate": 12.5, "date": "2026-12-22T00:00:00.000Z"
        }],
        "next": null
    });
    let fake = start_fake_pluggy(vec![
        (
            "GET /connectors",
            200,
            json!({"results": [connector.clone()], "totalPages": 1}),
        ),
        ("GET /connectors/201", 200, connector.clone()),
        ("GET /connectors/201", 200, connector.clone()),
        ("GET /connectors/201", 200, connector.clone()),
        (
            "POST /connect_token",
            200,
            json!({"accessToken": "connect-token-1"}),
        ),
        (
            "POST /connect_token",
            200,
            json!({"accessToken": "connect-token-2"}),
        ),
        ("GET /items/item-1", 200, item.clone()),
        ("GET /items/item-1", 200, item.clone()),
        ("GET /items/item-1", 200, item.clone()),
        ("GET /items/item-1", 200, item.clone()),
        ("GET /items/item-1", 200, item.clone()),
        ("GET /accounts", 200, accounts),
        ("GET /bills", 200, bill),
        ("GET /v2/transactions", 200, tx_page_1),
        ("GET /v2/transactions", 200, tx_page_2),
        ("GET /v2/transactions", 200, json!({"results": [], "next": null})),
        ("GET /v2/transactions", 200, card_txs),
        ("GET /loans", 200, loans),
        ("GET /v2/investments", 200, investments),
        ("DELETE /items/item-1", 200, json!({"ok": true})),
    ]);

    let (_dir, vault, _) = test_vault();
    let key_store: Arc<dyn KeyStore> = Arc::new(MemoryKeyStore::new());
    let runtime = OpenFinanceRuntime::with_key_store(key_store)
        .with_pluggy_base_url(&fake.base_url);
    configure_pluggy(
        &vault,
        &runtime,
        Some("client-id-teste".into()),
        Some("client-secret-teste".into()),
    )
    .unwrap();

    let test = test_pluggy(&runtime).unwrap();
    assert_eq!(test["ok"], true);

    let cat = catalog(&vault, &runtime, "pluggy").unwrap();
    assert_eq!(cat["provider"], "pluggy");
    assert_eq!(cat["institutions"][0]["id"], "201");
    assert_eq!(cat["institutions"][0]["provider"], "pluggy");
    assert_eq!(cat["institutions"][0]["name"], "Banco Pluggy");

    let payload = connect_with_name(
        &vault,
        &runtime,
        "pluggy",
        "201",
        all_perms(),
        Some("Banco Pluggy"),
    )
    .unwrap();
    assert_eq!(payload["connection"]["provider"], "pluggy");
    assert_eq!(payload["connection"]["status"], "pending_authorization");
    assert_eq!(payload["connection"]["institutionName"], "Banco Pluggy");
    assert!(payload["authorizationUrl"].is_null());
    let connection_id = payload["connection"]["id"].as_str().unwrap().to_string();

    // Sincronizar antes de autorizar é recusado sem tocar a Pluggy.
    let before_auth = fake.requests().len();
    assert!(sync(&vault, &runtime, &connection_id, false, None).is_err());
    assert_eq!(fake.requests().len(), before_auth);

    let auth = pluggy_authorization(&vault, &runtime, &connection_id).unwrap();
    assert_eq!(auth["connectToken"], "connect-token-1");
    assert_eq!(auth["includeSandbox"], false);
    assert_eq!(auth["update"], false);

    let completed =
        complete_pluggy_connection(&vault, &runtime, &connection_id, "item-1").unwrap();
    assert_eq!(completed["connection"]["status"], "active");
    assert_eq!(completed["connection"]["consent"]["status"], "active");
    assert_eq!(
        completed["connection"]["consent"]["expiresAt"],
        "2030-01-01T00:00:00.000Z"
    );

    let ov = sync(&vault, &runtime, &connection_id, false, Some("manual")).unwrap();
    let conn = conn_of(&ov, &connection_id);
    assert_eq!(conn["status"], "active");
    assert_eq!(conn["counts"]["accounts"], 2);
    assert_eq!(conn["counts"]["cards"], 1);
    assert_eq!(conn["counts"]["loans"], 1);
    assert_eq!(conn["counts"]["investments"], 1);
    assert_eq!(conn["counts"]["transactions"], 3);
    assert_eq!(ov["runs"][0]["status"], "success");
    assert_eq!(ov["runs"][0]["counts"]["transactionsImported"], 3);

    let snap = snapshot_of(&vault);
    assert_eq!(
        balance_by_account_name(&snap, "Conta Corrente"),
        150050
    );
    assert_eq!(balance_by_account_name(&snap, "Poupança"), 20025);
    let doc = document_of(&vault);
    let pix = raw_tx(&doc, "tx-1").unwrap();
    assert_eq!(pix["amount"], 4570);
    assert_eq!(pix["kind"], "expense");
    assert_eq!(raw_tx(&doc, "tx-2").unwrap()["kind"], "income");
    assert_eq!(raw_tx(&doc, "card-tx-1").unwrap()["amount"], 12050);
    assert!(raw_tx(&doc, "tx-pending").is_none());
    assert_eq!(loan_accounts(&doc).len(), 1);
    assert_eq!(loan_accounts(&doc)[0]["loanPrincipal"], 1_200_000);
    let inv = doc["investments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|investment| investment["name"] == "CDB Exemplo")
        .expect("investimento importado");
    assert_eq!(inv["amount"], 100_000);

    let status = authorization_status(&vault, &runtime, &connection_id).unwrap();
    assert_eq!(status["connection"]["status"], "active");
    assert_eq!(status["changed"], false);

    // Reconexão com item válido reutiliza o itemId no Connect Token.
    let pending = reconnect(&vault, &runtime, &connection_id).unwrap();
    assert_eq!(pending["connection"]["status"], "pending_authorization");
    assert_eq!(pending["connection"]["statusReason"], "reconnect");
    assert!(pending["authorizationUrl"].is_null());
    let auth2 = pluggy_authorization(&vault, &runtime, &connection_id).unwrap();
    assert_eq!(auth2["connectToken"], "connect-token-2");
    assert_eq!(auth2["update"], true);
    let completed2 =
        complete_pluggy_connection(&vault, &runtime, &connection_id, "item-1").unwrap();
    assert_eq!(completed2["connection"]["status"], "active");

    // Revogação remove o item na Pluggy e preserva os dados locais.
    let revoked = revoke(&vault, &runtime, &connection_id).unwrap();
    let revoked_conn = conn_of(&revoked, &connection_id);
    assert_eq!(revoked_conn["status"], "revoked");
    assert_eq!(revoked_conn["counts"]["transactions"], 3);
    assert_eq!(
        conn_of(&overview(&vault, &runtime).unwrap(), &connection_id)["status"],
        "revoked"
    );

    let requests = fake.requests();
    let auth_requests: Vec<_> = requests
        .iter()
        .filter(|request| request.starts_with("POST /auth "))
        .collect();
    assert!(!auth_requests.is_empty());
    assert!(auth_requests.iter().all(|request| {
        request.contains("\"clientId\":\"client-id-teste\"")
            && request.contains("\"clientSecret\":\"client-secret-teste\"")
    }));
    let connect_token_requests: Vec<_> = requests
        .iter()
        .filter(|request| request.starts_with("POST /connect_token "))
        .collect();
    assert_eq!(connect_token_requests.len(), 2);
    assert!(!connect_token_requests[0].contains("\"itemId\""));
    assert!(connect_token_requests[0].contains("\"products\""));
    assert!(connect_token_requests[1].contains("\"itemId\":\"item-1\""));
    let api_requests: Vec<_> = requests
        .iter()
        .filter(|request| {
            !request.starts_with("POST /auth ") && !request.starts_with("POST /connect_token ")
        })
        .collect();
    assert!(!api_requests.is_empty());
    assert!(api_requests.iter().all(|request| request
        .to_ascii_lowercase()
        .contains("x-api-key: pluggy-api-key-teste")));
    assert!(requests.iter().any(|request| {
        request.starts_with("GET /v2/transactions?")
            && request.contains("after=cursor-1")
    }));
    assert!(requests
        .iter()
        .any(|request| request.starts_with("DELETE /items/item-1 ")));
    assert!(requests
        .iter()
        .any(|request| request.starts_with("GET /items/item-1 ")));
    assert!(!requests.iter().any(|request| request.contains("item-2")));
}

#[test]
fn pluggy_direct_renews_api_key_once_on_401_and_classifies_rate_limit() {
    use crate::ai::keyring::{KeyStore, MemoryKeyStore};
    use super::pluggy::PluggyDirectProvider;
    use super::provider::ProviderErrorKind;

    let fake = start_fake_pluggy(vec![
        (
            "GET /connectors",
            401,
            json!({"codeDescription": "UNAUTHORIZED"}),
        ),
        (
            "GET /connectors",
            200,
            json!({"results": [], "totalPages": 1}),
        ),
        (
            "GET /connectors",
            429,
            json!({"codeDescription": "RATE_LIMIT"}),
        ),
    ]);
    let key_store: Arc<dyn KeyStore> = Arc::new(MemoryKeyStore::new());
    let runtime = OpenFinanceRuntime::with_key_store(key_store)
        .with_pluggy_base_url(&fake.base_url);
    let (_dir, vault, _) = test_vault();
    configure_pluggy(
        &vault,
        &runtime,
        Some("id".into()),
        Some("secret".into()),
    )
    .unwrap();
    let catalog_result = catalog(&vault, &runtime, "pluggy").unwrap();
    assert_eq!(catalog_result["institutions"].as_array().unwrap().len(), 0);
    let provider = PluggyDirectProvider::new(&fake.base_url, "id", "secret").unwrap();
    let error = provider.catalog().unwrap_err();
    assert_eq!(error.kind, ProviderErrorKind::RateLimit);
    assert_eq!(error.code, "RATE_LIMIT");
    assert!(error.user_message().contains("Limite de requisições"));

    let requests = fake.requests();
    let auth_requests = requests
        .iter()
        .filter(|request| request.starts_with("POST /auth "))
        .count();
    // Duas operações de catálogo: a primeira renova após 401 (2 auths), a
    // segunda usa a API key nova em cache (mais 1 auth no máximo).
    assert!(auth_requests >= 3, "auths: {auth_requests}");
}

#[test]
fn pluggy_direct_reconnect_after_revoked_creates_new_authorization() {
    let connector = json!({
        "id": 201,
        "name": "Banco Pluggy",
        "isSandbox": true,
        "isOpenFinance": false,
        "products": ["ACCOUNTS"]
    });
    let item_old = json!({
        "id": "item-velho",
        "status": "UPDATED",
        "executionStatus": "SUCCESS",
        "connector": {"id": 201, "name": "Banco Pluggy"}
    });
    let item_new = json!({
        "id": "item-novo",
        "status": "UPDATED",
        "executionStatus": "SUCCESS",
        "connector": {"id": 201, "name": "Banco Pluggy"}
    });
    let fake = start_fake_pluggy(vec![
        ("GET /connectors/201", 200, connector.clone()),
        (
            "POST /connect_token",
            200,
            json!({"data": {"accessToken": "token-criar"}}),
        ),
        ("GET /items/item-velho", 200, item_old.clone()),
        (
            "DELETE /items/item-velho",
            404,
            json!({"codeDescription": "ITEM_NOT_FOUND"}),
        ),
        ("GET /connectors/201", 200, connector.clone()),
        ("GET /connectors/201", 200, connector),
        (
            "POST /connect_token",
            200,
            json!({"accessToken": "token-novo"}),
        ),
        ("GET /items/item-novo", 200, item_new),
    ]);
    let (_dir, vault, _) = test_vault();
    let runtime = direct_runtime(&fake.base_url);
    configure_pluggy(
        &vault,
        &runtime,
        Some("id".into()),
        Some("secret".into()),
    )
    .unwrap();
    let payload = connect_with_name(
        &vault,
        &runtime,
        "pluggy",
        "201",
        vec!["accounts".into()],
        Some("Banco Pluggy"),
    )
    .unwrap();
    let connection_id = payload["connection"]["id"].as_str().unwrap().to_string();
    let auth = pluggy_authorization(&vault, &runtime, &connection_id).unwrap();
    assert_eq!(auth["connectToken"], "token-criar");
    assert_eq!(auth["includeSandbox"], true);
    complete_pluggy_connection(&vault, &runtime, &connection_id, "item-velho").unwrap();
    let revoked = revoke(&vault, &runtime, &connection_id).unwrap();
    assert_eq!(conn_of(&revoked, &connection_id)["status"], "revoked");

    let pending = reconnect(&vault, &runtime, &connection_id).unwrap();
    assert_eq!(pending["connection"]["status"], "pending_authorization");
    let auth_new = pluggy_authorization(&vault, &runtime, &connection_id).unwrap();
    assert_eq!(auth_new["connectToken"], "token-novo");
    assert_eq!(auth_new["update"], false);
    let token_request = fake
        .requests()
        .into_iter()
        .filter(|request| request.starts_with("POST /connect_token "))
        .nth(1)
        .unwrap();
    assert!(!token_request.contains("\"itemId\""));
    let completed =
        complete_pluggy_connection(&vault, &runtime, &connection_id, "item-novo").unwrap();
    assert_eq!(completed["connection"]["status"], "active");
}
