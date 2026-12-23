//! Provedor direto da Pluggy dentro do aplicativo (sem gateway externo).
//!
//! O cliente HTTP fala com a API v2 da Pluggy (`https://api.pluggy.ai`):
//! `POST /auth` troca Client ID/Secret por uma API key (~2h) mantida apenas
//! na memória do cliente, renovada com margem e uma vez em caso de 401/403.
//! Nada de segredo é logado; erros do provedor são classificados em
//! `ProviderError` com mensagens públicas genéricas. A normalização espelha
//! `services/open-finance-gateway/app/normalize.py` (centavos inteiros,
//! datas civis, sinais de cartão/transação e taxa de crédito em bps).

use super::model::*;
use super::provider::{
    read_limited, FinancialProvider, ProviderAuthStatus, ProviderConnectionCreated,
    ProviderConnectionRef, ProviderError, ProviderErrorKind,
};
use base64::Engine as _;
use chrono::{DateTime, Duration as ChronoDuration, NaiveDate, Utc};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;
use zeroize::Zeroizing;

pub(crate) const DEFAULT_PLUGGY_BASE_URL: &str = "https://api.pluggy.ai";

const MAX_PAGES: usize = 100;
const PAGE_SIZE: usize = 500;
const SYNC_WINDOW_DAYS: i64 = 365;
const API_KEY_FALLBACK_HOURS: i64 = 2;
const RENEWAL_MARGIN_MINUTES: i64 = 5;
const REQUEST_TIMEOUT_SECS: u64 = 30;
const CONNECT_TIMEOUT_SECS: u64 = 10;

const PRODUCT_BY_PERMISSION: [(&str, &str); 5] = [
    ("accounts", "ACCOUNTS"),
    ("transactions", "TRANSACTIONS"),
    ("cards", "CREDIT_CARDS"),
    ("loans", "LOANS"),
    ("investments", "INVESTMENTS"),
];

fn invalid_response_error() -> ProviderError {
    ProviderError::new(
        ProviderErrorKind::InvalidResponse,
        "PROVIDER_INVALID_RESPONSE",
        "O provedor retornou uma resposta inválida.",
    )
}

fn default_error_code(kind: &ProviderErrorKind) -> &'static str {
    match kind {
        ProviderErrorKind::Auth => "PROVIDER_AUTH_FAILED",
        ProviderErrorKind::ConsentExpired => "CONSENT_EXPIRED",
        ProviderErrorKind::ConsentRevoked => "CONSENT_REVOKED",
        ProviderErrorKind::Transient => "PROVIDER_UNAVAILABLE",
        ProviderErrorKind::RateLimit => "PROVIDER_RATE_LIMITED",
        ProviderErrorKind::Configuration => "PLUGGY_NOT_CONFIGURED",
        ProviderErrorKind::InvalidResponse => "PROVIDER_INVALID_RESPONSE",
        ProviderErrorKind::NotFound => "NOT_FOUND",
        ProviderErrorKind::Other => "INVALID_REQUEST",
    }
}

fn kind_message(kind: &ProviderErrorKind) -> &'static str {
    match kind {
        ProviderErrorKind::Auth => "Falha de autenticação com o provedor. Reconecte a instituição.",
        ProviderErrorKind::ConsentExpired => {
            "O consentimento expirou. Reconecte a instituição para continuar."
        }
        ProviderErrorKind::ConsentRevoked => {
            "O consentimento foi revogado. Reconecte a instituição para continuar."
        }
        ProviderErrorKind::Transient => {
            "O provedor está temporariamente indisponível. Tente novamente em instantes."
        }
        ProviderErrorKind::RateLimit => {
            "Limite de requisições do provedor excedido. Tente novamente em instantes."
        }
        ProviderErrorKind::Configuration => {
            "Configure o Client ID e o Client Secret da Pluggy para usar a conexão direta."
        }
        ProviderErrorKind::InvalidResponse => "O provedor retornou uma resposta inválida.",
        ProviderErrorKind::NotFound => "Recurso não encontrado.",
        ProviderErrorKind::Other => "Requisição inválida.",
    }
}

fn jwt_expiry(token: &str) -> Option<DateTime<Utc>> {
    let mut parts = token.split('.');
    parts.next()?;
    let payload = parts.next()?;
    parts.next()?;
    let cleaned = payload.trim_end_matches('=');
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(cleaned)
        .ok()?;
    let value: Value = serde_json::from_slice(&decoded).ok()?;
    let seconds = value.get("exp")?.as_f64()? as i64;
    DateTime::<Utc>::from_timestamp(seconds, 0)
}

fn classify_kind(status: u16, code_description: &str) -> ProviderErrorKind {
    let upper = code_description.to_ascii_uppercase();
    if upper.contains("USER_AUTHORIZATION_EXPIRED")
        || (upper.contains("EXPIRED")
            && (upper.contains("CONSENT") || upper.contains("AUTHORIZATION")))
    {
        return ProviderErrorKind::ConsentExpired;
    }
    if upper.contains("REVOKED") || upper.contains("REVOKE") {
        return ProviderErrorKind::ConsentRevoked;
    }
    if status == 429 || upper.contains("RATE_LIMIT") {
        return ProviderErrorKind::RateLimit;
    }
    if (300..400).contains(&status) {
        return ProviderErrorKind::InvalidResponse;
    }
    if status == 404 {
        return ProviderErrorKind::NotFound;
    }
    if status == 401 || status == 403 {
        return ProviderErrorKind::Auth;
    }
    if status == 408 || status == 409 || status >= 500 {
        return ProviderErrorKind::Transient;
    }
    if upper.contains("LOGIN")
        || upper.contains("INVALID_CREDENTIAL")
        || upper.contains("UNAUTHORIZED")
    {
        return ProviderErrorKind::Auth;
    }
    if status == 400 || status == 422 {
        return ProviderErrorKind::InvalidResponse;
    }
    ProviderErrorKind::Other
}

fn classify_response(status: u16, text: &str) -> ProviderError {
    let mut code_description = String::new();
    if let Ok(Value::Object(body)) = serde_json::from_str::<Value>(text) {
        let raw = body
            .get("codeDescription")
            .or_else(|| body.get("code_description"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !raw.is_empty()
            && raw.len() <= 80
            && raw
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ' ' | '-'))
        {
            code_description = raw.to_string();
        }
    }
    let kind = classify_kind(status, &code_description);
    let code = if code_description.is_empty() {
        default_error_code(&kind).to_string()
    } else {
        code_description.to_ascii_uppercase().replace(' ', "_")
    };
    ProviderError::new(kind.clone(), &code, kind_message(&kind))
}

