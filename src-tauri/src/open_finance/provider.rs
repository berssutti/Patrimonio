use super::model::*;
use serde_json::{json, Value};
use std::io::Read;
use std::time::Duration;

/// Fase 8B (8.4): teto de tamanho da resposta do gateway Open Finance.
pub(crate) const MAX_GATEWAY_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

/// Lê o corpo com limite (Content-Length e leitura real): acima do teto
/// é erro, nunca truncamento silencioso.
pub(crate) fn read_limited<R: Read>(mut reader: R) -> std::io::Result<String> {
    let mut buf = Vec::new();
    reader
        .by_ref()
        .take((MAX_GATEWAY_RESPONSE_BYTES + 1) as u64)
        .read_to_end(&mut buf)?;
    if buf.len() > MAX_GATEWAY_RESPONSE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "resposta excede o limite",
        ));
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProviderErrorKind {
    Auth,
    ConsentExpired,
    ConsentRevoked,
    Transient,
    RateLimit,
    Configuration,
    InvalidResponse,
    NotFound,
    Other,
}

#[derive(Debug, Clone)]
pub struct ProviderError {
    pub kind: ProviderErrorKind,
    pub code: String,
    pub message: String,
}

impl ProviderError {
    pub fn new(kind: ProviderErrorKind, code: &str, message: impl Into<String>) -> Self {
        Self {
            kind,
            code: code.to_string(),
            message: message.into(),
        }
    }
    pub fn user_message(&self) -> String {
        if self.message.trim().is_empty() {
            match self.kind {
                ProviderErrorKind::Auth => "Autenticação recusada pelo provedor.".into(),
                ProviderErrorKind::ConsentExpired => "O consentimento expirou.".into(),
                ProviderErrorKind::ConsentRevoked => "O consentimento foi revogado.".into(),
                _ => "Falha na sincronização com o provedor.".into(),
            }
        } else {
            self.message.clone()
        }
    }
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct ProviderConnectionCreated {
    pub provider_connection_id: String,
    pub authorization_url: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Default)]
pub struct ProviderAuthStatus {
    pub status: String,
    pub authorization_url: Option<String>,
    pub expires_at: Option<String>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ProviderConnectionRef {
    pub local_id: String,
    pub provider_connection_id: Option<String>,
    pub institution_id: String,
    pub permissions: Vec<String>,
}

#[allow(dead_code)]
pub trait FinancialProvider: Send + Sync {
    fn provider_id(&self) -> &str;
    fn catalog(&self) -> Result<Vec<Institution>, ProviderError>;
    fn create_connection(
        &self,
        institution_id: &str,
        permissions: &[String],
    ) -> Result<ProviderConnectionCreated, ProviderError>;
    fn authorization_status(
        &self,
        conn: &ProviderConnectionRef,
    ) -> Result<ProviderAuthStatus, ProviderError>;
    fn reconnect(
        &self,
        conn: &ProviderConnectionRef,
    ) -> Result<ProviderConnectionCreated, ProviderError>;
    fn revoke(&self, conn: &ProviderConnectionRef) -> Result<(), ProviderError>;
    fn sync_snapshot(
        &self,
        conn: &ProviderConnectionRef,
        sync_sequence: u64,
    ) -> Result<NormalizedSnapshot, ProviderError>;
}

pub fn all_supports() -> Vec<String> {
    PERMISSIONS.iter().map(|p| p.to_string()).collect()
}

// ---------- DemoProvider (offline, dados sintéticos) ----------

#[derive(Debug, Default)]
pub struct DemoProvider;

impl DemoProvider {
    pub fn institutions() -> Vec<Institution> {
        vec![
            Institution {
                id: "banco-horizonte".into(),
                name: "Banco Horizonte".into(),
                provider: "demo".into(),
                is_sandbox: true,
                supports: all_supports(),
                note: "Instituição sintética para demonstração offline.".into(),
            },
            Institution {
                id: "banco-aurora".into(),
                name: "Banco Aurora".into(),
                provider: "demo".into(),
                is_sandbox: true,
                supports: all_supports(),
                note: "Segunda instituição sintética, também offline.".into(),
            },
        ]
    }

