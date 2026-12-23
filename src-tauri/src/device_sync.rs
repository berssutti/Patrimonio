//! Sincronização opcional entre dispositivos (MVP06).
//!
//! Um dispositivo exporta o documento inteiro da família num envelope
//! criptografado com uma senha de sincronização (Argon2id +
//! XChaCha20-Poly1305, com os metadados do envelope ligados pela AAD) para
//! um arquivo `*.patrimonio-sync` numa pasta compartilhada (Syncthing,
//! OneDrive, iCloud etc. servem como transporte). Ao sincronizar, o
//! documento local é mesclado com o de cada par usando
//! `merge_documents` (last-writer-wins por `updatedAt`, com tombstones de
//! exclusão), validado pelo domínio e gravado atomicamente no cofre.
//! Nenhuma senha de sincronização é persistida em lugar algum.

use crate::vault::Vault;
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{rand_core::RngCore, Aead, OsRng, Payload},
    KeyInit, XChaCha20Poly1305,
};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, String>;

const MAX_BUNDLE_BYTES: usize = 256 * 1024 * 1024;
const SYNC_INVALID: &str = "Senha de sincronização incorreta ou arquivo inválido.";
const SYNC_SHORT_PASSWORD: &str = "A senha de sincronização deve ter pelo menos 8 caracteres.";
const SYNC_TOO_LARGE: &str = "Arquivo de sincronização excede o limite de 256 MiB.";
const FOLDER_INVALID: &str = "Pasta de sincronização inválida ou sem permissão de escrita.";
const IO_ERROR: &str = "Falha ao acessar os dados. Verifique espaço e permissões.";

fn io<T>(_: T) -> String {
    IO_ERROR.into()
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn validate_passphrase(passphrase: &str) -> Result<()> {
    if passphrase.chars().count() < 8 {
        return Err(SYNC_SHORT_PASSWORD.into());
    }
    Ok(())
}

fn derive_key(passphrase: &str, salt: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(65536, 3, 1, Some(32)).map_err(|_| SYNC_INVALID.to_string())?,
    )
    .hash_password_into(passphrase.as_bytes(), salt, &mut *key)
    .map_err(|_| SYNC_INVALID.to_string())?;
    Ok(key)
}

fn aad(device_id: &str, device_name: &str, exported_at: &str) -> String {
    format!("patrimonio-sync|1|{device_id}|{device_name}|{exported_at}")
}

/// Monta o envelope criptografado com o documento completo da família.
pub fn build_bundle(
    document: &Value,
    device_id: &str,
    device_name: &str,
    passphrase: &str,
) -> Result<Vec<u8>> {
    validate_passphrase(passphrase)?;
    if device_id.trim().is_empty() {
        return Err("Identidade do dispositivo inválida.".into());
    }
    let exported_at = now_iso();
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut nonce);
    let key = derive_key(passphrase, &salt)?;
    let plaintext = json!({
        "version": 1,
        "deviceId": device_id,
        "deviceName": device_name,
        "exportedAt": exported_at,
        "document": document,
    });
    let aad = aad(device_id, device_name, &exported_at);
    let ciphertext = XChaCha20Poly1305::new((&*key).into())
        .encrypt(
            (&nonce[..]).into(),
            Payload {
                msg: plaintext.to_string().as_bytes(),
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| SYNC_INVALID.to_string())?;
    let envelope = json!({
        "format": "patrimonio-sync",
        "version": 1,
        "deviceId": device_id,
        "deviceName": device_name,
        "exportedAt": exported_at,
        "kdf": {
            "alg": "argon2id",
            "mKib": 65536,
            "t": 3,
            "p": 1,
            "saltHex": hex::encode(salt),
        },
        "nonceHex": hex::encode(nonce),
        "ciphertextHex": hex::encode(ciphertext),
    });
    serde_json::to_vec(&envelope).map_err(io)
}

fn str_field<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Valida somente os metadados do envelope (sem a senha). Usado para
/// listar pares e para ordenar os pacotes antes de descriptografar.
fn parse_envelope_meta(bytes: &[u8]) -> Result<Value> {
    if bytes.len() > MAX_BUNDLE_BYTES {
        return Err(SYNC_TOO_LARGE.into());
    }
    let envelope: Value = serde_json::from_slice(bytes).map_err(|_| SYNC_INVALID.to_string())?;
    if !envelope.is_object()
        || str_field(&envelope, "format") != "patrimonio-sync"
        || envelope.get("version").and_then(Value::as_i64) != Some(1)
        || str_field(&envelope, "deviceId").trim().is_empty()
        || envelope.get("deviceName").and_then(Value::as_str).is_none()
        || str_field(&envelope, "exportedAt").trim().is_empty()
    {
        return Err(SYNC_INVALID.into());
    }
    let kdf = envelope
        .get("kdf")
        .filter(|kdf| {
            str_field(kdf, "alg") == "argon2id"
                && kdf.get("mKib").and_then(Value::as_i64) == Some(65536)
                && kdf.get("t").and_then(Value::as_i64) == Some(3)
                && kdf.get("p").and_then(Value::as_i64) == Some(1)
        })
        .ok_or(SYNC_INVALID)?;
    let salt = hex::decode(str_field(kdf, "saltHex")).map_err(|_| SYNC_INVALID.to_string())?;
    let nonce = hex::decode(str_field(&envelope, "nonceHex"))
        .map_err(|_| SYNC_INVALID.to_string())?;
    let ciphertext =
        hex::decode(str_field(&envelope, "ciphertextHex")).map_err(|_| SYNC_INVALID.to_string())?;
    if salt.len() != 16 || nonce.len() != 24 || ciphertext.len() < 16 {
        return Err(SYNC_INVALID.into());
    }
    Ok(envelope)
}

