//! Cofre do sistema operacional para chaves de API (Fase 6.3).
//!
//! As chaves são guardadas por `AiSettings::key_id()` (provedor + URL base)
//! no Secret Service do sistema operacional via crate `keyring` (v1/zbus no
//! Linux). Elas **nunca** entram no banco SQLCipher, no backup `.patrimonio`,
//! no documento da família ou em logs/erros: aqui nenhum erro carrega o
//! segredo, só uma mensagem genérica.
//!
//! A abstração [`KeyStore`] permite testar sem depender de um Secret
//! Service real: `MemoryKeyStore` compartilhado entre runtimes simula o
//! cofre sobrevivendo a novo desbloqueio/instância, e `UnavailableKeyStore`
//! simula a ausência do cofre (a sessão mantém só a memória, como antes).
#[cfg(test)]
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use zeroize::Zeroizing;

const SERVICE: &str = "PatrimonioIA";

/// Armazenamento de segredos por identificador de provedor (`key_id`).
/// Erros retornados são genéricos e nunca contêm o segredo.
pub trait KeyStore: Send + Sync {
    fn get(&self, key_id: &str) -> Result<Option<Zeroizing<String>>, String>;
    fn set(&self, key_id: &str, secret: &str) -> Result<(), String>;
    fn delete(&self, key_id: &str) -> Result<(), String>;
    /// O cofre persistente está acessível neste ambiente?
    fn available(&self) -> bool;
    /// Nome curto para o payload: "os", "memory" ou "unavailable".
    fn name(&self) -> &'static str;
}

/// Cofre real do sistema operacional (Secret Service no Linux).
pub struct OsKeyStore;

fn os_entry(key_id: &str) -> Result<::keyring::Entry, String> {
    ::keyring::Entry::new(SERVICE, key_id)
        .map_err(|_| "Cofre do sistema operacional indisponível.".to_string())
}

impl KeyStore for OsKeyStore {
    fn get(&self, key_id: &str) -> Result<Option<Zeroizing<String>>, String> {
        match os_entry(key_id)?.get_password() {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(::keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("Cofre do sistema operacional indisponível.".into()),
        }
    }

    fn set(&self, key_id: &str, secret: &str) -> Result<(), String> {
        os_entry(key_id)?
            .set_password(secret)
            .map_err(|_| "Não foi possível salvar a chave no cofre do sistema operacional.".to_string())
    }

    fn delete(&self, key_id: &str) -> Result<(), String> {
        match os_entry(key_id)?.delete_credential() {
            Ok(()) => Ok(()),
            Err(::keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("Não foi possível remover a chave do cofre do sistema operacional.".into()),
        }
    }

    fn available(&self) -> bool {
        ::keyring::Entry::store_status().is_ok()
    }

    fn name(&self) -> &'static str {
        "os"
    }
}

/// Cofre real do sistema operacional para um serviço próprio (ex.: Open
/// Finance), isolado por nome de serviço no mesmo backend do `OsKeyStore`.
/// Erros são genéricos e nunca contêm o segredo.
#[allow(dead_code)]
pub struct ServiceOsKeyStore {
    service: &'static str,
}

#[allow(dead_code)]
impl ServiceOsKeyStore {
    pub fn new(service: &'static str) -> Self {
        Self { service }
    }

