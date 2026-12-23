//! Fluxos integrados do piloto. Cada teste usa apenas perfis temporários.
use crate::vault::Vault;
use serde_json::{json, Value};

fn put(v: &mut Vault, k: &str, item: Value) -> Value {
    v.execute(json!({"type":"put","collection":k,"item":item}))
        .unwrap()
}
fn snapshot(v: &mut Vault, d: &str) -> Value {
    v.execute(json!({"type":"snapshot","date":d})).unwrap()
}
#[test]
fn pilot_with_encrypted_profiles_and_rollback() {
    let root = tempfile::tempdir().unwrap();
    let mut v = Vault::new(root.path().join("ana")).unwrap();
    let mut other = Vault::new(root.path().join("restaurado")).unwrap();
    let password = "familia-teste-2024";
    v.create("Teste", password).unwrap();
    put(&mut v, "members", json!({"id":"ana","name":"Ana"}));
    put(
        &mut v,
        "accounts",
        json!({"id":"c","memberId":"ana","name":"Corretora","initialBalance":0,"currency":"BRL"}),
    );
    let import = json!({"type":"import_positions","rows":[
        {"memberId":"ana","accountId":"c","name":"Fundo exemplo","symbol":"EXEMPLO","custodian":"Corretora","assetClass":"ETF","currency":"USD","quantity":"0.5","price":"200","averageCost":"190","amount":10000,"date":"2023-01-01"},
        {"memberId":"ana","accountId":"c","name":"Título exemplo","symbol":"TITULO","custodian":"Corretora","assetClass":"Renda fixa","currency":"BRL","amount":100000,"date":"2023-01-01"}
    ]});
    let first = v.execute(import.clone()).unwrap();
    assert_eq!(first["portfolio"]["partial"], true);
    assert_eq!(first["summary"]["netWorth"], 100000);
    let undo = json!({"type":"undo_positions","batchId":first["positionBatches"][0]["id"]});
    let backup = root.path().join("lote.patrimonio");
    v.backup(&backup).unwrap();
    other.restore(&backup, password).unwrap();
    other.unlock(password).unwrap();
    let clean = other.execute(undo.clone()).unwrap();
    for key in [
        "investments",
        "investmentValuations",
        "positionBatches",
        "transactions",
    ] {
        assert_eq!(clean[key], json!([]))
    }
    for (date, rate) in [("2023-01-01", "5"), ("2024-01-01", "5.20")] {
        put(
            &mut v,
            "rates",
            json!({"currency":"USD","date":date,"rate":rate}),
        );
    }
    assert_eq!(
        snapshot(&mut v, "2023-01-01")["portfolio"]["netWorth"],
        150000
    );
    let second = snapshot(&mut v, "2024-01-01");
    assert_eq!(second["portfolio"]["netWorth"], 152000);
    assert_eq!(second["portfolio"]["performance"]["gain"], 2000);
    let repeated = v.execute(import).unwrap();
    assert_eq!(repeated["positionBatches"], first["positionBatches"]);
    assert_eq!(repeated["summary"], second["summary"]);
    put(
        &mut v,
        "assets",
        json!({"id":"casa","kind":"asset","name":"Imóvel","amount":40000000,"date":"2024-01-01"}),
    );
    let debt = put(
        &mut v,
        "assets",
        json!({"id":"divida","kind":"liability","assetId":"casa","name":"Financiamento","amount":15000000,"date":"2024-01-01"}),
    );
    assert_eq!(debt["summary"]["netWorth"], 25152000);
    let title = first["investments"][1]["id"].clone();
    let final_state=v.execute(json!({"type":"investment_transfer","kind":"contribution","accountId":"c","investmentId":title,"amount":30000,"date":"2024-01-02"})).unwrap();
    assert_eq!(final_state["summary"]["cash"], -30000);
    assert_eq!(final_state["investments"][1]["amount"], 130000);
    assert_eq!(final_state["summary"]["netWorth"], 25152000);
    assert!(v.execute(undo).is_err());
    let after = root.path().join("fim.patrimonio");
    v.backup(&after).unwrap();
    v.lock();
    assert_eq!(v.unlock(password).unwrap(), final_state);
    other.restore(&after, password).unwrap();
    assert!(other.locked());
    assert_eq!(other.unlock(password).unwrap(), final_state);
    assert_eq!(
        snapshot(&mut other, "2023-12-31")["portfolio"]["netWorth"],
        150000
    );
}

