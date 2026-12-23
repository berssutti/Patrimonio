pub mod model;
pub mod pluggy;
pub mod provider;
pub mod store;
pub mod sync;

use crate::ai::keyring::KeyStore;
#[cfg(not(test))]
use crate::ai::keyring::ServiceOsKeyStore;
#[cfg(test)]
use crate::ai::keyring::MemoryKeyStore;
use crate::vault::Vault;
use model::*;
use pluggy::PluggyDirectProvider;
use provider::*;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use uuid::Uuid;
use zeroize::Zeroizing;

pub type SharedVault = Arc<Mutex<Vault>>;
type Result<T> = std::result::Result<T, String>;

const PLUGGY_CLIENT_ID_KEY: &str = "pluggy|client_id";
const PLUGGY_CLIENT_SECRET_KEY: &str = "pluggy|client_secret";
#[cfg(not(test))]
const PLUGGY_KEYSTORE_SERVICE: &str = "PatrimonioOpenFinance";

#[derive(Default)]
struct RuntimeState {
    gateway_token: Option<Zeroizing<String>>,
    pluggy_client_id: Option<Zeroizing<String>>,
    pluggy_client_secret: Option<Zeroizing<String>>,
    key_store_failed: bool,
    syncing: HashSet<String>,
    generation: u64,
}

/// Token do gateway, credenciais da Pluggy em memória e guardas de
/// sincronização vivem só em memória. Credenciais da Pluggy são persistidas
/// apenas no cofre do sistema operacional (quando disponível), nunca no
/// cofre SQLCipher, backup, logs ou overview.
#[derive(Clone)]
pub struct OpenFinanceRuntime {
    inner: Arc<Mutex<RuntimeState>>,
    key_store: Arc<dyn KeyStore>,
    pluggy_base_url: String,
}

impl Default for OpenFinanceRuntime {
    fn default() -> Self {
        #[cfg(test)]
        {
            Self::with_key_store(Arc::new(MemoryKeyStore::new()))
        }
        #[cfg(not(test))]
        {
            Self::with_key_store(Arc::new(ServiceOsKeyStore::new(PLUGGY_KEYSTORE_SERVICE)))
        }
    }
}

pub struct SyncGuard {
    runtime: OpenFinanceRuntime,
    connection_id: String,
}

impl Drop for SyncGuard {
    fn drop(&mut self) {
        if let Ok(mut state) = self.runtime.inner.lock() {
            state.syncing.remove(&self.connection_id);
        }
    }
}

impl OpenFinanceRuntime {
    pub fn with_key_store(key_store: Arc<dyn KeyStore>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(RuntimeState::default())),
            key_store,
            pluggy_base_url: pluggy::DEFAULT_PLUGGY_BASE_URL.to_string(),
        }
    }

    #[cfg(test)]
    pub fn with_pluggy_base_url(self, base_url: &str) -> Self {
        Self {
            pluggy_base_url: base_url.trim_end_matches('/').to_string(),
            ..self
        }
    }

    fn pluggy_base_url(&self) -> &str {
        &self.pluggy_base_url
    }

    pub fn clear(&self) {
        if let Ok(mut state) = self.inner.lock() {
            state.generation = state.generation.wrapping_add(1);
            state.gateway_token = None;
            state.pluggy_client_id = None;
            state.pluggy_client_secret = None;
            state.syncing.clear();
        }
    }
    fn generation(&self) -> u64 {
        self.inner.lock().map(|s| s.generation).unwrap_or(0)
    }
    pub fn has_token(&self) -> bool {
        self.inner
            .lock()
            .map(|s| s.gateway_token.is_some())
            .unwrap_or(false)
    }
    fn token(&self) -> Option<String> {
        self.inner
            .lock()
            .ok()
            .and_then(|s| s.gateway_token.as_ref().map(|t| t.to_string()))
    }
    fn set_token(&self, token: String) {
        if let Ok(mut state) = self.inner.lock() {
            state.gateway_token = Some(Zeroizing::new(token));
        }
    }

    /// Guarda as credenciais da Pluggy na memória e no cofre do SO. Se o
    /// cofre falhar, a sessão continua funcionando só com a memória e o
    /// overview sinaliza que a persistência está indisponível.
    pub(crate) fn set_pluggy_credentials(&self, client_id: &str, client_secret: &str) {
        if let Ok(mut state) = self.inner.lock() {
            state.pluggy_client_id = Some(Zeroizing::new(client_id.to_string()));
            state.pluggy_client_secret = Some(Zeroizing::new(client_secret.to_string()));
        }
        let id_result = self.key_store.set(PLUGGY_CLIENT_ID_KEY, client_id);
        let secret_result = self.key_store.set(PLUGGY_CLIENT_SECRET_KEY, client_secret);
        if id_result.is_err() || secret_result.is_err() {
            let _ = self.key_store.delete(PLUGGY_CLIENT_ID_KEY);
            let _ = self.key_store.delete(PLUGGY_CLIENT_SECRET_KEY);
            if let Ok(mut state) = self.inner.lock() {
                state.key_store_failed = true;
            }
        } else if let Ok(mut state) = self.inner.lock() {
            state.key_store_failed = false;
        }
    }

    pub(crate) fn clear_pluggy_credentials(&self) {
        if let Ok(mut state) = self.inner.lock() {
            state.pluggy_client_id = None;
            state.pluggy_client_secret = None;
        }
        let id_failed = self.key_store.delete(PLUGGY_CLIENT_ID_KEY).is_err();
        let secret_failed = self.key_store.delete(PLUGGY_CLIENT_SECRET_KEY).is_err();
        if let Ok(mut state) = self.inner.lock() {
            state.key_store_failed = id_failed || secret_failed;
        }
    }

    /// Memória da sessão primeiro; depois o cofre do SO (que sobrevive ao
    /// bloqueio — `clear()` limpa só a memória). Cofre indisponível ou
    /// credenciais incompletas resultam em `None`.
    pub(crate) fn pluggy_credentials(&self) -> Option<(Zeroizing<String>, Zeroizing<String>)> {
        if let Ok(state) = self.inner.lock() {
            if let (Some(id), Some(secret)) = (&state.pluggy_client_id, &state.pluggy_client_secret) {
                return Some((id.clone(), secret.clone()));
            }
        }
        let id = match self.key_store.get(PLUGGY_CLIENT_ID_KEY) {
            Ok(Some(value)) => value,
            Ok(None) => return None,
            Err(_) => {
                if let Ok(mut state) = self.inner.lock() {
                    state.key_store_failed = true;
                }
                return None;
            }
        };
        let secret = match self.key_store.get(PLUGGY_CLIENT_SECRET_KEY) {
            Ok(Some(value)) => value,
            Ok(None) => return None,
            Err(_) => {
                if let Ok(mut state) = self.inner.lock() {
                    state.key_store_failed = true;
                }
                return None;
            }
        };
        if let Ok(mut state) = self.inner.lock() {
            state.pluggy_client_id = Some(id.clone());
            state.pluggy_client_secret = Some(secret.clone());
        }
        Some((id, secret))
    }

    pub fn has_pluggy_credentials(&self) -> bool {
        self.pluggy_credentials().is_some()
    }

    fn pluggy_key_store_status(&self) -> Value {
        let failed = self
            .inner
            .lock()
            .map(|state| state.key_store_failed)
            .unwrap_or(false);
        let available = self.key_store.available() && !failed;
        let backend = if available {
            self.key_store.name()
        } else {
            "session-memory"
        };
        json!({
            "available": available,
            "backend": backend,
            "persistent": available && self.key_store.name() != "unavailable",
            "warning": if available {
                Value::Null
            } else {
                json!("Cofre do sistema operacional indisponível: as credenciais da Pluggy ficam apenas na memória desta sessão e serão pedidas de novo ao bloquear.")
            }
        })
    }
    #[cfg(test)]
    pub fn is_syncing(&self, connection_id: &str) -> bool {
        self.inner
            .lock()
            .map(|s| s.syncing.contains(connection_id))
            .unwrap_or(false)
    }

    fn syncing_ids(&self) -> std::collections::HashSet<String> {
        self.inner
            .lock()
            .map(|s| s.syncing.clone())
            .unwrap_or_default()
    }

    fn try_acquire_sync(&self, connection_id: &str) -> Option<SyncGuard> {
        let mut state = self.inner.lock().ok()?;
        if !state.syncing.insert(connection_id.to_string()) {
            return None;
        }
        Some(SyncGuard {
            runtime: self.clone(),
            connection_id: connection_id.to_string(),
        })
    }
}

