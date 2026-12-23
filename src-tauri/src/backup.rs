//! Backup automático e recuperação de desastres (release 0.12.0 — plano 1.0).
//!
//! A configuração fica fora do banco criptografado, em `backup.json` na raiz
//! do cofre (é uma preferência deste computador, como o índice de espaços):
//!
//! ```json
//! { "version":1, "enabled":true, "folder":"/mnt/backup", "frequency":"daily",
//!   "retention":7, "lastSuccessAt":"...", "lastAttemptAt":"...",
//!   "lastError":null, "lastFiles":["..."], "lastKind":"auto", "history":[] }
//! ```
//!
//! Garantias:
//! - a pasta escolhida precisa existir, ser gravável e ficar **fora** da pasta
//!   de dados do cofre (o mesmo critério dos backups manuais);
//! - cada execução copia todos os espaços indexados (abertos ou não) com
//!   `Vault::backup_space`, que grava o `.patrimonio` de forma atômica a partir
//!   dos arquivos cifrados; depois confere a estrutura do arquivo gerado
//!   (cabeçalho mágico, slot de chave não vazio e banco presente);
//! - a retenção poda **apenas** arquivos gerados por este módulo, pelo padrão
//!   `Patrimonio_<slug>_<id8>_auto_<timestamp>.patrimonio` de cada espaço;
//! - a cópia de segurança antes de restaurar usa o sufixo `pre-restore` e
//!   mantém as 5 mais recentes por espaço;
//! - nada aqui roda em segundo plano com o aplicativo fechado: o comando
//!   `backup_run_due` é chamado pela interface enquanto o shell está aberto e
//!   ao desbloquear. Falha de rede não existe (é tudo local); disco cheio ou
//!   permissão negada viram `lastError` e histórico, sem corromper o cofre.
//!
//! O arquivo `.patrimonio` continua protegido pela senha/chave de recuperação
//! do espaço (a verificação estrutural não substitui `Vault::inspect_backup`
//! nem a restauração, que abrem a cópia com a senha e rodam
//! `PRAGMA integrity_check`).

use crate::vault::{atomic, Vault, HEADER, MAGIC};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, String>;

const CONFIG_FILE: &str = "backup.json";
const STALE_DAYS: i64 = 7;
const PRE_RESTORE_KEEP: usize = 5;
const MAX_HISTORY: usize = 20;

