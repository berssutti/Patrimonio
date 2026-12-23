//! Fase 4A (PLANO-LACUNAS 4.1–4.3): analíticos de investimentos somente leitura.
//!
//! Tudo é derivado do snapshot (já redigido pelo perfil ativo quando há
//! perfis): nenhum valor aqui altera saldos, lançamentos ou auditoria.
//! Cada indicador expõe `available` + `reason` quando os dados são
//! insuficientes — nunca um número presumido.
//!
//! ## Séries de índices (`indexSeries`)
//!
//! Coleção da família ligada ao módulo `investments`:
//! `{id, name, kind, date, value, source, createdAt, updatedAt}`.
//! - `name`: rótulo livre limpo (1–40 caracteres), ex.: "CDI", "IPCA".
//! - `kind`: canônico `cdi` | `ipca` | `other`; ausente deriva do nome
//!   (contém "cdi"/"ipca"), aliases `outro`/`custom` viram `other`.
//! - `date`: `YYYY-MM-DD` válida, até hoje (como preços/câmbio).
//! - `value`: **nível do índice** (número-índice > 0, até 8 casas decimais),
//!   gravado como texto decimal canônico. É a mesma semântica já tolerada
//!   por `planning::index_series_annual_bps` (100 → 110 = +10% no período).
//! - `source`: origem livre até 120 caracteres (padrão `manual`).
//! Um ponto por (nome normalizado, data): outro registro com o mesmo par é
//! recusado (edite o ponto existente). A importação CSV em lote
//! (`import_index_series`, até 50.000 linhas como o XLSX) faz upsert por
//! esse par, preservando o `id` do ponto já cadastrado.
//!
//! ## Benchmarks e retorno real
//!
//! Retorno acumulado de um benchmark entre duas datas, conferível à mão:
//! `último ponto ≤ fim ÷ último ponto ≤ início − 1` (exige base ≤ início e
//! ponto posterior à base até o fim; sem isso, indisponível com motivo).
//! A comparação usa o período da carteira/posição (primeira avaliação até
//! a data do snapshot): excesso = TWR − retorno do benchmark no período.
//! Retorno real deflaciona o TWR do período pelo IPCA do mesmo período
//! (`(1+TWR)/(1+IPCA) − 1`) e o XIRR anual pelo IPCA anualizado
//! (`(1+XIRR)/(1+IPCA anual) − 1`, anualização por dias/365). O IPCA vem da
//! série quando utilizável; senão da premissa manual anual em bps de
//! `diagnosisSettings.manualInflationAnnualBps` (somente owner/`manageUsers`
//! grava, como os demais limiares); sem nenhum dos dois, indisponível.
//!
//! ## Risco
//!
//! Série mensal construída dos valores de fim de mês de `monthlyHistory`
//! (avaliações/preços/câmbio já marcados pelo motor), ajustada pelos fluxos
//! de investimento do mês visíveis no snapshot:
//! `retorno = (valor − aportes + resgates + proventos) / valor anterior − 1`
//! (fluxos tratados como de fim de mês — limitação documentada para
//! fluxos no meio do mês). Volatilidade anualizada = desvio-padrão amostral
//! dos retornos mensais × √12; drawdown máximo = maior queda pico→vale da
//! série acumulada. Ambos exigem ao menos [`MIN_MONTHLY_RETURNS`] retornos
//! mensais consecutivos; abaixo disso, `available: false` com o motivo.
//!
//! ## Concentração
//!
//! Por emissor (`issuer`, fallback "Não informado"), custodiante
//! (`custodian`), classe (`assetClass`) e moeda, sobre os valores em BRL
//! das linhas de investimento do snapshot: HHI (0–10000), top 1 e top 3 em
//! bps. Limiares: HHI reaproveita `diversificationGood/AttentionHhiBps` do
//! diagnóstico; top 1/top 3 usam `concentrationTop1/Top3Good/AttentionBps`
//! (novos campos validados de `diagnosisSettings`, padrões 30%/60% e
//! 60%/80%). Posições sem cotação BRL ficam fora dos totais e marcadas
//! como parciais (`excludedWithoutQuote`).
//!
//! ## Liquidez
//!
//! Classificação documentada por posição (campo livre `liquidity`):
//! `diária`/`imediata`/`d+0` → imediata; `d+N`/“N dias” com 1 ≤ N ≤ 30 →
//! até 30 dias; 31 ≤ N ≤ 90 ou `média`/`moderada` → até 90 dias;
//! `vencimento`/`carência`/`bloqueada`/`lock`/`baixa` ou N > 90 → no
//! vencimento. Sem liquidez reconhecível, usa o `maturity` (data) contra a
//! data-base (vencida → imediata; ≤30/≤90 dias → faixas; depois →
//! vencimento). Sem nenhum dos dois → `unknown`, fora do total classificado
//! e sempre exibido à parte. Caixa positivo entra só como informativo
//! (`cashBrl`), nunca somado às faixas de investimentos.
//!
//! ## Calendário e proventos
//!
//! Calendário (24 meses a partir do mês corrente + `after`): vencimentos
//! de posições (`maturity`, valor atual em BRL), dívidas com `dueDate`
//! (passivo manual vinculado a financiamento fica fora, sem duplicar) e
//! parcelas futuras de contas `loan` pelo cronograma calculado (parcelas
//! já vencidas são presumidas pagas, como no restante do app, e ficam
//! fora). Posições/dívidas vencidas caem no mês corrente `overdue`.
//! Faturas/despesas planejadas não entram (já estão em `upcomingBills`).
//!
//! Proventos são somente lançamentos existentes com `dividend = true`
//! (operados pelo motor de transferências): agregados por investimento,
//! mês e ano em BRL (conversão do lançamento). O yield sobre custo usa o
//! custo médio × quantidade atuais conhecidos da posição, convertido pela
//! cotação da data-base; sem custo conhecido, yield indisponível por
//! posição — nenhum provento é inventado.
//!
//! ## Tributação e atualização (Fase 4.4)
//!
//! Campos do investimento validados em `portfolio::normalize_investment_fields`:
//! `taxRegime` (`exempt`/`taxable`/`unknown`; ausente em registro legado
//! vale `unknown`, nunca isenção presumida), `taxRateBps` opcional em bps
//! e `taxationNotes`. A seção `taxation` dos analíticos estima o retorno
//! **líquido** rotulada como estimativa: imposto estimado só sobre ganho
//! positivo (`ganho × alíquota`, arredondado ao centavo), sem crédito sobre
//! prejuízo; retorno líquido = bruto × (1 − alíquota) quando o bruto é
//! positivo. É uma simplificação documentada — ignora come-cotas, prazos
//! de carência, taxas, eventos e a legislação vigente — e nunca é
//! apresentada como valor garantido ou cálculo fiscal. Regime
//! desconhecido (ou tributável sem alíquota) deixa o líquido indisponível
//! com alerta, por posição e no consolidado. Cada posição expõe a última
//! atualização conhecida (data/source/`updatedAt` da avaliação mais
//! recente, com fallback para a posição; registros antigos sem
//! origem/momento mostram `null`, exibidos como “não informada”).
//!
//! ## Geografia e taxonomia (Fase 4.5)
//!
//! `geography` (texto limpo de até 60 caracteres; ausente ⇒ grupo
//! explícito “Não informado”) entra como dimensão de concentração e na
//! distribuição `investmentDistributionByGeography` do snapshot.
//! `assetClass` aceita a taxonomia sugerida (`portfolio::ASSET_CLASS_SUGGESTIONS`:
//! renda fixa pública/privada, ações BR, FIIs, ETFs BR/internacionais,
//! previdência, cripto, imóveis, outros) e texto livre não vazio.
//!
//! ## Composições e look-through (Fase 4.6)
//!
//! Coleção `fundCompositions` (`{id, symbol, asOf, source, holdings[]}`,
//! módulo `investments`, sem tabela SQL nova): um registro por
//! símbolo+data-base, pesos em bps somando no máximo 10000 (o restante é
//! parcela não detalhada/caixa do fundo), tickers deduplicados por fundo.
//! A importação `import_fund_compositions` (UI agrupa o CSV) faz upsert
//! por símbolo+data validando o lote inteiro. O motor `lookThrough` usa,
//! por posição, a composição mais recente do símbolo (comparação
//! case-insensitive): exposição econômica consolidada = Σ valor da
//! posição × peso do ativo; sobreposição entre dois fundos = Σ
//! min(pesoA, pesoB) por ticker comum (em bps das composições);
//! diversificação efetiva = HHI dos pesos consolidados sobre a parcela
//! coberta (número efetivo de ativos = 10000 ÷ HHI). Posições sem
//! composição ficam fora da parcela coberta, sempre quantificadas à
//! parte — sem nenhuma composição aplicável, a seção é `available: false`
//! com o motivo, nunca um número presumido.

use super::diagnosis;
use super::planning;
use super::{array, id, portfolio};
use crate::family::{self, Viewer};
use chrono::{Datelike, NaiveDate};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) const MIN_MONTHLY_RETURNS: usize = 12;
pub(super) const MAX_INDEX_ROWS: usize = 50_000;
pub(super) const MAX_INDEX_POINTS: usize = 50_000;
/// Fase 4.6: limites da coleção `fundCompositions`.
pub(super) const MAX_FUND_COMPOSITIONS: usize = 1_000;
pub(super) const MAX_FUND_HOLDINGS: usize = 500;
pub(super) const MAX_FUND_IMPORT_COMPOSITIONS: usize = 1_000;
const MAX_NAME_CHARS: usize = 40;
const MAX_SOURCE_CHARS: usize = 120;
const MAX_VALUE_CHARS: usize = 32;

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn clean_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn fold(text: &str) -> String {
    // Minúsculas sem acentos (suficiente para cdi/ipca/diaria/media/vencimento).
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let mapped = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            _ => c,
        };
        out.extend(mapped.to_lowercase());
    }
    out
}

fn parse_date_exact(text: &str) -> Option<NaiveDate> {
    let d = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    if d.to_string() == text {
        Some(d)
    } else {
        None
    }
}

fn int_value(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| {
        v.as_f64().and_then(|f| {
            if f.fract() == 0.0 && f >= i64::MIN as f64 && f <= i64::MAX as f64 {
                Some(f as i64)
            } else {
                None
            }
        })
    })
}

// ---------------------------------------------------------------------------
// indexSeries: validação/normalização/importação
// ---------------------------------------------------------------------------

fn canonical_kind(name: &str, raw: &Value) -> Result<String, String> {
    match raw {
        Value::Null => {}
        Value::String(text) => {
            let trimmed = fold(text.trim());
            match trimmed.as_str() {
                "" => {}
                "cdi" => return Ok("cdi".into()),
                "ipca" => return Ok("ipca".into()),
                "other" | "outro" | "custom" | "personalizado" => {
                    return Ok("other".into())
                }
                _ => {
                    return Err(
                        "Tipo de índice inválido (kind: cdi, ipca ou other)".into(),
                    )
                }
            }
        }
        _ => return Err("Tipo de índice inválido (kind: cdi, ipca ou other)".into()),
    }
    let folded = fold(name);
    if folded.contains("cdi") {
        Ok("cdi".into())
    } else if folded.contains("ipca") {
        Ok("ipca".into())
    } else {
        Ok("other".into())
    }
}

/// Valor do índice como texto decimal canônico (> 0, até 8 casas).
/// Aceita número JSON ou texto com ponto/vírgula decimal (sem milhar).
fn canonical_value(raw: &Value) -> Option<String> {
    match raw {
        Value::Number(n) => {
            let f = n.as_f64()?;
            if !f.is_finite() || f <= 0.0 || f > 1e15 {
                return None;
            }
            let text = n.to_string();
            if text.contains(['e', 'E']) {
                // Notação científica do JSON: reescreve em decimal fixo.
                let fixed = format!("{f:.8}");
                let trimmed = fixed.trim_end_matches('0').trim_end_matches('.');
                if trimmed.is_empty() || trimmed == "0" {
                    return None;
                }
                Some(trimmed.into())
            } else {
                Some(text)
            }
        }
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() || trimmed.chars().count() > MAX_VALUE_CHARS {
                return None;
            }
            if trimmed.contains(',') && trimmed.contains('.') {
                return None;
            }
            let unified = trimmed.replace(',', ".");
            let (whole, frac) = match unified.split_once('.') {
                Some((w, f)) => (w, f),
                None => (unified.as_str(), ""),
            };
            if whole.is_empty()
                || whole.len() > 15
                || !whole.bytes().all(|b| b.is_ascii_digit())
                || frac.len() > 8
                || !frac.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let parsed: f64 = unified.parse().ok()?;
            if !parsed.is_finite() || parsed <= 0.0 {
                return None;
            }
            let whole_clean = whole.trim_start_matches('0');
            let whole_clean = if whole_clean.is_empty() { "0" } else { whole_clean };
            let frac_clean = frac.trim_end_matches('0');
            if frac_clean.is_empty() {
                Some(whole_clean.into())
            } else {
                Some(format!("{whole_clean}.{frac_clean}"))
            }
        }
        _ => None,
    }
}

fn parse_series_value(raw: &Value) -> Option<f64> {
    match raw {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite() && *x > 0.0),
        Value::String(text) => {
            let cleaned = text.trim().replace(',', ".");
            cleaned.parse::<f64>().ok().filter(|x| x.is_finite() && *x > 0.0)
        }
        _ => None,
    }
}

fn name_key(name: &str) -> String {
    clean_text(name).to_uppercase()
}

/// Kind efetivo de um registro (tolera legado sem `kind` ou com alias).
fn effective_kind(record: &Value) -> String {
    let raw = s(record, "kind");
    match fold(raw.trim()).as_str() {
        "cdi" => return "cdi".into(),
        "ipca" => return "ipca".into(),
        "other" | "outro" | "custom" | "personalizado" => return "other".into(),
        _ => {}
    }
    let folded = fold(&format!("{} {}", s(record, "name"), raw));
    if folded.contains("cdi") {
        "cdi".into()
    } else if folded.contains("ipca") {
        "ipca".into()
    } else {
        "other".into()
    }
}

/// Valida/normaliza um ponto de `indexSeries` no `put` (e na importação).
pub(super) fn normalize_index_series(state: &Value, item: &mut Value) -> Result<(), String> {
    if !item.is_object() {
        return Err("Série de índice inválida".into());
    }
    let item_id = item["id"].as_str().unwrap_or("").to_string();

    let name = clean_text(item["name"].as_str().unwrap_or(""));
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(format!(
            "Nome da série de índice inválido (1 a {MAX_NAME_CHARS} caracteres)"
        ));
    }
    item["name"] = json!(name.clone());

    let kind = canonical_kind(&name, &item["kind"].clone())?;
    item["kind"] = json!(kind);

    let date_text = item["date"].as_str().unwrap_or("").to_string();
    let Some(parsed) = parse_date_exact(&date_text) else {
        return Err("Data da série de índice inválida (use AAAA-MM-DD)".into());
    };
    let today = chrono::Local::now().date_naive();
    if parsed > today {
        return Err("Data da série de índice deve ser até hoje".into());
    }
    item["date"] = json!(date_text.clone());

    let Some(value) = canonical_value(&item["value"].clone()) else {
        return Err(
            "Valor do índice inválido: informe o nível do índice positivo (ex.: 100 ou 110.25)"
                .into(),
        );
    };
    item["value"] = json!(value);

    match item.get("source").cloned() {
        None | Some(Value::Null) => {
            item["source"] = json!("manual");
        }
        Some(Value::String(text)) => {
            let cleaned = clean_text(&text);
            if cleaned.chars().count() > MAX_SOURCE_CHARS {
                return Err(format!(
                    "Origem da série deve ter no máximo {MAX_SOURCE_CHARS} caracteres"
                ));
            }
            item["source"] = json!(if cleaned.is_empty() {
                "manual".to_owned()
            } else {
                cleaned
            });
        }
        Some(_) => return Err("Origem da série inválida".into()),
    }

    // Recurso da família (como tags/merchants): sem titular/visibilidade.
    if let Some(obj) = item.as_object_mut() {
        obj.remove("visibility");
        obj.remove("memberId");
        obj.remove("memberIds");
        obj.remove("createdBy");
    }

    let key = name_key(&name);
    let is_creation = !array(state, "indexSeries")
        .iter()
        .any(|r| id(r) == item_id);
    if is_creation && array(state, "indexSeries").len() >= MAX_INDEX_POINTS {
        return Err(format!("Limite de {MAX_INDEX_POINTS} pontos de índice atingido"));
    }
    for other in array(state, "indexSeries") {
        if id(other) == item_id {
            continue;
        }
        if name_key(s(other, "name")) == key && s(other, "date") == date_text {
            return Err(format!(
                "Ponto já cadastrado para {} em {date_text}: edite o ponto existente",
                other["name"].as_str().unwrap_or(&name)
            ));
        }
    }
    Ok(())
}

/// Importação em lote (`import_index_series`): valida todas as linhas e só
/// então aplica (upsert por nome+data, preservando `id`/`createdAt`).
/// Devolve quantos pontos foram inseridos/atualizados.
pub(super) fn import_index_series(
    state: &mut Value,
    action: &Value,
    viewer: Option<&Viewer>,
    device_id: Option<&str>,
) -> Result<usize, String> {
    let rows = action["rows"]
        .as_array()
        .filter(|r| !r.is_empty())
        .ok_or("Nenhum ponto de índice informado")?;
    if rows.len() > MAX_INDEX_ROWS {
        return Err(format!(
            "Lote excede o limite de {MAX_INDEX_ROWS} pontos"
        ));
    }
    // Trabalha sobre uma cópia: erro em qualquer linha não grava nada,
    // mesmo quando chamado fora do clone transacional de `execute_as`.
    let mut working = state.clone();
    let mut applied = 0usize;
    for row in rows {
        if !row.is_object() {
            return Err("Linha de índice inválida".into());
        }
        let mut item = row.clone();
        // Upsert: ponto existente com mesmo nome+data mantém o id.
        let key = name_key(item["name"].as_str().unwrap_or(""));
        let date_text = item["date"].as_str().unwrap_or("").to_string();
        let mut existing_source: Option<String> = None;
        if !key.is_empty() {
            if let Some(existing) = array(&working, "indexSeries")
                .iter()
                .find(|r| name_key(s(r, "name")) == key && s(r, "date") == date_text)
            {
                item["id"] = json!(id(existing));
                if !s(existing, "source").is_empty() {
                    existing_source = Some(s(existing, "source").to_string());
                }
            }
        }
        if item["id"].as_str().map(|t| t.trim().is_empty()).unwrap_or(true) {
            item["id"] = json!(uuid::Uuid::new_v4().to_string());
        }
        if item.get("source").map(|v| v.is_null()).unwrap_or(true) {
            // Upsert sem origem informada preserva a origem já cadastrada;
            // ponto novo importado nasce com source "csv-import".
            item["source"] = json!(existing_source.unwrap_or_else(|| "csv-import".into()));
        }
        family::prepare_put(&working, "indexSeries", &mut item, viewer, device_id)?;
        normalize_index_series(&working, &mut item)?;
        let item_id = id(&item).to_string();
        let items = working["indexSeries"]
            .as_array_mut()
            .ok_or("Coleção de índices inválida")?;
        if let Some(index) = items.iter().position(|r| id(r) == item_id) {
            items[index] = item;
        } else {
            items.push(item);
        }
        applied += 1;
    }
    *state = working;
    Ok(applied)
}

// ---------------------------------------------------------------------------
// fundCompositions (Fase 4.6): validação/normalização/importação
// ---------------------------------------------------------------------------

fn clean_symbol(raw: &str, label: &str) -> Result<String, String> {
    let symbol = raw.trim().to_uppercase();
    if symbol.is_empty()
        || symbol.chars().count() > 20
        || !symbol
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
    {
        return Err(format!(
            "{label} inválido (1 a 20 caracteres: letras, números, '.', '-' ou '_')"
        ));
    }
    Ok(symbol)
}

fn holding_weight(raw: &Value) -> Option<i64> {
    let n = raw.as_i64().or_else(|| {
        raw.as_f64().and_then(|f| {
            if f.fract() == 0.0 && f >= i64::MIN as f64 && f <= i64::MAX as f64 {
                Some(f as i64)
            } else {
                None
            }
        })
    })?;
    if (1..=10000).contains(&n) { Some(n) } else { None }
}