/// Descriptografa um pacote e devolve `(documento, envelope)`. Senha
/// errada ou arquivo adulterado (conteúdo ou metadados) falham com a
/// mesma mensagem, sem revelar detalhes.
pub fn parse_bundle(bytes: &[u8], passphrase: &str) -> Result<(Value, Value)> {
    validate_passphrase(passphrase)?;
    let envelope = parse_envelope_meta(bytes)?;
    let kdf = &envelope["kdf"];
    let salt = hex::decode(str_field(kdf, "saltHex")).map_err(|_| SYNC_INVALID.to_string())?;
    let nonce =
        hex::decode(str_field(&envelope, "nonceHex")).map_err(|_| SYNC_INVALID.to_string())?;
    let ciphertext =
        hex::decode(str_field(&envelope, "ciphertextHex")).map_err(|_| SYNC_INVALID.to_string())?;
    let key = derive_key(passphrase, &salt)?;
    let aad = aad(
        str_field(&envelope, "deviceId"),
        str_field(&envelope, "deviceName"),
        str_field(&envelope, "exportedAt"),
    );
    let plaintext = XChaCha20Poly1305::new((&*key).into())
        .decrypt(
            (&nonce[..]).into(),
            Payload {
                msg: &ciphertext,
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| SYNC_INVALID.to_string())?;
    let plain: Value = serde_json::from_slice(&plaintext).map_err(|_| SYNC_INVALID.to_string())?;
    if !plain.is_object()
        || plain.get("version").and_then(Value::as_i64) != Some(1)
        || str_field(&plain, "deviceId") != str_field(&envelope, "deviceId")
        || str_field(&plain, "deviceName") != str_field(&envelope, "deviceName")
        || str_field(&plain, "exportedAt") != str_field(&envelope, "exportedAt")
        || plain.get("document").is_none()
    {
        return Err(SYNC_INVALID.into());
    }
    Ok((plain["document"].clone(), envelope))
}

fn record_key(item: &Value) -> String {
    match item
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    {
        Some(id) => id.to_owned(),
        None => format!(
            "json:{}",
            serde_json::to_string(item).unwrap_or_default()
        ),
    }
}

fn updated_at(item: &Value) -> &str {
    item.get("updatedAt").and_then(Value::as_str).unwrap_or("")
}

#[derive(Clone, Copy, Default)]
struct CollCounts {
    added: i64,
    updated: i64,
    deleted: i64,
}

impl CollCounts {
    fn changed(&self) -> bool {
        self.added != 0 || self.updated != 0 || self.deleted != 0
    }
    fn add(&mut self, other: &CollCounts) {
        self.added += other.added;
        self.updated += other.updated;
        self.deleted += other.deleted;
    }
    fn to_value(&self) -> Value {
        json!({"added": self.added, "updated": self.updated, "deleted": self.deleted})
    }
}

struct MergedEntry {
    key: String,
    item: Value,
    remote_only: bool,
    remote_won: bool,
}

/// Mescla dois documentos da família com last-writer-wins por
/// `updatedAt` (desempate determinístico pelo JSON canônico),
/// aplicando os tombstones de `syncTombstones` dos dois lados.
/// Devolve `(documento mesclado, relatório)`.
pub fn merge_documents(local: &Value, remote: &Value) -> Result<(Value, Value)> {
    if !local.is_object() || !remote.is_object() {
        return Err("Documento de sincronização inválido.".into());
    }

    // União dos tombstones por (collection, recordId), mantendo o de
    // maior deletedAt (empate: maior id lexicográfico).
    let mut tombstones: BTreeMap<(String, String), Value> = BTreeMap::new();
    for doc in [local, remote] {
        if let Some(items) = doc
            .get("syncTombstones")
            .and_then(Value::as_array)
        {
            for tomb in items {
                let collection = str_field(tomb, "collection");
                let record_id = str_field(tomb, "recordId");
                if collection.is_empty() || record_id.is_empty() || !tomb.is_object() {
                    continue;
                }
                let key = (collection.to_owned(), record_id.to_owned());
                let wins = match tombstones.get(&key) {
                    None => true,
                    Some(current) => {
                        (str_field(tomb, "deletedAt"), str_field(tomb, "id"))
                            > (str_field(current, "deletedAt"), str_field(current, "id"))
                    }
                };
                if wins {
                    tombstones.insert(key, tomb.clone());
                }
            }
        }
    }
    let tombstone_for = |collection: &str, key: &str| -> Option<&Value> {
        tombstones.get(&(collection.to_owned(), key.to_owned()))
    };

    let mut collections = BTreeSet::new();
    for doc in [local, remote] {
        if let Some(obj) = doc.as_object() {
            for (name, value) in obj {
                if name != "syncTombstones" && value.is_array() {
                    collections.insert(name.clone());
                }
            }
        }
    }

    let mut merged = local.clone();
    let mut conflicts: Vec<Value> = Vec::new();
    let mut per_collection: BTreeMap<String, CollCounts> = BTreeMap::new();

    for collection in &collections {
        let local_items: Vec<Value> = local
            .get(collection)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let remote_items: Vec<Value> = remote
            .get(collection)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut remote_by_key: HashMap<String, Value> = HashMap::new();
        for item in &remote_items {
            remote_by_key
                .entry(record_key(item))
                .or_insert_with(|| item.clone());
        }

        let mut counts = CollCounts::default();
        let mut entries: Vec<MergedEntry> = Vec::new();
        let mut local_keys: HashSet<String> = HashSet::new();
        let mut seen_local: HashSet<String> = HashSet::new();
        for item in &local_items {
            let key = record_key(item);
            local_keys.insert(key.clone());
            if !seen_local.insert(key.clone()) {
                continue;
            }
            match remote_by_key.get(&key) {
                None => entries.push(MergedEntry {
                    key,
                    item: item.clone(),
                    remote_only: false,
                    remote_won: false,
                }),
                Some(remote_item) if remote_item == item => entries.push(MergedEntry {
                    key,
                    item: item.clone(),
                    remote_only: false,
                    remote_won: false,
                }),
                Some(remote_item) => {
                    let ta = updated_at(item);
                    let tb = updated_at(remote_item);
                    let (winner, remote_won, reason) = if ta > tb {
                        (item, false, "timestamp")
                    } else if tb > ta {
                        (remote_item, true, "timestamp")
                    } else if serde_json::to_string(item).unwrap_or_default()
                        >= serde_json::to_string(remote_item).unwrap_or_default()
                    {
                        (item, false, "tie")
                    } else {
                        (remote_item, true, "tie")
                    };
                    if remote_won {
                        counts.updated += 1;
                    }
                    conflicts.push(json!({
                        "collection": collection,
                        "recordId": key,
                        "winner": if remote_won { "remote" } else { "local" },
                        "reason": reason,
                        "localUpdatedAt": ta,
                        "remoteUpdatedAt": tb,
                    }));
                    entries.push(MergedEntry {
                        key,
                        item: winner.clone(),
                        remote_only: false,
                        remote_won,
                    });
                }
            }
        }

        let mut seen_remote: HashSet<String> = HashSet::new();
        for item in &remote_items {
            let key = record_key(item);
            if local_keys.contains(&key) || !seen_remote.insert(key.clone()) {
                continue;
            }
            counts.added += 1;
            entries.push(MergedEntry {
                key,
                item: item.clone(),
                remote_only: true,
                remote_won: false,
            });
        }

        // Aplica os tombstones sobre o resultado unido. Um registro só
        // conta como removido se existia no documento local; registros
        // só remotos removidos por tombstone não contam como adicionados
        // (a contagem reflete a mudança líquida sobre o local).
        let mut retained: Vec<Value> = Vec::new();
        for entry in entries {
            let tombstoned = tombstone_for(collection, &entry.key)
                .is_some_and(|t| str_field(t, "deletedAt") > updated_at(&entry.item));
            if tombstoned {
                if entry.remote_only {
                    counts.added -= 1;
                } else {
                    counts.deleted += 1;
                    if entry.remote_won {
                        counts.updated -= 1;
                    }
                }
                continue;
            }
            retained.push(entry.item);
        }

        if let Some(obj) = merged.as_object_mut() {
            obj.insert(collection.clone(), Value::Array(retained));
        }
        if counts.changed() {
            per_collection.insert(collection.clone(), counts);
        }
    }

    conflicts.sort_by(|a, b| {
        (str_field(a, "collection"), str_field(a, "recordId"))
            .cmp(&(str_field(b, "collection"), str_field(b, "recordId")))
    });

    // Campos não-array do topo: prevalece o local; ausentes são copiados
    // do remoto.
    if let (Some(remote_obj), Some(merged_obj)) = (remote.as_object(), merged.as_object_mut()) {
        for (name, value) in remote_obj {
            if !merged_obj.contains_key(name) {
                merged_obj.insert(name.clone(), value.clone());
            }
        }
    }

    let mut merged_tombstones: Vec<Value> = tombstones.into_values().collect();
    merged_tombstones.sort_by(|a, b| {
        (
            str_field(a, "collection"),
            str_field(a, "recordId"),
            str_field(a, "deletedAt"),
            str_field(a, "id"),
        )
            .cmp(&(
                str_field(b, "collection"),
                str_field(b, "recordId"),
                str_field(b, "deletedAt"),
                str_field(b, "id"),
            ))
    });
    if let Some(obj) = merged.as_object_mut() {
        obj.insert("syncTombstones".into(), Value::Array(merged_tombstones));
    }

    let mut totals = CollCounts::default();
    let mut collections_obj = Map::new();
    for (name, counts) in &per_collection {
        totals.add(counts);
        collections_obj.insert(name.clone(), counts.to_value());
    }
    let report = json!({
        "added": totals.added,
        "updated": totals.updated,
        "deleted": totals.deleted,
        "conflicts": conflicts,
        "conflictCount": 0,
        "collections": Value::Object(collections_obj),
    });
    let mut report = report;
    if let Some(obj) = report.as_object_mut() {
        let count = obj
            .get("conflicts")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        obj.insert("conflictCount".into(), json!(count));
    }
    Ok((merged, report))
}

struct DeviceSettings {
    device_id: String,
    device_name: String,
    folder_path: String,
}

/// Garante a identidade do dispositivo (linha id=1 de
/// `device_sync_settings`), criando-a na primeira vez. O `deviceId`
/// nunca muda depois de criado.
fn ensure_settings(vault: &Vault) -> Result<DeviceSettings> {
    vault.with_sync_db(|db| {
        let existing = db
            .query_row(
                "SELECT device_id, device_name, folder_path \
                 FROM device_sync_settings WHERE id=1",
                [],
                |row| {
                    Ok(DeviceSettings {
                        device_id: row.get(0)?,
                        device_name: row.get(1)?,
                        folder_path: row.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(io)?;
        if let Some(settings) = existing {
            return Ok(settings);
        }
        let device_id = uuid::Uuid::new_v4().to_string();
        let now = now_iso();
        db.execute(
            "INSERT INTO device_sync_settings(id, device_id, device_name, folder_path, created_at, updated_at) \
             VALUES(1, ?, 'Este dispositivo', '', ?, ?)",
            params![device_id, now, now],
        )
        .map_err(io)?;
        Ok(DeviceSettings {
            device_id,
            device_name: "Este dispositivo".into(),
            folder_path: String::new(),
        })
    })
}

fn record_run(
    vault: &Vault,
    run_id: &str,
    started_at: &str,
    finished_at: Option<&str>,
    status: &str,
    direction: &str,
    peers: i64,
    added: i64,
    updated: i64,
    deleted: i64,
    conflicts: i64,
    report: &Value,
    error_message: Option<&str>,
) -> Result<()> {
    vault.with_sync_db(|db| {
        db.execute(
            "INSERT INTO device_sync_runs(\
               id, started_at, finished_at, status, direction, peers,\
               added, updated, deleted, conflicts, report, error_message\
             ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                run_id,
                started_at,
                finished_at,
                status,
                direction,
                peers,
                added,
                updated,
                deleted,
                conflicts,
                report.to_string(),
                error_message
            ],
        )
        .map_err(io)?;
        Ok(())
    })
}

fn candidate_files(folder: &Path) -> Result<Vec<PathBuf>> {
    let entries = fs::read_dir(folder).map_err(|_| FOLDER_INVALID.to_string())?;
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(io)?;
        let path = entry.path();
        let is_bundle = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".patrimonio-sync"));
        if is_bundle && path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn read_bundle_file(path: &Path) -> Result<Vec<u8>> {
    let metadata = fs::metadata(path).map_err(io)?;
    if metadata.len() > MAX_BUNDLE_BYTES as u64 {
        return Err(SYNC_TOO_LARGE.into());
    }
    fs::read(path).map_err(io)
}

fn scan_peers(folder: &Path, own_device_id: &str) -> Vec<Value> {
    let mut peers = Vec::new();
    let Ok(files) = candidate_files(folder) else {
        return peers;
    };
    for path in files {
        let Ok(bytes) = read_bundle_file(&path) else {
            continue;
        };
        let Ok(meta) = parse_envelope_meta(&bytes) else {
            continue;
        };
        let device_id = str_field(&meta, "deviceId");
        if device_id == own_device_id {
            continue;
        }
        peers.push(json!({
            "fileName": path.file_name().and_then(|n| n.to_str()).unwrap_or_default(),
            "deviceId": device_id,
            "deviceName": str_field(&meta, "deviceName"),
            "exportedAt": str_field(&meta, "exportedAt"),
        }));
    }
    peers.sort_by(|a, b| {
        (str_field(a, "deviceName"), str_field(a, "deviceId"))
            .cmp(&(str_field(b, "deviceName"), str_field(b, "deviceId")))
    });
    peers
}

fn overview_with_report(vault: &Vault, last_report: Option<Value>) -> Result<Value> {
    let settings = ensure_settings(vault)?;
    let folder_path = settings.folder_path.clone();
    let configured = !folder_path.trim().is_empty();
    let peers = if configured {
        scan_peers(Path::new(&folder_path), &settings.device_id)
    } else {
        Vec::new()
    };
    let (runs, last_sync_at, stored_report) = vault.with_sync_db(|db| {
        let mut stmt = db
            .prepare(
                "SELECT id, started_at, finished_at, status, direction, peers,\
                        added, updated, deleted, conflicts, error_message \
                 FROM device_sync_runs ORDER BY started_at DESC, rowid DESC LIMIT 20",
            )
            .map_err(io)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "startedAt": row.get::<_, String>(1)?,
                    "finishedAt": row.get::<_, Option<String>>(2)?,
                    "status": row.get::<_, String>(3)?,
                    "direction": row.get::<_, String>(4)?,
                    "peers": row.get::<_, i64>(5)?,
                    "added": row.get::<_, i64>(6)?,
                    "updated": row.get::<_, i64>(7)?,
                    "deleted": row.get::<_, i64>(8)?,
                    "conflicts": row.get::<_, i64>(9)?,
                    "errorMessage": row.get::<_, Option<String>>(10)?,
                }))
            })
            .map_err(io)?;
        let mut runs = Vec::new();
        for run in rows {
            runs.push(run.map_err(io)?);
        }
        let last_sync_at: Option<String> = db
            .query_row(
                "SELECT finished_at FROM device_sync_runs \
                 WHERE status='success' AND finished_at IS NOT NULL \
                 ORDER BY started_at DESC, rowid DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(io)?;
        let stored_report: Option<Value> = db
            .query_row(
                "SELECT report FROM device_sync_runs WHERE status='success' \
                 ORDER BY started_at DESC, rowid DESC LIMIT 1",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(io)?
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .filter(|value| value != &json!({}));
        Ok((runs, last_sync_at, stored_report))
    })?;
    Ok(json!({
        "configured": configured,
        "deviceId": settings.device_id,
        "deviceName": settings.device_name,
        "folderPath": folder_path,
        "lastSyncAt": last_sync_at,
        "peers": peers,
        "runs": runs,
        "lastReport": last_report.or(stored_report).unwrap_or(Value::Null),
    }))
}

