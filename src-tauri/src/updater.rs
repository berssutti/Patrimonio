//! Atualizações assinadas (Fase 8C, item 8.5 do plano de lacunas).
//!
//! Verificação minisign (Ed25519) implementada neste módulo, sem depender de
//! rede para o funcionamento essencial: o endpoint de atualização é
//! **opcional** (variável `PATRIMONIO_UPDATER_ENDPOINT` ou
//! `plugins.updater.endpoints` do `tauri.conf.json`); sem endpoint, checar
//! devolve o estado `not_configured` sem erro, e falha de rede/timeout
//! devolve `offline` — nenhum dos dois afeta o uso offline do aplicativo.
//!
//! Fluxo de segurança: o manifest JSON só é aceito com versão bem-formada,
//! URL HTTPS (HTTP apenas em loopback, para testes/servidor local) e
//! assinatura minisign presente; o pacote é baixado com limite de tamanho,
//! timeout e **redirecionamentos desabilitados**, e a assinatura minisign é
//! verificada sobre os bytes **antes** de qualquer arquivo ser escrito ou
//! aplicado. Pacote adulterado/assinatura inválida é rejeitado sem deixar
//! arquivo. A instalação do `.deb` verificado é manual (`dpkg -i`), pois não
//! há verificação de assinatura que substitua a autenticação do sistema.
//! A chave privada de produção fica **fora** do repositório (ver
//! `CONTRIBUTING.md`); aqui vive apenas a chave pública.
//!
//! O manifest aceito tem o formato publicado por `scripts/sign-release.py`:
//! `{version, notes, pub_date, platforms: {"linux-x86_64-deb": {url,
//! signature}}}` (`signature` = conteúdo do arquivo `.minisig`), com
//! fallback para `url`/`signature` no nível raiz.

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde_json::{json, Value};
use std::io::Read;
use std::time::Duration;

use crate::family::Viewer;

/// Versão corrente do aplicativo (fonte: `CARGO_PKG_VERSION`).
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Chave pública minisign de produção (arquivo completo). A chave privada
/// correspondente fica fora do repositório, em
/// `~/.config/patrimonio/updater-keys/` (ver `CONTRIBUTING.md`).
pub const PUBLIC_KEY: &str = "untrusted comment: Patrimonio updater public key\nRWTKgtFyo82DxcaKp4vSyo5d/lRizbTtOHe+iKjG/FMBa0INJ5rfeLF4\n";
/// A mesma chave pública na forma de uma linha base64, como em
/// `plugins.updater.pubkey` (`tauri.conf.json`); um teste garante que os
/// dois lugares continuam iguais.
#[cfg(test)]
pub const PUBLIC_KEY_BASE64: &str =
    "RWTKgtFyo82DxcaKp4vSyo5d/lRizbTtOHe+iKjG/FMBa0INJ5rfeLF4";

/// Variável de ambiente que pode apontar o endpoint de atualização sem
/// recompilar (tem precedência sobre o `tauri.conf.json`).
pub const ENDPOINT_ENV: &str = "PATRIMONIO_UPDATER_ENDPOINT";

/// Limite do manifest JSON de atualização.
pub const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
/// Limite do pacote baixado (mesmo regime dos pacotes de sincronização).
pub const MAX_PACKAGE_BYTES: u64 = 256 * 1024 * 1024;
/// Timeout total ao buscar o manifest.
pub const MANIFEST_TIMEOUT: Duration = Duration::from_secs(15);
/// Timeout total ao baixar o pacote.
pub const PACKAGE_TIMEOUT: Duration = Duration::from_secs(300);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

// ---------------------------------------------------------------------------
// Chaves e assinatura minisign
// ---------------------------------------------------------------------------

pub struct ParsedPublicKey {
    pub keynum: [u8; 8],
    pub key: [u8; 32],
}

/// Aceita o arquivo de chave pública minisign completo (comentário +
/// base64) ou só a linha base64 (formato do `plugins.updater.pubkey`).
pub fn parse_public_key(text: &str) -> Result<ParsedPublicKey, String> {
    let line = text
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty() && !line.starts_with("untrusted comment:"))
        .ok_or("Chave pública de atualização inválida.")?;
    let blob = B64
        .decode(line)
        .map_err(|_| "Chave pública de atualização inválida.".to_string())?;
    if blob.len() != 42 || &blob[..2] != b"Ed" {
        return Err("Chave pública de atualização inválida.".into());
    }
    let mut keynum = [0u8; 8];
    let mut key = [0u8; 32];
    keynum.copy_from_slice(&blob[2..10]);
    key.copy_from_slice(&blob[10..42]);
    Ok(ParsedPublicKey { keynum, key })
}

struct ParsedSignature {
    keynum: [u8; 8],
    /// Algoritmo da assinatura principal: `Ed` (puro) ou `ED` (legado pré-hash).
    algorithm: [u8; 2],
    signature: [u8; 64],
    trusted_comment: Option<String>,
    trusted_line: Option<String>,
    global_signature: Option<[u8; 64]>,
}