fn default_version() -> u32 {
    1
}
fn default_frequency() -> String {
    "daily".into()
}
fn default_retention() -> u32 {
    7
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct BackupConfig {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    folder: Option<String>,
    #[serde(default = "default_frequency")]
    frequency: String,
    #[serde(default = "default_retention")]
    retention: u32,
    #[serde(default)]
    last_success_at: Option<String>,
    #[serde(default)]
    last_attempt_at: Option<String>,
    #[serde(default)]
    last_error: Option<String>,
    #[serde(default)]
    last_files: Vec<String>,
    #[serde(default)]
    last_kind: Option<String>,
    #[serde(default)]
    history: Vec<BackupRunEntry>,
}

impl Default for BackupConfig {
    fn default() -> Self {
        Self {
            version: 1,
            enabled: false,
            folder: None,
            frequency: default_frequency(),
            retention: default_retention(),
            last_success_at: None,
            last_attempt_at: None,
            last_error: None,
            last_files: Vec::new(),
            last_kind: None,
            history: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct BackupRunEntry {
    at: String,
    kind: String,
    ok: bool,
    files: Vec<String>,
    error: Option<String>,
}

fn io<T>(_: T) -> String {
    "Falha ao acessar os backups. Verifique espaço e permissões.".into()
}

fn iso(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn parse_ts(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

fn config_path(root: &Path) -> PathBuf {
    root.join(CONFIG_FILE)
}

fn load_config(root: &Path) -> Result<BackupConfig> {
    let path = config_path(root);
    if !path.exists() {
        return Ok(BackupConfig::default());
    }
    let raw = fs::read_to_string(&path).map_err(io)?;
    let config: BackupConfig =
        serde_json::from_str(&raw).map_err(|_| "Configuração de backup inválida.".to_string())?;
    if config.version != 1 {
        return Err("Configuração de backup inválida.".into());
    }
    Ok(config)
}

fn save_config(root: &Path, config: &BackupConfig) -> Result<()> {
    let serialized = serde_json::to_string_pretty(config).map_err(io)?;
    atomic(&config_path(root), &[serialized.as_bytes()])
}

fn push_history(config: &mut BackupConfig, entry: BackupRunEntry) {
    config.history.push(entry);
    if config.history.len() > MAX_HISTORY {
        let excess = config.history.len() - MAX_HISTORY;
        config.history.drain(0..excess);
    }
}

fn frequency_days(frequency: &str) -> Option<i64> {
    match frequency {
        "daily" => Some(1),
        "weekly" => Some(7),
        "monthly" => Some(30),
        _ => None,
    }
}

fn validate_folder(vault: &Vault, raw: &str) -> Result<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Informe a pasta de backup.".into());
    }
    let folder = PathBuf::from(trimmed);
    if !folder.is_absolute() {
        return Err("Use um caminho absoluto para a pasta de backup.".into());
    }
    if !folder.is_dir() {
        return Err("A pasta de backup não existe ou não é uma pasta.".into());
    }
    let canonical_folder = folder.canonicalize().map_err(io)?;
    let canonical_root = vault
        .root
        .canonicalize()
        .unwrap_or_else(|_| vault.root.clone());
    if canonical_folder.starts_with(&canonical_root) {
        return Err("Escolha uma pasta de backup fora da pasta de dados do cofre.".into());
    }
    // Grava e apaga um arquivo temporário para confirmar que a pasta aceita
    // escrita antes de salvar uma configuração que falharia em silêncio.
    let probe = tempfile::NamedTempFile::new_in(&canonical_folder).map_err(io)?;
    drop(probe);
    Ok(canonical_folder)
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.chars().count() >= 32 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "espaco".into()
    } else {
        trimmed
    }
}

fn short_id(id: &str) -> String {
    id.chars().filter(|c| *c != '-').take(8).collect()
}

fn timestamp(at: DateTime<Utc>) -> String {
    at.format("%Y%m%d-%H%M%S%3f").to_string()
}

fn backup_name(space_name: &str, space_id: &str, kind: &str, at: DateTime<Utc>) -> String {
    format!(
        "Patrimonio_{}_{}_{}_{}.patrimonio",
        slugify(space_name),
        short_id(space_id),
        kind,
        timestamp(at)
    )
}

fn prefix_for(space_name: &str, space_id: &str, kind: &str) -> String {
    format!(
        "Patrimonio_{}_{}_{}_",
        slugify(space_name),
        short_id(space_id),
        kind
    )
}

/// Confere a estrutura de um `.patrimonio` recém-criado: tamanho mínimo,
/// cabeçalho mágico, pelo menos um slot de chave preenchido e banco presente.
/// Não abre o banco (isso exige a senha; ver `Vault::inspect_backup`).
fn verify_backup_structure(path: &Path) -> Result<u64> {
    let bytes = fs::read(path).map_err(io)?;
    if bytes.len() <= HEADER {
        return Err("Backup inválido: arquivo incompleto.".into());
    }
    if &bytes[..8] != MAGIC {
        return Err("Backup inválido: cabeçalho não reconhecido.".into());
    }
    let slots = &bytes[8..HEADER];
    let slot_size = (HEADER - 8) / 2;
    let has_key_slot = slots
        .chunks_exact(slot_size)
        .any(|slot| slot.iter().any(|byte| *byte != 0));
    if !has_key_slot {
        return Err("Backup inválido: nenhuma senha/chave gravada.".into());
    }
    if bytes[HEADER..].iter().all(|byte| *byte == 0) {
        return Err("Backup inválido: banco vazio.".into());
    }
    Ok(bytes.len() as u64)
}

fn prune_kind(folder: &Path, prefix: &str, keep: usize) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let mut matches: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(prefix) && name.ends_with(".patrimonio") {
                Some((name, entry.path()))
            } else {
                None
            }
        })
        .collect();
    // O nome embute o timestamp fixo (AAAAMMDD-HHMMSSmmm), então a ordem
    // lexicográfica inversa é a ordem cronológica inversa.
    matches.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in matches.into_iter().skip(keep.max(1)) {
        let _ = fs::remove_file(path);
    }
}

