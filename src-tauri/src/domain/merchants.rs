//! Fase 2 (PLANO-LACUNAS 2.2): estabelecimentos conhecidos (`merchants`).
//!
//! Um estabelecimento lembrado pelo usuário associa descrições de
//! lançamento (nome + apelidos) a uma categoria. O casamento é
//! determinístico e somente leitura: entra na ordem de sugestão depois
//! das regras do usuário e do histórico confirmado, antes da IA, e
//! **nada é aplicado automaticamente** — a sugestão volta como
//! `source: "merchant"` para confirmação manual.
//!
//! Normalização para casamento: caixa baixa e sem acentos, pontuação
//! virando espaço, CNPJ/CPF e sequências longas de dígitos (números de
//! pedido/autenticação) removidos. O casamento é por palavra (alias
//! normalizado contido na descrição normalizada); o alias mais longo
//! (mais específico) vence, com desempate determinístico por id.

use super::{array, id};
use serde_json::{json, Value};
use std::collections::HashSet;

pub(super) const MAX_NAME_CHARS: usize = 80;
pub(super) const MAX_ALIASES: usize = 20;
pub(super) const MAX_ALIAS_CHARS: usize = 120;

/// Dobra acentos de letras latinas comuns para a forma sem acento.
fn fold_char(ch: char) -> char {
    match ch {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        'ý' | 'ÿ' => 'y',
        other => other,
    }
}

/// Remove sequências começando por dígito formadas por dígitos e
/// separadores `.` `/` `-` com pelo menos 6 dígitos no total (CNPJ,
/// CPF formatado, número de pedido longo, autenticação etc.).
fn strip_long_number_runs(chars: &[char]) -> Vec<char> {
    let mut out = Vec::with_capacity(chars.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index].is_ascii_digit() {
            let start = index;
            let mut digits = 0usize;
            while index < chars.len()
                && (chars[index].is_ascii_digit()
                    || matches!(chars[index], '.' | '/' | '-'))
            {
                if chars[index].is_ascii_digit() {
                    digits += 1;
                }
                index += 1;
            }
            if digits < 6 {
                out.extend_from_slice(&chars[start..index]);
            } else {
                out.push(' ');
            }
        } else {
            out.push(chars[index]);
            index += 1;
        }
    }
    out
}