fn parse_signature(text: &str) -> Result<ParsedSignature, String> {
    let invalid = || "Assinatura de atualização inválida.".to_string();
    let mut blobs: Vec<Vec<u8>> = Vec::new();
    let mut trusted_line: Option<String> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("untrusted comment:") {
            continue;
        }
        if line.strip_prefix("trusted comment:").is_some() {
            trusted_line = Some(line.to_string());
            continue;
        }
        let blob = B64.decode(line).map_err(|_| invalid())?;
        blobs.push(blob);
    }
    let Some(main) = blobs.first() else {
        return Err(invalid());
    };
    if main.len() != 74 || (&main[..2] != b"Ed" && &main[..2] != b"ED") {
        return Err(invalid());
    }
    let mut keynum = [0u8; 8];
    let mut signature = [0u8; 64];
    keynum.copy_from_slice(&main[2..10]);
    signature.copy_from_slice(&main[10..74]);
    let (trusted_comment, global_signature) = match (trusted_line.as_deref(), blobs.get(1)) {
        (Some(line), Some(global)) if global.len() == 66 && &global[..2] == b"ED" => {
            let mut sig = [0u8; 64];
            sig.copy_from_slice(&global[2..66]);
            let content = line
                .strip_prefix("trusted comment:")
                .unwrap_or(line)
                .trim()
                .to_string();
            (Some(content), Some(sig))
        }
        _ => (None, None),
    };
    Ok(ParsedSignature {
        keynum,
        algorithm: [main[0], main[1]],
        signature,
        trusted_comment,
        trusted_line,
        global_signature,
    })
}

fn ed25519_valid(pubkey: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    let key = ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, pubkey.as_slice());
    key.verify(message, signature.as_slice()).is_ok()
}

/// Verifica uma assinatura minisign sobre `message` com a chave pública
/// dada. Aceita o formato moderno `Ed` (Ed25519 puro) e o legado `ED`
/// (Ed25519 sobre o BLAKE2b-512 da mensagem), e — quando o comentário
/// confiável está presente — exige também a assinatura global válida.
/// Erros são mensagens genéricas: nunca incluem segredo nem bytes da chave.
pub fn verify_minisign(
    public_key_text: &str,
    signature_text: &str,
    message: &[u8],
) -> Result<(), String> {
    let rejected = || "Assinatura da atualização inválida para a chave pública configurada.".to_string();
    let pubkey = parse_public_key(public_key_text)?;
    let parsed = parse_signature(signature_text)?;
    if parsed.keynum != pubkey.keynum {
        return Err(rejected());
    }
    let signed_message: Vec<u8>;
    let effective: &[u8] = if &parsed.algorithm == b"Ed" {
        message
    } else {
        use blake2::Digest as _;
        let mut hasher = blake2::Blake2b512::new();
        hasher.update(message);
        signed_message = hasher.finalize().to_vec();
        &signed_message
    };
    if !ed25519_valid(&pubkey.key, effective, &parsed.signature) {
        return Err(rejected());
    }
    if let (Some(trusted), Some(global)) = (&parsed.trusted_comment, &parsed.global_signature) {
        let mut candidates: Vec<Vec<u8>> = Vec::new();
        let mut content = parsed.signature.to_vec();
        content.extend_from_slice(trusted.as_bytes());
        candidates.push(content);
        if let Some(line) = &parsed.trusted_line {
            let mut full = parsed.signature.to_vec();
            full.extend_from_slice(line.as_bytes());
            candidates.push(full);
        }
        if !candidates
            .iter()
            .any(|candidate| ed25519_valid(&pubkey.key, candidate, global))
        {
            return Err(rejected());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Versões e manifest
// ---------------------------------------------------------------------------

fn parse_version(text: &str) -> Option<Vec<u64>> {
    let core = text
        .trim()
        .split(['-', '+'])
        .next()
        .filter(|core| !core.is_empty())?;
    let mut parts = Vec::new();
    for part in core.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        parts.push(part.parse::<u64>().ok()?);
    }
    Some(parts)
}

/// `true` quando `candidate` é uma versão bem-formada estritamente maior
/// que `current` (comparação numérica por segmento: 0.10.0 > 0.9.0).
pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    let (Some(candidate), Some(current)) = (parse_version(candidate), parse_version(current))
    else {
        return false;
    };
    let len = candidate.len().max(current.len());
    for index in 0..len {
        let a = candidate.get(index).copied().unwrap_or(0);
        let b = current.get(index).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    false
}

fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "[::1]" | "::1")
}