fn vault_lock(vault: &SharedVault) -> Result<std::sync::MutexGuard<'_, Vault>> {
    vault
        .lock()
        .map_err(|_| "Reinicie o aplicativo para recuperar o cofre.".to_string())
}

fn overview_from_db(db: &Connection, runtime: &OpenFinanceRuntime) -> Result<Value> {
    let gateway_url = store::gateway_url(db)?;
    let has_pluggy_credentials = runtime.has_pluggy_credentials();
    let connections_rows = store::list_connections(db)?;
    let mut connections = Vec::new();
    for row in &connections_rows {
        connections.push(
            serde_json::to_value(store::connection_out(db, row)?)
                .map_err(|_| store::DB_ERR.to_string())?,
        );
    }
    Ok(json!({
        "settings": {
            "gatewayUrl": gateway_url,
            "hasGatewayToken": runtime.has_token(),
            "hasPluggyCredentials": has_pluggy_credentials,
            "pluggyKeyStore": runtime.pluggy_key_store_status(),
        },
        "providers": [
            {
                "id": "demo",
                "label": "Demonstração offline",
                "configured": true,
                "description": "Dados sintéticos locais, sem rede e sem credenciais.",
            },
            {
                "id": "gateway",
                "label": "Gateway Open Finance",
                "configured": !gateway_url.is_empty(),
                "description": "Serviço HTTP opcional que guarda as credenciais do agregador fora do aplicativo.",
            },
            {
                "id": "pluggy",
                "label": "Pluggy (conexão direta)",
                "configured": has_pluggy_credentials,
                "description": "Conexão direta com a Pluggy usando credenciais próprias guardadas no cofre do sistema operacional, sem gateway externo.",
            },
        ],
        "connections": connections,
        "runs": serde_json::to_value(store::list_runs(db)?).map_err(|_| store::DB_ERR.to_string())?,
        "reviews": serde_json::to_value(store::list_reviews(db)?).map_err(|_| store::DB_ERR.to_string())?,
    }))
}

pub fn overview(vault: &SharedVault, runtime: &OpenFinanceRuntime) -> Result<Value> {
    let guard = vault_lock(vault)?;
    guard.with_of_db(|db| {
        // Recuperação de syncs órfãos antes da expiração: uma conexão
        // `syncing` presa com consentimento vencido volta a `active` e em
        // seguida é marcada `reconnect_required` na mesma leitura.
        store::recover_stale_syncing(db, &runtime.syncing_ids())?;
        store::expire_overdue_consents(db)?;
        overview_from_db(db, runtime)
    })
}

fn origin_of(url: &str) -> Option<String> {
    reqwest::Url::parse(url)
        .ok()
        .map(|u| u.origin().ascii_serialization())
}

pub fn validate_gateway_url(url: &str) -> Result<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let parsed =
        reqwest::Url::parse(trimmed).map_err(|_| "URL do gateway inválida.".to_string())?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("A URL do gateway não deve conter credenciais.".into());
    }
    let host = parsed.host_str().unwrap_or("");
    if host.is_empty() {
        return Err("URL do gateway inválida.".into());
    }
    let allowed = match parsed.scheme() {
        "https" => true,
        "http" => matches!(host, "localhost" | "127.0.0.1" | "::1"),
        _ => false,
    };
    if !allowed {
        return Err("Use uma URL https:// do gateway (http:// apenas em localhost).".into());
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

pub fn configure_gateway(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
    gateway_url: &str,
    access_token: Option<String>,
) -> Result<Value> {
    let validated = validate_gateway_url(gateway_url)?;
    let token = match &access_token {
        Some(value) if !value.trim().is_empty() => {
            let token = value.trim();
            if token.len() > 4096 || token.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return Err("Token do gateway inválido.".into());
            }
            Some(token.to_string())
        }
        _ => None,
    };
    let previous_url = {
        let guard = vault_lock(vault)?;
        guard.with_of_db(store::gateway_url)?
    };
    // Mudança de origem (ou remoção da URL) descarta o token anterior da sessão.
    if validated.is_empty() || origin_of(&previous_url) != origin_of(&validated) {
        runtime.clear_token_only();
    }
    {
        let guard = vault_lock(vault)?;
        guard.with_of_db(|db| store::set_gateway_url(db, &validated))?;
    }
    if let Some(token) = token {
        runtime.set_token(token);
    }
    overview(vault, runtime)
}

pub fn clear_gateway_token(vault: &SharedVault, runtime: &OpenFinanceRuntime) -> Result<Value> {
    runtime.clear_token_only();
    overview(vault, runtime)
}

impl OpenFinanceRuntime {
    fn clear_token_only(&self) {
        if let Ok(mut state) = self.inner.lock() {
            state.gateway_token = None;
        }
    }
}