fn encode_segment(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

// ---------- Cliente HTTP da Pluggy ----------

struct PluggyClient {
    base_url: String,
    client_id: Zeroizing<String>,
    client_secret: Zeroizing<String>,
    http: reqwest::blocking::Client,
    api_key: Option<Zeroizing<String>>,
    api_key_expires_at: Option<DateTime<Utc>>,
}

impl PluggyClient {
    fn new(base_url: &str, client_id: &str, client_secret: &str) -> Result<Self, ProviderError> {
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(format!("Patrimonio/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| {
                ProviderError::new(
                    ProviderErrorKind::Configuration,
                    "CLIENT_BUILD_FAILED",
                    "Não foi possível iniciar o cliente HTTP da Pluggy.",
                )
            })?;
        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            client_id: Zeroizing::new(client_id.to_string()),
            client_secret: Zeroizing::new(client_secret.to_string()),
            http,
            api_key: None,
            api_key_expires_at: None,
        })
    }

    fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
        api_key: Option<&str>,
    ) -> Result<(u16, String), ProviderError> {
        let mut url = reqwest::Url::parse(&format!("{}{}", self.base_url, path)).map_err(|_| {
            ProviderError::new(
                ProviderErrorKind::Configuration,
                "PLUGGY_INVALID_URL",
                "URL da Pluggy inválida.",
            )
        })?;
        if !query.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (key, value) in query {
                pairs.append_pair(key, value);
            }
        }
        let mut request = self
            .http
            .request(method, url)
            .header("Accept", "application/json");
        if let Some(key) = api_key {
            request = request.header("X-API-KEY", key);
        }
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().map_err(|error| {
            let code = if error.is_timeout() {
                "PLUGGY_TIMEOUT"
            } else {
                "PLUGGY_UNAVAILABLE"
            };
            ProviderError::new(
                ProviderErrorKind::Transient,
                code,
                "Não foi possível contatar a Pluggy. Tente novamente em instantes.",
            )
        })?;
        let status = response.status().as_u16();
        let text = read_limited(response).map_err(|_| {
            ProviderError::new(
                ProviderErrorKind::InvalidResponse,
                "PROVIDER_RESPONSE_TOO_LARGE",
                "O provedor retornou uma resposta inválida.",
            )
        })?;
        Ok((status, text))
    }

    fn ensure_api_key(&mut self, force_renew: bool) -> Result<String, ProviderError> {
        let now = Utc::now();
        if !force_renew {
            if let (Some(key), Some(expires_at)) = (&self.api_key, self.api_key_expires_at) {
                if expires_at - now > ChronoDuration::minutes(RENEWAL_MARGIN_MINUTES) {
                    return Ok(key.as_str().to_string());
                }
            }
        }
        let body = json!({
            "clientId": self.client_id.as_str(),
            "clientSecret": self.client_secret.as_str(),
        });
        let (status, text) = self.send(reqwest::Method::POST, "/auth", &[], Some(&body), None)?;
        if status >= 300 {
            return Err(classify_response(status, &text));
        }
        let body: Value = serde_json::from_str(&text).map_err(|_| {
            ProviderError::new(
                ProviderErrorKind::InvalidResponse,
                "PLUGGY_INVALID_AUTH_RESPONSE",
                "O provedor retornou uma resposta inválida.",
            )
        })?;
        let api_key = body
            .get("apiKey")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                ProviderError::new(
                    ProviderErrorKind::InvalidResponse,
                    "PLUGGY_INVALID_AUTH_RESPONSE",
                    "O provedor retornou uma resposta inválida.",
                )
            })?
            .to_string();
        let expires_at = jwt_expiry(&api_key)
            .unwrap_or_else(|| now + ChronoDuration::hours(API_KEY_FALLBACK_HOURS));
        self.api_key = Some(Zeroizing::new(api_key.clone()));
        self.api_key_expires_at = Some(expires_at);
        Ok(api_key)
    }

    fn request_json(
        &mut self,
        method: reqwest::Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> Result<Value, ProviderError> {
        let api_key = self.ensure_api_key(false)?;
        let (mut status, mut text) =
            self.send(method.clone(), path, query, body, Some(&api_key))?;
        if status == 401 || status == 403 {
            let renewed = self.ensure_api_key(true)?;
            let retry = self.send(method, path, query, body, Some(&renewed))?;
            status = retry.0;
            text = retry.1;
        }
        if status >= 300 {
            return Err(classify_response(status, &text));
        }
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text).map_err(|_| invalid_response_error())
    }

    fn get_paged(
        &mut self,
        path: &str,
        params: &[(&str, &str)],
    ) -> Result<Vec<Value>, ProviderError> {
        let mut collected: Vec<Value> = Vec::new();
        let mut page = 1usize;
        loop {
            if page > MAX_PAGES {
                return Err(ProviderError::new(
                    ProviderErrorKind::InvalidResponse,
                    "PAGINATION_LIMIT_EXCEEDED",
                    "O provedor retornou uma resposta inválida.",
                ));
            }
            let mut query: Vec<(&str, String)> = params
                .iter()
                .map(|(key, value)| (*key, value.to_string()))
                .collect();
            query.push(("page", page.to_string()));
            query.push(("pageSize", PAGE_SIZE.to_string()));
            let data = self.request_json(reqwest::Method::GET, path, &query, None)?;
            let results = results_of(&data)?;
            let count = results.len();
            collected.extend(results);
            let total_pages = data
                .get("totalPages")
                .and_then(Value::as_f64)
                .map(|value| value as u64);
            if let Some(total_pages) = total_pages {
                if page as u64 >= total_pages {
                    return Ok(collected);
                }
            } else if count < PAGE_SIZE {
                return Ok(collected);
            }
            page += 1;
        }
    }

    fn get_cursor(
        &mut self,
        path: &str,
        params: &[(&str, &str)],
    ) -> Result<Vec<Value>, ProviderError> {
        let mut collected: Vec<Value> = Vec::new();
        let mut seen_cursors: HashSet<String> = HashSet::new();
        let mut after: Option<String> = None;
        let mut pages = 0usize;
        loop {
            pages += 1;
            if pages > MAX_PAGES {
                return Err(ProviderError::new(
                    ProviderErrorKind::InvalidResponse,
                    "PAGINATION_LIMIT_EXCEEDED",
                    "O provedor retornou uma resposta inválida.",
                ));
            }
            let mut query: Vec<(&str, String)> = params
                .iter()
                .map(|(key, value)| (*key, value.to_string()))
                .collect();
            if let Some(cursor) = &after {
                query.push(("after", cursor.clone()));
            }
            let data = self.request_json(reqwest::Method::GET, path, &query, None)?;
            collected.extend(results_of(&data)?);
            let next = data
                .get("next")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
            let Some(next_url) = next else {
                return Ok(collected);
            };
            let parsed = reqwest::Url::parse(&next_url)
                .or_else(|_| {
                    reqwest::Url::parse(&format!("{}/", self.base_url))
                        .and_then(|base| base.join(&next_url))
                })
                .map_err(|_| {
                    ProviderError::new(
                        ProviderErrorKind::InvalidResponse,
                        "PROVIDER_INVALID_CURSOR",
                        "O provedor retornou uma resposta inválida.",
                    )
                })?;
            let next_after = parsed
                .query_pairs()
                .find(|(key, value)| key == "after" && !value.is_empty())
                .map(|(_, value)| value.to_string())
                .ok_or_else(|| {
                    ProviderError::new(
                        ProviderErrorKind::InvalidResponse,
                        "PROVIDER_INVALID_CURSOR",
                        "O provedor retornou uma resposta inválida.",
                    )
                })?;
            if !seen_cursors.insert(next_after.clone()) {
                return Err(ProviderError::new(
                    ProviderErrorKind::InvalidResponse,
                    "PAGINATION_LOOP_DETECTED",
                    "O provedor retornou uma resposta inválida.",
                ));
            }
            after = Some(next_after);
        }
    }

    fn create_connect_token(
        &mut self,
        item_id: Option<&str>,
        products: &[String],
    ) -> Result<String, ProviderError> {
        let mut options = Map::new();
        if !products.is_empty() {
            options.insert("products".into(), json!(products));
        }
        let mut body = Map::new();
        if let Some(item_id) = item_id.map(str::trim).filter(|value| !value.is_empty()) {
            body.insert("itemId".into(), json!(item_id));
        }
        if !options.is_empty() {
            body.insert("options".into(), Value::Object(options));
        }
        let body_value = Value::Object(body);
        let payload = if body_value.as_object().map(|m| m.is_empty()).unwrap_or(true) {
            None
        } else {
            Some(&body_value)
        };
        let data = self.request_json(reqwest::Method::POST, "/connect_token", &[], payload)?;
        let data = unwrap_data(data)?;
        data.get("accessToken")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .ok_or_else(|| {
                ProviderError::new(
                    ProviderErrorKind::InvalidResponse,
                    "PLUGGY_INVALID_CONNECT_TOKEN_RESPONSE",
                    "O provedor retornou uma resposta inválida.",
                )
            })
    }

    fn list_connectors(&mut self) -> Result<Vec<Value>, ProviderError> {
        self.get_paged("/connectors", &[("countries", "BR")])
    }

    fn get_connector(&mut self, connector_id: &str) -> Result<Value, ProviderError> {
        let numeric = connector_id.trim().parse::<i64>().map_err(|_| {
            ProviderError::new(
                ProviderErrorKind::NotFound,
                "CONNECTOR_NOT_FOUND",
                "Instituição não encontrada no catálogo da Pluggy.",
            )
        })?;
        let value = self.request_json(
            reqwest::Method::GET,
            &format!("/connectors/{numeric}"),
            &[],
            None,
        )?;
        unwrap_data(value)
    }

    fn get_item(&mut self, item_id: &str) -> Result<Value, ProviderError> {
        let value = self.request_json(
            reqwest::Method::GET,
            &format!("/items/{}", encode_segment(item_id)),
            &[],
            None,
        )?;
        unwrap_data(value)
    }

    fn delete_item(&mut self, item_id: &str) -> Result<(), ProviderError> {
        self.request_json(
            reqwest::Method::DELETE,
            &format!("/items/{}", encode_segment(item_id)),
            &[],
            None,
        )?;
        Ok(())
    }

    fn list_accounts(&mut self, item_id: &str) -> Result<Vec<Value>, ProviderError> {
        self.get_paged("/accounts", &[("itemId", item_id)])
    }

    fn list_bills(&mut self, account_id: &str) -> Result<Vec<Value>, ProviderError> {
        self.get_paged("/bills", &[("accountId", account_id)])
    }

    fn list_transactions(
        &mut self,
        account_id: &str,
        date_from: &str,
    ) -> Result<Vec<Value>, ProviderError> {
        self.get_cursor(
            "/v2/transactions",
            &[("accountId", account_id), ("dateFrom", date_from)],
        )
    }

    fn list_investments(&mut self, item_id: &str) -> Result<Vec<Value>, ProviderError> {
        self.get_cursor("/v2/investments", &[("itemId", item_id)])
    }

    fn list_loans(&mut self, item_id: &str) -> Result<Vec<Value>, ProviderError> {
        self.get_paged("/loans", &[("itemId", item_id)])
    }
}