/// URL de pacote aceita: HTTPS (qualquer host) ou HTTP apenas em loopback
/// (servidor local de teste/publicação). Sem usuário/senha embutidos.
pub fn validate_download_url(url: &str) -> Result<(), String> {
    let invalid = || "Endereço do pacote de atualização inválido.".to_string();
    let (scheme, rest) = url.split_once("://").ok_or_else(invalid)?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return Err(invalid());
    }
    if rest.is_empty() || rest.bytes().any(|b| b <= b' ' || b == 0x7f) {
        return Err(invalid());
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(invalid());
    }
    let host = if let Some(end) = authority.find(']') {
        &authority[..=end]
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if host.is_empty() {
        return Err(invalid());
    }
    if scheme == "http" && !is_loopback_host(host) {
        return Err(invalid());
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub signature: String,
    pub notes: String,
    pub pub_date: String,
}

enum ManifestOutcome {
    UpToDate,
    Available(UpdateInfo),
}

fn parse_manifest(bytes: &[u8], current_version: &str) -> Result<ManifestOutcome, String> {
    let invalid = |msg: &str| msg.to_string();
    let value: Value =
        serde_json::from_slice(bytes).map_err(|_| invalid("Manifest de atualização inválido."))?;
    let version = value["version"]
        .as_str()
        .map(str::trim)
        .filter(|v| parse_version(v).is_some())
        .ok_or_else(|| invalid("Manifest de atualização sem versão válida."))?;
    if !is_newer_version(version, current_version) {
        return Ok(ManifestOutcome::UpToDate);
    }
    let platform = ["linux-x86_64-deb", "linux-x86_64", "deb"]
        .iter()
        .find_map(|key| value["platforms"].get(*key));
    let (url, signature) = match platform {
        Some(entry) => (
            entry["url"].as_str().map(str::trim).unwrap_or(""),
            entry["signature"].as_str().unwrap_or(""),
        ),
        None => (
            value["url"].as_str().map(str::trim).unwrap_or(""),
            value["signature"].as_str().unwrap_or(""),
        ),
    };
    if url.is_empty() {
        return Err(invalid("Manifest de atualização sem endereço do pacote."));
    }
    validate_download_url(url)?;
    if signature.trim().is_empty() {
        return Err(invalid("Manifest de atualização sem assinatura."));
    }
    parse_signature(signature)?;
    Ok(ManifestOutcome::Available(UpdateInfo {
        version: version.to_string(),
        url: url.to_string(),
        signature: signature.to_string(),
        notes: value["notes"].as_str().unwrap_or("").to_string(),
        pub_date: value["pub_date"].as_str().unwrap_or("").to_string(),
    }))
}

// ---------------------------------------------------------------------------
// Busca (fetcher injetável: testes usam falsos, sem rede real)
// ---------------------------------------------------------------------------

pub trait Fetcher {
    fn fetch(&self, url: &str, max_bytes: u64, timeout: Duration) -> Result<Vec<u8>, String>;
}

/// Cliente HTTP bloqueante do updater: timeouts curtos, redirecionamentos
/// desabilitados (credenciais nunca seguem para outro host) e leitura com
/// teto rígido aplicado durante a leitura, não só pelo `Content-Length`.
pub struct ReqwestFetcher;

impl Fetcher for ReqwestFetcher {
    fn fetch(&self, url: &str, max_bytes: u64, timeout: Duration) -> Result<Vec<u8>, String> {
        validate_download_url(url)?;
        let client = reqwest::blocking::Client::builder()
            .timeout(timeout)
            .connect_timeout(CONNECT_TIMEOUT.min(timeout))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "Não foi possível verificar atualizações agora.".to_string())?;
        let mut response = client
            .get(url)
            .send()
            .map_err(|error| network_error(&error))?;
        if response.status().is_redirection() {
            return Err("O servidor de atualização tentou redirecionar o download.".into());
        }
        if !response.status().is_success() {
            return Err("Não foi possível verificar atualizações agora.".into());
        }
        if response.content_length().is_some_and(|len| len > max_bytes) {
            return Err("A resposta do servidor de atualização é grande demais.".into());
        }
        let mut body = Vec::new();
        let mut buffer = [0u8; 8192];
        loop {
            let read = response
                .read(&mut buffer)
                .map_err(|_| "Não foi possível baixar a atualização.".to_string())?;
            if read == 0 {
                break;
            }
            if body.len() as u64 + read as u64 > max_bytes {
                return Err("A resposta do servidor de atualização é grande demais.".into());
            }
            body.extend_from_slice(&buffer[..read]);
        }
        Ok(body)
    }
}

fn network_error(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "A verificação de atualizações demorou demais (tempo esgotado).".into()
    } else {
        "Não foi possível verificar atualizações agora (sem conexão?).".into()
    }
}

/// Endpoint efetivo: a variável de ambiente (quando presente e não vazia)
/// vence o endpoint configurado no aplicativo.
pub fn resolve_endpoint(env_endpoint: Option<&str>, configured: Option<&str>) -> Option<String> {
    for candidate in [env_endpoint, configured] {
        if let Some(value) = candidate.map(str::trim).filter(|v| !v.is_empty()) {
            return Some(value.to_string());
        }
    }
    None
}

pub fn configured_endpoint_from_env() -> Option<String> {
    let env = std::env::var(ENDPOINT_ENV).ok();
    resolve_endpoint(env.as_deref(), None)
}