pub fn overview(vault: &Vault) -> Result<Value> {
    overview_with_report(vault, None)
}

pub fn configure(vault: &Vault, device_name: &str, folder_path: &str) -> Result<Value> {
    ensure_settings(vault)?;
    let name = device_name.trim();
    let name = if name.is_empty() {
        "Este dispositivo"
    } else if name.chars().count() > 60 {
        return Err("Nome do dispositivo deve ter no máximo 60 caracteres.".into());
    } else {
        name
    };
    let folder = folder_path.trim();
    if !folder.is_empty() {
        let path = Path::new(folder);
        if !path.is_dir() {
            return Err(FOLDER_INVALID.into());
        }
        let probe = path.join(format!(
            ".patrimonio-write-test-{}",
            uuid::Uuid::new_v4()
        ));
        match fs::write(&probe, b"") {
            Ok(()) => {
                let _ = fs::remove_file(&probe);
            }
            Err(_) => return Err(FOLDER_INVALID.into()),
        }
    }
    let now = now_iso();
    vault.with_sync_db(|db| {
        db.execute(
            "UPDATE device_sync_settings SET device_name=?, folder_path=?, updated_at=? WHERE id=1",
            params![name, folder, now],
        )
        .map_err(io)?;
        Ok(())
    })?;
    overview(vault)
}