    fn snapshot_horizonte(sync_sequence: u64) -> NormalizedSnapshot {
        // `mercado` muda de valor a partir da segunda sincronização concluída
        // da conexão: gera deterministicamente uma revisão
        // `transaction_changed`, sem nunca sobrescrever o dado local.
        let mercado_amount = if sync_sequence == 0 { 23456 } else { 25990 };
        NormalizedSnapshot {
            institution_name: Some("Banco Horizonte".into()),
            accounts: vec![
                ExtAccount {
                    external_id: "demo-horizonte-checking".into(),
                    name: "Conta Corrente Horizonte".into(),
                    kind: "checking".into(),
                    currency: "BRL".into(),
                    balance: Some(250000),
                    owner: Some("Titular Exemplo".into()),
                    number: Some("1001".into()),
                },
                ExtAccount {
                    external_id: "demo-horizonte-savings".into(),
                    name: "Poupança Horizonte".into(),
                    kind: "savings".into(),
                    currency: "BRL".into(),
                    balance: Some(80000),
                    owner: Some("Titular Exemplo".into()),
                    number: Some("2002".into()),
                },
            ],
            cards: vec![ExtCard {
                external_id: "demo-horizonte-card".into(),
                name: "Cartão Horizonte".into(),
                currency: "BRL".into(),
                limit: Some(1000000),
                balance: Some(8990),
                brand: Some("VISA".into()),
                last4: Some("4321".into()),
                closing_day: Some(25),
                due_day: Some(5),
                bills: vec![json!({
                    "externalId": "demo-horizonte-bill-1",
                    "amount": 8990,
                    "closingDate": days_ago(1),
                    "dueDate": days_ago(-5),
                })],
            }],
            investments: vec![ExtInvestment {
                external_id: "demo-horizonte-cdb".into(),
                name: "CDB Horizonte 110% CDI".into(),
                kind_type: "FIXED_INCOME".into(),
                subtype: Some("CDB".into()),
                code: Some("CDBHZN".into()),
                isin: None,
                currency: "BRL".into(),
                balance: Some(120000),
                quantity: None,
                unit_price: None,
                amount_original: Some(100000),
                amount_withdrawal: None,
                due_date: Some("2028-01-01".into()),
                rate_type: Some("CDI".into()),
                rate: Some("110".into()),
                fixed_annual_rate: Some("0".into()),
                issuer: Some("Banco Horizonte".into()),
                owner: Some("Titular Exemplo".into()),
                reference_date: Some(today_local().to_string()),
            }],
            // Fase 3.6: operação de crédito sintética completa (principal,
            // taxa, prazo e início) para exercitar offline o caminho que
            // vira conta `loan` no desktop.
            loans: vec![ExtLoan {
                external_id: "demo-horizonte-loan".into(),
                name: Some("Financiamento Horizonte".into()),
                account_external_id: Some("demo-horizonte-checking".into()),
                kind_type: Some("FINANCING".into()),
                principal: Some(5_000_000),
                outstanding_balance: Some(4_650_000),
                annual_rate_bps: Some("1200".into()),
                term_months: Some(36),
                paid_installments: Some(3),
                system: Some("price".into()),
                currency: "BRL".into(),
                start_date: Some(days_ago(90)),
                due_day: Some(10),
                next_due_date: Some(days_ago(-20)),
                final_due_date: Some(days_ago(990)),
                status: Some("ACTIVE".into()),
            }],
            transactions: vec![
                tx(
                    "demo-horizonte-tx-salario",
                    "demo-horizonte-checking",
                    5,
                    "Salário mensal",
                    500000,
                    "credit",
                    "SALARY",
                ),
                tx(
                    "demo-horizonte-tx-mercado",
                    "demo-horizonte-checking",
                    3,
                    "Mercado Horizonte",
                    mercado_amount,
                    "debit",
                    "CARD_PURCHASE",
                ),
                tx(
                    "demo-horizonte-tx-pix",
                    "demo-horizonte-checking",
                    2,
                    "Pix enviado",
                    15000,
                    "debit",
                    "PIX",
                ),
                tx(
                    "demo-horizonte-tx-transf-out",
                    "demo-horizonte-checking",
                    1,
                    "Transferência para poupança",
                    50000,
                    "debit",
                    "TRANSFER",
                ),
                tx(
                    "demo-horizonte-tx-transf-in",
                    "demo-horizonte-savings",
                    1,
                    "Transferência recebida da conta corrente",
                    50000,
                    "credit",
                    "TRANSFER",
                ),
                tx(
                    "demo-horizonte-tx-fatura-out",
                    "demo-horizonte-checking",
                    1,
                    "Pagamento de fatura do cartão",
                    8990,
                    "debit",
                    "TRANSFER",
                ),
                card_tx(
                    "demo-horizonte-tx-compra-livro",
                    "demo-horizonte-card",
                    4,
                    "Livraria Horizonte",
                    4990,
                    "PURCHASE",
                ),
                card_tx(
                    "demo-horizonte-tx-compra-mercado",
                    "demo-horizonte-card",
                    1,
                    "Mercado Expresso",
                    4000,
                    "PURCHASE",
                ),
                card_tx(
                    "demo-horizonte-tx-estorno",
                    "demo-horizonte-card",
                    0,
                    "Estorno de compra",
                    4000,
                    "REFUND",
                ),
                card_tx(
                    "demo-horizonte-tx-fatura-in",
                    "demo-horizonte-card",
                    1,
                    "Pagamento de fatura",
                    8990,
                    "BILL_PAYMENT",
                ),
            ],
            window_from: Some(days_ago(365)),
            complete: true,
            warnings: vec![],
        }
    }

