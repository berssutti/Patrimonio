use crate::domain;
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{rand_core::RngCore, Aead, OsRng},
    KeyInit, XChaCha20Poly1305,
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;
type Result<T> = std::result::Result<T, String>;
const INVALID: &str = "Senha incorreta ou arquivo inválido.";
/// Esquema SQLCipher vigente. Cada migração nova em `migrations/` incrementa
/// este valor e exige bloco correspondente em `migrate` (ver
/// `CONTRIBUTING.md`).
const CURRENT_SCHEMA_VERSION: i32 = 8;
pub(crate) const MAGIC: &[u8; 8] = b"PATRIM01";
const SLOT: usize = 16 + 24 + 48;
pub(crate) const HEADER: usize = 8 + 2 * SLOT;
/// Nome provisório do espaço migrado do ponteiro legado (`active` sem
/// `spaces.json`): o nome real só é conhecido após desbloquear (o documento
/// fica cifrado), quando `unlock` substitui o provisório pelo nome gravado
/// no documento — apenas enquanto o provisório continuar intacto, para não
/// sobrescrever uma renomeação posterior do índice.
const LEGACY_SPACE_NAME: &str = "Espaço principal";
const INDEX_INVALID: &str = "Índice de espaços inválido ou corrompido.";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpaceEntry {
    id: String,
    name: String,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpaceIndex {
    version: u32,
    active_id: Option<String>,
    spaces: Vec<SpaceEntry>,
}

impl Default for SpaceIndex {
    fn default() -> Self {
        Self {
            version: 1,
            active_id: None,
            spaces: Vec::new(),
        }
    }
}

fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn clean_space_name(name: &str) -> Result<String> {
    let clean = name.trim();
    if clean.is_empty()
        || clean.chars().count() > 80
        || clean.chars().any(|c| c.is_control())
    {
        return Err("Informe um nome de 1 a 80 caracteres para o espaço.".into());
    }
    Ok(clean.to_string())
}

fn space_entry_value(entry: &SpaceEntry) -> Value {
    json!({
        "id": entry.id,
        "name": entry.name,
        "createdAt": entry.created_at,
        "updatedAt": entry.updated_at,
    })
}
fn wrap(password: &str, key: &[u8]) -> Result<Vec<u8>> {
    let mut slot = vec![0; 40];
    OsRng.fill_bytes(&mut slot);
    let wrapped = cipher(password, &slot[..16])?
        .encrypt(slot[16..40].into(), key)
        .map_err(invalid)?;
    slot.extend(wrapped);
    Ok(slot)
}
fn unseal(h: &[u8], secret: &str) -> Result<Zeroizing<Vec<u8>>> {
    if h.len() != HEADER || &h[..8] != MAGIC {
        return Err(INVALID.into());
    }
    for slot in h[8..].chunks_exact(SLOT) {
        if slot.iter().all(|b| *b == 0) {
            continue;
        }
        if let Ok(key) = cipher(secret, &slot[..16])?.decrypt(slot[16..40].into(), &slot[40..]) {
            return Ok(Zeroizing::new(key));
        }
    }
    Err(INVALID.into())
}
fn io<T>(_: T) -> String {
    "Falha ao acessar os dados. Verifique espaço e permissões.".into()
}
fn invalid<T>(_: T) -> String {
    INVALID.into()
}

/// Fase 1/8B: anexa ao snapshot um alerta quando a execução mais recente da
/// sincronização entre dispositivos terminou com erro/parcial. Respeita o
/// módulo `sync` do perfil (sem o módulo, nenhum sinal de sincronização
/// aparece) e nunca altera o documento. A chave inclui o instante da
/// execução: uma falha nova é um alerta novo, mesmo se a anterior foi
/// dispensada. O estado persistido (`alerts` do documento) é mesclado
/// sobre a condição, como nos demais tipos.
fn append_sync_failure_alert(
    snapshot: &mut Value,
    db: &Connection,
    document: &Value,
    viewer: Option<&crate::family::Viewer>,
) {
    if snapshot.get("dashboardAlerts").is_none() {
        return;
    }
    if let Some(viewer) = viewer {
        if viewer.permissions["modules"]["sync"] == Value::Bool(false) {
            return;
        }
    }
    let latest = db.query_row(
        "SELECT status, started_at, error_message FROM device_sync_runs \
         ORDER BY started_at DESC, rowid DESC LIMIT 1",
        [],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        },
    );
    let Ok((status, started_at, message)) = latest else {
        return;
    };
    if status == "success" {
        return;
    }
    let mut alert = json!({
        "id": if started_at.trim().is_empty() {
            "sync:last_run".to_owned()
        } else {
            format!("sync:{started_at}")
        },
        "kind": "sync_failure",
        "severity": if status == "error" { "critical" } else { "warning" },
        "title": "Falha de sincronização",
        "message": message.filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| "A última sincronização entre dispositivos não foi concluída com sucesso.".to_owned()),
        "date": started_at,
        "runStatus": status,
        "entityKind": "sync",
        "entityId": "",
    });
    let persisted: Vec<Value> = document["alerts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    crate::domain::alerts::apply_persisted(&mut alert, &persisted);
    if let Some(list) = snapshot["alerts"].as_array_mut() {
        list.push(alert);
    }
    crate::domain::alerts::rebuild(snapshot);
}

