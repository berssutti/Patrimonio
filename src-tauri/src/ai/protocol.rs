use super::settings::AiSettings;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{io::Read, time::Duration};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage {
    /// "user", "assistant" ou "tool".
    pub role: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub tool_calls: Vec<ToolCall>,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

impl ChatMessage {
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            name: None,
        }
    }
    pub fn assistant(content: impl Into<String>, tool_calls: Vec<ToolCall>) -> Self {
        Self {
            role: "assistant".into(),
            content: content.into(),
            tool_calls,
            tool_call_id: None,
            name: None,
        }
    }
    pub fn tool(call: &ToolCall, content: impl Into<String>) -> Self {
        Self {
            role: "tool".into(),
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: Some(call.id.clone()),
            name: Some(call.name.clone()),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ModelReply {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Value,
}

/// Classificação testável de falhas do provedor (Fase 6.1). Somente
/// `Transient` (timeout/conexão, HTTP 408/429/5xx) pode acionar o fallback;
/// autenticação, configuração/validação e demais erros nunca acionam.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderErrorKind {
    Transient,
    Authentication,
    Configuration,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderError {
    pub kind: ProviderErrorKind,
    pub message: String,
    pub status: Option<u16>,
}

impl ProviderError {
    pub fn new(kind: ProviderErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            status: None,
        }
    }
}

pub fn classify_http_status(status: u16) -> ProviderErrorKind {
    match status {
        401 | 403 => ProviderErrorKind::Authentication,
        408 | 429 => ProviderErrorKind::Transient,
        400 | 404 | 422 => ProviderErrorKind::Configuration,
        500..=599 => ProviderErrorKind::Transient,
        _ => ProviderErrorKind::Other,
    }
}

#[allow(dead_code)]
pub fn is_transient(error: &ProviderError) -> bool {
    error.kind == ProviderErrorKind::Transient
}

#[derive(Clone, Debug, Serialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

fn arguments_object(arguments: &Value) -> Value {
    match arguments {
        Value::String(raw) => serde_json::from_str(raw).unwrap_or_else(|_| json!({"__raw": raw})),
        other => other.clone(),
    }
}

fn openai_messages(system: &str, messages: &[ChatMessage]) -> Vec<Value> {
    let mut out = vec![json!({"role": "system", "content": system})];
    for message in messages {
        match message.role.as_str() {
            "assistant" => {
                if message.tool_calls.is_empty() {
                    out.push(json!({"role": "assistant", "content": message.content}));
                } else {
                    let calls: Vec<Value> = message
                        .tool_calls
                        .iter()
                        .map(|call| {
                            json!({
                                "id": call.id,
                                "type": "function",
                                "function": {
                                    "name": call.name,
                                    "arguments": serde_json::to_string(&call.arguments).unwrap_or_else(|_| "{}".into())
                                }
                            })
                        })
                        .collect();
                    let content = if message.content.is_empty() {
                        Value::Null
                    } else {
                        Value::String(message.content.clone())
                    };
                    out.push(json!({"role": "assistant", "content": content, "tool_calls": calls}));
                }
            }
            "tool" => {
                out.push(json!({
                    "role": "tool",
                    "tool_call_id": message.tool_call_id,
                    "content": message.content
                }));
            }
            _ => out.push(json!({"role": "user", "content": message.content})),
        }
    }
    out
}

fn anthropic_messages(messages: &[ChatMessage]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for message in messages {
        match message.role.as_str() {
            "assistant" => {
                if message.tool_calls.is_empty() {
                    out.push(json!({"role": "assistant", "content": message.content}));
                } else {
                    let mut blocks = Vec::new();
                    if !message.content.is_empty() {
                        blocks.push(json!({"type": "text", "text": message.content}));
                    }
                    for call in &message.tool_calls {
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": call.id,
                            "name": call.name,
                            "input": if call.arguments.is_object() { call.arguments.clone() } else { json!({}) }
                        }));
                    }
                    out.push(json!({"role": "assistant", "content": blocks}));
                }
            }
            "tool" => {
                let result = json!({
                    "type": "tool_result",
                    "tool_use_id": message.tool_call_id,
                    "content": message.content
                });
                // A Messages API espera resultados de ferramentas em uma
                // mensagem de usuário. Agrupa chamadas consecutivas.
                if let Some(last) = out.last_mut() {
                    if last["role"] == "user" {
                        if let Some(blocks) = last["content"].as_array_mut() {
                            if blocks.iter().all(|b| b["type"] == "tool_result") {
                                blocks.push(result);
                                continue;
                            }
                        }
                    }
                }
                out.push(json!({"role": "user", "content": [result]}));
            }
            _ => out.push(json!({"role": "user", "content": message.content})),
        }
    }
    out
}

