use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

pub const PERMISSIONS: [&str; 5] = [
    "accounts",
    "transactions",
    "cards",
    "loans",
    "investments",
];
#[allow(dead_code)]
pub const PROVIDERS: [&str; 3] = ["demo", "gateway", "pluggy"];

pub fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn parse_rfc3339(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .map(|d| d.with_timezone(&Utc))
        .ok()
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .map(|n| DateTime::<Utc>::from_naive_utc_and_offset(n, Utc))
        })
}

pub fn add_hours_rfc3339(value: &str, hours: i64) -> Option<String> {
    parse_rfc3339(value)
        .map(|d| (d + Duration::hours(hours)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

pub fn add_days_rfc3339_from_now(days: i64) -> String {
    (Utc::now() + Duration::days(days)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn today_local() -> NaiveDate {
    chrono::Local::now().date_naive()
}

pub fn days_ago(days: i64) -> String {
    (today_local() - Duration::days(days))
        .format("%Y-%m-%d")
        .to_string()
}

pub fn date_days_between(a: &str, b: &str) -> Option<i64> {
    let da = NaiveDate::parse_from_str(a, "%Y-%m-%d").ok()?;
    let db = NaiveDate::parse_from_str(b, "%Y-%m-%d").ok()?;
    Some((da - db).num_days().abs())
}

pub fn valid_brl_currency(value: &str) -> bool {
    // Fase 3.5: qualquer código ISO 4217 de três letras é aceito (com
    // normalização para maiúsculas em `valid_currency_or_brl`).
    let code = value.trim().to_ascii_uppercase();
    code.len() == 3 && code.bytes().all(|b| b.is_ascii_alphabetic())
}

pub fn normalize_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        let mapped = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            'ñ' | 'Ñ' => 'n',
            other => other,
        };
        for lowered in mapped.to_lowercase() {
            if lowered.is_alphanumeric() || lowered == ' ' {
                out.push(lowered);
            } else {
                out.push(' ');
            }
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Contrato público `overview` (services/open-finance-gateway/README.md). Campos sempre em camelCase.
#[allow(dead_code)]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsOut {
    pub gateway_url: String,
    pub has_gateway_token: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderOut {
    pub id: String,
    pub label: String,
    pub configured: bool,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsentOut {
    pub id: String,
    pub status: String,
    pub permissions: Vec<String>,
    pub granted_at: Option<String>,
    pub expires_at: Option<String>,
    pub revoked_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionCounts {
    pub accounts: i64,
    pub cards: i64,
    pub investments: i64,
    pub transactions: i64,
    pub loans: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionOut {
    pub id: String,
    pub provider: String,
    pub institution_id: String,
    pub institution_name: String,
    pub status: String,
    pub status_reason: Option<String>,
    pub permissions: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
    pub last_synced_at: Option<String>,
    pub next_retry_at: Option<String>,
    pub retry_count: i64,
    pub last_error_code: Option<String>,
    pub last_error_message: Option<String>,
    pub authorization_url: Option<String>,
    pub auto_sync_enabled: bool,
    pub sync_interval_hours: i64,
    pub next_auto_sync_at: Option<String>,
    pub consent: ConsentOut,
    pub counts: ConnectionCounts,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunCounts {
    pub accounts_created: i64,
    pub accounts_updated: i64,
    pub cards_created: i64,
    pub cards_updated: i64,
    pub loans_created: i64,
    pub loans_updated: i64,
    pub investments_created: i64,
    pub investments_updated: i64,
    pub transactions_imported: i64,
    pub transactions_skipped: i64,
    pub transactions_changed: i64,
    pub auto_transfers: i64,
    pub auto_refunds: i64,
    pub auto_matches: i64,
    pub reviews_created: i64,
    pub warnings: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunOut {
    pub id: String,
    pub connection_id: String,
    pub trigger: String,
    pub status: String,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub duration_ms: Option<i64>,
    pub counts: RunCounts,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewOut {
    pub id: String,
    pub connection_id: String,
    pub kind: String,
    pub external_id: String,
    pub local_id: Option<String>,
    pub title: String,
    pub summary: String,
    pub before: serde_json::Value,
    pub after: serde_json::Value,
    pub status: String,
    pub created_at: String,
    pub resolved_at: Option<String>,
}

// ---------- Snapshot normalizado (provedor -> sync) ----------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Institution {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub is_sandbox: bool,
    pub supports: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ExtAccount {
    pub external_id: String,
    pub name: String,
    pub kind: String,
    pub currency: String,
    pub balance: Option<i64>,
    pub owner: Option<String>,
    pub number: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ExtCard {
    pub external_id: String,
    pub name: String,
    pub currency: String,
    #[serde(rename = "limit")]
    pub limit: Option<i64>,
    pub balance: Option<i64>,
    pub brand: Option<String>,
    pub last4: Option<String>,
    pub closing_day: Option<u32>,
    pub due_day: Option<u32>,
    pub bills: Vec<serde_json::Value>,
}

/// Aceita string ou número JSON para campos decimais vindos do gateway.
fn de_string_or_number<'de, D>(deserializer: D) -> std::result::Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.map(|v| match v {
        serde_json::Value::String(s) => s,
        other => other.to_string(),
    }))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ExtInvestment {
    pub external_id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind_type: String,
    pub subtype: Option<String>,
    pub code: Option<String>,
    pub isin: Option<String>,
    pub currency: String,
    pub balance: Option<i64>,
    #[serde(default, deserialize_with = "de_string_or_number")]
    pub quantity: Option<String>,
    #[serde(default, deserialize_with = "de_string_or_number")]
    pub unit_price: Option<String>,
    pub amount_original: Option<i64>,
    pub amount_withdrawal: Option<i64>,
    pub due_date: Option<String>,
    pub rate_type: Option<String>,
    #[serde(default, deserialize_with = "de_string_or_number")]
    pub rate: Option<String>,
    #[serde(default, deserialize_with = "de_string_or_number")]
    pub fixed_annual_rate: Option<String>,
    pub issuer: Option<String>,
    pub owner: Option<String>,
    pub reference_date: Option<String>,
}

/// Operação de crédito normalizada (Fase 3.6). Valores monetários em
/// centavos inteiros da moeda da operação; taxa anual em pontos-base.
/// Campos ausentes vêm `None` — o desktop decide entre conta `loan` e
/// passivo manual conforme a suficiência dos dados (ver `sync.rs`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ExtLoan {
    pub external_id: String,
    pub name: Option<String>,
    pub account_external_id: Option<String>,
    #[serde(rename = "type")]
    pub kind_type: Option<String>,
    pub principal: Option<i64>,
    pub outstanding_balance: Option<i64>,
    #[serde(default, deserialize_with = "de_string_or_number")]
    pub annual_rate_bps: Option<String>,
    pub term_months: Option<i64>,
    pub paid_installments: Option<i64>,
    pub system: Option<String>,
    pub currency: String,
    pub start_date: Option<String>,
    pub due_day: Option<i64>,
    pub next_due_date: Option<String>,
    pub final_due_date: Option<String>,
    pub status: Option<String>,
}

impl ExtLoan {
    /// Impressão dos termos financeiros que definem a operação: o saldo
    /// devedor **não** entra (ele anda com o cronograma e com pagamentos,
    /// sem que isso seja uma alteração da operação). Mudança aqui gera
    /// revisão `loan_changed`, nunca sobrescreve o registro local.
    pub fn terms_fingerprint(&self) -> String {
        let system = self
            .system
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase();
        [
            self.account_external_id.as_deref().unwrap_or("").to_string(),
            self.kind_type.as_deref().unwrap_or("").to_string(),
            self.principal.unwrap_or(0).to_string(),
            self.annual_rate_bps.as_deref().unwrap_or("").to_string(),
            self.term_months.unwrap_or(0).to_string(),
            system,
            self.currency.clone(),
            self.start_date.as_deref().unwrap_or("").to_string(),
            self.due_day.unwrap_or(0).to_string(),
        ]
        .join("\u{1f}")
    }

    /// Resumo compacto para `before`/`after` de revisões de crédito.
    pub fn summary(&self) -> serde_json::Value {
        serde_json::json!({
            "description": self.name.clone().unwrap_or_else(|| "Operação de crédito".into()),
            "amount": self.outstanding_balance.or(self.principal).unwrap_or(0),
            "date": self.start_date,
            "direction": "debit",
            "principal": self.principal,
            "outstandingBalance": self.outstanding_balance,
            "annualRateBps": self.annual_rate_bps.as_deref().and_then(|s| s.parse::<i64>().ok()),
            "termMonths": self.term_months,
            "currency": self.currency,
            "type": self.kind_type,
            "accountExternalId": self.account_external_id,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ExtTransaction {
    pub external_id: String,
    pub account_external_id: String,
    pub card_external_id: Option<String>,
    pub date: String,
    pub description: String,
    pub amount: i64,
    pub direction: String,
    pub operation_type: Option<String>,
    pub installment_number: Option<i64>,
    pub total_installments: Option<i64>,
    pub bill_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct NormalizedSnapshot {
    pub institution_name: Option<String>,
    pub accounts: Vec<ExtAccount>,
    pub cards: Vec<ExtCard>,
    pub investments: Vec<ExtInvestment>,
    pub loans: Vec<ExtLoan>,
    pub transactions: Vec<ExtTransaction>,
    pub window_from: Option<String>,
    pub complete: bool,
    pub warnings: Vec<String>,
}

impl ExtTransaction {
    /// Fingerprint canônico e determinístico (sem hash dependente do processo).
    pub fn fingerprint(&self) -> String {
        [
            self.account_external_id.as_str(),
            self.card_external_id.as_deref().unwrap_or(""),
            self.date.as_str(),
            &self.amount.abs().to_string(),
            self.direction.as_str(),
            self.description.as_str(),
            self.operation_type.as_deref().unwrap_or(""),
            &self.installment_number.unwrap_or(0).to_string(),
            self.bill_id.as_deref().unwrap_or(""),
        ]
        .join("\u{1f}")
    }

    pub fn signal_text(&self) -> String {
        normalize_text(&format!(
            "{} {}",
            self.description,
            self.operation_type.as_deref().unwrap_or("")
        ))
    }

    pub fn is_transfer_signal(&self) -> bool {
        let text = self.signal_text();
        text.contains("transfer")
            || text.contains("entre contas")
            || text.contains("pagamento de fatura")
            || text.contains("pagamento fatura")
    }

    pub fn is_refund_signal(&self) -> bool {
        let text = self.signal_text();
        text.contains("estorno")
            || text.contains("reembolso")
            || text.contains(" refund")
            || text.starts_with("refund")
            || text.contains("devol")
            || text.contains("revers")
    }

    pub fn is_bill_payment_signal(&self) -> bool {
        let text = self.signal_text();
        text.contains("fatura") && text.contains("pagamento")
            || text.contains("pagamento de fatura")
            || text.contains("bill payment")
    }
}

#[allow(dead_code)]
pub fn fingerprint_of(snapshot_json: &serde_json::Value) -> String {
    match serde_json::from_value::<ExtTransaction>(snapshot_json.clone()) {
        Ok(tx) => tx.fingerprint(),
        Err(_) => snapshot_json.to_string(),
    }
}

/// Resumo compacto de uma transação externa para `before`/`after` de revisões.
pub fn tx_summary(tx: &ExtTransaction) -> serde_json::Value {
    serde_json::json!({
        "amount": tx.amount.abs(),
        "date": tx.date,
        "description": tx.description,
        "direction": normalize_direction(&tx.direction),
    })
}

pub fn normalize_direction(direction: &str) -> String {
    match direction.to_ascii_lowercase().as_str() {
        "credit" | "c" | "in" | "entrada" => "credit".to_string(),
        _ => "debit".to_string(),
    }
}

pub fn format_brl(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.abs();
    format!("{sign}R$ {},{:02}", abs / 100, abs % 100)
}