fn validate_pluggy_field(name: &str, value: &str) -> Result<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(format!("Informe o {name} da Pluggy."));
    }
    if trimmed.len() > 1024
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(format!("{name} da Pluggy inválido."));
    }
    Ok(trimmed.to_string())
}

pub fn configure_pluggy(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
    client_id: Option<String>,
    client_secret: Option<String>,
) -> Result<Value> {
    let provided_id = match client_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => Some(validate_pluggy_field("Client ID", value)?),
        None => None,
    };
    let provided_secret = match client_secret
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => Some(validate_pluggy_field("Client Secret", value)?),
        None => None,
    };
    if provided_id.is_none() && provided_secret.is_none() {
        return Err("Informe o Client ID e o Client Secret da Pluggy.".into());
    }
    let existing = runtime.pluggy_credentials();
    let effective_id = provided_id
        .or_else(|| existing.as_ref().map(|(id, _)| id.as_str().to_string()));
    let effective_secret = provided_secret
        .or_else(|| existing.as_ref().map(|(_, secret)| secret.as_str().to_string()));
    let (Some(id), Some(secret)) = (effective_id, effective_secret) else {
        return Err("Informe o Client ID e o Client Secret da Pluggy.".into());
    };
    runtime.set_pluggy_credentials(&id, &secret);
    overview(vault, runtime)
}

pub fn clear_pluggy_credentials(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
) -> Result<Value> {
    runtime.clear_pluggy_credentials();
    overview(vault, runtime)
}

pub fn test_pluggy(runtime: &OpenFinanceRuntime) -> Result<Value> {
    let provider = pluggy_provider(runtime)?;
    provider.test_connection().map_err(|e| e.user_message())?;
    Ok(json!({"ok": true}))
}

fn pluggy_provider(runtime: &OpenFinanceRuntime) -> Result<PluggyDirectProvider> {
    let (client_id, client_secret) = runtime.pluggy_credentials().ok_or_else(|| {
        "Configure o Client ID e o Client Secret da Pluggy antes de usar a conexão direta.".to_string()
    })?;
    PluggyDirectProvider::new(
        runtime.pluggy_base_url(),
        client_id.as_str(),
        client_secret.as_str(),
    )
    .map_err(|e| e.user_message())
}

fn gateway_config(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
) -> Result<(String, Option<String>)> {
    let url = {
        let guard = vault_lock(vault)?;
        guard.with_of_db(store::gateway_url)?
    };
    Ok((url, runtime.token()))
}

pub fn catalog(vault: &SharedVault, runtime: &OpenFinanceRuntime, provider: &str) -> Result<Value> {
    let institutions = match provider {
        "demo" => DemoProvider::institutions(),
        "gateway" => {
            let (url, token) = gateway_config(vault, runtime)?;
            if url.is_empty() {
                return Err("Configure a URL do gateway antes de consultar o catálogo.".into());
            }
            let provider = GatewayProvider::new(&url, token.as_deref());
            provider.catalog().map_err(|e| e.user_message())?
        }
        "pluggy" => pluggy_provider(runtime)?
            .catalog()
            .map_err(|e| e.user_message())?,
        other => return Err(format!("Provedor Open Finance desconhecido: {other}")),
    };
    Ok(json!({
        "provider": provider,
        "institutions": serde_json::to_value(institutions).unwrap_or(Value::Null),
    }))
}

fn validate_permissions(permissions: &[String]) -> Result<Vec<String>> {
    if permissions.is_empty() {
        return Err("Selecione ao menos uma permissão para a conexão.".into());
    }
    let mut out: Vec<String> = Vec::new();
    for permission in permissions {
        if !PERMISSIONS.contains(&permission.as_str()) {
            return Err(format!("Permissão Open Finance inválida: {permission}"));
        }
        if !out.contains(permission) {
            out.push(permission.clone());
        }
    }
    Ok(out)
}

fn connection_ref(
    row: &store::ConnectionRow,
    consent_permissions: &[String],
) -> ProviderConnectionRef {
    ProviderConnectionRef {
        local_id: row.id.clone(),
        provider_connection_id: row.provider_connection_id.clone(),
        institution_id: row.institution_id.clone(),
        permissions: consent_permissions.to_vec(),
    }
}

fn connection_payload(
    vault: &SharedVault,
    _runtime: &OpenFinanceRuntime,
    connection_id: &str,
) -> Result<Value> {
    let guard = vault_lock(vault)?;
    guard.with_of_db(|db| {
        let row = store::load_connection(db, connection_id)?;
        serde_json::to_value(store::connection_out(db, &row)?)
            .map_err(|_| store::DB_ERR.to_string())
    })
}

