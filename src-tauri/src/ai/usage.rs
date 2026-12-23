//! Custo e uso de IA (Fase 6.2): tabela de preços padrão/configurável,
//! extração de tokens dos protocolos, estimativa quando o provedor não
//! devolve o uso e cálculo determinístico do custo em micros USD.
//!
//! Convenções documentadas:
//! - Preços são USD por milhão de tokens (entrada/saída). Custo local
//!   (loopback ou provedor local ollama/lmstudio/llamacpp) é sempre 0.
//! - `cost_usd_micros = round(input_tokens * preço_in + output_tokens *
//!   preço_out)` — com preço por milhão, tokens × preço já dá micros
//!   (1 USD = 1_000_000 micros; tokens/1e6 × preço × 1e6 = tokens × preço).
//! - Tokens ausentes do provedor são estimados por caracteres/4
//!   (heurística ~4 caracteres/token) e marcados como estimados; nunca são
//!   inventados como "reais".
//! - Modelo sem preço padrão nem configurado: custo 0, `price_known=false`
//!   e registro estimado. Configure `pricingOverrides` para estimá-lo.
use super::settings::{AiSettings, PriceOverride};
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct PriceRule {
    pub provider: String,
    pub model: String,
    pub input_usd_per_million: f64,
    pub output_usd_per_million: f64,
}

/// Padrões por provedor/modelo (referência de mercado no momento da Fase 6;
/// são estimativas configuráveis, não garantia de fatura). Provedores por
/// assinatura/roteamento variável (OpenCode, OpenRouter) não têm padrão:
/// o uso é contado, o custo fica 0/desconhecido até haver sobrescrita.
pub fn default_prices() -> Vec<PriceRule> {
    let rule = |provider: &str, model: &str, input: f64, output: f64| PriceRule {
        provider: provider.into(),
        model: model.into(),
        input_usd_per_million: input,
        output_usd_per_million: output,
    };
    vec![
        rule("openai", "gpt-4.1-mini", 0.40, 1.60),
        rule("openai", "gpt-4.1", 2.00, 8.00),
        rule("openai", "gpt-4o-mini", 0.15, 0.60),
        rule("openai", "gpt-4o", 2.50, 10.00),
        rule("openai", "*", 0.40, 1.60),
        rule("anthropic", "claude-sonnet-4-5", 3.00, 15.00),
        rule("anthropic", "claude-haiku-4-5", 1.00, 5.00),
        rule("anthropic", "*", 3.00, 15.00),
        rule("deepseek", "deepseek-chat", 0.27, 1.10),
        rule("deepseek", "deepseek-reasoner", 0.55, 2.19),
        rule("deepseek", "*", 0.27, 1.10),
    ]
}

pub fn is_local_provider(provider: &str) -> bool {
    matches!(provider, "ollama" | "lmstudio" | "llamacpp")
}

/// (preço_in, preço_out, conhecido). Ordem: local = 0 conhecido; sobrescrita
/// provedor+modelo; sobrescrita só modelo; padrão provedor+modelo; padrão
/// provedor+`*`. Sem regra: (0, 0, false).
pub fn price_for(
    settings: &AiSettings,
    provider: &str,
    model: &str,
) -> (f64, f64, bool) {
    if settings.is_local() || is_local_provider(provider) {
        return (0.0, 0.0, true);
    }
    if let Some(overrides) = &settings.pricing_overrides {
        for entry in overrides {
            if entry_matches(entry, Some(provider), model) {
                return (entry.input_usd_per_million, entry.output_usd_per_million, true);
            }
        }
        for entry in overrides {
            if entry_matches(entry, None, model) {
                return (entry.input_usd_per_million, entry.output_usd_per_million, true);
            }
        }
    }
    let defaults = default_prices();
    for rule in &defaults {
        if rule.provider == provider && rule.model == model {
            return (rule.input_usd_per_million, rule.output_usd_per_million, true);
        }
    }
    for rule in &defaults {
        if rule.provider == provider && rule.model == "*" {
            return (rule.input_usd_per_million, rule.output_usd_per_million, true);
        }
    }
    (0.0, 0.0, false)
}

fn entry_matches(entry: &PriceOverride, provider: Option<&str>, model: &str) -> bool {
    if entry.model != model {
        return false;
    }
    match (&entry.provider, provider) {
        (Some(configured), Some(actual)) => configured == actual,
        (None, None) => true,
        (Some(_), None) => false,
        (None, Some(_)) => false,
    }
}

