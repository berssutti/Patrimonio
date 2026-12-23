use crate::domain;
use serde_json::json;

#[test]
#[ignore = "Carga com 100 mil lançamentos"]
fn hundred_thousand() {
    let mut state = json!({"accounts":[{"id":"bank","initialBalance":0}]});
    let rows:Vec<_>=(0..100_000).map(|i|json!({"kind":if i%2==0{"income"}else{"expense"},"date":"2020-01-01","amount":101,"externalId":i.to_string(),"description":format!("Movimento {i}")})).collect();
    // Fase 8B: `import_batch` limita cada lote a 50.000 linhas, então a
    // carga de 100 mil importa em dois lotes do mesmo fluxo (a prévia/
    // deduplicação reais continuam exercitadas, só o teto por lote muda).
    let mut result = serde_json::Value::Null;
    for chunk in rows.chunks(50_000) {
        result = domain::execute(
            &mut state,
            json!({"type":"import_batch","accountId":"bank","rows":chunk}),
        )
        .unwrap();
    }
    assert_eq!(result["transactions"].as_array().unwrap().len(), 100_000);
    assert_eq!(result["summary"]["netWorth"], 0);
    assert_eq!(result["summary"]["income"], 5_050_000);
}

#[test]
#[ignore = "Carga com cofre criptografado e preços"]
fn encrypted_hundred_thousand() {
    use crate::vault::Vault;
    use std::time::Instant;
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::new(dir.path().join("test")).unwrap();
    let password = "senha apenas para teste";
    vault.create("Teste de carga", password).unwrap();
    vault
        .execute(
            json!({"type":"put","collection":"accounts","item":{"id":"bank","initialBalance":0}}),
        )
        .unwrap();
    vault.execute(json!({"type":"put","collection":"investments","item":{"id":"fund","symbol":"TEST","quantity":"10","price":"1","date":"2020-01-01"}})).unwrap();
    for month in 1..=12 {
        vault.execute(json!({"type":"put","collection":"prices","item":{"symbol":"TEST","price":month.to_string(),"date":format!("2020-{month:02}-01")}})).unwrap();
    }
    let rows:Vec<_>=(0..100_000).map(|i|json!({"kind":if i%2==0{"income"}else{"expense"},"date":format!("2020-{:02}-01",(i/2)%12+1),"amount":101,"externalId":i.to_string(),"description":format!("Movimento {i}")})).collect();
    let start = Instant::now();
    // Dois lotes de 50.000 (limite por lote da Fase 8B); o total importado,
    // o cofre criptografado e as conferências finais são os mesmos 100 mil.
    for chunk in rows.chunks(50_000) {
        vault
            .execute(json!({"type":"import_batch","accountId":"bank","rows":chunk}))
            .unwrap();
    }
    eprintln!("Importação e gravação: {:?}", start.elapsed());
    vault.lock();
    let start = Instant::now();
    let snapshot = vault.unlock(password).unwrap();
    eprintln!("Abertura e cálculo: {:?}", start.elapsed());
    assert_eq!(snapshot["summary"]["netWorth"], 12000);
    assert_eq!(snapshot["monthlyHistory"][0]["netWorth"], 1000);
    assert_eq!(snapshot["transactions"].as_array().unwrap().len(), 100_000);
}