/// Nome legível informado pela UI (catálogo) para exibição antes do
/// primeiro sync: colapsa espaços/controles, apara e limita a 120 caracteres.
fn sanitize_institution_name(value: Option<&str>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    let cleaned: String = value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .chars()
        .take(120)
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
pub fn connect(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
    provider: &str,
    institution_id: &str,
    permissions: Vec<String>,
) -> Result<Value> {
    connect_with_name(vault, runtime, provider, institution_id, permissions, None)
}

pub fn connect_with_name(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
    provider: &str,
    institution_id: &str,
    permissions: Vec<String>,
    institution_name: Option<&str>,
) -> Result<Value> {
    let permissions = validate_permissions(&permissions)?;
    if institution_id.trim().is_empty() {
        return Err("Instituição ausente.".into());
    }
    let provided_name = sanitize_institution_name(institution_name);
    let institution_name = match provider {
        "demo" => DemoProvider::institutions()
            .into_iter()
            .find(|i| i.id == institution_id)
            .map(|i| i.name)
            .ok_or_else(|| "Instituição não encontrada no catálogo de demonstração.".to_string())?,
        "gateway" | "pluggy" => {
            if provided_name.is_empty() {
                institution_id.to_string()
            } else {
                provided_name
            }
        }
        other => return Err(format!("Provedor Open Finance desconhecido: {other}")),
    };
    // Rede (gateway/Pluggy) fora do lock do cofre.
    let created = match provider {
        "demo" => DemoProvider.create_connection(institution_id, &permissions),
        "gateway" => {
            let (url, token) = gateway_config(vault, runtime)?;
            if url.is_empty() {
                return Err("Configure a URL do gateway antes de conectar.".into());
            }
            GatewayProvider::new(&url, token.as_deref())
                .create_connection(institution_id, &permissions)
        }
        "pluggy" => pluggy_provider(runtime)?
            .create_connection(institution_id, &permissions),
        _ => unreachable!(),
    }
    .map_err(|e| e.user_message())?;

    let now = now_rfc3339();
    let (status, consent_status, granted, expires) = if provider == "demo" {
        (
            "active",
            "active",
            Some(now.clone()),
            Some(add_days_rfc3339_from_now(90)),
        )
    } else {
        ("pending_authorization", "pending", None, None)
    };
    let connection_id = {
        let mut guard = vault_lock(vault)?;
        guard.open_finance_transaction(|db, _doc| {
            let provider_connection_id = if created.provider_connection_id.trim().is_empty() {
                None
            } else {
                Some(created.provider_connection_id.as_str())
            };
            store::insert_connection(
                db,
                provider,
                provider_connection_id,
                institution_id,
                &institution_name,
                status,
                created.authorization_url.as_deref(),
                consent_status,
                granted.as_deref(),
                expires.as_deref(),
                &permissions,
            )
        })?
    };
    let connection = connection_payload(vault, runtime, &connection_id)?;
    Ok(json!({
        "connection": connection,
        "authorizationUrl": created.authorization_url,
    }))
}

pub fn reconnect(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
    connection_id: &str,
) -> Result<Value> {
    let (row, _consent) = {
        let guard = vault_lock(vault)?;
        guard.with_of_db(|db| {
            let row = store::load_connection(db, connection_id)?;
            let consent = store::load_consent(db, connection_id)?;
            Ok((row, consent))
        })?
    };
    let permissions = {
        let guard = vault_lock(vault)?;
        guard.with_of_db(|db| {
            Ok(store::load_consent(db, connection_id)?
                .map(|c| c.permissions)
                .unwrap_or_else(|| PERMISSIONS.iter().map(|p| p.to_string()).collect()))
        })?
    };
    let reference = connection_ref(&row, &permissions);
    let created = match row.provider.as_str() {
        "demo" => DemoProvider.reconnect(&reference),
        "gateway" => {
            let (url, token) = gateway_config(vault, runtime)?;
            GatewayProvider::new(&url, token.as_deref()).reconnect(&reference)
        }
        "pluggy" => {
            let provider = pluggy_provider(runtime)?;
            let clear_item = row.status == "revoked"
                || row
                    .provider_connection_id
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or("")
                    .is_empty();
            let reference = if clear_item {
                let mut guard = vault_lock(vault)?;
                guard.open_finance_transaction(|db, _doc| {
                    store::set_provider_connection_id(db, connection_id, None)
                })?;
                ProviderConnectionRef {
                    provider_connection_id: None,
                    ..reference
                }
            } else {
                reference
            };
            provider.reconnect(&reference)
        }
        other => return Err(format!("Provedor Open Finance desconhecido: {other}")),
    }
    .map_err(|e| e.user_message())?;

    let authorization_url = created.authorization_url.clone();
    {
        let mut guard = vault_lock(vault)?;
        guard.open_finance_transaction(|db, _doc| {
            if row.provider == "demo" {
                let now = now_rfc3339();
                let expires = add_days_rfc3339_from_now(90);
                store::update_consent(
                    db,
                    connection_id,
                    Some("active"),
                    Some(Some(now.as_str())),
                    Some(Some(expires.as_str())),
                    Some(None),
                )?;
                store::update_connection_fields(
                    db,
                    connection_id,
                    Some("active"),
                    Some(None),
                    Some(None),
                    None,
                    Some(None),
                    Some(0),
                    Some(None),
                    Some(None),
                    None,
                )?;
            } else {
                store::update_consent(db, connection_id, Some("pending"), None, None, None)?;
                store::update_connection_fields(
                    db,
                    connection_id,
                    Some("pending_authorization"),
                    Some(Some("reconnect")),
                    Some(created.authorization_url.as_deref()),
                    None,
                    Some(None),
                    Some(0),
                    Some(None),
                    Some(None),
                    None,
                )?;
            }
            Ok(())
        })?;
    }
    let connection = connection_payload(vault, runtime, connection_id)?;
    Ok(json!({
        "connection": connection,
        "authorizationUrl": authorization_url,
    }))
}

/// Gera um Connect Token novo para o assistente Pluggy (válido por ~30 min)
/// sem persistir o token no cofre/banco. Para reconexão com item existente o
/// token é de atualização (itemId); se o item não existir mais na Pluggy,
/// limpa o vínculo e cria uma nova autorização.
pub fn pluggy_authorization(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
    connection_id: &str,
) -> Result<Value> {
    let (row, consent) = {
        let guard = vault_lock(vault)?;
        guard.with_of_db(|db| {
            let row = store::load_connection(db, connection_id)?;
            let consent = store::load_consent(db, connection_id)?;
            Ok((row, consent))
        })?
    };
    if row.provider != "pluggy" {
        return Err("Esta conexão não usa a conexão direta com a Pluggy.".into());
    }
    let provider = pluggy_provider(runtime)?;
    let permissions = consent
        .map(|c| c.permissions)
        .unwrap_or_else(|| PERMISSIONS.iter().map(|p| p.to_string()).collect());
    let (connector_name, is_sandbox) = provider
        .connector_info(&row.institution_id)
        .map_err(|e| e.user_message())?;
    let mut expected_item_id = row
        .provider_connection_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let mut token: Option<String> = None;
    if let Some(item_id) = expected_item_id.as_deref() {
        match provider.create_connect_token(Some(item_id), &permissions) {
            Ok(value) => token = Some(value),
            Err(error) if error.kind == ProviderErrorKind::NotFound => {
                let mut guard = vault_lock(vault)?;
                guard.open_finance_transaction(|db, _doc| {
                    store::set_provider_connection_id(db, connection_id, None)
                })?;
                expected_item_id = None;
            }
            Err(error) => return Err(error.user_message()),
        }
    }
    let connect_token = match token {
        Some(value) => value,
        None => provider
            .create_connect_token(None, &permissions)
            .map_err(|e| e.user_message())?,
    };
    let institution_name = if connector_name.trim().is_empty() {
        row.institution_name.clone()
    } else {
        connector_name
    };
    Ok(json!({
        "connectToken": connect_token,
        "includeSandbox": is_sandbox,
        "institutionName": institution_name,
        "update": expected_item_id.is_some(),
    }))
}

/// Conclui a autorização iniciada no assistente Pluggy: valida que o item
/// pertence ao conector da conexão (e ao item esperado numa reconexão),
/// exige status válido na Pluggy e ativa conexão/consentimento.
pub fn complete_pluggy_connection(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
    connection_id: &str,
    item_id: &str,
) -> Result<Value> {
    let item_id = item_id.trim();
    if item_id.is_empty()
        || item_id.len() > 256
        || item_id
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("Identificador do item Pluggy inválido.".into());
    }
    let row = {
        let guard = vault_lock(vault)?;
        guard.with_of_db(|db| store::load_connection(db, connection_id))?
    };
    if row.provider != "pluggy" {
        return Err("Esta conexão não usa a conexão direta com a Pluggy.".into());
    }
    let provider = pluggy_provider(runtime)?;
    let item = provider
        .get_item_info(item_id)
        .map_err(|e| e.user_message())?;
    if let Some(connector_id) = &item.connector_id {
        if connector_id.trim() != row.institution_id.trim() {
            return Err("O item autorizado pertence a outra instituição.".into());
        }
    }
    if let Some(expected) = row
        .provider_connection_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if expected != item_id {
            return Err("O item autorizado não corresponde a esta conexão.".into());
        }
    }
    let status = item.status.trim().to_ascii_uppercase();
    let execution = item.execution_status.trim().to_ascii_uppercase();
    let valid_status = matches!(
        status.as_str(),
        "UPDATED" | "UPDATING" | "WAITING_USER_INPUT" | "WAITING_USER_ACTION"
    );
    if !valid_status {
        let message = if execution == "USER_AUTHORIZATION_EXPIRED" {
            "O consentimento expirou antes de concluir a autorização. Reconecte a instituição."
        } else if execution == "USER_AUTHORIZATION_REVOKED" {
            "A autorização foi revogada antes de concluir. Reconecte a instituição."
        } else if status == "LOGIN_ERROR"
            || matches!(
                execution.as_str(),
                "INVALID_CREDENTIALS_MFA" | "USER_INPUT_TIMEOUT" | "ACCOUNT_NEEDS_ACTION"
            )
        {
            "Não foi possível concluir o login na instituição. Reconecte a instituição."
        } else {
            "A autorização ainda não foi concluída no provedor. Aguarde e verifique novamente."
        };
        return Err(message.into());
    }
    let waiting_reason = if status == "WAITING_USER_INPUT" {
        Some("waiting_user_input")
    } else if status == "WAITING_USER_ACTION" {
        Some("waiting_user_action")
    } else {
        None
    };
    let now = now_rfc3339();
    let consent_expires = item
        .consent_expires_at
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| add_days_rfc3339_from_now(90));
    let institution_name = item
        .connector_name
        .clone()
        .map(|name| sanitize_institution_name(Some(&name)))
        .filter(|name| !name.is_empty());
    {
        let mut guard = vault_lock(vault)?;
        guard.open_finance_transaction(|db, _doc| {
            store::set_provider_connection_id(db, connection_id, Some(item_id))?;
            store::update_consent(
                db,
                connection_id,
                Some("active"),
                Some(Some(now.as_str())),
                Some(Some(consent_expires.as_str())),
                Some(None),
            )?;
            store::update_connection_fields(
                db,
                connection_id,
                Some("active"),
                Some(waiting_reason),
                Some(None),
                None,
                Some(None),
                Some(0),
                Some(None),
                Some(None),
                institution_name.as_deref(),
            )?;
            Ok(())
        })?;
    }
    let connection = connection_payload(vault, runtime, connection_id)?;
    Ok(json!({"connection": connection, "changed": true}))
}