/// Valida/normaliza uma composição de `fundCompositions` no `put` (e na
/// importação). Ver o cabeçalho do módulo para as regras completas.
pub(super) fn normalize_fund_composition(
    state: &Value,
    item: &mut Value,
) -> Result<(), String> {
    if !item.is_object() {
        return Err("Composição de fundo inválida".into());
    }
    let item_id = item["id"].as_str().unwrap_or("").to_string();

    let symbol = clean_symbol(item["symbol"].as_str().unwrap_or(""), "Símbolo do fundo")?;
    item["symbol"] = json!(symbol.clone());

    let as_of_text = item["asOf"].as_str().unwrap_or("").to_string();
    let Some(parsed) = parse_date_exact(&as_of_text) else {
        return Err("Data-base da composição inválida (use AAAA-MM-DD)".into());
    };
    let today = chrono::Local::now().date_naive();
    if parsed > today {
        return Err("Data-base da composição deve ser até hoje".into());
    }
    item["asOf"] = json!(as_of_text.clone());

    match item.get("source").cloned() {
        None | Some(Value::Null) => {
            item["source"] = json!("manual");
        }
        Some(Value::String(text)) => {
            let cleaned = clean_text(&text);
            if cleaned.chars().count() > MAX_SOURCE_CHARS {
                return Err(format!(
                    "Origem da composição deve ter no máximo {MAX_SOURCE_CHARS} caracteres"
                ));
            }
            item["source"] = json!(if cleaned.is_empty() {
                "manual".to_owned()
            } else {
                cleaned
            });
        }
        Some(_) => return Err("Origem da composição inválida".into()),
    }

    let holdings_raw = item["holdings"]
        .as_array()
        .filter(|h| !h.is_empty())
        .ok_or("Composição sem posições informadas")?;
    if holdings_raw.len() > MAX_FUND_HOLDINGS {
        return Err(format!(
            "Composição excede o limite de {MAX_FUND_HOLDINGS} posições"
        ));
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut total_bps: i64 = 0;
    let mut holdings: Vec<Value> = Vec::with_capacity(holdings_raw.len());
    for holding in holdings_raw {
        if !holding.is_object() {
            return Err("Posição da composição inválida".into());
        }
        let ticker =
            clean_symbol(holding["ticker"].as_str().unwrap_or(""), "Ativo da composição")?;
        if !seen.insert(ticker.clone()) {
            return Err(format!("Ativo duplicado na composição: {ticker}"));
        }
        let name = match holding.get("name").cloned() {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(text)) => {
                let cleaned = clean_text(&text);
                if cleaned.chars().count() > 120 {
                    return Err("Nome do ativo deve ter no máximo 120 caracteres".into());
                }
                cleaned
            }
            Some(_) => return Err("Nome do ativo inválido".into()),
        };
        let weight = holding_weight(&holding["weightBps"])
            .ok_or("Peso do ativo inválido (weightBps inteiro de 1 a 10000)")?;
        total_bps += weight;
        if total_bps > 10_000 {
            return Err(
                "A soma dos pesos da composição excede 10000 bps (100%): reduza os pesos"
                    .into(),
            );
        }
        let country = match holding.get("country").cloned() {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(text)) => {
                let cleaned = clean_text(&text);
                if cleaned.chars().count() > 60 {
                    return Err("País do ativo deve ter no máximo 60 caracteres".into());
                }
                cleaned
            }
            Some(_) => return Err("País do ativo inválido".into()),
        };
        let currency = match holding.get("currency").cloned() {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(text)) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    String::new()
                } else {
                    portfolio::normalize_currency_code(trimmed)
                        .ok_or("Moeda do ativo inválida (código ISO 4217 de três letras)")?
                }
            }
            Some(_) => return Err("Moeda do ativo inválida".into()),
        };
        let sector = match holding.get("sector").cloned() {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(text)) => {
                let cleaned = clean_text(&text);
                if cleaned.chars().count() > 60 {
                    return Err("Setor do ativo deve ter no máximo 60 caracteres".into());
                }
                cleaned
            }
            Some(_) => return Err("Setor do ativo inválido".into()),
        };
        holdings.push(json!({
            "ticker": ticker,
            "name": name,
            "weightBps": weight,
            "country": country,
            "currency": currency,
            "sector": sector,
        }));
    }
    item["holdings"] = json!(holdings);

    // Recurso da família (como indexSeries): sem titular/visibilidade.
    if let Some(obj) = item.as_object_mut() {
        obj.remove("visibility");
        obj.remove("memberId");
        obj.remove("memberIds");
        obj.remove("createdBy");
    }

    let is_creation = !array(state, "fundCompositions")
        .iter()
        .any(|r| id(r) == item_id);
    if is_creation && array(state, "fundCompositions").len() >= MAX_FUND_COMPOSITIONS {
        return Err(format!(
            "Limite de {MAX_FUND_COMPOSITIONS} composições atingido"
        ));
    }
    for other in array(state, "fundCompositions") {
        if id(other) == item_id {
            continue;
        }
        let other_symbol = s(other, "symbol").trim().to_uppercase();
        if other_symbol == symbol && s(other, "asOf") == as_of_text {
            return Err(format!(
                "Composição já cadastrada para {symbol} em {as_of_text}: edite a composição existente"
            ));
        }
    }
    Ok(())
}

/// Importação em lote (`import_fund_compositions`): valida todas as
/// composições e só então aplica (upsert por símbolo+data-base,
/// preservando `id`/`createdAt`).
pub(super) fn import_fund_compositions(
    state: &mut Value,
    action: &Value,
    viewer: Option<&Viewer>,
    device_id: Option<&str>,
) -> Result<usize, String> {
    let rows = action["rows"]
        .as_array()
        .filter(|r| !r.is_empty())
        .ok_or("Nenhuma composição informada")?;
    if rows.len() > MAX_FUND_IMPORT_COMPOSITIONS {
        return Err(format!(
            "Lote excede o limite de {MAX_FUND_IMPORT_COMPOSITIONS} composições"
        ));
    }
    let mut working = state.clone();
    let mut applied = 0usize;
    for row in rows {
        if !row.is_object() {
            return Err("Linha de composição inválida".into());
        }
        let mut item = row.clone();
        let symbol = item["symbol"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_uppercase();
        let as_of_text = item["asOf"].as_str().unwrap_or("").to_string();
        let mut existing_source: Option<String> = None;
        if !symbol.is_empty() {
            if let Some(existing) = array(&working, "fundCompositions")
                .iter()
                .find(|r| {
                    s(r, "symbol").trim().to_uppercase() == symbol
                        && s(r, "asOf") == as_of_text
                })
            {
                item["id"] = json!(id(existing));
                if !s(existing, "source").is_empty() {
                    existing_source = Some(s(existing, "source").to_string());
                }
            }
        }
        if item["id"].as_str().map(|t| t.trim().is_empty()).unwrap_or(true) {
            item["id"] = json!(uuid::Uuid::new_v4().to_string());
        }
        if item.get("source").map(|v| v.is_null()).unwrap_or(true) {
            item["source"] =
                json!(existing_source.unwrap_or_else(|| "csv-import".into()));
        }
        family::prepare_put(&working, "fundCompositions", &mut item, viewer, device_id)?;
        normalize_fund_composition(&working, &mut item)?;
        let item_id = id(&item).to_string();
        let items = working["fundCompositions"]
            .as_array_mut()
            .ok_or("Coleção de composições inválida")?;
        if let Some(index) = items.iter().position(|r| id(r) == item_id) {
            items[index] = item;
        } else {
            items.push(item);
        }
        applied += 1;
    }
    *state = working;
    Ok(applied)
}

#[derive(Clone, Debug)]
struct CompHolding {
    ticker: String,
    name: String,
    weight_bps: i64,
    country: String,
    currency: String,
    sector: String,
}

#[derive(Clone, Debug)]
struct CompRecord {
    id: String,
    symbol: String,
    as_of: NaiveDate,
    as_of_text: String,
    source: String,
    updated_at: String,
    holdings: Vec<CompHolding>,
    total_bps: i64,
}

/// Interpretação tolerante das composições gravadas (para o motor):
/// registro malformado em dado legado é ignorado, nunca presumido.
fn parse_compositions(state: &Value) -> Vec<CompRecord> {
    let mut out: Vec<CompRecord> = Vec::new();
    for record in array(state, "fundCompositions") {
        let symbol = clean_text(s(record, "symbol")).to_uppercase();
        let Some(as_of) = parse_date_exact(s(record, "asOf")) else {
            continue;
        };
        if symbol.is_empty() {
            continue;
        }
        let Some(holdings_raw) = record["holdings"].as_array() else {
            continue;
        };
        let mut holdings: Vec<CompHolding> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut total_bps: i64 = 0;
        for holding in holdings_raw {
            let ticker = clean_text(s(holding, "ticker")).to_uppercase();
            if ticker.is_empty() || !seen.insert(ticker.clone()) {
                continue;
            }
            let Some(weight) = holding_weight(&holding["weightBps"]) else {
                continue;
            };
            total_bps += weight;
            holdings.push(CompHolding {
                ticker,
                name: s(holding, "name").trim().to_owned(),
                weight_bps: weight,
                country: s(holding, "country").trim().to_owned(),
                currency: s(holding, "currency")
                    .trim()
                    .to_uppercase(),
                sector: s(holding, "sector").trim().to_owned(),
            });
        }
        if holdings.is_empty() || total_bps <= 0 || total_bps > 10_000 {
            continue;
        }
        out.push(CompRecord {
            id: id(record).to_owned(),
            symbol,
            as_of,
            as_of_text: s(record, "asOf").to_owned(),
            source: {
                let src = clean_text(s(record, "source"));
                if src.is_empty() { "manual".into() } else { src }
            },
            updated_at: s(record, "updatedAt").to_owned(),
            holdings,
            total_bps,
        });
    }
    out
}

/// Composição vigente por símbolo: maior `asOf` (desempate por
/// `updatedAt` e `id`, determinístico).
fn latest_compositions(state: &Value) -> HashMap<String, CompRecord> {
    let mut map: HashMap<String, CompRecord> = HashMap::new();
    for comp in parse_compositions(state) {
        let better = match map.get(&comp.symbol) {
            None => true,
            Some(current) => {
                (comp.as_of, comp.updated_at.clone(), comp.id.clone())
                    > (current.as_of, current.updated_at.clone(), current.id.clone())
            }
        };
        if better {
            map.insert(comp.symbol.clone(), comp);
        }
    }
    map
}

/// Sobreposição entre dois fundos: Σ min(pesoA, pesoB) por ticker comum
/// (pesos em bps das composições; resultado 0–10000).
fn overlap_bps(a: &[(String, i64)], b: &[(String, i64)]) -> i64 {
    let map_b: HashMap<&str, i64> = b.iter().map(|(t, w)| (t.as_str(), *w)).collect();
    let mut total: i64 = 0;
    for (ticker, weight_a) in a {
        if let Some(weight_b) = map_b.get(ticker.as_str()) {
            total += (*weight_a).min(*weight_b);
        }
    }
    total
}

// ---------------------------------------------------------------------------
// Benchmarks (funções puras)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct SeriesPoint {
    date: NaiveDate,
    value: f64,
    value_text: String,
    name: String,
    kind: String,
    updated_at: String,
}

fn series_points(state: &Value) -> Vec<SeriesPoint> {
    let mut points: Vec<SeriesPoint> = Vec::new();
    for record in array(state, "indexSeries") {
        let Some(date) = parse_date_exact(s(record, "date")) else {
            continue;
        };
        let Some(value) = parse_series_value(&record["value"]) else {
            continue;
        };
        points.push(SeriesPoint {
            date,
            value,
            value_text: record["value"].to_string(),
            name: {
                let n = clean_text(s(record, "name"));
                if n.is_empty() { "Índice".into() } else { n }
            },
            kind: effective_kind(record),
            updated_at: s(record, "updatedAt").to_string(),
        });
    }
    points
}

/// Pontos deduplicados por data (o de maior `updatedAt` vence o empate).
fn dedup_points(points: &[SeriesPoint]) -> BTreeMap<NaiveDate, SeriesPoint> {
    let mut sorted: Vec<SeriesPoint> = points.to_vec();
    sorted.sort_by(|a, b| {
        a.date
            .cmp(&b.date)
            .then_with(|| a.updated_at.cmp(&b.updated_at))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.value.partial_cmp(&b.value).unwrap_or(std::cmp::Ordering::Equal))
    });
    let mut map: BTreeMap<NaiveDate, SeriesPoint> = BTreeMap::new();
    for point in sorted {
        map.insert(point.date, point);
    }
    map
}

/// Retorno acumulado do benchmark entre `from` e `to`:
/// `valor(último ponto ≤ to) / valor(último ponto ≤ from) − 1`.
/// Devolve também base/fim usados e quantos pontos caem no intervalo.
fn benchmark_return(
    points: &BTreeMap<NaiveDate, SeriesPoint>,
    from: NaiveDate,
    to: NaiveDate,
) -> Option<(SeriesPoint, SeriesPoint, f64, usize)> {
    if to <= from {
        return None;
    }
    let baseline = points.range(..=from).next_back()?.1.clone();
    let endpoint = points.range(..=to).next_back()?.1.clone();
    if endpoint.date <= baseline.date || baseline.value <= 0.0 {
        return None;
    }
    let between = points.range(baseline.date..=endpoint.date).count();
    let ratio = endpoint.value / baseline.value - 1.0;
    Some((baseline, endpoint, ratio, between))
}

fn bps_round(ratio: f64) -> i64 {
    if !ratio.is_finite() {
        return 0;
    }
    (ratio * 10_000.0).round().clamp(i64::MIN as f64, i64::MAX as f64) as i64
}

/// Anualiza um retorno de período por dias corridos/365 (mesmo regime do XIRR).
fn annualized_ratio(period_ratio: f64, days: i64) -> Option<f64> {
    if days <= 0 || !period_ratio.is_finite() || period_ratio <= -1.0 {
        return None;
    }
    let annual = (1.0 + period_ratio).powf(365.0 / days as f64) - 1.0;
    if annual.is_finite() {
        Some(annual)
    } else {
        None
    }
}

/// Retorno real de um período: `(1+nominal)/(1+inflação do período) − 1`.
fn deflate_period(nominal: f64, inflation_period: f64) -> Option<f64> {
    if !nominal.is_finite() || !inflation_period.is_finite() || inflation_period <= -1.0 {
        return None;
    }
    Some((1.0 + nominal) / (1.0 + inflation_period) - 1.0)
}

/// Retorno real anual: `(1+nominal anual)/(1+inflação anual) − 1`.
fn deflate_annual(nominal_annual: f64, inflation_annual: f64) -> Option<f64> {
    deflate_period(nominal_annual, inflation_annual)
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "cdi" => "CDI",
        "ipca" => "IPCA",
        _ => "Índice",
    }
}

fn benchmark_section(
    state: &Value,
    kind: &str,
    from: Option<NaiveDate>,
    to: NaiveDate,
    portfolio_ratio: Option<f64>,
) -> Value {
    let label = kind_label(kind);
    let all_kind: Vec<SeriesPoint> = series_points(state)
        .into_iter()
        .filter(|p| p.kind == kind)
        .collect();
    let points_count = all_kind.len();
    let first_date = all_kind.iter().map(|p| p.date).min();
    let mut base = json!({
        "kind": kind,
        "label": label,
        "available": false,
        "reason": Value::Null,
        "returnRatio": Value::Null,
        "returnBps": Value::Null,
        "from": from.map(|d| d.to_string()),
        "to": to.to_string(),
        "baselineDate": Value::Null,
        "baselineValue": Value::Null,
        "baselineName": Value::Null,
        "endDate": Value::Null,
        "endValue": Value::Null,
        "points": points_count,
        "pointsUsed": 0,
        "portfolioReturnRatio": portfolio_ratio,
        "portfolioReturnBps": portfolio_ratio.map(bps_round),
        "excessRatio": Value::Null,
        "excessBps": Value::Null,
    });
    let unavailable = |base: &mut Value, reason: String| {
        if let Some(obj) = base.as_object_mut() {
            obj.insert("available".into(), json!(false));
            obj.insert("reason".into(), json!(reason));
        }
    };
    let Some(from_date) = from else {
        unavailable(
            &mut base,
            format!("Sem período de comparação para o benchmark {label}: nenhuma avaliação de investimento visível."),
        );
        return base;
    };
    if points_count == 0 {
        unavailable(
            &mut base,
            format!("Série {label} não cadastrada: cadastre pontos em Investimentos (séries de índices) para comparar."),
        );
        return base;
    }
    let deduped = dedup_points(&all_kind);
    let Some((baseline, endpoint, ratio, used)) =
        benchmark_return(&deduped, from_date, to)
    else {
        let reason = match (deduped.range(..=from_date).next_back(), first_date) {
            (None, Some(first)) => {
                format!("Série {label} começa em {first}, depois do início do período ({from_date}): sem ponto-base para o retorno acumulado.")
            }
            _ => {
                format!("Série {label} sem ponto posterior à base até {to}: retorno acumulado indisponível para o período.")
            }
        };
        unavailable(&mut base, reason);
        return base;
    };
    if let Some(obj) = base.as_object_mut() {
        obj.insert("available".into(), json!(true));
        obj.insert("reason".into(), Value::Null);
        obj.insert("returnRatio".into(), json!(ratio));
        obj.insert("returnBps".into(), json!(bps_round(ratio)));
        obj.insert("baselineDate".into(), json!(baseline.date.to_string()));
        obj.insert("baselineValue".into(), json!(baseline.value_text.trim_matches('"')));
        obj.insert("baselineName".into(), json!(baseline.name.clone()));
        obj.insert("endDate".into(), json!(endpoint.date.to_string()));
        obj.insert("endValue".into(), json!(endpoint.value_text.trim_matches('"')));
        obj.insert("pointsUsed".into(), json!(used));
        if let Some(portfolio) = portfolio_ratio {
            let excess = portfolio - ratio;
            obj.insert("excessRatio".into(), json!(excess));
            obj.insert("excessBps".into(), json!(bps_round(excess)));
        }
    }
    base
}

fn manual_premise_bps(state: &Value) -> Option<i64> {
    let mut records: Vec<&Value> = array(state, "diagnosisSettings").iter().collect();
    records.sort_by_key(|r| id(r).to_owned());
    let record = records
        .iter()
        .find(|r| id(r) == diagnosis::SETTINGS_RECORD_ID)
        .copied()
        .or_else(|| records.first().copied())?;
    let n = int_value(&record["manualInflationAnnualBps"])?;
    if (-9_999..=100_000).contains(&n) {
        Some(n)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Risco: volatilidade e drawdown (funções puras)
// ---------------------------------------------------------------------------

fn risk_stats(returns: &[f64]) -> Option<(f64, f64, usize, usize)> {
    if returns.len() < MIN_MONTHLY_RETURNS {
        return None;
    }
    if returns.iter().any(|r| !r.is_finite()) {
        return None;
    }
    let mean = returns.iter().sum::<f64>() / returns.len() as f64;
    let variance = returns
        .iter()
        .map(|r| (r - mean) * (r - mean))
        .sum::<f64>()
        / (returns.len() - 1) as f64;
    let monthly_vol = variance.sqrt();
    let annualized_vol = monthly_vol * 12_f64.sqrt();

    let mut index = 100.0f64;
    let mut peak = 100.0f64;
    let mut peak_idx = 0usize;
    let mut max_dd = 0.0f64;
    let mut worst_peak = 0usize;
    let mut worst_trough = 0usize;
    for (i, r) in returns.iter().enumerate() {
        index *= 1.0 + r;
        if index > peak {
            peak = index;
            peak_idx = i;
        }
        if peak > 0.0 {
            let dd = (peak - index) / peak;
            if dd > max_dd {
                max_dd = dd;
                worst_peak = peak_idx;
                worst_trough = i;
            }
        }
    }
    Some((annualized_vol, max_dd, worst_peak, worst_trough))
}

fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

fn parse_month(text: &str) -> Option<(i32, u32)> {
    if text.len() != 7 || text.as_bytes().get(4) != Some(&b'-') {
        return None;
    }
    let year: i32 = text[..4].parse().ok()?;
    let month: u32 = text[5..7].parse().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    Some((year, month))
}

fn months_diff(a: (i32, u32), b: (i32, u32)) -> i64 {
    (b.0 as i64 - a.0 as i64) * 12 + b.1 as i64 - a.1 as i64
}

fn add_months_key(start: (i32, u32), offset: i64) -> String {
    let total = start.0 as i64 * 12 + start.1 as i64 - 1 + offset;
    format!("{:04}-{:02}", total.div_euclid(12), total.rem_euclid(12) + 1)
}

// ---------------------------------------------------------------------------
// Concentração (funções puras)
// ---------------------------------------------------------------------------

fn hhi_top(amounts_desc: &[i128]) -> (i64, i64, i64) {
    let total: i128 = amounts_desc.iter().sum();
    if total <= 0 {
        return (0, 0, 0);
    }
    let total_f = total as f64;
    let hhi = amounts_desc
        .iter()
        .map(|a| {
            let share = *a as f64 / total_f;
            share * share
        })
        .sum::<f64>()
        * 10_000.0;
    let top1 = amounts_desc.first().copied().unwrap_or(0) as f64 / total_f;
    let top3: i128 = amounts_desc.iter().take(3).sum();
    let top3_ratio = top3 as f64 / total_f;
    (
        hhi.round().clamp(0.0, 10_000.0) as i64,
        (top1 * 10_000.0).round() as i64,
        (top3_ratio * 10_000.0).round() as i64,
    )
}

fn status_lower_better(value: i64, good: i64, attention: i64) -> &'static str {
    if value <= good {
        "good"
    } else if value <= attention {
        "attention"
    } else {
        "critical"
    }
}

fn status_rank(status: &str) -> i32 {
    match status {
        "critical" => 3,
        "attention" => 2,
        "good" => 1,
        _ => 0,
    }
}

fn first_number(text: &str) -> Option<i64> {
    let mut current = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            current.push(c);
        } else if !current.is_empty() {
            break;
        }
    }
    if current.is_empty() {
        None
    } else {
        current.parse().ok()
    }
}