fn counts_value(map: &BTreeMap<String, CollCounts>) -> Value {
    let mut obj = Map::new();
    for (name, counts) in map {
        if counts.changed() {
            obj.insert(name.clone(), counts.to_value());
        }
    }
    Value::Object(obj)
}

fn sync_folder_inner(
    vault: &mut Vault,
    passphrase: &str,
    run_id: &str,
) -> Result<Value> {
    validate_passphrase(passphrase)?;
    let settings = ensure_settings(vault)?;
    if settings.folder_path.trim().is_empty() {
        return Err("Configure uma pasta de sincronização primeiro.".into());
    }
    let folder = PathBuf::from(&settings.folder_path);
    if !folder.is_dir() {
        return Err(FOLDER_INVALID.into());
    }
    let mut current = vault.sync_document()?;

    let own_file_name = format!("patrimonio-{}.patrimonio-sync", settings.device_id);
    let mut peer_files: Vec<(String, String, Vec<u8>)> = Vec::new();
    for path in candidate_files(&folder)? {
        if path.file_name().and_then(|n| n.to_str()) == Some(own_file_name.as_str()) {
            continue;
        }
        let bytes = read_bundle_file(&path)?;
        // Arquivo de par com envelope/versão inválida aborta a sincronização.
        let meta = parse_envelope_meta(&bytes)?;
        let device_id = str_field(&meta, "deviceId").to_owned();
        if device_id == settings.device_id {
            continue;
        }
        peer_files.push((
            str_field(&meta, "exportedAt").to_owned(),
            device_id,
            bytes,
        ));
    }
    peer_files.sort_by(|a, b| (a.0.clone(), a.1.clone()).cmp(&(b.0.clone(), b.1.clone())));

    let mut totals = CollCounts::default();
    let mut collections: BTreeMap<String, CollCounts> = BTreeMap::new();
    let mut all_conflicts: Vec<Value> = Vec::new();
    for (_, _, bytes) in &peer_files {
        let (remote, meta) = parse_bundle(bytes, passphrase)?;
        let peer_id = str_field(&meta, "deviceId").to_owned();
        let (merged, report) = merge_documents(&current, &remote)?;
        totals.added += report["added"].as_i64().unwrap_or(0);
        totals.updated += report["updated"].as_i64().unwrap_or(0);
        totals.deleted += report["deleted"].as_i64().unwrap_or(0);
        if let Some(cols) = report["collections"].as_object() {
            for (name, counts) in cols {
                let entry = collections.entry(name.clone()).or_default();
                entry.added += counts["added"].as_i64().unwrap_or(0);
                entry.updated += counts["updated"].as_i64().unwrap_or(0);
                entry.deleted += counts["deleted"].as_i64().unwrap_or(0);
            }
        }
        if let Some(list) = report["conflicts"].as_array() {
            for conflict in list {
                let mut conflict = conflict.clone();
                if let Some(obj) = conflict.as_object_mut() {
                    obj.insert("peerDeviceId".into(), json!(peer_id));
                }
                all_conflicts.push(conflict);
            }
        }
        current = merged;
    }
    let peer_count = peer_files.len() as i64;

    // Valida o documento mesclado antes de persistir qualquer coisa.
    crate::domain::execute(&mut current.clone(), json!({"type": "snapshot"}))?;
    vault.replace_sync_document(&current, run_id)?;
    let bundle = build_bundle(
        &current,
        &settings.device_id,
        &settings.device_name,
        passphrase,
    )?;
    crate::vault::atomic(&folder.join(&own_file_name), &[&bundle])?;

    let conflict_count = all_conflicts.len() as i64;
    Ok(json!({
        "peers": peer_count,
        "added": totals.added,
        "updated": totals.updated,
        "deleted": totals.deleted,
        "conflicts": all_conflicts,
        "conflictCount": conflict_count,
        "collections": counts_value(&collections),
    }))
}