fn status_from_config(
    vault: &Vault,
    config: &BackupConfig,
    now: DateTime<Utc>,
    config_error: Option<&str>,
) -> Value {
    let last_success = config
        .last_success_at
        .as_deref()
        .and_then(parse_ts);
    let stale = match last_success {
        None => true,
        Some(at) => now.signed_duration_since(at) >= Duration::days(STALE_DAYS),
    };
    let days = frequency_days(&config.frequency).unwrap_or(1);
    let due = config.enabled
        && config.folder.is_some()
        && match last_success {
            None => true,
            Some(at) => now.signed_duration_since(at) >= Duration::days(days),
        };
    let next_due = match (last_success, config.folder.is_some(), config.enabled) {
        (Some(at), true, true) => Some(iso(at + Duration::days(days))),
        (None, true, true) => Some(iso(now)),
        _ => None,
    };
    let folder_configured = config.folder.as_deref().is_some_and(|folder| {
        let path = Path::new(folder);
        path.is_absolute() && path.is_dir()
    });
    json!({
        "configured": folder_configured,
        "enabled": config.enabled,
        "folder": config.folder,
        "frequency": config.frequency,
        "retention": config.retention,
        "lastSuccessAt": config.last_success_at,
        "lastAttemptAt": config.last_attempt_at,
        "lastError": config.last_error,
        "lastFiles": config.last_files,
        "lastKind": config.last_kind,
        "history": config.history,
        "neverBackedUp": last_success.is_none(),
        "stale": stale,
        "staleDays": STALE_DAYS,
        "due": due,
        "nextDueAt": next_due,
        "configError": config_error,
        "spaces": vault.spaces().ok().and_then(|s| s["spaces"].as_array().map(|list| list.len())).unwrap_or(0),
    })
}

fn status_at(vault: &Vault, now: DateTime<Utc>) -> Value {
    match load_config(&vault.root) {
        Ok(config) => status_from_config(vault, &config, now, None),
        Err(error) => {
            let mut payload =
                status_from_config(vault, &BackupConfig::default(), now, Some(&error));
            payload["ok"] = json!(false);
            payload["error"] = json!(error);
            payload
        }
    }
}

/// Estado público do backup automático (indicador, próxima execução, alerta
/// de atraso e histórico). Nunca falha por configuração ausente: nesse caso
/// devolve os padrões desabilitados.
pub(crate) fn status(vault: &Vault) -> Value {
    status_at(vault, Utc::now())
}