/// Bucket de liquidez documentado no cabeçalho do módulo.
fn liquidity_bucket(raw_liquidity: &str, raw_maturity: &str, as_of: NaiveDate) -> &'static str {
    let t = fold(raw_liquidity.trim());
    if !t.is_empty() {
        if t.contains("vencimento")
            || t.contains("carencia")
            || t.contains("bloquead")
            || t.contains("sem liquidez")
            || t.contains("lock")
        {
            return "atMaturity";
        }
        if t.contains("diaria")
            || t.contains("daily")
            || t.contains("imediat")
            || t == "d+0"
            || t.contains("liquidez alta")
        {
            return "immediate";
        }
        let days = if t.contains("dia") || t.contains("d+") {
            first_number(&t)
        } else {
            None
        };
        if let Some(n) = days {
            return if n <= 0 {
                "immediate"
            } else if n <= 30 {
                "upTo30"
            } else if n <= 90 {
                "upTo90"
            } else {
                "atMaturity"
            };
        }
        if t.contains("media") || t.contains("moderada") {
            return "upTo90";
        }
        if t.contains("baixa") {
            return "atMaturity";
        }
        return "unknown";
    }
    // Sem liquidez reconhecível: usa o vencimento contra a data-base.
    match parse_date_exact(raw_maturity.trim()) {
        Some(maturity) => {
            let days = (maturity - as_of).num_days();
            if days <= 0 {
                "immediate"
            } else if days <= 30 {
                "upTo30"
            } else if days <= 90 {
                "upTo90"
            } else {
                "atMaturity"
            }
        }
        None => "unknown",
    }
}