pub fn sync_folder(vault: &mut Vault, passphrase: &str) -> Result<Value> {
    let run_id = uuid::Uuid::new_v4().to_string();
    let started_at = now_iso();
    match sync_folder_inner(vault, passphrase, &run_id) {
        Ok(report) => {
            let finished_at = now_iso();
            record_run(
                vault,
                &run_id,
                &started_at,
                Some(&finished_at),
                "success",
                "folder",
                report["peers"].as_i64().unwrap_or(0),
                report["added"].as_i64().unwrap_or(0),
                report["updated"].as_i64().unwrap_or(0),
                report["deleted"].as_i64().unwrap_or(0),
                report["conflictCount"].as_i64().unwrap_or(0),
                &report,
                None,
            )?;
            overview_with_report(vault, Some(report))
        }
        Err(message) => {
            // Registra a falha se o cofre estiver acessível; o erro
            // original é sempre o devolvido ao chamador.
            let finished_at = now_iso();
            let _ = record_run(
                vault,
                &run_id,
                &started_at,
                Some(&finished_at),
                "error",
                "folder",
                0,
                0,
                0,
                0,
                0,
                &json!({}),
                Some(&message),
            );
            Err(message)
        }
    }
}

pub fn export_to(vault: &Vault, passphrase: &str, dest: &Path) -> Result<Value> {
    validate_passphrase(passphrase)?;
    if dest.is_dir()
        || dest
            .parent()
            .is_some_and(|parent| !parent.as_os_str().is_empty() && !parent.is_dir())
    {
        return Err("Destino de exportação inválido.".into());
    }
    let settings = ensure_settings(vault)?;
    let document = vault.sync_document()?;
    let bundle = build_bundle(
        &document,
        &settings.device_id,
        &settings.device_name,
        passphrase,
    )?;
    crate::vault::atomic(dest, &[&bundle])?;
    let run_id = uuid::Uuid::new_v4().to_string();
    let now = now_iso();
    let report = json!({"conflicts": []});
    record_run(
        vault,
        &run_id,
        &now,
        Some(&now),
        "success",
        "export",
        0,
        0,
        0,
        0,
        0,
        &report,
        None,
    )?;
    overview_with_report(vault, Some(report))
}