pub fn cost_usd_micros(input_tokens: i64, output_tokens: i64, input_price: f64, output_price: f64) -> i64 {
    let value = input_tokens.max(0) as f64 * input_price
        + output_tokens.max(0) as f64 * output_price;
    if !value.is_finite() || value <= 0.0 {
        0
    } else {
        value.round() as i64
    }
}

pub fn micros_to_usd(micros: i64) -> f64 {
    micros as f64 / 1_000_000.0
}

/// Tokens (entrada, saída) declarados pelo provedor em qualquer protocolo:
/// Chat Completions (`prompt_tokens`/`completion_tokens`), Responses e
/// Anthropic (`input_tokens`/`output_tokens`) e o Ollama já normalizado em
/// `parse_reply` (`inputTokens`/`outputTokens`).
pub fn extract_tokens(usage: &Value) -> (Option<i64>, Option<i64>) {
    let pick = |keys: &[&str]| -> Option<i64> {
        keys.iter()
            .find_map(|key| usage.get(key).and_then(Value::as_i64))
            .filter(|value| *value >= 0)
    };
    (
        pick(&["input_tokens", "prompt_tokens", "inputTokens", "promptTokens"]),
        pick(&["output_tokens", "completion_tokens", "outputTokens", "completionTokens"]),
    )
}

/// Estimativa documentada quando o provedor não devolve tokens:
/// ~4 caracteres por token (tetos: ceil), mínimo 0 para texto vazio.
pub fn estimate_tokens_from_text(text: &str) -> i64 {
    let chars = text.chars().count() as i64;
    (chars + 3) / 4
}

/// Registro completo de uma chamada, pronto para `store::record_usage`.
#[derive(Clone, Debug)]
pub struct UsageRecord {
    pub created_at: String,
    pub provider: String,
    pub protocol: String,
    pub model: String,
    pub activity: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_usd_micros: i64,
    pub estimated: bool,
    pub price_known: bool,
    pub conversation_id: Option<String>,
    pub user_id: String,
}

/// Monta o registro de uma resposta concluída. `request_text`/`reply_text`
/// são usados só para a estimativa quando faltam tokens do provedor.
#[allow(clippy::too_many_arguments)]
pub fn build_record(
    settings: &AiSettings,
    activity: &str,
    usage: &Value,
    request_text: &str,
    reply_text: &str,
    conversation_id: Option<&str>,
    user_id: Option<&str>,
    created_at: String,
) -> UsageRecord {
    let (reported_in, reported_out) = extract_tokens(usage);
    let estimated_in = reported_in.is_none();
    let estimated_out = reported_out.is_none();
    let input_tokens = reported_in.unwrap_or_else(|| estimate_tokens_from_text(request_text));
    let output_tokens = reported_out.unwrap_or_else(|| estimate_tokens_from_text(reply_text));
    let (input_price, output_price, price_known) =
        price_for(settings, &settings.provider, &settings.model);
    UsageRecord {
        created_at,
        provider: settings.provider.clone(),
        protocol: settings.protocol.clone(),
        model: settings.model.clone(),
        activity: activity.to_string(),
        input_tokens,
        output_tokens,
        cost_usd_micros: cost_usd_micros(input_tokens, output_tokens, input_price, output_price),
        estimated: estimated_in || estimated_out || !price_known,
        price_known,
        conversation_id: conversation_id.filter(|id| !id.is_empty()).map(str::to_string),
        user_id: user_id.unwrap_or("").to_string(),
    }
}