fn results_of(data: &Value) -> Result<Vec<Value>, ProviderError> {
    if let Some(array) = data.as_array() {
        return Ok(array.clone());
    }
    if let Some(object) = data.as_object() {
        if let Some(array) = object.get("results").and_then(Value::as_array) {
            return Ok(array.clone());
        }
    }
    Err(invalid_response_error())
}

fn unwrap_data(value: Value) -> Result<Value, ProviderError> {
    if let Value::Object(map) = &value {
        if map.len() == 1 {
            if let Some(inner) = map.get("data") {
                if inner.is_object() {
                    return Ok(inner.clone());
                }
            }
        }
        return Ok(value);
    }
    Err(invalid_response_error())
}

pub(crate) fn products_for_permissions(permissions: &[String]) -> Vec<String> {
    let mut products: Vec<String> = Vec::new();
    let has = |permission: &str| permissions.iter().any(|item| item == permission);
    if has("accounts") || has("transactions") || has("cards") || has("loans") {
        products.push("ACCOUNTS".to_string());
    }
    for (permission, product) in PRODUCT_BY_PERMISSION {
        if matches!(
            permission,
            "transactions" | "cards" | "loans" | "investments"
        ) && has(permission)
        {
            products.push(product.to_string());
        }
    }
    products
}

// ---------- Normalização (espelha o gateway) ----------

fn decimal_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// Retorna `(negativo, dígitos sem zeros à esquerda, escala)` onde o valor é
/// `(-1)^negativo * dígitos * 10^-escala`. aceita notação científica.
fn parse_decimal_text(text: &str) -> Option<(bool, String, i32)> {
    let text = text.trim();
    let first = text.chars().next()?;
    let (negative, rest) = match first {
        '-' => (true, &text[1..]),
        '+' => (false, &text[1..]),
        _ => (false, text),
    };
    let (mantissa, exponent) = match rest.find(['e', 'E']) {
        Some(position) => {
            let exponent: i32 = rest[position + 1..].parse().ok()?;
            (&rest[..position], exponent)
        }
        None => (rest, 0),
    };
    let (int_part, frac_part) = match mantissa.find('.') {
        Some(position) => (&mantissa[..position], &mantissa[position + 1..]),
        None => (mantissa, ""),
    };
    if int_part.is_empty() && frac_part.is_empty() {
        return None;
    }
    if !int_part.chars().all(|c| c.is_ascii_digit())
        || !frac_part.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let digits = format!("{int_part}{frac_part}");
    let trimmed = digits.trim_start_matches('0');
    if trimmed.is_empty() {
        return Some((false, "0".to_string(), 0));
    }
    if trimmed.len() > 38 {
        return None;
    }
    let scale = frac_part.len() as i32 - exponent;
    if !(-64..=64).contains(&scale) {
        return None;
    }
    Some((negative, trimmed.to_string(), scale))
}

fn signed_from_u128(negative: bool, value: u128) -> Option<i64> {
    let signed = i128::try_from(value).ok()?;
    let signed = if negative { -signed } else { signed };
    i64::try_from(signed).ok()
}

fn to_cents_value(value: &Value) -> Option<i64> {
    let (negative, digits, scale) = parse_decimal_text(&decimal_text(value)?)?;
    let mut coeff = digits.parse::<u128>().ok()?;
    let shift = 2 - scale;
    if shift >= 0 {
        let multiplier = 10u128.checked_pow(shift as u32)?;
        coeff = coeff.checked_mul(multiplier)?;
    } else {
        let divisor = 10u128.checked_pow((-shift) as u32)?;
        let quotient = coeff / divisor;
        let remainder = coeff % divisor;
        coeff = quotient
            + if remainder.saturating_mul(2) >= divisor {
                1
            } else {
                0
            };
    }
    signed_from_u128(negative, coeff)
}

fn to_cents(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    if matches!(value, Value::Null | Value::Bool(_)) {
        return None;
    }
    to_cents_value(value)
}

fn cents_or_zero(value: Option<&Value>) -> i64 {
    to_cents(value).unwrap_or(0)
}

fn int_or_none(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    if matches!(value, Value::Null | Value::Bool(_)) {
        return None;
    }
    let (negative, digits, scale) = parse_decimal_text(&decimal_text(value)?)?;
    let coeff = digits.parse::<u128>().ok()?;
    let amount = if scale <= 0 {
        coeff.checked_mul(10u128.checked_pow((-scale) as u32)?)?
    } else {
        let divisor = 10u128.checked_pow(scale as u32)?;
        coeff / divisor
    };
    signed_from_u128(negative, amount)
}

fn decimal_str(value: Option<&Value>) -> Option<String> {
    let value = value?;
    if matches!(value, Value::Null | Value::Bool(_)) {
        return None;
    }
    let (negative, digits, mut scale) = parse_decimal_text(&decimal_text(value)?)?;
    let mut coeff = digits;
    if coeff == "0" {
        return Some("0".into());
    }
    while scale > 0 && coeff.ends_with('0') {
        coeff.pop();
        scale -= 1;
    }
    if coeff.is_empty() {
        return Some("0".into());
    }
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if scale <= 0 {
        out.push_str(&coeff);
        for _ in 0..(-scale) {
            out.push('0');
        }
    } else {
        let scale_usize = scale as usize;
        if coeff.len() <= scale_usize {
            out.push_str("0.");
            for _ in 0..(scale_usize - coeff.len()) {
                out.push('0');
            }
            out.push_str(&coeff);
        } else {
            let split = coeff.len() - scale_usize;
            out.push_str(&coeff[..split]);
            out.push('.');
            out.push_str(&coeff[split..]);
        }
    }
    Some(out)
}

fn civil_date_text(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() < 10 || !text.is_char_boundary(10) {
        return None;
    }
    let candidate = &text[..10];
    let bytes = candidate.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return None;
    }
    NaiveDate::parse_from_str(candidate, "%Y-%m-%d").ok()?;
    Some(candidate.to_string())
}

fn civil_date(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => civil_date_text(text),
        _ => None,
    }
}

fn day_of_month_str(value: Option<&str>) -> Option<u32> {
    let civil = civil_date_text(value?)?;
    civil[8..10].parse::<u32>().ok()
}