/// Fase 8B: anexa alertas para relatórios proativos não lidos **do perfil
/// ativo** (tabela `ai_reports`, escopo por perfil). Sem perfil (legado),
/// sem o módulo `ai` ou sem `overview`, nenhum alerta de relatório
/// aparece; ler o relatório na central própria resolve a condição.
/// Nunca altera documento nem auditoria.
fn append_report_alerts(
    snapshot: &mut Value,
    db: &Connection,
    document: &Value,
    viewer: Option<&crate::family::Viewer>,
) {
    if snapshot.get("dashboardAlerts").is_none() {
        return;
    }
    let Some(viewer) = viewer else {
        return;
    };
    if viewer.permissions["modules"]["ai"] == Value::Bool(false) {
        return;
    }
    let Ok(mut stmt) = db.prepare(
        "SELECT id, type, period, created_at FROM ai_reports \
         WHERE user_id=? AND read_at IS NULL \
         ORDER BY created_at DESC, rowid DESC LIMIT 10",
    ) else {
        return;
    };
    let rows = stmt.query_map([viewer.user_id.as_str()], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    });
    let Ok(rows) = rows else {
        return;
    };
    let persisted: Vec<Value> = document["alerts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut fresh: Vec<Value> = Vec::new();
    for row in rows.flatten() {
        let (report_id, report_type, period, created_at) = row;
        let mut alert = json!({
            "id": format!("report:{report_id}"),
            "kind": "report_new",
            "severity": "warning",
            "title": "Novo relatório proativo",
            "message": format!("O relatório \"{report_type}\" ({period}) está disponível e não foi lido."),
            "reportId": report_id.clone(),
            "period": period,
            "date": created_at,
            "entityKind": "ai_report",
            "entityId": report_id,
        });
        crate::domain::alerts::apply_persisted(&mut alert, &persisted);
        fresh.push(alert);
    }
    if fresh.is_empty() {
        return;
    }
    if let Some(list) = snapshot["alerts"].as_array_mut() {
        list.extend(fresh);
    }
    crate::domain::alerts::rebuild(snapshot);
}
/// 0.12.0: anexa ao snapshot o alerta de backup pendente (sem backup há
/// mais de 7 dias, ou nenhum backup ainda num espaço com dados). Só é gerado
/// para perfis administradores não somente-leitura (proprietário/`manageUsers`
/// ou modo legado), pois backup é uma ação deles. A condição é calculada no
/// dispositivo a partir de `backup.json`, sem alterar o documento; o estado
/// persistido (`alerts` do documento) é mesclado por chave estável como nos
/// demais alertas.
fn append_backup_alert(
    snapshot: &mut Value,
    root: &Path,
    document: &Value,
    viewer: Option<&crate::family::Viewer>,
) {
    if snapshot.get("dashboardAlerts").is_none() {
        return;
    }
    if let Some(v) = viewer {
        if !crate::family::is_owner_or_manager(Some(v)) || v.permissions["readOnly"] == true {
            return;
        }
    }
    let has_data = ["accounts", "transactions", "investments", "assets"]
        .iter()
        .any(|name| {
            document[*name]
                .as_array()
                .is_some_and(|items| !items.is_empty())
        });
    let Some(mut alert) = crate::backup::backup_alert(root, has_data) else {
        return;
    };
    let persisted: Vec<Value> = document["alerts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    crate::domain::alerts::apply_persisted(&mut alert, &persisted);
    if let Some(list) = snapshot["alerts"].as_array_mut() {
        list.push(alert);
    }
    crate::domain::alerts::rebuild(snapshot);
}

/// Fase 8A: anexa ao snapshot da sessão o estado de verificação do
/// livro-razão persistido. O documento continua sendo a fonte dos saldos
/// do snapshot; o livro é validado contra ele em cada escrita/abertura e
/// o resultado é exposto aqui somente a perfis administradores
/// (proprietário/`manageUsers` ou modo legado) — para os demais o campo é
/// apenas `{available: false, restricted: true}`, sem ids de contas.
/// Nunca altera o documento nem a auditoria.
fn append_ledger_status(
    snapshot: &mut Value,
    db: &Connection,
    document: &Value,
    viewer: Option<&crate::family::Viewer>,
) {
    let allowed = match viewer {
        None => true,
        Some(v) => crate::family::is_owner_or_manager(Some(v)),
    };
    if !allowed {
        snapshot["ledger"] = json!({"available": false, "restricted": true});
        return;
    }
    match crate::ledger::status(db, document) {
        Ok(status) => snapshot["ledger"] = status,
        Err(error) => snapshot["ledger"] = json!({"available": false, "error": error}),
    }
}

/// Fase 8A: primeira entidade adicionada numa coleção ao passar de
/// `before` para `after` (ex.: o lote criado por `import_batch` ou a
/// conciliação criada por `reconcile`, cujos ids nascem no motor).
fn first_added_id(before: &Value, after: &Value, collection: &str) -> Option<String> {
    let existing: std::collections::HashSet<&str> = before[collection]
        .as_array()
        .map(|rows| rows.iter().filter_map(|r| r["id"].as_str()).collect())
        .unwrap_or_default();
    after[collection].as_array().and_then(|rows| {
        rows.iter()
            .filter_map(|r| r["id"].as_str())
            .find(|id| !existing.contains(id))
            .map(str::to_owned)
    })
}

/// Fase 8A: grava a linha de auditoria detalhada de uma ação do domínio,
/// na transação corrente. O antes/depois vem do diff entre os documentos
/// anterior e posterior (registro único ou coleções afetadas), redigido e
/// limitado em `audit.rs`; o autor é o perfil ativo (`""` no legado).
fn audit_action(
    db: &Connection,
    kind: &str,
    action: &Value,
    before: &Value,
    after: &Value,
    user_id: &str,
) -> Result<()> {
    let diff = crate::audit::diff_documents(before, after);
    let mut entity_id = action["id"]
        .as_str()
        .or_else(|| action["item"]["id"].as_str())
        .or_else(|| action["reconciliationId"].as_str())
        .or_else(|| action["batchId"].as_str())
        .or_else(|| action["investmentId"].as_str())
        .or_else(|| action["sourceId"].as_str())
        .map(str::to_owned)
        .or_else(|| diff.entity_id.clone());
    if entity_id.is_none() || kind == "reconcile" {
        if kind == "reconcile" {
            entity_id = first_added_id(before, after, "reconciliations").or(entity_id);
        }
    }
    if entity_id.is_none() {
        entity_id = match kind {
            "import_batch" => first_added_id(before, after, "importBatches"),
            "installment_purchase" | "generate_recurrence" => {
                let added = first_added_id(before, after, "transactions");
                added.or_else(|| {
                    after["transactions"]
                        .as_array()
                        .and_then(|rows| {
                            rows.iter().find(|t| {
                                !before["transactions"]
                                    .as_array()
                                    .map(|old| {
                                        old.iter().any(|o| o["id"] == t["id"])
                                    })
                                    .unwrap_or(false)
                            })
                        })
                        .and_then(|t| t["purchaseId"].as_str())
                        .map(str::to_owned)
                })
            }
            _ => None,
        };
    }
    let collection = action["collection"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| diff.collection.clone());
    crate::audit::record(
        db,
        &crate::audit::AuditInput {
            operation: kind,
            collection: collection.as_deref(),
            entity_id: entity_id.as_deref(),
            before: Some(&diff.before),
            after: Some(&diff.after),
            user_id,
        },
    )
}

pub fn atomic(path: &Path, parts: &[&[u8]]) -> Result<()> {
    let mut out = NamedTempFile::new_in(path.parent().ok_or(INVALID)?).map_err(io)?;
    for bytes in parts {
        out.write_all(bytes).map_err(io)?
    }
    out.as_file().sync_all().map_err(io)?;
    out.persist(path).map_err(io)?;
    #[cfg(unix)]
    File::open(path.parent().unwrap())
        .and_then(|f| f.sync_all())
        .map_err(io)?;
    Ok(())
}
fn cipher(password: &str, salt: &[u8]) -> Result<XChaCha20Poly1305> {
    let mut k = Zeroizing::new([0u8; 32]);
    Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(65536, 3, 1, Some(32)).map_err(invalid)?,
    )
    .hash_password_into(password.as_bytes(), salt, &mut *k)
    .map_err(invalid)?;
    Ok(XChaCha20Poly1305::new((&*k).into()))
}
fn connect(path: &Path, key: &[u8]) -> Result<Connection> {
    let db = Connection::open(path).map_err(io)?;
    let pragma = Zeroizing::new(format!(
        "PRAGMA key = \"x'{}'\";",
        Zeroizing::new(hex::encode(key)).as_str()
    ));
    db.execute_batch(&pragma).map_err(invalid)?;
    db.query_row("pragma cipher_version", [], |r| r.get::<_, String>(0))
        .map_err(invalid)?;
    db.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL; PRAGMA journal_mode=DELETE;").map_err(invalid)?;
    Ok(db)
}
pub struct Vault {
    pub root: PathBuf,
    db: Option<Connection>,
    _lock: File,
    /// Autor das escritas fora do fluxo `execute_for` (Open Finance,
    /// sincronização entre dispositivos, backup/restauração): os comandos
    /// do desktop registram o perfil ativo da sessão aqui antes de invocar
    /// esses serviços e limpam logo após. `""` = legado/sem perfil.
    audit_user_id: String,
}
impl Vault {
    pub fn new(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root).map_err(io)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("lock"))
            .map_err(io)?;
        fs2::FileExt::try_lock_exclusive(&lock)
            .map_err(|_| "O espaço já está aberto em outra instância.")?;
        // Um único lock de instância para a pasta inteira (todos os espaços);
        // o índice é carregado/criado já sob o lock. Índice corrompido falha
        // alto aqui em vez de ser sobrescrito silenciosamente.
        Self::ensure_index_at(&root)?;
        Ok(Self {
            root,
            db: None,
            _lock: lock,
            audit_user_id: String::new(),
        })
    }
    fn pointer(&self) -> PathBuf {
        self.root.join("active")
    }
    /// Índice vigente, criado (ou migrado do ponteiro legado) quando ausente.
    fn ensure_index(&self) -> Result<SpaceIndex> {
        Self::ensure_index_at(&self.root)
    }
    fn ensure_index_at(root: &Path) -> Result<SpaceIndex> {
        let path = root.join("spaces.json");
        if path.exists() {
            let raw = fs::read_to_string(&path).map_err(io)?;
            let mut index: SpaceIndex =
                serde_json::from_str(&raw).map_err(|_| INDEX_INVALID.to_string())?;
            if index.version != 1 {
                return Err(INDEX_INVALID.into());
            }
            let mut seen = std::collections::HashSet::new();
            for entry in &index.spaces {
                if uuid::Uuid::parse_str(&entry.id).is_err() || !seen.insert(entry.id.clone()) {
                    return Err(INDEX_INVALID.into());
                }
            }
            // Recuperação mínima: ponteiro ativo órfão volta ao primeiro
            // espaço em vez de fingir um banco inexistente.
            if index
                .active_id
                .as_deref()
                .is_some_and(|id| !seen.contains(id))
            {
                index.active_id = index.spaces.first().map(|e| e.id.clone());
                Self::persist_index_at(root, &index)?;
            } else {
                Self::sync_pointer_at(root, &index)?;
            }
            return Ok(index);
        }
        // Migração do espaço único legado: o ponteiro `active` vira o
        // primeiro item do índice, sem tocar em banco/chave/senha.
        let pointer = root.join("active");
        if pointer.exists() {
            let id = fs::read_to_string(&pointer).map_err(io)?;
            let id = uuid::Uuid::parse_str(id.trim()).map_err(|_| INDEX_INVALID.to_string())?;
            let now = now_iso();
            let index = SpaceIndex {
                version: 1,
                active_id: Some(id.to_string()),
                spaces: vec![SpaceEntry {
                    id: id.to_string(),
                    name: LEGACY_SPACE_NAME.into(),
                    created_at: now.clone(),
                    updated_at: now,
                }],
            };
            atomic(
                &path,
                &[serde_json::to_string_pretty(&index).map_err(io)?.as_bytes()],
            )?;
            return Ok(index);
        }
        let index = SpaceIndex::default();
        atomic(
            &path,
            &[serde_json::to_string_pretty(&index).map_err(io)?.as_bytes()],
        )?;
        Ok(index)
    }
    fn persist_index_at(root: &Path, index: &SpaceIndex) -> Result<()> {
        atomic(
            &root.join("spaces.json"),
            &[serde_json::to_string_pretty(index).map_err(io)?.as_bytes()],
        )?;
        Self::sync_pointer_at(root, index)
    }
    fn sync_pointer_at(root: &Path, index: &SpaceIndex) -> Result<()> {
        let pointer = root.join("active");
        match &index.active_id {
            Some(id) => {
                let current = fs::read_to_string(&pointer).unwrap_or_default();
                if current.trim() != id {
                    atomic(&pointer, &[id.as_bytes()])?;
                }
                Ok(())
            }
            None => {
                if pointer.exists() {
                    fs::remove_file(&pointer).map_err(io)?;
                }
                Ok(())
            }
        }
    }
    fn persist_index(&self, index: &SpaceIndex) -> Result<()> {
        Self::persist_index_at(&self.root, index)
    }
    fn spaces_payload(index: &SpaceIndex) -> Value {
        json!({
            "spaces": index.spaces.iter().map(space_entry_value).collect::<Vec<_>>(),
            "activeId": index.active_id,
        })
    }
    /// Lista os espaços conhecidos (somente metadados públicos do índice) e
    /// qual deles está selecionado como ativo.
    pub fn spaces(&self) -> Result<Value> {
        Ok(Self::spaces_payload(&self.ensure_index()?))
    }
    pub fn active_space_id(&self) -> Option<String> {
        self.ensure_index().ok().and_then(|index| index.active_id)
    }
    fn find_space<'a>(index: &'a SpaceIndex, id: &str) -> Result<&'a SpaceEntry> {
        let parsed = uuid::Uuid::parse_str(id.trim())
            .map_err(|_| "Espaço não encontrado.".to_string())?;
        index
            .spaces
            .iter()
            .find(|entry| entry.id == parsed.to_string())
            .ok_or_else(|| "Espaço não encontrado.".to_string())
    }
    pub fn exists(&self) -> bool {
        match self.ensure_index() {
            Ok(index) => !index.spaces.is_empty(),
            Err(_) => self.pointer().exists(),
        }
    }
    pub fn locked(&self) -> bool {
        self.db.is_none()
    }
    pub fn lock(&mut self) {
        self.db = None;
    }
    /// Fase 8A: registra (ou limpa, com `None`) o perfil ativo usado como
    /// autor das auditorias dos serviços fora de `execute_for`.
    pub(crate) fn set_audit_user(&mut self, user_id: Option<&str>) {
        self.audit_user_id = user_id.unwrap_or("").to_owned();
    }
    /// Resolve o perfil para comandos restritos à administração (auditoria
    /// e livro-razão): com perfis cadastrados exige `viewer_id` válido de
    /// proprietário/`manageUsers`; sem perfis, modo legado (`None`).
    fn admin_viewer(
        document: &Value,
        viewer_id: Option<&str>,
        denied: &str,
    ) -> Result<Option<crate::family::Viewer>> {
        if !crate::family::has_users(document) {
            return Ok(None);
        }
        let id = viewer_id.ok_or("Selecione um perfil para continuar.")?;
        let viewer = crate::family::viewer_for(document, id)?;
        if !crate::family::is_owner_or_manager(Some(&viewer)) {
            return Err(denied.to_owned());
        }
        Ok(Some(viewer))
    }
    fn dir_for(&self, id: &str) -> Result<PathBuf> {
        let parsed = uuid::Uuid::parse_str(id.trim())
            .map_err(|_| "Espaço não encontrado.".to_string())?;
        Ok(self.root.join(parsed.to_string()))
    }
    fn dir(&self) -> Result<PathBuf> {
        let index = self.ensure_index()?;
        let id = index
            .active_id
            .ok_or("Nenhum espaço disponível.".to_string())?;
        self.dir_for(&id)
    }
    fn stage(&self) -> Result<PathBuf> {
        let dir = self.root.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).map_err(io)?;
        Ok(dir)
    }
    /// Registra um diretório recém-criado como novo espaço (ao fim da ordem)
    /// e o torna o ativo. Devolve o JSON do registro criado.
    fn activate_new_space(&self, dir: &Path, name: &str) -> Result<Value> {
        let id = dir.file_name().unwrap().to_string_lossy().into_owned();
        let mut index = self.ensure_index()?;
        let now = now_iso();
        let entry = SpaceEntry {
            id: id.clone(),
            name: name.to_string(),
            created_at: now.clone(),
            updated_at: now,
        };
        index.spaces.push(entry.clone());
        index.active_id = Some(id);
        self.persist_index(&index)?;
        Ok(space_entry_value(&entry))
    }
    /// Aponta o espaço ativo para um diretório substituto (migração de
    /// esquema ao desbloquear ou restauração), preservando nome/ordem do
    /// registro; sem registro ativo, cria um com `fallback_name`.
    fn replace_active_space_dir(&self, dir: &Path, fallback_name: &str) -> Result<()> {
        let new_id = dir.file_name().unwrap().to_string_lossy().into_owned();
        let mut index = self.ensure_index()?;
        let now = now_iso();
        let replaced = match &index.active_id {
            Some(active) => index
                .spaces
                .iter_mut()
                .find(|entry| entry.id == *active)
                .map(|entry| {
                    entry.id = new_id.clone();
                    entry.updated_at = now.clone();
                })
                .is_some(),
            None => false,
        };
        if !replaced {
            let active_is_none = index.active_id.is_none();
            if let Some(entry) = index.spaces.first_mut().filter(|_| active_is_none) {
                entry.id = new_id.clone();
                entry.updated_at = now.clone();
            } else {
                index.spaces.push(SpaceEntry {
                    id: new_id.clone(),
                    name: fallback_name.to_string(),
                    created_at: now.clone(),
                    updated_at: now,
                });
            }
        }
        index.active_id = Some(new_id);
        self.persist_index(&index)
    }
    fn activate(&self, dir: &Path) -> Result<()> {
        self.replace_active_space_dir(dir, LEGACY_SPACE_NAME)
    }
    /// Tradicional: cria o primeiro espaço (recusa quando já existe algum).
    /// A assinatura e o comportamento ao desbloquear continuam os mesmos.
    pub fn create(&mut self, name: &str, password: &str) -> Result<Value> {
        if self.exists() {
            return Err("Espaço já existente.".into());
        }
        self.create_space(name, password)
    }
    /// Cria um espaço adicional (ou o primeiro) com banco/chave próprios,
    ///indexa no fim da ordem e o torna ativo já desbloqueado.
    pub fn create_space(&mut self, name: &str, password: &str) -> Result<Value> {
        let clean = clean_space_name(name)?;
        if password.chars().count() < 10 {
            return Err("Informe o nome e uma senha de pelo menos 10 caracteres.".into());
        }
        let dir = self.stage()?;
        let mut key = Zeroizing::new([0u8; 32]);
        OsRng.fill_bytes(&mut *key);
        let mut header = Vec::from(*MAGIC);
        header.extend(wrap(password, key.as_slice())?);
        header.resize(HEADER, 0);
        atomic(&dir.join("key"), &[&header])?;
        let db = connect(&dir.join("ledger.db"), &*key)?;
        db.execute_batch(include_str!("../migrations/001.sql"))
            .map_err(io)?;
        db.execute_batch(include_str!("../migrations/003_ai.sql"))
            .map_err(io)?;
        db.execute_batch(include_str!("../migrations/004_open_finance.sql"))
            .map_err(io)?;
        db.execute_batch(include_str!("../migrations/005_device_sync.sql"))
            .map_err(io)?;
        db.execute_batch(include_str!("../migrations/006_ledger.sql"))
            .map_err(io)?;
        db.execute_batch(include_str!("../migrations/007_ai_advanced.sql"))
            .map_err(io)?;
        db.execute_batch(include_str!("../migrations/008_audit.sql"))
            .map_err(io)?;
        let data = json!({"name":clean,"categories":[{"id":"food","kind":"expense","name":"Alimentação"},{"id":"home","kind":"expense","name":"Moradia"},{"id":"transport","kind":"expense","name":"Transporte"},{"id":"salary","kind":"income","name":"Salário"}]});
        db.execute("INSERT INTO household VALUES(1, ?)", [data.to_string()])
            .map_err(io)?;
        // Fase 8A: cofre novo já nasce com o livro coerente (vazio, pois o
        // documento inicial não tem contas nem lançamentos) e verificado.
        crate::ledger::rebuild(&db, &data)?;
        let mut snapshot = read_snapshot(&db)?;
        append_ledger_status(&mut snapshot, &db, &data, None);
        append_backup_alert(&mut snapshot, &self.root, &data, None);
        self.activate_new_space(&dir, &clean)?;
        self.db = Some(db);
        Ok(snapshot)
    }
    /// Seleciona o espaço ativo e bloqueia o atual (um espaço aberto por
    /// vez). Devolve o payload de `spaces()` já atualizado.
    pub fn select_space(&mut self, id: &str) -> Result<Value> {
        let target = {
            let mut index = self.ensure_index()?;
            let entry = Self::find_space(&index, id)?.clone();
            self.lock();
            index.active_id = Some(entry.id.clone());
            self.persist_index(&index)?;
            entry
        };
        let _ = target;
        self.spaces()
    }
    /// Renomeia o rótulo do espaço no índice (não altera o nome da família
    /// dentro do documento cifrado).
    pub fn rename_space(&self, id: &str, name: &str) -> Result<Value> {
        let clean = clean_space_name(name)?;
        let mut index = self.ensure_index()?;
        let target_id = Self::find_space(&index, id)?.id.clone();
        let entry = index
            .spaces
            .iter_mut()
            .find(|entry| entry.id == target_id)
            .ok_or("Espaço não encontrado.".to_string())?;
        entry.name = clean;
        entry.updated_at = now_iso();
        let value = space_entry_value(entry);
        self.persist_index(&index)?;
        Ok(value)
    }
    /// Exclusão irreversível com confirmação forte: exige o nome exato do
    /// espaço digitado (`confirmation`) e a senha mestra válida, conferida
    /// no backend contra o arquivo `key` do espaço. Senha ou confirmação
    /// inválidas não excluem nada. Remove o diretório inteiro do espaço.
    pub fn delete_space(
        &mut self,
        id: &str,
        password: &str,
        confirmation: &str,
    ) -> Result<Value> {
        let (entry, was_active) = {
            let index = self.ensure_index()?;
            let entry = Self::find_space(&index, id)?.clone();
            (entry.clone(), index.active_id.as_deref() == Some(entry.id.as_str()))
        };
        if confirmation.trim() != entry.name {
            return Err(
                "Digite o nome do espaço exatamente para confirmar a exclusão.".into(),
            );
        }
        let dir = self.dir_for(&entry.id)?;
        // Confere a senha antes de qualquer remoção (basta desembrulhar a
        // chave gravada; o banco não precisa ser aberto). Diretório já
        // ausente é só limpeza de índice.
        if dir.join("key").exists() {
            let header = fs::read(dir.join("key")).map_err(io)?;
            unseal(&header, password)?;
        }
        if was_active {
            self.lock();
        }
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(io)?;
        }
        let mut index = self.ensure_index()?;
        index.spaces.retain(|candidate| candidate.id != entry.id);
        if was_active {
            index.active_id = index.spaces.first().map(|e| e.id.clone());
        } else if index
            .active_id
            .as_deref()
            .is_some_and(|active| !index.spaces.iter().any(|e| e.id == active))
        {
            index.active_id = index.spaces.first().map(|e| e.id.clone());
        }
        self.persist_index(&index)?;
        Ok(json!({
            "id": entry.id,
            "deleted": true,
            "wasActive": was_active,
            "activeId": index.active_id,
        }))
    }
    /// Backup `.patrimonio` de um espaço específico, sem precisar abri-lo
    /// (o arquivo copiado continua exigindo a senha do espaço ao restaurar).
    pub fn backup_space(&self, id: &str, dest: &Path) -> Result<()> {
        let index = self.ensure_index()?;
        let entry = Self::find_space(&index, id)?.clone();
        let dir = self.dir_for(&entry.id)?;
        if !dir.join("key").is_file() || !dir.join("ledger.db").is_file() {
            return Err("Espaço não encontrado ou os dados foram removidos.".into());
        }
        // Fase 8A: backup do espaço aberto é auditado no próprio cofre
        // antes da cópia (a cópia carrega a linha). Espaço fechado é apenas
        // copiado por fora — sem banco aberto não há onde registrar.
        let is_active = self
            .active_space_id()
            .is_some_and(|active| active == entry.id);
        if is_active {
            if let Some(db) = self.db.as_ref() {
                let entity = dest
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned());
                let _ = crate::audit::record_simple(
                    db,
                    "backup",
                    Some("backup"),
                    entity.as_deref(),
                    &self.audit_user_id,
                    None,
                    None,
                );
            }
        }
        atomic(
            dest,
            &[
                &fs::read(dir.join("key")).map_err(io)?,
                &fs::read(dir.join("ledger.db")).map_err(io)?,
            ],
        )
    }
    /// Cria um **novo** espaço a partir de um backup `.patrimonio`, sem
    /// sobrescrever nenhum existente. O nome vem do parâmetro quando
    /// informado; senão, do documento restaurado (ou “Espaço importado”).
    /// Ao concluir, o importado fica selecionado e bloqueado.
    pub fn import_space(
        &mut self,
        path: &Path,
        password: &str,
        name: Option<&str>,
    ) -> Result<Value> {
        let provided = match name {
            Some(candidate) if !candidate.trim().is_empty() => {
                Some(clean_space_name(candidate)?)
            }
            _ => None,
        };
        let mut file = File::open(path).map_err(io)?;
        let mut header = [0u8; HEADER];
        file.read_exact(&mut header).map_err(invalid)?;
        if &header[..8] != MAGIC {
            return Err(INVALID.into());
        }
        let dir = self.stage()?;
        let audit_user = self.audit_user_id.clone();
        let check = || -> Result<String> {
            atomic(&dir.join("key"), &[&header])?;
            let mut dest = File::create(dir.join("ledger.db")).map_err(io)?;
            std::io::copy(&mut file, &mut dest).map_err(io)?;
            dest.sync_all().map_err(io)?;
            drop(dest);
            let db = open(&dir, password)?;
            migrate(&db)?;
            let integrity: String = db
                .query_row("PRAGMA integrity_check", [], |r| r.get(0))
                .map_err(invalid)?;
            if integrity != "ok" {
                return Err(INVALID.into());
            }
            read_snapshot(&db)?;
            // Fase 8A: a importação de backup é auditada no cofre importado
            // (migrado e com o livro verificado por `migrate` antes disto).
            crate::audit::record_simple(
                &db,
                "import_backup",
                Some("backup"),
                None,
                &audit_user,
                None,
                None,
            )?;
            let document = read(&db)?;
            Ok(document["name"]
                .as_str()
                .map(str::trim)
                .filter(|candidate| clean_space_name(candidate).is_ok())
                .map(str::to_string)
                .unwrap_or_else(|| "Espaço importado".into()))
        };
        let mut validate = check;
        let document_name = match validate() {
            Ok(name) => name,
            Err(err) => {
                let _ = fs::remove_dir_all(&dir);
                return Err(err);
            }
        };
        self.lock();
        let entry = self.activate_new_space(
            &dir,
            provided.as_deref().unwrap_or(&document_name),
        )?;
        Ok(entry)
    }
    /// Seleciona e desbloqueia um espaço em um passo (a senha errada deixa
    /// o cofre bloqueado, com o espaço alvo selecionado).
    #[cfg(test)]
    pub fn unlock_space(&mut self, id: &str, password: &str) -> Result<Value> {
        self.select_space(id)?;
        self.unlock(password)
    }
    pub fn credentials(&self, current: &str, new_password: Option<&str>) -> Result<String> {
        if self.locked() {
            return Err("Desbloqueie primeiro.".into());
        }
        let dir = self.dir()?;
        let path = dir.join("key");
        let mut h = fs::read(&path).map_err(io)?;
        let key = unseal(&h, current)?;
        let mut recovery = String::new();
        if let Some(next) = new_password {
            if next.chars().count() < 10 {
                return Err("Use pelo menos 10 caracteres.".into());
            }
            h[8..8 + SLOT].copy_from_slice(&wrap(next, &key)?);
            h[8 + SLOT..].fill(0);
        } else {
            let mut bytes = Zeroizing::new([0u8; 24]);
            OsRng.fill_bytes(&mut *bytes);
            recovery = hex::encode(&*bytes);
            h[8 + SLOT..].copy_from_slice(&wrap(&recovery, &key)?);
        }
        atomic(&path, &[&h])?;
        // Fase 8A: troca de senha/chave de recuperação é auditada (sem
        // nenhum segredo no registro).
        if let Some(db) = self.db.as_ref() {
            let _ = crate::audit::record_simple(
                db,
                "credentials",
                Some("credentials"),
                None,
                &self.audit_user_id,
                None,
                None,
            );
        }
        Ok(recovery)
    }
    pub fn unlock(&mut self, password: &str) -> Result<Value> {
        let current = self.dir()?;
        let db = open(&current, password)?;
        let db = if version(&db)? < CURRENT_SCHEMA_VERSION {
            drop(db);
            // 0.12.0: antes de qualquer migração de esquema, se houver pasta
            // de backup configurada, guarda uma cópia do espaço antigo. Falha
            // ao copiar aborta a migração sem tocar no espaço original.
            crate::backup::safety_backup_before_migration(self)?;
            let staged = self.stage()?;
            let result: Result<Connection> = (|| {
                fs::copy(current.join("key"), staged.join("key")).map_err(io)?;
                fs::copy(current.join("ledger.db"), staged.join("ledger.db")).map_err(io)?;
                let db = open(&staged, password)?;
                migrate(&db)?;
                read_snapshot(&db)?;
                self.activate(&staged)?;
                Ok(db)
            })();
            if result.is_err() {
                let _ = fs::remove_dir_all(&staged);
            }
            result?
        } else {
            db
        };
        let mut snapshot = read_snapshot(&db)?;
        // Fase 8A: na abertura o livro é conferido contra o documento; se
        // estiver vazio/inconsistente (cofre migrado, backup antigo),
        // ele é reconstruído a partir do documento antes de a sessão
        // começar. O documento financeiro não é alterado. O estado da
        // verificação acompanha o snapshot de abertura (com perfis, a UI
        // descarta os dados até a escolha do perfil, como antes).
        let unlock_document = read(&db)?;
        crate::ledger::ensure(&db, &unlock_document)?;
        append_ledger_status(&mut snapshot, &db, &unlock_document, None);
        append_backup_alert(&mut snapshot, &self.root, &unlock_document, None);
        // Espaço recém-migrado do ponteiro legado ainda tem o nome provisório
        // no índice: adota o nome gravado no documento uma única vez.
        if let Ok(document) = read(&db) {
            if let Some(name) = document["name"].as_str().map(str::trim).filter(|n| {
                !n.is_empty() && clean_space_name(n).is_ok()
            }) {
                if let Ok(mut index) = self.ensure_index() {
                    let is_legacy = index
                        .active_id
                        .as_deref()
                        .and_then(|active| {
                            index
                                .spaces
                                .iter()
                                .find(|entry| entry.id == active)
                                .map(|entry| entry.name == LEGACY_SPACE_NAME)
                        })
                        .unwrap_or(false);
                    if is_legacy {
                        let active = index.active_id.clone();
                        if let Some(entry) = index
                            .spaces
                            .iter_mut()
                            .find(|entry| Some(entry.id.as_str()) == active.as_deref())
                        {
                            entry.name = name.to_string();
                            entry.updated_at = now_iso();
                            let _ = self.persist_index(&index);
                        }
                    }
                }
            }
        }
        self.db = Some(db);
        Ok(snapshot)
    }
    /// Acesso restrito aos comandos de IA. Não expõe o documento familiar
    /// pela interface: as consultas são feitas por código Rust confiável.
    pub(crate) fn with_ai_db<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
        f(db)
    }
    pub(crate) fn ai_document(&self) -> Result<Value> {
        self.with_ai_db(read)
    }
    /// Snapshot redigido para o perfil ativo. Sem perfis cadastrados mantém o
    /// snapshot legado completo; com perfis exige um `viewer_id` válido.
    pub(crate) fn ai_viewer_snapshot(&self, viewer_id: Option<&str>) -> Result<Value> {
        let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
        let mut data = read(db)?;
        let viewer = match viewer_id {
            Some(id) => Some(crate::family::viewer_for(&data, id)?),
            None if crate::family::has_users(&data) => {
                return Err("Selecione um perfil para continuar.".into())
            }
            None => None,
        };
        let mut snapshot =
            domain::execute_as(&mut data, json!({"type": "snapshot"}), viewer.as_ref())?;
        append_sync_failure_alert(&mut snapshot, db, &data, viewer.as_ref());
        append_report_alerts(&mut snapshot, db, &data, viewer.as_ref());
        append_backup_alert(&mut snapshot, &self.root, &data, viewer.as_ref());
        Ok(snapshot)
    }
    /// Documento visível para o perfil (usado para pseudonimização de nomes).
    pub(crate) fn ai_viewer_document(&self, viewer_id: Option<&str>) -> Result<Value> {
        let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
        let data = read(db)?;
        match viewer_id {
            Some(id) => {
                let viewer = crate::family::viewer_for(&data, id)?;
                let (redacted, _) = crate::family::redact_for_viewer(&data, &viewer)?;
                Ok(redacted)
            }
            None if crate::family::has_users(&data) => {
                Err("Selecione um perfil para continuar.".into())
            }
            None => Ok(data),
        }
    }
    /// Ao criar o primeiro perfil, conversas antigas sem dono (`user_id = ''`)
    /// passam a pertencer ao proprietário, preservando o histórico anterior.
    pub(crate) fn adopt_legacy_ai_conversations(&self, owner_id: &str) -> Result<()> {
        self.with_ai_db(|db| {
            db.execute(
                "UPDATE ai_conversations SET user_id=? WHERE user_id=''",
                [owner_id],
            )
            .map_err(|_| "Falha ao migrar conversas antigas.".to_string())?;
            Ok(())
        })
    }
    /// Acesso restrito à sincronização entre dispositivos (mesmas garantias
    /// do `with_ai_db`): só código Rust confiável lê/escreve pelo cofre.
    pub(crate) fn with_sync_db<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
        f(db)
    }
    pub(crate) fn sync_document(&self) -> Result<Value> {
        self.with_sync_db(read)
    }
    /// Substitui o documento da família numa única transação SQLite, já
    /// validado por um snapshot do domínio e com auditoria da sincronização.
    /// Se a validação ou qualquer escrita falhar, nada é persistido.
    pub(crate) fn replace_sync_document(&mut self, document: &Value, run_id: &str) -> Result<()> {
        let user_id = self.audit_user_id.clone();
        let db = self.db.as_mut().ok_or("Espaço bloqueado.")?;
        let tx = db.transaction().map_err(io)?;
        let before = read(&tx)?;
        domain::execute(&mut document.clone(), json!({"type": "snapshot"}))?;
        // Fase 8A: documento mesclado e livro-razão confirmam juntos; a
        // sincronização é auditada com autor (perfil da sessão, se houver).
        crate::ledger::sync(&tx, &before, document)?;
        tx.execute(
            "UPDATE household SET document=? WHERE id=1",
            [document.to_string()],
        )
        .map_err(io)?;
        let diff = crate::audit::diff_documents(&before, document);
        crate::audit::record(
            &tx,
            &crate::audit::AuditInput {
                operation: "device_sync",
                collection: Some("sync"),
                entity_id: Some(run_id),
                before: Some(&diff.before),
                after: Some(&diff.after),
                user_id: &user_id,
            },
        )?;
        tx.commit().map_err(io)?;
        Ok(())
    }
    /// Acesso restrito ao módulo Open Finance (mesmas garantias do `with_ai_db`).
    pub(crate) fn with_of_db<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
        f(db)
    }
    /// Transação única SQLite para o Open Finance: o documento do livro-razão
    /// (mutado via `domain::execute`) e as tabelas `open_finance_*` são
    /// gravados atomicamente. Se `f` devolver erro, nada é persistido.
    pub(crate) fn open_finance_transaction<T>(
        &mut self,
        f: impl FnOnce(&rusqlite::Transaction<'_>, &mut Value) -> Result<T>,
    ) -> Result<T> {
        let user_id = self.audit_user_id.clone();
        let db = self.db.as_mut().ok_or("Espaço bloqueado.")?;
        let tx = db.transaction().map_err(io)?;
        let mut data = read(&tx)?;
        let before_doc = data.clone();
        let before = data.to_string();
        let result = f(&tx, &mut data)?;
        // Valida o documento final antes de gravar (snapshot é leitura pura).
        domain::execute(&mut data.clone(), json!({"type": "snapshot"}))?;
        let after = data.to_string();
        if after != before {
            // Fase 8A: efeitos financeiros do Open Finance entram no
            // livro-razão e na auditoria na mesma transação das tabelas
            // `open_finance_*`. Operações que não alteram o documento
            // (conectar, revogar, política, execuções registradas) ficam
            // apenas nas tabelas próprias do módulo.
            crate::ledger::sync(&tx, &before_doc, &data)?;
            tx.execute(
                "UPDATE household SET document=? WHERE id=1",
                [after],
            )
            .map_err(io)?;
            let diff = crate::audit::diff_documents(&before_doc, &data);
            crate::audit::record(
                &tx,
                &crate::audit::AuditInput {
                    operation: "open_finance",
                    collection: diff.collection.as_deref(),
                    entity_id: diff.entity_id.as_deref(),
                    before: Some(&diff.before),
                    after: Some(&diff.after),
                    user_id: &user_id,
                },
            )?;
        }
        tx.commit().map_err(io)?;
        Ok(result)
    }
    #[cfg(test)]
    pub(crate) fn of_document(&self) -> Result<Value> {
        self.with_of_db(read)
    }
    fn is_read_only_kind(kind: &str) -> bool {
        matches!(
            kind,
            "snapshot"
                | "simulate"
                | "monte_carlo"
                | "retirement_plan"
                | "real_estate_plan"
                | "expense_split_preview"
                | "simulate_debt"
                | "simulate_cash_flow"
                | "simulate_career"
                | "simulate_monte_carlo"
                | "simulate_retirement_mc"
                | "simulate_income_loss"
        )
    }
    /// Ação legada com acesso total para testes.
    #[cfg(test)]
    pub fn execute(&mut self, action: Value) -> Result<Value> {
        self.execute_with(action, None, false)
    }
    /// Executa em nome do perfil ativo. Se existirem perfis cadastrados, exige
    /// `viewer_id` válido; sem perfis, mantém o comportamento legado.
    pub fn execute_for(&mut self, action: Value, viewer_id: Option<&str>) -> Result<Value> {
        self.execute_with(action, viewer_id, true)
    }
    fn execute_with(
        &mut self,
        mut action: Value,
        viewer_id: Option<&str>,
        enforce_profiles: bool,
    ) -> Result<Value> {
        let root = self.root.clone();
        let db = self.db.as_mut().ok_or("Espaço bloqueado.")?;
        let tx = db.transaction().map_err(io)?;
        let mut data = read(&tx)?;
        let viewer = if enforce_profiles && crate::family::has_users(&data) {
            let id = viewer_id.ok_or("Selecione um perfil para continuar.")?;
            Some(crate::family::viewer_for(&data, id)?)
        } else {
            None
        };
        let kind = action["type"].as_str().ok_or("Ação ausente.")?.to_owned();
        // Identificador local do dispositivo para timestamps/tombstones de sincronização.
        if let Ok(device_id) = tx.query_row(
            "SELECT device_id FROM device_sync_settings WHERE id=1",
            [],
            |row| row.get::<_, String>(0),
        ) {
            if let Some(obj) = action.as_object_mut() {
                obj.entry("deviceId".to_string())
                    .or_insert_with(|| json!(device_id));
            }
        }
        if Self::is_read_only_kind(&kind) {
            // Leitura/cenário: não grava o documento, o livro nem a auditoria.
            let mut snapshot = domain::execute_as(&mut data, action, viewer.as_ref())?;
            append_sync_failure_alert(&mut snapshot, &tx, &data, viewer.as_ref());
            append_report_alerts(&mut snapshot, &tx, &data, viewer.as_ref());
            append_backup_alert(&mut snapshot, &root, &data, viewer.as_ref());
            append_ledger_status(&mut snapshot, &tx, &data, viewer.as_ref());
            return Ok(snapshot);
        }
        let before_data = data.clone();
        let mut snapshot = domain::execute_as(&mut data, action.clone(), viewer.as_ref())?;
        append_sync_failure_alert(&mut snapshot, &tx, &data, viewer.as_ref());
        append_report_alerts(&mut snapshot, &tx, &data, viewer.as_ref());
        append_backup_alert(&mut snapshot, &root, &data, viewer.as_ref());
        // Fase 8A: documento, livro-razão e auditoria detalhada confirmam
        // na mesma transação SQLite. Se a sincronização/verificação do
        // livro ou a auditoria falhar, nada é persistido.
        crate::ledger::sync(&tx, &before_data, &data)?;
        tx.execute(
            "UPDATE household SET document=? WHERE id=1",
            [data.to_string()],
        )
        .map_err(io)?;
        let user_id = viewer
            .as_ref()
            .map(|viewer| viewer.user_id.clone())
            .unwrap_or_default();
        audit_action(&tx, &kind, &action, &before_data, &data, &user_id)?;
        append_ledger_status(&mut snapshot, &tx, &data, viewer.as_ref());
        tx.commit().map_err(io)?;
        Ok(snapshot)
    }
    /// 0.12.0: central de integridade financeira (somente leitura). Restrita
    /// a proprietário/`manageUsers` ou modo legado, porque lê o documento
    /// completo sem redação e pode citar ids de contas e investimentos.
    pub(crate) fn integrity_check_for(&self, viewer_id: Option<&str>) -> Result<Value> {
        let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
        let document = read(db)?;
        Self::admin_viewer(
            &document,
            viewer_id,
            "Sem permissão para verificar a integridade dos dados.",
        )?;
        crate::integrity::check(db, &document, chrono::Local::now().date_naive())
    }
    /// 0.12.0: lixeira de movimentações excluídas (restrita a administradores,
    /// como a auditoria). Lista apenas exclusões cujo registro ainda não
    /// existe no documento, sem duplicar o mesmo id.
    pub(crate) fn trash_list_for(&self, viewer_id: Option<&str>) -> Result<Value> {
        let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
        let document = read(db)?;
        Self::admin_viewer(
            &document,
            viewer_id,
            "Sem permissão para acessar a lixeira.",
        )?;
        crate::trash::list(db, &document)
    }
    /// 0.12.0: restaura uma movimentação excluída usando o antes/depois da
    /// auditoria. Passa pelo fluxo normal de `put` (autorização do perfil,
    /// validação do domínio, livro-razão e auditoria na mesma transação);
    /// erro de vínculo/validação é devolvido sem gravar nada.
    pub(crate) fn trash_restore_for(
        &mut self,
        viewer_id: Option<&str>,
        audit_id: i64,
    ) -> Result<Value> {
        let record = {
            let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
            let document = read(db)?;
            let viewer = Self::admin_viewer(
                &document,
                viewer_id,
                "Sem permissão para restaurar registros da lixeira.",
            )?;
            if let Some(viewer) = &viewer {
                if viewer.permissions["readOnly"] == true {
                    return Err("Este perfil é somente leitura.".into());
                }
            }
            let record = crate::trash::deleted_transaction(db, audit_id)?;
            let id = record["id"].as_str().unwrap_or("");
            if id.is_empty() {
                return Err("Movimentação da lixeira sem identificador.".into());
            }
            if document["transactions"].as_array().is_some_and(|list| {
                list.iter().any(|tx| tx["id"].as_str() == Some(id))
            }) {
                return Err("A movimentação já existe no espaço.".into());
            }
            record
        };
        let action = json!({"type": "put", "collection": "transactions", "item": record});
        let viewer_owned = viewer_id.map(str::to_owned);
        self.execute_for(action, viewer_owned.as_deref())
    }
    /// Fase 8A: consulta paginada da auditoria detalhada, restrita a
    /// proprietário/`manageUsers` (inclusive no modo legado sem perfis).
    pub(crate) fn audit_list_for(
        &self,
        viewer_id: Option<&str>,
        filters: &Value,
    ) -> Result<Value> {
        let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
        let document = read(db)?;
        Self::admin_viewer(
            &document,
            viewer_id,
            "Sem permissão para acessar a auditoria.",
        )?;
        crate::audit::list(db, filters)
    }
    /// Fase 8A: exportação CSV da auditoria filtrada, com a mesma
    /// autorização da consulta (perfil comum nunca exporta a auditoria).
    pub(crate) fn audit_csv_for(
        &self,
        viewer_id: Option<&str>,
        filters: &Value,
    ) -> Result<String> {
        let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
        let document = read(db)?;
        Self::admin_viewer(
            &document,
            viewer_id,
            "Sem permissão para acessar a auditoria.",
        )?;
        crate::audit::export_csv(db, filters)
    }
    /// Fase 8A: estado de verificação do livro-razão persistido
    /// (somente leitura; não altera livro, documento nem auditoria).
    pub(crate) fn ledger_status_for(&self, viewer_id: Option<&str>) -> Result<Value> {
        let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
        let document = read(db)?;
        Self::admin_viewer(
            &document,
            viewer_id,
            "Sem permissão para acessar o livro-razão.",
        )?;
        crate::ledger::status(db, &document)
    }
    /// Fase 8A: reconstrói o livro-razão inteiro a partir do documento
    /// (que não é alterado), verifica o resultado e audita a reconstrução
    /// na mesma transação. Exige perfil administrador não somente-leitura.
    pub(crate) fn ledger_rebuild_for(&mut self, viewer_id: Option<&str>) -> Result<Value> {
        let db = self.db.as_mut().ok_or("Espaço bloqueado.")?;
        let tx = db.transaction().map_err(io)?;
        let document = read(&tx)?;
        let viewer = Self::admin_viewer(
            &document,
            viewer_id,
            "Sem permissão para reconstruir o livro-razão.",
        )?;
        if let Some(viewer) = &viewer {
            if viewer.permissions["readOnly"] == true {
                return Err("Este perfil é somente leitura.".into());
            }
        }
        let before_status = crate::ledger::status(&tx, &document)?;
        crate::ledger::rebuild(&tx, &document)?;
        let after_status = crate::ledger::status(&tx, &document)?;
        let user_id = viewer.map(|viewer| viewer.user_id).unwrap_or_default();
        crate::audit::record_simple(
            &tx,
            "ledger_rebuild",
            Some("ledger"),
            None,
            &user_id,
            Some(&before_status),
            Some(&after_status),
        )?;
        tx.commit().map_err(io)?;
        let mut result = after_status;
        if let Some(object) = result.as_object_mut() {
            object.insert("rebuilt".into(), json!(true));
        }
        Ok(result)
    }
    pub fn backup(&self, dest: &Path) -> Result<()> {
        if self.locked() {
            return Err("Desbloqueie primeiro.".into());
        }
        let active = self
            .active_space_id()
            .ok_or("Nenhum espaço disponível.".to_string())?;
        self.backup_space(&active, dest)
    }
    /// Inspeciona um arquivo `.patrimonio` sem alterar nenhum espaço: copia
    /// para uma pasta temporária, abre com a senha informada, migra a cópia
    /// (se necessário), roda `PRAGMA integrity_check` e resume o conteúdo
    /// (nome, contagens por coleção e totais do snapshot). Serve para a
    /// pré-visualização antes de restaurar; nunca toca no espaço ativo.
    pub fn inspect_backup(path: &Path, password: &str) -> Result<Value> {
        let mut file = File::open(path).map_err(io)?;
        let size = file.metadata().map(|meta| meta.len()).unwrap_or(0);
        let mut header = [0u8; HEADER];
        file.read_exact(&mut header).map_err(invalid)?;
        if &header[..8] != MAGIC {
            return Err(INVALID.into());
        }
        let dir = tempfile::tempdir().map_err(io)?;
        let mut check = || -> Result<Value> {
            atomic(&dir.path().join("key"), &[&header])?;
            let mut dest = File::create(dir.path().join("ledger.db")).map_err(io)?;
            std::io::copy(&mut file, &mut dest).map_err(io)?;
            dest.sync_all().map_err(io)?;
            drop(dest);
            let db = open(dir.path(), password)?;
            migrate(&db)?;
            let integrity: String = db
                .query_row("PRAGMA integrity_check", [], |r| r.get(0))
                .map_err(invalid)?;
            if integrity != "ok" {
                return Err(INVALID.into());
            }
            let snapshot = read_snapshot(&db)?;
            let document = read(&db)?;
            let mut counts = serde_json::Map::new();
            for collection in domain::COLLECTIONS {
                let count = document[collection]
                    .as_array()
                    .map(Vec::len)
                    .unwrap_or(0);
                counts.insert((*collection).to_owned(), json!(count));
            }
            let summary = snapshot["summary"].clone();
            Ok(json!({
                "fileName": path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                "sizeBytes": size,
                "spaceName": document["name"],
                "counts": counts,
                "summary": summary,
                "schemaVersion": version(&db)?,
                "users": document["users"].as_array().map(Vec::len).unwrap_or(0),
            }))
        };
        check()
    }
    /// Restauração tradicional: substitui o conteúdo do espaço ativo pelo
    /// backup, preservando nome/ordem do registro no índice. Sem nenhum
    /// espaço, o backup vira o primeiro espaço.
    pub fn restore(&mut self, path: &Path, password: &str) -> Result<()> {
        let mut file = File::open(path).map_err(io)?;
        let mut header = [0u8; HEADER];
        file.read_exact(&mut header).map_err(invalid)?;
        if &header[..8] != MAGIC {
            return Err(INVALID.into());
        }
        let dir = self.stage()?;
        let audit_user = self.audit_user_id.clone();
        let check = || -> Result<String> {
            atomic(&dir.join("key"), &[&header])?;
            let mut dest = File::create(dir.join("ledger.db")).map_err(io)?;
            std::io::copy(&mut file, &mut dest).map_err(io)?;
            dest.sync_all().map_err(io)?;
            drop(dest);
            let db = open(&dir, password)?;
            migrate(&db)?;
            let integrity: String = db
                .query_row("PRAGMA integrity_check", [], |r| r.get(0))
                .map_err(invalid)?;
            if integrity != "ok" {
                return Err(INVALID.into());
            }
            read_snapshot(&db)?;
            // Fase 8A: a restauração é auditada dentro do cofre restaurado
            // (migrado e com o livro verificado por `migrate` antes disto).
            crate::audit::record_simple(
                &db,
                "restore",
                Some("backup"),
                None,
                &audit_user,
                None,
                None,
            )?;
            let document = read(&db)?;
            Ok(document["name"]
                .as_str()
                .map(str::trim)
                .filter(|candidate| clean_space_name(candidate).is_ok())
                .map(str::to_string)
                .unwrap_or_else(|| LEGACY_SPACE_NAME.into()))
        };
        let mut validate = check;
        let document_name = match validate() {
            Ok(name) => name,
            Err(err) => {
                let _ = fs::remove_dir_all(&dir);
                return Err(err);
            }
        };
        self.replace_active_space_dir(&dir, &document_name)?;
        self.lock();
        Ok(())
    }
}
fn open(dir: &Path, password: &str) -> Result<Connection> {
    let h = fs::read(dir.join("key")).map_err(io)?;
    if h.len() != HEADER || &h[..8] != MAGIC || !dir.join("ledger.db").is_file() {
        return Err(INVALID.into());
    }
    let key = unseal(&h, password)?;
    let db = connect(&dir.join("ledger.db"), &key)?;
    version(&db)?;
    Ok(db)
}
fn version(db: &Connection) -> Result<i32> {
    let v = db
        .query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))
        .map_err(invalid)?;
    if !(1..=CURRENT_SCHEMA_VERSION).contains(&v) {
        return Err("Versão do banco incompatível.".into());
    }
    Ok(v)
}
fn migrate(db: &Connection) -> Result<()> {
    if version(db)? < 3 {
        let integrity: String = db
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(invalid)?;
        if integrity != "ok" {
            return Err(INVALID.into());
        }
        read_snapshot(db)?;
        db.execute_batch(include_str!("../migrations/003_ai.sql"))
            .map_err(io)?;
    }
    if version(db)? < 4 {
        let integrity: String = db
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(invalid)?;
        if integrity != "ok" {
            return Err(INVALID.into());
        }
        read_snapshot(db)?;
        db.execute_batch(include_str!("../migrations/004_open_finance.sql"))
            .map_err(io)?;
    }
    if version(db)? < 5 {
        let integrity: String = db
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(invalid)?;
        if integrity != "ok" {
            return Err(INVALID.into());
        }
        read_snapshot(db)?;
        db.execute_batch(include_str!("../migrations/005_device_sync.sql"))
            .map_err(io)?;
    }
    if version(db)? < 6 {
        // Fundação do livro-razão (Fase 0): tabelas criadas vazias, sem
        // backfill — o documento continua fonte de verdade até a Fase 8.
        // Mesmo critério das etapas anteriores: integridade e snapshot
        // válidos antes de aplicar; em `unlock`/`restore` a cópia só é
        // ativada após migrar e reler o snapshot.
        let integrity: String = db
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(invalid)?;
        if integrity != "ok" {
            return Err(INVALID.into());
        }
        read_snapshot(db)?;
        db.execute_batch(include_str!("../migrations/006_ledger.sql"))
            .map_err(io)?;
    }
    if version(db)? < 7 {
        // Fase 6A: uso/custo da IA (`ai_usage`) e fundação dos relatórios
        // proativos (`ai_reports`). Mesmo critério das etapas anteriores:
        // integridade e snapshot válidos antes de aplicar; em
        // `unlock`/`restore` a cópia só é ativada após migrar e reler.
        let integrity: String = db
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(invalid)?;
        if integrity != "ok" {
            return Err(INVALID.into());
        }
        read_snapshot(db)?;
        db.execute_batch(include_str!("../migrations/007_ai_advanced.sql"))
            .map_err(io)?;
    }
    if version(db)? < 8 {
        // Fase 8A: auditoria detalhada (`008_audit.sql` estende `audit`
        // preservando os registros antigos). Mesmo critério das etapas
        // anteriores: integridade e snapshot válidos antes de aplicar; em
        // `unlock`/`restore` a cópia só é ativada após migrar e reler.
        let integrity: String = db
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(invalid)?;
        if integrity != "ok" {
            return Err(INVALID.into());
        }
        read_snapshot(db)?;
        db.execute_batch(include_str!("../migrations/008_audit.sql"))
            .map_err(io)?;
    }
    // Fase 8A (backfill do livro-razão): ao chegar ao esquema 8, o livro é
    // populado a partir do documento na primeira abertura/migração e
    // verificado antes de a cópia ser ativada. Cofres já no esquema 8 com
    // o livro consistente não são tocados; inconsistentes são reconstruídos
    // sem alterar o documento financeiro.
    if version(db)? == CURRENT_SCHEMA_VERSION {
        let document = read(db)?;
        crate::ledger::ensure(db, &document)?;
    }
    Ok(())
}
fn read(db: &Connection) -> Result<Value> {
    let doc: String = db
        .query_row("SELECT document FROM household WHERE id=1", [], |r| {
            r.get(0)
        })
        .map_err(invalid)?;
    serde_json::from_str(&doc).map_err(invalid)
}
fn read_snapshot(db: &Connection) -> Result<Value> {
    domain::execute(&mut read(db)?, json!({"type":"snapshot"}))
}