pub fn import_from(vault: &mut Vault, passphrase: &str, src: &Path) -> Result<Value> {
    validate_passphrase(passphrase)?;
    ensure_settings(vault)?;
    let bytes = read_bundle_file(src)?;
    let (remote, meta) = parse_bundle(&bytes, passphrase)?;
    let peer_device_id = str_field(&meta, "deviceId").to_owned();
    let local = vault.sync_document()?;
    let (merged, mut report) = merge_documents(&local, &remote)?;
    if let Some(list) = report["conflicts"].as_array().cloned() {
        let conflicts: Vec<Value> = list
            .into_iter()
            .map(|mut conflict| {
                if let Some(obj) = conflict.as_object_mut() {
                    obj.insert("peerDeviceId".into(), json!(peer_device_id));
                }
                conflict
            })
            .collect();
        report["conflicts"] = Value::Array(conflicts);
    }
    if let Some(obj) = report.as_object_mut() {
        obj.insert("peerDeviceId".into(), json!(peer_device_id));
    }
    // Valida o documento mesclado antes de persistir qualquer coisa.
    crate::domain::execute(&mut merged.clone(), json!({"type": "snapshot"}))?;
    let run_id = uuid::Uuid::new_v4().to_string();
    vault.replace_sync_document(&merged, &run_id)?;
    let now = now_iso();
    record_run(
        vault,
        &run_id,
        &now,
        Some(&now),
        "success",
        "import",
        1,
        report["added"].as_i64().unwrap_or(0),
        report["updated"].as_i64().unwrap_or(0),
        report["deleted"].as_i64().unwrap_or(0),
        report["conflictCount"].as_i64().unwrap_or(0),
        &report,
        None,
    )?;
    overview_with_report(vault, Some(report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::Vault;
    use std::path::Path;

    const VAULT_PASSWORD: &str = "senha-cofre-12345";
    const SYNC_PASSWORD: &str = "senha-sync-12345";

    fn tombstone(collection: &str, record_id: &str, deleted_at: &str, id: &str) -> Value {
        json!({
            "id": id,
            "collection": collection,
            "recordId": record_id,
            "deletedAt": deleted_at,
            "deviceId": "device-remoto",
        })
    }

    #[test]
    fn bundle_roundtrip_hides_document_and_checks_aad_metadata() {
        let document = json!({
            "name": "Família",
            "accounts": [{"id": "a", "name": "Conta secreta 927132", "initialBalance": 1000}],
        });
        let bytes = build_bundle(&document, "dev-1", "Notebook", SYNC_PASSWORD).unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(!text.contains("986727") && !text.contains("Conta secreta"));
        assert!(!text.contains("927132"));
        let (parsed, meta) = parse_bundle(&bytes, SYNC_PASSWORD).unwrap();
        assert_eq!(parsed, document);
        assert_eq!(meta["deviceId"], "dev-1");
        assert_eq!(meta["format"], "patrimonio-sync");
        assert_eq!(meta["version"], 1);
    }

    #[test]
    fn bundle_rejects_wrong_password_tampering_and_short_password() {
        let document = json!({"name": "Família", "accounts": []});
        let bytes = build_bundle(&document, "dev-1", "Notebook", SYNC_PASSWORD).unwrap();
        assert_eq!(
            parse_bundle(&bytes, "senha-sync-errada").unwrap_err(),
            SYNC_INVALID
        );
        assert_eq!(
            build_bundle(&document, "dev-1", "Notebook", "curta").unwrap_err(),
            SYNC_SHORT_PASSWORD
        );
        assert!(parse_bundle(&bytes, "curta").is_err());
        assert_eq!(parse_bundle(b"not json", SYNC_PASSWORD).unwrap_err(), SYNC_INVALID);

        // Adulterar o ciphertext.
        let mut envelope: Value = serde_json::from_slice(&bytes).unwrap();
        let mut cipher_hex = envelope["ciphertextHex"].as_str().unwrap().to_owned();
        let first = cipher_hex.remove(0);
        cipher_hex.insert(0, if first == '0' { '1' } else { '0' });
        envelope["ciphertextHex"] = json!(cipher_hex);
        let tampered = serde_json::to_vec(&envelope).unwrap();
        assert_eq!(parse_bundle(&tampered, SYNC_PASSWORD).unwrap_err(), SYNC_INVALID);

        // Adulterar metadado ligado pela AAD.
        let mut envelope: Value = serde_json::from_slice(&bytes).unwrap();
        envelope["deviceName"] = json!("Outro dispositivo");
        let tampered = serde_json::to_vec(&envelope).unwrap();
        assert_eq!(parse_bundle(&tampered, SYNC_PASSWORD).unwrap_err(), SYNC_INVALID);
    }

    #[test]
    fn merge_adds_remote_only_and_keeps_local_only() {
        let local = json!({
            "name": "Família",
            "accounts": [{"id": "a", "name": "Local", "updatedAt": "2026-01-01T00:00:00Z"}],
        });
        let remote = json!({
            "name": "Outra família",
            "accounts": [
                {"id": "a", "name": "Local", "updatedAt": "2026-01-01T00:00:00Z"},
                {"id": "b", "name": "Remota", "updatedAt": "2026-01-01T00:00:00Z"},
            ],
        });
        let (merged, report) = merge_documents(&local, &remote).unwrap();
        let ids: Vec<&str> = merged["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["id"].as_str())
            .collect();
        assert_eq!(ids, vec!["a", "b"]);
        assert_eq!(merged["name"], "Família");
        assert_eq!(report["added"], 1);
        assert_eq!(report["updated"], 0);
        assert_eq!(report["conflictCount"], 0);
        assert_eq!(report["collections"]["accounts"]["added"], 1);
    }

    #[test]
    fn merge_last_writer_wins_by_updated_at_both_directions() {
        let older = json!({"accounts": [{"id": "a", "name": "Velho", "updatedAt": "2026-01-01T00:00:00Z"}]});
        let newer = json!({"accounts": [{"id": "a", "name": "Novo", "updatedAt": "2026-02-01T00:00:00Z"}]});

        let (merged, report) = merge_documents(&older, &newer).unwrap();
        assert_eq!(merged["accounts"][0]["name"], "Novo");
        assert_eq!(report["updated"], 1);
        assert_eq!(report["conflicts"][0]["winner"], "remote");
        assert_eq!(report["conflicts"][0]["reason"], "timestamp");
        assert_eq!(report["conflicts"][0]["recordId"], "a");
        assert_eq!(report["conflicts"][0]["collection"], "accounts");

        let (merged, report) = merge_documents(&newer, &older).unwrap();
        assert_eq!(merged["accounts"][0]["name"], "Novo");
        assert_eq!(report["updated"], 0);
        assert_eq!(report["conflicts"][0]["winner"], "local");
    }

    #[test]
    fn merge_tie_without_updated_at_converges_when_inverted() {
        let local = json!({"accounts": [{"id": "x", "name": "Alpha"}]});
        let remote = json!({"accounts": [{"id": "x", "name": "Beta"}]});
        let (forward, report_f) = merge_documents(&local, &remote).unwrap();
        let (reverse, report_r) = merge_documents(&remote, &local).unwrap();
        assert_eq!(forward, reverse);
        // O maior JSON canônico vence nos dois sentidos.
        assert_eq!(forward["accounts"][0]["name"], "Beta");
        assert_eq!(report_f["conflicts"][0]["winner"], "remote");
        assert_eq!(report_f["conflicts"][0]["reason"], "tie");
        assert_eq!(report_r["conflicts"][0]["winner"], "local");
    }

    #[test]
    fn merge_tombstone_removes_older_record_but_not_newer_one() {
        let local = json!({"accounts": [
            {"id": "old", "name": "Antiga", "updatedAt": "2026-01-01T00:00:00Z"},
            {"id": "new", "name": "Nova", "updatedAt": "2026-03-01T00:00:00Z"},
        ]});
        let remote = json!({
            "accounts": [],
            "syncTombstones": [
                tombstone("accounts", "old", "2026-02-01T00:00:00Z", "t1"),
                tombstone("accounts", "new", "2026-02-01T00:00:00Z", "t2"),
                // Tombstone para registro já ausente não conta como deleted.
                tombstone("accounts", "missing", "2026-02-01T00:00:00Z", "t3"),
            ],
        });
        let (merged, report) = merge_documents(&local, &remote).unwrap();
        let ids: Vec<&str> = merged["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["id"].as_str())
            .collect();
        assert_eq!(ids, vec!["new"]);
        assert_eq!(report["deleted"], 1);
        assert_eq!(report["collections"]["accounts"]["deleted"], 1);
    }

    #[test]
    fn merge_newest_tombstone_wins_and_lists_are_not_duplicated() {
        let local = json!({"syncTombstones": [
            tombstone("accounts", "a", "2026-01-01T00:00:00Z", "aaa"),
        ]});
        let remote = json!({"syncTombstones": [
            tombstone("accounts", "a", "2026-02-01T00:00:00Z", "bbb"),
            tombstone("accounts", "a", "2026-02-01T00:00:00Z", "ccc"),
        ]});
        let (merged, _) = merge_documents(&local, &remote).unwrap();
        let tombs = merged["syncTombstones"].as_array().unwrap();
        assert_eq!(tombs.len(), 1);
        assert_eq!(tombs[0]["id"], "ccc");

        let same = json!({"syncTombstones": [
            tombstone("accounts", "a", "2026-01-01T00:00:00Z", "aaa"),
        ]});
        let (merged, _) = merge_documents(&same, &same).unwrap();
        assert_eq!(merged["syncTombstones"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn merge_deduplicates_records_without_id_by_json() {
        let local = json!({"notes": [{"text": "sem id"}, {"text": "outra"}]});
        let remote = json!({"notes": [{"text": "sem id"}, {"text": "terceira"}]});
        let (merged, report) = merge_documents(&local, &remote).unwrap();
        assert_eq!(merged["notes"].as_array().unwrap().len(), 3);
        assert_eq!(report["added"], 1);
    }

    fn make_vault(root: &Path) -> Vault {
        let mut vault = Vault::new(root.to_path_buf()).unwrap();
        vault.create("Família", VAULT_PASSWORD).unwrap();
        vault
    }

    fn put_account(vault: &mut Vault, id: &str, name: &str, balance: i64, updated_at: &str) {
        vault
            .execute(json!({
                "type": "put",
                "collection": "accounts",
                "item": {
                    "id": id, "name": name, "initialBalance": balance,
                    "updatedAt": updated_at,
                },
            }))
            .unwrap();
    }

    fn account_ids(vault: &Vault) -> Vec<String> {
        let document = vault.sync_document().unwrap();
        let mut ids: Vec<String> = document["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["id"].as_str().map(str::to_owned))
            .collect();
        ids.sort();
        ids
    }

    fn configured_pair(tmp: &Path) -> (Vault, Vault, PathBuf) {
        let folder = tmp.join("shared");
        fs::create_dir_all(&folder).unwrap();
        let a = make_vault(&tmp.join("a"));
        let b = make_vault(&tmp.join("b"));
        configure(&a, "Notebook A", folder.to_str().unwrap()).unwrap();
        configure(&b, "Notebook B", folder.to_str().unwrap()).unwrap();
        (a, b, folder)
    }

    #[test]
    fn two_vaults_sync_folder_merges_and_is_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut a, mut b, _folder) = configured_pair(tmp.path());
        put_account(&mut a, "acc-a", "Conta A", 10000, "2026-01-01T00:00:00Z");
        put_account(&mut b, "acc-b", "Conta B", 20000, "2026-01-01T00:00:00Z");

        let report_a = sync_folder(&mut a, SYNC_PASSWORD).unwrap();
        assert_eq!(report_a["lastReport"]["peers"], 0);
        assert_eq!(report_a["lastReport"]["added"], 0);

        let report_b = sync_folder(&mut b, SYNC_PASSWORD).unwrap();
        assert_eq!(report_b["lastReport"]["added"], 1);
        assert_eq!(account_ids(&b), vec!["acc-a", "acc-b"]);

        // O par aparece no overview de A sem descriptografar nada.
        let overview_a = overview(&a).unwrap();
        assert!(overview_a["configured"].as_bool().unwrap());
        assert_eq!(overview_a["peers"].as_array().unwrap().len(), 1);
        assert_eq!(overview_a["peers"][0]["deviceName"], "Notebook B");
        assert!(overview_a["lastSyncAt"].is_string());

        let report_a2 = sync_folder(&mut a, SYNC_PASSWORD).unwrap();
        assert_eq!(report_a2["lastReport"]["added"], 1);
        assert_eq!(account_ids(&a), vec!["acc-a", "acc-b"]);

        // Repetir a sincronização é idempotente: nada muda, nada duplica.
        for vault in [&mut a, &mut b] {
            let result = sync_folder(vault, SYNC_PASSWORD).unwrap();
            assert_eq!(result["lastReport"]["added"], 0);
            assert_eq!(result["lastReport"]["updated"], 0);
            assert_eq!(result["lastReport"]["deleted"], 0);
            assert_eq!(result["lastReport"]["conflictCount"], 0);
        }
        assert_eq!(account_ids(&a), vec!["acc-a", "acc-b"]);
        assert_eq!(account_ids(&b), vec!["acc-a", "acc-b"]);
    }

    #[test]
    fn two_vaults_conflict_winner_and_tombstone_propagate() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut a, mut b, _folder) = configured_pair(tmp.path());
        // Os timestamps são fixados direto no documento porque o `put`
        // do domínio carimba `updatedAt` com o instante atual (não
        // preserva o valor enviado pelo cliente).
        let edit_shared = |vault: &mut Vault, name: &str, updated_at: &str| {
            let mut document = vault.sync_document().unwrap();
            for account in document["accounts"].as_array_mut().unwrap() {
                if account["id"] == "shared" {
                    account["name"] = json!(name);
                    account["updatedAt"] = json!(updated_at);
                }
            }
            vault
                .replace_sync_document(&document, &uuid::Uuid::new_v4().to_string())
                .unwrap();
        };
        put_account(&mut a, "shared", "Original", 1000, "2026-01-01T00:00:00Z");
        edit_shared(&mut a, "Original", "2026-01-01T00:00:00Z");
        sync_folder(&mut a, SYNC_PASSWORD).unwrap();
        sync_folder(&mut b, SYNC_PASSWORD).unwrap();
        assert_eq!(account_ids(&b), vec!["shared"]);

        // Edição mais nova em A vence nos dois dispositivos: B publica
        // a edição de fevereiro e A mescla contra ela na sincronização.
        edit_shared(&mut a, "Nome A", "2026-03-01T00:00:00Z");
        edit_shared(&mut b, "Nome B", "2026-02-01T00:00:00Z");
        sync_folder(&mut b, SYNC_PASSWORD).unwrap();
        let result_a = sync_folder(&mut a, SYNC_PASSWORD).unwrap();
        let conflicts = result_a["lastReport"]["conflicts"].as_array().unwrap();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0]["recordId"], "shared");
        assert_eq!(conflicts[0]["winner"], "local");
        assert_eq!(conflicts[0]["reason"], "timestamp");
        sync_folder(&mut b, SYNC_PASSWORD).unwrap();
        let name_of = |vault: &Vault| {
            vault.sync_document().unwrap()["accounts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["id"] == "shared")
                .map(|item| item["name"].as_str().unwrap_or("").to_owned())
                .unwrap_or_default()
        };
        assert_eq!(name_of(&a), "Nome A");
        assert_eq!(name_of(&b), "Nome A");

        // Exclusão em A (tombstone) remove o registro em B.
        let device_a = overview(&a).unwrap()["deviceId"].as_str().unwrap().to_owned();
        let mut document = a.sync_document().unwrap();
        document["accounts"]
            .as_array_mut()
            .unwrap()
            .retain(|item| item["id"] != "shared");
        document["syncTombstones"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id": uuid::Uuid::new_v4().to_string(),
                "collection": "accounts",
                "recordId": "shared",
                "deletedAt": "2026-04-01T00:00:00Z",
                "deviceId": device_a,
            }));
        a.replace_sync_document(&document, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        sync_folder(&mut a, SYNC_PASSWORD).unwrap();
        let result_b = sync_folder(&mut b, SYNC_PASSWORD).unwrap();
        assert_eq!(result_b["lastReport"]["deleted"], 1);
        assert!(account_ids(&b).is_empty());
        assert!(account_ids(&a).is_empty());
    }

    #[test]
    fn export_import_wrong_password_and_locked_vault_do_not_change_data() {
        let tmp = tempfile::tempdir().unwrap();
        let mut a = make_vault(tmp.path().join("a").as_path());
        let mut b = make_vault(tmp.path().join("b").as_path());
        put_account(&mut a, "exp-a", "Exportada", 5000, "2026-01-01T00:00:00Z");
        let dest = tmp.path().join("pacote.patrimonio-sync");

        assert_eq!(
            export_to(&a, "curta", &dest).unwrap_err(),
            SYNC_SHORT_PASSWORD
        );
        let exported = export_to(&a, SYNC_PASSWORD, &dest).unwrap();
        assert_eq!(exported["lastReport"]["conflicts"].as_array().unwrap().len(), 0);
        assert!(dest.is_file());

        let before = b.sync_document().unwrap().to_string();
        assert_eq!(
            import_from(&mut b, "senha-sync-errada", &dest).unwrap_err(),
            SYNC_INVALID
        );
        assert_eq!(b.sync_document().unwrap().to_string(), before);

        let imported = import_from(&mut b, SYNC_PASSWORD, &dest).unwrap();
        assert_eq!(imported["lastReport"]["added"], 1);
        assert_eq!(account_ids(&b), vec!["exp-a"]);

        assert!(import_from(&mut b, SYNC_PASSWORD, &tmp.path().join("missing.sync")).is_err());

        // Cofre bloqueado: erro claro e nenhuma escrita.
        b.lock();
        assert_eq!(
            import_from(&mut b, SYNC_PASSWORD, &dest).unwrap_err(),
            "Espaço bloqueado."
        );
        assert_eq!(
            sync_folder(&mut b, SYNC_PASSWORD).unwrap_err(),
            "Espaço bloqueado."
        );
        assert_eq!(
            export_to(&b, SYNC_PASSWORD, &tmp.path().join("x.sync")).unwrap_err(),
            "Espaço bloqueado."
        );
    }

    #[test]
    fn configure_validates_folder_name_and_wrong_sync_password_is_recorded() {
        let tmp = tempfile::tempdir().unwrap();
        let mut a = make_vault(tmp.path().join("a").as_path());
        let folder = tmp.path().join("shared");
        fs::create_dir_all(&folder).unwrap();

        assert_eq!(
            configure(&a, "Nome", tmp.path().join("nope").to_str().unwrap()).unwrap_err(),
            FOLDER_INVALID
        );
        let a_file = tmp.path().join("arquivo.txt");
        fs::write(&a_file, b"x").unwrap();
        assert_eq!(
            configure(&a, "Nome", a_file.to_str().unwrap()).unwrap_err(),
            FOLDER_INVALID
        );
        // Nome vazio volta ao padrão; sincronizar sem pasta falha claro.
        let configured = configure(&a, "  ", "").unwrap();
        assert_eq!(configured["deviceName"], "Este dispositivo");
        assert!(!configured["configured"].as_bool().unwrap());
        let device_id = configured["deviceId"].as_str().unwrap().to_owned();
        assert_eq!(
            sync_folder(&mut a, SYNC_PASSWORD).unwrap_err(),
            "Configure uma pasta de sincronização primeiro."
        );
        // O deviceId nunca muda ao reconfigurar.
        let configured = configure(&a, "Novo nome", folder.to_str().unwrap()).unwrap();
        assert_eq!(configured["deviceId"], device_id);
        assert_eq!(configured["deviceName"], "Novo nome");

        // Senha errada não altera o documento e fica registrada como erro.
        put_account(&mut a, "acc-a", "Conta A", 1000, "2026-01-01T00:00:00Z");
        let mut b = make_vault(tmp.path().join("b").as_path());
        configure(&b, "Notebook B", folder.to_str().unwrap()).unwrap();
        put_account(&mut b, "acc-b", "Conta B", 2000, "2026-01-01T00:00:00Z");
        sync_folder(&mut b, SYNC_PASSWORD).unwrap();
        let before = a.sync_document().unwrap().to_string();
        assert_eq!(
            sync_folder(&mut a, "senha-sync-errada").unwrap_err(),
            SYNC_INVALID
        );
        assert_eq!(a.sync_document().unwrap().to_string(), before);
        let runs = overview(&a).unwrap()["runs"].as_array().unwrap().clone();
        assert_eq!(runs[0]["status"], "error");
        assert_eq!(runs[0]["direction"], "folder");
    }

    #[test]
    fn overview_limits_runs_to_twenty_and_reports_last_sync() {
        let tmp = tempfile::tempdir().unwrap();
        let a = make_vault(tmp.path().join("a").as_path());
        configure(&a, "Notebook", "").unwrap();
        for i in 1..=25 {
            let stamp = format!("2026-01-{i:02}T00:{:02}:00Z", i % 60);
            record_run(
                &a,
                &uuid::Uuid::new_v4().to_string(),
                &stamp,
                Some(&stamp),
                "success",
                "export",
                0,
                0,
                0,
                0,
                0,
                &json!({"conflicts": []}),
                None,
            )
            .unwrap();
        }
        let overview = overview(&a).unwrap();
        assert_eq!(overview["runs"].as_array().unwrap().len(), 20);
        assert_eq!(overview["lastSyncAt"], "2026-01-25T00:25:00Z");
        assert_eq!(overview["runs"][0]["startedAt"], "2026-01-25T00:25:00Z");
        assert!(overview["deviceId"].as_str().is_some_and(|id| !id.is_empty()));
    }
}
