//! Livro-razão persistido (Fase 8A, item 8.1 do plano de lacunas).
//!
//! As tabelas `journal_entries`/`postings` foram criadas (vazias) na
//! migração `006_ledger.sql`; este módulo é o motor que as mantém
//! sincronizadas com o documento da família, na **mesma transação SQLite**
//! de cada escrita relevante (`Vault::execute_with`, conciliação/estorno,
//! `undo_reconciliation`, `import_batch`, `undo_import`,
//! `installment_purchase`, `generate_recurrence`,
//! `investment_transfer`/avaliações que criam lançamentos, transações Open
//! Finance via `open_finance_transaction`, `replace_sync_document` da
//! sincronização entre dispositivos e restauração/importação de backup via
//! migração). Se a sincronização/verificação falhar, a transação inteira
//! é desfeita — documento e livro nunca divergem por uma gravação parcial.
//!
//! ## Fonte de verdade dos saldos
//!
//! O **documento JSON continua sendo a fonte dos saldos do snapshot**
//! (inclusive dos saldos por data e dos snapshots redigidos por perfil,
//! que o livro global não pode representar). O livro é a trilha contábil
//! em partidas dobradas que espelha o documento e é verificada contra ele
//! em cada escrita e em cada abertura (backfill/reconstrução quando
//! necessário); o estado dessa verificação é exposto como `ledger` no
//! snapshot da sessão e pelo comando `ledger_status` (somente perfis
//! administradores — ver `vault.rs`).
//!
//! ## Derivação (determinística, a partir do documento)
//!
//! - **Saldo inicial de cada conta** (exceto `loan`, cujo saldo de
//!   lançamentos é sempre zero): um lançamento de abertura datado de
//!   `1970-01-01` com partida na conta e contrapartida no balde sistêmico
//!   `equity`, na moeda da conta. Saldo inicial zero não gera lançamento.
//! - **Cada transação não cancelada** (incluindo `planned` e com data
//!   futura): um `journal_entry` datado na data da transação, com duas
//!   partidas de sinais opostos — débito/crédito na conta (o sinal segue o
//!   motor de saldos do snapshot: `income`/`refund`/
//!   `investment_redemption` creditam a conta; os demais debitam) e a
//!   contrapartida (`destinationAccountId` em transferências, o id do
//!   investimento em `investment_*`, `income` em receitas e `expense` nos
//!   demais casos), na moeda da conta de origem.
//! - **Exclusões e cancelamentos**: quando uma origem deixa de existir no
//!   documento (transação excluída/cancelada, conta removida…), o
//!   lançamento original é mantido e um lançamento de **reversão** com as
//!   partidas negadas (`reversal_of_id` apontando para o original) é
//!   gravado na mesma transação. Se a origem voltar a existir (ex.:
//!   `undo_reconciliation` desfazendo um cancelamento), a reversão é
//!   removida e o lançamento original volta a valer.
//!
//! Com isso, a soma de todas as partidas por conta/moeda confere
//! **exatamente** com os saldos projetados do documento
//! (`summary.projectedBalances` do snapshot) e a soma das partidas de cada
//! lançamento é sempre zero. A soma apenas das partidas com data até hoje
//! também confere com `summary.balances` (saldo realizado), porque a data
//! contábil de cada lançamento é a data da transação de origem.
//!
//! ## Reconstrução
//!
//! `rebuild` apaga e recria o livro inteiro a partir do documento atual
//! (sem alterar o documento financeiro) e verifica o resultado. É usado no
//! backfill da migração para o esquema 8, na abertura de um cofre cujo
//! livro esteja inconsistente/vazio e pelo comando `ledger_rebuild`.

use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, String>;

/// Data contábil dos lançamentos de abertura (saldo inicial das contas).
/// Fica antes de qualquer transação realista, de modo que a soma por data
/// também reproduz o saldo realizado do snapshot.
pub(crate) const OPENING_DATE: &str = "1970-01-01";

fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn arr<'a>(state: &'a Value, name: &str) -> &'a [Value] {
    state[name].as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

/// Código ISO 4217 normalizado (três letras maiúsculas); qualquer outro
/// valor de legado cai para `BRL` para satisfazer o CHECK da tabela.
fn currency_code(raw: &str) -> String {
    let code = raw.trim().to_ascii_uppercase();
    if code.len() == 3 && code.bytes().all(|b| b.is_ascii_alphabetic()) {
        code
    } else {
        "BRL".to_owned()
    }
}

fn account_currency(account: &Value) -> String {
    currency_code(text(account, "currency"))
}

fn find_account<'a>(state: &'a Value, account_id: &str) -> Option<&'a Value> {
    arr(state, "accounts")
        .iter()
        .find(|a| text(a, "id") == account_id)
}