/// Valida e salva a configuração vinda da interface. Campos aceitos:
/// `enabled`, `folder`, `frequency` (`daily`/`weekly`/`monthly`) e
/// `retention` (1–60). Devolve o estado atualizado.
pub(crate) fn configure(vault: &Vault, settings: &Value) -> Result<Value> {
    let mut config = load_config(&vault.root)?;
    if let Some(enabled) = settings.get("enabled") {
        config.enabled = enabled
            .as_bool()
            .ok_or("Campo enabled inválido.")?;
    }
    if let Some(frequency) = settings.get("frequency") {
        let frequency = frequency
            .as_str()
            .ok_or("Frequência de backup inválida.")?
            .trim();
        if frequency_days(frequency).is_none() {
            return Err("Frequência de backup inválida (use daily, weekly ou monthly).".into());
        }
        config.frequency = frequency.to_owned();
    }
    if let Some(retention) = settings.get("retention") {
        let retention = retention
            .as_u64()
            .ok_or("Retenção de backup inválida.")?;
        if !(1..=60).contains(&retention) {
            return Err("A retenção deve ficar entre 1 e 60 cópias.".into());
        }
        config.retention = retention as u32;
    }
    if let Some(folder) = settings.get("folder") {
        if folder.is_null() {
            config.folder = None;
        } else {
            let raw = folder
                .as_str()
                .ok_or("Pasta de backup inválida.")?;
            let validated = validate_folder(vault, raw)?;
            config.folder = Some(validated.to_string_lossy().into_owned());
        }
    }
    if config.enabled && config.folder.is_none() {
        return Err("Escolha uma pasta de backup antes de ativar o backup automático.".into());
    }
    if let Some(folder) = &config.folder {
        // A pasta pode ter sido removida desde a última configuração: se o
        // backup automático está ligado, exigir que continue válida.
        if config.enabled {
            validate_folder(vault, folder)?;
        }
    }
    config.version = 1;
    save_config(&vault.root, &config)?;
    Ok(status_at(vault, Utc::now()))
}