fn ollama_messages(system: &str, messages: &[ChatMessage]) -> Vec<Value> {
    let mut out = vec![json!({"role": "system", "content": system})];
    for message in messages {
        match message.role.as_str() {
            "assistant" => {
                if message.tool_calls.is_empty() {
                    out.push(json!({"role": "assistant", "content": message.content}));
                } else {
                    let calls: Vec<Value> = message
                        .tool_calls
                        .iter()
                        .map(|call| {
                            json!({"function": {"name": call.name, "arguments": call.arguments}})
                        })
                        .collect();
                    out.push(json!({
                        "role": "assistant",
                        "content": message.content,
                        "tool_calls": calls
                    }));
                }
            }
            "tool" => {
                let mut item = json!({"role": "tool", "content": message.content});
                if let Some(name) = &message.name {
                    item["tool_name"] = json!(name);
                }
                out.push(item);
            }
            _ => out.push(json!({"role": "user", "content": message.content})),
        }
    }
    out
}

/// Entrada da Responses API: texto vira mensagem por papel; chamadas de
/// ferramentas viram itens `function_call` e resultados, `function_call_output`.
/// O prompt de sistema vai em `instructions`, não na entrada.
fn responses_input(messages: &[ChatMessage]) -> Vec<Value> {
    let mut out = Vec::new();
    for message in messages {
        match message.role.as_str() {
            "assistant" => {
                if !message.content.is_empty() {
                    out.push(json!({"role": "assistant", "content": message.content}));
                }
                for call in &message.tool_calls {
                    out.push(json!({
                        "type": "function_call",
                        "call_id": call.id,
                        "name": call.name,
                        "arguments": serde_json::to_string(&call.arguments).unwrap_or_else(|_| "{}".into())
                    }));
                }
                if message.content.is_empty() && message.tool_calls.is_empty() {
                    out.push(json!({"role": "assistant", "content": message.content}));
                }
            }
            "tool" => {
                out.push(json!({
                    "type": "function_call_output",
                    "call_id": message.tool_call_id,
                    "output": message.content
                }));
            }
            _ => out.push(json!({"role": "user", "content": message.content})),
        }
    }
    out
}

pub fn build_body(
    settings: &AiSettings,
    system: &str,
    messages: &[ChatMessage],
    tools: &[ToolDef],
) -> Value {
    match settings.protocol.as_str() {
        "openai_responses" => {
            let tool_values: Vec<Value> = tools
                .iter()
                .map(|tool| {
                    json!({
                        "type": "function",
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.parameters,
                        "strict": false
                    })
                })
                .collect();
            let mut body = json!({
                "model": settings.model,
                "instructions": system,
                "input": responses_input(messages),
                "temperature": settings.temperature,
                "max_output_tokens": settings.max_tokens
            });
            if !tool_values.is_empty() {
                body["tools"] = Value::Array(tool_values);
                body["tool_choice"] = json!("auto");
            }
            body
        }
        "anthropic" => {
            let tool_values: Vec<Value> = tools
                .iter()
                .map(|tool| {
                    json!({
                        "name": tool.name,
                        "description": tool.description,
                        "input_schema": tool.parameters
                    })
                })
                .collect();
            let mut body = json!({
                "model": settings.model,
                "max_tokens": settings.max_tokens,
                "temperature": settings.temperature,
                "system": system,
                "messages": anthropic_messages(messages)
            });
            if !tool_values.is_empty() {
                body["tools"] = Value::Array(tool_values);
            }
            body
        }
        "ollama" => {
            let tool_values: Vec<Value> = tools
                .iter()
                .map(|tool| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": tool.name,
                            "description": tool.description,
                            "parameters": tool.parameters
                        }
                    })
                })
                .collect();
            let mut body = json!({
                "model": settings.model,
                "stream": false,
                "messages": ollama_messages(system, messages),
                "options": {
                    "temperature": settings.temperature,
                    "num_predict": settings.max_tokens
                }
            });
            if !tool_values.is_empty() {
                body["tools"] = Value::Array(tool_values);
            }
            body
        }
        _ => {
            let tool_values: Vec<Value> = tools
                .iter()
                .map(|tool| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": tool.name,
                            "description": tool.description,
                            "parameters": tool.parameters
                        }
                    })
                })
                .collect();
            let mut body = json!({
                "model": settings.model,
                "temperature": settings.temperature,
                "max_tokens": settings.max_tokens,
                "messages": openai_messages(system, messages)
            });
            if !tool_values.is_empty() {
                body["tools"] = Value::Array(tool_values);
                body["tool_choice"] = json!("auto");
            }
            body
        }
    }
}