    fn snapshot_aurora(_sync_sequence: u64) -> NormalizedSnapshot {
        NormalizedSnapshot {
            institution_name: Some("Banco Aurora".into()),
            accounts: vec![ExtAccount {
                external_id: "demo-aurora-checking".into(),
                name: "Conta Corrente Aurora".into(),
                kind: "checking".into(),
                currency: "BRL".into(),
                balance: Some(175000),
                owner: Some("Titular Exemplo".into()),
                number: Some("3003".into()),
            }],
            cards: vec![ExtCard {
                external_id: "demo-aurora-card".into(),
                name: "Cartão Aurora".into(),
                currency: "BRL".into(),
                limit: Some(500000),
                balance: Some(12345),
                brand: Some("MASTERCARD".into()),
                last4: Some("8765".into()),
                closing_day: Some(20),
                due_day: Some(28),
                bills: vec![],
            }],
            investments: vec![ExtInvestment {
                external_id: "demo-aurora-tesouro".into(),
                name: "Tesouro Selic 2029".into(),
                kind_type: "FIXED_INCOME".into(),
                subtype: Some("TESOURO".into()),
                code: Some("TESOUROSELIC29".into()),
                isin: None,
                currency: "BRL".into(),
                balance: Some(60000),
                quantity: None,
                unit_price: None,
                amount_original: Some(55000),
                amount_withdrawal: None,
                due_date: Some("2029-01-01".into()),
                rate_type: Some("SELIC".into()),
                rate: Some("100".into()),
                fixed_annual_rate: Some("0".into()),
                issuer: Some("Tesouro Nacional".into()),
                owner: Some("Titular Exemplo".into()),
                reference_date: Some(today_local().to_string()),
            }],
            loans: vec![],
            transactions: vec![
                tx(
                    "demo-aurora-tx-renda",
                    "demo-aurora-checking",
                    6,
                    "Renda mensal",
                    400000,
                    "credit",
                    "SALARY",
                ),
                tx(
                    "demo-aurora-tx-mercado",
                    "demo-aurora-checking",
                    2,
                    "Mercado Aurora",
                    18990,
                    "debit",
                    "CARD_PURCHASE",
                ),
                tx(
                    "demo-aurora-tx-assinatura",
                    "demo-aurora-checking",
                    1,
                    "Assinatura streaming",
                    3990,
                    "debit",
                    "DIRECT_DEBIT",
                ),
                card_tx(
                    "demo-aurora-tx-compra",
                    "demo-aurora-card",
                    3,
                    "Loja Aurora",
                    12345,
                    "PURCHASE",
                ),
            ],
            window_from: Some(days_ago(365)),
            complete: true,
            warnings: vec![],
        }
    }
}

fn tx(
    id: &str,
    account: &str,
    days: i64,
    desc: &str,
    amount: i64,
    dir: &str,
    op: &str,
) -> ExtTransaction {
    ExtTransaction {
        external_id: id.into(),
        account_external_id: account.into(),
        card_external_id: None,
        date: days_ago(days),
        description: desc.into(),
        amount,
        direction: dir.into(),
        operation_type: Some(op.into()),
        installment_number: None,
        total_installments: None,
        bill_id: None,
    }
}

fn card_tx(id: &str, card: &str, days: i64, desc: &str, amount: i64, op: &str) -> ExtTransaction {
    let direction = if op == "PURCHASE" { "debit" } else { "credit" };
    ExtTransaction {
        external_id: id.into(),
        account_external_id: card.into(),
        card_external_id: Some(card.into()),
        date: days_ago(days),
        description: desc.into(),
        amount,
        direction: direction.into(),
        operation_type: Some(op.into()),
        installment_number: None,
        total_installments: None,
        bill_id: None,
    }
}

impl FinancialProvider for DemoProvider {
    fn provider_id(&self) -> &str {
        "demo"
    }
    fn catalog(&self) -> Result<Vec<Institution>, ProviderError> {
        Ok(Self::institutions())
    }
    fn create_connection(
        &self,
        institution_id: &str,
        _permissions: &[String],
    ) -> Result<ProviderConnectionCreated, ProviderError> {
        if !Self::institutions().iter().any(|i| i.id == institution_id) {
            return Err(ProviderError::new(
                ProviderErrorKind::NotFound,
                "INSTITUTION_NOT_FOUND",
                "Instituição não encontrada no catálogo de demonstração.",
            ));
        }
        Ok(ProviderConnectionCreated {
            provider_connection_id: format!("demo:{institution_id}"),
            authorization_url: None,
            status: "active".into(),
        })
    }
    fn authorization_status(
        &self,
        _conn: &ProviderConnectionRef,
    ) -> Result<ProviderAuthStatus, ProviderError> {
        Ok(ProviderAuthStatus {
            status: "active".into(),
            authorization_url: None,
            expires_at: None,
            reason: None,
        })
    }
    fn reconnect(
        &self,
        _conn: &ProviderConnectionRef,
    ) -> Result<ProviderConnectionCreated, ProviderError> {
        Ok(ProviderConnectionCreated {
            provider_connection_id: _conn
                .provider_connection_id
                .clone()
                .unwrap_or_else(|| "demo".into()),
            authorization_url: None,
            status: "active".into(),
        })
    }
    fn revoke(&self, _conn: &ProviderConnectionRef) -> Result<(), ProviderError> {
        Ok(())
    }
    fn sync_snapshot(
        &self,
        conn: &ProviderConnectionRef,
        sync_sequence: u64,
    ) -> Result<NormalizedSnapshot, ProviderError> {
        Ok(match conn.institution_id.as_str() {
            "banco-aurora" => Self::snapshot_aurora(sync_sequence),
            "banco-horizonte" => Self::snapshot_horizonte(sync_sequence),
            other => {
                return Err(ProviderError::new(
                    ProviderErrorKind::NotFound,
                    "INSTITUTION_NOT_FOUND",
                    format!("Instituição de demonstração desconhecida: {other}"),
                ))
            }
        })
    }
}

// ---------- GatewayProvider (HTTP bloqueante) ----------

#[derive(Debug, Clone)]
pub struct GatewayProvider {
    base_url: String,
    token: Option<String>,
}

impl GatewayProvider {
    pub fn new(base_url: &str, token: Option<&str>) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            token: token.filter(|t| !t.trim().is_empty()).map(str::to_string),
        }
    }

    fn client(&self) -> Result<reqwest::blocking::Client, ProviderError> {
        reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(format!("Patrimonio/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| {
                ProviderError::new(
                    ProviderErrorKind::Configuration,
                    "CLIENT_BUILD_FAILED",
                    "Não foi possível iniciar o cliente HTTP do gateway.",
                )
            })
    }

    fn request(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, ProviderError> {
        if self.base_url.is_empty() {
            return Err(ProviderError::new(
                ProviderErrorKind::Configuration,
                "GATEWAY_NOT_CONFIGURED",
                "Configure a URL do gateway Open Finance primeiro.",
            ));
        }
        let url = format!("{}{}", self.base_url, path);
        let mut req = self.client()?.request(method, &url);
        if let Some(token) = &self.token {
            req = req.bearer_auth(token);
        }
        if let Some(body) = body {
            req = req.json(&body);
        }
        let response = req.send().map_err(|e| {
            let code = if e.is_timeout() {
                "GATEWAY_TIMEOUT"
            } else if e.is_connect() {
                "GATEWAY_UNREACHABLE"
            } else {
                "GATEWAY_NETWORK_ERROR"
            };
            ProviderError::new(
                ProviderErrorKind::Transient,
                code,
                "Não foi possível contatar o gateway Open Finance.",
            )
        })?;
        let status = response.status();
        let text = read_limited(response).map_err(|_| {
            ProviderError::new(
                ProviderErrorKind::Transient,
                "GATEWAY_READ_ERROR",
                "Falha ao ler a resposta do gateway.",
            )
        })?;
        if status.is_success() {
            return serde_json::from_str(&text).map_err(|_| {
                ProviderError::new(
                    ProviderErrorKind::InvalidResponse,
                    "INVALID_RESPONSE",
                    "O gateway retornou uma resposta inválida.",
                )
            });
        }
        Err(map_http_error(status.as_u16(), &text))
    }
}