fn perform_run(
    vault: &Vault,
    now: DateTime<Utc>,
    force: bool,
    kind: &str,
) -> Result<(Value, bool)> {
    let mut config = load_config(&vault.root)?;
    if !force {
        if !config.enabled {
            let mut payload = status_from_config(vault, &config, now, None);
            payload["ran"] = json!(false);
            payload["ok"] = json!(true);
            return Ok((payload, false));
        }
        let due = match (frequency_days(&config.frequency), config.last_success_at.as_deref().and_then(parse_ts)) {
            (Some(_), None) => true,
            (Some(days), Some(at)) => now.signed_duration_since(at) >= Duration::days(days),
            _ => false,
        };
        if !due {
            let mut payload = status_from_config(vault, &config, now, None);
            payload["ran"] = json!(false);
            payload["ok"] = json!(true);
            return Ok((payload, false));
        }
    }
    let folder_raw = config
        .folder
        .clone()
        .ok_or("Configure uma pasta de backup antes de executar.".to_string())?;
    let folder = PathBuf::from(&folder_raw);
    if !folder.is_dir() {
        let error = "A pasta de backup configurada não existe ou não está disponível.".to_string();
        config.last_attempt_at = Some(iso(now));
        config.last_error = Some(error.clone());
        push_history(
            &mut config,
            BackupRunEntry {
                at: iso(now),
                kind: kind.to_owned(),
                ok: false,
                files: Vec::new(),
                error: Some(error.clone()),
            },
        );
        save_config(&vault.root, &config)?;
        let mut payload = status_from_config(vault, &config, now, None);
        payload["ran"] = json!(true);
        payload["ok"] = json!(false);
        payload["createdFiles"] = json!([]);
        payload["error"] = json!(error);
        return Ok((payload, true));
    }
    let spaces_payload = vault.spaces()?;
    let spaces = spaces_payload["spaces"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut created: Vec<String> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    for space in &spaces {
        let Some(id) = space["id"].as_str() else {
            continue;
        };
        let name = space["name"].as_str().unwrap_or("Espaço");
        let file_name = backup_name(name, id, kind, now);
        let destination = folder.join(&file_name);
        let result = vault
            .backup_space(id, &destination)
            .and_then(|_| verify_backup_structure(&destination));
        match result {
            Ok(_) => created.push(file_name),
            Err(error) => {
                let _ = fs::remove_file(&destination);
                failures.push(format!("{name}: {error}"));
            }
        }
    }
    let ok = failures.is_empty() && !created.is_empty();
    if ok {
        let retention = config.retention.max(1) as usize;
        for space in &spaces {
            let (Some(id), Some(name)) = (
                space["id"].as_str(),
                space["name"].as_str(),
            ) else {
                continue;
            };
            prune_kind(&folder, &prefix_for(name, id, kind), retention);
        }
        config.last_success_at = Some(iso(now));
        config.last_error = None;
        config.last_files = created.clone();
        config.last_kind = Some(kind.to_owned());
    } else {
        let error = if failures.is_empty() {
            "Nenhum espaço disponível para backup.".to_string()
        } else {
            failures.join(" ")
        };
        config.last_error = Some(error.clone());
    }
    config.last_attempt_at = Some(iso(now));
    let history_error = if ok { None } else { config.last_error.clone() };
    push_history(
        &mut config,
        BackupRunEntry {
            at: iso(now),
            kind: kind.to_owned(),
            ok,
            files: created.clone(),
            error: history_error,
        },
    );
    save_config(&vault.root, &config)?;
    let mut payload = status_from_config(vault, &config, now, None);
    payload["ran"] = json!(true);
    payload["ok"] = json!(ok);
    payload["createdFiles"] = json!(created);
    if !ok {
        payload["error"] = json!(config.last_error.clone().unwrap_or_default());
    }
    Ok((payload, true))
}

/// Executa o backup automático se estiver habilitado e o intervalo tiver
/// vencido. Falhas viram estado (`ok: false`, `error`, histórico), nunca
/// pânico; se a configuração estiver corrompida, devolve o estado com erro.
pub(crate) fn run_due(vault: &Vault) -> Value {
    let now = Utc::now();
    match perform_run(vault, now, false, "auto") {
        Ok((payload, _)) => payload,
        Err(error) => {
            let mut payload = status_at(vault, now);
            payload["ran"] = json!(false);
            payload["ok"] = json!(false);
            payload["error"] = json!(error);
            payload
        }
    }
}

/// Força uma execução agora para a pasta configurada, ignorando o intervalo.
/// Erro de cópia vira `Err` para a interface exibir a mensagem.
pub(crate) fn run_now(vault: &Vault) -> Result<Value> {
    let (payload, _) = perform_run(vault, Utc::now(), true, "auto")?;
    if payload["ok"] != true {
        return Err(payload["error"]
            .as_str()
            .filter(|message| !message.is_empty())
            .unwrap_or("Não foi possível concluir o backup automático.")
            .to_owned());
    }
    Ok(payload)
}

/// Registra um backup manual bem-sucedido no estado do backup automático,
/// para que o indicador "último backup" e o alerta de atraso o considerem.
/// Falha ao ler/gravar a configuração é ignorada: o backup manual em si já
/// foi concluído e nada deve invalidá-lo.
pub(crate) fn record_manual_success(root: &Path, destination: &Path) {
    let Ok(mut config) = load_config(root) else {
        return;
    };
    let now = Utc::now();
    let file_name = destination
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "familia.patrimonio".into());
    config.last_success_at = Some(iso(now));
    config.last_attempt_at = Some(iso(now));
    config.last_error = None;
    config.last_files = vec![file_name.clone()];
    config.last_kind = Some("manual".into());
    push_history(
        &mut config,
        BackupRunEntry {
            at: iso(now),
            kind: "manual".into(),
            ok: true,
            files: vec![file_name],
            error: None,
        },
    );
    let _ = save_config(root, &config);
}

/// Cópia de segurança antes de restaurações destrutivas, quando há pasta
/// configurada. Devolve `Ok(None)` quando não há pasta configurada (a ação
/// segue sem cópia externa, como antes). Mantém as 5 mais recentes por
/// espaço.
pub(crate) fn safety_backup(vault: &Vault) -> Result<Option<String>> {
    safety_backup_kind(vault, "pre-restore", PRE_RESTORE_KEEP)
}