fn text_from_blocks(value: &Value) -> String {
    value
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|block| block["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

pub fn parse_reply(protocol: &str, raw: &Value) -> Result<ModelReply, String> {
    match protocol {
        "openai_responses" => {
            if let Some(error) = raw.get("error").filter(|error| !error.is_null()) {
                let message = error["message"]
                    .as_str()
                    .unwrap_or("erro desconhecido");
                return Err(format!("O provedor recusou a solicitação: {message}"));
            }
            if raw["status"].as_str() == Some("failed") {
                return Err("O provedor recusou a solicitação (status failed).".into());
            }
            let mut reply = ModelReply {
                usage: raw["usage"].clone(),
                ..Default::default()
            };
            let items = raw["output"]
                .as_array()
                .ok_or("Resposta da Responses API sem saída.")?;
            let mut texts = Vec::new();
            for (index, item) in items.iter().enumerate() {
                match item["type"].as_str() {
                    Some("function_call") => {
                        let name = item["name"].as_str().unwrap_or("").to_string();
                        if !name.is_empty() {
                            let id = item["call_id"]
                                .as_str()
                                .filter(|id| !id.is_empty())
                                .or_else(|| item["id"].as_str().filter(|id| !id.is_empty()))
                                .map(str::to_string)
                                .unwrap_or_else(|| format!("call_{index}"));
                            reply.tool_calls.push(ToolCall {
                                id,
                                name,
                                arguments: arguments_object(&item["arguments"]),
                            });
                        }
                    }
                    _ => {
                        // Item de mensagem: blocos output_text (ou texto simples).
                        if let Some(blocks) = item["content"].as_array() {
                            for block in blocks {
                                if let Some(text) = block["text"].as_str() {
                                    texts.push(text.to_string());
                                }
                            }
                        } else if let Some(text) = item["text"].as_str() {
                            texts.push(text.to_string());
                        }
                    }
                }
            }
            reply.content = texts.join("\n");
            Ok(reply)
        }
        "anthropic" => {
            let mut reply = ModelReply {
                usage: raw["usage"].clone(),
                ..Default::default()
            };
            let blocks = raw["content"]
                .as_array()
                .ok_or("Resposta da Anthropic sem conteúdo.")?;
            let mut texts = Vec::new();
            for (index, block) in blocks.iter().enumerate() {
                match block["type"].as_str() {
                    Some("text") => {
                        if let Some(text) = block["text"].as_str() {
                            texts.push(text.to_string());
                        }
                    }
                    Some("tool_use") => {
                        let name = block["name"].as_str().unwrap_or("").to_string();
                        if !name.is_empty() {
                            reply.tool_calls.push(ToolCall {
                                id: block["id"]
                                    .as_str()
                                    .map(str::to_string)
                                    .unwrap_or_else(|| format!("tool_{index}")),
                                name,
                                arguments: block["input"].clone(),
                            });
                        }
                    }
                    _ => {}
                }
            }
            reply.content = texts.join("\n");
            Ok(reply)
        }
        "ollama" => {
            let message = &raw["message"];
            let content = message["content"].as_str().unwrap_or("").to_string();
            let mut calls = Vec::new();
            if let Some(items) = message["tool_calls"].as_array() {
                for (index, call) in items.iter().enumerate() {
                    let name = call["function"]["name"].as_str().unwrap_or("").to_string();
                    if name.is_empty() {
                        continue;
                    }
                    calls.push(ToolCall {
                        id: format!("ollama_{index}"),
                        name,
                        arguments: arguments_object(&call["function"]["arguments"]),
                    });
                }
            }
            Ok(ModelReply {
                content,
                tool_calls: calls,
                usage: json!({
                    "inputTokens": raw["prompt_eval_count"],
                    "outputTokens": raw["eval_count"]
                }),
            })
        }
        _ => {
            let choice = &raw["choices"][0];
            if choice.is_null() {
                if let Some(error) = raw["error"].as_object() {
                    let message = error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("erro desconhecido");
                    return Err(format!("O provedor recusou a solicitação: {message}"));
                }
                return Err("Resposta do provedor sem escolhas.".into());
            }
            let message = &choice["message"];
            let content = match &message["content"] {
                Value::String(text) => text.clone(),
                Value::Array(_) => text_from_blocks(&message["content"]),
                _ => String::new(),
            };
            let mut calls = Vec::new();
            if let Some(items) = message["tool_calls"].as_array() {
                for (index, call) in items.iter().enumerate() {
                    let name = call["function"]["name"].as_str().unwrap_or("").to_string();
                    if name.is_empty() {
                        continue;
                    }
                    let id = call["id"]
                        .as_str()
                        .filter(|id| !id.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("call_{index}"));
                    calls.push(ToolCall {
                        id,
                        name,
                        arguments: arguments_object(&call["function"]["arguments"]),
                    });
                }
            }
            Ok(ModelReply {
                content,
                tool_calls: calls,
                usage: raw["usage"].clone(),
            })
        }
    }
}

fn endpoint_suffix(protocol: &str) -> &'static str {
    match protocol {
        "anthropic" => "/messages",
        "ollama" => "/api/chat",
        "openai_responses" => "/responses",
        _ => "/chat/completions",
    }
}

fn provider_error(raw: &Value, status: u16) -> ProviderError {
    let message = raw["error"]["message"]
        .as_str()
        .or_else(|| raw["error"].as_str())
        .or_else(|| raw["message"].as_str())
        .unwrap_or("resposta inválida do provedor");
    let message: String = message.chars().take(240).collect();
    let text = match status {
        401 => "Chave de API inválida ou sem permissão (HTTP 401).".into(),
        403 => format!("Acesso negado pelo provedor (HTTP 403): {message}"),
        404 => format!("Endpoint ou modelo não encontrado (HTTP 404): {message}"),
        429 => "Limite de uso do provedor atingido (HTTP 429). Tente novamente mais tarde.".into(),
        _ => format!("O provedor respondeu HTTP {status}: {message}"),
    };
    ProviderError {
        kind: classify_http_status(status),
        message: text,
        status: Some(status),
    }
}

fn other_error(message: impl Into<String>) -> ProviderError {
    ProviderError::new(ProviderErrorKind::Other, message)
}

fn configuration_error(message: impl Into<String>) -> ProviderError {
    ProviderError::new(ProviderErrorKind::Configuration, message)
}

/// Fase 8B (8.4): teto de tamanho do corpo enviado ao provedor. Os
/// contextos montados pelo chamador já são limitados; este guarda é a
/// última barreira antes do envio (nunca truncar silenciosamente).
pub(crate) const MAX_REQUEST_BYTES: usize = 8 * 1024 * 1024;

pub(crate) fn body_within_limit(body: &Value) -> bool {
    serde_json::to_vec(body).map(|b| b.len() <= MAX_REQUEST_BYTES).unwrap_or(false)
}

/// Executa uma requisição já montada com erro classificado (Fase 6.1). A
/// chave viaja apenas no cabeçalho, nunca no corpo ou na prévia.
/// Redirecionamentos são recusados para que uma chave não seja encaminhada
/// a outro host.
pub fn send_classified(
    settings: &AiSettings,
    api_key: Option<&str>,
    body: &Value,
    session_id: Option<&str>,
) -> Result<ModelReply, ProviderError> {
    if !body_within_limit(body) {
        return Err(configuration_error(
            "A requisição ao provedor excede o limite de segurança (8 MiB). Reduza o contexto da conversa.",
        ));
    }
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("Patrimonio/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| other_error("Não foi possível iniciar o cliente HTTP."))?;
    let url = settings.endpoint(endpoint_suffix(&settings.protocol));
    let mut request = client.post(&url).json(body);
    match settings.protocol.as_str() {
        "anthropic" => {
            let key = api_key
                .filter(|key| !key.is_empty())
                .ok_or_else(|| configuration_error("Informe a chave de API da Anthropic."))?;
            request = request
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01");
        }
        "ollama" => {
            if let Some(key) = api_key.filter(|key| !key.is_empty()) {
                request = request.bearer_auth(key);
            }
        }
        _ => {
            if let Some(key) = api_key.filter(|key| !key.is_empty()) {
                request = request.bearer_auth(key);
            }
            if settings.provider.starts_with("opencode") {
                if let Some(session) = session_id {
                    request = request.header("x-opencode-session", session);
                }
            }
        }
    }
    let mut response = request.send().map_err(|error| {
        if error.is_timeout() {
            ProviderError::new(
                ProviderErrorKind::Transient,
                "Tempo esgotado ao falar com o provedor de IA.",
            )
        } else if error.is_connect() {
            ProviderError::new(
                ProviderErrorKind::Transient,
                "Não foi possível conectar ao provedor de IA. Verifique a URL e a rede.",
            )
        } else {
            other_error("Falha de comunicação com o provedor de IA.")
        }
    })?;
    let status = response.status();
    const LIMIT: usize = 4 * 1024 * 1024;
    if let Some(length) = response.content_length() {
        if length > LIMIT as u64 {
            return Err(other_error(
                "Resposta do provedor excede o limite de segurança.",
            ));
        }
    }
    let mut bytes = Vec::new();
    response
        .by_ref()
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| other_error("Não foi possível ler a resposta do provedor."))?;
    if bytes.len() > LIMIT {
        return Err(other_error(
            "Resposta do provedor excede o limite de segurança.",
        ));
    }
    let raw: Value = serde_json::from_slice(&bytes)
        .map_err(|_| other_error("O provedor devolveu uma resposta que não é JSON válido."))?;
    if !status.is_success() {
        return Err(provider_error(&raw, status.as_u16()));
    }
    parse_reply(&settings.protocol, &raw).map_err(other_error)
}

/// Compatibilidade com os chamadores antigos: mesma requisição, erro como
/// texto (a classificação completa fica em `send_classified`).
#[allow(dead_code)]
pub fn send(
    settings: &AiSettings,
    api_key: Option<&str>,
    body: &Value,
    session_id: Option<&str>,
) -> Result<ModelReply, String> {
    send_classified(settings, api_key, body, session_id).map_err(|error| error.message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_body_limit_is_enforced() {
        assert!(body_within_limit(&json!({"ok": true})));
        let huge = json!({"text": "x".repeat(MAX_REQUEST_BYTES + 1)});
        assert!(!body_within_limit(&huge));
        // E o envio recusa antes de montar o cliente HTTP.
        let settings = AiSettings::default();
        let err = send_classified(&settings, None, &huge, None).unwrap_err();
        assert!(err.message.contains("8 MiB"), "{}", err.message);
    }

    fn message() -> Vec<ChatMessage> {
        let call = ToolCall {
            id: "c1".into(),
            name: "get_financial_overview".into(),
            arguments: json!({"months": 6}),
        };
        vec![
            ChatMessage::user("Como estou?"),
            ChatMessage::assistant("", vec![call.clone()]),
            ChatMessage::tool(&call, "{\"ok\":true}"),
        ]
    }

    #[test]
    fn builds_openai_tool_transcript() {
        let settings = AiSettings::default();
        let body = build_body(&settings, "sistema", &message(), &[]);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(
            body["messages"][2]["tool_calls"][0]["function"]["name"],
            "get_financial_overview"
        );
        assert!(body["messages"][2]["tool_calls"][0]["function"]["arguments"].is_string());
        assert_eq!(body["messages"][3]["tool_call_id"], "c1");
    }

    #[test]
    fn builds_anthropic_tool_transcript_with_grouped_results() {
        let mut settings = AiSettings::default();
        settings.protocol = "anthropic".into();
        let body = build_body(&settings, "sistema", &message(), &[]);
        assert_eq!(body["system"], "sistema");
        assert_eq!(body["messages"][1]["content"][0]["type"], "tool_use");
        assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
    }

    #[test]
    fn opencode_request_sends_bearer_and_session_header_without_key_in_body() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::mpsc;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut raw = Vec::new();
            let mut buffer = [0u8; 4096];
            let header_end;
            loop {
                let read = stream.read(&mut buffer).unwrap();
                assert!(read > 0);
                raw.extend_from_slice(&buffer[..read]);
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
            }
            let headers = String::from_utf8_lossy(&raw[..header_end]).to_string();
            let length: usize = headers
                .lines()
                .find_map(|line| {
                    let lower = line.to_ascii_lowercase();
                    lower
                        .strip_prefix("content-length:")
                        .and_then(|value| value.trim().parse().ok())
                })
                .unwrap_or(0);
            while raw.len() < header_end + length {
                let read = stream.read(&mut buffer).unwrap();
                assert!(read > 0);
                raw.extend_from_slice(&buffer[..read]);
            }
            let body = String::from_utf8_lossy(&raw[header_end..header_end + length]).to_string();
            tx.send((headers, body)).unwrap();
            let response = r#"{"choices":[{"message":{"role":"assistant","content":"OK"}}],"usage":{"prompt_tokens":3,"completion_tokens":1}}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response.len(),
                response
            )
            .unwrap();
        });
        let mut settings = AiSettings::default();
        settings.base_url = format!("http://{addr}/v1");
        let body = build_body(&settings, "sistema", &[ChatMessage::user("Olá")], &[]);
        let reply = send(&settings, Some("oc_secret_key"), &body, Some("ses_test")).unwrap();
        assert_eq!(reply.content, "OK");
        let (ref request_headers, ref request_body) = rx.recv().unwrap();
        let lower = request_headers.to_ascii_lowercase();
        assert!(lower.contains("authorization: bearer oc_secret_key"));
        assert!(lower.contains("x-opencode-session: ses_test"));
        assert!(!request_body.contains("oc_secret_key"));
        server.join().unwrap();
    }

    #[test]
    fn http_status_classification_drives_fallback_eligibility() {
        assert_eq!(classify_http_status(401), ProviderErrorKind::Authentication);
        assert_eq!(classify_http_status(403), ProviderErrorKind::Authentication);
        assert_eq!(classify_http_status(404), ProviderErrorKind::Configuration);
        assert_eq!(classify_http_status(400), ProviderErrorKind::Configuration);
        assert_eq!(classify_http_status(408), ProviderErrorKind::Transient);
        assert_eq!(classify_http_status(429), ProviderErrorKind::Transient);
        assert_eq!(classify_http_status(500), ProviderErrorKind::Transient);
        assert_eq!(classify_http_status(503), ProviderErrorKind::Transient);
        assert_eq!(classify_http_status(418), ProviderErrorKind::Other);
        assert!(is_transient(&ProviderError {
            kind: ProviderErrorKind::Transient,
            message: "x".into(),
            status: Some(503),
        }));
        assert!(!is_transient(&ProviderError {
            kind: ProviderErrorKind::Authentication,
            message: "x".into(),
            status: Some(401),
        }));
    }

    #[test]
    fn builds_responses_body_with_function_call_items() {
        let mut settings = AiSettings::default();
        settings.provider = "openai".into();
        settings.protocol = "openai_responses".into();
        settings.base_url = "https://api.openai.com/v1".into();
        let tools = vec![ToolDef {
            name: "get_financial_overview".into(),
            description: "Resumo".into(),
            parameters: json!({"type": "object", "properties": {}}),
        }];
        let body = build_body(&settings, "sistema-responses", &message(), &tools);
        assert_eq!(body["model"], settings.model);
        assert_eq!(body["instructions"], "sistema-responses");
        assert_eq!(body["max_output_tokens"], settings.max_tokens);
        assert!(body.get("messages").is_none());
        let input = body["input"].as_array().unwrap();
        // user, function_call (assistant), function_call_output (tool)
        assert_eq!(input[0]["role"], "user");
        assert_eq!(input[1]["type"], "function_call");
        assert_eq!(input[1]["call_id"], "c1");
        assert_eq!(input[1]["name"], "get_financial_overview");
        assert!(input[1]["arguments"].as_str().unwrap().contains("months"));
        assert_eq!(input[2]["type"], "function_call_output");
        assert_eq!(input[2]["call_id"], "c1");
        assert_eq!(body["tools"][0]["type"], "function");
        assert_eq!(body["tools"][0]["name"], "get_financial_overview");
        assert_eq!(settings.endpoint("/responses"), "https://api.openai.com/v1/responses");
    }

    #[test]
    fn parses_responses_text_tool_calls_and_usage() {
        let raw = json!({
            "id": "resp_1",
            "status": "completed",
            "output": [
                {"type": "message", "content": [{"type": "output_text", "text": "Vou consultar."}]},
                {"type": "function_call", "call_id": "call_9", "name": "get_goals", "arguments": "{\"limit\":1}"}
            ],
            "usage": {"input_tokens": 42, "output_tokens": 7, "total_tokens": 49}
        });
        let reply = parse_reply("openai_responses", &raw).unwrap();
        assert_eq!(reply.content, "Vou consultar.");
        assert_eq!(reply.tool_calls.len(), 1);
        assert_eq!(reply.tool_calls[0].id, "call_9");
        assert_eq!(reply.tool_calls[0].name, "get_goals");
        assert_eq!(reply.tool_calls[0].arguments["limit"], 1);
        assert_eq!(reply.usage["input_tokens"], 42);
        assert_eq!(reply.usage["output_tokens"], 7);
        // Status failed / error viram recusa do provedor, nunca sucesso vazio.
        assert!(parse_reply(
            "openai_responses",
            &json!({"status": "failed", "output": []})
        )
        .is_err());
        assert!(parse_reply(
            "openai_responses",
            &json!({"error": {"message": "modelo inválido"}, "output": []})
        )
        .is_err());
    }

    #[test]
    fn responses_send_uses_responses_endpoint_and_bearer() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::mpsc;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut raw = Vec::new();
            let mut buffer = [0u8; 4096];
            let header_end;
            loop {
                let read = stream.read(&mut buffer).unwrap();
                assert!(read > 0);
                raw.extend_from_slice(&buffer[..read]);
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
            }
            let headers = String::from_utf8_lossy(&raw[..header_end]).to_string();
            let length: usize = headers
                .lines()
                .find_map(|line| {
                    let lower = line.to_ascii_lowercase();
                    lower
                        .strip_prefix("content-length:")
                        .and_then(|value| value.trim().parse().ok())
                })
                .unwrap_or(0);
            while raw.len() < header_end + length {
                let read = stream.read(&mut buffer).unwrap();
                assert!(read > 0);
                raw.extend_from_slice(&buffer[..read]);
            }
            let body = String::from_utf8_lossy(&raw[header_end..header_end + length]).to_string();
            tx.send((headers, body)).unwrap();
            let response = json!({
                "id": "resp_x",
                "status": "completed",
                "output": [{"type": "message", "content": [{"type": "output_text", "text": "OK"}]}],
                "usage": {"input_tokens": 3, "output_tokens": 1, "total_tokens": 4}
            })
            .to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response.len(),
                response
            )
            .unwrap();
        });
        let mut settings = AiSettings::default();
        settings.provider = "openai".into();
        settings.protocol = "openai_responses".into();
        settings.base_url = format!("http://{addr}/v1");
        settings.model = "gpt-4.1-mini".into();
        let body = build_body(&settings, "sistema", &[ChatMessage::user("Olá")], &[]);
        let reply = send(&settings, Some("sk_responses_test"), &body, None).unwrap();
        assert_eq!(reply.content, "OK");
        assert_eq!(reply.usage["input_tokens"], 3);
        let (request_headers, request_body) = rx.recv().unwrap();
        let lower = request_headers.to_ascii_lowercase();
        assert!(lower.contains("authorization: bearer sk_responses_test"));
        assert!(request_headers.starts_with("POST /v1/responses "), "{request_headers}");
        assert!(!request_body.contains("sk_responses_test"));
        let sent: Value = serde_json::from_str(&request_body).unwrap();
        assert_eq!(sent["instructions"], "sistema");
        server.join().unwrap();
    }

    #[test]
    fn parses_openai_and_anthropic_tool_calls() {
        let openai = json!({"choices": [{"message": {"content": null, "tool_calls": [{"id": "x", "function": {"name": "a", "arguments": "{\"n\":1}"}}]}}]});
        let reply = parse_reply("openai", &openai).unwrap();
        assert_eq!(reply.tool_calls[0].arguments["n"], 1);
        let anthropic = json!({"content": [{"type": "text", "text": "oi"}, {"type": "tool_use", "id": "t", "name": "b", "input": {"n": 2}}], "usage": {"input_tokens": 3}});
        let reply = parse_reply("anthropic", &anthropic).unwrap();
        assert_eq!(reply.content, "oi");
        assert_eq!(reply.tool_calls[0].arguments["n"], 2);
    }
}
