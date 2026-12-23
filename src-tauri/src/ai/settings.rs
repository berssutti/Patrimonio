use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, net::IpAddr};

/// Atividades da IA (Fase 6.1) que podem ter provedor/modelo próprios em
/// `activityModels`. A conversa comum usa `chat_simple`; a categorização usa
/// `categorization`. As demais ficam disponíveis para a 6B rotear análises
/// específicas sem trocar o modelo do chat.
pub const ACTIVITY_IDS: [&str; 5] = [
    "categorization",
    "chat_simple",
    "investment_analysis",
    "complex_planning",
    "sensitive_data",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AiActivity {
    Categorization,
    ChatSimple,
    InvestmentAnalysis,
    ComplexPlanning,
    SensitiveData,
}

impl AiActivity {
    pub fn id(self) -> &'static str {
        match self {
            AiActivity::Categorization => "categorization",
            AiActivity::ChatSimple => "chat_simple",
            AiActivity::InvestmentAnalysis => "investment_analysis",
            AiActivity::ComplexPlanning => "complex_planning",
            AiActivity::SensitiveData => "sensitive_data",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        ACTIVITY_IDS.iter().find_map(|candidate| {
            (*candidate == id).then_some(match *candidate {
                "categorization" => AiActivity::Categorization,
                "chat_simple" => AiActivity::ChatSimple,
                "investment_analysis" => AiActivity::InvestmentAnalysis,
                "complex_planning" => AiActivity::ComplexPlanning,
                _ => AiActivity::SensitiveData,
            })
        })
    }
}

pub const SUPPORTED_PROTOCOLS: [&str; 4] = ["openai", "openai_responses", "anthropic", "ollama"];

/// Sobrescrita opcional de provedor/modelo para uma atividade (Fase 6.1).
/// Cada campo ausente herda o valor principal. `privacyMode` é a política
/// opcional da atividade; `localOnly`, quando verdadeiro, exige endpoint em
/// loopback para a atividade marcada (uso previsto: dados sensíveis).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ActivityModelOverride {
    pub provider: Option<String>,
    pub protocol: Option<String>,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u32>,
    pub privacy_mode: Option<String>,
    pub local_only: Option<bool>,
}

/// Provedor/modelo alternativo usado somente em falha transitória (Fase 6.1).
/// A política de privacidade é herdada da configuração principal/atividade;
/// o fallback nunca recebe dados que o provedor principal não poderia
/// receber (ver `ai::fallback_action`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FallbackSettings {
    pub provider: String,
    pub protocol: String,
    pub base_url: String,
    pub model: String,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u32>,
}

/// Preço configurável por provedor/modelo em USD por milhão de tokens
/// (Fase 6.2). `provider` ausente casa qualquer provedor com este modelo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PriceOverride {
    pub provider: Option<String>,
    pub model: String,
    pub input_usd_per_million: f64,
    pub output_usd_per_million: f64,
}

/// Periodicidade dos relatórios proativos (Fase 6.6, backend na 6B).
/// Somente `"monthly"` é suportado: a revisão do mês `M` vence no dia
/// `dayOfMonth` do mês `M+1` (1..=28, para valer em fevereiro também).
/// Ausente em configurações antigas ⇒ desativado (`enabled = false`),
/// resolvido por [`AiSettings::report_schedule_effective`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReportSchedule {
    pub enabled: bool,
    pub frequency: String,
    pub day_of_month: u32,
}