/// Cópia de segurança antes de migrações de esquema na abertura (atualização
/// importante), quando há pasta configurada. Mantém as 3 mais recentes por
/// espaço. Falha ao copiar aborta a migração: os dados antigos permanecem
/// intactos e o usuário pode corrigir a pasta e tentar de novo.
pub(crate) fn safety_backup_before_migration(vault: &Vault) -> Result<Option<String>> {
    safety_backup_kind(vault, "pre-migration", 3)
}

fn safety_backup_kind(vault: &Vault, kind: &str, keep: usize) -> Result<Option<String>> {
    let config = load_config(&vault.root)?;
    let Some(folder_raw) = config.folder.as_deref() else {
        return Ok(None);
    };
    let folder = PathBuf::from(folder_raw);
    if !folder.is_dir() {
        return Err(
            "A pasta de backup configurada não está disponível: restauração cancelada para proteger os dados atuais."
                .into(),
        );
    }
    let active = vault
        .active_space_id()
        .ok_or("Nenhum espaço ativo para o backup de segurança.".to_string())?;
    let spaces = vault.spaces()?;
    let space = spaces["spaces"]
        .as_array()
        .and_then(|list| list.iter().find(|s| s["id"].as_str() == Some(active.as_str())))
        .cloned()
        .unwrap_or_else(|| json!({"id": active, "name": "Espaço principal"}));
    let id = space["id"].as_str().unwrap_or(active.as_str());
    let name = space["name"].as_str().unwrap_or("Espaço principal");
    let now = Utc::now();
    let file_name = backup_name(name, id, kind, now);
    let destination = folder.join(&file_name);
    vault.backup_space(&active, &destination)?;
    if let Err(error) = verify_backup_structure(&destination) {
        let _ = fs::remove_file(&destination);
        return Err(error);
    }
    prune_kind(&folder, &prefix_for(name, id, kind), keep);
    let mut updated = config;
    updated.last_attempt_at = Some(iso(now));
    push_history(
        &mut updated,
        BackupRunEntry {
            at: iso(now),
            kind: kind.into(),
            ok: true,
            files: vec![file_name.clone()],
            error: None,
        },
    );
    let _ = save_config(&vault.root, &updated);
    Ok(Some(file_name))
}