/// Normalização de descrição para casamento com estabelecimentos:
/// minúsculas sem acentos, pontuação como separador, CNPJ e números
/// longos de pedido removidos, tokens puramente numéricos restantes
/// (com 4+ dígitos) descartados e espaços repetidos colapsados.
pub(crate) fn normalize_for_matching(text: &str) -> String {
    let lowered: Vec<char> = text
        .to_lowercase()
        .chars()
        .map(fold_char)
        .collect();
    let stripped = strip_long_number_runs(&lowered);
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    for ch in stripped {
        if ch.is_alphanumeric() {
            current.push(ch);
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
        .into_iter()
        .filter(|token| {
            !(token.len() >= 4 && token.chars().all(|ch| ch.is_ascii_digit()))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Limpa um texto informado (nome/apelido): espaços das bordas e
/// sequências de espaço colapsadas, sem alterar caixa/acentos.
fn clean_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Valida/normaliza um registro de `merchants` no `put`:
/// - `name` obrigatório (1–80 caracteres após limpeza);
/// - `categoryId` obrigatório e existente; `kind` (`expense`/`income`)
///   obrigatório e compatível com o `kind` da categoria quando ele
///   estiver informado (categorias legadas sem `kind` aceitam qualquer
///   tipo, mas o registro do estabelecimento sempre guarda um tipo);
/// - `aliases`: até 20 itens de até 120 caracteres, limpos e
///   deduplicados pela forma normalizada; ausente/vazio assume o nome;
/// - apelido normalizado já usado por outro estabelecimento é recusado
///   (a mesma descrição não pode apontar para duas categorias).
pub(super) fn normalize_merchant(state: &Value, item: &mut Value) -> Result<(), String> {
    if !item.is_object() {
        return Err("Estabelecimento inválido".into());
    }
    let item_id = item["id"].as_str().unwrap_or("").to_string();

    let name_raw = item["name"].as_str().unwrap_or("");
    let name = clean_text(name_raw);
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err("Nome do estabelecimento inválido (1 a 80 caracteres)".into());
    }
    item["name"] = json!(name);

    let category_id = item["categoryId"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or("Categoria do estabelecimento ausente")?
        .to_string();
    let category = array(state, "categories")
        .iter()
        .find(|category| id(category) == category_id)
        .ok_or("Categoria não encontrada")?
        .clone();

    let kind = item["kind"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or("Tipo do estabelecimento ausente")?
        .to_string();
    if !matches!(kind.as_str(), "expense" | "income") {
        return Err("Tipo do estabelecimento inválido".into());
    }
    let category_kind = category["kind"].as_str().unwrap_or("").trim();
    if !category_kind.is_empty() && category_kind != kind {
        return Err("Categoria incompatível com o tipo do estabelecimento".into());
    }
    item["categoryId"] = json!(category_id);
    item["kind"] = json!(kind);

    // Apelidos: limpos, com limite e deduplicados pela forma normalizada.
    let mut aliases: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let collect = |raw: &str, aliases: &mut Vec<String>, seen: &mut HashSet<String>| -> Result<(), String> {
        let cleaned = clean_text(raw);
        if cleaned.is_empty() {
            return Ok(());
        }
        if cleaned.chars().count() > MAX_ALIAS_CHARS {
            return Err(format!(
                "Apelido do estabelecimento excede {MAX_ALIAS_CHARS} caracteres"
            ));
        }
        let key = normalize_for_matching(&cleaned);
        if key.is_empty() {
            return Ok(());
        }
        if seen.insert(key) {
            aliases.push(cleaned);
        }
        Ok(())
    };
    match item.get("aliases").cloned() {
        None | Some(Value::Null) => {}
        Some(Value::Array(list)) => {
            if list.len() > MAX_ALIASES {
                return Err(format!(
                    "Estabelecimento excede o limite de {MAX_ALIASES} apelidos"
                ));
            }
            for entry in &list {
                let text = entry
                    .as_str()
                    .ok_or("Apelido do estabelecimento inválido")?;
                collect(text, &mut aliases, &mut seen)?;
            }
        }
        Some(_) => return Err("Apelidos do estabelecimento inválidos".into()),
    }
    if aliases.is_empty() {
        aliases.push(name.clone());
    }
    if aliases.len() > MAX_ALIASES {
        return Err(format!(
            "Estabelecimento excede o limite de {MAX_ALIASES} apelidos"
        ));
    }

    // Sem dois estabelecimentos disputando o mesmo apelido normalizado
    // (o nome de outro estabelecimento também é um apelido implícito).
    for other in array(state, "merchants") {
        if id(other) == item_id {
            continue;
        }
        let mut other_keys: HashSet<String> = HashSet::new();
        let other_name = other["name"].as_str().unwrap_or("");
        let name_key = normalize_for_matching(other_name);
        if !name_key.is_empty() {
            other_keys.insert(name_key);
        }
        if let Some(list) = other["aliases"].as_array() {
            for entry in list {
                if let Some(text) = entry.as_str() {
                    let key = normalize_for_matching(text);
                    if !key.is_empty() {
                        other_keys.insert(key);
                    }
                }
            }
        }
        for alias in &aliases {
            let key = normalize_for_matching(alias);
            if !key.is_empty() && other_keys.contains(&key) {
                return Err(format!(
                    "Apelido já usado pelo estabelecimento \"{}\": {alias}",
                    other["name"].as_str().unwrap_or("")
                ));
            }
        }
        let own_name_key = normalize_for_matching(&name);
        if !own_name_key.is_empty() && other_keys.contains(&own_name_key) {
            return Err(format!(
                "Nome já usado pelo estabelecimento \"{}\"",
                other["name"].as_str().unwrap_or("")
            ));
        }
    }

    item["aliases"] = json!(aliases);
    Ok(())
}

/// Resultado do casamento: `(merchantId, categoryId, apelido que casou)`.
pub(crate) struct MerchantMatch {
    pub merchant_id: String,
    pub merchant_name: String,
    pub category_id: String,
    pub matched_alias: String,
}

/// Procura o estabelecimento conhecido que casa com a descrição/tipo.
///
/// Considera nome e apelidos, exige categoria existente no estado
/// (snapshot redigido) e `kind` compatível com a categoria quando ela
/// informa um tipo. Ordenação determinística: apelido casado mais
/// longo primeiro; empate pelo menor id do estabelecimento.
pub(crate) fn find_match(state: &Value, description: &str, kind: &str) -> Option<MerchantMatch> {
    if !matches!(kind, "expense" | "income") {
        return None;
    }
    let normalized = normalize_for_matching(description);
    if normalized.is_empty() {
        return None;
    }
    let padded = format!(" {normalized} ");
    let mut best: Option<(usize, String, MerchantMatch)> = None;
    for merchant in array(state, "merchants") {
        if merchant["kind"].as_str().unwrap_or("") != kind {
            continue;
        }
        let category_id = merchant["categoryId"].as_str().unwrap_or("").to_string();
        let Some(category) = array(state, "categories")
            .iter()
            .find(|category| id(category) == category_id)
        else {
            continue;
        };
        let category_kind = category["kind"].as_str().unwrap_or("").trim();
        if !category_kind.is_empty() && category_kind != kind {
            continue;
        }
        let merchant_id = id(merchant).to_string();
        let merchant_name = merchant["name"].as_str().unwrap_or("").to_string();
        let mut candidates: Vec<String> = Vec::new();
        if let Some(name) = merchant["name"].as_str() {
            candidates.push(name.to_string());
        }
        if let Some(list) = merchant["aliases"].as_array() {
            for entry in list {
                if let Some(text) = entry.as_str() {
                    candidates.push(text.to_string());
                }
            }
        }
        let mut matched: Option<String> = None;
        let mut matched_len = 0usize;
        for candidate in candidates {
            let key = normalize_for_matching(&candidate);
            // Apelidos de 1 caractere ou só números casariam em qualquer
            // descrição e são ignorados nesta camada.
            if key.chars().count() < 2 || key.chars().all(|ch| ch.is_ascii_digit()) {
                continue;
            }
            if padded.contains(&format!(" {key} ")) && key.len() > matched_len {
                matched_len = key.len();
                matched = Some(candidate);
            }
        }
        let Some(matched_alias) = matched else {
            continue;
        };
        let candidate = MerchantMatch {
            merchant_id: merchant_id.clone(),
            merchant_name,
            category_id,
            matched_alias,
        };
        let better = match &best {
            None => true,
            Some((best_len, best_id, _)) => {
                matched_len > *best_len
                    || (matched_len == *best_len && merchant_id < *best_id)
            }
        };
        if better {
            best = Some((matched_len, merchant_id, candidate));
        }
    }
    best.map(|(_, _, found)| found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::execute;
    use serde_json::json;

    fn state_with_categories() -> Value {
        let mut state = json!({});
        execute(
            &mut state,
            json!({"type":"put","collection":"categories","item":{"id":"food","name":"Alimentação","kind":"expense"}}),
        )
        .unwrap();
        execute(
            &mut state,
            json!({"type":"put","collection":"categories","item":{"id":"salary","name":"Salário","kind":"income"}}),
        )
        .unwrap();
        execute(
            &mut state,
            json!({"type":"put","collection":"categories","item":{"id":"legacy"}}),
        )
        .unwrap();
        state
    }

    fn put_merchant(state: &mut Value, item: Value) -> Result<Value, String> {
        execute(
            state,
            json!({"type":"put","collection":"merchants","item": item}),
        )
    }

    #[test]
    fn normalization_removes_cnpj_order_numbers_punctuation_case_and_accents() {
        // As palavras CNPJ/PEDIDO permanecem; só os números somem.
        assert_eq!(
            normalize_for_matching("PADARIA CENTRAL LTDA CNPJ 12.345.678/0001-90 PEDIDO 987654"),
            "padaria central ltda cnpj pedido"
        );
        assert_eq!(
            normalize_for_matching("  Açougue   São-José!!! "),
            "acougue sao jose"
        );
        assert_eq!(normalize_for_matching("Posto Ipiranga 123"), "posto ipiranga 123");
        assert_eq!(normalize_for_matching("Loja 12345678 Centro"), "loja centro");
        assert_eq!(normalize_for_matching("***"), "");
    }

    #[test]
    fn matching_uses_alias_with_accents_case_and_noise() {
        let mut state = state_with_categories();
        put_merchant(
            &mut state,
            json!({"id":"m1","name":"Padaria Central","aliases":["Padaria Central"],"categoryId":"food","kind":"expense"}),
        )
        .unwrap();
        let found = find_match(
            &state,
            "PADARIA CENTRAL - CNPJ 12.345.678/0001-90 PED 555001",
            "expense",
        )
        .unwrap();
        assert_eq!(found.merchant_id, "m1");
        assert_eq!(found.category_id, "food");

        let mut state2 = state_with_categories();
        put_merchant(
            &mut state2,
            json!({"id":"m2","name":"Açougue Boi Forte","aliases":[],"categoryId":"food","kind":"expense"}),
        )
        .unwrap();
        // Sem acentos/caixa na descrição, com apelido vazio assumindo o nome.
        let found = find_match(&state2, "ACOUGUE BOI FORTE SAO PAULO", "expense").unwrap();
        assert_eq!(found.merchant_id, "m2");
        assert!(find_match(&state2, "Açougue Boi Forte", "income").is_none());
        assert!(find_match(&state2, "Padaria Central", "expense").is_none());
    }

    #[test]
    fn longest_alias_wins_and_kind_mismatch_is_skipped() {
        let mut state = state_with_categories();
        put_merchant(
            &mut state,
            json!({"id":"generic","name":"Mercado","categoryId":"food","kind":"expense"}),
        )
        .unwrap();
        put_merchant(
            &mut state,
            json!({"id":"specific","name":"Mercado Central","categoryId":"food","kind":"expense"}),
        )
        .unwrap();
        let found = find_match(&state, "Mercado Central Loja 2", "expense").unwrap();
        assert_eq!(found.merchant_id, "specific");
    }

    #[test]
    fn validation_covers_category_kind_aliases_and_limits() {
        let mut state = state_with_categories();
        let base = |overrides: Value| {
            let mut item = json!({"id":"mx","name":"Loja X","categoryId":"food","kind":"expense"});
            if let Some(obj) = overrides.as_object() {
                let item_obj = item.as_object_mut().unwrap();
                for (key, value) in obj {
                    item_obj.insert(key.clone(), value.clone());
                }
            }
            item
        };
        assert!(put_merchant(&mut state.clone(), base(json!({"categoryId":"inexistente"}))).is_err());
        assert!(put_merchant(&mut state.clone(), base(json!({"kind":"income"}))).is_err());
        assert!(put_merchant(&mut state.clone(), base(json!({"kind":"transfer"}))).is_err());
        assert!(put_merchant(&mut state.clone(), base(json!({"name":"  "}))).is_err());
        assert!(put_merchant(&mut state.clone(), base(json!({"name":"x".repeat(81)}))).is_err());
        assert!(put_merchant(
            &mut state.clone(),
            base(json!({"aliases": (0..21).map(|i| json!(format!("Alias {i}"))).collect::<Vec<_>>() }))
        )
        .is_err());
        assert!(put_merchant(
            &mut state.clone(),
            base(json!({"aliases": ["x".repeat(121)]}))
        )
        .is_err());
        assert!(put_merchant(&mut state.clone(), base(json!({"aliases": "não-array"}))).is_err());
        assert!(put_merchant(&mut state.clone(), base(json!({"aliases": [42]}))).is_err());

        // Categoria legada sem kind aceita qualquer tipo válido.
        let snap = put_merchant(
            &mut state,
            base(json!({"id":"legacy-ok","categoryId":"legacy","kind":"income"})),
        )
        .unwrap();
        assert_eq!(snap["merchants"].as_array().unwrap().len(), 1);

        // Apelidos duplicados pela forma normalizada são deduplicados.
        let mut state2 = state_with_categories();
        let snap = put_merchant(
            &mut state2,
            json!({"id":"dup","name":"  Loja   Dup ","categoryId":"food","kind":"expense","aliases":["Loja Dup","LOJA DUP","loja   dup"]}),
        )
        .unwrap();
        assert_eq!(snap["merchants"][0]["name"], "Loja Dup");
        assert_eq!(snap["merchants"][0]["aliases"].as_array().unwrap().len(), 1);
        assert!(snap["merchants"][0]["createdAt"].as_str().is_some());
        assert!(snap["merchants"][0]["updatedAt"].as_str().is_some());

        // Mesmo apelido normalizado em outro estabelecimento é recusado.
        assert!(put_merchant(
            &mut state2.clone(),
            json!({"id":"other","name":"Outra","categoryId":"food","kind":"expense","aliases":["loja dup"]})
        )
        .is_err());
        // Editar o mesmo registro mantendo o apelido continua válido
        // (inclusive trocando para uma categoria de receita coerente).
        assert!(put_merchant(
            &mut state2,
            json!({"id":"dup","name":"Loja Dup","categoryId":"salary","kind":"income","aliases":["Loja Dup"]})
        )
        .is_ok());
    }

    #[test]
    fn snapshot_exposes_merchants_and_old_documents_open_without_them() {
        let mut state = state_with_categories();
        // Documento antigo sem a coleção: snapshot inicializa vazio.
        let snap = execute(&mut state, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["merchants"], json!([]));
        let snap = put_merchant(
            &mut state,
            json!({"id":"m1","name":"Padaria","categoryId":"food","kind":"expense"}),
        )
        .unwrap();
        assert_eq!(snap["merchants"][0]["aliases"], json!(["Padaria"]));
        // Excluir libera o apelido e gera tombstone (fluxo genérico).
        let snap = execute(
            &mut state,
            json!({"type":"delete","collection":"merchants","id":"m1"}),
        )
        .unwrap();
        assert_eq!(snap["merchants"].as_array().unwrap().len(), 0);
        assert!(put_merchant(
            &mut state,
            json!({"id":"m2","name":"Padaria","categoryId":"food","kind":"expense"})
        )
        .is_ok());
        // Categoria referenciada por estabelecimento não pode ser excluída.
        assert!(execute(
            &mut state,
            json!({"type":"delete","collection":"categories","id":"food"})
        )
        .is_err());
    }

    #[test]
    fn merge_syncs_merchants_by_id_and_updated_at() {
        let local = json!({"merchants": [{"id":"m1","name":"Padaria","updatedAt":"2026-01-01T00:00:00Z"}]});
        let remote = json!({"merchants": [
            {"id":"m1","name":"Padaria Nova","updatedAt":"2026-02-01T00:00:00Z"},
            {"id":"m2","name":"Posto","updatedAt":"2026-01-15T00:00:00Z"},
        ]});
        let (merged, report) = crate::device_sync::merge_documents(&local, &remote).unwrap();
        assert_eq!(merged["merchants"].as_array().unwrap().len(), 2);
        assert_eq!(merged["merchants"][0]["name"], "Padaria Nova");
        assert_eq!(report["added"], 1);
        assert_eq!(report["updated"], 1);
    }
}