impl Default for ReportSchedule {
    fn default() -> Self {
        Self {
            enabled: false,
            frequency: "monthly".into(),
            day_of_month: 1,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AiSettings {
    pub provider: String,
    pub protocol: String,
    pub base_url: String,
    pub model: String,
    pub privacy_mode: String,
    pub temperature: f64,
    pub max_tokens: u32,
    pub monthly_limit_usd: f64,
    #[serde(default)]
    pub allowed_tools: Option<Vec<String>>,
    /// Modelo/provedor por atividade (Fase 6.1). Ausente em configurações
    /// antigas: todas as atividades usam o provedor principal.
    #[serde(default)]
    pub activity_models: Option<BTreeMap<String, ActivityModelOverride>>,
    /// Fallback transitório opcional (Fase 6.1).
    #[serde(default)]
    pub fallback: Option<FallbackSettings>,
    /// Tabela de preços configurável (Fase 6.2); complementa os padrões de
    /// `ai::usage::default_prices`.
    #[serde(default)]
    pub pricing_overrides: Option<Vec<PriceOverride>>,
    /// Agendamento dos relatórios proativos (Fase 6.6). Ausente em
    /// configurações antigas: vale o padrão desativado.
    #[serde(default)]
    pub report_schedule: Option<ReportSchedule>,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            provider: "opencode".into(),
            protocol: "openai".into(),
            base_url: "https://opencode.ai/inference/go/openai/v1".into(),
            model: "deepseek-v4.1-flash".into(),
            privacy_mode: "pseudonymized".into(),
            temperature: 0.2,
            max_tokens: 900,
            monthly_limit_usd: 5.0,
            allowed_tools: None,
            activity_models: None,
            fallback: None,
            pricing_overrides: None,
            report_schedule: None,
        }
    }
}

pub fn presets() -> Value {
    json!([
        {
            "id": "opencode",
            "name": "OpenCode Go",
            "protocol": "openai",
            "baseUrl": "https://opencode.ai/inference/go/openai/v1",
            "model": "deepseek-v4.1-flash",
            "requiresKey": true,
            "local": false,
            "note": "Endpoint OpenAI-compatible do OpenCode Go. Requer assinatura e chave do Console; a sessão é enviada em x-opencode-session. Verifique os termos de uso antes de usar dados reais."
        },
        {
            "id": "opencode_payg",
            "name": "OpenCode Console (pagamento por uso)",
            "protocol": "openai",
            "baseUrl": "https://opencode.ai/inference/openai/v1",
            "model": "deepseek-v4.1-flash",
            "requiresKey": true,
            "local": false,
            "note": "Endpoint OpenAI-compatible do OpenCode Console com pagamento por uso."
        },
        {
            "id": "openai",
            "name": "OpenAI",
            "protocol": "openai",
            "baseUrl": "https://api.openai.com/v1",
            "model": "gpt-4.1-mini",
            "requiresKey": true,
            "local": false,
            "note": "Chat Completions compatível (protocolo openai). Para a Responses API nativa, troque o protocolo para openai_responses."
        },
        {
            "id": "anthropic",
            "name": "Anthropic",
            "protocol": "anthropic",
            "baseUrl": "https://api.anthropic.com/v1",
            "model": "claude-sonnet-4-5",
            "requiresKey": true,
            "local": false,
            "note": "API Messages da Anthropic."
        },
        {
            "id": "ollama",
            "name": "Ollama (local)",
            "protocol": "ollama",
            "baseUrl": "http://127.0.0.1:11434",
            "model": "qwen3:8b",
            "requiresKey": false,
            "local": true,
            "note": "Executa no seu computador. Use um modelo instalado com suporte a ferramentas."
        },
        {
            "id": "lmstudio",
            "name": "LM Studio (local)",
            "protocol": "openai",
            "baseUrl": "http://127.0.0.1:1234/v1",
            "model": "local-model",
            "requiresKey": false,
            "local": true,
            "note": "Servidor local do LM Studio (OpenAI-compatible). Informe o modelo carregado no LM Studio; chave normalmente não é exigida."
        },
        {
            "id": "llamacpp",
            "name": "llama.cpp (local)",
            "protocol": "openai",
            "baseUrl": "http://127.0.0.1:8080/v1",
            "model": "llama-cpp",
            "requiresKey": false,
            "local": true,
            "note": "llama-server local (OpenAI-compatible em /chat/completions). O nome do modelo pode ser ignorado pelo servidor."
        },
        {
            "id": "openrouter",
            "name": "OpenRouter",
            "protocol": "openai",
            "baseUrl": "https://openrouter.ai/api/v1",
            "model": "openai/gpt-4.1-mini",
            "requiresKey": true,
            "local": false,
            "note": "OpenRouter (OpenAI-compatible). O preço varia por modelo roteado: configure pricingOverrides para o limite mensal estimar o custo."
        },
        {
            "id": "deepseek",
            "name": "DeepSeek",
            "protocol": "openai",
            "baseUrl": "https://api.deepseek.com/v1",
            "model": "deepseek-chat",
            "requiresKey": true,
            "local": false,
            "note": "API da DeepSeek (OpenAI-compatible). Confirme o modelo disponível na sua conta."
        },
        {
            "id": "custom",
            "name": "Endpoint personalizado",
            "protocol": "openai",
            "baseUrl": "https://seu-servidor.exemplo/v1",
            "model": "modelo",
            "requiresKey": true,
            "local": false,
            "note": "Aceita protocolos OpenAI-compatible, OpenAI Responses, Anthropic Messages ou Ollama."
        }
    ])
}

pub fn privacy_modes() -> Value {
    json!([
        {"id": "local", "label": "Local", "description": "Somente servidor em loopback neste computador. Nenhum dado sai do dispositivo."},
        {"id": "aggregate", "label": "Agregado", "description": "Somente totais por categoria, classe e período. Ferramentas com contas, metas nominais ou transações individuais ficam indisponíveis."},
        {"id": "pseudonymized", "label": "Pseudonimizado", "description": "Nomes de pessoas, contas, cartões e metas são substituídos por tokens locais antes do envio. Valores e datas são preservados."},
        {"id": "custom", "label": "Personalizado", "description": "Você escolhe quais ferramentas o assistente pode usar. Os resultados autorizados seguem sem substituição de nomes."},
        {"id": "disabled", "label": "Desativado", "description": "Nenhuma função de IA é executada. O restante do aplicativo continua disponível."}
    ])
}

pub fn activities() -> Value {
    json!([
        {"id": "categorization", "label": "Categorização", "description": "Classificação de lançamentos importados/sugeridos."},
        {"id": "chat_simple", "label": "Conversa simples", "description": "Assistente IA e perguntas rápidas."},
        {"id": "investment_analysis", "label": "Análise de investimentos", "description": "Perguntas e análises de carteira/investimentos."},
        {"id": "complex_planning", "label": "Planejamento complexo", "description": "Simulações e planejamento de várias etapas."},
        {"id": "sensitive_data", "label": "Dados sensíveis", "description": "Atividade marcada que deve ficar em provedor local quando localOnly está ativo."}
    ])
}

pub fn provider_requires_key(settings: &AiSettings) -> bool {
    provider_requires_key_for(&settings.provider, &settings.protocol)
}

pub fn provider_requires_key_for(provider: &str, protocol: &str) -> bool {
    match provider {
        "ollama" | "lmstudio" | "llamacpp" => false,
        "custom" => protocol != "ollama",
        _ => true,
    }
}

fn validate_provider_protocol(provider: &str, protocol: &str) -> Result<(), String> {
    if !SUPPORTED_PROTOCOLS.contains(&protocol) {
        return Err("Protocolo de IA inválido.".into());
    }
    // "local" não é um provedor válido; a lista aceita é a dos presets.
    let supported = [
        "opencode",
        "opencode_payg",
        "openai",
        "anthropic",
        "ollama",
        "lmstudio",
        "llamacpp",
        "openrouter",
        "deepseek",
        "custom",
    ];
    if !supported.contains(&provider) {
        return Err("Provedor de IA inválido.".into());
    }
    match provider {
        "anthropic" if protocol != "anthropic" => {
            Err("O provedor Anthropic usa o protocolo Messages.".into())
        }
        "ollama" if protocol != "ollama" => {
            Err("O Ollama usa o protocolo nativo /api/chat.".into())
        }
        "openai" if !matches!(protocol, "openai" | "openai_responses") => {
            Err("A OpenAI usa Chat Completions ou a Responses API.".into())
        }
        "opencode" | "opencode_payg" | "lmstudio" | "llamacpp" | "openrouter" | "deepseek"
            if protocol != "openai" =>
        {
            Err("Este provedor usa o protocolo OpenAI-compatible (Chat Completions).".into())
        }
        _ => Ok(()),
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_endpoint_fields(
    provider: &str,
    protocol: &str,
    base_url: &str,
    model: &str,
    privacy_mode: &str,
    temperature: f64,
    max_tokens: u32,
) -> Result<(), String> {
    if model.trim().is_empty() || model.chars().count() > 200 {
        return Err("Informe um modelo válido.".into());
    }
    validate_provider_protocol(provider, protocol)?;
    if !["local", "aggregate", "pseudonymized", "custom", "disabled"]
        .contains(&privacy_mode)
    {
        return Err("Modo de privacidade inválido.".into());
    }
    if !temperature.is_finite() || !(0.0..=2.0).contains(&temperature) {
        return Err("Temperatura deve ficar entre 0 e 2.".into());
    }
    if !(64..=8192).contains(&max_tokens) {
        return Err("Limite de resposta deve ficar entre 64 e 8192 tokens.".into());
    }
    let url = Url::parse(base_url).map_err(|_| "URL do provedor inválida.")?;
    if !["http", "https"].contains(&url.scheme()) {
        return Err("A URL deve usar http ou https.".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Não informe usuário ou senha na URL.".into());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("A URL base não deve conter consulta ou fragmento.".into());
    }
    if url.host_str().is_none() {
        return Err("A URL precisa de um host.".into());
    }
    if !is_local_url(base_url) && url.scheme() != "https" {
        return Err(
            "Provedores externos exigem HTTPS. HTTP é aceito apenas em loopback.".into(),
        );
    }
    if privacy_mode == "local" && !is_local_url(base_url) {
        return Err(
            "O modo Local aceita apenas servidor em loopback. Escolha outro modo ou use o Ollama local."
                .into(),
        );
    }
    Ok(())
}

impl AiSettings {
    pub fn validate(&self) -> Result<(), String> {
        self.validate_core()?;
        self.validate_activity_models()?;
        self.validate_fallback()?;
        self.validate_pricing_overrides()?;
        self.validate_report_schedule()?;
        Ok(())
    }

    fn validate_report_schedule(&self) -> Result<(), String> {
        let Some(schedule) = &self.report_schedule else {
            return Ok(());
        };
        if schedule.frequency.trim().to_ascii_lowercase() != "monthly" {
            return Err(
                "Periodicidade de relatórios inválida: somente \"monthly\" é suportado.".into(),
            );
        }
        if !(1..=28).contains(&schedule.day_of_month) {
            return Err("Dia do relatório mensal deve ficar entre 1 e 28.".into());
        }
        Ok(())
    }

    /// Agendamento efetivo: o configurado (com frequência normalizada) ou o
    /// padrão desativado das configurações antigas sem o campo.
    pub fn report_schedule_effective(&self) -> ReportSchedule {
        match &self.report_schedule {
            Some(schedule) => ReportSchedule {
                enabled: schedule.enabled,
                frequency: "monthly".into(),
                day_of_month: schedule.day_of_month.clamp(1, 28),
            },
            None => ReportSchedule::default(),
        }
    }

    /// Validação dos campos centrais (endpoint/modo/limite/ferramentas),
    /// sem revalidar mapa de atividades/fallback. Usada pelas rotas sobre a
    /// configuração já efetiva da atividade: uma combinação inválida só
    /// para o fallback daquela atividade não bloqueia o provedor principal
    /// (o fallback é negado em tempo de execução pela elegibilidade).
    pub fn validate_core(&self) -> Result<(), String> {
        validate_endpoint_fields(
            &self.provider,
            &self.protocol,
            &self.base_url,
            &self.model,
            &self.privacy_mode,
            self.temperature,
            self.max_tokens,
        )?;
        if !self.monthly_limit_usd.is_finite()
            || !(0.0..=100_000.0).contains(&self.monthly_limit_usd)
        {
            return Err("Limite mensal inválido.".into());
        }
        if let Some(tools) = &self.allowed_tools {
            if tools.len() > 40 {
                return Err("Lista de ferramentas permitidas muito longa.".into());
            }
        }
        if self.privacy_mode == "custom" && self.allowed_tools.is_none() {
            return Err("No modo Personalizado, escolha explicitamente as ferramentas permitidas (a lista pode ser vazia).".into());
        }
        Ok(())
    }

    fn validate_activity_models(&self) -> Result<(), String> {
        let Some(map) = &self.activity_models else {
            return Ok(());
        };
        for (id, override_) in map {
            if AiActivity::from_id(id).is_none() {
                return Err(format!("Atividade de IA desconhecida: {id}."));
            }
            let effective = self.merged_activity(id);
            validate_endpoint_fields(
                &effective.provider,
                &effective.protocol,
                &effective.base_url,
                &effective.model,
                &effective.privacy_mode,
                effective.temperature,
                effective.max_tokens,
            )
            .map_err(|error| format!("Configuração da atividade {id}: {error}"))?;
            if override_.local_only == Some(true) && !is_local_url(&effective.base_url) {
                return Err(format!(
                    "A atividade {id} exige provedor local (loopback), mas o endpoint resolvido é externo. Configure um provedor local para esta atividade."
                ));
            }
        }
        Ok(())
    }

    fn validate_fallback(&self) -> Result<(), String> {
        let Some(fallback) = &self.fallback else {
            return Ok(());
        };
        validate_endpoint_fields(
            &fallback.provider,
            &fallback.protocol,
            &fallback.base_url,
            &fallback.model,
            &self.privacy_mode,
            fallback.temperature.unwrap_or(self.temperature),
            fallback.max_tokens.unwrap_or(self.max_tokens),
        )
        .map_err(|error| format!("Configuração do fallback: {error}"))
    }

    fn validate_pricing_overrides(&self) -> Result<(), String> {
        let Some(overrides) = &self.pricing_overrides else {
            return Ok(());
        };
        if overrides.len() > 100 {
            return Err("Tabela de preços muito longa.".into());
        }
        for entry in overrides {
            if entry.model.trim().is_empty() || entry.model.chars().count() > 200 {
                return Err("Preço configurado com modelo inválido.".into());
            }
            if let Some(provider) = &entry.provider {
                if provider.is_empty() || provider.chars().count() > 64 {
                    return Err("Preço configurado com provedor inválido.".into());
                }
            }
            for price in [entry.input_usd_per_million, entry.output_usd_per_million] {
                if !price.is_finite() || !(0.0..=100_000.0).contains(&price) {
                    return Err("Preço por milhão de tokens inválido (0 a 100000 USD).".into());
                }
            }
        }
        Ok(())
    }

    /// Clone com a sobrescrita da atividade aplicada (sem revalidar o mapa).
    fn merged_activity(&self, activity_id: &str) -> AiSettings {
        let mut effective = self.clone();
        if let Some(map) = &self.activity_models {
            if let Some(override_) = map.get(activity_id) {
                if let Some(value) = &override_.provider {
                    effective.provider = value.clone();
                }
                if let Some(value) = &override_.protocol {
                    effective.protocol = value.clone();
                }
                if let Some(value) = &override_.base_url {
                    effective.base_url = value.clone();
                }
                if let Some(value) = &override_.model {
                    effective.model = value.clone();
                }
                if let Some(value) = &override_.privacy_mode {
                    effective.privacy_mode = value.clone();
                }
                if let Some(value) = override_.temperature {
                    effective.temperature = value;
                }
                if let Some(value) = override_.max_tokens {
                    effective.max_tokens = value;
                }
            }
        }
        effective
    }

    /// Configuração efetiva de uma atividade: provedor principal com a
    /// sobrescrita aplicada e os campos resolvidos validados. Trocar o
    /// modelo de categorização não altera o modelo do chat (e vice-versa),
    /// porque cada atividade resolve apenas a própria sobrescrita.
    pub fn effective_settings(&self, activity: AiActivity) -> Result<AiSettings, String> {
        let effective = self.merged_activity(activity.id());
        validate_endpoint_fields(
            &effective.provider,
            &effective.protocol,
            &effective.base_url,
            &effective.model,
            &effective.privacy_mode,
            effective.temperature,
            effective.max_tokens,
        )
        .map_err(|error| format!("Configuração da atividade {}: {error}", activity.id()))?;
        if self.activity_local_only(activity) && !effective.is_local() {
            return Err(format!(
                "A atividade {} exige provedor local (loopback). Configure um endpoint local para ela.",
                activity.id()
            ));
        }
        Ok(effective)
    }

    pub fn activity_local_only(&self, activity: AiActivity) -> bool {
        self.activity_models
            .as_ref()
            .and_then(|map| map.get(activity.id()))
            .and_then(|override_| override_.local_only)
            .unwrap_or(false)
    }

    /// Resolve o fallback sobre a configuração já efetiva da atividade:
    /// herda modo de privacidade, ferramentas permitidas, limite mensal e
    /// tabela de preços; limpa `fallback`/`activityModels` para o fallback
    /// ser de um só nível (sem cadeia). Assume configuração validada.
    pub fn resolve_fallback(&self, base: &AiSettings) -> Option<AiSettings> {
        let fallback = self.fallback.as_ref()?;
        let mut resolved = base.clone();
        resolved.provider = fallback.provider.clone();
        resolved.protocol = fallback.protocol.clone();
        resolved.base_url = fallback.base_url.clone();
        resolved.model = fallback.model.clone();
        if let Some(value) = fallback.temperature {
            resolved.temperature = value;
        }
        if let Some(value) = fallback.max_tokens {
            resolved.max_tokens = value;
        }
        resolved.fallback = None;
        resolved.activity_models = None;
        Some(resolved)
    }

    pub fn is_local(&self) -> bool {
        is_local_url(&self.base_url)
    }

    pub fn endpoint(&self, suffix: &str) -> String {
        let base = self.base_url.trim_end_matches('/');
        if base.ends_with(suffix) {
            base.to_string()
        } else {
            format!("{base}{suffix}")
        }
    }

    pub fn key_id(&self) -> String {
        Self::key_id_for(&self.provider, &self.base_url)
    }

    pub fn key_id_for(provider: &str, base_url: &str) -> String {
        format!("{}|{}", provider, base_url.trim_end_matches('/'))
    }

    pub fn public_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }
}

pub fn is_local_url(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    if !["http", "https"].contains(&url.scheme()) {
        return false;
    }
    match url.host_str() {
        Some(host) if host.eq_ignore_ascii_case("localhost") => true,
        Some(host) => host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_mode_rejects_remote_and_plain_http_remote() {
        let mut s = AiSettings::default();
        s.privacy_mode = "local".into();
        assert!(s.validate().is_err());
        s.base_url = "http://127.0.0.1:11434".into();
        s.provider = "ollama".into();
        s.protocol = "ollama".into();
        assert!(s.validate().is_ok());
        s.base_url = "http://example.com/v1".into();
        s.privacy_mode = "aggregate".into();
        assert!(s.validate().is_err());
        s.base_url = "https://example.com/v1".into();
        assert!(s.validate().is_ok());
    }

    #[test]
    fn opencode_endpoint_is_built_once() {
        let s = AiSettings::default();
        assert_eq!(
            s.endpoint("/chat/completions"),
            "https://opencode.ai/inference/go/openai/v1/chat/completions"
        );
        assert!(is_local_url("http://localhost:11434"));
        assert!(!is_local_url("https://localhost.evil.example"));
    }

    #[test]
    fn old_config_without_new_fields_loads_and_validates() {
        // Configuração gravada antes da Fase 6: sem activityModels/fallback/
        // pricingOverrides. Deve carregar com padrões vazios retrocompatíveis.
        let old = json!({
            "provider": "opencode",
            "protocol": "openai",
            "baseUrl": "https://opencode.ai/inference/go/openai/v1",
            "model": "deepseek-v4.1-flash",
            "privacyMode": "pseudonymized",
            "temperature": 0.2,
            "maxTokens": 900,
            "monthlyLimitUsd": 5.0,
            "allowedTools": null
        });
        let settings: AiSettings = serde_json::from_value(old).unwrap();
        assert!(settings.activity_models.is_none());
        assert!(settings.fallback.is_none());
        assert!(settings.pricing_overrides.is_none());
        assert!(settings.validate().is_ok());
        // Sem sobrescrita, toda atividade herda o provedor principal.
        assert_eq!(
            settings.effective_settings(AiActivity::Categorization).unwrap().model,
            "deepseek-v4.1-flash"
        );
    }

    #[test]
    fn activity_routing_is_isolated_per_activity() {
        let mut s = AiSettings::default();
        let mut map = BTreeMap::new();
        map.insert(
            "categorization".to_string(),
            ActivityModelOverride {
                model: Some("modelo-barato".into()),
                temperature: Some(0.0),
                ..Default::default()
            },
        );
        s.activity_models = Some(map);
        assert!(s.validate().is_ok());
        let categorization = s.effective_settings(AiActivity::Categorization).unwrap();
        let chat = s.effective_settings(AiActivity::ChatSimple).unwrap();
        assert_eq!(categorization.model, "modelo-barato");
        assert_eq!(categorization.temperature, 0.0);
        // Trocar o modelo de categorização não altera o modelo do chat.
        assert_eq!(chat.model, s.model);
        assert_eq!(chat.temperature, s.temperature);
        assert_eq!(chat.provider, s.provider);
    }

    #[test]
    fn activity_override_can_change_provider_and_privacy() {
        let mut s = AiSettings::default();
        let mut map = BTreeMap::new();
        map.insert(
            "chat_simple".to_string(),
            ActivityModelOverride {
                provider: Some("ollama".into()),
                protocol: Some("ollama".into()),
                base_url: Some("http://127.0.0.1:11434".into()),
                model: Some("qwen3:8b".into()),
                privacy_mode: Some("local".into()),
                ..Default::default()
            },
        );
        s.activity_models = Some(map);
        assert!(s.validate().is_ok());
        let chat = s.effective_settings(AiActivity::ChatSimple).unwrap();
        assert_eq!(chat.provider, "ollama");
        assert_eq!(chat.privacy_mode, "local");
        // As demais atividades continuam no provedor principal externo.
        let other = s.effective_settings(AiActivity::InvestmentAnalysis).unwrap();
        assert_eq!(other.provider, "opencode");
        assert!(!other.is_local());
    }

    #[test]
    fn invalid_activity_overrides_are_rejected() {
        let mut s = AiSettings::default();
        // Atividade desconhecida.
        let mut bad = BTreeMap::new();
        bad.insert("desconhecida".into(), ActivityModelOverride::default());
        s.activity_models = Some(bad.clone());
        assert!(s.validate().is_err());
        // Provedor inválido na sobrescrita.
        s.activity_models = Some(BTreeMap::from([(
            "categorization".into(),
            ActivityModelOverride {
                provider: Some("provedor-inexistente".into()),
                ..Default::default()
            },
        )]));
        assert!(s.validate().is_err());
        // Temperatura fora da faixa na sobrescrita.
        s.activity_models = Some(BTreeMap::from([(
            "categorization".to_string(),
            ActivityModelOverride {
                temperature: Some(3.0),
                ..Default::default()
            },
        )]));
        assert!(s.validate().is_err());
        // URL externa em HTTP puro na sobrescrita.
        s.activity_models = Some(BTreeMap::from([(
            "categorization".to_string(),
            ActivityModelOverride {
                base_url: Some("http://example.com/v1".into()),
                ..Default::default()
            },
        )]));
        assert!(s.validate().is_err());
        let _ = bad;
    }

    #[test]
    fn sensitive_data_local_only_requires_loopback_endpoint() {
        let mut s = AiSettings::default();
        // localOnly com endpoint externo herdado do principal: recusado.
        s.activity_models = Some(BTreeMap::from([(
            "sensitive_data".to_string(),
            ActivityModelOverride {
                local_only: Some(true),
                ..Default::default()
            },
        )]));
        assert!(s.validate().is_err());
        assert!(s.effective_settings(AiActivity::SensitiveData).is_err());
        // Com provedor local configurado para a atividade: aceito.
        s.activity_models = Some(BTreeMap::from([(
            "sensitive_data".to_string(),
            ActivityModelOverride {
                provider: Some("ollama".into()),
                protocol: Some("ollama".into()),
                base_url: Some("http://127.0.0.1:11434".into()),
                model: Some("qwen3:8b".into()),
                privacy_mode: Some("local".into()),
                local_only: Some(true),
                ..Default::default()
            },
        )]));
        assert!(s.validate().is_ok());
        assert!(s.effective_settings(AiActivity::SensitiveData).unwrap().is_local());
        assert!(s.activity_local_only(AiActivity::SensitiveData));
        assert!(!s.activity_local_only(AiActivity::ChatSimple));
    }

    #[test]
    fn fallback_validation_respects_privacy_mode() {
        let mut s = AiSettings::default();
        s.fallback = Some(FallbackSettings {
            provider: "ollama".into(),
            protocol: "ollama".into(),
            base_url: "http://127.0.0.1:11434".into(),
            model: "qwen3:8b".into(),
            temperature: None,
            max_tokens: None,
        });
        assert!(s.validate().is_ok());
        // Fallback externo em HTTP puro: recusado.
        s.fallback.as_mut().unwrap().base_url = "http://example.com/v1".into();
        s.fallback.as_mut().unwrap().provider = "custom".into();
        s.fallback.as_mut().unwrap().protocol = "openai".into();
        assert!(s.validate().is_err());
        // Modo Local com fallback externo (HTTPS): recusado na validação.
        s.base_url = "http://127.0.0.1:11434".into();
        s.provider = "ollama".into();
        s.protocol = "ollama".into();
        s.privacy_mode = "local".into();
        s.fallback.as_mut().unwrap().base_url = "https://api.openai.com/v1".into();
        s.fallback.as_mut().unwrap().provider = "openai".into();
        assert!(s.validate().is_err());
    }

    #[test]
    fn new_presets_validate_and_key_requirements() {
        for preset in presets().as_array().unwrap() {
            let id = preset["id"].as_str().unwrap();
            let mut s = AiSettings::default();
            s.provider = id.into();
            s.protocol = preset["protocol"].as_str().unwrap().into();
            s.base_url = preset["baseUrl"].as_str().unwrap().into();
            s.model = preset["model"].as_str().unwrap().into();
            if preset["local"].as_bool().unwrap_or(false) {
                s.privacy_mode = "local".into();
            }
            assert!(s.validate().is_ok(), "preset {id} deveria validar: {:?}", s.validate());
            assert_eq!(
                provider_requires_key(&s),
                preset["requiresKey"].as_bool().unwrap(),
                "preset {id}"
            );
        }
        for id in ["lmstudio", "llamacpp", "openrouter", "deepseek"] {
            assert!(presets().as_array().unwrap().iter().any(|p| p["id"] == id), "{id}");
        }
    }

    #[test]
    fn openai_provider_accepts_responses_but_opencode_does_not() {
        let mut s = AiSettings::default();
        s.provider = "openai".into();
        s.protocol = "openai_responses".into();
        s.base_url = "https://api.openai.com/v1".into();
        s.model = "gpt-4.1-mini".into();
        assert!(s.validate().is_ok());
        s.provider = "opencode".into();
        assert!(s.validate().is_err());
        // Protocolo desconhecido é recusado em qualquer provedor.
        s.provider = "custom".into();
        s.protocol = "protocolo-x".into();
        assert!(s.validate().is_err());
    }

    #[test]
    fn pricing_override_validation_bounds() {
        let mut s = AiSettings::default();
        s.pricing_overrides = Some(vec![PriceOverride {
            provider: None,
            model: "meu-modelo".into(),
            input_usd_per_million: -1.0,
            output_usd_per_million: 1.0,
        }]);
        assert!(s.validate().is_err());
        s.pricing_overrides.as_mut().unwrap()[0].input_usd_per_million = 0.5;
        assert!(s.validate().is_ok());
    }

    #[test]
    fn report_schedule_is_backward_compatible_and_validated() {
        // Configuração antiga sem `reportSchedule`: desativado, mensal, dia 1.
        let mut s = AiSettings::default();
        assert!(s.report_schedule.is_none());
        let effective = s.report_schedule_effective();
        assert!(!effective.enabled);
        assert_eq!(effective.frequency, "monthly");
        assert_eq!(effective.day_of_month, 1);
        assert!(s.validate().is_ok());

        s.report_schedule = Some(ReportSchedule {
            enabled: true,
            frequency: "monthly".into(),
            day_of_month: 28,
        });
        assert!(s.validate().is_ok());
        assert!(s.report_schedule_effective().enabled);

        s.report_schedule.as_mut().unwrap().day_of_month = 29;
        assert!(s.validate().is_err());
        s.report_schedule.as_mut().unwrap().day_of_month = 0;
        assert!(s.validate().is_err());
        s.report_schedule.as_mut().unwrap().day_of_month = 10;
        s.report_schedule.as_mut().unwrap().frequency = "weekly".into();
        assert!(s.validate().is_err());

        // Serialização antiga (sem o campo) continua carregando.
        let old = json!({
            "provider": "opencode", "protocol": "openai",
            "baseUrl": "https://opencode.ai/inference/go/openai/v1",
            "model": "deepseek-v4.1-flash", "privacyMode": "pseudonymized",
            "temperature": 0.2, "maxTokens": 900, "monthlyLimitUsd": 5.0,
            "allowedTools": null
        });
        let loaded: AiSettings = serde_json::from_value(old).unwrap();
        assert!(!loaded.report_schedule_effective().enabled);
        assert!(loaded.validate().is_ok());
    }
}