pub fn status_payload(endpoint: Option<&str>) -> Value {
    let configured = endpoint.is_some_and(|value| !value.trim().is_empty())
        && parse_public_key(PUBLIC_KEY).is_ok();
    json!({
        "currentVersion": CURRENT_VERSION,
        "configured": configured,
        "endpoint": endpoint.filter(|value| !value.trim().is_empty()),
        "publicKeyConfigured": true,
    })
}

fn outcome_payload(
    endpoint: Option<&str>,
    status: &str,
    message: &str,
    update: Option<&UpdateInfo>,
) -> Value {
    let mut payload = status_payload(endpoint);
    let object = payload.as_object_mut().expect("payload é objeto");
    object.insert("status".into(), json!(status));
    object.insert("message".into(), json!(message));
    if let Some(update) = update {
        object.insert("updateAvailable".into(), json!(true));
        object.insert("latestVersion".into(), json!(update.version));
        object.insert("notes".into(), json!(update.notes));
        object.insert("pubDate".into(), json!(update.pub_date));
        object.insert("url".into(), json!(update.url));
    } else {
        object.insert("updateAvailable".into(), json!(false));
    }
    payload
}

/// Checa o manifest no endpoint. Nunca entra em pânico nem propaga erro de
/// rede como falha: endpoint ausente, timeout e indisponibilidade viram
/// estados explícitos (`not_configured`/`offline`), para a interface avisar
/// sem interromper o uso offline.
pub fn check_for_update(
    endpoint: Option<&str>,
    current_version: &str,
    fetcher: &dyn Fetcher,
) -> Value {
    let Some(endpoint) = endpoint.map(str::trim).filter(|v| !v.is_empty()) else {
        return outcome_payload(
            None,
            "not_configured",
            "Atualizações não configuradas neste aplicativo. O funcionamento offline não é afetado.",
            None,
        );
    };
    if parse_public_key(PUBLIC_KEY).is_err() {
        return outcome_payload(
            Some(endpoint),
            "not_configured",
            "Atualizações não configuradas neste aplicativo (chave pública ausente).",
            None,
        );
    }
    let manifest = match fetcher.fetch(endpoint, MAX_MANIFEST_BYTES, MANIFEST_TIMEOUT) {
        Ok(bytes) => bytes,
        Err(error) => {
            return outcome_payload(
                Some(endpoint),
                "offline",
                &format!("{error} O aplicativo continua funcionando offline."),
                None,
            )
        }
    };
    if manifest.len() as u64 > MAX_MANIFEST_BYTES {
        return outcome_payload(
            Some(endpoint),
            "invalid",
            "Manifest de atualização grande demais; nada foi aplicado.",
            None,
        );
    }
    match parse_manifest(&manifest, current_version) {
        Ok(ManifestOutcome::UpToDate) => outcome_payload(
            Some(endpoint),
            "up_to_date",
            "O aplicativo já está na versão mais recente.",
            None,
        ),
        Ok(ManifestOutcome::Available(update)) => outcome_payload(
            Some(endpoint),
            "update_available",
            "Há uma atualização assinada disponível.",
            Some(&update),
        ),
        Err(error) => outcome_payload(Some(endpoint), "invalid", &error, None),
    }
}

pub struct DownloadedPackage {
    pub version: String,
    pub notes: String,
    pub bytes: Vec<u8>,
}

/// Busca o manifest, baixa o pacote com limites e **verifica a assinatura
/// minisign antes de devolver os bytes**: em qualquer falha (rede, tamanho,
/// versão, URL ou assinatura) devolve `Err` e nenhum byte é entregue para
/// escrita/instalação.
pub fn download_verified_package(
    endpoint: Option<&str>,
    current_version: &str,
    fetcher: &dyn Fetcher,
) -> Result<DownloadedPackage, String> {
    download_verified_package_with_key(endpoint, current_version, PUBLIC_KEY, fetcher)
}

/// Como `download_verified_package`, com a chave pública informada (uso dos
/// testes com chave de teste; a produção usa `PUBLIC_KEY` embutida).
pub fn download_verified_package_with_key(
    endpoint: Option<&str>,
    current_version: &str,
    public_key_text: &str,
    fetcher: &dyn Fetcher,
) -> Result<DownloadedPackage, String> {
    let endpoint = endpoint
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or("Atualizações não configuradas neste aplicativo.")?;
    let manifest = fetcher.fetch(endpoint, MAX_MANIFEST_BYTES, MANIFEST_TIMEOUT)?;
    if manifest.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("Manifest de atualização grande demais.".into());
    }
    let update = match parse_manifest(&manifest, current_version)? {
        ManifestOutcome::UpToDate => {
            return Err("O aplicativo já está na versão mais recente.".into())
        }
        ManifestOutcome::Available(update) => update,
    };
    let bytes = fetcher.fetch(&update.url, MAX_PACKAGE_BYTES, PACKAGE_TIMEOUT)?;
    if bytes.len() as u64 > MAX_PACKAGE_BYTES {
        return Err("O pacote de atualização é grande demais.".into());
    }
    verify_minisign(public_key_text, &update.signature, &bytes)?;
    Ok(DownloadedPackage {
        version: update.version,
        notes: update.notes,
        bytes,
    })
}