/// Condição de alerta "backup pendente" para o snapshot: último backup
/// ausente ou há mais de `STALE_DAYS` dias. Só é gerada para perfis
/// administradores (quem pode fazer backup) e quando o espaço já tem dados
/// financeiros ou já teve algum backup — cofre recém-criado e vazio não
/// recebe alerta. Retorna `None` quando não há alerta.
pub(crate) fn backup_alert(root: &Path, has_data: bool) -> Option<Value> {
    let config = load_config(root).ok()?;
    let last_success = config.last_success_at.as_deref();
    if !has_data && last_success.is_none() {
        return None;
    }
    let now = Utc::now();
    let stale = match last_success.and_then(parse_ts) {
        None => true,
        Some(at) => now.signed_duration_since(at) >= Duration::days(STALE_DAYS),
    };
    if !stale {
        return None;
    }
    let key = format!(
        "backup:missing:{}",
        last_success.unwrap_or("never")
    );
    let message = match last_success {
        Some(at) => format!(
            "O último backup foi em {}. Configure o backup automático ou faça um backup para proteger os dados.",
            at.replace('T', " ").trim_end_matches('Z')
        ),
        None => "Nenhum backup do espaço foi criado ainda. Configure o backup automático ou faça um backup para proteger os dados.".into(),
    };
    Some(json!({
        "id": key,
        "kind": "backup_missing",
        "severity": "warning",
        "title": "Backup pendente",
        "message": message,
        // Data determinística (último sucesso ou vazio): snapshots sucessivos
        // sem novo backup continuam iguais, como nos demais alertas estáveis.
        "date": last_success.unwrap_or(""),
        "entityKind": "backup",
        "entityId": "",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn vault_with_space(dir: &Path) -> Vault {
        let mut vault = Vault::new(dir.join("cofre")).unwrap();
        vault.create("Família Teste", "senha longa 123").unwrap();
        vault
            .execute(json!({"type":"put","collection":"accounts","item":{"id":"a1","name":"Conta","initialBalance":10000}}))
            .unwrap();
        vault
    }

    fn backup_files(folder: &Path, needle: &str) -> BTreeSet<String> {
        fs::read_dir(folder)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".patrimonio") && name.contains(needle))
            .collect()
    }

    #[test]
    fn configure_validates_folder_frequency_retention_and_enabled() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = vault_with_space(tmp.path());
        let folder = tmp.path().join("backups");
        fs::create_dir(&folder).unwrap();
        let raw = folder.to_string_lossy().into_owned();
        // Pasta dentro da raiz do cofre é recusada.
        let inside = vault.root.join("dentro");
        fs::create_dir(&inside).unwrap();
        assert!(configure(&vault, &json!({"folder": inside})).is_err());
        // Pasta inexistente, frequência e retenção inválidas.
        assert!(configure(&vault, &json!({"folder": tmp.path().join("nao-existe")})).is_err());
        assert!(configure(&vault, &json!({"folder": raw, "frequency": "hourly"})).is_err());
        assert!(configure(&vault, &json!({"folder": raw, "retention": 0})).is_err());
        assert!(configure(&vault, &json!({"folder": raw, "retention": 61})).is_err());
        // Ativar sem pasta é recusado.
        assert!(configure(&vault, &json!({"enabled": true})).is_err());
        let status = configure(
            &vault,
            &json!({"enabled": true, "folder": raw, "frequency": "weekly", "retention": 3}),
        )
        .unwrap();
        assert_eq!(status["enabled"], true);
        assert_eq!(status["frequency"], "weekly");
        assert_eq!(status["retention"], 3);
        assert_eq!(status["configured"], true);
        assert_eq!(status["neverBackedUp"], true);
        assert_eq!(status["stale"], true);
    }

    #[test]
    fn auto_backup_respects_schedule_retention_and_writes_restorable_files() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = vault_with_space(tmp.path());
        let folder = tmp.path().join("backups");
        fs::create_dir(&folder).unwrap();
        configure(
            &vault,
            &json!({"enabled": true, "folder": folder.to_string_lossy(), "frequency": "daily", "retention": 2}),
        )
        .unwrap();
        let base = Utc::now();
        // Primeira execução: due, cria um arquivo e marca sucesso.
        let (first, ran) = perform_run(&vault, base, false, "auto").unwrap();
        assert!(ran);
        assert_eq!(first["ok"], true);
        assert_eq!(first["ran"], true);
        assert_eq!(first["lastKind"], "auto");
        assert_eq!(first["stale"], false);
        let files = backup_files(&folder, "_auto_");
        assert_eq!(files.len(), 1);
        // O arquivo gerado é um backup válido e inspecionável com a senha.
        let path = folder.join(files.iter().next().unwrap());
        assert!(verify_backup_structure(&path).is_ok());
        let preview =
            Vault::inspect_backup(&path, "senha longa 123").unwrap();
        assert_eq!(preview["spaceName"], "Família Teste");
        assert_eq!(preview["counts"]["accounts"], 1);
        assert_eq!(preview["summary"]["netWorth"], 10000);
        // Antes de 24 h, não roda de novo.
        let (second, ran) = perform_run(&vault, base + Duration::hours(12), false, "auto").unwrap();
        assert!(!ran);
        assert_eq!(second["ran"], false);
        assert_eq!(backup_files(&folder, "_auto_").len(), 1);
        // Depois de 24 h, roda e a retenção=2 mantém no máximo 2 arquivos.
        let (_, ran) = perform_run(&vault, base + Duration::days(1) + Duration::minutes(1), false, "auto").unwrap();
        assert!(ran);
        let (_, ran) = perform_run(&vault, base + Duration::days(2) + Duration::minutes(2), false, "auto").unwrap();
        assert!(ran);
        assert_eq!(backup_files(&folder, "_auto_").len(), 2);
    }

    #[test]
    fn failed_backup_records_error_and_keeps_last_success() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = vault_with_space(tmp.path());
        let folder = tmp.path().join("backups");
        fs::create_dir(&folder).unwrap();
        configure(
            &vault,
            &json!({"enabled": true, "folder": folder.to_string_lossy(), "frequency": "daily", "retention": 3}),
        )
        .unwrap();
        let base = Utc::now();
        let (first, _) = perform_run(&vault, base, false, "auto").unwrap();
        let last_success = first["lastSuccessAt"].clone();
        // Remove a pasta: a próxima execução falha e preserva o último sucesso.
        fs::remove_dir_all(&folder).unwrap();
        let (second, ran) = perform_run(&vault, base + Duration::days(2), false, "auto").unwrap();
        assert!(ran);
        assert_eq!(second["ok"], false);
        assert!(second["error"].as_str().unwrap().contains("pasta de backup"));
        assert_eq!(second["lastSuccessAt"], last_success);
        assert_eq!(second["lastAttemptAt"].as_str().is_some(), true);
    }

    #[test]
    fn manual_success_updates_indicator_and_silences_stale_alert() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = vault_with_space(tmp.path());
        assert!(backup_alert(&vault.root, true).is_some());
        assert!(backup_alert(&vault.root, false).is_none());
        let manual = tmp.path().join("familia.patrimonio");
        vault.backup(&manual).unwrap();
        record_manual_success(&vault.root, &manual);
        let status = status(&vault);
        assert_eq!(status["neverBackedUp"], false);
        assert_eq!(status["stale"], false);
        assert_eq!(status["lastKind"], "manual");
        assert!(backup_alert(&vault.root, true).is_none());
    }

    #[test]
    fn safety_backup_creates_pre_restore_copy_only_when_folder_is_configured() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = vault_with_space(tmp.path());
        assert_eq!(safety_backup(&vault).unwrap(), None);
        let folder = tmp.path().join("backups");
        fs::create_dir(&folder).unwrap();
        configure(
            &vault,
            &json!({"enabled": true, "folder": folder.to_string_lossy(), "frequency": "monthly", "retention": 2}),
        )
        .unwrap();
        let name = safety_backup(&vault).unwrap().unwrap();
        assert!(name.contains("_pre-restore_"));
        let files = backup_files(&folder, "_pre-restore_");
        assert_eq!(files.len(), 1);
        let preview =
            Vault::inspect_backup(&folder.join(name), "senha longa 123").unwrap();
        assert_eq!(preview["counts"]["accounts"], 1);
        // A cópia antes de migração usa sufixo próprio e também é inspecionável.
        let migration = safety_backup_before_migration(&vault).unwrap().unwrap();
        assert!(migration.contains("_pre-migration_"));
        assert_eq!(backup_files(&folder, "_pre-migration_").len(), 1);
        assert!(Vault::inspect_backup(&folder.join(migration), "senha longa 123").is_ok());
        // Histórico registra os dois tipos de cópia preventiva.
        let status = status(&vault);
        let kinds: Vec<&str> = status["history"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|entry| entry["kind"].as_str())
            .collect();
        assert!(kinds.contains(&"pre-restore"));
        assert!(kinds.contains(&"pre-migration"));
    }

    #[test]
    fn alert_message_mentions_date_and_works_with_persisted_state() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = vault_with_space(tmp.path());
        let alert = backup_alert(&vault.root, true).unwrap();
        assert_eq!(alert["kind"], "backup_missing");
        assert_eq!(alert["severity"], "warning");
        assert_eq!(alert["id"], "backup:missing:never");
        assert!(alert["message"].as_str().unwrap().contains("Nenhum backup"));
        assert_eq!(alert["entityKind"], "backup");
    }
}