fn day_of_month(value: Option<&Value>) -> Option<u32> {
    let civil = civil_date(value)?;
    day_of_month_str(Some(civil.as_str()))
}

fn str_or_none(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(if *flag { "True" } else { "False" }.to_string()),
        _ => None,
    }
}

fn id_string(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(text) => {
            if text.is_empty() {
                None
            } else {
                Some(text.clone())
            }
        }
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(if *flag { "True" } else { "False" }.to_string()),
        other => Some(other.to_string()),
    }
}

fn first_present<'a>(map: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for key in keys {
        if let Some(value) = map.get(*key) {
            if !value.is_null() {
                return Some(value);
            }
        }
    }
    None
}

fn currency(map: &Map<String, Value>) -> String {
    let raw = first_present(
        map,
        &["currencyCode", "currency", "totalAmountCurrencyCode"],
    )
    .and_then(Value::as_str)
    .unwrap_or("");
    let code = raw.trim().to_ascii_uppercase();
    if code.is_empty() {
        "BRL".into()
    } else {
        code
    }
}

fn upper_field(map: &Map<String, Value>, key: &str) -> String {
    map.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase()
}

fn is_card_account(map: &Map<String, Value>) -> bool {
    upper_field(map, "type") == "CREDIT" || upper_field(map, "subtype") == "CREDIT_CARD"
}

fn account_kind(map: &Map<String, Value>) -> String {
    let currency = currency(map);
    let subtype = upper_field(map, "subtype");
    let account_type = upper_field(map, "type");
    if currency != "BRL"
        || subtype.contains("INTERNATIONAL")
        || account_type.contains("INTERNATIONAL")
    {
        return "international".into();
    }
    if subtype.contains("SAVINGS") {
        return "savings".into();
    }
    if subtype.contains("PAYMENT") || account_type == "PAYMENT_ACCOUNT" {
        return "payment".into();
    }
    if subtype.contains("CHECKING") {
        return "checking".into();
    }
    if account_type == "BANK" {
        return "checking".into();
    }
    "other".into()
}

fn normalize_account(raw: &Map<String, Value>) -> Option<ExtAccount> {
    let external_id = id_string(raw.get("id"))?;
    let name = str_or_none(raw.get("name"))
        .or_else(|| str_or_none(raw.get("marketingName")))
        .unwrap_or_else(|| "Conta".into());
    Some(ExtAccount {
        external_id,
        name,
        kind: account_kind(raw),
        currency: currency(raw),
        balance: Some(cents_or_zero(raw.get("balance"))),
        owner: str_or_none(raw.get("owner")),
        number: str_or_none(raw.get("number")),
    })
}

fn normalize_bill(raw: &Map<String, Value>) -> Option<Value> {
    let id = id_string(raw.get("id"))?;
    let mut payments: Vec<Value> = Vec::new();
    if let Some(list) = raw.get("payments").and_then(Value::as_array) {
        for payment in list {
            let Some(payment) = payment.as_object() else {
                continue;
            };
            let Some(payment_id) = id_string(payment.get("id")) else {
                continue;
            };
            let amount = to_cents(payment.get("amount"));
            let pay_date = civil_date(first_present(payment, &["paymentDate", "date"]));
            if let (Some(amount), Some(pay_date)) = (amount, pay_date) {
                payments.push(json!({
                    "id": payment_id,
                    "date": pay_date,
                    "amount": amount.saturating_abs(),
                }));
            }
        }
    }
    Some(json!({
        "id": id,
        "dueDate": civil_date(raw.get("dueDate")),
        "total": cents_or_zero(raw.get("totalAmount")),
        "currency": currency(raw),
        "payments": payments,
    }))
}

fn normalize_card(
    raw: &Map<String, Value>,
    bills_raw: &[Value],
    bills: Vec<Value>,
) -> Option<ExtCard> {
    let external_id = id_string(raw.get("id"))?;
    let empty = Map::new();
    let credit = raw
        .get("creditData")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let mut brand = str_or_none(credit.get("brand")).map(|value| value.to_ascii_uppercase());
    if brand.as_deref() == Some("OTHER") {
        brand = str_or_none(credit.get("brandAdditionalInfo"))
            .map(|value| value.to_ascii_uppercase())
            .filter(|value| !value.is_empty());
    }
    let number_text = match raw.get("number") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    };
    let digits: String = number_text.chars().filter(|c| c.is_ascii_digit()).collect();
    let last4 = if digits.len() >= 4 {
        Some(digits[digits.len() - 4..].to_string())
    } else if !digits.is_empty() {
        Some(digits)
    } else {
        None
    };
    let mut closing_day = day_of_month(credit.get("balanceCloseDate"));
    if closing_day.is_none() {
        for bill in bills_raw {
            if let Some(bill) = bill.as_object() {
                closing_day = day_of_month(bill.get("billClosingDate"));
                if closing_day.is_some() {
                    break;
                }
            }
        }
    }
    let mut due_day = day_of_month(credit.get("balanceDueDate"));
    if due_day.is_none() && !bills.is_empty() {
        let due_dates: Vec<String> = bills
            .iter()
            .filter_map(|bill| bill.get("dueDate").and_then(Value::as_str))
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .collect();
        if let Some(max_date) = due_dates.into_iter().max() {
            due_day = day_of_month_str(Some(max_date.as_str()));
        }
    }
    let name = str_or_none(raw.get("name"))
        .or_else(|| str_or_none(raw.get("marketingName")))
        .unwrap_or_else(|| "Cartão".into());
    Some(ExtCard {
        external_id,
        name,
        currency: currency(raw),
        limit: to_cents(credit.get("creditLimit")),
        balance: Some(to_cents(raw.get("balance")).unwrap_or(0)),
        brand,
        last4,
        closing_day,
        due_day,
        bills,
    })
}

fn normalize_investment(raw: &Map<String, Value>) -> Option<ExtInvestment> {
    let external_id = id_string(raw.get("id"))?;
    Some(ExtInvestment {
        external_id,
        name: str_or_none(raw.get("name")).unwrap_or_else(|| "Investimento".into()),
        kind_type: str_or_none(raw.get("type")).unwrap_or_default(),
        subtype: str_or_none(raw.get("subtype")),
        code: str_or_none(raw.get("code")),
        isin: str_or_none(raw.get("isin")),
        currency: currency(raw),
        balance: Some(cents_or_zero(raw.get("balance"))),
        quantity: decimal_str(raw.get("quantity")),
        unit_price: decimal_str(raw.get("value")),
        amount_original: to_cents(raw.get("amountOriginal")),
        amount_withdrawal: to_cents(raw.get("amountWithdrawal")),
        due_date: civil_date(raw.get("dueDate")),
        rate_type: str_or_none(raw.get("rateType")),
        rate: decimal_str(raw.get("rate")),
        fixed_annual_rate: decimal_str(raw.get("fixedAnnualRate")),
        issuer: str_or_none(raw.get("issuer")),
        owner: str_or_none(raw.get("owner")),
        reference_date: civil_date(raw.get("date")),
    })
}

fn rate_bps_from_percent(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    if matches!(value, Value::Null | Value::Bool(_)) {
        return None;
    }
    let bps = to_cents_value(value)?;
    if (0..=100_000).contains(&bps) {
        Some(bps)
    } else {
        None
    }
}

fn loan_annual_rate_bps(merged: &Map<String, Value>) -> Option<i64> {
    let direct = int_or_none(first_present(
        merged,
        &["annualRateBps", "annualInterestRateBps", "interestRateBps"],
    ));
    if let Some(direct) = direct {
        if (0..=100_000).contains(&direct) {
            return Some(direct);
        }
    }
    let percent = first_present(
        merged,
        &[
            "annualRatePercent",
            "annualInterestRatePercent",
            "fixedAnnualRate",
            "annualRate",
            "interestRate",
        ],
    );
    rate_bps_from_percent(percent)
}