/// Autorização das ações com efeito (checar rede e baixar o pacote):
/// proprietário/`manageUsers` e não somente-leitura. A leitura de status é
/// geral e não passa por aqui. Sem perfis (legado), `None` é autorizado,
/// como nas demais configurações sensíveis.
pub fn authorize_updater(viewer: Option<&Viewer>) -> Result<(), String> {
    if !crate::family::is_owner_or_manager(viewer) {
        return Err("Sem permissão para verificar atualizações.".into());
    }
    if let Some(viewer) = viewer {
        if viewer.permissions["readOnly"] == true {
            return Err("Este perfil é somente leitura.".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::KeyPair as _;
    use serde_json::json;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::io::Write as _;
    use std::net::TcpListener;

    // Chave de TESTE gerada em memória (seed fixa do teste) — nunca a chave
    // de produção. O vetor fixo abaixo vem de `scripts/sign-release.py`
    // (interoperabilidade do formato minisign com o assinador do release).
    const TEST_SEED: [u8; 32] = [7u8; 32];
    const TEST_KEYNUM: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

    fn test_keypair() -> ring::signature::Ed25519KeyPair {
        ring::signature::Ed25519KeyPair::from_seed_unchecked(&TEST_SEED).unwrap()
    }

    fn b64(data: &[u8]) -> String {
        B64.encode(data)
    }

    fn public_key_text(keynum: [u8; 8], pubkey: &[u8]) -> String {
        let mut blob = b"Ed".to_vec();
        blob.extend_from_slice(&keynum);
        blob.extend_from_slice(pubkey);
        format!(
            "untrusted comment: Patrimonio updater public key\n{}\n",
            b64(&blob)
        )
    }

    fn signature_text(
        keypair: &ring::signature::Ed25519KeyPair,
        keynum: [u8; 8],
        message: &[u8],
    ) -> String {
        let sig = keypair.sign(message);
        let mut blob = b"Ed".to_vec();
        blob.extend_from_slice(&keynum);
        blob.extend_from_slice(sig.as_ref());
        let trusted = "timestamp:1700000000\tPatrimonio release signature";
        let mut global_input = sig.as_ref().to_vec();
        global_input.extend_from_slice(trusted.as_bytes());
        let global = keypair.sign(&global_input);
        let mut gblob = b"ED".to_vec();
        gblob.extend_from_slice(global.as_ref());
        format!(
            "untrusted comment: signature from Patrimonio updater secret key\n{}\ntrusted comment: {}\n{}\n",
            b64(&blob),
            trusted,
            b64(&gblob)
        )
    }

    fn test_pubkey() -> String {
        public_key_text(TEST_KEYNUM, test_keypair().public_key().as_ref())
    }

    #[test]
    fn verify_valid_signature_and_reject_tampered() {
        let pair = test_keypair();
        let pubkey = test_pubkey();
        let message = b"conteudo do pacote .deb de teste";
        let signature = signature_text(&pair, TEST_KEYNUM, message);
        assert!(verify_minisign(&pubkey, &signature, message).is_ok());

        // Pacote adulterado: mesmo assinatura, bytes diferentes.
        let mut tampered = message.to_vec();
        tampered[0] ^= 1;
        assert!(verify_minisign(&pubkey, &signature, &tampered).is_err());

        // Assinatura adulterada (um byte trocado no meio da assinatura).
        let mut blob = B64.decode(signature.lines().nth(1).unwrap()).unwrap();
        blob[20] ^= 1;
        let bad_sig = format!(
            "untrusted comment: x\n{}\ntrusted comment: timestamp:1700000000\tPatrimonio release signature\n{}",
            b64(&blob),
            signature.lines().nth(3).unwrap()
        );
        assert!(verify_minisign(&pubkey, &bad_sig, message).is_err());

        // Chave pública errada (outra chave de teste).
        let other = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[9u8; 32]).unwrap();
        let other_pub = public_key_text(TEST_KEYNUM, other.public_key().as_ref());
        assert!(verify_minisign(&other_pub, &signature, message).is_err());

        // Número de chave divergente entre assinatura e chave pública.
        let wrong_num = signature_text(&pair, [8, 7, 6, 5, 4, 3, 2, 1], message);
        assert!(verify_minisign(&pubkey, &wrong_num, message).is_err());

        // Comentário confiável adulterado quebra a assinatura global.
        let bad_trusted = signature.replace(
            "timestamp:1700000000",
            "timestamp:1893456000",
        );
        assert!(verify_minisign(&pubkey, &bad_trusted, message).is_err());

        // Formatos inválidos não entram em pânico.
        assert!(verify_minisign(&pubkey, "lixo", message).is_err());
        assert!(verify_minisign("lixo", &signature, message).is_err());
        assert!(verify_minisign(&pubkey, "", message).is_err());
    }

    #[test]
    fn verify_interop_vector_from_release_signer() {
        // Vetor gerado por scripts/sign-release.py com a seed 0x00..0x1f
        // sobre a mensagem abaixo (confere com a cryptography/OpenSSL).
        let pubkey = "untrusted comment: Patrimonio updater public key\nRWTwt3iynUgfQAOhB7/zzhC+HXDdGOdLwJln5NYwm6UNXx3chmQSVTG4\n";
        let signature = "untrusted comment: signature from Patrimonio updater secret key\nRWTwt3iynUgfQLbVKrYhztQoTSzRMOTZ/E98QiIxKnqFcGPVhpI8fPqTiKFu3zBm9+5hYw67ROp3JlJdEbbCAKbLy0V29PBueAI=\ntrusted comment: timestamp:1797978637\tPatrimonio release signature\nRUSkr3pHYoq4UMehgsfArLT4s/VYHDRdJ7CTAL8LXccuFfLvqQrp4TXZRYf4vYhvz5TNjtqAwHpsbk88Dgf6UDQA\n";
        let message = b"Patrimonio pacote de teste 0.10.0\n";
        assert!(verify_minisign(pubkey, signature, message).is_ok());
        assert!(verify_minisign(pubkey, signature, b"outra mensagem").is_err());
    }

    #[test]
    fn verify_legacy_prehashed_signature() {
        use blake2::Digest as _;
        let pair = test_keypair();
        let message = b"mensagem legada";
        let mut hasher = blake2::Blake2b512::new();
        hasher.update(message);
        let digest = hasher.finalize();
        let sig = pair.sign(&digest);
        let mut blob = b"ED".to_vec();
        blob.extend_from_slice(&TEST_KEYNUM);
        blob.extend_from_slice(sig.as_ref());
        let text = format!("untrusted comment: legacy\n{}\n", b64(&blob));
        assert!(verify_minisign(&test_pubkey(), &text, message).is_ok());
        assert!(verify_minisign(&test_pubkey(), &text, b"outra").is_err());
    }

    #[test]
    fn parse_public_key_accepts_single_line_base64() {
        let pair = test_keypair();
        let mut blob = b"Ed".to_vec();
        blob.extend_from_slice(&TEST_KEYNUM);
        blob.extend_from_slice(pair.public_key().as_ref());
        let line = b64(&blob);
        let parsed = parse_public_key(&line).unwrap();
        assert_eq!(parsed.keynum, TEST_KEYNUM);
        assert_eq!(&parsed.key[..], pair.public_key().as_ref());
        assert!(parse_public_key("").is_err());
        assert!(parse_public_key("nao-e-base64!!").is_err());
    }

    #[test]
    fn production_public_key_matches_tauri_conf() {
        let parsed = parse_public_key(PUBLIC_KEY).unwrap();
        let mut blob = b"Ed".to_vec();
        blob.extend_from_slice(&parsed.keynum);
        blob.extend_from_slice(&parsed.key);
        assert_eq!(b64(&blob), PUBLIC_KEY_BASE64);
        let conf: Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["plugins"]["updater"]["pubkey"], PUBLIC_KEY_BASE64);
        assert_eq!(conf["version"], CURRENT_VERSION);
        assert!(conf["plugins"]["updater"]["endpoints"].is_array());
    }

    #[test]
    fn version_comparison() {
        assert!(is_newer_version("0.10.0", "0.9.0"));
        assert!(is_newer_version("0.10.1", "0.10.0"));
        assert!(is_newer_version("1.0", "0.10.0"));
        assert!(!is_newer_version("0.10.0", "0.10.0"));
        assert!(!is_newer_version("0.9.9", "0.10.0"));
        assert!(!is_newer_version("abc", "0.10.0"));
        assert!(!is_newer_version("0.10.x", "0.10.0"));
        assert!(!is_newer_version("", "0.10.0"));
    }

    #[test]
    fn download_url_validation() {
        assert!(validate_download_url("https://example.invalid/P.deb").is_ok());
        assert!(validate_download_url("http://127.0.0.1:8080/P.deb").is_ok());
        assert!(validate_download_url("http://localhost/P.deb").is_ok());
        assert!(validate_download_url("http://example.invalid/P.deb").is_err());
        assert!(validate_download_url("ftp://example.invalid/P.deb").is_err());
        assert!(validate_download_url("https://user:pass@example.invalid/P.deb").is_err());
        assert!(validate_download_url("https://").is_err());
        assert!(validate_download_url("sem-esquema").is_err());
    }

    #[test]
    fn resolve_endpoint_prefers_env_over_config() {
        assert_eq!(
            resolve_endpoint(Some(" https://env.invalid/x "), Some("https://conf.invalid/x")),
            Some("https://env.invalid/x".into())
        );
        assert_eq!(
            resolve_endpoint(Some("  "), Some("https://conf.invalid/x")),
            Some("https://conf.invalid/x".into())
        );
        assert_eq!(resolve_endpoint(None, None), None);
    }

    // Fetcher falso em memória: nenhum teste deste módulo usa rede real
    // (exceto o do ReqwestFetcher contra servidor em loopback abaixo).
    struct FakeFetcher {
        responses: RefCell<HashMap<String, Result<Vec<u8>, String>>>,
        calls: RefCell<Vec<String>>,
    }
    impl FakeFetcher {
        fn new(entries: Vec<(&str, Result<Vec<u8>, String>)>) -> Self {
            FakeFetcher {
                responses: RefCell::new(
                    entries.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
                ),
                calls: RefCell::new(Vec::new()),
            }
        }
    }
    impl Fetcher for FakeFetcher {
        fn fetch(&self, url: &str, _max: u64, _timeout: Duration) -> Result<Vec<u8>, String> {
            self.calls.borrow_mut().push(url.to_string());
            match self.responses.borrow().get(url) {
                Some(Ok(bytes)) => Ok(bytes.clone()),
                Some(Err(error)) => Err(error.clone()),
                None => Err("Não foi possível verificar atualizações agora (sem conexão?).".into()),
            }
        }
    }

    fn manifest_bytes(version: &str, url: &str, signature: &str) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "version": version,
            "notes": "notas de teste",
            "pub_date": "2026-12-22T00:00:00Z",
            "platforms": {"linux-x86_64-deb": {"url": url, "signature": signature}},
        }))
        .unwrap()
    }

    #[test]
    fn check_without_endpoint_never_calls_network() {
        let fetcher = FakeFetcher::new(vec![]);
        // O payload ecoa `CURRENT_VERSION` (`CARGO_PKG_VERSION`); usar a
        // constante em vez de uma versão fixa para o teste sobreviver ao
        // bump de release (quebrou com 0.10.0 -> 0.11.0 na Fase 9).
        let payload = check_for_update(None, CURRENT_VERSION, &fetcher);
        assert_eq!(payload["status"], "not_configured");
        assert_eq!(payload["configured"], false);
        assert_eq!(payload["updateAvailable"], false);
        assert_eq!(payload["currentVersion"], CURRENT_VERSION);
        assert!(payload["message"]
            .as_str()
            .unwrap()
            .contains("não configuradas"));
        assert!(fetcher.calls.borrow().is_empty());
        assert!(download_verified_package(None, "0.10.0", &fetcher).is_err());
    }

    #[test]
    fn check_network_failure_is_offline_state_without_side_effects() {
        let fetcher = FakeFetcher::new(vec![(
            "https://updates.invalid/latest.json",
            Err("A verificação de atualizações demorou demais (tempo esgotado).".into()),
        )]);
        let payload = check_for_update(
            Some("https://updates.invalid/latest.json"),
            "0.10.0",
            &fetcher,
        );
        assert_eq!(payload["status"], "offline");
        assert_eq!(payload["updateAvailable"], false);
        assert!(payload["message"]
            .as_str()
            .unwrap()
            .contains("offline"));
        // O download também falha como erro genérico, sem bytes entregues.
        let result = download_verified_package(
            Some("https://updates.invalid/latest.json"),
            "0.10.0",
            &fetcher,
        );
        assert!(result.is_err());
    }

    #[test]
    fn check_up_to_date_and_invalid_manifests() {
        let pair = test_keypair();
        let signature = signature_text(&pair, TEST_KEYNUM, b"deb");
        let url = "https://example.invalid/P_0.10.0_amd64.deb";
        // Mesma versão: atualizado (mesmo sem baixar nada além do manifest).
        let fetcher = FakeFetcher::new(vec![(
            "https://updates.invalid/latest.json",
            Ok(manifest_bytes("0.10.0", url, &signature)),
        )]);
        let payload = check_for_update(
            Some("https://updates.invalid/latest.json"),
            "0.10.0",
            &fetcher,
        );
        assert_eq!(payload["status"], "up_to_date");
        // Versão mais antiga que a instalada também é "atualizado".
        let fetcher = FakeFetcher::new(vec![(
            "https://updates.invalid/latest.json",
            Ok(manifest_bytes("0.9.0", url, &signature)),
        )]);
        let payload = check_for_update(
            Some("https://updates.invalid/latest.json"),
            "0.10.0",
            &fetcher,
        );
        assert_eq!(payload["status"], "up_to_date");

        // Manifest inválido: JSON quebrado, sem assinatura, URL insegura.
        for (label, bytes) in [
            ("json", b"isto nao e json".to_vec()),
            (
                "sem-assinatura",
                manifest_bytes("0.11.0", url, "  "),
            ),
            (
                "url-http-publica",
                manifest_bytes("0.11.0", "http://example.invalid/P.deb", &signature),
            ),
            (
                "sem-versao",
                serde_json::to_vec(&json!({"platforms": {}})).unwrap(),
            ),
        ] {
            let fetcher = FakeFetcher::new(vec![(
                "https://updates.invalid/latest.json",
                Ok(bytes),
            )]);
            let payload = check_for_update(
                Some("https://updates.invalid/latest.json"),
                "0.10.0",
                &fetcher,
            );
            assert_eq!(payload["status"], "invalid", "{label}");
            assert_eq!(payload["updateAvailable"], false, "{label}");
        }

        // Manifest grande demais é recusado antes do parse.
        let big = vec![b' '; (MAX_MANIFEST_BYTES + 1) as usize];
        let fetcher = FakeFetcher::new(vec![(
            "https://updates.invalid/latest.json",
            Ok(big),
        )]);
        let payload = check_for_update(
            Some("https://updates.invalid/latest.json"),
            "0.10.0",
            &fetcher,
        );
        assert_eq!(payload["status"], "invalid");
    }

    #[test]
    fn download_verified_happy_path_and_tamper_rejection() {
        let pair = test_keypair();
        let deb = b"bytes-ficticios-do-deb";
        let signature = signature_text(&pair, TEST_KEYNUM, deb);
        let url = "https://example.invalid/P_0.11.0_amd64.deb";
        let endpoint = "https://updates.invalid/latest.json";
        let fetcher = FakeFetcher::new(vec![
            (
                endpoint,
                Ok(manifest_bytes("0.11.0", url, &signature)),
            ),
            (url, Ok(deb.to_vec())),
        ]);
        // Caminho feliz com a chave DE TESTE: bytes entregues só após a
        // verificação da assinatura.
        let package =
            download_verified_package_with_key(Some(endpoint), "0.10.0", &test_pubkey(), &fetcher)
                .unwrap();
        assert_eq!(package.version, "0.11.0");
        assert_eq!(package.bytes, deb);

        // Com a chave pública de produção embutida, a assinatura da chave
        // de teste é rejeitada — e nenhum byte é entregue.
        assert!(download_verified_package(Some(endpoint), "0.10.0", &fetcher).is_err());

        // Pacote adulterado servido pelo endpoint: rejeitado sem bytes.
        let mut tampered = deb.to_vec();
        tampered.push(b'x');
        let fetcher = FakeFetcher::new(vec![
            (
                endpoint,
                Ok(manifest_bytes("0.11.0", url, &signature)),
            ),
            (url, Ok(tampered)),
        ]);
        assert!(download_verified_package_with_key(
            Some(endpoint),
            "0.10.0",
            &test_pubkey(),
            &fetcher
        )
        .is_err());

        // Já atualizado: nada é baixado do endereço do pacote.
        let fetcher = FakeFetcher::new(vec![(
            endpoint,
            Ok(manifest_bytes("0.10.0", url, &signature)),
        )]);
        assert!(download_verified_package_with_key(
            Some(endpoint),
            "0.10.0",
            &test_pubkey(),
            &fetcher
        )
        .is_err());
        assert_eq!(fetcher.calls.borrow().len(), 1);
    }

    #[test]
    fn authorize_updater_permissions() {
        use crate::family::default_permissions;
        fn viewer(role: &str, read_only: bool) -> Viewer {
            let mut permissions = default_permissions(role);
            permissions["readOnly"] = json!(read_only);
            Viewer {
                user_id: "u1".into(),
                name: "Teste".into(),
                role: role.into(),
                member_id: "m1".into(),
                permissions,
            }
        }
        // Legado (sem perfis) é autorizado, como nas demais configurações.
        assert!(authorize_updater(None).is_ok());
        let owner = viewer("owner", false);
        assert!(authorize_updater(Some(&owner)).is_ok());
        let adult = viewer("adult", false);
        assert!(authorize_updater(Some(&adult)).is_err());
        let dependent = viewer("dependent", true);
        assert!(authorize_updater(Some(&dependent)).is_err());
        let readonly_owner = viewer("owner", true);
        assert!(authorize_updater(Some(&readonly_owner)).is_err());
    }

    // --- ReqwestFetcher contra servidor em loopback (sem rede real) ---------

    fn serve_once(response: &'static [u8], silent: bool) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                if silent {
                    std::thread::sleep(Duration::from_secs(30));
                    return;
                }
                let mut request = [0u8; 1024];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(response);
                let _ = stream.flush();
            }
        });
        format!("http://127.0.0.1:{port}/latest.json")
    }

    #[test]
    fn reqwest_fetcher_redirect_and_limits_on_loopback() {
        // Redirecionamento é recusado (clientes do projeto nunca seguem redirect).
        let url = serve_once(
            b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/roubo\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            false,
        );
        let error = ReqwestFetcher.fetch(&url, 1024, Duration::from_secs(5)).unwrap_err();
        assert!(error.contains("redirecionar"), "{error}");

        // 200 pequeno passa; corpo acima do teto é recusado durante a leitura.
        let url = serve_once(
            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
            false,
        );
        assert_eq!(
            ReqwestFetcher.fetch(&url, 1024, Duration::from_secs(5)).unwrap(),
            b"hello"
        );
        let url = serve_once(
            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
            false,
        );
        assert!(ReqwestFetcher
            .fetch(&url, 4, Duration::from_secs(5))
            .is_err());
    }

    #[test]
    fn reqwest_fetcher_timeout_on_loopback() {
        let url = serve_once(b"", true);
        let started = std::time::Instant::now();
        let error = ReqwestFetcher
            .fetch(&url, 1024, Duration::from_millis(300))
            .unwrap_err();
        assert!(error.contains("demorou") || error.contains("verificar"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