/// UUID determinístico (FNV-1a + SplitMix64) a partir de uma semente:
/// o mesmo evento de origem sempre produz o mesmo lançamento contábil,
/// mesmo após reconstruções do livro.
fn deterministic_uuid(seed: &str) -> String {
    fn splitmix(mut x: u64) -> u64 {
        x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in seed.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    let mut bytes = [0u8; 16];
    for (i, chunk) in bytes.chunks_mut(8).enumerate() {
        let value = splitmix(hash ^ (i as u64).wrapping_mul(0x2545_F491_4F6C_DD1D));
        chunk.copy_from_slice(&value.to_le_bytes());
    }
    // Marca de UUID v5/variante RFC 4122 (apenas formato; a identidade é a
    // própria semente determinística).
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8],
        bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

fn entry_id(collection: &str, origin_id: &str) -> String {
    deterministic_uuid(&format!("patrimonio-ledger-entry:{collection}:{origin_id}"))
}

fn reversal_entry_id(collection: &str, origin_id: &str) -> String {
    deterministic_uuid(&format!(
        "patrimonio-ledger-reversal:{collection}:{origin_id}"
    ))
}

fn posting_id(journal_entry_id: &str, index: usize, account_id: &str) -> String {
    deterministic_uuid(&format!(
        "patrimonio-ledger-posting:{journal_entry_id}:{index}:{account_id}"
    ))
}

#[derive(Clone, Debug, PartialEq)]
struct PostingSpec {
    account_id: String,
    counterpart: Option<String>,
    amount_cents: i64,
}

#[derive(Clone, Debug)]
struct DerivedEntry {
    id: String,
    date: String,
    description: String,
    currency: String,
    origin_collection: String,
    origin_id: String,
    postings: Vec<PostingSpec>,
}

type OriginKey = (String, String);

/// Aplica o sinal do motor de saldos do snapshot a uma transação:
/// `income`/`refund`/`investment_redemption` creditam a conta; os demais
/// tipos (incl. `transfer` e `investment_contribution`) debitam.
fn transaction_delta(kind: &str, amount: i64) -> i64 {
    if matches!(kind, "income" | "refund" | "investment_redemption") {
        amount
    } else {
        -amount
    }
}

/// Deriva os lançamentos contábeis que o documento exige (aberturas +
/// transações não canceladas). Erro claro quando uma referência essencial
/// está ausente — o chamador já validou o snapshot, então isto é defesa em
/// profundidade antes de gravar qualquer partida.
fn derived_entries(document: &Value) -> Result<BTreeMap<OriginKey, DerivedEntry>> {
    let mut entries: BTreeMap<OriginKey, DerivedEntry> = BTreeMap::new();
    for account in arr(document, "accounts") {
        let account_id = text(account, "id");
        if account_id.is_empty() {
            continue;
        }
        // Conta `loan`: saldo de lançamentos sempre zero (o devedor é
        // calculado pelo cronograma, como no snapshot).
        let initial = if text(account, "type") == "loan" {
            0
        } else {
            account["initialBalance"].as_i64().unwrap_or(0)
        };
        if initial == 0 {
            continue;
        }
        let currency = account_currency(account);
        let entry = DerivedEntry {
            id: entry_id("accounts", account_id),
            date: OPENING_DATE.to_owned(),
            description: "Saldo inicial".to_owned(),
            currency: currency.clone(),
            origin_collection: "accounts".to_owned(),
            origin_id: account_id.to_owned(),
            postings: vec![
                PostingSpec {
                    account_id: account_id.to_owned(),
                    counterpart: Some("equity".to_owned()),
                    amount_cents: initial,
                },
                PostingSpec {
                    account_id: "equity".to_owned(),
                    counterpart: Some(account_id.to_owned()),
                    amount_cents: -initial,
                },
            ],
        };
        entries.insert(("accounts".to_owned(), account_id.to_owned()), entry);
    }
    for tx in arr(document, "transactions") {
        if text(tx, "status") == "cancelled" {
            continue;
        }
        let tx_id = text(tx, "id");
        if tx_id.is_empty() {
            return Err("Transação sem id no livro-razão.".into());
        }
        let amount = tx["amount"]
            .as_i64()
            .filter(|n| *n > 0)
            .ok_or("Valor inválido no livro-razão.")?;
        let kind = text(tx, "kind");
        if kind.is_empty() {
            return Err("Tipo de transação ausente no livro-razão.".into());
        }
        let account_id = text(tx, "accountId");
        let account = find_account(document, account_id)
            .ok_or_else(|| format!("Conta não encontrada no livro-razão: {account_id}"))?;
        let currency = account_currency(account);
        let date = text(tx, "date");
        if chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err() {
            return Err("Data inválida no livro-razão.".into());
        }
        let counterpart = if kind == "transfer" {
            let dest = text(tx, "destinationAccountId");
            if dest.is_empty() || find_account(document, dest).is_none() {
                return Err("Conta de destino inválida no livro-razão.".into());
            }
            dest.to_owned()
        } else if kind == "income" {
            "income".to_owned()
        } else if kind.starts_with("investment_") {
            let investment_id = text(tx, "investmentId");
            if investment_id.is_empty() {
                return Err("Investimento ausente no livro-razão.".into());
            }
            investment_id.to_owned()
        } else {
            // `expense` e `refund` (o estorno credita a conta e debita o
            // balde `expense`, reduzindo a despesa — como no snapshot).
            "expense".to_owned()
        };
        let delta = transaction_delta(kind, amount);
        let description = {
            let raw = text(tx, "description").trim();
            if raw.is_empty() {
                kind.to_owned()
            } else {
                raw.chars().take(200).collect()
            }
        };
        let entry = DerivedEntry {
            id: entry_id("transactions", tx_id),
            date: date.to_owned(),
            description,
            currency,
            origin_collection: "transactions".to_owned(),
            origin_id: tx_id.to_owned(),
            postings: vec![
                PostingSpec {
                    account_id: account_id.to_owned(),
                    counterpart: Some(counterpart.clone()),
                    amount_cents: delta,
                },
                PostingSpec {
                    account_id: counterpart.clone(),
                    counterpart: Some(account_id.to_owned()),
                    amount_cents: -delta,
                },
            ],
        };
        entries.insert(("transactions".to_owned(), tx_id.to_owned()), entry);
    }
    Ok(entries)
}

/// Saldos esperados por (conta, moeda) em centavos: exatamente os saldos
/// projetados do snapshot (saldo inicial + todas as transações não
/// canceladas, com o sinal do motor de saldos). Contas `loan` ficam em
/// zero, como no documento.
pub(crate) fn expected_balances(
    document: &Value,
) -> Result<BTreeMap<(String, String), i64>> {
    let mut balances: BTreeMap<(String, String), i64> = BTreeMap::new();
    for account in arr(document, "accounts") {
        let account_id = text(account, "id");
        if account_id.is_empty() {
            continue;
        }
        let initial = if text(account, "type") == "loan" {
            0
        } else {
            account["initialBalance"].as_i64().unwrap_or(0)
        };
        balances.insert(
            (account_id.to_owned(), account_currency(account)),
            initial,
        );
    }
    for tx in arr(document, "transactions") {
        if text(tx, "status") == "cancelled" {
            continue;
        }
        let amount = tx["amount"]
            .as_i64()
            .filter(|n| *n > 0)
            .ok_or("Valor inválido no livro-razão.")?;
        let account_id = text(tx, "accountId");
        let account = find_account(document, account_id)
            .ok_or_else(|| format!("Conta não encontrada no livro-razão: {account_id}"))?;
        let key = (account_id.to_owned(), account_currency(account));
        let balance = balances.entry(key).or_insert(0);
        *balance = balance
            .checked_add(transaction_delta(text(tx, "kind"), amount))
            .ok_or("Valor excede o limite permitido no livro-razão.")?;
        if text(tx, "kind") == "transfer" {
            let dest_id = text(tx, "destinationAccountId");
            let dest = find_account(document, dest_id)
                .ok_or("Conta de destino inválida no livro-razão.")?;
            let dest_key = (dest_id.to_owned(), account_currency(dest));
            let dest_balance = balances.entry(dest_key).or_insert(0);
            *dest_balance = dest_balance
                .checked_add(amount)
                .ok_or("Valor excede o limite permitido no livro-razão.")?;
        }
    }
    Ok(balances)
}

fn ledger_sums(db: &Connection) -> Result<BTreeMap<(String, String), i64>> {
    let mut statement = db
        .prepare(
            "SELECT account_id, currency, SUM(amount_cents) FROM postings \
             GROUP BY account_id, currency",
        )
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut sums = BTreeMap::new();
    for row in rows {
        let (account_id, currency, total) = row.map_err(|e| e.to_string())?;
        sums.insert((account_id, currency), total);
    }
    Ok(sums)
}

fn count_query(db: &Connection, sql: &str) -> Result<i64> {
    db.query_row(sql, [], |row| row.get::<_, i64>(0))
        .map_err(|e| e.to_string())
}

/// Invariantes do livro contra o documento: nenhuma partida órfã, nenhum
/// lançamento sem partidas, soma zero por lançamento e saldos por
/// conta/moeda conferentes em centavos.
pub(crate) fn verify(db: &Connection, document: &Value) -> Result<()> {
    let orphans = count_query(
        db,
        "SELECT COUNT(*) FROM postings p \
         LEFT JOIN journal_entries e ON e.id = p.journal_entry_id WHERE e.id IS NULL",
    )?;
    if orphans > 0 {
        return Err(format!(
            "Livro-razão inconsistente: {orphans} partida(s) sem lançamento."
        ));
    }
    let without_postings = count_query(
        db,
        "SELECT COUNT(*) FROM journal_entries e \
         WHERE NOT EXISTS (SELECT 1 FROM postings p WHERE p.journal_entry_id = e.id)",
    )?;
    if without_postings > 0 {
        return Err(format!(
            "Livro-razão inconsistente: {without_postings} lançamento(s) sem partidas."
        ));
    }
    let unbalanced = count_query(
        db,
        "SELECT COUNT(*) FROM (SELECT journal_entry_id FROM postings \
          GROUP BY journal_entry_id HAVING SUM(amount_cents) <> 0)",
    )?;
    if unbalanced > 0 {
        return Err(format!(
            "Livro-razão inconsistente: {unbalanced} lançamento(s) não somam zero."
        ));
    }
    let expected = expected_balances(document)?;
    let sums = ledger_sums(db)?;
    let account_ids: BTreeSet<&str> = arr(document, "accounts")
        .iter()
        .map(|a| text(a, "id"))
        .filter(|id| !id.is_empty())
        .collect();
    for ((account_id, currency), document_cents) in &expected {
        let ledger_cents = sums
            .get(&(account_id.clone(), currency.clone()))
            .copied()
            .unwrap_or(0);
        if ledger_cents != *document_cents {
            return Err(format!(
                "Livro-razão diverge do documento na conta {account_id} ({currency}): \
                 livro {ledger_cents} centavos, documento {document_cents} centavos."
            ));
        }
    }
    for ((account_id, currency), ledger_cents) in &sums {
        if account_ids.contains(account_id.as_str())
            && !expected.contains_key(&(account_id.clone(), currency.clone()))
            && *ledger_cents != 0
        {
            return Err(format!(
                "Livro-razão diverge do documento na conta {account_id} ({currency}): \
                 livro {ledger_cents} centavos, documento 0 centavos."
            ));
        }
    }
    Ok(())
}

/// Estado de verificação para exibição (`ledger_status` e campo `ledger`
/// do snapshot da sessão). Nunca falha por divergência — divergências são
/// relatadas em `mismatches`/`ok: false`.
pub(crate) fn status(db: &Connection, document: &Value) -> Result<Value> {
    let entries = count_query(db, "SELECT COUNT(*) FROM journal_entries").unwrap_or(0);
    let postings = count_query(db, "SELECT COUNT(*) FROM postings").unwrap_or(0);
    let orphans = count_query(
        db,
        "SELECT COUNT(*) FROM postings p \
         LEFT JOIN journal_entries e ON e.id = p.journal_entry_id WHERE e.id IS NULL",
    )
    .unwrap_or(0);
    let without_postings = count_query(
        db,
        "SELECT COUNT(*) FROM journal_entries e \
         WHERE NOT EXISTS (SELECT 1 FROM postings p WHERE p.journal_entry_id = e.id)",
    )
    .unwrap_or(0);
    let unbalanced = count_query(
        db,
        "SELECT COUNT(*) FROM (SELECT journal_entry_id FROM postings \
          GROUP BY journal_entry_id HAVING SUM(amount_cents) <> 0)",
    )
    .unwrap_or(0);
    let expected = expected_balances(document)?;
    let sums = ledger_sums(db).unwrap_or_default();
    let account_ids: BTreeSet<&str> = arr(document, "accounts")
        .iter()
        .map(|a| text(a, "id"))
        .filter(|id| !id.is_empty())
        .collect();
    let mut mismatches = Vec::new();
    let mut matched = 0usize;
    for ((account_id, currency), document_cents) in &expected {
        let ledger_cents = sums
            .get(&(account_id.clone(), currency.clone()))
            .copied()
            .unwrap_or(0);
        if ledger_cents == *document_cents {
            matched += 1;
        } else if mismatches.len() < 20 {
            mismatches.push(json!({
                "accountId": account_id,
                "currency": currency,
                "ledgerCents": ledger_cents,
                "documentCents": document_cents,
            }));
        }
    }
    for ((account_id, currency), ledger_cents) in &sums {
        if account_ids.contains(account_id.as_str())
            && !expected.contains_key(&(account_id.clone(), currency.clone()))
            && *ledger_cents != 0
            && mismatches.len() < 20
        {
            mismatches.push(json!({
                "accountId": account_id,
                "currency": currency,
                "ledgerCents": ledger_cents,
                "documentCents": 0,
            }));
        }
    }
    let balanced = unbalanced == 0 && without_postings == 0;
    let ok = balanced && orphans == 0 && mismatches.is_empty();
    Ok(json!({
        "available": true,
        "source": "document",
        "entries": entries,
        "postings": postings,
        "balanced": balanced,
        "unbalancedEntries": unbalanced,
        "orphans": orphans,
        "accountsChecked": expected.len(),
        "accountsMatched": matched,
        "mismatches": mismatches,
        "ok": ok,
    }))
}

fn insert_entry(db: &Connection, entry: &DerivedEntry, reversal_of: Option<&str>) -> Result<()> {
    db.execute(
        "INSERT INTO journal_entries(id, entry_date, description, currency, \
         origin_collection, origin_id, reversal_of_id, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET entry_date = excluded.entry_date, \
         description = excluded.description, currency = excluded.currency, \
         origin_collection = excluded.origin_collection, \
         origin_id = excluded.origin_id",
        params![
            entry.id,
            entry.date,
            entry.description,
            entry.currency,
            entry.origin_collection,
            entry.origin_id,
            reversal_of,
            now_iso(),
        ],
    )
    .map_err(|e| e.to_string())?;
    db.execute(
        "DELETE FROM postings WHERE journal_entry_id = ?",
        [&entry.id],
    )
    .map_err(|e| e.to_string())?;
    for (index, posting) in entry.postings.iter().enumerate() {
        if posting.amount_cents == 0 {
            return Err("Partida de valor zero no livro-razão.".into());
        }
        db.execute(
            "INSERT INTO postings(id, journal_entry_id, account_id, \
             counterpart_account_id, amount_cents, currency, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![
                posting_id(&entry.id, index, &posting.account_id),
                entry.id,
                posting.account_id,
                posting.counterpart,
                posting.amount_cents,
                entry.currency,
                now_iso(),
            ],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn delete_entry(db: &Connection, entry_id_value: &str) -> Result<()> {
    db.execute(
        "DELETE FROM postings WHERE journal_entry_id = ?",
        [entry_id_value],
    )
    .map_err(|e| e.to_string())?;
    db.execute("DELETE FROM journal_entries WHERE id = ?", [entry_id_value])
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn delete_reversals_for(
    db: &Connection,
    collection: &str,
    origin_id: &str,
) -> Result<()> {
    let mut statement = db
        .prepare(
            "SELECT id FROM journal_entries WHERE origin_collection = ? \
             AND origin_id = ? AND reversal_of_id IS NOT NULL",
        )
        .map_err(|e| e.to_string())?;
    let ids: Vec<String> = statement
        .query_map(params![collection, origin_id], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<std::result::Result<_, _>>()
        .map_err(|e| e.to_string())?;
    drop(statement);
    for id in ids {
        delete_entry(db, &id)?;
    }
    Ok(())
}

fn insert_reversal(db: &Connection, original: &DerivedEntry) -> Result<()> {
    let reversal_id = reversal_entry_id(&original.origin_collection, &original.origin_id);
    let exists: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM journal_entries WHERE id = ?",
            [&reversal_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if exists > 0 {
        return Ok(());
    }
    let today = chrono::Local::now().date_naive().to_string();
    let date = if original.date > today {
        original.date.clone()
    } else {
        today
    };
    let negated = DerivedEntry {
        id: reversal_id,
        date,
        description: format!("Estorno de {}", original.description)
            .chars()
            .take(200)
            .collect(),
        currency: original.currency.clone(),
        origin_collection: original.origin_collection.clone(),
        origin_id: original.origin_id.clone(),
        postings: original
            .postings
            .iter()
            .map(|p| PostingSpec {
                account_id: p.account_id.clone(),
                counterpart: p.counterpart.clone(),
                amount_cents: -p.amount_cents,
            })
            .collect(),
    };
    insert_entry(db, &negated, Some(&original.id))
}

fn rebuild_inner(
    db: &Connection,
    entries: &BTreeMap<OriginKey, DerivedEntry>,
) -> Result<()> {
    db.execute("DELETE FROM postings", [])
        .map_err(|e| e.to_string())?;
    db.execute("DELETE FROM journal_entries", [])
        .map_err(|e| e.to_string())?;
    for entry in entries.values() {
        insert_entry(db, entry, None)?;
    }
    Ok(())
}

/// Reconstrói o livro inteiro a partir do documento (sem alterá-lo) e
/// verifica o resultado.
pub(crate) fn rebuild(db: &Connection, document: &Value) -> Result<()> {
    let entries = derived_entries(document)?;
    rebuild_inner(db, &entries)?;
    verify(db, document)
}

/// Garante um livro coerente com o documento: nada faz quando ele já
/// confere; reconstrói quando está vazio/inconsistente (backfill de
/// cofres migrados e abertura de cofres antigos).
pub(crate) fn ensure(db: &Connection, document: &Value) -> Result<()> {
    match verify(db, document) {
        Ok(()) => Ok(()),
        Err(_) => rebuild(db, document),
    }
}

/// Sincroniza o livro do estado `before` para o estado `after` dentro da
/// transação corrente do chamador e verifica o resultado. Qualquer erro
/// deve abortar a transação inteira (documento + livro + auditoria).
pub(crate) fn sync(db: &Connection, before: &Value, after: &Value) -> Result<()> {
    // Deriva os dois lados antes de tocar o banco: documento inválido para
    // o livro não produz nenhuma escrita parcial.
    let before_entries = derived_entries(before)?;
    let after_entries = derived_entries(after)?;
    // Livro anterior inconsistente (ex.: documento alterado por fora do
    // motor): reconstrói a partir de `before` para que reversões e
    // atualizações seguintes se apoiem em lançamentos reais.
    if verify(db, before).is_err() {
        rebuild_inner(db, &before_entries)?;
    }
    for (key, entry) in &after_entries {
        delete_reversals_for(db, &key.0, &key.1)?;
        insert_entry(db, entry, None)?;
    }
    for (key, entry) in &before_entries {
        if !after_entries.contains_key(key) {
            insert_reversal(db, entry)?;
        }
    }
    // Limpeza de lançamentos originais órfãos (origem fora dos dois lados
    // e sem reversão correspondente): restos de estados intermediários
    // nunca devem sobrar como partidas sem contrapartida no documento.
    let mut statement = db
        .prepare(
            "SELECT id, origin_collection, origin_id FROM journal_entries \
             WHERE reversal_of_id IS NULL",
        )
        .map_err(|e| e.to_string())?;
    let originals: Vec<(String, String, String)> = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<std::result::Result<_, _>>()
        .map_err(|e| e.to_string())?;
    drop(statement);
    for (id, collection, origin_id) in originals {
        if !matches!(collection.as_str(), "accounts" | "transactions") {
            continue;
        }
        let key = (collection, origin_id);
        if after_entries.contains_key(&key) {
            continue;
        }
        let reversals: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM journal_entries WHERE reversal_of_id = ?",
                [&id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if reversals == 0 {
            delete_entry(db, &id)?;
        }
    }
    verify(db, after)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::Vault;
    use serde_json::json;

    fn vault_with_account() -> (tempfile::TempDir, Vault) {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        v.create("Família", "senha longa 123").unwrap();
        v.execute(json!({"type":"put","collection":"members","item":{"id":"m1","name":"Ana"}}))
            .unwrap();
        v.execute(json!({"type":"put","collection":"accounts","item":{"id":"a","name":"Conta","initialBalance":100000,"memberId":"m1"}}))
            .unwrap();
        v.execute(json!({"type":"put","collection":"accounts","item":{"id":"b","name":"Poupança","initialBalance":20000,"memberId":"m1"}}))
            .unwrap();
        (tmp, v)
    }

    fn assert_ledger_ok(v: &Vault) {
        let status = v.ledger_status_for(None).unwrap();
        assert_eq!(status["ok"], true, "livro-razão deve conferir: {status}");
        assert_eq!(status["balanced"], true, "{status}");
        assert_eq!(status["orphans"], 0, "{status}");
        assert!(status["mismatches"].as_array().unwrap().is_empty(), "{status}");
    }

    fn put_tx(v: &mut Vault, item: Value) {
        v.execute(json!({"type":"put","collection":"transactions","item":item}))
            .unwrap();
    }

    #[test]
    fn ledger_matches_document_through_all_financial_operations() {
        let (_tmp, mut v) = vault_with_account();
        // Investimento para aportes/resgates.
        v.execute(json!({"type":"put","collection":"investments","item":{"id":"inv","name":"Tesouro","amount":50000,"date":"2024-01-01","accountId":"a","memberId":"m1"}}))
            .unwrap();
        // Cartão/conta de crédito para compra parcelada.
        v.execute(json!({"type":"put","collection":"accounts","item":{"id":"card","name":"Cartão","type":"credit","initialBalance":0,"memberId":"m1"}}))
            .unwrap();
        v.execute(json!({"type":"put","collection":"cards","item":{"id":"cc","accountId":"card","closingDay":25,"dueDay":5,"limit":1000000}}))
            .unwrap();
        assert_ledger_ok(&v);

        put_tx(&mut v, json!({"id":"t-income","date":"2024-01-05","accountId":"a","kind":"income","amount":300000}));
        assert_ledger_ok(&v);
        put_tx(&mut v, json!({"id":"t-expense","date":"2024-01-06","accountId":"a","kind":"expense","amount":12345}));
        assert_ledger_ok(&v);
        put_tx(&mut v, json!({"id":"t-transfer","date":"2024-01-07","accountId":"a","kind":"transfer","amount":50000,"destinationAccountId":"b"}));
        assert_ledger_ok(&v);
        // Planejada e futura também entram no livro (saldos projetados).
        put_tx(&mut v, json!({"id":"t-planned","date":"2099-01-01","accountId":"a","kind":"expense","amount":7000,"status":"planned"}));
        assert_ledger_ok(&v);
        // Cancelada fica fora dos saldos (sem lançamento vigente).
        put_tx(&mut v, json!({"id":"t-cancelled","date":"2024-01-08","accountId":"a","kind":"expense","amount":9000,"status":"cancelled"}));
        assert_ledger_ok(&v);

        // Compra parcelada em cartão (3 parcelas somando 10000 centavos).
        v.execute(json!({"type":"installment_purchase","item":{"date":"2024-02-01","accountId":"card","cardId":"cc","kind":"expense","amount":10000,"installmentCount":3,"description":"Televisão"}}))
            .unwrap();
        assert_ledger_ok(&v);

        // Aporte e resgate de investimento (criam lançamentos).
        v.execute(json!({"type":"investment_transfer","kind":"contribution","investmentId":"inv","accountId":"a","amount":10000,"date":"2024-02-10"}))
            .unwrap();
        assert_ledger_ok(&v);
        v.execute(json!({"type":"investment_transfer","kind":"redemption","investmentId":"inv","accountId":"a","amount":4000,"date":"2024-02-11"}))
            .unwrap();
        assert_ledger_ok(&v);
        // Avaliação pura não altera saldos de contas nem o livro.
        let entries_before: i64 = v
            .with_of_db(|db| db.query_row("SELECT COUNT(*) FROM journal_entries", [], |r| r.get(0)).map_err(|e| e.to_string()))
            .unwrap();
        v.execute(json!({"type":"investment_valuation","investmentId":"inv","amount":80000,"date":"2024-02-12"}))
            .unwrap();
        assert_ledger_ok(&v);
        let entries_after: i64 = v
            .with_of_db(|db| db.query_row("SELECT COUNT(*) FROM journal_entries", [], |r| r.get(0)).map_err(|e| e.to_string()))
            .unwrap();
        assert_eq!(entries_after, entries_before);

        // Geração de recorrência vira lançamento e entra no livro.
        v.execute(json!({"type":"put","collection":"recurrences","item":{"id":"rec","accountId":"a","kind":"expense","amount":6000,"date":"2024-03-05","description":"Aluguel"}}))
            .unwrap();
        assert_ledger_ok(&v);
        v.execute(json!({"type":"generate_recurrence","id":"rec","date":"2024-03-05"})).unwrap();
        assert_ledger_ok(&v);
        // Gerar de novo na mesma data é recusado e nada muda.
        assert!(v
            .execute(json!({"type":"generate_recurrence","id":"rec","date":"2024-03-05"}))
            .is_err());
        assert_ledger_ok(&v);

        // Importação em lote e reversão do lote.
        let snap = v.execute(json!({"type":"import_batch","accountId":"a","rows":[
            {"date":"2024-03-01","kind":"expense","amount":1111,"description":"Lote A"},
            {"date":"2024-03-02","kind":"income","amount":2222,"description":"Lote B"},
        ]})).unwrap();
        assert_ledger_ok(&v);
        let batch_id = snap["importBatches"].as_array().unwrap().last().unwrap()["id"].as_str().unwrap().to_owned();
        v.execute(json!({"type":"undo_import","batchId":batch_id})).unwrap();
        assert_ledger_ok(&v);

        // Conciliação (match) cancela a origem importada; desfazer restaura.
        let snap = v.execute(json!({"type":"import_batch","accountId":"a","rows":[
            {"date":"2024-01-06","kind":"expense","amount":12345,"description":"Duplicada do extrato"},
        ]})).unwrap();
        assert_ledger_ok(&v);
        let imported_id = snap["transactions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["description"] == "Duplicada do extrato")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let count_reversals = |v: &Vault| -> i64 {
            v.with_of_db(|db| {
                db.query_row(
                    "SELECT COUNT(*) FROM journal_entries WHERE reversal_of_id IS NOT NULL",
                    [],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())
            })
            .unwrap()
        };
        let reversals_before = count_reversals(&v);
        let snap = v.execute(json!({"type":"reconcile","kind":"match","sourceId":imported_id,"targetId":"t-expense"})).unwrap();
        assert_ledger_ok(&v);
        let rid = snap["reconciliations"].as_array().unwrap().last().unwrap()["id"].as_str().unwrap().to_owned();
        // A reversão do lançamento cancelado pela conciliação existe.
        assert_eq!(
            count_reversals(&v),
            reversals_before + 1,
            "conciliação deve gerar reversão"
        );
        v.execute(json!({"type":"undo_reconciliation","reconciliationId":rid})).unwrap();
        assert_ledger_ok(&v);
        assert_eq!(
            count_reversals(&v),
            reversals_before,
            "desfazer a conciliação remove a reversão"
        );

        // Estorno conciliado: crédito importado vira `refund` da despesa
        // original e o livro acompanha (conta creditada, balde despesa
        // debitado do sinal inverso).
        let snap = v.execute(json!({"type":"import_batch","accountId":"a","rows":[
            {"date":"2024-01-20","kind":"income","amount":5000,"description":"Estorno da loja"},
        ]})).unwrap();
        assert_ledger_ok(&v);
        let credit_id = snap["transactions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["description"] == "Estorno da loja")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        v.execute(json!({"type":"reconcile","kind":"refund","sourceId":credit_id,"targetId":"t-expense"})).unwrap();
        assert_ledger_ok(&v);
        let doc = v.ai_document().unwrap();
        let refund = doc["transactions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == credit_id)
            .unwrap();
        assert_eq!(refund["kind"], "refund");
        assert_eq!(refund["refundOf"], "t-expense");

        // Todas as operações relevantes da sequência foram auditadas.
        for operation in [
            "installment_purchase",
            "generate_recurrence",
            "import_batch",
            "undo_import",
            "reconcile",
            "undo_reconciliation",
            "investment_transfer",
        ] {
            let audit = v
                .audit_list_for(None, &json!({"operation": operation}))
                .unwrap();
            assert!(
                audit["total"].as_i64().unwrap() >= 1,
                "operação {operation} sem auditoria"
            );
        }
    }

    #[test]
    fn cancel_and_delete_create_reversals_and_uncancel_removes() {
        let (_tmp, mut v) = vault_with_account();
        put_tx(&mut v, json!({"id":"tx","date":"2024-01-05","accountId":"a","kind":"expense","amount":5000}));
        assert_ledger_ok(&v);
        // Cancelar via edição: original + reversão, saldo de volta.
        let mut item = json!({"id":"tx","date":"2024-01-05","accountId":"a","kind":"expense","amount":5000,"status":"cancelled"});
        put_tx(&mut v, item.clone());
        assert_ledger_ok(&v);
        let doc = v.ai_document().unwrap();
        assert_eq!(expected_balances(&doc).unwrap()[&("a".to_owned(), "BRL".to_owned())], 100000);
        // Descancelar: reversão some, lançamento volta a valer.
        item["status"] = json!("realized");
        put_tx(&mut v, item);
        assert_ledger_ok(&v);
        let doc = v.ai_document().unwrap();
        assert_eq!(expected_balances(&doc).unwrap()[&("a".to_owned(), "BRL".to_owned())], 95000);
        // Excluir: reversão novamente, saldo confere.
        v.execute(json!({"type":"delete","collection":"transactions","id":"tx"})).unwrap();
        assert_ledger_ok(&v);
        let doc = v.ai_document().unwrap();
        assert_eq!(expected_balances(&doc).unwrap()[&("a".to_owned(), "BRL".to_owned())], 100000);
    }

    #[test]
    fn rebuild_fixes_corruption_without_changing_document() {
        let (_tmp, mut v) = vault_with_account();
        put_tx(&mut v, json!({"id":"tx","date":"2024-01-05","accountId":"a","kind":"income","amount":7000}));
        assert_ledger_ok(&v);
        let document_before = v.ai_document().unwrap();
        // Corrompe o livro por fora do motor (simula dano/ediçãomanual).
        v.with_of_db(|db| {
            db.execute("DELETE FROM postings WHERE rowid IN (SELECT rowid FROM postings LIMIT 1)", [])
                .unwrap();
            Ok(())
        })
        .unwrap();
        let broken = v.ledger_status_for(None).unwrap();
        assert_eq!(broken["ok"], false, "{broken}");
        assert_eq!(v.ai_document().unwrap(), document_before);
        let rebuilt = v.ledger_rebuild_for(None).unwrap();
        assert_eq!(rebuilt["ok"], true, "{rebuilt}");
        assert_eq!(rebuilt["rebuilt"], true);
        assert_ledger_ok(&v);
        assert_eq!(v.ai_document().unwrap(), document_before);
        // A reconstrução é auditada.
        let audit = v
            .audit_list_for(None, &json!({"operation":"ledger_rebuild"}))
            .unwrap();
        assert!(audit["total"].as_i64().unwrap() >= 1);
    }

    #[test]
    fn unlock_backfills_wiped_ledger() {
        let (_tmp, mut v) = vault_with_account();
        put_tx(&mut v, json!({"id":"tx","date":"2024-01-05","accountId":"a","kind":"expense","amount":3000}));
        assert_ledger_ok(&v);
        let document_before = v.ai_document().unwrap();
        v.with_of_db(|db| {
            db.execute("DELETE FROM postings", []).unwrap();
            db.execute("DELETE FROM journal_entries", []).unwrap();
            Ok(())
        })
        .unwrap();
        v.lock();
        v.unlock("senha longa 123").unwrap();
        assert_ledger_ok(&v);
        assert_eq!(v.ai_document().unwrap(), document_before);
    }

    #[test]
    fn sync_with_invalid_after_document_fails_without_writing() {
        let (_tmp, v) = vault_with_account();
        let before = v.ai_document().unwrap();
        let mut bad = before.clone();
        bad["transactions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"ghost","date":"2024-01-05","accountId":"inexistente","kind":"expense","amount":100}));
        let entries_before: i64 = v
            .with_of_db(|db| db.query_row("SELECT COUNT(*) FROM journal_entries", [], |r| r.get(0)).map_err(|e| e.to_string()))
            .unwrap();
        let result = v.with_of_db(|db| crate::ledger::sync(db, &before, &bad));
        assert!(result.is_err(), "documento inválido para o livro deve falhar");
        let entries_after: i64 = v
            .with_of_db(|db| db.query_row("SELECT COUNT(*) FROM journal_entries", [], |r| r.get(0)).map_err(|e| e.to_string()))
            .unwrap();
        assert_eq!(entries_after, entries_before);
        assert_ledger_ok(&v);
    }

    #[test]
    fn foreign_currency_account_balances_are_tracked_per_currency() {
        let (_tmp, mut v) = vault_with_account();
        v.execute(json!({"type":"put","collection":"accounts","item":{"id":"usd","name":"Conta USD","currency":"USD","initialBalance":5000,"memberId":"m1"}}))
            .unwrap();
        put_tx(&mut v, json!({"id":"tx-usd","date":"2024-01-05","accountId":"usd","kind":"income","amount":2500}));
        assert_ledger_ok(&v);
        let doc = v.ai_document().unwrap();
        let expected = expected_balances(&doc).unwrap();
        assert_eq!(expected[&("usd".to_owned(), "USD".to_owned())], 7500);
        assert_eq!(expected[&("a".to_owned(), "BRL".to_owned())], 100000);
    }
}