fn map_http_error(status: u16, text: &str) -> ProviderError {
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        if let Some(error) = value.get("error") {
            let code = error["code"].as_str().unwrap_or("").to_string();
            let message = error["message"].as_str().unwrap_or("").to_string();
            let kind = match error["kind"].as_str().unwrap_or("") {
                "auth" => ProviderErrorKind::Auth,
                "consent_expired" => ProviderErrorKind::ConsentExpired,
                "consent_revoked" => ProviderErrorKind::ConsentRevoked,
                "rate_limit" => ProviderErrorKind::RateLimit,
                "configuration" => ProviderErrorKind::Configuration,
                "invalid_response" => ProviderErrorKind::InvalidResponse,
                "not_found" => ProviderErrorKind::NotFound,
                "transient" => ProviderErrorKind::Transient,
                _ => kind_from_status(status),
            };
            return ProviderError {
                kind,
                code: if code.is_empty() {
                    format!("HTTP_{status}")
                } else {
                    code
                },
                message: if message.is_empty() {
                    format!("O gateway respondeu HTTP {status}.")
                } else {
                    message
                },
            };
        }
    }
    ProviderError {
        kind: kind_from_status(status),
        code: format!("HTTP_{status}"),
        message: format!("O gateway respondeu HTTP {status}."),
    }
}