pub fn revoke(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
    connection_id: &str,
) -> Result<Value> {
    let row = {
        let guard = vault_lock(vault)?;
        guard.with_of_db(|db| store::load_connection(db, connection_id))?
    };
    let permissions = {
        let guard = vault_lock(vault)?;
        guard.with_of_db(|db| {
            Ok(store::load_consent(db, connection_id)?
                .map(|c| c.permissions)
                .unwrap_or_default())
        })?
    };
    // Revoga localmente primeiro; o provedor é avisado em seguida (best effort).
    {
        let mut guard = vault_lock(vault)?;
        guard.open_finance_transaction(|db, _doc| {
            let now = now_rfc3339();
            store::update_consent(
                db,
                connection_id,
                Some("revoked"),
                None,
                None,
                Some(Some(now.as_str())),
            )?;
            store::update_connection_fields(
                db,
                connection_id,
                Some("revoked"),
                Some(None),
                Some(None),
                None,
                Some(None),
                None,
                Some(None),
                Some(None),
                None,
            )?;
            Ok(())
        })?;
    }
    if row.provider == "gateway" {
        if let Ok((url, token)) = gateway_config(vault, runtime) {
            let reference = connection_ref(&row, &permissions);
            let _ = GatewayProvider::new(&url, token.as_deref()).revoke(&reference);
        }
    } else if row.provider == "pluggy" {
        if let Ok(provider) = pluggy_provider(runtime) {
            let reference = connection_ref(&row, &permissions);
            let _ = provider.revoke(&reference);
        }
    } else if row.provider == "demo" {
        let reference = connection_ref(&row, &permissions);
        let _ = DemoProvider.revoke(&reference);
    }
    overview(vault, runtime)
}