#[test]
fn brl_goal_cannot_spend_foreign_nominal_balance() {
    let mut state = json!({"accounts":[{"id":"e","currency":"EUR","initialBalance":10000}]});
    let goal = json!({"type":"put","collection":"goals","item":{"accountId":"e","target":20000,"current":10000}});
    assert!(crate::domain::execute(&mut state, goal).is_err());
}

#[test]
fn same_day_dividends_and_empty_position() {
    use crate::domain::execute;
    let mut state = json!({"accounts":[{"id":"a"}]});
    for (id, amount) in [("fund", 10000), ("other", 10000), ("empty", 0)] {
        execute(&mut state,json!({"type":"put","collection":"investments","item":{"id":id,"amount":amount,"date":"2023-01-01"}})).unwrap();
    }
    for _ in 0..2 {
        execute(&mut state,json!({"type":"investment_transfer","accountId":"a","investmentId":"fund","kind":"dividend","amount":500,"date":"2024-01-01"})).unwrap();
    }
    let snap = execute(&mut state, json!({"type":"snapshot","date":"2024-01-01"})).unwrap();
    let p = &snap["portfolio"];
    assert_eq!(p["performance"]["gain"], 1000);
    assert!((p["performance"]["twr"].as_f64().unwrap() - 0.05).abs() < 1e-10);
    assert!((p["rows"][1]["performance"]["twr"].as_f64().unwrap() - 0.10).abs() < 1e-10);
    assert!(p["rows"][3]["performance"]["twr"].is_null());
}
#[test]
fn simultaneous_cashflows_use_one_daily_xirr() {
    let p = crate::returns::performance(
        "2023-01-01",
        "2024-01-01",
        10000,
        11000,
        &[
            ("2023-04-01".into(), -1000, Some(10000)),
            ("2023-04-01".into(), 1000, Some(9000)),
        ],
    );
    assert!((p["xirr"].as_f64().unwrap() - 0.1).abs() < 1e-10);
}

#[test]
fn reconciled_accounts_roundtrip_and_reverse() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::new(dir.path().join("local")).unwrap();
    let password = "ficticia-1234";
    v.create("Teste", password).unwrap();
    put(
        &mut v,
        "accounts",
        json!({"id":"a","name":"Banco A","initialBalance":500000}),
    );
    put(
        &mut v,
        "accounts",
        json!({"id":"b","name":"Banco B","initialBalance":0}),
    );
    put(
        &mut v,
        "budgets",
        json!({"id":"food-budget","month":"2025-03","categoryId":"food","amount":20000}),
    );
    let first = json!({"type":"import_batch","accountId":"a","rows":[
 {"date":"2025-03-05","description":"PIX para conta B","kind":"expense","amount":300000},
 {"date":"2025-03-06","description":"Mercado","kind":"expense","categoryId":"food","amount":12000},
 {"date":"2025-03-07","description":"Reembolso Mercado","kind":"income","amount":2000}]});
    v.execute(first.clone()).unwrap();
    let imported=v.execute(json!({"type":"import_batch","accountId":"b","rows":[{"date":"2025-03-05","externalId":"demo-001","kind":"income","amount":300000}]})).unwrap();
    let tx = &imported["transactions"];
    for (kind, i, j) in [("transfer", 0usize, 3usize), ("refund", 2, 1)] {
        v.execute(
            json!({"type":"reconcile","kind":kind,"sourceId":tx[i]["id"],"targetId":tx[j]["id"]}),
        )
        .unwrap();
    }
    let current = v.execute(first).unwrap();
    assert_eq!(current["transactions"].as_array().unwrap().len(), 4);
    assert_eq!(current["summary"]["netWorth"], 490000);
    assert_eq!(current["summary"]["income"], 0);
    assert_eq!(current["summary"]["expense"], 10000);
    assert_eq!(current["budgetReport"]["actualExpense"], 10000);
    let backup = dir.path().join("teste.patrimonio");
    v.backup(&backup).unwrap();
    let mut restored = Vault::new(dir.path().join("novo")).unwrap();
    restored.restore(&backup, password).unwrap();
    let after = restored.unlock(password).unwrap();
    assert_eq!(after["summary"], current["summary"]);
    assert_eq!(after["reconciliations"], current["reconciliations"]);
    for link in after["reconciliations"].as_array().unwrap().iter().rev() {
        restored
            .execute(json!({"type":"undo_reconciliation","reconciliationId":link["id"]}))
            .unwrap();
    }
    let undone = restored.execute(json!({"type":"snapshot"})).unwrap();
    assert_eq!(undone["summary"], imported["summary"]);
}
