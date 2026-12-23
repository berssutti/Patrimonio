use serde_json::Value;
use std::collections::HashMap;

/// Classificação mínima de dados que uma ferramenta pode devolver.
/// Quanto maior o valor, mais detalhada é a informação.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DataLevel {
    Aggregate = 0,
    Pseudonymized = 1,
    Custom = 2,
}

pub fn tool_allowed(
    mode: &str,
    min_level: DataLevel,
    name: &str,
    custom: Option<&[String]>,
) -> bool {
    match mode {
        "disabled" => false,
        "local" => true,
        "pseudonymized" => min_level <= DataLevel::Pseudonymized,
        "aggregate" => min_level == DataLevel::Aggregate,
        "custom" => custom.is_some_and(|list| list.iter().any(|t| t == name)),
        _ => false,
    }
}

pub fn needs_pseudonyms(mode: &str) -> bool {
    matches!(mode, "aggregate" | "pseudonymized")
}

/// Identificadores diretos que nunca devem seguir para um provedor externo
/// nos modos Agregado e Pseudonimizado.
pub fn direct_identifiers(document: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |value: Option<&str>| {
        if let Some(text) = value {
            let text = text.trim();
            // Nomes de duas letras são comuns ("Al", "Lu") e continuam
            // protegidos pela checagem de fronteira de palavra.
            if text.chars().count() >= 2 {
                out.push(text.to_string());
            }
        }
    };
    push(document["name"].as_str());
    for name in ["members", "accounts", "cards", "goals"] {
        if let Some(items) = document[name].as_array() {
            for item in items {
                push(item["name"].as_str());
                push(item["institution"].as_str());
                push(item["issuer"].as_str());
            }
        }
    }
    if let Some(cards) = document["cards"].as_array() {
        for card in cards {
            push(card["lastDigits"].as_str());
        }
    }
    out.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    out.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    out.truncate(500);
    out
}

fn replace_ci(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }
    let lower = haystack.to_lowercase();
    let needle_lower = needle.to_lowercase();
    if lower.len() != haystack.len() {
        return haystack.replace(needle, replacement);
    }
    let needle_len = needle_lower.len();
    let bytes = lower.as_bytes();
    let mut out = String::with_capacity(haystack.len());
    let mut cursor = 0;
    let mut search_from = 0;
    while let Some(found) = lower[search_from..].find(&needle_lower) {
        let start = search_from + found;
        let end = start + needle_len;
        let before_ok = start == 0 || !(bytes[start - 1] as char).is_alphanumeric();
        let after_ok = end == lower.len() || !(bytes[end] as char).is_alphanumeric();
        if before_ok && after_ok {
            out.push_str(&haystack[cursor..start]);
            out.push_str(replacement);
            cursor = end;
            search_from = end;
        } else {
            search_from = start + 1;
            if search_from >= lower.len() {
                break;
            }
            // Avança até uma fronteira UTF-8 válida.
            while search_from < lower.len() && !lower.is_char_boundary(search_from) {
                search_from += 1;
            }
        }
    }
    out.push_str(&haystack[cursor..]);
    out
}

/// Substitui identificadores diretos por tokens estáveis da conversa.
/// O mapa existe apenas na memória e é descartado ao bloquear o cofre.
pub fn pseudonymize_text(
    text: &str,
    identifiers: &[String],
    map: &mut HashMap<String, String>,
) -> String {
    let mut out = text.to_string();
    for identifier in identifiers {
        if !out.to_lowercase().contains(&identifier.to_lowercase()) {
            continue;
        }
        let token = if let Some(token) = map.get(identifier) {
            token.clone()
        } else {
            let token = format!("P{}", map.len() + 1);
            map.insert(identifier.clone(), token.clone());
            token
        };
        out = replace_ci(&out, identifier, &token);
    }
    out
}

pub fn pseudonymize_json(
    value: &Value,
    identifiers: &[String],
    map: &mut HashMap<String, String>,
) -> Value {
    match value {
        Value::String(text) => Value::String(pseudonymize_text(text, identifiers, map)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| pseudonymize_json(item, identifiers, map))
                .collect(),
        ),
        Value::Object(object) => Value::Object(
            object
                .iter()
                .map(|(key, item)| (key.clone(), pseudonymize_json(item, identifiers, map)))
                .collect(),
        ),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pseudonymizes_complete_identifiers_without_touching_substrings() {
        let mut map = HashMap::new();
        let ids = vec!["Ana".to_string(), "Banco do Brasil".to_string()];
        let out = pseudonymize_text(
            "Ana pagou no Banco do Brasil; Banana não é Ana.",
            &ids,
            &mut map,
        );
        assert!(out.starts_with("P1 pagou no P2"));
        assert!(out.contains("Banana"));
        assert!(!out.contains("Banco do Brasil"));
        assert_eq!(map.len(), 2);
    }

    #[test]
    fn aggregate_only_allows_aggregate_tools() {
        assert!(tool_allowed("aggregate", DataLevel::Aggregate, "a", None));
        assert!(!tool_allowed(
            "aggregate",
            DataLevel::Pseudonymized,
            "b",
            None
        ));
        assert!(!tool_allowed(
            "custom",
            DataLevel::Aggregate,
            "a",
            Some(&["b".to_string()])
        ));
        assert!(!tool_allowed("custom", DataLevel::Aggregate, "a", None));
        assert!(tool_allowed(
            "pseudonymized",
            DataLevel::Pseudonymized,
            "a",
            None
        ));
        assert!(!tool_allowed("pseudonymized", DataLevel::Custom, "a", None));
        assert!(!tool_allowed("disabled", DataLevel::Aggregate, "a", None));
    }

    #[test]
    fn json_sanitization_walks_values_only() {
        let mut map = HashMap::new();
        let value = json!({"Ana": ["Ana", {"conta": "Conta da Ana"}]});
        let sanitized = pseudonymize_json(&value, &["Ana".into()], &mut map);
        assert_eq!(sanitized["Ana"][0], "P1");
        assert_eq!(sanitized["Ana"][1]["conta"], "Conta da P1");
    }
}