#[cfg(test)]
impl Vault {
    /// Apoio de testes de módulos irmãos (integridade/lixeira): substitui o
    /// documento diretamente e reconstrói o livro, sem passar pelo domínio.
    pub(crate) fn test_replace_document(&mut self, document: &Value) -> Result<()> {
        let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
        db.execute(
            "UPDATE household SET document=? WHERE id=1",
            [document.to_string()],
        )
        .map_err(io)?;
        crate::ledger::rebuild(db, document)
    }
    /// Substitui o documento sem reconstruir o livro (para testes de
    /// integridade com referências quebradas que o próprio livro recusaria).
    pub(crate) fn test_replace_document_raw(&mut self, document: &Value) -> Result<()> {
        let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
        db.execute(
            "UPDATE household SET document=? WHERE id=1",
            [document.to_string()],
        )
        .map_err(io)?;
        Ok(())
    }
    pub(crate) fn test_integrity_check(&self, day: &str) -> Result<Value> {
        let db = self.db.as_ref().ok_or("Espaço bloqueado.")?;
        let document = read(db)?;
        let today = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
            .map_err(|_| "Data inválida".to_string())?;
        crate::integrity::check(db, &document, today)
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::params;
    use super::*;
    #[test]
    fn migrates_and_restores_v1_without_changing_data() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        let password = "senha longa 123";
        v.create("Família", password).unwrap();
        // Documento do primeiro esquema, sem coleções ou campos da v2.
        let legacy = json!({
            "name":"Família","members":[{"id":"m","name":"Ana"}],
            "accounts":[{"id":"a","name":"Conta","initialBalance":12345,"memberId":"m"},{"id":"card","initialBalance":0,"type":"credit"}],
            "cards":[{"id":"cc","accountId":"card","closingDay":15,"dueDay":25}],
            "goals":[{"id":"goal","target":12000,"current":1000,"accountId":"a"}],
            "investments":[{"id":"fund","accountId":"a","amount":5500}],
            "investmentValuations":[{"id":"v1","investmentId":"fund","date":"2023-01-01","amount":4000},{"id":"v2","investmentId":"fund","date":"2023-02-01","amount":5000},{"id":"v3","investmentId":"fund","date":"2023-03-01","amount":5500}],
            "importBatches":[{"id":"batch","accountId":"a","count":1}],
            "transactions":[{"id":"t1","date":"2023-01-02","accountId":"a","kind":"income","amount":2000,"importBatchId":"batch"},
              {"id":"t2","date":"2023-02-01","accountId":"a","kind":"investment_contribution","investmentId":"fund","amount":1000},
              {"id":"t3","date":"2023-02-02","accountId":"card","kind":"expense","amount":300,"cardId":"cc"}]
        });
        let db = v.db.as_ref().unwrap();
        db.execute(
            "UPDATE household SET document=? WHERE id=1",
            [legacy.to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO audit(operation,collection,record) VALUES('put','investments','fund')",
            [],
        )
        .unwrap();
        let verify = |snapshot: Value| {
            assert_eq!(snapshot["summary"]["netWorth"], 18545);
            assert_eq!(snapshot["monthlyHistory"][0]["netWorth"], 18345);
            assert_eq!(snapshot["monthlyHistory"][1]["netWorth"], 18045);
            assert_eq!(snapshot["monthlyHistory"][2]["netWorth"], 18545);
            assert_eq!(snapshot["invoices"][0]["remaining"], 300);
            assert_eq!(snapshot["goalProgress"]["goal"]["remaining"], 11000);
            assert_eq!(
                snapshot["investmentValuations"],
                legacy["investmentValuations"]
            );
            assert!(snapshot["portfolio"]["performance"]["twr"].is_null());
        };
        // Volta ao esquema 1: sem tabelas de sincronização, do livro-razão
        // nem a coluna `user_id` (o cofre foi criado já na versão corrente).
        v.db.as_ref()
            .unwrap()
            .execute_batch(
                "DROP TABLE IF EXISTS postings; DROP TABLE IF EXISTS journal_entries; \
                 DROP TABLE IF EXISTS device_sync_runs; \
                 DROP TABLE IF EXISTS device_sync_settings; \
                 DROP INDEX IF EXISTS ai_conversations_user; \
                 DROP TABLE ai_conversations; \
                 CREATE TABLE ai_conversations(\
                   id TEXT PRIMARY KEY, title TEXT NOT NULL,\
                   created_at TEXT NOT NULL, updated_at TEXT NOT NULL\
                 ); DROP INDEX IF EXISTS audit_created; DROP INDEX IF EXISTS audit_user_created; DROP INDEX IF EXISTS audit_entity; DROP INDEX IF EXISTS audit_operation_created; ALTER TABLE audit DROP COLUMN user_id; ALTER TABLE audit DROP COLUMN entity_id; ALTER TABLE audit DROP COLUMN before_json; ALTER TABLE audit DROP COLUMN after_json; ALTER TABLE audit DROP COLUMN created_at; PRAGMA user_version=1;",
            )
            .unwrap();
        let original = v.dir().unwrap();
        let backup = tmp.path().join("old.backup");
        v.backup(&backup).unwrap();
        v.lock();
        assert!(v.unlock("errada").is_err());
        assert_eq!(v.dir().unwrap(), original);
        verify(v.unlock(password).unwrap());
        assert_eq!(read(v.db.as_ref().unwrap()).unwrap(), legacy);
        assert_eq!(
            v.db.as_ref()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM audit WHERE record='fund'", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap(),
            1
        );
        assert_ne!(v.dir().unwrap(), original);
        assert_eq!(version(v.db.as_ref().unwrap()).unwrap(), 8);
        v.lock();
        v.unlock(password).unwrap();
        v.restore(&backup, password).unwrap();
        verify(v.unlock(password).unwrap());
        assert_eq!(read(v.db.as_ref().unwrap()).unwrap(), legacy);
        assert_eq!(
            v.db.as_ref()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM audit WHERE record='fund'", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap(),
            1
        );
        assert_eq!(version(v.db.as_ref().unwrap()).unwrap(), 8);
        v.db.as_ref()
            .unwrap()
            .execute_batch("PRAGMA user_version=99")
            .unwrap();
        v.lock();
        assert!(v.unlock(password).is_err());
    }
    #[test]
    fn migrates_v2_to_current_on_unlock_and_keeps_document() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        let password = "senha longa 123";
        v.create("Família", password).unwrap();
        let original = read(v.db.as_ref().unwrap()).unwrap();
        {
            let db = v.db.as_ref().unwrap();
            db.execute_batch(
                "DROP TABLE IF EXISTS postings; DROP TABLE IF EXISTS journal_entries; DROP TABLE ai_tool_runs; DROP TABLE ai_messages; DROP TABLE ai_conversations; DROP TABLE ai_settings; DROP INDEX IF EXISTS audit_created; DROP INDEX IF EXISTS audit_user_created; DROP INDEX IF EXISTS audit_entity; DROP INDEX IF EXISTS audit_operation_created; ALTER TABLE audit DROP COLUMN user_id; ALTER TABLE audit DROP COLUMN entity_id; ALTER TABLE audit DROP COLUMN before_json; ALTER TABLE audit DROP COLUMN after_json; ALTER TABLE audit DROP COLUMN created_at; PRAGMA user_version=2;",
            )
            .unwrap();
        }
        let before = v.dir().unwrap();
        v.lock();
        let snapshot = v.unlock(password).unwrap();
        assert_eq!(snapshot["summary"]["netWorth"], 0);
        assert_ne!(v.dir().unwrap(), before);
        let db = v.db.as_ref().unwrap();
        assert_eq!(version(db).unwrap(), 8);
        let count: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name LIKE 'ai_%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        // settings/conversations/messages/tool_runs + usage/reports (esquema 7).
        assert_eq!(count, 6);
        assert_eq!(read(db).unwrap(), original);
    }
    #[test]
    fn migrates_v3_to_current_on_unlock_and_keeps_document() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        let password = "senha longa 123";
        v.create("Família", password).unwrap();
        let original = read(v.db.as_ref().unwrap()).unwrap();
        {
            let db = v.db.as_ref().unwrap();
            db.execute_batch(
                "DROP TABLE IF EXISTS postings; DROP TABLE IF EXISTS journal_entries; \
                 DROP TABLE open_finance_reviews; DROP TABLE open_finance_sync_runs; \
                 DROP TABLE open_finance_sync_policies; DROP TABLE open_finance_external_bills; \
                 DROP TABLE open_finance_external_transactions; DROP TABLE open_finance_links; \
                 DROP TABLE open_finance_consents; DROP TABLE open_finance_connections; \
                 DROP TABLE open_finance_settings; \
                 DROP TABLE device_sync_runs; DROP TABLE device_sync_settings; \
                 DROP INDEX ai_conversations_user; DROP TABLE ai_conversations; \
                 CREATE TABLE ai_conversations(\
                   id TEXT PRIMARY KEY, title TEXT NOT NULL,\
                   created_at TEXT NOT NULL, updated_at TEXT NOT NULL\
                 ); DROP INDEX IF EXISTS audit_created; DROP INDEX IF EXISTS audit_user_created; DROP INDEX IF EXISTS audit_entity; DROP INDEX IF EXISTS audit_operation_created; ALTER TABLE audit DROP COLUMN user_id; ALTER TABLE audit DROP COLUMN entity_id; ALTER TABLE audit DROP COLUMN before_json; ALTER TABLE audit DROP COLUMN after_json; ALTER TABLE audit DROP COLUMN created_at; PRAGMA user_version=3;",
            )
            .unwrap();
        }
        let before = v.dir().unwrap();
        v.lock();
        v.unlock(password).unwrap();
        assert_ne!(v.dir().unwrap(), before);
        let db = v.db.as_ref().unwrap();
        assert_eq!(version(db).unwrap(), 8);
        let count: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name LIKE 'open_finance_%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 9);
        assert_eq!(read(db).unwrap(), original);
        // Backup de um banco já no esquema corrente restaura sem migração.
        let backup = tmp.path().join("current.backup");
        v.backup(&backup).unwrap();
        v.lock();
        v.restore(&backup, password).unwrap();
        v.unlock(password).unwrap();
        assert_eq!(version(v.db.as_ref().unwrap()).unwrap(), 8);
        assert_eq!(read(v.db.as_ref().unwrap()).unwrap(), original);
    }
    #[test]
    fn fresh_create_is_version_8_with_ledger_audit_and_ai_tables() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        v.create("Família", "senha longa 123").unwrap();
        let db = v.db.as_ref().unwrap();
        assert_eq!(version(db).unwrap(), 8);
        for table in [
            "open_finance_settings",
            "open_finance_connections",
            "open_finance_consents",
            "open_finance_links",
            "open_finance_external_transactions",
            "open_finance_external_bills",
            "open_finance_sync_policies",
            "open_finance_sync_runs",
            "open_finance_reviews",
        ] {
            let count: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?",
                    [table],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(count, 1, "{table}");
        }
        for table in ["device_sync_settings", "device_sync_runs"] {
            let count: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?",
                    [table],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(count, 1, "{table}");
        }
        let column: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('ai_conversations') WHERE name='user_id'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(column, 1);
        // Livro-razão (Fase 0/8A): tabelas existem, vazias num cofre novo sem
        // contas/lançamentos, com índices e colunas centrais; o documento
        // continua fonte dos saldos e o livro nasce verificado.
        for table in ["journal_entries", "postings"] {
            let count: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?",
                    [table],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(count, 1, "{table}");
            let rows: i64 = db
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
                .unwrap();
            assert_eq!(rows, 0, "{table}");
        }
        for (table, column) in [
            ("journal_entries", "origin_collection"),
            ("journal_entries", "origin_id"),
            ("journal_entries", "currency"),
            ("journal_entries", "entry_date"),
            ("postings", "journal_entry_id"),
            ("postings", "account_id"),
            ("postings", "counterpart_account_id"),
            ("postings", "amount_cents"),
            ("postings", "currency"),
        ] {
            let found: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info(?) WHERE name=?",
                    params![table, column],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(found, 1, "{table}.{column}");
        }
        for index in ["journal_entries_origin", "postings_entry", "postings_account"] {
            let found: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name=?",
                    [index],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(found, 1, "{index}");
        }
        // Fase 6A: ai_usage/ai_reports nascem vazias com as colunas do contrato.
        for table in ["ai_usage", "ai_reports"] {
            let rows: i64 = db
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
                .unwrap();
            assert_eq!(rows, 0, "{table}");
        }
        for (table, column) in [
            ("ai_usage", "month"),
            ("ai_usage", "cost_usd_micros"),
            ("ai_usage", "activity"),
            ("ai_usage", "conversation_id"),
            ("ai_usage", "user_id"),
            ("ai_reports", "evidence_json"),
            ("ai_reports", "read_at"),
            ("ai_reports", "period"),
        ] {
            let found: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info(?) WHERE name=?",
                    params![table, column],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(found, 1, "{table}.{column}");
        }
        // Fase 8A: auditoria estendida nasce com as colunas novas e índices.
        for column in ["user_id", "entity_id", "before_json", "after_json", "created_at"] {
            let found: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('audit') WHERE name=?",
                    [column],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(found, 1, "audit.{column}");
        }
        for index in ["audit_created", "audit_user_created", "audit_entity"] {
            let found: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name=?",
                    [index],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(found, 1, "{index}");
        }
    }
    #[test]
    fn migrates_v4_to_current_on_unlock_and_keeps_document() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        let password = "senha longa 123";
        v.create("Família", password).unwrap();
        let original = read(v.db.as_ref().unwrap()).unwrap();
        {
            // Volta ao esquema 4: sem tabelas de sincronização/livro-razão
            // e sem a coluna `user_id` em `ai_conversations`.
            let db = v.db.as_ref().unwrap();
            db.execute_batch(
                "DROP TABLE IF EXISTS postings; DROP TABLE IF EXISTS journal_entries; \
                 DROP TABLE device_sync_runs; DROP TABLE device_sync_settings; \
                 DROP INDEX ai_conversations_user; DROP TABLE ai_conversations; \
                 CREATE TABLE ai_conversations(\
                   id TEXT PRIMARY KEY, title TEXT NOT NULL,\
                   created_at TEXT NOT NULL, updated_at TEXT NOT NULL\
                 ); DROP INDEX IF EXISTS audit_created; DROP INDEX IF EXISTS audit_user_created; DROP INDEX IF EXISTS audit_entity; DROP INDEX IF EXISTS audit_operation_created; ALTER TABLE audit DROP COLUMN user_id; ALTER TABLE audit DROP COLUMN entity_id; ALTER TABLE audit DROP COLUMN before_json; ALTER TABLE audit DROP COLUMN after_json; ALTER TABLE audit DROP COLUMN created_at; PRAGMA user_version=4;",
            )
            .unwrap();
        }
        // Um backup feito ainda na versão 4 também deve migrar no restore.
        let backup_v4 = tmp.path().join("v4.backup");
        v.backup(&backup_v4).unwrap();
        let before = v.dir().unwrap();
        v.lock();
        v.unlock(password).unwrap();
        assert_ne!(v.dir().unwrap(), before);
        let db = v.db.as_ref().unwrap();
        assert_eq!(version(db).unwrap(), 8);
        for table in ["device_sync_settings", "device_sync_runs"] {
            let count: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?",
                    [table],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(count, 1, "{table}");
        }
        let column: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('ai_conversations') WHERE name='user_id'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(column, 1);
        assert_eq!(read(db).unwrap(), original);
        v.lock();
        v.restore(&backup_v4, password).unwrap();
        v.unlock(password).unwrap();
        assert_eq!(version(v.db.as_ref().unwrap()).unwrap(), 8);
        assert_eq!(read(v.db.as_ref().unwrap()).unwrap(), original);
    }
    #[test]
    fn migrates_v5_to_v6_with_synthetic_fixture_and_preserves_cents_totals() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        let password = "senha longa 123";
        v.create("Família", password).unwrap();
        let fixture: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/familia-ficticia.json"))
                .unwrap();
        v.db.as_ref()
            .unwrap()
            .execute(
                "UPDATE household SET document=? WHERE id=1",
                [fixture.to_string()],
            )
            .unwrap();
        let check_totals = |snapshot: &Value| {
            assert_eq!(snapshot["summary"]["netWorth"], 20_765_000);
            assert_eq!(snapshot["summary"]["cash"], 565_000);
            assert_eq!(snapshot["summary"]["investments"], 200_000);
            assert_eq!(snapshot["summary"]["income"], 550_000);
            assert_eq!(snapshot["summary"]["expense"], 135_000);
            assert_eq!(snapshot["summary"]["balances"]["conta-principal-ficticia"], 230_000);
            assert_eq!(snapshot["summary"]["balances"]["conta-bruno-ficticia"], 350_000);
            assert_eq!(snapshot["summary"]["balances"]["conta-cartao-ficticio"], -15_000);
            assert_eq!(snapshot["invoices"][0]["remaining"], 15_000);
            assert_eq!(
                snapshot["goalContributionSummary"]["goal-reserva-ficticia"]["total"],
                30_000
            );
        };
        check_totals(&read_snapshot(v.db.as_ref().unwrap()).unwrap());
        // Volta ao esquema 5: sem as tabelas do livro-razão.
        v.db.as_ref().unwrap().execute_batch(
            "DROP TABLE IF EXISTS postings; DROP TABLE IF EXISTS journal_entries; DROP INDEX IF EXISTS audit_created; DROP INDEX IF EXISTS audit_user_created; DROP INDEX IF EXISTS audit_entity; DROP INDEX IF EXISTS audit_operation_created; ALTER TABLE audit DROP COLUMN user_id; ALTER TABLE audit DROP COLUMN entity_id; ALTER TABLE audit DROP COLUMN before_json; ALTER TABLE audit DROP COLUMN after_json; ALTER TABLE audit DROP COLUMN created_at; PRAGMA user_version=5;",
        ).unwrap();
        assert_eq!(version(v.db.as_ref().unwrap()).unwrap(), 5);
        let backup_v5 = tmp.path().join("v5-fixture.backup");
        v.backup(&backup_v5).unwrap();
        let before = v.dir().unwrap();
        v.lock();
        assert!(v.unlock("errada").is_err());
        assert_eq!(v.dir().unwrap(), before);
        let snapshot = v.unlock(password).unwrap();
        assert_ne!(v.dir().unwrap(), before);
        let db = v.db.as_ref().unwrap();
        assert_eq!(version(db).unwrap(), 8);
        assert_eq!(read(db).unwrap(), fixture);
        check_totals(&snapshot);
        check_totals(&read_snapshot(db).unwrap());
        // Fase 8A: o livro-razão é populado (backfill) a partir do documento
        // na migração e confere em centavos com os saldos do documento.
        for table in ["journal_entries", "postings"] {
            let rows: i64 = db
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
                .unwrap();
            assert!(rows > 0, "{table} deve ser populado pelo backfill");
        }
        crate::ledger::verify(db, &fixture).unwrap();
        let ledger_sums = crate::ledger::status(db, &fixture).unwrap();
        assert_eq!(ledger_sums["ok"], true, "{ledger_sums}");
        // Backup da v5 restaurado migra até a v8 sem alterar documento/totais.
        v.lock();
        v.restore(&backup_v5, password).unwrap();
        let snapshot = v.unlock(password).unwrap();
        assert_eq!(version(v.db.as_ref().unwrap()).unwrap(), 8);
        assert_eq!(read(v.db.as_ref().unwrap()).unwrap(), fixture);
        check_totals(&snapshot);
    }
    #[test]
    fn migrates_v5_060_synthetic_to_v8_preserves_document_totals_ledger_audit_and_backup() {
        // Fase 9 (QA/homologação): cofre **0.6.0 (esquema 5)** sintético,
        // com dados fictícios da fixture `familia-ficticia.json` reduzida às
        // coleções/campos que existiam na 0.6.0, migrando pela cadeia real
        // de `migrate` (5→6→7→8) até o esquema final, com documento e
        // totais em centavos preservados, livro/auditoria coerentes e
        // restauração do backup 0.6.0 até o estado final.
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        let password = "senha longa 123";
        v.create("Família", password).unwrap();
        let mut legacy: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/familia-ficticia.json"))
                .unwrap();
        // Reduz ao documento da 0.6.0: sem as coleções das Fases 1–8.
        let obj = legacy.as_object_mut().unwrap();
        for gone in [
            "diagnosisSettings",
            "merchants",
            "tags",
            "indexSeries",
            "fundCompositions",
            "employmentProfiles",
            "scenarios",
            "successionPlans",
            "educationPlans",
            "alerts",
        ] {
            obj.remove(gone);
        }
        for member in obj["members"].as_array_mut().unwrap() {
            let member = member.as_object_mut().unwrap();
            for gone in ["relationship", "birthDate", "isDependent", "guardianIds"] {
                member.remove(gone);
            }
        }
        v.db.as_ref()
            .unwrap()
            .execute(
                "UPDATE household SET document=? WHERE id=1",
                [legacy.to_string()],
            )
            .unwrap();
        let check_totals = |snapshot: &Value| {
            assert_eq!(snapshot["summary"]["netWorth"], 20_765_000);
            assert_eq!(snapshot["summary"]["cash"], 565_000);
            assert_eq!(snapshot["summary"]["investments"], 200_000);
            assert_eq!(snapshot["summary"]["income"], 550_000);
            assert_eq!(snapshot["summary"]["expense"], 135_000);
            assert_eq!(snapshot["summary"]["balances"]["conta-principal-ficticia"], 230_000);
            assert_eq!(snapshot["summary"]["balances"]["conta-bruno-ficticia"], 350_000);
            assert_eq!(snapshot["summary"]["balances"]["conta-cartao-ficticio"], -15_000);
            assert_eq!(snapshot["invoices"][0]["remaining"], 15_000);
            assert_eq!(
                snapshot["goalContributionSummary"]["goal-reserva-ficticia"]["total"],
                30_000
            );
        };
        check_totals(&read_snapshot(v.db.as_ref().unwrap()).unwrap());
        // Volta ao esquema 5 exato da 0.6.0: sem livro (6), sem
        // `ai_usage`/`ai_reports` (7) e sem as colunas novas de `audit` (8).
        v.db.as_ref().unwrap().execute_batch(
            "DROP TABLE IF EXISTS postings; DROP TABLE IF EXISTS journal_entries; \
             DROP TABLE IF EXISTS ai_usage; DROP TABLE IF EXISTS ai_reports; \
             DROP INDEX IF EXISTS audit_created; DROP INDEX IF EXISTS audit_user_created; \
             DROP INDEX IF EXISTS audit_entity; DROP INDEX IF EXISTS audit_operation_created; \
             ALTER TABLE audit DROP COLUMN user_id; ALTER TABLE audit DROP COLUMN entity_id; \
             ALTER TABLE audit DROP COLUMN before_json; ALTER TABLE audit DROP COLUMN after_json; \
             ALTER TABLE audit DROP COLUMN created_at; PRAGMA user_version=5;",
        ).unwrap();
        assert_eq!(version(v.db.as_ref().unwrap()).unwrap(), 5);
        // Auditoria legada no formato antigo (time/record), para conferir
        // preservação e preenchimento na migração 7→8 da cadeia.
        v.db.as_ref()
            .unwrap()
            .execute(
                "INSERT INTO audit(operation, collection, record) VALUES('put','accounts','conta-principal-ficticia')",
                [],
            )
            .unwrap();
        let check_legacy_audit = |db: &Connection| {
            let (operation, entity_id, user_id, created_at): (String, Option<String>, String, Option<String>) = db
                .query_row(
                    "SELECT operation, entity_id, user_id, created_at FROM audit \
                     WHERE operation='put' AND collection='accounts' AND record='conta-principal-ficticia'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .unwrap();
            assert_eq!(operation, "put");
            assert_eq!(entity_id.as_deref(), Some("conta-principal-ficticia"));
            assert_eq!(user_id, "");
            assert!(created_at.is_some_and(|value| !value.is_empty()));
        };
        let check_ledger = |db: &Connection| {
            crate::ledger::verify(db, &legacy).unwrap();
            let status = crate::ledger::status(db, &legacy).unwrap();
            assert_eq!(status["ok"], true, "{status}");
            assert_eq!(status["orphans"], 0);
            assert!(status["entries"].as_i64().unwrap() > 0);
            let entries: i64 = db
                .query_row("SELECT COUNT(*) FROM journal_entries", [], |r| r.get(0))
                .unwrap();
            let postings: i64 = db
                .query_row("SELECT COUNT(*) FROM postings", [], |r| r.get(0))
                .unwrap();
            assert!(entries > 0 && postings > 0);
            let unbalanced: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM (SELECT journal_entry_id FROM postings \
                     GROUP BY journal_entry_id HAVING SUM(amount_cents) <> 0)",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(unbalanced, 0);
        };
        // Este é o "backup 0.6.0": feito ainda no esquema 5.
        let backup_060 = tmp.path().join("v5-060-fixture.backup");
        v.backup(&backup_060).unwrap();
        let before = v.dir().unwrap();
        v.lock();
        assert!(v.unlock("errada").is_err());
        assert_eq!(v.dir().unwrap(), before);
        let snapshot = v.unlock(password).unwrap();
        assert_ne!(v.dir().unwrap(), before);
        let db = v.db.as_ref().unwrap();
        assert_eq!(version(db).unwrap(), 8);
        assert_eq!(read(db).unwrap(), legacy);
        check_totals(&snapshot);
        check_totals(&read_snapshot(db).unwrap());
        check_ledger(db);
        check_legacy_audit(db);
        for table in ["ai_usage", "ai_reports"] {
            let rows: i64 = db
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
                .unwrap();
            assert_eq!(rows, 0, "{table} deve nascer vazia na cadeia 5->7");
        }
        // Restauração do backup 0.6.0 (esquema 5) até o estado final (8),
        // com documento, totais, livro e auditoria legada preservados.
        v.lock();
        v.restore(&backup_060, password).unwrap();
        let snapshot = v.unlock(password).unwrap();
        let db = v.db.as_ref().unwrap();
        assert_eq!(version(db).unwrap(), 8);
        assert_eq!(read(db).unwrap(), legacy);
        check_totals(&snapshot);
        check_ledger(db);
        check_legacy_audit(db);
    }
    #[test]
    fn migrates_v6_to_v7_with_synthetic_fixture_and_preserves_cents_totals() {
        // Fase 6A: cofre sintético na v6 (fixture fictícia) abre na v7 com o
        // mesmo documento e os mesmos totais em centavos; o backup da v6
        // restaurado também migra para a v7 sem alterar nada.
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        let password = "senha longa 123";
        v.create("Família", password).unwrap();
        let fixture: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/familia-ficticia.json"))
                .unwrap();
        v.db.as_ref()
            .unwrap()
            .execute(
                "UPDATE household SET document=? WHERE id=1",
                [fixture.to_string()],
            )
            .unwrap();
        let check_totals = |snapshot: &Value| {
            assert_eq!(snapshot["summary"]["netWorth"], 20_765_000);
            assert_eq!(snapshot["summary"]["cash"], 565_000);
            assert_eq!(snapshot["summary"]["investments"], 200_000);
            assert_eq!(snapshot["summary"]["income"], 550_000);
            assert_eq!(snapshot["summary"]["expense"], 135_000);
            assert_eq!(snapshot["summary"]["balances"]["conta-principal-ficticia"], 230_000);
            assert_eq!(snapshot["summary"]["balances"]["conta-bruno-ficticia"], 350_000);
            assert_eq!(
                snapshot["goalContributionSummary"]["goal-reserva-ficticia"]["total"],
                30_000
            );
        };
        // Volta ao esquema 6: sem ai_usage/ai_reports.
        v.db.as_ref().unwrap().execute_batch(
            "DROP TABLE IF EXISTS ai_usage; DROP TABLE IF EXISTS ai_reports; DROP INDEX IF EXISTS audit_created; DROP INDEX IF EXISTS audit_user_created; DROP INDEX IF EXISTS audit_entity; DROP INDEX IF EXISTS audit_operation_created; ALTER TABLE audit DROP COLUMN user_id; ALTER TABLE audit DROP COLUMN entity_id; ALTER TABLE audit DROP COLUMN before_json; ALTER TABLE audit DROP COLUMN after_json; ALTER TABLE audit DROP COLUMN created_at; PRAGMA user_version=6;",
        ).unwrap();
        assert_eq!(version(v.db.as_ref().unwrap()).unwrap(), 6);
        let backup_v6 = tmp.path().join("v6-fixture.backup");
        v.backup(&backup_v6).unwrap();
        let before = v.dir().unwrap();
        v.lock();
        // Senha errada não ativa a cópia migrada: a pasta anterior fica intacta.
        assert!(v.unlock("errada").is_err());
        assert_eq!(v.dir().unwrap(), before);
        let snapshot = v.unlock(password).unwrap();
        assert_ne!(v.dir().unwrap(), before);
        let db = v.db.as_ref().unwrap();
        assert_eq!(version(db).unwrap(), 8);
        assert_eq!(read(db).unwrap(), fixture);
        check_totals(&snapshot);
        check_totals(&read_snapshot(db).unwrap());
        for table in ["ai_usage", "ai_reports"] {
            let rows: i64 = db
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
                .unwrap();
            assert_eq!(rows, 0, "{table} deve nascer vazia na migração 6->7");
        }
        // Backup da v6 restaurado migra para a v7 sem alterar documento/totais.
        v.lock();
        v.restore(&backup_v6, password).unwrap();
        let snapshot = v.unlock(password).unwrap();
        assert_eq!(version(v.db.as_ref().unwrap()).unwrap(), 8);
        assert_eq!(read(v.db.as_ref().unwrap()).unwrap(), fixture);
        check_totals(&snapshot);
        // user_version futuro continua recusado sem ativar cópia.
        v.db.as_ref()
            .unwrap()
            .execute_batch("PRAGMA user_version=99")
            .unwrap();
        v.lock();
        assert!(v.unlock(password).is_err());
    }
    #[test]
    fn migrates_v7_to_v8_populates_ledger_preserves_audit_and_totals() {
        // Fase 8A: cofre sintético na v7 (fixture fictícia, livro vazio e
        // auditoria no formato antigo) abre na v8 com o mesmo documento e
        // os mesmos totais em centavos, o livro populado e conferente, os
        // registros antigos de auditoria preservados e o backup da v7
        // restaurado migrando do mesmo jeito.
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        let password = "senha longa 123";
        v.create("Família", password).unwrap();
        let fixture: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/familia-ficticia.json"))
                .unwrap();
        v.db.as_ref()
            .unwrap()
            .execute(
                "UPDATE household SET document=? WHERE id=1",
                [fixture.to_string()],
            )
            .unwrap();
        // Volta ao esquema 7: sem as colunas novas da auditoria e com o
        // livro-razão vazio (fundação da Fase 0, sem backfill).
        v.db.as_ref().unwrap().execute_batch(
            "DROP INDEX IF EXISTS audit_created; \
             DROP INDEX IF EXISTS audit_user_created; \
             DROP INDEX IF EXISTS audit_entity; \
             DROP INDEX IF EXISTS audit_operation_created; \
             ALTER TABLE audit DROP COLUMN user_id; \
             ALTER TABLE audit DROP COLUMN entity_id; \
             ALTER TABLE audit DROP COLUMN before_json; \
             ALTER TABLE audit DROP COLUMN after_json; \
             ALTER TABLE audit DROP COLUMN created_at; \
             DELETE FROM postings; DELETE FROM journal_entries; \
             PRAGMA user_version=7;",
        ).unwrap();
        assert_eq!(version(v.db.as_ref().unwrap()).unwrap(), 7);
        // Registro legado no formato antigo (time/record), para conferir a
        // preservação e o preenchimento de entity_id/created_at.
        v.db.as_ref()
            .unwrap()
            .execute(
                "INSERT INTO audit(operation, collection, record) VALUES('put','accounts','conta-principal-ficticia')",
                [],
            )
            .unwrap();
        let backup_v7 = tmp.path().join("v7-fixture.backup");
        v.backup(&backup_v7).unwrap();
        let before = v.dir().unwrap();
        v.lock();
        assert!(v.unlock("errada").is_err());
        assert_eq!(v.dir().unwrap(), before);
        let snapshot = v.unlock(password).unwrap();
        assert_ne!(v.dir().unwrap(), before);
        let db = v.db.as_ref().unwrap();
        assert_eq!(version(db).unwrap(), 8);
        assert_eq!(read(db).unwrap(), fixture);
        assert_eq!(snapshot["summary"]["netWorth"], 20_765_000);
        assert_eq!(
            snapshot["summary"]["balances"]["conta-principal-ficticia"],
            230_000
        );
        // Backfill: saldos do livro = documento em centavos, sem órfãs.
        crate::ledger::verify(db, &fixture).unwrap();
        let status = crate::ledger::status(db, &fixture).unwrap();
        assert_eq!(status["ok"], true, "{status}");
        assert!(status["entries"].as_i64().unwrap() > 0);
        assert_eq!(status["orphans"], 0);
        // Auditoria antiga preservada, com entity_id/created_at preenchidos.
        let (operation, entity_id, user_id, created_at): (String, Option<String>, String, Option<String>) = db
            .query_row(
                "SELECT operation, entity_id, user_id, created_at FROM audit \
                 WHERE operation='put' AND collection='accounts' AND record='conta-principal-ficticia'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(operation, "put");
        assert_eq!(entity_id.as_deref(), Some("conta-principal-ficticia"));
        assert_eq!(user_id, "");
        assert!(created_at.is_some_and(|value| !value.is_empty()));
        // Backup da v7 restaurado migra para a v8 do mesmo jeito.
        v.lock();
        v.restore(&backup_v7, password).unwrap();
        let snapshot = v.unlock(password).unwrap();
        assert_eq!(version(v.db.as_ref().unwrap()).unwrap(), 8);
        assert_eq!(read(v.db.as_ref().unwrap()).unwrap(), fixture);
        assert_eq!(snapshot["summary"]["netWorth"], 20_765_000);
        crate::ledger::verify(v.db.as_ref().unwrap(), &fixture).unwrap();
    }
    #[test]
    fn fictitious_fixtures_are_valid_snapshots_without_secrets() {
        let diagnostico_raw = include_str!("../../tests/fixtures/diagnostico-ficticio.json");
        let investimentos_raw = include_str!("../../tests/fixtures/investimentos-ficticio.json");
        let familia_raw = include_str!("../../tests/fixtures/familia-ficticia.json");
        for raw in [diagnostico_raw, investimentos_raw, familia_raw] {
            let lower = raw.to_lowercase();
            for segredo in ["pinhash", "password", "api_key", "apikey", "secret", "token"] {
                assert!(!lower.contains(segredo), "fixture com campo secreto: {segredo}");
            }
        }
        let snapshot_of = |raw: &str| {
            let mut document: Value = serde_json::from_str(raw).unwrap();
            domain::execute(&mut document, json!({"type": "snapshot"})).unwrap()
        };
        let familia = snapshot_of(familia_raw);
        assert_eq!(familia["summary"]["partial"], false);
        assert_eq!(familia["summary"]["netWorth"], 20_765_000);
        assert_eq!(familia["users"].as_array().unwrap().len(), 2);
        assert!(familia["users"]
            .as_array()
            .unwrap()
            .iter()
            .all(|u| u.get("pinHash").is_none()));
        let diagnostico_doc: Value = serde_json::from_str(diagnostico_raw).unwrap();
        let income_months: std::collections::BTreeSet<&str> = diagnostico_doc["transactions"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["kind"] == "income")
            .map(|t| &t["date"].as_str().unwrap()[..7])
            .collect();
        assert_eq!(income_months.len(), 3);
        let diagnostico = snapshot_of(diagnostico_raw);
        assert_eq!(diagnostico["summary"]["partial"], false);
        assert_eq!(diagnostico["summary"]["netWorth"], 542_000);
        assert_eq!(diagnostico["summary"]["cash"], 892_000);
        assert_eq!(diagnostico["summary"]["investments"], 150_000);
        let open_invoices: i64 = diagnostico["invoices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["remaining"].as_i64().unwrap())
            .sum();
        assert_eq!(open_invoices, 63_000);
        let investimentos = snapshot_of(investimentos_raw);
        assert_eq!(investimentos["summary"]["partial"], false);
        assert_eq!(investimentos["summary"]["investments"], 262_200);
        assert_eq!(investimentos["summary"]["netWorth"], 862_200);
        let currencies: std::collections::BTreeSet<&str> = investimentos["investments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["currency"].as_str().unwrap())
            .collect();
        assert_eq!(currencies, std::collections::BTreeSet::from(["BRL", "USD"]));
    }
    #[test]
    fn simulate_does_not_write_document_or_audit() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        let password = "senha longa 123";
        v.create("Família", password).unwrap();
        v.execute(
            json!({"type":"put","collection":"accounts","item":{"id":"a","initialBalance":10000}}),
        )
        .unwrap();
        let document_before = read(v.db.as_ref().unwrap()).unwrap();
        let audit_before: i64 =
            v.db.as_ref()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM audit", [], |r| r.get(0))
                .unwrap();
        let snap = v
            .execute(json!({"type":"simulate","parameters":{"initialAmount":100000,"monthlyContribution":10000,"months":12,"annualReturnBps":0,"annualInflationBps":0}}))
            .unwrap();
        assert_eq!(snap["simulation"]["finalBalance"], 220000);
        assert_eq!(read(v.db.as_ref().unwrap()).unwrap(), document_before);
        let audit_after: i64 =
            v.db.as_ref()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM audit", [], |r| r.get(0))
                .unwrap();
        assert_eq!(audit_after, audit_before);
    }
    #[test]
    fn simulator_actions_do_not_write_document_or_audit() {
        // Fases 5.1/7.4: as ações de simulação são somente leitura no cofre —
        // nem documento nem auditoria mudam ao executá-las.
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        v.create("Família", "senha longa 123").unwrap();
        v.execute(json!({"type":"put","collection":"members","item":{"id":"m1","name":"Ana"}}))
            .unwrap();
        v.execute(json!({"type":"put","collection":"accounts","item":{"id":"a","initialBalance":10000}}))
            .unwrap();
        let document_before = read(v.db.as_ref().unwrap()).unwrap();
        let audit_before: i64 = v
            .db
            .as_ref()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM audit", [], |r| r.get(0))
            .unwrap();
        let actions: Vec<(Value, &str)> = vec![
            (json!({"type":"simulate_debt","parameters":{"principal":1200000,"annualRateBps":1200,"months":12,"extraMonthly":10000}}), "debtSimulation"),
            (json!({"type":"simulate_cash_flow","parameters":{"months":12}}), "cashFlowScenario"),
            (json!({"type":"simulate_career","parameters":{"current":{"monthlySalary":800000,"weeklyHoursX10":400},"alternative":{"monthlySalary":900000,"weeklyHoursX10":400}}}), "careerComparison"),
            (json!({"type":"simulate_monte_carlo","parameters":{"simulations":100,"seed":5,"unemployment":{"probabilityBpsPerMonth":200,"maxDurationMonths":6,"replacementBps":0}}}), "monteCarloExtended"),
            (json!({"type":"simulate_retirement_mc","parameters":{"simulations":100,"seed":5}}), "retirementMonteCarlo"),
            (json!({"type":"simulate_income_loss","parameters":{"memberId":"m1","durationMonths":6}}), "incomeLossSimulation"),
        ];
        for (action, key) in &actions {
            let snap = v.execute(action.clone()).unwrap();
            assert!(snap[key].is_object(), "{key} ausente");
            assert_eq!(read(v.db.as_ref().unwrap()).unwrap(), document_before, "{key} gravou o documento");
            let audit_after: i64 = v
                .db
                .as_ref()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM audit", [], |r| r.get(0))
                .unwrap();
            assert_eq!(audit_after, audit_before, "{key} gerou auditoria");
        }
    }

    #[test]
    fn backup_restore_preserves_family_plans() {
        // Fase 7A: o backup copia o banco inteiro — planos sucessórios e
        // de educação voltam na restauração, sem migração SQL nova.
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("profile");
        let mut v = Vault::new(root.clone()).unwrap();
        v.create("Família", "senha longa 123").unwrap();
        v.execute(json!({"type":"put","collection":"members","item":{"id":"m1","name":"Ana"}})).unwrap();
        v.execute(json!({"type":"put","collection":"members","item":{"id":"m2","name":"Beto"}})).unwrap();
        v.execute(json!({"type":"put","collection":"accounts","item":{"id":"a","initialBalance":10000,"memberId":"m1"}})).unwrap();
        v.execute(json!({"type":"put","collection":"investments","item":{"id":"inv1","name":"Tesouro","amount":500000,"date":"2024-01-01","accountId":"a","memberId":"m1"}})).unwrap();
        v.execute(json!({"type":"put","collection":"goals","item":{"id":"g1","name":"Escola","target":1200000,"current":0,"memberId":"m1"}})).unwrap();
        v.execute(json!({"type":"put","collection":"successionPlans","item":{"id":"sp1","name":"Plano","memberId":"m1","distributions":[{"assetKind":"investment","assetId":"inv1","beneficiaryMemberId":"m2","percentBps":10000}],"insurances":[]}})).unwrap();
        v.execute(json!({"type":"put","collection":"educationPlans","item":{"id":"ed1","memberId":"m2","startDate":"2030-01-01","endDate":"2030-12-31","monthlyCostCents":100000,"goalId":"g1"}})).unwrap();
        let out = tmp.path().join("family.patrimonio");
        v.backup(&out).unwrap();
        v.execute(json!({"type":"delete","collection":"educationPlans","id":"ed1"})).unwrap();
        assert!(v.execute(json!({"type":"snapshot"})).unwrap()["educationPlans"].as_array().unwrap().is_empty());
        v.restore(&out, "senha longa 123").unwrap();
        drop(v);
        let mut reopened = Vault::new(root).unwrap();
        let snap = reopened.unlock("senha longa 123").unwrap();
        assert_eq!(snap["successionPlans"].as_array().unwrap().len(), 1);
        assert_eq!(snap["educationPlans"].as_array().unwrap().len(), 1);
        assert_eq!(snap["educationSummary"]["totals"]["totalTodayCents"], 1200000);
        assert!(snap["successionSummary"]["disclaimer"].as_str().unwrap().contains("não é orientação jurídica"));
    }

    #[test]
    fn saving_scenario_writes_document_and_audit_in_same_transaction() {
        // Fase 5.3: salvar cenário usa o fluxo normal de `put` — documento e
        // auditoria gravam juntos; simular continua sem gravar nada.
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        v.create("Família", "senha longa 123").unwrap();
        v.execute(json!({"type":"put","collection":"accounts","item":{"id":"a","initialBalance":10000}}))
            .unwrap();
        let audit_before: i64 = v
            .db
            .as_ref()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM audit", [], |r| r.get(0))
            .unwrap();
        let snap = v
            .execute(json!({"type":"put","collection":"scenarios","item":{"id":"sc1","name":"Dívida teste","type":"simulate_debt","parameters":{"principal":1200000,"annualRateBps":1200,"months":12,"extraMonthly":10000},"summary":{"totalInterest":50000}}}))
            .unwrap();
        assert_eq!(snap["scenarios"].as_array().unwrap().len(), 1);
        assert_eq!(snap["scenarios"][0]["type"], "debt");
        let audit_after: i64 = v
            .db
            .as_ref()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM audit WHERE operation='put' AND collection='scenarios' AND record='sc1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audit_after, 1);
        let document = read(v.db.as_ref().unwrap()).unwrap();
        assert_eq!(document["scenarios"].as_array().unwrap().len(), 1);

        // Simular de novo não altera documento nem auditoria (cenário salvo intacto).
        let audit_mid: i64 = v
            .db
            .as_ref()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM audit", [], |r| r.get(0))
            .unwrap();
        assert_eq!(audit_mid, audit_before + 1);
        v.execute(json!({"type":"simulate_debt","parameters":{"principal":1200000,"annualRateBps":1200,"months":12,"extraMonthly":10000}}))
            .unwrap();
        assert_eq!(read(v.db.as_ref().unwrap()).unwrap(), document);
        let audit_final: i64 = v
            .db
            .as_ref()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM audit", [], |r| r.get(0))
            .unwrap();
        assert_eq!(audit_final, audit_before + 1);
    }

    #[test]
    fn encrypted_round_trip_and_failed_restore_preserve_current_data() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("profile");
        let mut v = Vault::new(root.clone()).unwrap();
        assert!(Vault::new(root.clone()).is_err());
        let password = "Senha fictícia 123";
        let marker = "Nome confidencial 927132";
        v.create(marker, password).unwrap();
        v.execute(json!({"type":"put","collection":"accounts","item":{"id":"a","name":"Carteira","initialBalance":12345}})).unwrap();
        let recovery = v.credentials(password, None).unwrap();
        v.lock();
        v.unlock(&recovery).unwrap();
        v.credentials(&recovery, Some(password)).unwrap();
        let out = tmp.path().join("copy.patrimonio");
        v.backup(&out).unwrap();
        let mut bytes = fs::read(&out).unwrap();
        for secret in [password, marker, "SQLite format"] {
            assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()))
        }
        v.lock();
        assert!(v.execute(json!({"type":"snapshot"})).is_err());
        assert!(v.unlock("errada").is_err());
        assert_eq!(v.unlock(password).unwrap()["summary"]["netWorth"], 12345);
        v.execute(json!({"type":"delete","collection":"accounts","id":"a"}))
            .unwrap();
        let bad = tmp.path().join("bad.patrimonio");
        bytes[HEADER + 10] ^= 1;
        fs::write(&bad, bytes).unwrap();
        assert!(v.restore(&bad, password).is_err());
        assert!(v.restore(&out, "outra senha").is_err());
        assert_eq!(
            v.execute(json!({"type":"snapshot"})).unwrap()["summary"]["netWorth"],
            0
        );
        v.restore(&out, password).unwrap();
        assert!(v.locked());
        drop(v);
        let mut reopened = Vault::new(root).unwrap();
        assert_eq!(
            reopened.unlock(password).unwrap()["summary"]["netWorth"],
            12345
        );
    }

    #[test]
    fn snapshot_alerts_include_latest_sync_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        v.create("Família", "Senha fictícia 123").unwrap();
        v.with_sync_db(|db| {
            db.execute(
                "INSERT INTO device_sync_runs(id, started_at, finished_at, status, direction, peers, added, updated, deleted, conflicts, report, error_message) \
                 VALUES('run1','2026-01-01T10:00:00Z','2026-01-01T10:00:01Z','error','folder',0,0,0,0,0,'{}','arquivo corrompido')",
                [],
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
        let snap = v.execute(json!({"type":"snapshot"})).unwrap();
        let alerts = snap["dashboardAlerts"].as_array().unwrap();
        let sync = alerts.iter().find(|a| a["kind"] == "sync_failure").unwrap();
        assert_eq!(sync["severity"], "critical");
        assert_eq!(sync["message"], "arquivo corrompido");

        // Execução de sucesso mais recente remove o alerta.
        v.with_sync_db(|db| {
            db.execute(
                "INSERT INTO device_sync_runs(id, started_at, finished_at, status, direction, peers, added, updated, deleted, conflicts, report) \
                 VALUES('run2','2026-01-02T10:00:00Z','2026-01-02T10:00:01Z','success','folder',0,0,0,0,0,'{}')",
                [],
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
        let snap2 = v.execute(json!({"type":"snapshot"})).unwrap();
        assert!(!snap2["dashboardAlerts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["kind"] == "sync_failure"));
    }

    #[test]
    fn alert_status_is_audited_and_sync_failure_dismiss_persists() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        v.create("Família", "Senha fictícia 123").unwrap();
        v.with_sync_db(|db| {
            db.execute(
                "INSERT INTO device_sync_runs(id, started_at, finished_at, status, direction, peers, added, updated, deleted, conflicts, report, error_message) \
                 VALUES('run1','2026-01-01T10:00:00Z','2026-01-01T10:00:01Z','error','folder',0,0,0,0,0,'{}','arquivo corrompido')",
                [],
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
        let snap = v.execute(json!({"type":"snapshot"})).unwrap();
        let sync = snap["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["kind"] == "sync_failure")
            .cloned()
            .unwrap();
        assert_eq!(sync["status"], "unread");
        let snap = v
            .execute(json!({"type":"alert_dismiss", "alert": sync}))
            .unwrap();
        // Dispensado sai dos ativos, continua em alerts e não duplica.
        assert!(!snap["dashboardAlerts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["kind"] == "sync_failure"));
        let dismissed = snap["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["kind"] == "sync_failure")
            .unwrap();
        assert_eq!(dismissed["status"], "dismissed");
        assert!(dismissed["dismissedAt"].as_str().is_some());
        // Auditoria detalhada registrou a escrita de estado.
        let audit = v
            .audit_list_for(None, &json!({"operation": "alert_dismiss"}))
            .unwrap();
        assert_eq!(audit["total"].as_i64().unwrap_or(0) >= 1, true, "{audit}");
        // Nova execução celebrada remove a condição do snapshot.
        v.with_sync_db(|db| {
            db.execute(
                "INSERT INTO device_sync_runs(id, started_at, finished_at, status, direction, peers, added, updated, deleted, conflicts, report) \
                 VALUES('run2','2026-01-02T10:00:00Z','2026-01-02T10:00:01Z','partial','folder',0,0,0,0,0,'{}')",
                [],
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
        let snap2 = v.execute(json!({"type":"snapshot"})).unwrap();
        // Nova falha (outro instante) é um alerta novo, não dispensado.
        let again = snap2["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["kind"] == "sync_failure")
            .unwrap();
        assert_eq!(again["status"], "unread");
    }

    #[test]
    fn execute_for_enforces_active_profile_and_stamps_device() {
        let tmp = tempfile::tempdir().unwrap();
        let password = "Senha fictícia 123";
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        v.create("Família", password).unwrap();
        v.execute(json!({"type":"put","collection":"members","item":{"id":"m1","name":"Ana"}}))
            .unwrap();
        v.execute(json!({"type":"put","collection":"members","item":{"id":"m2","name":"Bruno"}}))
            .unwrap();
        // Modo legado (sem perfis): execute_for se comporta como execute.
        v.execute_for(json!({"type":"put","collection":"accounts","item":{"id":"acc","name":"Casa","initialBalance":1000}}), None)
            .unwrap();
        // Primeiro perfil (owner) e segundo (adulto) criados em modo legado.
        let snap = v
            .execute(json!({"type":"put","collection":"users","item":{"id":"u1","name":"Ana","role":"owner","memberId":"m1"}}))
            .unwrap();
        assert_eq!(snap["users"][0]["role"], "owner");
        v.execute(json!({"type":"put","collection":"users","item":{"id":"u2","name":"Bruno","role":"adult","memberId":"m2","pin":"4321"}}))
            .unwrap();

        // Sem perfil ativo, qualquer ação é recusada.
        let err = v
            .execute_for(json!({"type":"snapshot"}), None)
            .unwrap_err();
        assert!(err.contains("Selecione um perfil"));
        let err = v
            .execute_for(json!({"type":"put","collection":"categories","item":{"id":"c1","name":"Casa"}}), None)
            .unwrap_err();
        assert!(err.contains("Selecione um perfil"));

        // Configura a identidade do dispositivo para carimbar updatedBy/tombstones.
        let overview = crate::device_sync::configure(&v, "Notebook", "").unwrap();
        let device_id = overview["deviceId"].as_str().unwrap().to_owned();

        // Owner cria conta privada e conta conjunta; deviceId é injetado.
        v.execute_for(
            json!({"type":"put","collection":"accounts","item":{"id":"priv","name":"Privada","initialBalance":5000,"memberId":"m1","visibility":"private"}}),
            Some("u1"),
        )
        .unwrap();
        v.execute_for(
            json!({"type":"put","collection":"accounts","item":{"id":"joint","name":"Conjunta","initialBalance":3000,"memberId":"m1","visibility":"joint"}}),
            Some("u1"),
        )
        .unwrap();
        let document = v.ai_document().unwrap();
        let joint = document["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == "joint")
            .unwrap();
        assert_eq!(joint["updatedBy"], device_id);
        assert_eq!(joint["createdBy"], "u1");

        // Adulto não vê a conta privada, mas o snapshot via IA também é redigido.
        let adult = v.execute_for(json!({"type":"snapshot"}), Some("u2")).unwrap();
        let ids: Vec<&str> = adult["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|a| a["id"].as_str())
            .collect();
        assert!(ids.contains(&"joint"));
        assert!(!ids.contains(&"priv"));
        let ai_snap = v.ai_viewer_snapshot(Some("u2")).unwrap();
        assert_eq!(ai_snap["privacy"]["userId"], "u2");
        assert!(ai_snap["accounts"].as_array().unwrap().iter().all(|a| a["id"] != "priv"));
        let ai_doc = v.ai_viewer_document(Some("u2")).unwrap();
        assert!(ai_doc["accounts"].as_array().unwrap().iter().all(|a| a["id"] != "priv"));
        assert!(v.ai_viewer_snapshot(None).is_err());

        // Adulto não pode editar conta compartilhada da owner como joint? (joint pode)
        // Mas não pode alterar perfis nem ler snapshot legado.
        let err = v
            .execute_for(
                json!({"type":"put","collection":"users","item":{"id":"u2","name":"Bruno","role":"owner","memberId":"m2"}}),
                Some("u2"),
            )
            .unwrap_err();
        assert!(err.contains("Sem permissão") || err.contains("gerenciar"));

        // Exclusão gera tombstone com o deviceId local e persiste após bloquear.
        v.execute_for(
            json!({"type":"put","collection":"categories","item":{"id":"cat","name":"Mercado"}}),
            Some("u1"),
        )
        .unwrap();
        v.execute_for(
            json!({"type":"delete","collection":"categories","id":"cat"}),
            Some("u1"),
        )
        .unwrap();
        let document = v.ai_document().unwrap();
        let tomb = document["syncTombstones"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["recordId"] == "cat")
            .unwrap();
        assert_eq!(tomb["collection"], "categories");
        assert_eq!(tomb["deviceId"], device_id);
        // Snapshot nunca expõe syncTombstones nem pinHash.
        let owner_view = v.execute_for(json!({"type":"snapshot"}), Some("u1")).unwrap();
        assert!(owner_view.get("syncTombstones").is_none());
        for user in owner_view["users"].as_array().unwrap() {
            assert!(user.get("pinHash").is_none());
        }
        // Bloquear e desbloquear preserva perfis; execute_for volta a exigir perfil.
        v.lock();
        v.unlock(password).unwrap();
        assert!(v.execute_for(json!({"type":"snapshot"}), None).is_err());
        let again = v.execute_for(json!({"type":"snapshot"}), Some("u1")).unwrap();
        assert_eq!(again["privacy"]["legacy"], false);
        assert_eq!(again["summary"]["netWorth"], 9000);
    }

    #[test]
    fn adopt_legacy_ai_conversations_moves_history_to_first_owner() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        v.create("Família", "senha longa 123").unwrap();
        let created = crate::ai::store::create_conversation_for(&v, "").unwrap();
        assert!(crate::ai::store::list_conversations_for(&v, "u1")
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty());
        v.adopt_legacy_ai_conversations("u1").unwrap();
        let list = crate::ai::store::list_conversations_for(&v, "u1").unwrap();
        assert_eq!(list.as_array().unwrap().len(), 1);
        assert_eq!(list[0]["id"], created["id"]);
        assert!(crate::ai::store::list_conversations_for(&v, "")
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn legacy_pointer_migrates_to_first_index_entry_without_data_loss() {
        // Fase 7B: cofre legado (ponteiro `active`, sem `spaces.json`) vira o
        // primeiro item do índice na reabertura, com o mesmo banco/chave.
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("profile");
        let password = "senha longa 123";
        let (document_before, legacy_id) = {
            let mut v = Vault::new(root.clone()).unwrap();
            v.create("Família Legada", password).unwrap();
            v.execute(json!({"type":"put","collection":"accounts","item":{"id":"a","name":"Conta legada","initialBalance":12345}}))
                .unwrap();
            let document = v.ai_document().unwrap();
            let id = v.dir().unwrap().file_name().unwrap().to_string_lossy().into_owned();
            (document, id)
        };
        // Volta ao formato legado: apaga o índice, mantém só o ponteiro.
        fs::remove_file(root.join("spaces.json")).unwrap();
        assert!(root.join("active").exists());
        let mut v = Vault::new(root.clone()).unwrap();
        assert!(root.join("spaces.json").exists(), "índice deve ser criado na migração");
        let listed = v.spaces().unwrap();
        assert_eq!(listed["spaces"].as_array().unwrap().len(), 1);
        assert_eq!(listed["spaces"][0]["id"], legacy_id);
        assert_eq!(listed["activeId"], legacy_id);
        assert_eq!(
            fs::read_to_string(root.join("active")).unwrap().trim(),
            legacy_id
        );
        let snapshot = v.unlock(password).unwrap();
        assert_eq!(snapshot["summary"]["netWorth"], 12345);
        assert_eq!(v.ai_document().unwrap(), document_before);
        // O nome provisório da migração adota o nome gravado no documento.
        let listed = v.spaces().unwrap();
        assert_eq!(listed["spaces"][0]["name"], "Família Legada");
        assert_eq!(v.dir().unwrap().file_name().unwrap().to_string_lossy(), legacy_id);
        // Backup/restauração continuam funcionando após a migração.
        let backup = tmp.path().join("legado.patrimonio");
        v.backup(&backup).unwrap();
        v.execute(json!({"type":"put","collection":"accounts","item":{"id":"extra","initialBalance":999}}))
            .unwrap();
        v.restore(&backup, password).unwrap();
        assert!(v.locked());
        let snapshot = v.unlock(password).unwrap();
        assert_eq!(snapshot["summary"]["netWorth"], 12345);
        let document_after = v.ai_document().unwrap();
        let names: Vec<&str> = document_after["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|a| a["name"].as_str())
            .collect();
        assert_eq!(names, vec!["Conta legada"]);
        assert_eq!(v.spaces().unwrap()["spaces"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn spaces_are_fully_isolated_and_backup_imports_as_new_space() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        let (pw_a, pw_b) = ("senha longa 123", "outra senha 456");
        v.create("Família A", pw_a).unwrap();
        v.execute(json!({"type":"put","collection":"accounts","item":{"id":"a","name":"Conta A","initialBalance":11100}}))
            .unwrap();
        let settings_a = crate::ai::settings::AiSettings {
            model: "modelo-a".into(),
            ..Default::default()
        };
        crate::ai::store::save_settings(&v, &settings_a).unwrap();
        crate::device_sync::configure(&v, "Aparelho A", "").unwrap();
        let id_a = v.active_space_id().unwrap();

        v.create_space("Família B", pw_b).unwrap();
        let id_b = v.active_space_id().unwrap();
        assert_ne!(id_a, id_b);
        v.execute(json!({"type":"put","collection":"accounts","item":{"id":"b","name":"Conta B","initialBalance":22200}}))
            .unwrap();

        // Documento, configurações de IA e de sincronização são por espaço.
        let doc_b = v.ai_document().unwrap();
        let names_b: Vec<&str> = doc_b["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|a| a["name"].as_str())
            .collect();
        assert_eq!(names_b, vec!["Conta B"]);
        assert_ne!(crate::ai::store::load_settings(&v).unwrap().model, "modelo-a");
        assert_ne!(
            crate::device_sync::overview(&v).unwrap()["deviceName"],
            "Aparelho A"
        );
        // Arquivos próprios e distintos no disco.
        let dir_a = v.dir_for(&id_a).unwrap();
        let dir_b = v.dir_for(&id_b).unwrap();
        assert_ne!(dir_a, dir_b);
        assert_ne!(
            fs::read(dir_a.join("ledger.db")).unwrap(),
            fs::read(dir_b.join("ledger.db")).unwrap()
        );

        // Renomear só muda o rótulo do índice (ordem preservada).
        let renamed = v.rename_space(&id_b, "Família B Renomeada").unwrap();
        assert_eq!(renamed["name"], "Família B Renomeada");
        let listed = v.spaces().unwrap();
        let ids: Vec<&str> = listed["spaces"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|s| s["id"].as_str())
            .collect();
        assert_eq!(ids, vec![id_a.as_str(), id_b.as_str()]);

        // Backup do A (fechado, sem abri-lo) importa como espaço NOVO.
        let backup_a = tmp.path().join("a.patrimonio");
        v.backup_space(&id_a, &backup_a).unwrap();
        assert!(v.import_space(&backup_a, "senha errada 123", None).is_err());
        assert_eq!(v.spaces().unwrap()["spaces"].as_array().unwrap().len(), 2);
        let imported = v
            .import_space(&backup_a, pw_a, Some("Família A Importada"))
            .unwrap();
        let id_imported = imported["id"].as_str().unwrap().to_owned();
        assert_ne!(id_imported, id_a);
        assert_ne!(id_imported, id_b);
        assert!(v.locked(), "importar deixa o cofre bloqueado");
        assert_eq!(v.spaces().unwrap()["spaces"].as_array().unwrap().len(), 3);

        // Trocar seleciona e bloqueia; senha errada não abre o outro espaço.
        v.select_space(&id_b).unwrap();
        assert!(v.locked());
        assert!(v.unlock_space(&id_b, pw_a).is_err());
        assert!(v.locked());
        let snap_b = v.unlock_space(&id_b, pw_b).unwrap();
        assert_eq!(snap_b["summary"]["netWorth"], 22200);

        // O importado enxerga só os dados do backup de A.
        let snap_imported = v.unlock_space(&id_imported, pw_a).unwrap();
        assert_eq!(snap_imported["summary"]["netWorth"], 11100);
        assert_eq!(
            crate::ai::store::load_settings(&v).unwrap().model,
            "modelo-a"
        );
    }

    #[test]
    fn delete_space_requires_exact_confirmation_and_valid_password() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        let (pw_a, pw_b) = ("senha longa 123", "outra senha 456");
        v.create("Família A", pw_a).unwrap();
        let id_a = v.active_space_id().unwrap();
        v.create_space("Família B", pw_b).unwrap();
        let id_b = v.active_space_id().unwrap();
        let dir_b = v.dir_for(&id_b).unwrap();

        // Confirmação textual errada: nada é excluído e o ativo segue aberto.
        let err = v.delete_space(&id_b, pw_b, "Nome errado").unwrap_err();
        assert!(err.contains("nome do espaço"), "{err}");
        assert!(dir_b.exists());
        assert_eq!(v.spaces().unwrap()["spaces"].as_array().unwrap().len(), 2);
        assert!(!v.locked());

        // Senha errada: também nada é excluído.
        assert!(v.delete_space(&id_b, "senha errada 123", "Família B").is_err());
        assert!(dir_b.exists());
        assert_eq!(v.spaces().unwrap()["spaces"].as_array().unwrap().len(), 2);
        assert!(!v.locked());

        // Espaço inexistente: erro claro, sem efeito colateral.
        let missing = uuid::Uuid::new_v4().to_string();
        let err = v.delete_space(&missing, pw_b, "Família B").unwrap_err();
        assert!(err.contains("não encontrado"), "{err}");

        // Confirmação correta + senha válida: exclui, bloqueia o ativo e
        // seleciona o primeiro espaço restante.
        let result = v.delete_space(&id_b, pw_b, "Família B").unwrap();
        assert_eq!(result["deleted"], true);
        assert_eq!(result["wasActive"], true);
        assert!(v.locked());
        assert!(!dir_b.exists(), "diretório do espaço deve ser removido");
        let listed = v.spaces().unwrap();
        assert_eq!(listed["spaces"].as_array().unwrap().len(), 1);
        assert_eq!(listed["activeId"], id_a);

        // Excluir o último espaço volta ao estado de primeiro acesso.
        let dir_a = v.dir_for(&id_a).unwrap();
        v.delete_space(&id_a, pw_a, "Família A").unwrap();
        assert!(!v.exists());
        assert!(!dir_a.exists());
        assert!(!v.root.join("active").exists());
        let listed = v.spaces().unwrap();
        assert!(listed["spaces"].as_array().unwrap().is_empty());
        assert!(listed["activeId"].is_null());
        assert!(v.select_space(&id_a).is_err());
        // E um novo primeiro espaço pode nascer pelo fluxo tradicional.
        v.create("Família Nova", pw_a).unwrap();
        assert!(v.exists());
    }

    #[test]
    fn backup_missing_alert_is_admin_only_merges_persisted_and_silences_after_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let mut v = Vault::new(tmp.path().join("profile")).unwrap();
        v.create("Família", "senha longa 123").unwrap();
        // Espaço vazio não gera alerta.
        assert!(!v.execute(json!({"type":"snapshot"})).unwrap()["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["kind"] == "backup_missing"));
        v.execute(json!({"type":"put","collection":"members","item":{"id":"m1","name":"Ana"}}))
            .unwrap();
        v.execute(json!({"type":"put","collection":"accounts","item":{"id":"a1","name":"Conta","initialBalance":1000}}))
            .unwrap();
        v.execute(json!({"type":"put","collection":"users","item":{"id":"u1","name":"Ana","role":"owner","memberId":"m1"}}))
            .unwrap();
        v.execute(json!({"type":"put","collection":"users","item":{"id":"u2","name":"Bruno","role":"adult","memberId":"m1"}}))
            .unwrap();
        let owner = v
            .execute_for(json!({"type":"snapshot"}), Some("u1"))
            .unwrap();
        let alert = owner["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["kind"] == "backup_missing")
            .cloned()
            .expect("owner deve ver o alerta de backup pendente");
        assert_eq!(alert["id"], "backup:missing:never");
        let adult = v
            .execute_for(json!({"type":"snapshot"}), Some("u2"))
            .unwrap();
        assert!(!adult["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["kind"] == "backup_missing"));

        // Dispensar persiste o estado e o snapshot continua mesclando-o.
        let dismissed = v
            .execute_for(json!({"type":"alert_dismiss","alert":alert}), Some("u1"))
            .unwrap();
        let alert_after = dismissed["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == "backup:missing:never")
            .unwrap();
        assert_eq!(alert_after["status"], "dismissed");
        assert!(!dismissed["dashboardAlerts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == "backup:missing:never"));

        // Um backup manual bem-sucedido faz a condição desaparecer.
        let dest = tmp.path().join("familia.patrimonio");
        v.backup(&dest).unwrap();
        crate::backup::record_manual_success(&v.root, &dest);
        let after_backup = v
            .execute_for(json!({"type":"snapshot"}), Some("u1"))
            .unwrap();
        assert!(!after_backup["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["kind"] == "backup_missing"));
    }
}