fn normalize_loan(raw: &Map<String, Value>) -> Option<ExtLoan> {
    let external_id = id_string(raw.get("id"))?;
    let mut merged = raw
        .get("creditData")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (key, value) in raw {
        merged.insert(key.clone(), value.clone());
    }
    let principal = to_cents(first_present(
        &merged,
        &[
            "principal",
            "principalAmount",
            "disbursedAmount",
            "amount",
            "totalAmount",
        ],
    ));
    let outstanding = to_cents(first_present(
        &merged,
        &[
            "outstandingBalance",
            "outstanding",
            "debtBalance",
            "balance",
        ],
    ))
    .map(i64::saturating_abs);
    let mut term = int_or_none(first_present(
        &merged,
        &[
            "termMonths",
            "loanTermMonths",
            "totalInstallments",
            "installments",
            "numberOfInstallments",
            "installmentCount",
        ],
    ));
    if let Some(value) = term {
        if !(0 < value && value <= 600) {
            term = None;
        }
    }
    let paid = int_or_none(first_present(
        &merged,
        &["paidInstallments", "installmentsPaid", "currentInstallment"],
    ));
    let start = civil_date(first_present(
        &merged,
        &[
            "startDate",
            "disbursementDate",
            "disbursedDate",
            "contractDate",
            "date",
        ],
    ));
    let next_due = civil_date(first_present(
        &merged,
        &["nextDueDate", "nextPaymentDate", "firstDueDate"],
    ));
    let final_due = civil_date(first_present(
        &merged,
        &["finalDueDate", "maturityDate", "dueDate"],
    ));
    let mut due_day = int_or_none(first_present(&merged, &["dueDay", "paymentDay"]))
        .filter(|value| (1..=31).contains(value));
    if due_day.is_none() {
        due_day = day_of_month_str(next_due.as_deref())
            .or_else(|| day_of_month_str(start.as_deref()))
            .map(i64::from);
    }
    let system = str_or_none(first_present(&merged, &["system", "amortizationSystem"]))
        .map(|value| value.to_ascii_lowercase())
        .filter(|value| value == "price" || value == "sac");
    let name = str_or_none(merged.get("name"))
        .or_else(|| str_or_none(merged.get("marketingName")))
        .unwrap_or_else(|| "Operação de crédito".into());
    Some(ExtLoan {
        external_id,
        name: Some(name),
        account_external_id: str_or_none(first_present(&merged, &["accountId", "account_id"])),
        kind_type: str_or_none(first_present(
            &merged,
            &["type", "subtype", "loanType", "creditType"],
        )),
        principal,
        outstanding_balance: outstanding,
        annual_rate_bps: loan_annual_rate_bps(&merged).map(|value| value.to_string()),
        term_months: term,
        paid_installments: paid,
        system,
        currency: currency(&merged),
        start_date: start,
        due_day,
        next_due_date: next_due,
        final_due_date: final_due,
        status: str_or_none(merged.get("status")),
    })
}

fn normalize_transaction(
    raw: &Map<String, Value>,
    account_external_id: &str,
    is_card: bool,
) -> Option<ExtTransaction> {
    let external_id = id_string(raw.get("id"))?;
    let status = raw
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    if !status.is_empty() && status != "POSTED" {
        return None;
    }
    let date = civil_date(raw.get("date"))?;
    let cents = to_cents(raw.get("amount"))?;
    if cents == 0 {
        return None;
    }
    let direction = if is_card {
        if cents > 0 {
            "debit"
        } else {
            "credit"
        }
    } else {
        match upper_field(raw, "type").as_str() {
            "DEBIT" => "debit",
            "CREDIT" => "credit",
            _ => {
                if cents < 0 {
                    "debit"
                } else {
                    "credit"
                }
            }
        }
    };
    let empty = Map::new();
    let metadata = raw
        .get("creditCardMetadata")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let description = str_or_none(raw.get("description"))
        .or_else(|| str_or_none(raw.get("descriptionRaw")))
        .unwrap_or_else(|| "Sem descrição".into());
    Some(ExtTransaction {
        external_id,
        account_external_id: account_external_id.to_string(),
        card_external_id: None,
        date,
        description,
        amount: cents.saturating_abs(),
        direction: direction.to_string(),
        operation_type: str_or_none(raw.get("operationType")),
        installment_number: int_or_none(metadata.get("installmentNumber")),
        total_installments: int_or_none(metadata.get("totalInstallments")),
        bill_id: str_or_none(metadata.get("billId")),
    })
}

fn supports_from_products(products: Option<&Value>) -> Vec<String> {
    let mut available: HashSet<String> = HashSet::new();
    if let Some(list) = products.and_then(Value::as_array) {
        for item in list {
            if let Some(text) = item.as_str() {
                available.insert(text.trim().to_ascii_uppercase());
            }
        }
    }
    PRODUCT_BY_PERMISSION
        .iter()
        .filter(|(_, product)| available.contains(*product))
        .map(|(permission, _)| (*permission).to_string())
        .collect()
}

fn normalize_connector(raw: &Map<String, Value>) -> Option<Institution> {
    let id = id_string(raw.get("id"))?;
    let is_sandbox = raw
        .get("isSandbox")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let is_open_finance = raw
        .get("isOpenFinance")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let note = if is_sandbox {
        "Conector sandbox da Pluggy, para testes com dados sintéticos."
    } else if is_open_finance {
        "Open Finance Brasil via Pluggy."
    } else {
        "Conector direto da Pluggy (não é Open Finance regulado)."
    };
    Some(Institution {
        id,
        name: str_or_none(raw.get("name")).unwrap_or_else(|| "Instituição".into()),
        provider: "pluggy".into(),
        is_sandbox,
        supports: supports_from_products(raw.get("products")),
        note: note.into(),
    })
}

// ---------- Provedor direto ----------

#[derive(Debug, Clone, Default)]
pub(crate) struct PluggyItemInfo {
    pub connector_id: Option<String>,
    pub connector_name: Option<String>,
    pub status: String,
    pub execution_status: String,
    pub consent_expires_at: Option<String>,
}

fn parse_item(value: Value) -> Result<PluggyItemInfo, ProviderError> {
    let map = value.as_object().ok_or_else(invalid_response_error)?;
    let connector = map.get("connector").and_then(Value::as_object);
    Ok(PluggyItemInfo {
        connector_id: connector.and_then(|item| id_string(item.get("id"))),
        connector_name: connector.and_then(|item| str_or_none(item.get("name"))),
        status: str_or_none(map.get("status")).unwrap_or_default(),
        execution_status: str_or_none(map.get("executionStatus")).unwrap_or_default(),
        consent_expires_at: str_or_none(map.get("consentExpiresAt")),
    })
}

fn reconnect_status(reason: &str, expires_at: Option<String>) -> ProviderAuthStatus {
    ProviderAuthStatus {
        status: "reconnect_required".into(),
        authorization_url: None,
        expires_at,
        reason: Some(reason.to_string()),
    }
}

fn status_from_item(item: &PluggyItemInfo) -> ProviderAuthStatus {
    let status = item.status.trim().to_ascii_uppercase();
    let execution = item.execution_status.trim().to_ascii_uppercase();
    let consent_expires = item
        .consent_expires_at
        .clone()
        .filter(|value| !value.trim().is_empty());
    let expired_now = consent_expires
        .as_deref()
        .and_then(parse_rfc3339)
        .map(|expires| expires <= Utc::now())
        .unwrap_or(false);
    if execution == "USER_AUTHORIZATION_EXPIRED"
        || (expired_now && matches!(status.as_str(), "UPDATED" | "LOGIN_ERROR" | "OUTDATED"))
    {
        return reconnect_status("consent_expired", consent_expires);
    }
    if execution == "USER_AUTHORIZATION_REVOKED" {
        return reconnect_status("consent_revoked", consent_expires);
    }
    if status == "LOGIN_ERROR" {
        return reconnect_status("login_error", consent_expires);
    }
    let (status_label, reason) = match status.as_str() {
        "UPDATED" | "UPDATING" => ("active", None),
        "WAITING_USER_INPUT" => ("active", Some("waiting_user_input")),
        "WAITING_USER_ACTION" => ("active", Some("waiting_user_action")),
        "OUTDATED" => {
            if matches!(
                execution.as_str(),
                "INVALID_CREDENTIALS_MFA" | "USER_INPUT_TIMEOUT" | "ACCOUNT_NEEDS_ACTION"
            ) {
                return reconnect_status("login_error", consent_expires);
            }
            ("active", None)
        }
        _ => ("pending_authorization", None),
    };
    ProviderAuthStatus {
        status: status_label.into(),
        authorization_url: None,
        expires_at: consent_expires,
        reason: reason.map(str::to_string),
    }
}