    fn entry(&self, key_id: &str) -> Result<::keyring::Entry, String> {
        ::keyring::Entry::new(self.service, key_id)
            .map_err(|_| "Cofre do sistema operacional indisponível.".to_string())
    }
}

impl KeyStore for ServiceOsKeyStore {
    fn get(&self, key_id: &str) -> Result<Option<Zeroizing<String>>, String> {
        match self.entry(key_id)?.get_password() {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(::keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("Cofre do sistema operacional indisponível.".into()),
        }
    }

    fn set(&self, key_id: &str, secret: &str) -> Result<(), String> {
        self.entry(key_id)?
            .set_password(secret)
            .map_err(|_| "Não foi possível salvar a credencial no cofre do sistema operacional.".to_string())
    }

    fn delete(&self, key_id: &str) -> Result<(), String> {
        match self.entry(key_id)?.delete_credential() {
            Ok(()) => Ok(()),
            Err(::keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("Não foi possível remover a credencial do cofre do sistema operacional.".into()),
        }
    }

    fn available(&self) -> bool {
        ::keyring::Entry::store_status().is_ok()
    }

    fn name(&self) -> &'static str {
        "os"
    }
}

/// Cofre em memória compartilhável: simula o cofre do SO nos testes
/// (persistência entre instâncias do runtime sem Secret Service real).
#[cfg(test)]
#[derive(Clone, Default)]
pub struct MemoryKeyStore {
    inner: Arc<Mutex<HashMap<String, Zeroizing<String>>>>,
}

#[cfg(test)]
impl MemoryKeyStore {
    pub fn new() -> Self {
        Self::default()
    }
}

#[cfg(test)]
impl KeyStore for MemoryKeyStore {
    fn get(&self, key_id: &str) -> Result<Option<Zeroizing<String>>, String> {
        Ok(self
            .inner
            .lock()
            .ok()
            .and_then(|map| map.get(key_id).cloned()))
    }

    fn set(&self, key_id: &str, secret: &str) -> Result<(), String> {
        if let Ok(mut map) = self.inner.lock() {
            map.insert(key_id.to_string(), Zeroizing::new(secret.to_string()));
            Ok(())
        } else {
            Err("Cofre em memória indisponível.".into())
        }
    }

    fn delete(&self, key_id: &str) -> Result<(), String> {
        if let Ok(mut map) = self.inner.lock() {
            map.remove(key_id);
            Ok(())
        } else {
            Err("Cofre em memória indisponível.".into())
        }
    }

    fn available(&self) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        "memory"
    }
}

/// Cofre simulado indisponível: toda operação persistente falha e a sessão
/// cai para a memória (comportamento documentado/avisado no payload).
#[cfg(test)]
pub struct UnavailableKeyStore;

#[cfg(test)]
impl KeyStore for UnavailableKeyStore {
    fn get(&self, _key_id: &str) -> Result<Option<Zeroizing<String>>, String> {
        Err("Cofre do sistema operacional indisponível.".into())
    }

    fn set(&self, _key_id: &str, _secret: &str) -> Result<(), String> {
        Err("Cofre do sistema operacional indisponível.".into())
    }

    fn delete(&self, _key_id: &str) -> Result<(), String> {
        Err("Cofre do sistema operacional indisponível.".into())
    }

    fn available(&self) -> bool {
        false
    }

    fn name(&self) -> &'static str {
        "unavailable"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_persists_across_instances_and_deletes() {
        let first = MemoryKeyStore::new();
        assert!(first.available());
        assert_eq!(first.get("opencode|https://x").unwrap(), None);
        first
            .set("opencode|https://x", "segredo-sim")
            .unwrap();
        // Nova instância sobre o mesmo mapa enxerga a chave (simula cofre do SO).
        let second = first.clone();
        assert_eq!(
            second.get("opencode|https://x").unwrap().unwrap().as_str(),
            "segredo-sim"
        );
        first.delete("opencode|https://x").unwrap();
        assert_eq!(second.get("opencode|https://x").unwrap(), None);
    }

    #[test]
    fn unavailable_store_reports_unavailable_without_secrets() {
        let store = UnavailableKeyStore;
        assert!(!store.available());
        assert_eq!(store.name(), "unavailable");
        let error = store.set("k", "nao-deve-vazar").unwrap_err();
        assert!(!error.contains("nao-deve-vazar"));
        let error = store.get("k").unwrap_err();
        assert!(!error.contains("nao-deve-vazar"));
    }

    #[test]
    fn os_store_is_constructible_without_touching_real_secrets() {
        // Não lê/grava segredos reais nos testes: só confirma que o backend
        // responde um veredito de disponibilidade sem vazar nada.
        let store = OsKeyStore;
        assert_eq!(store.name(), "os");
        let available = store.available();
        if available {
            assert!(store.get("patrimonio-teste-inexistente|http://127.0.0.1").is_ok());
        }
    }
}