fn clamp_i64(v: i128) -> i64 {
    v.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

/// Retorno líquido estimado (Fase 4.4): `Some((líquido, imposto))` em
/// razões quando o regime permite estimar; `None` para `unknown` ou
/// tributável sem alíquota. Imposto só sobre ganho positivo, sem crédito
/// sobre prejuízo. Função pura conferível à mão nos testes.
fn tax_net_ratio(
    gross: f64,
    regime: &str,
    rate_bps: Option<i64>,
) -> Option<(f64, f64)> {
    if !gross.is_finite() {
        return None;
    }
    match regime {
        "exempt" => Some((gross, 0.0)),
        "taxable" => {
            let rate = rate_bps.filter(|n| *n > 0)? as f64 / 10_000.0;
            if gross > 0.0 {
                let tax = gross * rate;
                Some((gross - tax, tax))
            } else {
                Some((gross, 0.0))
            }
        }
        _ => None,
    }
}

/// Imposto estimado em centavos sobre o ganho (só ganho positivo).
fn tax_on_gain_cents(gain: i64, regime: &str, rate_bps: Option<i64>) -> Option<i64> {
    match regime {
        "exempt" => Some(0),
        "taxable" => {
            let rate = rate_bps.filter(|n| *n > 0)?;
            let tax = round_div(gain.max(0) as i128 * rate as i128, 10_000);
            Some(tax.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
        }
        _ => None,
    }
}

/// Última atualização conhecida de uma posição (Fase 4.4): avaliação mais
/// recente (data, depois `updatedAt`/`id`) com fallback para o registro
/// da posição. Campos ausentes em dado legado voltam `null`.
fn last_update_for(result: &Value, row: &Value) -> Value {
    let inv_id = s(row, "id");
    let mut best: Option<&Value> = None;
    for valuation in array(result, "investmentValuations") {
        if s(valuation, "investmentId") != inv_id {
            continue;
        }
        let better = match best {
            None => true,
            Some(current) => {
                (s(valuation, "date"), s(valuation, "updatedAt"), id(valuation))
                    > (s(current, "date"), s(current, "updatedAt"), id(current))
            }
        };
        if better {
            best = Some(valuation);
        }
    }
    let (date, source, updated_at, kind) = match best {
        Some(v) => (
            if s(v, "date").is_empty() { Value::Null } else { json!(s(v, "date")) },
            {
                let src = clean_text(s(v, "source"));
                if src.is_empty() { Value::Null } else { json!(src) }
            },
            if s(v, "updatedAt").is_empty() {
                Value::Null
            } else {
                json!(s(v, "updatedAt"))
            },
            "valuation",
        ),
        None if !s(row, "date").is_empty() || !s(row, "source").is_empty() => (
            if s(row, "date").is_empty() { Value::Null } else { json!(s(row, "date")) },
            {
                let src = clean_text(s(row, "source"));
                if src.is_empty() { Value::Null } else { json!(src) }
            },
            if s(row, "updatedAt").is_empty() {
                Value::Null
            } else {
                json!(s(row, "updatedAt"))
            },
            "position",
        ),
        None => (Value::Null, Value::Null, Value::Null, "none"),
    };
    json!({
        "date": date,
        "source": source,
        "updatedAt": updated_at,
        "kind": kind,
    })
}

fn round_div(num: i128, den: i128) -> i128 {
    if den == 0 {
        return 0;
    }
    let (num, den) = if den < 0 { (-num, -den) } else { (num, den) };
    let q = num / den;
    let r = (num % den).abs();
    if 2 * r >= den {
        q + num.signum()
    } else {
        q
    }
}

// ---------------------------------------------------------------------------
// enrich: monta `investmentAnalytics` sobre o snapshot já redigido
// ---------------------------------------------------------------------------

pub(super) fn enrich(state: &Value, result: &mut Value) -> Result<(), String> {
    let as_of_text = s(result, "asOf").to_owned();
    let as_of = parse_date_exact(&as_of_text)
        .unwrap_or_else(|| chrono::Local::now().date_naive());

    let rows: Vec<Value> = result["portfolio"]["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let investment_rows: Vec<Value> = rows
        .iter()
        .filter(|r| s(r, "kind") == "investment")
        .cloned()
        .collect();
    let perf = &result["portfolio"]["performance"];
    let portfolio_twr = perf["twr"].as_f64().filter(|v| v.is_finite());
    let portfolio_xirr = perf["xirr"].as_f64().filter(|v| v.is_finite());

    // Período da carteira: menor `start` das posições; senão a primeira
    // avaliação visível; senão o primeiro mês do histórico.
    let mut period_start: Option<NaiveDate> = None;
    for row in &investment_rows {
        if let Some(d) = parse_date_exact(s(&row["performance"], "start")) {
            period_start = Some(match period_start {
                Some(current) => current.min(d),
                None => d,
            });
        }
    }
    if period_start.is_none() {
        let visible_ids: HashSet<&str> =
            investment_rows.iter().map(|r| s(r, "id")).collect();
        period_start = array(result, "investmentValuations")
            .iter()
            .filter(|v| visible_ids.contains(s(v, "investmentId")))
            .filter_map(|v| parse_date_exact(s(v, "date")))
            .min();
    }
    if period_start.is_none() {
        period_start = result["monthlyHistory"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|h| parse_month(s(h, "month")))
            .min()
            .and_then(|(y, m)| NaiveDate::from_ymd_opt(y, m, 1));
    }

    // ---- Benchmarks (carteira + por posição) ----
    let bench_cdi = benchmark_section(state, "cdi", period_start, as_of, portfolio_twr);
    let bench_ipca = benchmark_section(state, "ipca", period_start, as_of, portfolio_twr);
    let mut position_benchmarks: Vec<Value> = Vec::new();
    for row in &investment_rows {
        let p = &row["performance"];
        let start = parse_date_exact(s(p, "start")).or_else(|| {
            array(result, "investmentValuations")
                .iter()
                .filter(|v| s(v, "investmentId") == s(row, "id"))
                .filter_map(|v| parse_date_exact(s(v, "date")))
                .min()
        });
        let twr = p["twr"].as_f64().filter(|v| v.is_finite());
        let xirr = p["xirr"].as_f64().filter(|v| v.is_finite());
        let cdi = benchmark_section(state, "cdi", start, as_of, twr);
        let ipca = benchmark_section(state, "ipca", start, as_of, twr);
        let last_update = last_update_for(result, row);
        position_benchmarks.push(json!({
            "investmentId": s(row, "id"),
            "name": if s(row, "name").is_empty() { Value::Null } else { json!(s(row, "name")) },
            "symbol": if s(row, "symbol").is_empty() { Value::Null } else { json!(s(row, "symbol")) },
            "currency": row["currency"].clone(),
            "start": start.map(|d| d.to_string()),
            "twr": twr,
            "xirr": xirr,
            "gain": p["gain"].clone(),
            "lastUpdateDate": last_update["date"].clone(),
            "lastUpdateSource": last_update["source"].clone(),
            "lastUpdateUpdatedAt": last_update["updatedAt"].clone(),
            "lastUpdate": last_update,
            "benchmarks": {"cdi": cdi, "ipca": ipca},
        }));
    }

    // Resumo das séries cadastradas (por kind+nome).
    let mut series_groups: BTreeMap<String, (String, String, Vec<SeriesPoint>)> = BTreeMap::new();
    for point in series_points(state) {
        let key = format!("{}|{}", point.kind, name_key(&point.name));
        let entry = series_groups
            .entry(key)
            .or_insert_with(|| (point.kind.clone(), point.name.clone(), Vec::new()));
        entry.2.push(point);
    }
    let series_summary: Vec<Value> = series_groups
        .values()
        .map(|(kind, name, points)| {
            let first = points.iter().min_by_key(|p| p.date);
            let last = points.iter().max_by_key(|p| p.date);
            json!({
                "kind": kind,
                "name": name,
                "points": points.len(),
                "firstDate": first.map(|p| p.date.to_string()),
                "lastDate": last.map(|p| p.date.to_string()),
                "firstValue": first.map(|p| p.value_text.trim_matches('"').to_owned()),
                "lastValue": last.map(|p| p.value_text.trim_matches('"').to_owned()),
            })
        })
        .collect();

    // ---- Retorno real ----
    let premise_bps = manual_premise_bps(state);
    let (inflation_obj, inflation_period, inflation_annual) = {
        let ipca_available = bench_ipca["available"].as_bool().unwrap_or(false);
        let days = match period_start {
            Some(start) => (as_of - start).num_days(),
            None => 0,
        };
        if ipca_available {
            let period_ratio = bench_ipca["returnRatio"].as_f64().unwrap_or(0.0);
            let annual = annualized_ratio(period_ratio, days);
            let obj = json!({
                "available": true,
                "source": "index_series",
                "reason": Value::Null,
                "annualBps": annual.map(bps_round),
                "annualRatio": annual,
                "periodRatio": period_ratio,
                "periodBps": bps_round(period_ratio),
                "premiseAnnualBps": premise_bps,
                "from": bench_ipca["from"],
                "to": bench_ipca["to"],
                "baselineDate": bench_ipca["baselineDate"],
                "baselineValue": bench_ipca["baselineValue"],
                "endDate": bench_ipca["endDate"],
                "endValue": bench_ipca["endValue"],
                "seriesName": bench_ipca["baselineName"],
            });
            (obj, Some(period_ratio), annual)
        } else if let Some(bps) = premise_bps {
            let annual = bps as f64 / 10_000.0;
            let period_ratio = if days > 0 && annual > -1.0 {
                Some((1.0 + annual).powf(days as f64 / 365.0) - 1.0)
            } else {
                None
            };
            let reason_series = bench_ipca["reason"]
                .as_str()
                .unwrap_or("Série IPCA indisponível para o período.");
            let obj = json!({
                "available": period_ratio.is_some(),
                "source": "annual_premise",
                "reason": if period_ratio.is_some() {
                    // Premissa manual supre a série: o motivo da série fica
                    // registrado para transparência do cálculo.
                    reason_series.to_owned()
                } else {
                    "Sem período de comparação para deflacionar: nenhuma avaliação de investimento visível.".to_owned()
                },
                "annualBps": bps,
                "annualRatio": annual,
                "periodRatio": period_ratio,
                "periodBps": period_ratio.map(bps_round),
                "premiseAnnualBps": bps,
                "from": period_start.map(|d| d.to_string()),
                "to": as_of.to_string(),
                "baselineDate": Value::Null,
                "baselineValue": Value::Null,
                "endDate": Value::Null,
                "endValue": Value::Null,
                "seriesName": Value::Null,
                "seriesReason": reason_series,
            });
            (obj, period_ratio, Some(annual))
        } else {
            let reason = match bench_ipca["reason"].as_str() {
                Some(series_reason) => format!(
                    "Retorno real indisponível: {series_reason} Nenhuma premissa manual de inflação (% ao ano) configurada em diagnóstico."
                ),
                None => "Retorno real indisponível: sem série IPCA utilizável nem premissa manual de inflação configurada.".into(),
            };
            let obj = json!({
                "available": false,
                "source": Value::Null,
                "reason": reason,
                "annualBps": Value::Null,
                "annualRatio": Value::Null,
                "periodRatio": Value::Null,
                "periodBps": Value::Null,
                "premiseAnnualBps": Value::Null,
                "from": period_start.map(|d| d.to_string()),
                "to": as_of.to_string(),
                "baselineDate": Value::Null,
                "baselineValue": Value::Null,
                "endDate": Value::Null,
                "endValue": Value::Null,
                "seriesName": Value::Null,
            });
            (obj, None, None)
        }
    };
    let real_twr = match (portfolio_twr, inflation_period) {
        (Some(twr), Some(inf)) => deflate_period(twr, inf),
        _ => None,
    };
    let real_xirr = match (portfolio_xirr, inflation_annual) {
        (Some(xirr), Some(inf)) => deflate_annual(xirr, inf),
        _ => None,
    };
    let inflation_available = inflation_obj["available"].as_bool().unwrap_or(false);
    let real_available = inflation_available && (real_twr.is_some() || real_xirr.is_some());
    let real_reason: Value = if real_available {
        Value::Null
    } else if !inflation_available {
        inflation_obj["reason"].clone()
    } else if portfolio_twr.is_none() && portfolio_xirr.is_none() {
        json!("Retorno nominal da carteira indisponível (TWR/XIRR sem dados suficientes): nada a deflacionar.")
    } else {
        Value::Null
    };
    let real_return = json!({
        "available": real_available,
        "reason": real_reason,
        "start": period_start.map(|d| d.to_string()),
        "end": as_of.to_string(),
        "nominal": {"twr": portfolio_twr, "xirr": portfolio_xirr},
        "twrReal": real_twr,
        "twrRealBps": real_twr.map(bps_round),
        "xirrReal": real_xirr,
        "xirrRealBps": real_xirr.map(bps_round),
        "inflation": inflation_obj,
        "premiseAnnualBps": premise_bps,
        "criterion": "Real do período = (1+TWR)/(1+IPCA do período) − 1; real anual do XIRR = (1+XIRR)/(1+IPCA anualizado) − 1. IPCA da série (nível base→fim) tem precedência sobre a premissa manual anual em bps.",
    });

    // ---- Risco: série mensal a partir de monthlyHistory + fluxos ----
    let mut history: Vec<Value> = result["monthlyHistory"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    history.sort_by(|a, b| s(a, "month").cmp(s(b, "month")));
    // Fluxos de investimento por mês (BRL dos lançamentos do snapshot).
    let mut flow_by_month: BTreeMap<String, (i128, bool)> = BTreeMap::new();
    for tx in array(result, "transactions") {
        let is_dividend = tx["dividend"] == true;
        let net_kind = match s(tx, "kind") {
            "investment_contribution" => Some(1i128),
            "investment_redemption" => Some(-1i128),
            _ => None,
        };
        let Some(sign) = net_kind else { continue };
        let _ = is_dividend;
        let month = match s(tx, "date").get(..7) {
            Some(m) => m.to_string(),
            None => continue,
        };
        let entry = flow_by_month.entry(month).or_insert((0, false));
        match tx["amountBrl"].as_i64() {
            Some(v) => entry.0 += sign * v.abs() as i128,
            None => entry.1 = true,
        }
    }
    let mut monthly_returns: Vec<Value> = Vec::new();
    let mut return_values: Vec<f64> = Vec::new();
    let mut skipped_months = 0i64;
    let mut previous_valid: Option<(&str, i64)> = None;
    for point in &history {
        let month = s(point, "month");
        let Some(value) = point["investments"].as_i64() else {
            previous_valid = None;
            continue;
        };
        let Some((prev_month, prev_value)) = previous_valid.replace((month, value)) else {
            continue;
        };
        let consecutive = matches!(
            (parse_month(prev_month), parse_month(month)),
            (Some(a), Some(b)) if months_diff(a, b) == 1
        );
        let (net_flow, flow_partial) = flow_by_month.get(month).copied().unwrap_or_default();
        if !consecutive || prev_value <= 0 || flow_partial {
            skipped_months += 1;
            continue;
        }
        let adjusted = value as i128 - net_flow;
        let ratio = adjusted as f64 / prev_value as f64 - 1.0;
        if !ratio.is_finite() || ratio <= -1.0 {
            skipped_months += 1;
            continue;
        }
        return_values.push(ratio);
        monthly_returns.push(json!({
            "month": month,
            "returnRatio": ratio,
            "returnBps": bps_round(ratio),
            "valueBrl": value,
            "netFlowBrl": clamp_i64(net_flow),
        }));
    }
    let risk = {
        let observations = return_values.len();
        match risk_stats(&return_values) {
            Some((vol, max_dd, peak_idx, trough_idx)) => {
                // peak_idx/trough_idx são índices de retorno; o mês do
                // retorno i é o fim do mês i (o pico inicial é o mês base).
                let peak_month = if peak_idx == 0 && max_dd == 0.0 {
                    monthly_returns
                        .first()
                        .map(|r| format!("antes de {}", s(r, "month")))
                } else {
                    monthly_returns.get(peak_idx).map(|r| s(r, "month").to_string())
                };
                let trough_month = monthly_returns
                    .get(trough_idx)
                    .map(|r| s(r, "month").to_string());
                json!({
                    "available": true,
                    "reason": Value::Null,
                    "minObservations": MIN_MONTHLY_RETURNS,
                    "observations": observations,
                    "skippedMonths": skipped_months,
                    "annualizedVolatility": vol,
                    "annualizedVolatilityBps": bps_round(vol),
                    "maxDrawdown": max_dd,
                    "maxDrawdownBps": bps_round(max_dd),
                    "peakMonth": peak_month,
                    "troughMonth": trough_month,
                    "from": monthly_returns.first().map(|r| s(r, "month").to_string()),
                    "to": monthly_returns.last().map(|r| s(r, "month").to_string()),
                    "monthlyReturns": monthly_returns,
                    "criterion": "Volatilidade anualizada = desvio-padrão amostral dos retornos mensais × √12; drawdown máximo = maior queda pico→vale da série acumulada. Retornos mensais ajustados pelos fluxos de investimento do mês (tratados como de fim de mês).",
                })
            }
            None => json!({
                "available": false,
                "reason": format!("Série mensal insuficiente: são necessárias ao menos {MIN_MONTHLY_RETURNS} observações mensais consecutivas (atual: {observations}). Volatilidade e drawdown não são estimados com poucos meses."),
                "minObservations": MIN_MONTHLY_RETURNS,
                "observations": observations,
                "skippedMonths": skipped_months,
                "annualizedVolatility": Value::Null,
                "annualizedVolatilityBps": Value::Null,
                "maxDrawdown": Value::Null,
                "maxDrawdownBps": Value::Null,
                "peakMonth": Value::Null,
                "troughMonth": Value::Null,
                "from": monthly_returns.first().map(|r| s(r, "month").to_string()),
                "to": monthly_returns.last().map(|r| s(r, "month").to_string()),
                "monthlyReturns": monthly_returns,
                "criterion": "Volatilidade anualizada = desvio-padrão amostral dos retornos mensais × √12; drawdown máximo = maior queda pico→vale da série acumulada. Exige mínimo documentado de observações mensais.",
            }),
        }
    };

    // ---- Concentração ----
    let thresholds = diagnosis::investment_thresholds(state);
    let hhi_good = thresholds["hhiGoodBps"].as_i64().unwrap_or(2500);
    let hhi_attention = thresholds["hhiAttentionBps"].as_i64().unwrap_or(5000);
    let top1_good = thresholds["top1GoodBps"].as_i64().unwrap_or(3000);
    let top1_attention = thresholds["top1AttentionBps"].as_i64().unwrap_or(6000);
    let top3_good = thresholds["top3GoodBps"].as_i64().unwrap_or(6000);
    let top3_attention = thresholds["top3AttentionBps"].as_i64().unwrap_or(8000);

    let mut total_brl: i128 = 0;
    let mut excluded_without_quote = 0i64;
    let mut known_groups: Vec<(Value, i64)> = Vec::new(); // (row, brl)
    for row in &investment_rows {
        match row["brl"].as_i64() {
            Some(v) if v > 0 => {
                total_brl += v as i128;
                known_groups.push((row.clone(), v));
            }
            Some(_) => {}
            None => excluded_without_quote += 1,
        }
    }
    let concentration_dimension = |dimension: &str,
                                   label: &str,
                                   key_of: &dyn Fn(&Value) -> String,
                                   alerts: &mut Vec<Value>|
     -> Value {
        let mut groups_map: BTreeMap<String, (i128, i64)> = BTreeMap::new();
        let mut missing_brl: i128 = 0;
        for (row, brl) in &known_groups {
            let key = key_of(row);
            if key == "Não informado" || key == "Sem classe informada" {
                missing_brl += *brl as i128;
            }
            let entry = groups_map.entry(key).or_insert((0, 0));
            entry.0 += *brl as i128;
            entry.1 += 1;
        }
        if total_brl <= 0 || groups_map.is_empty() {
            return json!({
                "dimension": dimension,
                "label": label,
                "available": false,
                "reason": "Nenhum investimento com valor positivo em BRL na visão do perfil.",
                "status": "no_data",
                "hhiBps": Value::Null,
                "top1Bps": Value::Null,
                "top1Key": Value::Null,
                "top3Bps": Value::Null,
                "top3Keys": [],
                "groups": [],
                "missingKeyBrl": clamp_i64(missing_brl),
                "thresholds": thresholds.clone(),
            });
        }
        let mut sorted: Vec<(String, i128, i64)> = groups_map
            .into_iter()
            .map(|(k, (amt, count))| (k, amt, count))
            .collect();
        sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let amounts: Vec<i128> = sorted.iter().map(|g| g.1).collect();
        let (hhi, top1_bps, top3_bps) = hhi_top(&amounts);
        let hhi_status = status_lower_better(hhi, hhi_good, hhi_attention);
        let top1_status = status_lower_better(top1_bps, top1_good, top1_attention);
        let top3_status = status_lower_better(top3_bps, top3_good, top3_attention);
        let status = [hhi_status, top1_status, top3_status]
            .iter()
            .max_by_key(|st| status_rank(st))
            .copied()
            .unwrap_or("no_data")
            .to_owned();
        let mut check = |metric: &str,
                         value: i64,
                         good: i64,
                         attention: i64,
                         top_key: Option<String>| {
            let severity = if value > attention {
                Some("critical")
            } else if value > good {
                Some("warning")
            } else {
                None
            };
            if let Some(severity) = severity {
                let threshold = if severity == "critical" { attention } else { good };
                let metric_label = match metric {
                    "hhi" => "HHI",
                    "top1" => "Top 1",
                    _ => "Top 3",
                };
                let message = match metric {
                    "hhi" => format!(
                        "Concentração ({label}): HHI de {value} acima do limiar de {} ({threshold}).",
                        if severity == "critical" { "atenção" } else { "bom" }
                    ),
                    _ => format!(
                        "Concentração ({label}): {metric_label} de {:.1}%{} acima do limiar de {} ({:.1}%).",
                        value as f64 / 100.0,
                        top_key.as_ref().map(|k| format!(" ({k})")).unwrap_or_default(),
                        if severity == "critical" { "atenção" } else { "bom" },
                        threshold as f64 / 100.0,
                    ),
                };
                alerts.push(json!({
                    "id": format!("concentration:{dimension}:{metric}"),
                    "dimension": dimension,
                    "metric": metric,
                    "severity": severity,
                    "valueBps": value,
                    "thresholdBps": threshold,
                    "key": top_key,
                    "message": message,
                }));
            }
        };
        let top1_key = sorted.first().map(|g| g.0.clone());
        let top3_keys: Vec<String> = sorted.iter().take(3).map(|g| g.0.clone()).collect();
        check("hhi", hhi, hhi_good, hhi_attention, None);
        check("top1", top1_bps, top1_good, top1_attention, top1_key.clone());
        check(
            "top3",
            top3_bps,
            top3_good,
            top3_attention,
            Some(top3_keys.join(", ")),
        );
        let total_f = total_brl as f64;
        let groups: Vec<Value> = sorted
            .iter()
            .map(|(key, amt, count)| {
                let share_bps = ((*amt as f64 / total_f) * 10_000.0).round() as i64;
                json!({
                    "key": key,
                    "amountBrl": clamp_i64(*amt),
                    "shareBps": share_bps,
                    "count": count,
                })
            })
            .collect();
        let top_note = match (&top1_key, sorted.first()) {
            (Some(k), Some(g)) => format!(
                "Maior concentração em {k}: {:.1}% da carteira em BRL.",
                g.1 as f64 / total_f * 100.0
            ),
            _ => String::new(),
        };
        json!({
            "dimension": dimension,
            "label": label,
            "available": true,
            "reason": Value::Null,
            "status": status,
            "hhiBps": hhi,
            "top1Bps": top1_bps,
            "top1Key": top1_key,
            "top3Bps": top3_bps,
            "top3Keys": top3_keys,
            "groups": groups,
            "missingKeyBrl": clamp_i64(missing_brl),
            "thresholds": thresholds.clone(),
            "explanation": top_note,
        })
    };
    let mut concentration_alerts: Vec<Value> = Vec::new();
    let dim_issuer = concentration_dimension("issuer", "Emissor", &|row: &Value| {
        let issuer = s(row, "issuer").trim();
        if !issuer.is_empty() {
            issuer.to_owned()
        } else {
            "Não informado".into()
        }
    }, &mut concentration_alerts);
    let dim_custodian =
        concentration_dimension("custodian", "Custodiante", &|row: &Value| {
            let custodian = s(row, "custodian").trim();
            if !custodian.is_empty() {
                custodian.to_owned()
            } else {
                "Não informado".into()
            }
        }, &mut concentration_alerts);
    let dim_class =
        concentration_dimension("assetClass", "Classe", &|row: &Value| {
            let class = s(row, "assetClass").trim();
            if !class.is_empty() {
                class.to_owned()
            } else {
                "Sem classe informada".into()
            }
        }, &mut concentration_alerts);
    let dim_currency =
        concentration_dimension("currency", "Moeda", &|row: &Value| {
            let currency = s(row, "currency").trim();
            if !currency.is_empty() {
                currency.to_uppercase()
            } else {
                "BRL".into()
            }
        }, &mut concentration_alerts);
    // Fase 4.5: geografia econômica declarada da posição (legado sem o
    // campo cai no grupo explícito "Não informado", via effective_geography).
    let dim_geography =
        concentration_dimension("geography", "Geografia", &|row: &Value| {
            portfolio::effective_geography(row)
        }, &mut concentration_alerts);
    // Ordena alertas: críticos primeiro, depois id.
    concentration_alerts.sort_by(|a, b| {
        let rank = |v: &Value| if s(v, "severity") == "critical" { 0 } else { 1 };
        rank(a).cmp(&rank(b)).then_with(|| s(a, "id").cmp(s(b, "id")))
    });
    let concentration_available = known_groups.iter().any(|(_, v)| *v > 0);
    let concentration = json!({
        "available": concentration_available,
        "reason": if concentration_available {
            Value::Null
        } else {
            json!("Nenhum investimento com valor positivo em BRL na visão do perfil: concentração indisponível.")
        },
        "totalBrl": clamp_i64(total_brl),
        "partial": excluded_without_quote > 0,
        "excludedWithoutQuote": excluded_without_quote,
        "thresholds": thresholds.clone(),
        "dimensions": {
            "issuer": dim_issuer,
            "custodian": dim_custodian,
            "assetClass": dim_class,
            "currency": dim_currency,
            "geography": dim_geography,
        },
        "alerts": concentration_alerts,
        "criterion": "HHI = soma dos quadrados das participações × 10000 (0–10000). Limiares: HHI dos limiares do diagnóstico (diversificação); top 1/top 3 de concentrationTop1/Top3 em diagnosisSettings. Acima do limiar bom = atenção; acima do de atenção = crítico.",
    });

    // ---- Liquidez ----
    let bucket_labels: [(&str, &str); 5] = [
        ("immediate", "Imediata"),
        ("upTo30", "Até 30 dias"),
        ("upTo90", "Até 90 dias"),
        ("atMaturity", "No vencimento"),
        ("unknown", "Sem classificação"),
    ];
    let mut bucket_amounts: BTreeMap<&str, i128> = bucket_labels
        .iter()
        .map(|(k, _)| (*k, 0))
        .collect();
    let mut bucket_counts: BTreeMap<&str, i64> = bucket_labels
        .iter()
        .map(|(k, _)| (*k, 0))
        .collect();
    let mut liquidity_partial = false;
    let mut liquidity_known_positions = 0i64;
    for row in &investment_rows {
        match row["brl"].as_i64() {
            Some(v) if v >= 0 => {
                let bucket =
                    liquidity_bucket(s(row, "liquidity"), s(row, "maturity"), as_of);
                *bucket_amounts.entry(bucket).or_default() += v as i128;
                *bucket_counts.entry(bucket).or_default() += 1;
                liquidity_known_positions += 1;
            }
            Some(_) => {}
            None => liquidity_partial = true,
        }
    }
    let classified_brl: i128 = bucket_amounts
        .iter()
        .filter(|(k, _)| **k != "unknown")
        .map(|(_, v)| *v)
        .sum();
    let cash_brl: i128 = rows
        .iter()
        .filter(|r| s(r, "kind") == "account")
        .filter_map(|r| r["brl"].as_i64())
        .filter(|v| *v > 0)
        .map(|v| v as i128)
        .sum();
    let liquidity = {
        let mut buckets = Map::new();
        for (key, label) in bucket_labels {
            buckets.insert(
                key.into(),
                json!({
                    "label": label,
                    "amountBrl": clamp_i64(bucket_amounts.get(key).copied().unwrap_or(0)),
                    "count": bucket_counts.get(key).copied().unwrap_or(0),
                }),
            );
        }
        let available = liquidity_known_positions > 0;
        json!({
            "available": available,
            "reason": if available {
                Value::Null
            } else if investment_rows.is_empty() {
                json!("Nenhum investimento visível: liquidez indisponível.")
            } else {
                json!("Nenhum investimento com valor em BRL: liquidez indisponível (posições sem cotação não foram presumidas).")
            },
            "asOf": as_of.to_string(),
            "buckets": Value::Object(buckets),
            "classifiedBrl": clamp_i64(classified_brl),
            "immediateBrl": clamp_i64(bucket_amounts.get("immediate").copied().unwrap_or(0)),
            "liquidTotalBrl": clamp_i64(classified_brl),
            "unknownBrl": clamp_i64(bucket_amounts.get("unknown").copied().unwrap_or(0)),
            "unknownCount": bucket_counts.get("unknown").copied().unwrap_or(0),
            "partial": liquidity_partial,
            "excludedWithoutQuote": investment_rows
                .iter()
                .filter(|r| r["brl"].is_null())
                .count() as i64,
            "cashBrl": clamp_i64(cash_brl),
            "totalInvestmentsBrl": clamp_i64(total_brl),
            "criterion": "Classificação documentada no módulo: liquidez diária/imediata/d+0 → imediata; d+N/“N dias” 1–30 → até 30 dias; 31–90 ou média/moderada → até 90 dias; vencimento/carência/bloqueada/baixa ou >90 → no vencimento; sem liquidez reconhecível usa o vencimento contra a data-base; sem ambos → “Sem classificação”, fora do total classificado. Caixa positivo é apenas informativo (cashBrl).",
        })
    };

    // ---- Calendário de vencimentos (24 meses + depois) ----
    let start_month = (as_of.year(), as_of.month());
    let mut calendar_map: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut calendar_keys: Vec<String> = Vec::new();
    for offset in 0..24 {
        let key = add_months_key(start_month, offset);
        calendar_keys.push(key.clone());
        calendar_map.insert(key, Vec::new());
    }
    calendar_keys.push("after".into());
    calendar_map.insert("after".into(), Vec::new());
    let start_month_key = add_months_key(start_month, 0);
    let calendar_key_set: HashSet<String> = calendar_keys.iter().cloned().collect();
    let classify_month = |date: NaiveDate| -> String {
        let key = month_key(date);
        if key < start_month_key {
            start_month_key.clone()
        } else if calendar_key_set.contains(&key) {
            key
        } else {
            "after".into()
        }
    };
    let mut calendar_partial = false;
    let mut push_item = |bucket: String, item: Value, partial: bool| {
        if partial {
            calendar_partial = true;
        }
        calendar_map.entry(bucket).or_default().push(item);
    };
    for row in &investment_rows {
        let Some(due) = parse_date_exact(s(row, "maturity")) else {
            continue;
        };
        let amount_brl = row["brl"].as_i64().filter(|v| *v >= 0);
        let bucket = classify_month(due);
        let title = if !s(row, "name").is_empty() {
            s(row, "name").to_owned()
        } else if !s(row, "symbol").is_empty() {
            s(row, "symbol").to_owned()
        } else {
            "Investimento".into()
        };
        push_item(
            bucket,
            json!({
                "kind": "investment_maturity",
                "date": due.to_string(),
                "title": title,
                "investmentId": s(row, "id"),
                "amountCents": row["amount"].as_i64(),
                "amountBrl": amount_brl,
                "currency": row["currency"].as_str().unwrap_or("BRL"),
                "partial": amount_brl.is_none(),
                "overdue": due < as_of,
            }),
            amount_brl.is_none(),
        );
    }
    for row in &rows {
        if s(row, "kind") != "liability" || row["excludedFromTotals"] == true {
            continue;
        }
        let Some(due) = parse_date_exact(s(row, "dueDate")) else {
            continue;
        };
        let amount_brl = row["brl"].as_i64().map(|v| v.abs());
        let bucket = classify_month(due);
        push_item(
            bucket,
            json!({
                "kind": "liability",
                "date": due.to_string(),
                "title": if s(row, "name").is_empty() { "Dívida" } else { s(row, "name") },
                "amountCents": row["amount"].as_i64().map(|v| v.abs()),
                "amountBrl": amount_brl,
                "currency": row["currency"].as_str().unwrap_or("BRL"),
                "partial": amount_brl.is_none(),
                "overdue": due < as_of,
            }),
            amount_brl.is_none(),
        );
    }
    for account in array(result, "accounts") {
        if s(account, "type") != "loan" {
            continue;
        }
        let currency = account["currency"].as_str().unwrap_or("BRL").to_owned();
        let title = if s(account, "name").is_empty() {
            "Financiamento/empréstimo".to_owned()
        } else {
            s(account, "name").to_owned()
        };
        for installment in account["loanSchedule"].as_array().cloned().unwrap_or_default() {
            let due_text = s(&installment, "dueDate").to_owned();
            let Some(due) = parse_date_exact(&due_text) else {
                continue;
            };
            let amount = installment["amount"].as_i64().unwrap_or(0);
            // Parcelas já vencidas são presumidas pagas (regime do app para
            // contas loan): só parcelas futuras entram no calendário.
            if amount <= 0 || due < as_of {
                continue;
            }
            let amount_brl = portfolio::convert_amount(state, &currency, &due_text, amount)
                .ok()
                .flatten();
            let bucket = classify_month(due);
            push_item(
                bucket,
                json!({
                    "kind": "loan_installment",
                    "date": due_text,
                    "title": title.clone(),
                    "accountId": s(account, "id"),
                    "installmentNumber": installment["number"].clone(),
                    "amountCents": amount,
                    "amountBrl": amount_brl,
                    "currency": currency.clone(),
                    "partial": amount_brl.is_none() && currency != "BRL",
                    "overdue": due < as_of,
                }),
                amount_brl.is_none() && currency != "BRL",
            );
        }
    }
    let mut calendar_months: Vec<Value> = Vec::new();
    let mut calendar_totals = json!({
        "investmentMaturitiesBrl": 0i64,
        "liabilitiesBrl": 0i64,
        "loanInstallmentsBrl": 0i64,
        "totalBrl": 0i64,
        "items": 0i64,
    });
    let add_total = |totals: &mut Value, field: &str, amount: i128| {
        let current = totals[field].as_i64().unwrap_or(0) as i128 + amount;
        totals[field] = json!(clamp_i64(current));
    };
    for key in &calendar_keys {
        let mut items = calendar_map.remove(key).unwrap_or_default();
        items.sort_by(|a, b| {
            s(a, "date")
                .cmp(s(b, "date"))
                .then_with(|| s(a, "kind").cmp(s(b, "kind")))
                .then_with(|| s(a, "title").cmp(s(b, "title")))
        });
        let (mut inv_sum, mut liab_sum, mut loan_sum): (i128, i128, i128) = (0, 0, 0);
        let mut has_partial = false;
        for item in &items {
            if item["partial"] == true {
                has_partial = true;
            }
            let Some(brl) = item["amountBrl"].as_i64() else {
                continue;
            };
            match s(item, "kind") {
                "investment_maturity" => inv_sum += brl.max(0) as i128,
                "liability" => liab_sum += brl.max(0) as i128,
                "loan_installment" => loan_sum += brl.max(0) as i128,
                _ => {}
            }
        }
        let total = inv_sum + liab_sum + loan_sum;
        add_total(&mut calendar_totals, "investmentMaturitiesBrl", inv_sum);
        add_total(&mut calendar_totals, "liabilitiesBrl", liab_sum);
        add_total(&mut calendar_totals, "loanInstallmentsBrl", loan_sum);
        add_total(&mut calendar_totals, "totalBrl", total);
        let count_now = calendar_totals["items"].as_i64().unwrap_or(0) + items.len() as i64;
        calendar_totals["items"] = json!(count_now);
        calendar_months.push(json!({
            "month": key.clone(),
            "label": if key == "after" { "Depois dos próximos 24 meses".to_owned() } else { key.clone() },
            "investmentMaturitiesBrl": clamp_i64(inv_sum),
            "liabilitiesBrl": clamp_i64(liab_sum),
            "loanInstallmentsBrl": clamp_i64(loan_sum),
            "totalBrl": clamp_i64(total),
            "partial": has_partial,
            "count": items.len() as i64,
            "items": items,
        }));
    }
    let calendar = json!({
        "available": true,
        "reason": Value::Null,
        "asOf": as_of.to_string(),
        "startMonth": start_month_key,
        "monthsCount": 24,
        "partial": calendar_partial,
        "totals": calendar_totals,
        "months": calendar_months,
        "criterion": "24 meses a partir do mês corrente (posições/dívidas vencidas caem no mês corrente como overdue; parcelas de loan já vencidas são presumidas pagas e ficam fora) + balde “depois”. Fontes: maturity das posições (valor atual em BRL), dueDate de dívidas (passivo manual vinculado a financiamento fora, sem duplicar) e parcelas futuras de contas loan pelo cronograma. Faturas e despesas planejadas ficam em upcomingBills.",
    });

    // ---- Proventos recebidos ----
    let investments_by_id: HashMap<&str, &Value> = array(result, "investments")
        .iter()
        .map(|inv| (s(inv, "id"), inv))
        .collect();
    let latest_valuation: HashMap<&str, &Value> = {
        let mut map: HashMap<&str, &Value> = HashMap::new();
        for valuation in array(result, "investmentValuations") {
            let inv_id = s(valuation, "investmentId");
            let current = map.get(inv_id);
            if current
                .map(|c| s(valuation, "date") >= s(c, "date"))
                .unwrap_or(true)
            {
                map.insert(inv_id, valuation);
            }
        }
        map
    };
    let parse_decimal_f64 = |v: &Value| -> Option<f64> {
        match v {
            Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
            Value::String(text) => text
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite()),
            _ => None,
        }
    };
    #[derive(Default)]
    struct IncomeAgg {
        total_brl: i128,
        count: i64,
        excluded: i64,
        first: Option<String>,
        last: Option<String>,
    }
    let mut by_investment_map: BTreeMap<String, IncomeAgg> = BTreeMap::new();
    let mut by_month_map: BTreeMap<String, IncomeAgg> = BTreeMap::new();
    let mut by_year_map: BTreeMap<String, IncomeAgg> = BTreeMap::new();
    let mut income_total: i128 = 0;
    let mut income_count = 0i64;
    let mut income_excluded = 0i64;
    let mut dividend_tx_count = 0i64;
    for tx in array(result, "transactions") {
        if tx["dividend"] != true || s(tx, "status") == "cancelled" {
            continue;
        }
        dividend_tx_count += 1;
        let inv_id = s(tx, "investmentId").to_string();
        let date_text = s(tx, "date").to_string();
        let amount_brl = tx["amountBrl"].as_i64();
        let apply = |agg: &mut IncomeAgg| {
            agg.count += 1;
            match amount_brl {
                Some(v) => {
                    agg.total_brl += v.max(0) as i128;
                    if agg.first.as_deref().map(|f| date_text.as_str() < f).unwrap_or(true) {
                        agg.first = Some(date_text.clone());
                    }
                    if agg.last.as_deref().map(|l| date_text.as_str() > l).unwrap_or(true) {
                        agg.last = Some(date_text.clone());
                    }
                }
                None => agg.excluded += 1,
            }
        };
        apply(by_investment_map.entry(inv_id.clone()).or_default());
        if date_text.len() >= 7 {
            apply(by_month_map.entry(date_text[..7].to_string()).or_default());
        }
        if date_text.len() >= 4 {
            apply(by_year_map.entry(date_text[..4].to_string()).or_default());
        }
        income_count += 1;
        match amount_brl {
            Some(v) => income_total += v.max(0) as i128,
            None => income_excluded += 1,
        }
    }
    let by_investment: Vec<Value> = by_investment_map
        .iter()
        .map(|(inv_id, agg)| {
            let inv = investments_by_id.get(inv_id.as_str()).copied();
            let name = inv.map(|v| s(v, "name")).unwrap_or("");
            let symbol = inv.map(|v| s(v, "symbol")).unwrap_or("");
            let currency = inv
                .map(|v| {
                    let c = s(v, "currency");
                    if c.is_empty() { "BRL".to_owned() } else { c.to_uppercase() }
                })
                .unwrap_or_else(|| "BRL".into());
            // Custo conhecido: quantidade × custo médio atuais (registro ou
            // última avaliação), convertidos pela cotação da data-base.
            let quantity = inv
                .and_then(|v| parse_decimal_f64(&v["quantity"]))
                .or_else(|| {
                    latest_valuation
                        .get(inv_id.as_str())
                        .and_then(|v| parse_decimal_f64(&v["quantity"]))
                });
            let average_cost = inv
                .and_then(|v| parse_decimal_f64(&v["averageCost"]))
                .or_else(|| match inv {
                    Some(_) => latest_valuation
                        .get(inv_id.as_str())
                        .and_then(|v| parse_decimal_f64(&v["averageCost"])),
                    None => None,
                });
            let (cost_brl, yield_bps, yield_reason): (Option<i64>, Option<i64>, Value) =
                match (quantity, average_cost) {
                    (Some(q), Some(ac)) if q > 0.0 && ac > 0.0 => {
                        let cost_cents_f = q * ac * 100.0;
                        if !cost_cents_f.is_finite() || cost_cents_f > 9_007_199_254_740_991.0 {
                            (None, None, json!("Custo médio × quantidade excede o limite calculável."))
                        } else {
                            let cost_cents = cost_cents_f.round() as i64;
                            match portfolio::convert_amount(
                                state,
                                &currency,
                                &as_of_text,
                                cost_cents,
                            )
                            .ok()
                            .flatten()
                            {
                                Some(cost) if cost > 0 => {
                                    let y = round_div(
                                        agg.total_brl.saturating_mul(10_000),
                                        cost as i128,
                                    );
                                    (
                                        Some(cost),
                                        Some(clamp_i64(y)),
                                        Value::Null,
                                    )
                                }
                                Some(_) => (
                                    None,
                                    None,
                                    json!("Custo conhecido é zero: yield sobre custo indisponível."),
                                ),
                                None => (
                                    None,
                                    None,
                                    json!("Sem cotação BRL da moeda do investimento na data-base: custo em BRL indisponível."),
                                ),
                            }
                        }
                    }
                    _ => (
                        None,
                        None,
                        json!("Custo médio/quantidade atuais não informados: nenhum custo foi presumido."),
                    ),
                };
            json!({
                "investmentId": inv_id.clone(),
                "name": if name.is_empty() { Value::Null } else { json!(name) },
                "symbol": if symbol.is_empty() { Value::Null } else { json!(symbol) },
                "currency": currency,
                "totalBrl": clamp_i64(agg.total_brl),
                "count": agg.count,
                "excludedWithoutQuote": agg.excluded,
                "firstDate": agg.first.clone(),
                "lastDate": agg.last.clone(),
                "costBrl": cost_brl,
                "yieldOnCostBps": yield_bps,
                "yieldReason": yield_reason,
            })
        })
        .collect();
    let mut by_investment_sorted = by_investment;
    by_investment_sorted.sort_by(|a, b| {
        b["totalBrl"]
            .as_i64()
            .unwrap_or(0)
            .cmp(&a["totalBrl"].as_i64().unwrap_or(0))
            .then_with(|| s(a, "investmentId").cmp(s(b, "investmentId")))
    });
    let agg_rows = |map: &BTreeMap<String, IncomeAgg>, key_name: &str| -> Vec<Value> {
        map.iter()
            .map(|(k, agg)| {
                json!({
                    key_name: k.clone(),
                    "totalBrl": clamp_i64(agg.total_brl),
                    "count": agg.count,
                    "excludedWithoutQuote": agg.excluded,
                })
            })
            .collect()
    };
    let income = if dividend_tx_count == 0 {
        json!({
            "available": false,
            "reason": "Nenhum provento recebido registrado (lançamento com dividend=true) na visão do perfil: nenhum rendimento foi presumido.",
            "totalBrl": Value::Null,
            "count": 0,
            "partial": false,
            "excludedWithoutQuote": 0,
            "byInvestment": [],
            "byMonth": [],
            "byYear": [],
            "criterion": "Somente lançamentos existentes marcados dividend=true (motor de transferências). Yield sobre custo = proventos acumulados ÷ (custo médio × quantidade atuais conhecidos, em BRL pela cotação da data-base); não é yield anual.",
        })
    } else {
        json!({
            "available": true,
            "reason": Value::Null,
            "totalBrl": clamp_i64(income_total),
            "count": income_count,
            "partial": income_excluded > 0,
            "excludedWithoutQuote": income_excluded,
            "byInvestment": by_investment_sorted,
            "byMonth": agg_rows(&by_month_map, "month"),
            "byYear": agg_rows(&by_year_map, "year"),
            "criterion": "Somente lançamentos existentes marcados dividend=true (motor de transferências). Yield sobre custo = proventos acumulados ÷ (custo médio × quantidade atuais conhecidos, em BRL pela cotação da data-base); não é yield anual.",
        })
    };

    // ---- Tributação: rentabilidade líquida ESTIMADA (Fase 4.4) ----
    let taxation_criterion = "Estimativa simplificada (não é cálculo fiscal nem valor garantido): imposto estimado somente sobre ganho positivo (ganho × alíquota de referência, arredondado ao centavo), sem crédito sobre prejuízo; retorno líquido = bruto × (1 − alíquota) quando o bruto é positivo. Ignora come-cotas, carência, taxas, eventos e a legislação vigente. Regime unknown (ou tributável sem alíquota) deixa o líquido indisponível com alerta — nunca se presume isenção.";
    let mut tax_positions: Vec<Value> = Vec::new();
    let mut tax_warnings: Vec<Value> = Vec::new();
    let mut count_exempt = 0i64;
    let mut count_taxable_rate = 0i64;
    let mut count_taxable_no_rate = 0i64;
    let mut count_unknown = 0i64;
    let mut sum_gross_gain: i128 = 0;
    let mut sum_estimated_tax: i128 = 0;
    let mut sum_net_gain: i128 = 0;
    let mut all_gains_known = !investment_rows.is_empty();
    let mut all_regimes_computable = !investment_rows.is_empty();
    let mut single_regime_rate: Option<(String, Option<i64>)> = None;
    let mut mixed_regimes = false;
    for row in &investment_rows {
        let regime = portfolio::effective_tax_regime(row).to_owned();
        let rate = portfolio::effective_tax_rate_bps(row);
        match regime.as_str() {
            "exempt" => count_exempt += 1,
            "taxable" if rate.is_some() => count_taxable_rate += 1,
            "taxable" => count_taxable_no_rate += 1,
            _ => count_unknown += 1,
        }
        let regime_key = (regime.clone(), rate);
        match &single_regime_rate {
            None => single_regime_rate = Some(regime_key),
            Some(current) if *current != regime_key => mixed_regimes = true,
            _ => {}
        }
        let p = &row["performance"];
        let gross_twr = p["twr"].as_f64().filter(|v| v.is_finite());
        let gross_xirr = p["xirr"].as_f64().filter(|v| v.is_finite());
        let gross_gain = p["gain"].as_i64();
        let (net_twr, net_twr_tax) = match gross_twr.and_then(|g| tax_net_ratio(g, &regime, rate)) {
            Some((net, tax)) => (Some(net), Some(tax)),
            None => (None, None),
        };
        let (net_xirr, net_xirr_tax) =
            match gross_xirr.and_then(|g| tax_net_ratio(g, &regime, rate)) {
                Some((net, tax)) => (Some(net), Some(tax)),
                None => (None, None),
            };
        let estimated_tax = gross_gain.and_then(|g| tax_on_gain_cents(g, &regime, rate));
        let net_gain = match (gross_gain, estimated_tax) {
            (Some(g), Some(t)) => Some(g.saturating_sub(t)),
            _ => None,
        };
        let regime_computable = regime == "exempt" || (regime == "taxable" && rate.is_some());
        if !regime_computable {
            all_regimes_computable = false;
        }
        match (gross_gain, estimated_tax, net_gain) {
            (Some(g), Some(t), Some(n)) => {
                sum_gross_gain += g as i128;
                sum_estimated_tax += t as i128;
                sum_net_gain += n as i128;
            }
            _ => all_gains_known = false,
        }
        let (available, reason) = if gross_twr.is_none() && gross_gain.is_none() && gross_xirr.is_none() {
            (
                false,
                "Retorno bruto da posição indisponível (histórico/câmbio insuficientes): nada a estimar líquido.".to_owned(),
            )
        } else if regime == "unknown" {
            (
                false,
                "Tributação desconhecida para esta posição: rentabilidade líquida não estimada (nenhum regime foi presumido).".to_owned(),
            )
        } else if regime == "taxable" && rate.is_none() {
            (
                false,
                "Investimento tributável sem alíquota de referência (taxRateBps): rentabilidade líquida não estimada.".to_owned(),
            )
        } else {
            (true, String::new())
        };
        if !available && !reason.is_empty() {
            tax_warnings.push(json!({
                "investmentId": s(row, "id"),
                "name": if s(row, "name").is_empty() { Value::Null } else { json!(s(row, "name")) },
                "symbol": if s(row, "symbol").is_empty() { Value::Null } else { json!(s(row, "symbol")) },
                "taxRegime": regime.clone(),
                "message": reason.clone(),
            }));
        }
        let last_update = last_update_for(result, row);
        let tax_notes = {
            let notes = clean_text(s(row, "taxationNotes"));
            if notes.is_empty() { Value::Null } else { json!(notes) }
        };
        tax_positions.push(json!({
            "investmentId": s(row, "id"),
            "name": if s(row, "name").is_empty() { Value::Null } else { json!(s(row, "name")) },
            "symbol": if s(row, "symbol").is_empty() { Value::Null } else { json!(s(row, "symbol")) },
            "currency": row["currency"].clone(),
            "taxRegime": regime.clone(),
            "taxRateBps": rate.map(|n| json!(n)).unwrap_or(Value::Null),
            "taxationNotes": tax_notes,
            "geography": portfolio::effective_geography(row),
            "grossTwr": gross_twr,
            "grossTwrBps": gross_twr.map(bps_round),
            "grossXirr": gross_xirr,
            "grossXirrBps": gross_xirr.map(bps_round),
            "grossGainCents": gross_gain,
            "estimatedTaxCents": estimated_tax,
            "estimatedTaxRatio": net_twr_tax,
            "estimatedTaxXirrRatio": net_xirr_tax,
            "netTwr": net_twr,
            "netTwrBps": net_twr.map(bps_round),
            "netXirr": net_xirr,
            "netXirrBps": net_xirr.map(bps_round),
            "netGainCents": net_gain,
            "isEstimate": true,
            "available": available,
            "reason": if reason.is_empty() { Value::Null } else { json!(reason) },
            "lastUpdateDate": last_update["date"].clone(),
            "lastUpdateSource": last_update["source"].clone(),
            "lastUpdateUpdatedAt": last_update["updatedAt"].clone(),
            "lastUpdate": last_update,
        }));
    }
    let portfolio_net = |gross: Option<f64>| -> (Option<f64>, Option<f64>) {
        if !all_regimes_computable || mixed_regimes {
            return (None, None);
        }
        match (gross, &single_regime_rate) {
            (Some(g), Some((regime, rate))) => match tax_net_ratio(g, regime, *rate) {
                Some((net, tax)) => (Some(net), Some(tax)),
                None => (None, None),
            },
            _ => (None, None),
        }
    };
    let (port_net_twr, port_tax_twr) = portfolio_net(portfolio_twr);
    let (port_net_xirr, port_tax_xirr) = portfolio_net(portfolio_xirr);
    let portfolio_gain = perf["gain"].as_i64();
    let (port_est_tax, port_net_gain) = if all_regimes_computable && all_gains_known {
        (
            Some(clamp_i64(sum_estimated_tax)),
            Some(clamp_i64(sum_net_gain)),
        )
    } else {
        (None, None)
    };
    let taxation_any_available = tax_positions
        .iter()
        .any(|p| p["available"] == true);
    let taxation_portfolio_reason: Value = if investment_rows.is_empty() {
        json!("Nenhum investimento visível: rentabilidade líquida indisponível.")
    } else if !all_regimes_computable {
        json!(format!(
            "Rentabilidade líquida consolidada não estimada: há posição(ões) com tributação desconhecida ou sem alíquota ({} desconhecida(s), {} tributável(is) sem alíquota). Veja o aviso por posição — nenhum regime foi presumido.",
            count_unknown, count_taxable_no_rate
        ))
    } else if mixed_regimes {
        json!("Regimes/alíquotas distintos entre as posições: o consolidado soma ganho, imposto estimado e ganho líquido das posições (campos sum*), sem aplicar uma única alíquota ao TWR/XIRR da carteira.")
    } else if portfolio_twr.is_none() && portfolio_gain.is_none() {
        json!("Retorno bruto da carteira indisponível (TWR/XIRR sem dados suficientes): nada a estimar líquido.")
    } else {
        Value::Null
    };
    let taxation = json!({
        "available": taxation_any_available,
        "reason": if taxation_any_available {
            taxation_portfolio_reason.clone()
        } else if investment_rows.is_empty() {
            json!("Nenhum investimento visível: rentabilidade líquida indisponível.")
        } else {
            json!(format!(
                "Nenhuma posição com rentabilidade líquida estimável ({} desconhecida(s), {} tributável(is) sem alíquota, {} isenta(s) sem retorno bruto calculável). Veja os motivos por posição.",
                count_unknown, count_taxable_no_rate, count_exempt
            ))
        },
        "isEstimate": true,
        "label": "Estimativa de rentabilidade líquida — não é valor garantido nem cálculo fiscal.",
        "asOf": as_of_text,
        "portfolio": {
            "isEstimate": true,
            "available": all_regimes_computable && (port_net_twr.is_some() || port_net_gain.is_some()),
            "reason": taxation_portfolio_reason,
            "grossTwr": portfolio_twr,
            "grossTwrBps": portfolio_twr.map(bps_round),
            "grossXirr": portfolio_xirr,
            "grossXirrBps": portfolio_xirr.map(bps_round),
            "grossGainCents": portfolio_gain,
            "sumGrossGainCents": if all_gains_known { Some(clamp_i64(sum_gross_gain)) } else { None },
            "sumEstimatedTaxCents": port_est_tax,
            "sumNetGainCents": port_net_gain,
            "sumGrossGainKnown": all_gains_known,
            "estimatedTaxCents": port_est_tax,
            "estimatedTaxRatio": port_tax_twr,
            "estimatedTaxXirrRatio": port_tax_xirr,
            "netTwr": port_net_twr,
            "netTwrBps": port_net_twr.map(bps_round),
            "netXirr": port_net_xirr,
            "netXirrBps": port_net_xirr.map(bps_round),
            "netGainCents": port_net_gain,
        },
        "positions": tax_positions,
        "warnings": tax_warnings,
        "counts": {
            "exempt": count_exempt,
            "taxableWithRate": count_taxable_rate,
            "taxableWithoutRate": count_taxable_no_rate,
            "unknown": count_unknown,
            "total": investment_rows.len() as i64,
        },
        "criterion": taxation_criterion,
    });

    // ---- Look-through: exposição econômica consolidada (Fase 4.6) ----
    let look_through = {
        let latest = latest_compositions(state);
        let total_investments_bf = total_brl;
        let mut funds: Vec<Value> = Vec::new();
        let mut matched_funds: Vec<(Value, CompRecord, i64)> = Vec::new();
        let mut ticker_agg: BTreeMap<String, (String, String, String, String, i128)> =
            BTreeMap::new();
        let mut country_agg: BTreeMap<String, i128> = BTreeMap::new();
        let mut currency_agg: BTreeMap<String, i128> = BTreeMap::new();
        let mut sector_agg: BTreeMap<String, i128> = BTreeMap::new();
        let mut covered_total: i128 = 0;
        let mut matched_total: i128 = 0;
        // Ordem determinística: símbolo (depois id da posição).
        let mut sorted_rows = investment_rows.clone();
        sorted_rows.sort_by(|a, b| {
            s(a, "symbol")
                .to_uppercase()
                .cmp(&s(b, "symbol").to_uppercase())
                .then_with(|| s(a, "id").cmp(s(b, "id")))
        });
        for row in &sorted_rows {
            let symbol = clean_text(s(row, "symbol")).to_uppercase();
            let amount_brl = row["brl"].as_i64().filter(|v| *v > 0);
            let name = if s(row, "name").is_empty() {
                Value::Null
            } else {
                json!(s(row, "name"))
            };
            let comp = if symbol.is_empty() {
                None
            } else {
                latest.get(&symbol).cloned()
            };
            match (amount_brl, &comp) {
                (Some(amount), Some(comp)) => {
                    let covered_bps = comp.total_bps;
                    let covered_brl = round_div(amount as i128 * covered_bps as i128, 10_000);
                    let uncovered_brl = amount as i128 - covered_brl;
                    covered_total += covered_brl;
                    matched_total += amount as i128;
                    for holding in &comp.holdings {
                        let contribution =
                            round_div(amount as i128 * holding.weight_bps as i128, 10_000);
                        let entry = ticker_agg
                            .entry(holding.ticker.clone())
                            .or_insert_with(|| {
                                (
                                    holding.name.clone(),
                                    holding.country.clone(),
                                    holding.currency.clone(),
                                    holding.sector.clone(),
                                    0,
                                )
                            });
                        entry.4 += contribution;
                        country_agg
                            .entry(if holding.country.trim().is_empty() {
                                "Não informado".to_owned()
                            } else {
                                holding.country.clone()
                            })
                            .and_modify(|v| *v += contribution)
                            .or_insert(contribution);
                        currency_agg
                            .entry(if holding.currency.trim().is_empty() {
                                "Não informado".to_owned()
                            } else {
                                holding.currency.clone()
                            })
                            .and_modify(|v| *v += contribution)
                            .or_insert(contribution);
                        sector_agg
                            .entry(if holding.sector.trim().is_empty() {
                                "Não informado".to_owned()
                            } else {
                                holding.sector.clone()
                            })
                            .and_modify(|v| *v += contribution)
                            .or_insert(contribution);
                    }
                    matched_funds.push((row.clone(), comp.clone(), amount));
                    funds.push(json!({
                        "investmentId": s(row, "id"),
                        "name": name,
                        "symbol": symbol.clone(),
                        "amountBrl": amount,
                        "compositionFound": true,
                        "reason": Value::Null,
                        "compositionId": comp.id.clone(),
                        "compositionAsOf": comp.as_of_text.clone(),
                        "compositionSource": comp.source.clone(),
                        "holdingsCount": comp.holdings.len() as i64,
                        "coveredBps": covered_bps,
                        "uncoveredBps": 10_000 - covered_bps,
                        "coveredBrl": clamp_i64(covered_brl),
                        "uncoveredBrl": clamp_i64(uncovered_brl),
                    }));
                }
                _ => {
                    let reason = if amount_brl.is_none() {
                        "Posição sem valor em BRL conhecido (sem cotação ou valor zero): fora do look-through."
                    } else if symbol.is_empty() {
                        "Posição sem símbolo cadastrado: nenhuma composição pode ser associada."
                    } else {
                        "Nenhuma composição cadastrada para este símbolo: exposição econômica indisponível para a posição."
                    };
                    funds.push(json!({
                        "investmentId": s(row, "id"),
                        "name": name,
                        "symbol": if symbol.is_empty() { Value::Null } else { json!(symbol.clone()) },
                        "amountBrl": amount_brl.map(|n| json!(n)).unwrap_or(Value::Null),
                        "compositionFound": false,
                        "reason": reason,
                        "compositionId": Value::Null,
                        "compositionAsOf": Value::Null,
                        "compositionSource": Value::Null,
                        "holdingsCount": 0,
                        "coveredBps": 0,
                        "uncoveredBps": Value::Null,
                        "coveredBrl": 0,
                        "uncoveredBrl": amount_brl.map(|n| json!(n)).unwrap_or(Value::Null),
                    }));
                }
            }
        }
        let unmatched_total = (total_investments_bf - matched_total).max(0);
        let available = covered_total > 0 && !matched_funds.is_empty();
        let reason: Value = if available {
            Value::Null
        } else if investment_rows.is_empty() {
            json!("Nenhum investimento visível ao perfil ativo: look-through indisponível.")
        } else if latest.is_empty() {
            json!("Nenhuma composição de fundo cadastrada (fundCompositions): cadastre manualmente ou importe um CSV em Investimentos para ativar o look-through. Nenhuma exposição foi estimada.")
        } else if total_investments_bf <= 0 {
            json!("Nenhum investimento com valor positivo em BRL: look-through indisponível (posições sem cotação não foram presumidas).")
        } else {
            json!("Nenhuma posição visível tem símbolo com composição cadastrada: exposição econômica consolidada indisponível — nenhum número foi presumido.")
        };
        let share_of = |amount: i128, denominator: i128| -> i64 {
            if denominator <= 0 {
                0
            } else {
                (amount as f64 / denominator as f64 * 10_000.0).round() as i64
            }
        };
        let mut top_holdings: Vec<Value> = ticker_agg
            .into_iter()
            .map(|(ticker, (name, country, currency, sector, amount))| {
                json!({
                    "ticker": ticker,
                    "name": if name.trim().is_empty() { Value::Null } else { json!(name) },
                    "country": if country.trim().is_empty() { "Não informado" } else { country.as_str() },
                    "currency": if currency.trim().is_empty() { "Não informado" } else { currency.as_str() },
                    "sector": if sector.trim().is_empty() { "Não informado" } else { sector.as_str() },
                    "amountBrl": clamp_i64(amount),
                    "shareOfCoveredBps": share_of(amount, covered_total),
                    "shareOfInvestmentsBps": share_of(amount, total_investments_bf),
                })
            })
            .collect();
        top_holdings.sort_by(|a, b| {
            b["amountBrl"]
                .as_i64()
                .unwrap_or(0)
                .cmp(&a["amountBrl"].as_i64().unwrap_or(0))
                .then_with(|| s(a, "ticker").cmp(s(b, "ticker")))
        });
        let group_rows = |agg: BTreeMap<String, i128>| -> Vec<Value> {
            let mut rows: Vec<Value> = agg
                .into_iter()
                .map(|(key, amount)| {
                    json!({
                        "key": key,
                        "amountBrl": clamp_i64(amount),
                        "shareOfCoveredBps": share_of(amount, covered_total),
                        "shareOfInvestmentsBps": share_of(amount, total_investments_bf),
                    })
                })
                .collect();
            rows.sort_by(|a, b| {
                b["amountBrl"]
                    .as_i64()
                    .unwrap_or(0)
                    .cmp(&a["amountBrl"].as_i64().unwrap_or(0))
                    .then_with(|| s(a, "key").cmp(s(b, "key")))
            });
            rows
        };
        // Matriz de sobreposição entre fundos pareados (símbolo+posição).
        let mut pairs: Vec<Value> = Vec::new();
        for i in 0..matched_funds.len() {
            for j in (i + 1)..matched_funds.len() {
                let (row_a, comp_a, _) = &matched_funds[i];
                let (row_b, comp_b, _) = &matched_funds[j];
                let weights_a: Vec<(String, i64)> = comp_a
                    .holdings
                    .iter()
                    .map(|h| (h.ticker.clone(), h.weight_bps))
                    .collect();
                let weights_b: Vec<(String, i64)> = comp_b
                    .holdings
                    .iter()
                    .map(|h| (h.ticker.clone(), h.weight_bps))
                    .collect();
                let overlap = overlap_bps(&weights_a, &weights_b);
                let common = weights_a
                    .iter()
                    .filter(|(t, _)| weights_b.iter().any(|(u, _)| u == t))
                    .count() as i64;
                pairs.push(json!({
                    "aInvestmentId": s(row_a, "id"),
                    "aSymbol": comp_a.symbol.clone(),
                    "bInvestmentId": s(row_b, "id"),
                    "bSymbol": comp_b.symbol.clone(),
                    "overlapBps": overlap,
                    "commonHoldings": common,
                }));
            }
        }
        pairs.sort_by(|a, b| {
            b["overlapBps"]
                .as_i64()
                .unwrap_or(0)
                .cmp(&a["overlapBps"].as_i64().unwrap_or(0))
                .then_with(|| s(a, "aSymbol").cmp(s(b, "aSymbol")))
                .then_with(|| s(a, "bSymbol").cmp(s(b, "bSymbol")))
        });
        let ticker_amounts_desc: Vec<i128> = {
            // Recomputa a partir de top_holdings (já ordenado, determinístico).
            top_holdings
                .iter()
                .map(|h| h["amountBrl"].as_i64().unwrap_or(0) as i128)
                .collect()
        };
        let (div_hhi, div_top1, div_top3) = hhi_top(&ticker_amounts_desc);
        let top10: i128 = ticker_amounts_desc.iter().take(10).sum();
        let diversification = if available {
            json!({
                "available": true,
                "reason": Value::Null,
                "basis": "covered",
                "holdingsCount": ticker_amounts_desc.len() as i64,
                "hhiBps": div_hhi,
                "top1Bps": div_top1,
                "top3Bps": div_top3,
                "top10Bps": if covered_total > 0 { (top10 as f64 / covered_total as f64 * 10_000.0).round() as i64 } else { 0 },
                "effectiveHoldings": if div_hhi > 0 { (10_000.0 / div_hhi as f64 * 100.0).round() / 100.0 } else { ticker_amounts_desc.len() as f64 },
                "criterion": "Sobre a parcela coberta: HHI = Σ participação² × 10000 dos ativos consolidados; número efetivo de ativos = 10000 ÷ HHI (ex.: 4 ativos iguais → HHI 2500 → 4,0 efetivos).",
            })
        } else {
            json!({
                "available": false,
                "reason": "Diversificação efetiva indisponível sem parcela coberta por composições cadastradas.",
                "basis": "covered",
                "holdingsCount": 0,
                "hhiBps": Value::Null,
                "top1Bps": Value::Null,
                "top3Bps": Value::Null,
                "top10Bps": Value::Null,
                "effectiveHoldings": Value::Null,
            })
        };
        json!({
            "available": available,
            "reason": reason,
            "asOf": as_of_text,
            "partial": unmatched_total > 0 || covered_total < matched_total || excluded_without_quote > 0,
            "totalInvestmentsBrl": clamp_i64(total_investments_bf),
            "excludedWithoutQuote": excluded_without_quote,
            "matchedBrl": clamp_i64(matched_total),
            "coveredBrl": clamp_i64(covered_total),
            "uncoveredBrl": clamp_i64((matched_total - covered_total).max(0) + unmatched_total),
            "unmatchedBrl": clamp_i64(unmatched_total),
            "coverageBpsOfInvestments": share_of(covered_total, total_investments_bf),
            "funds": funds,
            "topHoldings": top_holdings,
            "byCountry": group_rows(country_agg),
            "byCurrency": group_rows(currency_agg),
            "bySector": group_rows(sector_agg),
            "overlapMatrix": {
                "available": available,
                "pairs": pairs,
                "fundsCount": matched_funds.len() as i64,
                "criterion": "Sobreposição = Σ min(pesoA, pesoB) por ticker comum, em bps das composições (0 = sem ativos em comum; 10000 = composições idênticas). Independe dos valores das posições.",
            },
            "diversification": diversification,
            "criterion": "Exposição econômica consolidada = Σ (valor BRL da posição × pesoBps do ativo ÷ 10000), usando a composição mais recente cadastrada para o símbolo de cada posição. Percentuais sobre a parcela coberta usam coveredBrl como denominador; sobre investimentos, totalInvestmentsBrl.",
            "limitations": [
                "Composições são as cadastradas/importadas pelo usuário (data-base e origem em cada fundo): não há busca automática nem garantia de atualidade.",
                "Pesos somando menos de 10000 bps deixam o restante (caixa/outros) fora das exposições por ativo.",
                "Ativos sem país/moeda/setor entram no grupo explícito “Não informado”, nunca em um grupo presumido.",
                "Sobreposição compara tickers iguais; derivativos, caixa e diferenças de indexador não são modelados.",
            ],
        })
    };

    let any_investments = !investment_rows.is_empty();
    let analytics = json!({
        "asOf": as_of_text,
        "currency": "BRL",
        "available": any_investments,
        "reason": if any_investments {
            Value::Null
        } else {
            json!("Nenhum investimento visível ao perfil ativo: analíticos indisponíveis (módulo desligado ou carteira vazia).")
        },
        "notes": [
            "Calculado somente sobre o snapshot redigido do perfil ativo; não altera saldos, lançamentos nem auditoria.",
            "Valores em centavos BRL quando o campo termina em Brl/Cents; retornos são razões (0,10 = 10%) e também em bps arredondados.",
            "Dados insuficientes geram available=false com motivo — nunca um número presumido.",
        ],
        "benchmarks": {
            "portfolio": {"cdi": bench_cdi, "ipca": bench_ipca},
            "positions": position_benchmarks,
            "series": series_summary,
            "criterion": "Retorno do benchmark = nível no fim ÷ nível na base − 1 (último ponto ≤ cada data). Excesso = TWR − benchmark no mesmo período da carteira/posição.",
        },
        "realReturn": real_return,
        "risk": risk,
        "concentration": concentration,
        "liquidity": liquidity,
        "calendar": calendar,
        "income": income,
        "taxation": taxation,
        "lookThrough": look_through,
    });

    // Conjunto de ids visíveis só para silenciar coleções não usadas acima.
    let _visible: HashSet<String> = investment_rows.iter().map(|r| s(r, "id").to_string()).collect();
    let _ = planning::liquidity_level("");
    result["investmentAnalytics"] = analytics;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::execute;

    fn put(state: &mut Value, collection: &str, item: Value) -> Result<Value, String> {
        execute(state, json!({"type":"put","collection":collection,"item":item}))
    }

    fn past(year_month_day: &str) -> String {
        year_month_day.to_string()
    }

    fn point(name: &str, date: &str, value: &str) -> Value {
        json!({"name": name, "date": date, "value": value})
    }

    fn base_state() -> Value {
        let mut state = json!({});
        execute(
            &mut state,
            json!({"type":"put","collection":"accounts","item":{"id":"a","initialBalance":10000000,"currency":"BRL"}}),
        )
        .unwrap();
        state
    }

    fn analytics_of(state: &Value) -> Value {
        let mut copy = state.clone();
        execute(&mut copy, json!({"type":"snapshot"})).unwrap()["investmentAnalytics"].clone()
    }

    #[test]
    fn normalize_index_series_kinds_values_and_duplicates() {
        let mut state = base_state();
        // CDI por nome (kind derivado), valor texto com vírgula.
        let snap = put(&mut state, "indexSeries", json!({"id":"p1","name":" CDI ","date":past("2024-01-01"),"value":"100,50"})).unwrap();
        assert_eq!(snap["indexSeries"][0]["name"], "CDI");
        assert_eq!(snap["indexSeries"][0]["kind"], "cdi");
        assert_eq!(snap["indexSeries"][0]["value"], "100.5");
        assert_eq!(snap["indexSeries"][0]["source"], "manual");
        assert!(snap["indexSeries"][0]["createdAt"].as_str().is_some());
        assert!(snap["indexSeries"][0]["updatedAt"].as_str().is_some());
        assert!(snap["indexSeries"][0].get("visibility").is_none());
        let created = snap["indexSeries"][0]["createdAt"].clone();

        // Número JSON e kind outro explícito com nome livre.
        put(&mut state, "indexSeries", json!({"id":"p2","name":"Selic meta","kind":"outro","date":"2024-01-01","value":110})).unwrap();
        // Edição do mesmo ponto preserva createdAt e atualiza o valor.
        let snap = put(&mut state, "indexSeries", json!({"id":"p1","name":"CDI","date":"2024-01-01","value":"101"})).unwrap();
        let cdi = snap["indexSeries"].as_array().unwrap().iter().find(|r| r["id"] == "p1").unwrap();
        assert_eq!(cdi["value"], "101");
        assert_eq!(cdi["createdAt"], created);

        let before = state.clone();
        for bad in [
            json!({"id":"x","name":"CDI","date":"2024-01-01","value":"102"}), // duplicado (outro id)
            json!({"id":"x","name":"  ","date":"2024-01-01","value":"1"}),
            json!({"id":"x","name":"CDI","date":"2024-13-01","value":"1"}),
            json!({"id":"x","name":"CDI","date":"2999-01-01","value":"1"}),
            json!({"id":"x","name":"CDI","date":"2024-02-01","value":"0"}),
            json!({"id":"x","name":"CDI","date":"2024-02-01","value":"-5"}),
            json!({"id":"x","name":"CDI","date":"2024-02-01","value":"abc"}),
            json!({"id":"x","name":"CDI","date":"2024-02-01","value":"1.123456789"}),
            json!({"id":"x","name":"CDI","date":"2024-02-01","value":"1","kind":"banana"}),
            json!({"id":"x","name":"CDI","date":"2024-02-01"}),
        ] {
            assert!(put(&mut state, "indexSeries", bad).is_err(), "deveria rejeitar");
            assert_eq!(state, before);
        }
    }

    #[test]
    fn benchmark_hand_checked_and_unavailable_without_base() {
        let pts = dedup_points(&[
            SeriesPoint { date: parse_date_exact("2024-01-01").unwrap(), value: 100.0, value_text: "100".into(), name: "CDI".into(), kind: "cdi".into(), updated_at: String::new() },
            SeriesPoint { date: parse_date_exact("2024-06-01").unwrap(), value: 110.0, value_text: "110".into(), name: "CDI".into(), kind: "cdi".into(), updated_at: String::new() },
            SeriesPoint { date: parse_date_exact("2025-01-01").unwrap(), value: 121.0, value_text: "121".into(), name: "CDI".into(), kind: "cdi".into(), updated_at: String::new() },
        ]);
        // À mão: 121/100 − 1 = 21%; 110/100 − 1 = 10%.
        let (_, _, ratio, used) = benchmark_return(&pts, parse_date_exact("2024-01-01").unwrap(), parse_date_exact("2025-01-01").unwrap()).unwrap();
        assert!((ratio - 0.21).abs() < 1e-12);
        assert_eq!(used, 3);
        let (_, end, ratio2, _) = benchmark_return(&pts, parse_date_exact("2024-02-15").unwrap(), parse_date_exact("2024-06-15").unwrap()).unwrap();
        assert_eq!(end.value, 110.0); // base = último ponto ≤ início (jan), fim = último ≤ jun
        assert!((ratio2 - 0.10).abs() < 1e-12);
        // Sem base (início antes do primeiro ponto): indisponível.
        assert!(benchmark_return(&pts, parse_date_exact("2023-01-01").unwrap(), parse_date_exact("2025-01-01").unwrap()).is_none());
        // Sem ponto depois da base até o fim: indisponível.
        assert!(benchmark_return(&pts, parse_date_exact("2025-01-01").unwrap(), parse_date_exact("2025-06-01").unwrap()).is_none());
    }

    #[test]
    fn real_return_hand_checked_series_premise_and_unavailable() {
        // Série: nominal 21% no período, inflação 10% → real 10%.
        let real = deflate_period(0.21, 0.10).unwrap();
        assert!((real - 0.10).abs() < 1e-12);
        // Anual: nominal 21% a.a., inflação 10% a.a. → 10% a.a.
        let real_annual = deflate_annual(0.21, 0.10).unwrap();
        assert!((real_annual - 0.10).abs() < 1e-12);
        // Anualização: +10% em 365 dias = 10% a.a.
        let annual = annualized_ratio(0.10, 365).unwrap();
        assert!((annual - 0.10).abs() < 1e-9);

        // Integração com série IPCA (nível 100 → 110 em 1 ano) e TWR 21%:
        // posição 100.000 em 2024-01-01 valorizada a 121.000 sem fluxos.
        let mut state = base_state();
        put(&mut state, "investments", json!({"id":"i1","name":"Fundo","symbol":"F1","currency":"BRL","amount":100000,"date":"2024-01-01","accountId":"a","liquidity":"diária"})).unwrap();
        execute(&mut state, json!({"type":"investment_valuation","investmentId":"i1","amount":121000,"date":"2025-01-01"})).unwrap();
        put(&mut state, "indexSeries", point("IPCA", "2024-01-01", "100")).unwrap();
        put(&mut state, "indexSeries", point("IPCA", "2025-01-01", "110")).unwrap();
        let an = analytics_of(&state);
        let bench = &an["benchmarks"]["portfolio"]["ipca"];
        assert_eq!(bench["available"], true, "{bench}");
        assert!((bench["returnRatio"].as_f64().unwrap() - 0.10).abs() < 1e-9);
        let real = &an["realReturn"];
        assert_eq!(real["available"], true, "{real}");
        assert_eq!(real["inflation"]["source"], "index_series");
        assert!((real["twrReal"].as_f64().unwrap() - 0.10).abs() < 1e-9, "{real}");

        // Sem série: premissa manual anual de 10% (1000 bps) supre, com
        // fonte annual_premise e o motivo da série registrado.
        let mut state2 = base_state();
        put(&mut state2, "investments", json!({"id":"i1","name":"Fundo","symbol":"F1","currency":"BRL","amount":100000,"date":"2024-01-01","accountId":"a"})).unwrap();
        execute(&mut state2, json!({"type":"investment_valuation","investmentId":"i1","amount":133100,"date":"2025-01-01"})).unwrap();
        put(&mut state2, "diagnosisSettings", json!({"id":"diagnosis-default","manualInflationAnnualBps":1000})).unwrap();
        let an2 = analytics_of(&state2);
        let real2 = &an2["realReturn"];
        assert_eq!(real2["available"], true, "{real2}");
        assert_eq!(real2["inflation"]["source"], "annual_premise");
        assert_eq!(real2["inflation"]["annualBps"], json!(1000));
        // O período vai da primeira avaliação até a data-base do snapshot
        // (hoje): nominal 33,1% no período todo, inflação da premissa
        // capitalizada por dias/365 sobre o mesmo período.
        let start = parse_date_exact("2024-01-01").unwrap();
        let days = (chrono::Local::now().date_naive() - start).num_days() as f64;
        let expected = 1.331 / (1.10f64).powf(days / 365.0) - 1.0;
        assert!((real2["twrReal"].as_f64().unwrap() - expected).abs() < 1e-9, "{real2} vs {expected}");

        // Sem série nem premissa: indisponível com motivo, sem número.
        let mut state3 = base_state();
        put(&mut state3, "investments", json!({"id":"i1","name":"Fundo","symbol":"F1","currency":"BRL","amount":100000,"date":"2024-01-01","accountId":"a"})).unwrap();
        let an3 = analytics_of(&state3);
        assert_eq!(an3["realReturn"]["available"], false);
        assert!(an3["realReturn"]["reason"].as_str().unwrap().contains("premissa"));
        assert!(an3["realReturn"]["twrReal"].is_null());
        assert_eq!(an3["benchmarks"]["portfolio"]["cdi"]["available"], false);
        assert!(an3["benchmarks"]["portfolio"]["cdi"]["reason"].as_str().unwrap().contains("não cadastrada"));
    }

    #[test]
    fn volatility_and_drawdown_hand_checked_and_minimum() {
        // Retornos: +10%, −10% repetido (12): vol mensal amostral conhecida.
        let mut returns = vec![0.10, -0.10];
        returns.resize(12, 0.0);
        returns[2] = 0.10;
        returns[3] = -0.10;
        returns[4] = 0.10;
        returns[5] = -0.10;
        returns[6] = 0.10;
        returns[7] = -0.10;
        returns[8] = 0.10;
        returns[9] = -0.10;
        returns[10] = 0.10;
        returns[11] = -0.10;
        let (vol, dd, _, _) = risk_stats(&returns).unwrap();
        // 6×(+0,1) e 6×(−0,1): média 0, variância amostral = 12×0,01/11.
        let expected_vol = (12.0 * 0.01 / 11.0f64).sqrt() * 12_f64.sqrt();
        assert!((vol - expected_vol).abs() < 1e-12, "{vol} vs {expected_vol}");
        // Cada par ×1,1×0,9 = ×0,99 sobre o índice: pico 110, sexto vale
        // 100×0,99^6 ≈ 94,148 → drawdown ≈ 14,41%.
        let expected_dd = 1.0 - (100.0 * 0.99f64.powi(6)) / 110.0;
        assert!((dd - expected_dd).abs() < 1e-9, "{dd} vs {expected_dd}");

        // Drawdown clássico: índice 100 → 110 → 55 → 66: pico 110, vale 55 = −50%.
        let mut dd_returns = vec![0.10, -0.50, 0.20];
        dd_returns.resize(12, 0.0);
        let (_, max_dd, peak_idx, trough_idx) = risk_stats(&dd_returns).unwrap();
        assert!((max_dd - 0.50).abs() < 1e-12);
        assert_eq!(peak_idx, 0);
        assert_eq!(trough_idx, 1);

        // Abaixo do mínimo (12): nenhuma estatística.
        assert!(risk_stats(&vec![0.01; 11]).is_none());
        assert!(risk_stats(&[]).is_none());
    }

    fn monthly_valuations_state(months: usize, values: &[i64]) -> Value {
        let mut state = base_state();
        put(&mut state, "investments", json!({"id":"i1","name":"Fundo","symbol":"F1","currency":"BRL","amount":values[0],"date":"2024-01-01","accountId":"a","liquidity":"diária"})).unwrap();
        // Avaliações diretas no documento (fixture sintética do snapshot).
        let mut valuations = vec![json!({"id":"v0","investmentId":"i1","date":"2024-01-31","amount":values[0]})];
        for i in 1..months {
            let (y, m) = (2024 + (i as i64) / 12, (i as i64) % 12 + 1);
            valuations.push(json!({
                "id": format!("v{i}"),
                "investmentId": "i1",
                "date": format!("{y:04}-{m:02}-28"),
                "amount": values[i],
            }));
        }
        state["investments"][0]["amount"] = json!(values[months - 1]);
        state["investmentValuations"] = json!(valuations);
        state
    }

    #[test]
    fn risk_from_monthly_history_requires_twelve_returns() {
        // 14 meses de valores oscilantes: 13 retornos → disponível.
        let values: Vec<i64> = (0..14).map(|i| if i % 2 == 0 { 100000 } else { 110000 }).collect();
        let state = monthly_valuations_state(14, &values);
        let an = analytics_of(&state);
        let risk = &an["risk"];
        assert_eq!(risk["available"], true, "{risk}");
        assert_eq!(risk["observations"], json!(13));
        assert!(risk["annualizedVolatilityBps"].as_i64().unwrap() > 0);
        // Pico 110000 → vale 100000 = 9,0909...%
        let expected_dd_bps = (1.0 - 100000.0 / 110000.0) * 10_000.0;
        assert!((risk["maxDrawdownBps"].as_i64().unwrap() as f64 - expected_dd_bps).abs() < 1.0);

        // Poucos meses: indisponível com motivo e sem números.
        let state2 = monthly_valuations_state(4, &[100000, 110000, 100000, 120000]);
        let an2 = analytics_of(&state2);
        assert_eq!(an2["risk"]["available"], false);
        assert!(an2["risk"]["reason"].as_str().unwrap().contains("12"));
        assert!(an2["risk"]["annualizedVolatilityBps"].is_null());
        assert!(an2["risk"]["maxDrawdownBps"].is_null());
    }

    #[test]
    fn concentration_hhi_top1_top3_and_threshold_alerts() {
        // À mão: 5000/3000/2000 de 10000 → HHI 2500+900+400=3800; top1 50%; top3 100%.
        let (hhi, top1, top3) = hhi_top(&[5000, 3000, 2000]);
        assert_eq!((hhi, top1, top3), (3800, 5000, 10000));

        let mut state = base_state();
        for (id, issuer, custodian, class, amount) in [
            ("i1", "Emissor A", "Cust X", "Ações", 500000),
            ("i2", "Emissor B", "Cust Y", "FIIs", 300000),
            ("i3", "Emissor C", "Cust X", "Renda fixa", 200000),
        ] {
            put(&mut state, "investments", json!({"id":id,"name":id,"symbol":id.to_uppercase(),"currency":"BRL","amount":amount,"date":"2024-01-01","accountId":"a","issuer":issuer,"custodian":custodian,"assetClass":class})).unwrap();
        }
        let an = analytics_of(&state);
        let conc = &an["concentration"];
        assert_eq!(conc["available"], true, "{conc}");
        assert_eq!(conc["totalBrl"], json!(1000000));
        let issuer = &conc["dimensions"]["issuer"];
        assert_eq!(issuer["hhiBps"], json!(3800));
        assert_eq!(issuer["top1Bps"], json!(5000));
        assert_eq!(issuer["top1Key"], json!("Emissor A"));
        assert_eq!(issuer["top3Bps"], json!(10000));
        // HHI 3800 > bom 2500 → atenção; top1 50% > bom 30% → atenção;
        // top3 100% > atenção 80% → crítico. Há alertas dos três níveis.
        assert!(conc["alerts"].as_array().unwrap().iter().any(|a| a["dimension"] == "issuer" && a["metric"] == "hhi" && a["severity"] == "warning"), "{conc}");
        assert!(conc["alerts"].as_array().unwrap().iter().any(|a| a["metric"] == "top3" && a["severity"] == "critical"), "{conc}");
        // Custodiante: X soma 700000 (70%): top1 crítico (>60% atenção).
        let cust = &conc["dimensions"]["custodian"];
        assert_eq!(cust["top1Key"], json!("Cust X"));
        assert_eq!(cust["top1Bps"], json!(7000));

        // Limiar configurado muda o alerta: top1 bom 60%/atenção 90% → sem top1 crítico por emissor.
        put(&mut state, "diagnosisSettings", json!({"id":"diagnosis-default","concentrationTop1GoodBps":6000,"concentrationTop1AttentionBps":9000})).unwrap();
        let an2 = analytics_of(&state);
        let issuer2 = &an2["concentration"]["dimensions"]["issuer"];
        assert_eq!(issuer2["thresholds"]["top1GoodBps"], json!(6000));
        assert!(!an2["concentration"]["alerts"].as_array().unwrap().iter().any(|a| a["dimension"] == "issuer" && a["metric"] == "top1" && a["severity"] == "critical"));

        // Sem posições: indisponível.
        let empty = analytics_of(&base_state());
        assert_eq!(empty["concentration"]["available"], false);
        assert!(empty["concentration"]["dimensions"]["issuer"]["hhiBps"].is_null());
    }

    #[test]
    fn liquidity_classifier_and_buckets() {
        let as_of = parse_date_exact("2026-12-22").unwrap();
        let at = |liq: &str, mat: &str| liquidity_bucket(liq, mat, as_of);
        assert_eq!(at("diária", ""), "immediate");
        assert_eq!(at("D+0", ""), "immediate");
        assert_eq!(at("imediata", ""), "immediate");
        assert_eq!(at("D+15", ""), "upTo30");
        assert_eq!(at("30 dias", ""), "upTo30");
        assert_eq!(at("D+60", ""), "upTo90");
        assert_eq!(at("média", ""), "upTo90");
        assert_eq!(at("moderada", ""), "upTo90");
        assert_eq!(at("vencimento", "2030-01-01"), "atMaturity");
        assert_eq!(at("baixa liquidez", ""), "atMaturity");
        assert_eq!(at("D+180", ""), "atMaturity");
        assert_eq!(at("", "2026-12-10"), "immediate"); // vencida
        assert_eq!(at("", "2027-01-10"), "upTo30");
        assert_eq!(at("", "2027-03-01"), "upTo90");
        assert_eq!(at("", "2028-01-01"), "atMaturity");
        assert_eq!(at("", ""), "unknown");
        assert_eq!(at("xyz", "não-data"), "unknown");

        // Integração: faixas somam em BRL; desconhecida fora do total.
        let mut state = base_state();
        for (id, liquidity, maturity, amount) in [
            ("i1", Some("diária"), None, 100000),
            ("i2", Some("D+30"), None, 200000),
            ("i3", Some("D+60"), None, 300000),
            ("i4", Some("vencimento"), Some("2030-01-01"), 400000),
            ("i5", None, None, 50000),
        ] {
            let mut item = json!({"id":id,"name":id,"symbol":id.to_uppercase(),"currency":"BRL","amount":amount,"date":"2024-01-01","accountId":"a"});
            if let Some(l) = liquidity { item["liquidity"] = json!(l); }
            if let Some(m) = maturity { item["maturity"] = json!(m); }
            put(&mut state, "investments", item).unwrap();
        }
        let an = analytics_of(&state);
        let liq = &an["liquidity"];
        assert_eq!(liq["available"], true, "{liq}");
        assert_eq!(liq["buckets"]["immediate"]["amountBrl"], json!(100000));
        assert_eq!(liq["buckets"]["upTo30"]["amountBrl"], json!(200000));
        assert_eq!(liq["buckets"]["upTo90"]["amountBrl"], json!(300000));
        assert_eq!(liq["buckets"]["atMaturity"]["amountBrl"], json!(400000));
        assert_eq!(liq["buckets"]["unknown"]["amountBrl"], json!(50000));
        assert_eq!(liq["liquidTotalBrl"], json!(1000000));
        assert_eq!(liq["immediateBrl"], json!(100000));
    }

    #[test]
    fn calendar_groups_maturities_liabilities_and_loan_installments() {
        let mut state = base_state();
        put(&mut state, "investments", json!({"id":"i1","name":"CDB","symbol":"CDB1","currency":"BRL","amount":100000,"date":"2024-01-01","accountId":"a","maturity":future_month(1),"liquidity":"vencimento"})).unwrap();
        put(&mut state, "investments", json!({"id":"i2","name":"Tesouro","symbol":"T1","currency":"BRL","amount":200000,"date":"2024-01-01","accountId":"a","maturity":future_month(30),"liquidity":"vencimento"})).unwrap();
        put(&mut state, "assets", json!({"id":"debt","kind":"liability","name":"Dívida","amount":50000,"currency":"BRL","date":"2024-01-01","dueDate":future_month(1)})).unwrap();
        put(&mut state, "accounts", json!({"id":"loan","name":"Financiamento","type":"loan","currency":"BRL","loanPrincipal":300000,"loanAnnualRateBps":0,"loanTermMonths":3,"loanSystem":"price","loanStartDate":loan_start(),"loanDueDay":28})).unwrap();

        // Esperado do loan: só parcelas futuras do cronograma (já vencidas
        // são presumidas pagas e ficam fora do calendário).
        let today_text = chrono::Local::now().date_naive().to_string();
        let mut copy = state.clone();
        let snap = execute(&mut copy, json!({"type":"snapshot"})).unwrap();
        let loan = snap["accounts"].as_array().unwrap().iter().find(|a| a["id"] == "loan").unwrap();
        let expected_loan: i64 = loan["loanSchedule"].as_array().unwrap().iter()
            .filter(|i| s(i, "dueDate") >= today_text.as_str())
            .map(|i| i["amount"].as_i64().unwrap_or(0))
            .sum();
        assert!(expected_loan > 0, "cronograma deve ter parcela futura: {loan}");

        let an = analytics_of(&state);
        let cal = &an["calendar"];
        assert_eq!(cal["months"].as_array().unwrap().len(), 25, "{cal}");
        assert_eq!(cal["months"][24]["month"], json!("after"));
        let target = cal["months"].as_array().unwrap().iter().find(|m| m["month"] == json!(future_month(1)[..7].to_string())).unwrap();
        assert_eq!(target["investmentMaturitiesBrl"], json!(100000), "{target}");
        assert_eq!(target["liabilitiesBrl"], json!(50000), "{target}");
        assert!(target["items"].as_array().unwrap().iter().any(|i| i["kind"] == "investment_maturity"));
        assert!(target["items"].as_array().unwrap().iter().any(|i| i["kind"] == "liability"));
        // O CDB de +30 meses cai no balde "depois".
        let after = &cal["months"][24];
        assert_eq!(after["investmentMaturitiesBrl"], json!(200000), "{after}");
        assert!(after["items"].as_array().unwrap().iter().any(|i| i["kind"] == "investment_maturity" && i["investmentId"] == "i2"));
        // As parcelas futuras do loan entram como loan_installment e somam
        // exatamente o cronograma futuro; nenhuma parcela vencida entra.
        let loan_items: Vec<Value> = cal["months"].as_array().unwrap().iter()
            .flat_map(|m| m["items"].as_array().cloned().unwrap_or_default())
            .filter(|i| i["kind"] == "loan_installment")
            .collect();
        assert!(!loan_items.is_empty(), "{cal}");
        assert!(loan_items.iter().all(|i| s(i, "date") >= today_text.as_str()), "{loan_items:?}");
        assert_eq!(cal["totals"]["loanInstallmentsBrl"], json!(expected_loan), "{cal}");
    }

    fn future_month(months_ahead: i64) -> String {
        let today = chrono::Local::now().date_naive().with_day(15).unwrap();
        today
            .checked_add_months(chrono::Months::new(months_ahead as u32))
            .unwrap()
            .to_string()
    }

    fn loan_start() -> String {
        // Início há 1 mês: primeira parcela passou, restam parcelas futuras.
        let today = chrono::Local::now().date_naive().with_day(5).unwrap();
        today
            .checked_sub_months(chrono::Months::new(1))
            .unwrap()
            .to_string()
    }

    #[test]
    fn income_aggregates_by_investment_month_year_and_yield_on_cost() {
        let mut state = base_state();
        // Posição: 100 cotas × custo médio 10,00 (moeda BRL) = custo 100.000 centavos.
        put(&mut state, "investments", json!({"id":"i1","name":"FII","symbol":"FII1","currency":"BRL","quantity":"100","price":"12","averageCost":"10","amount":120000,"date":"2024-01-01","accountId":"a"})).unwrap();
        put(&mut state, "investments", json!({"id":"i2","name":"Sem custo","symbol":"S1","currency":"BRL","amount":50000,"date":"2024-01-01","accountId":"a"})).unwrap();
        for (id, inv, amount, date) in [
            ("d1", "i1", 1000, "2024-02-10"),
            ("d2", "i1", 3000, "2025-01-15"),
            ("d3", "i2", 2000, "2024-02-20"),
        ] {
            execute(&mut state, json!({"type":"investment_transfer","kind":"dividend","investmentId":inv,"accountId":"a","amount":amount,"date":date})).unwrap();
            let _ = id;
        }
        let an = analytics_of(&state);
        let income = &an["income"];
        assert_eq!(income["available"], true, "{income}");
        assert_eq!(income["totalBrl"], json!(6000));
        assert_eq!(income["count"], json!(3));
        let by_month: VecValue = income["byMonth"].as_array().unwrap().clone();
        assert_eq!(by_month.len(), 2);
        assert_eq!(by_month[0]["totalBrl"], json!(3000)); // 2024-02: 1000+2000
        let by_year = income["byYear"].as_array().unwrap();
        assert_eq!(by_year[0]["totalBrl"], json!(3000));
        assert_eq!(by_year[1]["totalBrl"], json!(3000));
        let i1 = income["byInvestment"].as_array().unwrap().iter().find(|v| v["investmentId"] == "i1").unwrap();
        assert_eq!(i1["totalBrl"], json!(4000));
        assert_eq!(i1["costBrl"], json!(100000));
        // Yield acumulado sobre custo: 4000/100000 = 4% = 400 bps.
        assert_eq!(i1["yieldOnCostBps"], json!(400));
        let i2 = income["byInvestment"].as_array().unwrap().iter().find(|v| v["investmentId"] == "i2").unwrap();
        assert!(i2["yieldOnCostBps"].is_null());
        assert!(i2["yieldReason"].as_str().unwrap().contains("não informados"));

        // Sem dividendos: indisponível com motivo, total null (não zero presumido).
        let mut empty = base_state();
        put(&mut empty, "investments", json!({"id":"i1","name":"Fundo","currency":"BRL","amount":1000,"date":"2024-01-01","accountId":"a"})).unwrap();
        let an2 = analytics_of(&empty);
        assert_eq!(an2["income"]["available"], false);
        assert!(an2["income"]["totalBrl"].is_null());
    }

    type VecValue = Vec<Value>;

    #[test]
    fn import_index_series_upserts_atomically() {
        let mut state = base_state();
        put(&mut state, "indexSeries", point("CDI", "2024-01-01", "100")).unwrap();
        let existing_id = state["indexSeries"][0]["id"].clone();
        let n = import_index_series(
            &mut state,
            &json!({"type":"import_index_series","rows":[
                {"name":"CDI","date":"2024-01-01","value":"105"},
                {"name":"CDI","date":"2024-02-01","value":"110"},
                {"name":"IPCA","date":"2024-01-01","value":50},
            ]}),
            None,
            None,
        )
        .unwrap();
        assert_eq!(n, 3);
        assert_eq!(state["indexSeries"].as_array().unwrap().len(), 3);
        let updated = state["indexSeries"].as_array().unwrap().iter().find(|r| r["date"] == "2024-01-01" && r["name"] == "CDI").unwrap();
        assert_eq!(updated["id"], existing_id);
        assert_eq!(updated["value"], "105");
        assert_eq!(updated["source"], "manual"); // put original mantém; import sem source em upsert usa csv-import? ver abaixo

        // Linha inválida no lote: nada é aplicado.
        let before = state.clone();
        let err = import_index_series(
            &mut state,
            &json!({"type":"import_index_series","rows":[
                {"name":"CDI","date":"2024-03-01","value":"111"},
                {"name":"CDI","date":"2024-03-01","value":"-1"},
            ]}),
            None,
            None,
        );
        assert!(err.is_err());
        assert_eq!(state, before);

        // Pela ação do motor (execute_as com viewer legado): grava e o
        // snapshot expõe os pontos.
        let snap = execute(&mut state, json!({"type":"import_index_series","rows":[{"name":"SELIC","kind":"other","date":"2024-01-05","value":"100.5"}]})).unwrap();
        assert!(snap["indexSeries"].as_array().unwrap().iter().any(|r| r["name"] == "SELIC" && r["kind"] == "other"));
        // Lote inválido pela ação não altera o documento.
        let before2 = state.clone();
        assert!(execute(&mut state, json!({"type":"import_index_series","rows":[{"name":"CDI","date":"2024-04-01","value":"0"}]})).is_err());
        assert_eq!(state, before2);
    }

    #[test]
    fn analytics_snapshot_does_not_mutate_document() {
        let mut state = base_state();
        put(&mut state, "investments", json!({"id":"i1","name":"Fundo","symbol":"F1","currency":"BRL","amount":100000,"date":"2024-01-01","accountId":"a","liquidity":"diária","issuer":"E","custodian":"C","assetClass":"Ações"})).unwrap();
        put(&mut state, "indexSeries", point("CDI", "2024-01-01", "100")).unwrap();
        put(&mut state, "indexSeries", point("CDI", "2024-06-01", "105")).unwrap();
        let before = state.clone();
        let snap = execute(&mut state, json!({"type":"snapshot"})).unwrap();
        assert_eq!(state, before, "snapshot/analíticos não podem mutar o documento");
        // Saldos conferem: caixa inicial 10.000.000 sem fluxos; posição 100.000.
        assert_eq!(snap["summary"]["balances"]["a"], json!(10000000));
        assert_eq!(snap["summary"]["investments"], json!(100000));
        assert_eq!(snap["investmentAnalytics"]["benchmarks"]["portfolio"]["cdi"]["available"], true);
        // Segunda leitura idêntica nos analíticos (pureza).
        let snap2 = execute(&mut state, json!({"type":"snapshot"})).unwrap();
        assert_eq!(snap["investmentAnalytics"], snap2["investmentAnalytics"]);
    }

    #[test]
    fn index_series_merge_syncs_by_id_and_updated_at() {
        let local = json!({"indexSeries": [{"id":"p1","name":"CDI","date":"2024-01-01","value":"100","updatedAt":"2026-01-01T00:00:00Z"}]});
        let remote = json!({"indexSeries": [
            {"id":"p1","name":"CDI","date":"2024-01-01","value":"101","updatedAt":"2026-02-01T00:00:00Z"},
            {"id":"p2","name":"IPCA","date":"2024-01-01","value":"50","updatedAt":"2026-01-01T00:00:00Z"},
        ]});
        let (merged, report) = crate::device_sync::merge_documents(&local, &remote).unwrap();
        assert_eq!(merged["indexSeries"].as_array().unwrap().len(), 2);
        let p1 = merged["indexSeries"].as_array().unwrap().iter().find(|r| r["id"] == "p1").unwrap();
        assert_eq!(p1["value"], "101");
        assert_eq!(report["added"], 1);
        assert_eq!(report["updated"], 1);
    }

    #[test]
    fn tax_net_estimate_hand_checked_exempt_taxable_unknown() {
        // Funções puras, conferíveis à mão:
        // bruto +21% isento → líquido +21%, imposto 0.
        assert_eq!(tax_net_ratio(0.21, "exempt", None), Some((0.21, 0.0)));
        assert_eq!(tax_on_gain_cents(21000, "exempt", None), Some(0));
        // Tributável 15% sobre +21% → imposto 3,15% do capital; líquido 17,85%.
        let (net, tax) = tax_net_ratio(0.21, "taxable", Some(1500)).unwrap();
        assert!((net - 0.1785).abs() < 1e-12);
        assert!((tax - 0.0315).abs() < 1e-12);
        // Ganho de 21.000 centavos a 15% → 3.150 de imposto; líquido 17.850.
        assert_eq!(tax_on_gain_cents(21000, "taxable", Some(1500)), Some(3150));
        // Prejuízo: sem imposto nem crédito presumido.
        assert_eq!(tax_net_ratio(-0.10, "taxable", Some(1500)), Some((-0.10, 0.0)));
        assert_eq!(tax_on_gain_cents(-5000, "taxable", Some(1500)), Some(0));
        // Desconhecido e tributável sem alíquota: nada estimado.
        assert_eq!(tax_net_ratio(0.21, "unknown", None), None);
        assert_eq!(tax_net_ratio(0.21, "taxable", None), None);
        assert_eq!(tax_on_gain_cents(21000, "unknown", None), None);

        // Integração: três posições de 100.000 valorizadas a 121.000 (+21%).
        let mut state = base_state();
        for (id, extra) in [
            ("exempt", json!({"taxRegime":"exempt","geography":"Brasil","assetClass":"Renda fixa pública"})),
            ("taxed", json!({"taxRegime":"taxable","taxRateBps":1500,"geography":"Brasil","assetClass":"ETFs BR"})),
            ("unknown", json!({})),
        ] {
            let mut item = json!({"id":id,"name":id,"symbol":id.to_uppercase(),"currency":"BRL","amount":100000,"date":"2024-01-01","accountId":"a","liquidity":"diária"});
            for (k, v) in extra.as_object().unwrap() {
                item[k] = v.clone();
            }
            put(&mut state, "investments", item).unwrap();
            execute(&mut state, json!({"type":"investment_valuation","investmentId":id,"amount":121000,"date":"2025-01-02","source":"corretora-x"})).unwrap();
        }
        let snap = execute(&mut state, json!({"type":"snapshot"})).unwrap();
        let tax = &snap["investmentAnalytics"]["taxation"];
        assert_eq!(tax["isEstimate"], true, "{tax}");
        assert!(tax["label"].as_str().unwrap().contains("não é valor garantido"));
        let pos = |iid: &str| {
            tax["positions"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["investmentId"] == iid)
                .unwrap()
                .clone()
        };
        let exempt = pos("exempt");
        assert_eq!(exempt["available"], true, "{exempt}");
        assert_eq!(exempt["estimatedTaxCents"], json!(0));
        assert_eq!(exempt["netGainCents"], json!(21000));
        assert_eq!(exempt["netTwrBps"], json!(2100));
        let taxed = pos("taxed");
        assert_eq!(taxed["available"], true, "{taxed}");
        assert_eq!(taxed["estimatedTaxCents"], json!(3150));
        assert_eq!(taxed["netGainCents"], json!(17850));
        assert_eq!(taxed["netTwrBps"], json!(1785));
        let unknown = pos("unknown");
        assert_eq!(unknown["taxRegime"], "unknown");
        assert_eq!(unknown["available"], false, "{unknown}");
        assert!(unknown["reason"].as_str().unwrap().contains("desconhecida"));
        assert!(unknown["netGainCents"].is_null());
        // Última atualização: data + origem da avaliação + momento do registro.
        assert_eq!(unknown["lastUpdateDate"], "2025-01-02");
        assert_eq!(unknown["lastUpdateSource"], "corretora-x");
        assert!(unknown["lastUpdateUpdatedAt"].as_str().is_some_and(|t| !t.is_empty()));
        assert!(tax["warnings"].as_array().unwrap().iter().any(|w| w["investmentId"] == "unknown"));
        // Consolidado não é estimado havendo posição desconhecida.
        assert_eq!(tax["portfolio"]["available"], false);
        assert!(tax["portfolio"]["reason"].as_str().unwrap().contains("desconhecida"));
        assert_eq!(tax["counts"]["unknown"], json!(1));
        assert_eq!(tax["counts"]["exempt"], json!(1));
        assert_eq!(tax["counts"]["taxableWithRate"], json!(1));

        // Geografia (Fase 4.5): dimensão de concentração + distribuição.
        let geo_dim = &snap["investmentAnalytics"]["concentration"]["dimensions"]["geography"];
        assert_eq!(geo_dim["available"], true, "{geo_dim}");
        let groups: Vec<(String, i64)> = geo_dim["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| (s(g, "key").to_string(), g["amountBrl"].as_i64().unwrap()))
            .collect();
        assert!(groups.contains(&("Brasil".to_string(), 242000)), "{groups:?}");
        assert!(groups.contains(&("Não informado".to_string(), 121000)), "{groups:?}");
        let dist = snap["investmentDistributionByGeography"].as_array().unwrap();
        assert!(dist.iter().any(|r| r["geography"] == "Brasil" && r["amountBrl"] == json!(242000)), "{dist:?}");

        // Legado sem origem/momento na avaliação: exibido como não
        // informado (null), nunca presumido.
        let mut legacy = base_state();
        put(&mut legacy, "investments", json!({"id":"old","name":"Antigo","symbol":"OLD","currency":"BRL","amount":100000,"date":"2024-01-01","accountId":"a","taxRegime":"exempt"})).unwrap();
        legacy["investmentValuations"] = json!([{"id":"v-old","investmentId":"old","date":"2025-03-01","amount":110000}]);
        legacy["investments"][0]["amount"] = json!(110000);
        let an_old = analytics_of(&legacy);
        let pos_old = an_old["taxation"]["positions"].as_array().unwrap()[0].clone();
        assert_eq!(pos_old["lastUpdateDate"], "2025-03-01");
        assert!(pos_old["lastUpdateSource"].is_null(), "{pos_old}");
        assert!(pos_old["lastUpdateUpdatedAt"].is_null(), "{pos_old}");
    }

    fn comp(symbol: &str, as_of: &str, holdings: Value) -> Value {
        json!({"symbol": symbol, "asOf": as_of, "source": "manual", "holdings": holdings})
    }

    #[test]
    fn fund_composition_validation_import_and_tombstone() {
        let mut state = base_state();
        // Símbolo em minúsculas normaliza; soma parcial (8000) é aceita.
        let snap = put(
            &mut state,
            "fundCompositions",
            json!({"id":"c1","symbol":" wrld11 ","asOf":"2024-06-01","source":"gestora","holdings":[
                {"ticker":"aapl","name":"Apple","weightBps":5000,"country":"Estados Unidos","currency":"usd","sector":"Tecnologia"},
                {"ticker":"MSFT","weightBps":3000},
            ]}),
        )
        .unwrap();
        let saved = &snap["fundCompositions"][0];
        assert_eq!(saved["symbol"], "WRLD11");
        assert_eq!(saved["holdings"][0]["ticker"], "AAPL");
        assert_eq!(saved["holdings"][0]["currency"], "USD");
        assert_eq!(saved["holdings"][1]["country"], "");
        assert!(saved["createdAt"].as_str().is_some());
        assert!(saved["updatedAt"].as_str().is_some());
        assert!(saved.get("visibility").is_none());
        let created = saved["createdAt"].clone();

        let before = state.clone();
        let mut bad = |item: Value| {
            assert!(put(&mut state, "fundCompositions", item).is_err());
            assert_eq!(state, before);
        };
        // Mesmo símbolo+data-base com outro id: duplicado.
        bad(json!({"id":"c2","symbol":"WRLD11","asOf":"2024-06-01","holdings":[{"ticker":"X","weightBps":10000}]}));
        // Ticker duplicado e soma acima de 10000 bps.
        bad(comp("VT", "2024-06-01", json!([{"ticker":"A","weightBps":5000},{"ticker":"a","weightBps":4000}])));
        bad(comp("VT", "2024-06-01", json!([{"ticker":"A","weightBps":6000},{"ticker":"B","weightBps":5000}])));
        // Peso inválido, moeda inválida, data futura, sem posições, símbolo vazio.
        bad(comp("VT", "2024-06-01", json!([{"ticker":"A","weightBps":0}])));
        bad(comp("VT", "2024-06-01", json!([{"ticker":"A","weightBps":10000,"currency":"US"}])));
        bad(comp("VT", "2999-01-01", json!([{"ticker":"A","weightBps":10000}])));
        bad(comp("VT", "2024-06-01", json!([])));
        bad(comp(" ", "2024-06-01", json!([{"ticker":"A","weightBps":10000}])));
        bad(json!({"id":"cx","symbol":"VT","asOf":"2024-06-01","holdings":[{"ticker":"A"}]}));

        // Importação: upsert por símbolo+data preserva id/createdAt; lote
        // inteiro validado antes de gravar (erro não aplica nada).
        let n = import_fund_compositions(
            &mut state,
            &json!({"type":"import_fund_compositions","rows":[
                {"symbol":"WRLD11","asOf":"2024-06-01","holdings":[{"ticker":"NU","weightBps":10000,"country":"Brasil","currency":"BRL","sector":"Bancos"}]},
                {"symbol":"VT","asOf":"2024-06-30","holdings":[{"ticker":"AAPL","weightBps":10000}]},
            ]}),
            None,
            None,
        )
        .unwrap();
        assert_eq!(n, 2);
        let wrld = state["fundCompositions"].as_array().unwrap().iter().find(|r| r["symbol"] == "WRLD11").unwrap();
        assert_eq!(wrld["id"], "c1");
        assert_eq!(wrld["createdAt"], created);
        assert_eq!(wrld["holdings"][0]["ticker"], "NU");
        let before2 = state.clone();
        assert!(import_fund_compositions(
            &mut state,
            &json!({"type":"import_fund_compositions","rows":[
                {"symbol":"AVUV","asOf":"2024-01-01","holdings":[{"ticker":"A","weightBps":10000}]},
                {"symbol":"AVDV","asOf":"2024-01-01","holdings":[{"ticker":"A","weightBps":99999}]},
            ]}),
            None,
            None,
        )
        .is_err());
        assert_eq!(state, before2);

        // Exclusão gera tombstone (sync) como as demais coleções.
        let snap = execute(&mut state, json!({"type":"delete","collection":"fundCompositions","id":"c1"})).unwrap();
        assert!(!snap["fundCompositions"].as_array().unwrap().iter().any(|r| r["id"] == "c1"));
        assert!(state["syncTombstones"].as_array().unwrap().iter().any(|t| t["collection"] == "fundCompositions" && t["recordId"] == "c1"));
    }

    #[test]
    fn look_through_two_funds_hand_checked() {
        // Sobreposição pura, à mão: A{X:6000,Y:4000} × B{X:5000,Z:5000}
        // → min(X)=5000, demais sem par → 5000 bps.
        assert_eq!(
            overlap_bps(
                &[("X".into(), 6000), ("Y".into(), 4000)],
                &[("X".into(), 5000), ("Z".into(), 5000)],
            ),
            5000
        );
        assert_eq!(overlap_bps(&[("X".into(), 10000)], &[("Y".into(), 10000)]), 0);

        let mut state = base_state();
        for (id, symbol, amount) in [
            ("fa", "FUND_A", 100000),
            ("fb", "FUND_B", 200000),
            ("fc", "SEMCOMP", 50000),
        ] {
            put(&mut state, "investments", json!({"id":id,"name":id,"symbol":symbol,"currency":"BRL","amount":amount,"date":"2024-01-01","accountId":"a","taxRegime":"exempt"})).unwrap();
        }
        put(&mut state, "fundCompositions", json!({"id":"ca","symbol":"fund_a","asOf":"2024-06-01","source":"gestora-a","holdings":[
            {"ticker":"AAA","name":"Alfa","weightBps":6000,"country":"Estados Unidos","currency":"USD","sector":"Tecnologia"},
            {"ticker":"BBB","name":"Beta","weightBps":4000,"country":"Brasil","currency":"BRL","sector":"Bancos"},
        ]})).unwrap();
        // Composição mais antiga do mesmo fundo não vence a mais recente.
        put(&mut state, "fundCompositions", json!({"id":"ca-old","symbol":"FUND_A","asOf":"2024-01-01","holdings":[{"ticker":"ZZZ","weightBps":10000}]})).unwrap();
        put(&mut state, "fundCompositions", json!({"id":"cb","symbol":"FUND_B","asOf":"2024-06-01","source":"gestora-b","holdings":[
            {"ticker":"AAA","name":"Alfa","weightBps":5000,"country":"Estados Unidos","currency":"USD","sector":"Tecnologia"},
            {"ticker":"CCC","name":"Gama","weightBps":5000,"country":"Canadá","currency":"CAD","sector":"Energia"},
        ]})).unwrap();

        let before = state.clone();
        let snap = execute(&mut state, json!({"type":"snapshot"})).unwrap();
        assert_eq!(state, before, "analíticos são somente leitura");
        let lt = &snap["investmentAnalytics"]["lookThrough"];
        assert_eq!(lt["available"], true, "{lt}");
        // À mão: AAA 100000×60% + 200000×50% = 160000; CCC 100000; BBB 40000.
        // Coberto = 300000 de 350000 investidos.
        assert_eq!(lt["coveredBrl"], json!(300000));
        assert_eq!(lt["unmatchedBrl"], json!(50000));
        assert_eq!(lt["totalInvestmentsBrl"], json!(350000));
        assert_eq!(lt["coverageBpsOfInvestments"], json!(8571));
        let top = lt["topHoldings"].as_array().unwrap();
        assert_eq!(top[0]["ticker"], "AAA");
        assert_eq!(top[0]["amountBrl"], json!(160000));
        assert_eq!(top[0]["shareOfCoveredBps"], json!(5333));
        assert_eq!(top[1]["ticker"], "CCC");
        assert_eq!(top[1]["amountBrl"], json!(100000));
        assert_eq!(top[2]["amountBrl"], json!(40000));
        // Exposições por país/moeda/setor sobre a parcela coberta.
        let by_country: Vec<(String, i64)> = lt["byCountry"].as_array().unwrap().iter()
            .map(|g| (s(g, "key").to_string(), g["amountBrl"].as_i64().unwrap())).collect();
        assert_eq!(by_country, vec![
            ("Estados Unidos".to_string(), 160000),
            ("Canadá".to_string(), 100000),
            ("Brasil".to_string(), 40000),
        ]);
        let by_currency: Vec<(String, i64)> = lt["byCurrency"].as_array().unwrap().iter()
            .map(|g| (s(g, "key").to_string(), g["amountBrl"].as_i64().unwrap())).collect();
        assert!(by_currency.contains(&("USD".to_string(), 160000)), "{by_currency:?}");
        assert!(by_currency.contains(&("CAD".to_string(), 100000)), "{by_currency:?}");
        let by_sector: Vec<(String, i64)> = lt["bySector"].as_array().unwrap().iter()
            .map(|g| (s(g, "key").to_string(), g["amountBrl"].as_i64().unwrap())).collect();
        assert!(by_sector.contains(&("Tecnologia".to_string(), 160000)), "{by_sector:?}");
        assert!(by_sector.contains(&("Bancos".to_string(), 40000)), "{by_sector:?}");
        // Sobreposição FUND_A × FUND_B = min(AAA 6000, 5000) = 5000 bps.
        let pairs = lt["overlapMatrix"]["pairs"].as_array().unwrap();
        assert_eq!(pairs.len(), 1, "{pairs:?}");
        assert_eq!(pairs[0]["aSymbol"], "FUND_A");
        assert_eq!(pairs[0]["bSymbol"], "FUND_B");
        assert_eq!(pairs[0]["overlapBps"], json!(5000));
        assert_eq!(pairs[0]["commonHoldings"], json!(1));
        // Diversificação efetiva sobre o coberto: HHI dos pesos
        // 160/300, 100/300, 40/300 → 4133 bps; efetivos = 10000/4133 ≈ 2,42.
        let div = &lt["diversification"];
        assert_eq!(div["available"], true, "{div}");
        assert_eq!(div["hhiBps"], json!(4133));
        assert_eq!(div["holdingsCount"], json!(3));
        assert!((div["effectiveHoldings"].as_f64().unwrap() - 2.42).abs() < 1e-9, "{div}");
        // Posição sem composição: quantificada à parte, com motivo.
        let fc = lt["funds"].as_array().unwrap().iter().find(|f| f["investmentId"] == "fc").unwrap();
        assert_eq!(fc["compositionFound"], false);
        assert!(fc["reason"].as_str().unwrap().contains("composição"));
        // A composição vigente de FUND_A é a de 2024-06-01 (gestora-a).
        let fa = lt["funds"].as_array().unwrap().iter().find(|f| f["investmentId"] == "fa").unwrap();
        assert_eq!(fa["compositionAsOf"], "2024-06-01");
        assert_eq!(fa["compositionSource"], "gestora-a");
    }

    #[test]
    fn look_through_unavailable_without_registered_composition() {
        let mut state = base_state();
        put(&mut state, "investments", json!({"id":"i1","name":"ETF global","symbol":"VT","currency":"BRL","amount":100000,"date":"2024-01-01","accountId":"a","taxRegime":"exempt"})).unwrap();
        let an = analytics_of(&state);
        let lt = &an["lookThrough"];
        assert_eq!(lt["available"], false, "{lt}");
        assert!(lt["reason"].as_str().unwrap().contains("Nenhuma composição"), "{lt}");
        assert!(lt["topHoldings"].as_array().unwrap().is_empty());
        assert_eq!(lt["diversification"]["available"], false);
        assert!(lt["diversification"]["effectiveHoldings"].is_null());
        let fund = &lt["funds"].as_array().unwrap()[0];
        assert_eq!(fund["compositionFound"], false);
        assert!(fund["reason"].as_str().unwrap().contains("composição"));

        // Carteira vazia também é indisponível com motivo (sem número).
        let empty = analytics_of(&base_state());
        assert_eq!(empty["lookThrough"]["available"], false);
        assert!(empty["lookThrough"]["reason"].as_str().unwrap().contains("Nenhum investimento"));
        assert_eq!(empty["taxation"]["available"], false);
    }

    #[test]
    fn delete_index_series_generates_tombstone() {
        let mut state = base_state();
        put(&mut state, "indexSeries", point("IPCA", "2024-01-01", "100")).unwrap();
        let id = state["indexSeries"][0]["id"].as_str().unwrap().to_string();
        let snap = execute(&mut state, json!({"type":"delete","collection":"indexSeries","id":id})).unwrap();
        assert_eq!(snap["indexSeries"].as_array().unwrap().len(), 0);
        assert!(state["syncTombstones"].as_array().unwrap().iter().any(|t| t["collection"] == "indexSeries" && t["recordId"] == id));
    }
}