pub fn default_prices_value() -> Value {
    Value::Array(
        default_prices()
            .into_iter()
            .map(|rule| {
                json!({
                    "provider": rule.provider,
                    "model": rule.model,
                    "inputUsdPerMillion": rule.input_usd_per_million,
                    "outputUsdPerMillion": rule.output_usd_per_million
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings_for(provider: &str, model: &str) -> AiSettings {
        let mut s = AiSettings::default();
        s.provider = provider.into();
        s.model = model.into();
        s
    }

    #[test]
    fn cost_is_computed_in_micros_per_million_tokens() {
        // 1M tokens de entrada a USD 0.40/M + 1M de saída a USD 1.60/M = USD 2,00.
        assert_eq!(cost_usd_micros(1_000_000, 1_000_000, 0.40, 1.60), 2_000_000);
        // 500k/250k nos mesmos preços: 0,20 + 0,40 = USD 0,60.
        assert_eq!(cost_usd_micros(500_000, 250_000, 0.40, 1.60), 600_000);
        assert_eq!(cost_usd_micros(0, 0, 0.40, 1.60), 0);
        assert_eq!(cost_usd_micros(-5, -1, 0.40, 1.60), 0);
        assert_eq!(micros_to_usd(600_000), 0.6);
    }

    #[test]
    fn default_and_override_prices_resolve_in_order() {
        let s = settings_for("openai", "gpt-4.1-mini");
        assert_eq!(price_for(&s, "openai", "gpt-4.1-mini"), (0.40, 1.60, true));
        // Wildcard do provedor cobre modelo fora da tabela.
        assert_eq!(price_for(&s, "openai", "modelo-novo"), (0.40, 1.60, true));
        // Sem padrão (OpenRouter varia por modelo): desconhecido.
        assert_eq!(price_for(&s, "openrouter", "x/y"), (0.0, 0.0, false));
        // Sobrescrita provedor+modelo vence o padrão; só-modelo é o próximo nível.
        let mut s2 = settings_for("openrouter", "x/y");
        s2.pricing_overrides = Some(vec![
            PriceOverride {
                provider: Some("openrouter".into()),
                model: "x/y".into(),
                input_usd_per_million: 1.0,
                output_usd_per_million: 2.0,
            },
            PriceOverride {
                provider: None,
                model: "x/y".into(),
                input_usd_per_million: 9.0,
                output_usd_per_million: 9.0,
            },
        ]);
        assert_eq!(price_for(&s2, "openrouter", "x/y"), (1.0, 2.0, true));
        assert_eq!(price_for(&s2, "deepseek", "x/y"), (9.0, 9.0, true));
    }

    #[test]
    fn local_cost_is_zero() {
        let mut s = settings_for("ollama", "qwen3:8b");
        s.protocol = "ollama".into();
        s.base_url = "http://127.0.0.1:11434".into();
        assert_eq!(price_for(&s, "ollama", "qwen3:8b"), (0.0, 0.0, true));
        let record = build_record(
            &s,
            "chat_simple",
            &json!({"inputTokens": 100, "outputTokens": 50}),
            "pedido",
            "resposta",
            None,
            None,
            "2026-01-01T00:00:00.000Z".into(),
        );
        assert_eq!(record.cost_usd_micros, 0);
        assert!(!record.estimated);
    }

    #[test]
    fn tokens_are_extracted_from_every_protocol_shape() {
        assert_eq!(
            extract_tokens(&json!({"prompt_tokens": 10, "completion_tokens": 4})),
            (Some(10), Some(4))
        );
        assert_eq!(
            extract_tokens(&json!({"input_tokens": 7, "output_tokens": 3})),
            (Some(7), Some(3))
        );
        assert_eq!(
            extract_tokens(&json!({"inputTokens": 5, "outputTokens": 2})),
            (Some(5), Some(2))
        );
        assert_eq!(extract_tokens(&json!({})), (None, None));
        assert_eq!(extract_tokens(&json!({"input_tokens": -1})), (None, None));
    }

    #[test]
    fn missing_tokens_are_estimated_by_characters_and_flagged() {
        let s = settings_for("openai", "gpt-4.1-mini");
        // 8 chars -> 2 tokens estimados; 4 chars -> 1.
        assert_eq!(estimate_tokens_from_text("12345678"), 2);
        assert_eq!(estimate_tokens_from_text("1234"), 1);
        assert_eq!(estimate_tokens_from_text(""), 0);
        let record = build_record(
            &s,
            "chat_simple",
            &json!({}),
            "12345678",
            "1234",
            Some("c1"),
            Some("u1"),
            "2026-01-01T00:00:00.000Z".into(),
        );
        assert_eq!(record.input_tokens, 2);
        assert_eq!(record.output_tokens, 1);
        assert!(record.estimated);
        assert!(record.price_known);
        // 2*0.40 + 1*1.60 = 2.4 micros -> arredonda para 2.
        assert_eq!(record.cost_usd_micros, 2);
        assert_eq!(record.conversation_id.as_deref(), Some("c1"));
        assert_eq!(record.user_id, "u1");
    }

    #[test]
    fn unknown_price_is_zero_flagged_and_estimated() {
        let mut s = settings_for("openrouter", "x/y");
        s.base_url = "https://openrouter.ai/api/v1".into();
        let record = build_record(
            &s,
            "chat_simple",
            &json!({"prompt_tokens": 1000, "completion_tokens": 500}),
            "",
            "",
            None,
            None,
            "2026-01-01T00:00:00.000Z".into(),
        );
        assert_eq!(record.cost_usd_micros, 0);
        assert!(!record.price_known);
        assert!(record.estimated);
        assert_eq!(record.input_tokens, 1000);
    }
}