pub fn authorization_status(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
    connection_id: &str,
) -> Result<Value> {
    let (row, consent_before) = {
        let guard = vault_lock(vault)?;
        guard.with_of_db(|db| {
            let row = store::load_connection(db, connection_id)?;
            let consent = store::load_consent(db, connection_id)?;
            Ok((row, consent))
        })?
    };
    let before_status = row.status.clone();
    let before_consent = consent_before
        .as_ref()
        .map(|c| c.status.clone())
        .unwrap_or_default();

    if row.provider == "demo" {
        // Idempotente: confirma o estado ativo já conhecido localmente.
        let connection = connection_payload(vault, runtime, connection_id)?;
        return Ok(json!({"connection": connection, "changed": false}));
    }
    let permissions = consent_before
        .as_ref()
        .map(|c| c.permissions.clone())
        .unwrap_or_default();
    let reference = connection_ref(&row, &permissions);
    let status = match row.provider.as_str() {
        "gateway" => {
            let (url, token) = gateway_config(vault, runtime)?;
            GatewayProvider::new(&url, token.as_deref()).authorization_status(&reference)
        }
        "pluggy" => pluggy_provider(runtime)?.authorization_status(&reference),
        other => {
            return Err(format!(
                "Provedor Open Finance desconhecido: {other}"
            ))
        }
    }
    .map_err(|e| e.user_message())?;

    let mut guard = vault_lock(vault)?;
    guard.open_finance_transaction(|db, _doc| {
        match status.status.as_str() {
            "active" => {
                let now = now_rfc3339();
                let expires = status
                    .expires_at
                    .clone()
                    .or_else(|| consent_before.as_ref().and_then(|c| c.expires_at.clone()))
                    .unwrap_or_else(|| add_days_rfc3339_from_now(90));
                store::update_consent(
                    db,
                    connection_id,
                    Some("active"),
                    Some(Some(now.as_str())),
                    Some(Some(expires.as_str())),
                    Some(None),
                )?;
                store::update_connection_fields(
                    db,
                    connection_id,
                    Some("active"),
                    Some(status.reason.as_deref()),
                    Some(status.authorization_url.as_deref()),
                    None,
                    Some(None),
                    Some(0),
                    Some(None),
                    Some(None),
                    None,
                )?;
            }
            "pending_authorization" => {
                store::update_connection_fields(
                    db,
                    connection_id,
                    Some("pending_authorization"),
                    Some(status.reason.as_deref()),
                    Some(status.authorization_url.as_deref()),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                )?;
            }
            "reconnect_required" => {
                store::update_connection_fields(
                    db,
                    connection_id,
                    Some("reconnect_required"),
                    Some(status.reason.as_deref()),
                    Some(status.authorization_url.as_deref()),
                    None,
                    Some(None),
                    None,
                    Some(Some("RECONNECT_REQUIRED")),
                    Some(
                        status
                            .reason
                            .as_deref()
                            .map(|s| sync::truncate(s, 500))
                            .as_deref(),
                    ),
                    None,
                )?;
            }
            "revoked" => {
                let now = now_rfc3339();
                store::update_consent(
                    db,
                    connection_id,
                    Some("revoked"),
                    None,
                    None,
                    Some(Some(now.as_str())),
                )?;
                store::update_connection_fields(
                    db,
                    connection_id,
                    Some("revoked"),
                    Some(status.reason.as_deref()),
                    Some(None),
                    None,
                    Some(None),
                    None,
                    Some(Some("REVOKED")),
                    Some(
                        status
                            .reason
                            .as_deref()
                            .map(|s| sync::truncate(s, 500))
                            .as_deref(),
                    ),
                    None,
                )?;
            }
            other => {
                return Err(format!(
                    "Estado de autorização desconhecido no provedor: {other}"
                ));
            }
        }
        Ok(())
    })?;
    drop(guard);
    let connection = connection_payload(vault, runtime, connection_id)?;
    let after_consent = connection["consent"]["status"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let changed = connection["status"].as_str() != Some(before_status.as_str())
        || after_consent != before_consent;
    Ok(json!({"connection": connection, "changed": changed}))
}

pub fn set_sync_policy(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
    connection_id: &str,
    auto_sync_enabled: bool,
    sync_interval_hours: Option<i64>,
) -> Result<Value> {
    let hours = sync_interval_hours.unwrap_or(24);
    if !matches!(hours, 6 | 12 | 24) {
        return Err("O intervalo de sincronização deve ser 6, 12 ou 24 horas.".into());
    }
    {
        let mut guard = vault_lock(vault)?;
        guard.open_finance_transaction(|db, _doc| {
            // Valida existência da conexão antes de gravar a política.
            store::load_connection(db, connection_id)?;
            store::set_sync_policy(db, connection_id, auto_sync_enabled, hours)
        })?;
    }
    overview(vault, runtime)
}

pub fn review_resolve(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
    review_id: &str,
    decision: &str,
) -> Result<Value> {
    if !matches!(decision, "approve" | "reject") {
        return Err("A decisão deve ser 'approve' ou 'reject'.".into());
    }
    {
        let mut guard = vault_lock(vault)?;
        guard.open_finance_transaction(|db, doc| {
            let review = store::load_review(db, review_id)?;
            if review.status != "pending" {
                return Err("Esta revisão já foi resolvida.".into());
            }
            if decision == "approve" {
                approve_review(db, doc, &review)?;
                store::resolve_review_row(db, review_id, "approved")?;
            } else {
                reject_review(db, doc, &review)?;
                store::resolve_review_row(db, review_id, "rejected")?;
            }
            Ok(())
        })?;
    }
    overview(vault, runtime)
}

fn local_direction(kind: &str) -> &'static str {
    match kind {
        "income" | "refund" | "investment_redemption" => "credit",
        _ => "debit",
    }
}

fn approve_review(db: &Connection, doc: &mut Value, review: &store::ReviewRow) -> Result<()> {
    match review.kind.as_str() {
        "transaction_changed" => {
            let local_id = review.local_id.clone().ok_or("Lançamento local ausente.")?;
            let current = doc["transactions"]
                .as_array()
                .ok_or("Coleção de lançamentos inválida.")?
                .iter()
                .find(|t| t["id"].as_str() == Some(local_id.as_str()))
                .cloned()
                .ok_or("Lançamento local não encontrado; ele pode ter sido excluído.")?;
            if !current["reconciliationId"].is_null() {
                return Err(
                    "O lançamento já foi conciliado e não pode ser alterado por esta revisão."
                        .into(),
                );
            }
            if current["status"].as_str() == Some("cancelled") {
                return Err(
                    "O lançamento local está cancelado e não pode ser alterado por esta revisão."
                        .into(),
                );
            }
            // Incompatível se o usuário editou campos centrais após a importação.
            let before = &review.before;
            let same_as_before = current["amount"].as_i64() == before["amount"].as_i64()
                && current["date"].as_str() == before["date"].as_str()
                && current["description"].as_str() == before["description"].as_str()
                && local_direction(current["kind"].as_str().unwrap_or(""))
                    == before["direction"].as_str().unwrap_or("");
            if !same_as_before {
                return Err("O lançamento local foi alterado após a importação. Desfaça a alteração ou rejeite a revisão.".into());
            }
            let after = &review.after;
            let amount = after["amount"]
                .as_i64()
                .filter(|n| *n > 0)
                .ok_or("Valor da revisão inválido.")?;
            let date = after["date"]
                .as_str()
                .ok_or("Data da revisão inválida.")?
                .to_string();
            let description = after["description"].as_str().unwrap_or("").to_string();
            let direction = after["direction"].as_str().unwrap_or("debit");
            let mut item = current.clone();
            item["amount"] = json!(amount);
            item["date"] = json!(date);
            item["description"] = json!(description);
            item["kind"] = json!(if direction == "credit" {
                "income"
            } else {
                "expense"
            });
            crate::domain::execute(
                doc,
                json!({"type": "put", "collection": "transactions", "item": item}),
            )?;
            // Atualiza o snapshot externo somente após aplicar localmente.
            let snapshot_tx: Option<ExtTransaction> = review
                .after_snapshot
                .as_ref()
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            if let (Some(tx), Some(fp)) = (&snapshot_tx, &review.fingerprint_after) {
                store::update_external_tx_seen(
                    db,
                    &review.connection_id,
                    &review.external_id,
                    Some(fp),
                    Some(tx),
                    None,
                    Some("imported"),
                    None,
                )?;
            }
            Ok(())
        }
        "loan_changed" => {
            let local_id = review.local_id.clone().ok_or("Operação de crédito local ausente.")?;
            let ext: ExtLoan = review
                .after_snapshot
                .as_ref()
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .ok_or("Snapshot da operação de crédito inválido.")?;
            sync::apply_approved_loan_change(
                db,
                doc,
                &review.connection_id,
                &review.external_id,
                &local_id,
                &ext,
            )
        }
        "transaction_missing" => {
            let local_id = review.local_id.clone().ok_or("Lançamento local ausente.")?;
            crate::domain::execute(
                doc,
                json!({"type": "delete", "collection": "transactions", "id": local_id}),
            )?;
            store::update_external_tx_seen(
                db,
                &review.connection_id,
                &review.external_id,
                None,
                None,
                None,
                Some("missing"),
                None,
            )?;
            Ok(())
        }
        other => Err(format!("Tipo de revisão desconhecido: {other}")),
    }
}