fn add_warning_once(warnings: &mut Vec<String>, message: impl Into<String>) {
    let message = message.into();
    if !warnings.contains(&message) {
        warnings.push(message);
    }
}

pub struct PluggyDirectProvider {
    client: Mutex<PluggyClient>,
}

impl PluggyDirectProvider {
    pub fn new(
        base_url: &str,
        client_id: &str,
        client_secret: &str,
    ) -> Result<Self, ProviderError> {
        Ok(Self {
            client: Mutex::new(PluggyClient::new(base_url, client_id, client_secret)?),
        })
    }

    fn with_client<T>(
        &self,
        action: impl FnOnce(&mut PluggyClient) -> Result<T, ProviderError>,
    ) -> Result<T, ProviderError> {
        let mut guard = self.client.lock().map_err(|_| {
            ProviderError::new(
                ProviderErrorKind::Other,
                "PLUGGY_CLIENT_LOCKED",
                "Não foi possível acessar o cliente da Pluggy.",
            )
        })?;
        action(&mut guard)
    }

    pub fn test_connection(&self) -> Result<(), ProviderError> {
        self.with_client(|client| {
            client.ensure_api_key(true)?;
            Ok(())
        })
    }

    pub fn connector_info(&self, institution_id: &str) -> Result<(String, bool), ProviderError> {
        let value = self.with_client(|client| client.get_connector(institution_id))?;
        let map = value.as_object().ok_or_else(invalid_response_error)?;
        let name = str_or_none(map.get("name")).unwrap_or_default();
        let is_sandbox = map
            .get("isSandbox")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok((name, is_sandbox))
    }

    pub fn create_connect_token(
        &self,
        item_id: Option<&str>,
        permissions: &[String],
    ) -> Result<String, ProviderError> {
        let products = products_for_permissions(permissions);
        self.with_client(|client| client.create_connect_token(item_id, &products))
    }

    pub fn get_item_info(&self, item_id: &str) -> Result<PluggyItemInfo, ProviderError> {
        self.with_client(|client| client.get_item(item_id).and_then(parse_item))
    }
}

impl FinancialProvider for PluggyDirectProvider {
    fn provider_id(&self) -> &str {
        "pluggy"
    }

    fn catalog(&self) -> Result<Vec<Institution>, ProviderError> {
        let connectors = self.with_client(|client| client.list_connectors())?;
        let mut out = Vec::new();
        for connector in connectors {
            if let Some(map) = connector.as_object() {
                if map.get("id").map(|id| !id.is_null()).unwrap_or(false) {
                    if let Some(institution) = normalize_connector(map) {
                        out.push(institution);
                    }
                }
            }
        }
        Ok(out)
    }

    fn create_connection(
        &self,
        institution_id: &str,
        _permissions: &[String],
    ) -> Result<ProviderConnectionCreated, ProviderError> {
        // Valida o conector antes de criar a conexão local; o Connect Token
        // só é emitido quando o assistente for aberto.
        self.with_client(|client| client.get_connector(institution_id))?;
        Ok(ProviderConnectionCreated {
            provider_connection_id: String::new(),
            authorization_url: None,
            status: "pending_authorization".into(),
        })
    }

    fn authorization_status(
        &self,
        conn: &ProviderConnectionRef,
    ) -> Result<ProviderAuthStatus, ProviderError> {
        let item_id = conn
            .provider_connection_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let Some(item_id) = item_id else {
            return Ok(ProviderAuthStatus {
                status: "pending_authorization".into(),
                authorization_url: None,
                expires_at: None,
                reason: None,
            });
        };
        let item = match self.get_item_info(item_id) {
            Ok(item) => item,
            Err(error) => {
                return match error.kind {
                    ProviderErrorKind::NotFound => Ok(reconnect_status("item_not_found", None)),
                    ProviderErrorKind::ConsentExpired => {
                        Ok(reconnect_status("consent_expired", None))
                    }
                    ProviderErrorKind::ConsentRevoked => {
                        Ok(reconnect_status("consent_revoked", None))
                    }
                    ProviderErrorKind::Auth => Ok(reconnect_status("login_error", None)),
                    _ => Err(error),
                };
            }
        };
        Ok(status_from_item(&item))
    }

    fn reconnect(
        &self,
        conn: &ProviderConnectionRef,
    ) -> Result<ProviderConnectionCreated, ProviderError> {
        Ok(ProviderConnectionCreated {
            provider_connection_id: conn.provider_connection_id.clone().unwrap_or_default(),
            authorization_url: None,
            status: "pending_authorization".into(),
        })
    }