fn kind_from_status(status: u16) -> ProviderErrorKind {
    match status {
        401 | 403 => ProviderErrorKind::Auth,
        404 => ProviderErrorKind::NotFound,
        429 => ProviderErrorKind::RateLimit,
        500..=599 => ProviderErrorKind::Transient,
        _ => ProviderErrorKind::Other,
    }
}

impl FinancialProvider for GatewayProvider {
    fn provider_id(&self) -> &str {
        "gateway"
    }
    fn catalog(&self) -> Result<Vec<Institution>, ProviderError> {
        let value = self.request(reqwest::Method::GET, "/v1/institutions", None)?;
        let rows = value["institutions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut out = Vec::new();
        for row in rows {
            if let Ok(mut inst) = serde_json::from_value::<Institution>(row) {
                if inst.provider.is_empty() {
                    inst.provider = "gateway".into();
                }
                out.push(inst);
            }
        }
        Ok(out)
    }
    fn create_connection(
        &self,
        institution_id: &str,
        permissions: &[String],
    ) -> Result<ProviderConnectionCreated, ProviderError> {
        let value = self.request(
            reqwest::Method::POST,
            "/v1/connections",
            Some(json!({"institutionId": institution_id, "permissions": permissions})),
        )?;
        Ok(ProviderConnectionCreated {
            provider_connection_id: value["id"].as_str().unwrap_or("").to_string(),
            authorization_url: value["authorizationUrl"].as_str().map(str::to_string),
            status: value["status"]
                .as_str()
                .unwrap_or("pending_authorization")
                .into(),
        })
    }
    fn authorization_status(
        &self,
        conn: &ProviderConnectionRef,
    ) -> Result<ProviderAuthStatus, ProviderError> {
        let id = conn.provider_connection_id.as_deref().unwrap_or("");
        if id.is_empty() {
            return Err(ProviderError::new(
                ProviderErrorKind::Configuration,
                "MISSING_PROVIDER_CONNECTION",
                "A conexão remota do gateway não foi registrada.",
            ));
        }
        let value = self.request(reqwest::Method::GET, &format!("/v1/connections/{id}"), None)?;
        Ok(ProviderAuthStatus {
            status: value["status"].as_str().unwrap_or("").to_string(),
            authorization_url: value["authorizationUrl"].as_str().map(str::to_string),
            expires_at: value["expiresAt"].as_str().map(str::to_string),
            reason: value["reason"].as_str().map(str::to_string),
        })
    }
    fn reconnect(
        &self,
        conn: &ProviderConnectionRef,
    ) -> Result<ProviderConnectionCreated, ProviderError> {
        let id = conn.provider_connection_id.as_deref().unwrap_or("");
        if id.is_empty() {
            return Err(ProviderError::new(
                ProviderErrorKind::Configuration,
                "MISSING_PROVIDER_CONNECTION",
                "A conexão remota do gateway não foi registrada.",
            ));
        }
        let value = self.request(
            reqwest::Method::POST,
            &format!("/v1/connections/{id}/reconnect"),
            Some(json!({})),
        )?;
        Ok(ProviderConnectionCreated {
            provider_connection_id: value["id"].as_str().unwrap_or(id).to_string(),
            authorization_url: value["authorizationUrl"].as_str().map(str::to_string),
            status: value["status"]
                .as_str()
                .unwrap_or("pending_authorization")
                .into(),
        })
    }
    fn revoke(&self, conn: &ProviderConnectionRef) -> Result<(), ProviderError> {
        let id = conn.provider_connection_id.as_deref().unwrap_or("");
        if id.is_empty() {
            return Ok(());
        }
        self.request(
            reqwest::Method::DELETE,
            &format!("/v1/connections/{id}"),
            None,
        )?;
        Ok(())
    }
    fn sync_snapshot(
        &self,
        conn: &ProviderConnectionRef,
        _sync_sequence: u64,
    ) -> Result<NormalizedSnapshot, ProviderError> {
        let id = conn.provider_connection_id.as_deref().unwrap_or("");
        if id.is_empty() {
            return Err(ProviderError::new(
                ProviderErrorKind::Configuration,
                "MISSING_PROVIDER_CONNECTION",
                "A conexão remota do gateway não foi registrada.",
            ));
        }
        let value = self.request(
            reqwest::Method::POST,
            &format!("/v1/connections/{id}/sync"),
            Some(json!({})),
        )?;
        serde_json::from_value::<NormalizedSnapshot>(value).map_err(|_| {
            ProviderError::new(
                ProviderErrorKind::InvalidResponse,
                "INVALID_SNAPSHOT",
                "O gateway retornou um snapshot Open Finance inválido.",
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_response_read_is_limited() {
        let ok = vec![b'a'; MAX_GATEWAY_RESPONSE_BYTES];
        assert!(read_limited(&ok[..]).is_ok());
        let big = vec![b'a'; MAX_GATEWAY_RESPONSE_BYTES + 1];
        assert!(read_limited(&big[..]).is_err());
    }
}