fn reject_review(db: &Connection, _doc: &mut Value, review: &store::ReviewRow) -> Result<()> {
    if review.kind == "loan_changed" {
        // Mantém o registro local e reconhece os termos do provedor como
        // vistos: a próxima sincronização não recria a mesma revisão.
        if let (Some(local_id), Some(snapshot)) = (&review.local_id, &review.after_snapshot) {
            store::upsert_link(
                db,
                &review.connection_id,
                "loan",
                &review.external_id,
                local_id,
                Some(snapshot),
            )?;
        }
        return Ok(());
    }
    if review.kind == "transaction_changed" {
        let snapshot_tx: Option<ExtTransaction> = review
            .after_snapshot
            .as_ref()
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        if let (Some(tx), Some(fp)) = (&snapshot_tx, &review.fingerprint_after) {
            // Mantém o dado local e reconhece o valor do provedor: a próxima
            // sincronização não recria a mesma revisão.
            store::update_external_tx_seen(
                db,
                &review.connection_id,
                &review.external_id,
                Some(fp),
                Some(tx),
                None,
                Some("imported"),
                None,
            )?;
        }
    }
    Ok(())
}

pub fn sync(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
    connection_id: &str,
    force: bool,
    trigger: Option<&str>,
) -> Result<Value> {
    let trigger = match trigger.unwrap_or("manual") {
        "manual" | "auto" | "retry" => trigger.unwrap_or("manual"),
        other => return Err(format!("Gatilho de sincronização inválido: {other}")),
    };
    let provider: Box<dyn FinancialProvider> = {
        let row_provider = {
            let guard = vault_lock(vault)?;
            guard.with_of_db(|db| Ok(store::load_connection(db, connection_id)?.provider))?
        };
        match row_provider.as_str() {
            "demo" => Box::new(DemoProvider),
            "gateway" => {
                let (url, token) = gateway_config(vault, runtime)?;
                Box::new(GatewayProvider::new(&url, token.as_deref()))
            }
            "pluggy" => Box::new(pluggy_provider(runtime)?),
            other => return Err(format!("Provedor Open Finance desconhecido: {other}")),
        }
    };
    sync_with_provider(
        vault,
        runtime,
        connection_id,
        force,
        trigger,
        provider.as_ref(),
    )
}