    fn revoke(&self, conn: &ProviderConnectionRef) -> Result<(), ProviderError> {
        let item_id = conn
            .provider_connection_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let Some(item_id) = item_id else {
            return Ok(());
        };
        match self.with_client(|client| client.delete_item(item_id)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind == ProviderErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn sync_snapshot(
        &self,
        conn: &ProviderConnectionRef,
        _sync_sequence: u64,
    ) -> Result<NormalizedSnapshot, ProviderError> {
        let item_id = conn
            .provider_connection_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                ProviderError::new(
                    ProviderErrorKind::Configuration,
                    "MISSING_PROVIDER_CONNECTION",
                    "A conexão da Pluggy ainda não foi autorizada.",
                )
            })?;
        let item = self.get_item_info(item_id)?;
        let status = item.status.trim().to_ascii_uppercase();
        let execution = item.execution_status.trim().to_ascii_uppercase();
        let expires_past = item
            .consent_expires_at
            .as_deref()
            .and_then(parse_rfc3339)
            .map(|expires| expires <= Utc::now())
            .unwrap_or(false);
        if execution == "USER_AUTHORIZATION_EXPIRED"
            || (expires_past && matches!(status.as_str(), "UPDATED" | "LOGIN_ERROR" | "OUTDATED"))
        {
            return Err(ProviderError::new(
                ProviderErrorKind::ConsentExpired,
                "CONSENT_EXPIRED",
                kind_message(&ProviderErrorKind::ConsentExpired),
            ));
        }
        if execution == "USER_AUTHORIZATION_REVOKED" {
            return Err(ProviderError::new(
                ProviderErrorKind::ConsentRevoked,
                "CONSENT_REVOKED",
                kind_message(&ProviderErrorKind::ConsentRevoked),
            ));
        }
        if status == "LOGIN_ERROR"
            || (status == "OUTDATED"
                && matches!(
                    execution.as_str(),
                    "INVALID_CREDENTIALS_MFA" | "USER_INPUT_TIMEOUT" | "ACCOUNT_NEEDS_ACTION"
                ))
        {
            return Err(ProviderError::new(
                ProviderErrorKind::Auth,
                "PROVIDER_LOGIN_ERROR",
                kind_message(&ProviderErrorKind::Auth),
            ));
        }

        let permissions = &conn.permissions;
        let has = |permission: &str| permissions.iter().any(|item| item == permission);
        let mut warnings: Vec<String> = Vec::new();

        let raw_accounts = self.with_client(|client| client.list_accounts(item_id))?;
        let raw_accounts: Vec<Map<String, Value>> = raw_accounts
            .into_iter()
            .filter_map(|value| value.as_object().cloned())
            .collect();
        let bank_accounts: Vec<&Map<String, Value>> = raw_accounts
            .iter()
            .filter(|account| !is_card_account(account))
            .collect();
        let card_accounts: Vec<&Map<String, Value>> = raw_accounts
            .iter()
            .filter(|account| is_card_account(account))
            .collect();

        let mut accounts_out: Vec<ExtAccount> = Vec::new();
        if has("accounts") || has("transactions") || has("loans") {
            for account in &bank_accounts {
                if let Some(normalized) = normalize_account(account) {
                    accounts_out.push(normalized);
                }
            }
        }

        let mut cards_out: Vec<ExtCard> = Vec::new();
        if has("cards") {
            for card in &card_accounts {
                let Some(card_id) = id_string(card.get("id")) else {
                    continue;
                };
                let bills_raw = match self.with_client(|client| client.list_bills(&card_id)) {
                    Ok(value) => value,
                    Err(_) => {
                        add_warning_once(&mut warnings, format!("bills_unavailable:{card_id}"));
                        Vec::new()
                    }
                };
                let mut bills: Vec<Value> = Vec::new();
                for raw_bill in &bills_raw {
                    if let Some(map) = raw_bill.as_object() {
                        if let Some(bill) = normalize_bill(map) {
                            bills.push(bill);
                        }
                    }
                }
                if let Some(normalized) = normalize_card(card, &bills_raw, bills) {
                    cards_out.push(normalized);
                }
            }
        }

        let window_from = (today_local() - ChronoDuration::days(SYNC_WINDOW_DAYS))
            .format("%Y-%m-%d")
            .to_string();
        let mut transactions_out: Vec<ExtTransaction> = Vec::new();
        if has("transactions") {
            for account in &raw_accounts {
                let Some(account_id) = id_string(account.get("id")) else {
                    continue;
                };
                let raw_transactions = match self
                    .with_client(|client| client.list_transactions(&account_id, &window_from))
                {
                    Ok(value) => value,
                    Err(_) => {
                        add_warning_once(
                            &mut warnings,
                            format!("transactions_unavailable:{account_id}"),
                        );
                        continue;
                    }
                };
                let is_card = is_card_account(account);
                for raw_tx in raw_transactions {
                    if let Some(map) = raw_tx.as_object() {
                        if let Some(normalized) = normalize_transaction(map, &account_id, is_card) {
                            transactions_out.push(normalized);
                        }
                    }
                }
            }
        }

        let mut loans_out: Vec<ExtLoan> = Vec::new();
        if has("loans") {
            match self.with_client(|client| client.list_loans(item_id)) {
                Ok(raw_loans) => {
                    for raw_loan in raw_loans {
                        if let Some(map) = raw_loan.as_object() {
                            if let Some(normalized) = normalize_loan(map) {
                                loans_out.push(normalized);
                            }
                        }
                    }
                }
                Err(_) => add_warning_once(&mut warnings, "loans_unavailable"),
            }
        }

        let mut investments_out: Vec<ExtInvestment> = Vec::new();
        if has("investments") {
            match self.with_client(|client| client.list_investments(item_id)) {
                Ok(raw_investments) => {
                    for raw_investment in raw_investments {
                        if let Some(map) = raw_investment.as_object() {
                            if let Some(normalized) = normalize_investment(map) {
                                investments_out.push(normalized);
                            }
                        }
                    }
                }
                Err(_) => add_warning_once(&mut warnings, "investments_unavailable"),
            }
        }

        let complete = warnings.is_empty();
        Ok(NormalizedSnapshot {
            institution_name: item.connector_name.clone(),
            accounts: accounts_out,
            cards: cards_out,
            investments: investments_out,
            loans: loans_out,
            transactions: transactions_out,
            window_from: Some(window_from),
            complete,
            warnings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn to_cents_rounds_half_up_away_from_zero() {
        assert_eq!(to_cents(Some(&json!("1.005"))), Some(101));
        assert_eq!(to_cents(Some(&json!("-1.005"))), Some(-101));
        assert_eq!(to_cents(Some(&json!(2.675))), Some(268));
        assert_eq!(to_cents(Some(&json!("19.99"))), Some(1999));
        assert_eq!(to_cents(Some(&json!(0))), Some(0));
        assert_eq!(to_cents(Some(&Value::Null)), None);
        assert_eq!(to_cents(Some(&json!("not-a-number"))), None);
    }

    #[test]
    fn civil_date_and_decimal_helpers() {
        assert_eq!(
            civil_date(Some(&json!("2026-12-20T00:00:00.000Z"))).as_deref(),
            Some("2026-12-20")
        );
        assert_eq!(
            civil_date(Some(&json!("2026-12-20"))).as_deref(),
            Some("2026-12-20")
        );
        assert_eq!(civil_date(Some(&json!("2026-13-01T00:00:00.000Z"))), None);
        assert_eq!(civil_date(Some(&Value::Null)), None);
        assert_eq!(decimal_str(Some(&json!(2.5))).as_deref(), Some("2.5"));
        assert_eq!(decimal_str(Some(&json!(1200))).as_deref(), Some("1200"));
        assert_eq!(int_or_none(Some(&json!(12.9))), Some(12));
    }

    #[test]
    fn account_kind_mapping() {
        let base = json!({"type": "BANK", "currencyCode": "BRL"});
        let mut checking = obj(base.clone());
        checking.insert("subtype".into(), json!("CHECKING_ACCOUNT"));
        assert_eq!(account_kind(&checking), "checking");
        let mut savings = obj(base.clone());
        savings.insert("subtype".into(), json!("SAVINGS_ACCOUNT"));
        assert_eq!(account_kind(&savings), "savings");
        let mut payment = obj(base.clone());
        payment.insert("subtype".into(), json!("PAYMENT_ACCOUNT"));
        assert_eq!(account_kind(&payment), "payment");
        let mut international = obj(base);
        international.insert("subtype".into(), json!("CHECKING_ACCOUNT"));
        international.insert("currencyCode".into(), json!("USD"));
        assert_eq!(account_kind(&international), "international");
    }

    #[test]
    fn transactions_use_type_or_card_sign_and_absolute_value() {
        let bank = normalize_transaction(
            &obj(json!({
                "id": "t1",
                "date": "2026-12-20T10:00:00.000Z",
                "amount": -45.70,
                "type": "DEBIT",
                "description": "Mercado"
            })),
            "acc-1",
            false,
        )
        .unwrap();
        assert_eq!(bank.amount, 4570);
        assert_eq!(bank.direction, "debit");
        let card_purchase = normalize_transaction(
            &obj(json!({
                "id": "c1",
                "date": "2026-12-20",
                "amount": 120.50,
                "type": "CREDIT"
            })),
            "card-1",
            true,
        )
        .unwrap();
        assert_eq!(card_purchase.direction, "debit");
        let card_payment = normalize_transaction(
            &obj(json!({
                "id": "c2",
                "date": "2026-12-20",
                "amount": -250,
                "type": "DEBIT"
            })),
            "card-1",
            true,
        )
        .unwrap();
        assert_eq!(card_payment.direction, "credit");
        assert_eq!(card_payment.amount, 25000);
        assert!(normalize_transaction(
            &obj(json!({
                "id": "p1",
                "date": "2026-12-20",
                "amount": -1,
                "status": "PENDING"
            })),
            "acc-1",
            false,
        )
        .is_none());
    }

    #[test]
    fn card_balance_preserves_sign_and_brand_other_falls_back() {
        let base = obj(json!({
            "id": "card-1",
            "type": "CREDIT",
            "subtype": "CREDIT_CARD",
            "name": "Cartão",
            "number": "xxxx1234",
            "currencyCode": "BRL",
            "creditData": {"brand": "Visa", "creditLimit": 1000}
        }));
        let mut credit = base.clone();
        credit.insert("balance".into(), json!(-12.34));
        let credit = normalize_card(&credit, &[], vec![]).unwrap();
        assert_eq!(credit.balance, Some(-1234));
        assert_eq!(credit.last4.as_deref(), Some("1234"));
        let mut debt = base.clone();
        debt.insert("balance".into(), json!(12.34));
        assert_eq!(
            normalize_card(&debt, &[], vec![]).unwrap().balance,
            Some(1234)
        );
        assert_eq!(normalize_card(&base, &[], vec![]).unwrap().balance, Some(0));
        let mut other = base;
        other.insert(
            "creditData".into(),
            json!({"brand": "OTHER", "brandAdditionalInfo": "elo"}),
        );
        assert_eq!(
            normalize_card(&other, &[], vec![])
                .unwrap()
                .brand
                .as_deref(),
            Some("ELO")
        );
    }

    #[test]
    fn bills_preserve_payments_abs_and_cents() {
        let bill = normalize_bill(&obj(json!({
            "id": "bill-1",
            "dueDate": "2026-12-10T00:00:00.000Z",
            "totalAmount": 250.00,
            "totalAmountCurrencyCode": "BRL",
            "payments": [{
                "id": "pay-1",
                "paymentDate": "2026-11-10T00:00:00.000Z",
                "amount": 100.005
            }]
        })))
        .unwrap();
        assert_eq!(bill["total"], 25000);
        assert_eq!(bill["dueDate"], "2026-12-10");
        assert_eq!(bill["payments"][0]["amount"], 10001);
        assert_eq!(bill["payments"][0]["date"], "2026-11-10");
    }

    #[test]
    fn investment_never_invents_yield() {
        let investment = normalize_investment(&obj(json!({
            "id": "inv-1",
            "name": "CDB",
            "type": "FIXED_INCOME",
            "subtype": "CDB",
            "balance": 1000,
            "currencyCode": "BRL",
            "annualRate": 12.5,
            "rate": null,
            "fixedAnnualRate": null,
            "date": "2026-12-22T00:00:00.000Z"
        })))
        .unwrap();
        assert_eq!(investment.rate, None);
        assert_eq!(investment.fixed_annual_rate, None);
        assert_eq!(investment.reference_date.as_deref(), Some("2026-12-22"));
        assert_eq!(investment.balance, Some(100000));
    }

    #[test]
    fn loan_normalization_top_level_and_credit_data() {
        let loan = normalize_loan(&obj(json!({
            "id": "loan-1",
            "name": "Financiamento Imobiliário",
            "accountId": "acc-check",
            "type": "FINANCING",
            "currencyCode": "BRL",
            "balance": -10500.50,
            "status": "ACTIVE",
            "creditData": {
                "principalAmount": 12000,
                "interestRate": 12.5,
                "totalInstallments": 12,
                "disbursementDate": "2026-01-10T00:00:00.000Z",
                "nextDueDate": "2027-01-15T00:00:00.000Z",
                "system": "SAC"
            }
        })))
        .unwrap();
        assert_eq!(loan.external_id, "loan-1");
        assert_eq!(loan.name.as_deref(), Some("Financiamento Imobiliário"));
        assert_eq!(loan.account_external_id.as_deref(), Some("acc-check"));
        assert_eq!(loan.kind_type.as_deref(), Some("FINANCING"));
        assert_eq!(loan.principal, Some(1_200_000));
        assert_eq!(loan.outstanding_balance, Some(1_050_050));
        assert_eq!(loan.annual_rate_bps.as_deref(), Some("1250"));
        assert_eq!(loan.term_months, Some(12));
        assert_eq!(loan.paid_installments, None);
        assert_eq!(loan.system.as_deref(), Some("sac"));
        assert_eq!(loan.currency, "BRL");
        assert_eq!(loan.start_date.as_deref(), Some("2026-01-10"));
        assert_eq!(loan.due_day, Some(15));
        assert_eq!(loan.next_due_date.as_deref(), Some("2027-01-15"));
        assert_eq!(loan.final_due_date, None);
        assert_eq!(loan.status.as_deref(), Some("ACTIVE"));

        let minimal = normalize_loan(&obj(json!({
            "id": "loan-2",
            "balance": 500,
            "annualRateBps": 990,
            "installments": 36,
            "currencyCode": "USD"
        })))
        .unwrap();
        assert_eq!(minimal.annual_rate_bps.as_deref(), Some("990"));
        assert_eq!(minimal.term_months, Some(36));
        assert_eq!(minimal.principal, None);
        assert_eq!(minimal.outstanding_balance, Some(50000));
        assert_eq!(minimal.currency, "USD");
        assert_eq!(minimal.start_date, None);
        assert_eq!(minimal.due_day, None);
        assert_eq!(minimal.name.as_deref(), Some("Operação de crédito"));

        let no_rate = normalize_loan(&obj(json!({"id": "loan-3", "balance": 10}))).unwrap();
        assert_eq!(no_rate.annual_rate_bps, None);
        let bad_term = normalize_loan(&obj(json!({"id": "loan-4", "termMonths": 9999}))).unwrap();
        assert_eq!(bad_term.term_months, None);
        assert!(normalize_loan(&obj(json!({"name": "x"}))).is_none());
    }

    #[test]
    fn supports_and_connector_normalization() {
        assert_eq!(
            supports_from_products(Some(&json!(["ACCOUNTS", "LOANS"]))),
            vec!["accounts".to_string(), "loans".to_string()]
        );
        let connector = normalize_connector(&obj(json!({
            "id": 201,
            "name": "Banco Pluggy",
            "isSandbox": false,
            "isOpenFinance": true,
            "products": ["ACCOUNTS", "TRANSACTIONS", "CREDIT_CARDS", "INVESTMENTS", "LOANS"]
        })))
        .unwrap();
        assert_eq!(connector.id, "201");
        assert_eq!(connector.provider, "pluggy");
        assert!(!connector.is_sandbox);
        assert_eq!(
            connector.supports,
            vec![
                "accounts".to_string(),
                "transactions".to_string(),
                "cards".to_string(),
                "loans".to_string(),
                "investments".to_string()
            ]
        );
        let sandbox = normalize_connector(&obj(json!({
            "id": "1",
            "name": "Pluggy Bank",
            "isSandbox": true,
            "products": ["ACCOUNTS"]
        })))
        .unwrap();
        assert!(sandbox.is_sandbox);
        assert!(sandbox.note.contains("sandbox"));
    }

    #[test]
    fn permissions_map_to_products() {
        let products = products_for_permissions(&[
            "accounts".into(),
            "transactions".into(),
            "cards".into(),
            "loans".into(),
            "investments".into(),
        ]);
        assert_eq!(
            products,
            vec![
                "ACCOUNTS",
                "TRANSACTIONS",
                "CREDIT_CARDS",
                "LOANS",
                "INVESTMENTS"
            ]
        );
        assert_eq!(
            products_for_permissions(&["transactions".into()]),
            vec!["ACCOUNTS", "TRANSACTIONS"]
        );
        assert_eq!(
            products_for_permissions(&["investments".into()]),
            vec!["INVESTMENTS"]
        );
    }

    #[test]
    fn jwt_expiry_reads_exp_and_malformed_falls_back() {
        let payload =
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(br#"{"exp":4102444800}"#);
        let token = format!("aGVhZGVy.{payload}.c2ln");
        let expiry = jwt_expiry(&token).unwrap();
        assert_eq!(expiry.timestamp(), 4102444800);
        assert!(jwt_expiry("not-a-jwt").is_none());
    }

    #[test]
    fn error_classification_maps_provider_codes() {
        let expired = classify_response(400, r#"{"codeDescription":"USER_AUTHORIZATION_EXPIRED"}"#);
        assert_eq!(expired.kind, ProviderErrorKind::ConsentExpired);
        assert_eq!(expired.code, "USER_AUTHORIZATION_EXPIRED");
        let revoked = classify_response(400, r#"{"codeDescription":"USER_AUTHORIZATION_REVOKED"}"#);
        assert_eq!(revoked.kind, ProviderErrorKind::ConsentRevoked);
        let rate = classify_response(429, "{}");
        assert_eq!(rate.kind, ProviderErrorKind::RateLimit);
        assert_eq!(rate.code, "PROVIDER_RATE_LIMITED");
        let not_found = classify_response(404, "{}");
        assert_eq!(not_found.kind, ProviderErrorKind::NotFound);
        let auth = classify_response(401, "{}");
        assert_eq!(auth.kind, ProviderErrorKind::Auth);
        let transient = classify_response(503, "{}");
        assert_eq!(transient.kind, ProviderErrorKind::Transient);
    }
}