fn sync_with_provider(
    vault: &SharedVault,
    runtime: &OpenFinanceRuntime,
    connection_id: &str,
    force: bool,
    trigger: &str,
    provider: &dyn FinancialProvider,
) -> Result<Value> {
    let Some(_guard) = runtime.try_acquire_sync(connection_id) else {
        return Err("Já há uma sincronização em andamento para esta conexão.".into());
    };
    let generation = runtime.generation();
    let started_at = now_rfc3339();
    let started = Instant::now();

    // Fase 1 (lock curto): validações, expiração de consentimento e leitura
    // da referência do provedor. Nenhuma rede acontece aqui.
    enum Preflight {
        Proceed(ProviderConnectionRef, u64),
        Refuse(String),
    }
    let preflight: Preflight = {
        let mut guard = vault_lock(vault)?;
        guard.open_finance_transaction(|db, _doc| {
            let row = store::load_connection(db, connection_id)?;
            let consent = store::load_consent(db, connection_id)?;
            let refuse = |db: &Connection, message: &str| -> Result<Preflight> {
                store::insert_run(
                    db,
                    None,
                    connection_id,
                    trigger,
                    "blocked",
                    &started_at,
                    Some(&now_rfc3339()),
                    Some(started.elapsed().as_millis() as i64),
                    &RunCounts::default(),
                    Some("SYNC_BLOCKED"),
                    Some(message),
                )?;
                Ok(Preflight::Refuse(message.to_string()))
            };
            match row.status.as_str() {
                "pending_authorization" => {
                    return refuse(db, "Conclua a autorização da conexão antes de sincronizar.");
                }
                "reconnect_required" => {
                    return refuse(
                        db,
                        "A conexão precisa de reconexão antes de sincronizar. Use Reconectar.",
                    );
                }
                "revoked" => {
                    return refuse(
                        db,
                        "O consentimento foi revogado. Reconecte para sincronizar novamente.",
                    );
                }
                "active" | "error" | "syncing" => {}
                other => {
                    return refuse(
                        db,
                        &format!("Estado de conexão inválido para sincronizar: {other}"),
                    );
                }
            }
            if let Some(consent) = &consent {
                if consent.status == "revoked" {
                    return refuse(db, "O consentimento foi revogado.");
                }
                if consent.status == "expired" {
                    return refuse(
                        db,
                        "O consentimento expirou. Reconecte para renovar o acesso.",
                    );
                }
                if consent.status == "active" {
                    if let Some(expires) = &consent.expires_at {
                        if let Some(exp_of) = parse_rfc3339(expires) {
                            if exp_of <= chrono::Utc::now() {
                                store::update_consent(
                                    db,
                                    connection_id,
                                    Some("expired"),
                                    None,
                                    None,
                                    None,
                                )?;
                                store::update_connection_fields(
                                    db,
                                    connection_id,
                                    Some("reconnect_required"),
                                    Some(Some("consent_expired")),
                                    None,
                                    None,
                                    Some(None),
                                    None,
                                    Some(Some("CONSENT_EXPIRED")),
                                    Some(Some("O consentimento expirou.")),
                                    None,
                                )?;
                                return refuse(
                                    db,
                                    "O consentimento expirou. Reconecte para renovar o acesso.",
                                );
                            }
                        }
                    }
                } else if consent.status == "pending" && row.status != "pending_authorization" {
                    return refuse(db, "O consentimento ainda está pendente de autorização.");
                }
            }
            if row.status == "error" && !force {
                if let Some(next) = &row.next_retry_at {
                    if let Some(next_of) = parse_rfc3339(next) {
                        if next_of > chrono::Utc::now() {
                            return refuse(
                                db,
                                "Aguarde o tempo de espera ou use Tentar novamente.",
                            );
                        }
                    }
                }
            }
            let sequence = store::count_successful_runs(db, connection_id)? as u64;
            let permissions = consent
                .map(|c| c.permissions)
                .unwrap_or_else(|| PERMISSIONS.iter().map(|p| p.to_string()).collect());
            store::update_connection_fields(
                db,
                connection_id,
                Some("syncing"),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            )?;
            Ok(Preflight::Proceed(
                connection_ref(&row, &permissions),
                sequence,
            ))
        })?
    };

    let reference = match preflight {
        Preflight::Refuse(message) => return Err(message),
        Preflight::Proceed(reference, _sequence) => reference,
    };
    let sequence = {
        let guard = vault_lock(vault)?;
        guard.with_of_db(|db| store::count_successful_runs(db, connection_id))? as u64
    };
    let _ = sequence;

    // Fase 2: rede fora do lock do cofre.
    let snapshot_result = provider.sync_snapshot(&reference, sequence);
    if runtime.generation() != generation {
        return Err("Sincronização cancelada porque o espaço foi bloqueado ou restaurado.".into());
    }
    match snapshot_result {
        Err(error) => {
            record_failure(vault, connection_id, trigger, &started_at, started, &error)?;
            Err(error.user_message())
        }
        Ok(snapshot) => {
            let run_id = Uuid::new_v4().to_string();
            let finished_at = now_rfc3339();
            let duration_ms = started.elapsed().as_millis() as i64;
            let apply_result: Result<RunCounts> = {
                let mut guard = vault_lock(vault)?;
                guard.open_finance_transaction(|db, doc| {
                    let row = store::load_connection(db, connection_id)?;
                    if row.status == "revoked" || row.status == "reconnect_required" {
                        return Err(format!(
                            "{}apply: conexão interrompida durante a sincronização.",
                            sync::BLOCKED_PREFIX
                        ));
                    }
                    let consent = store::load_consent(db, connection_id)?;
                    if matches!(
                        consent.as_ref().map(|c| c.status.as_str()),
                        Some("revoked") | Some("expired")
                    ) {
                        return Err(format!(
                            "{}apply: consentimento interrompido durante a sincronização.",
                            sync::BLOCKED_PREFIX
                        ));
                    }
                    let permissions = consent
                        .as_ref()
                        .map(|c| c.permissions.clone())
                        .unwrap_or_else(|| PERMISSIONS.iter().map(|p| p.to_string()).collect());
                    let ctx = sync::ApplyContext {
                        connection_id,
                        permissions: &permissions,
                        run_id: &run_id,
                    };
                    let counts = sync::apply_snapshot(db, doc, &snapshot, &ctx)?;
                    let partial = !snapshot.complete || counts.warnings > 0;
                    let status = if partial { "partial" } else { "success" };
                    let partial_message = snapshot
                        .warnings
                        .first()
                        .map(|w| sync::truncate(w, 500))
                        .unwrap_or_else(|| "Sincronização parcial.".into());
                    store::insert_run(
                        db,
                        Some(&run_id),
                        connection_id,
                        trigger,
                        status,
                        &started_at,
                        Some(&finished_at),
                        Some(duration_ms),
                        &counts,
                        if partial { Some("PARTIAL_SYNC") } else { None },
                        if partial {
                            Some(partial_message.as_str())
                        } else {
                            None
                        },
                    )?;
                    let now = finished_at.clone();
                    if partial {
                        let warning_text = if snapshot.warnings.is_empty() {
                            "Alguns produtos não foram recebidos nesta sincronização.".to_string()
                        } else {
                            sync::truncate(&snapshot.warnings.join("; "), 500)
                        };
                        store::update_connection_fields(
                            db,
                            connection_id,
                            Some("active"),
                            Some(None),
                            Some(None),
                            Some(Some(now.as_str())),
                            Some(None),
                            Some(0),
                            Some(Some("PARTIAL_SYNC")),
                            Some(Some(warning_text.as_str())),
                            snapshot.institution_name.as_deref(),
                        )?;
                    } else {
                        store::update_connection_fields(
                            db,
                            connection_id,
                            Some("active"),
                            Some(None),
                            Some(None),
                            Some(Some(now.as_str())),
                            Some(None),
                            Some(0),
                            Some(None),
                            Some(None),
                            snapshot.institution_name.as_deref(),
                        )?;
                    }
                    Ok(counts)
                })
            };
            match apply_result {
                Ok(_) => overview(vault, runtime),
                Err(error) if error.starts_with(sync::BLOCKED_PREFIX) => {
                    // Registra execução bloqueada sem alterar o livro-razão.
                    let mut guard = vault_lock(vault)?;
                    guard.open_finance_transaction(|db, _doc| {
                        store::insert_run(
                            db,
                            None,
                            connection_id,
                            trigger,
                            "blocked",
                            &started_at,
                            Some(&finished_at),
                            Some(duration_ms),
                            &RunCounts::default(),
                            Some("SYNC_BLOCKED"),
                            Some("A conexão foi interrompida durante a sincronização."),
                        )?;
                        Ok(())
                    })?;
                    Err(error
                        .trim_start_matches(sync::BLOCKED_PREFIX)
                        .trim_start_matches("apply: ")
                        .to_string())
                }
                Err(error) => {
                    let provider_error = ProviderError::new(
                        ProviderErrorKind::Transient,
                        "SYNC_APPLY_FAILED",
                        "Não foi possível aplicar os dados recebidos do provedor.",
                    );
                    let _ = error;
                    record_failure(
                        vault,
                        connection_id,
                        trigger,
                        &started_at,
                        started,
                        &provider_error,
                    )?;
                    Err(provider_error.user_message())
                }
            }
        }
    }
}

fn record_failure(
    vault: &SharedVault,
    connection_id: &str,
    trigger: &str,
    started_at: &str,
    started: Instant,
    error: &ProviderError,
) -> Result<()> {
    let mut guard = vault_lock(vault)?;
    let code = sync::truncate(&error.code, 80);
    let message = sync::truncate(&error.user_message(), 500);
    let finished_at = now_rfc3339();
    guard.open_finance_transaction(|db, _doc| {
        sync::apply_provider_error(db, connection_id, error)?;
        store::insert_run(
            db,
            None,
            connection_id,
            trigger,
            "failed",
            started_at,
            Some(&finished_at),
            Some(started.elapsed().as_millis() as i64),
            &RunCounts::default(),
            Some(code.as_str()),
            Some(message.as_str()),
        )?;
        Ok(())
    })
}

#[cfg(test)]
mod tests;
