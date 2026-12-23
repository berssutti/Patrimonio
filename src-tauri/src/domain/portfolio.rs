use super::*;
type R<T> = Result<T, String>;
const SCALE: i128 = 100_000_000;
fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn currency(v: &Value) -> &str {
    v["currency"].as_str().unwrap_or("BRL")
}
pub(super) const CURRENCY_ERROR: &str =
    "Moeda inválida: use um código ISO 4217 de três letras (ex.: BRL, USD, EUR, GBP).";
/// Normaliza um código de moeda para maiúsculas; aceita qualquer código
/// ISO 4217 de três letras (Fase 3.5), não apenas BRL/USD/EUR.
pub(super) fn normalize_currency_code(raw: &str) -> Option<String> {
    let code = raw.trim().to_ascii_uppercase();
    if code.len() == 3 && code.bytes().all(|b| b.is_ascii_alphabetic()) {
        Some(code)
    } else {
        None
    }
}
#[allow(dead_code)]
pub(super) fn valid_currency_code(code: &str) -> bool {
    normalize_currency_code(code).is_some()
}
/// Valida e grava `v["currency"]` normalizado (maiúsculas, três letras);
/// ausente/nulo assume BRL (padrão mantido).
pub(super) fn normalize_currency_field(v: &mut Value) -> R<String> {
    if v["currency"].is_null() {
        v["currency"] = json!("BRL");
        return Ok("BRL".into());
    }
    let code = v["currency"]
        .as_str()
        .and_then(normalize_currency_code)
        .ok_or(CURRENCY_ERROR)?;
    v["currency"] = json!(code.clone());
    Ok(code)
}
fn normalized_stored_currency(v: &Value) -> String {
    normalize_currency_code(currency(v)).unwrap_or_else(|| currency(v).to_string())
}

/// Taxonomia sugerida de classes de ativo (Fase 4.5). O backend aceita
/// estes valores **e** texto livre não vazio em `assetClass` (campo
/// "Outro" na interface); a lista é apenas sugestão de UI/documentação.
#[allow(dead_code)]
pub(super) const ASSET_CLASS_SUGGESTIONS: &[&str] = &[
    "Renda fixa pública",
    "Renda fixa privada",
    "Ações BR",
    "FIIs",
    "ETFs BR",
    "ETFs internacionais",
    "Previdência",
    "Cripto",
    "Imóveis",
    "Outros",
];

/// Texto limpo (espaços colapsados) para rótulos livres curtos.
pub(super) fn clean_label(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn fold_label(text: &str) -> String {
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

/// Regime de tributação efetivo (Fase 4.4): ausente/inválido em registro
/// legado significa `unknown` — nunca se presume isenção.
pub(super) fn effective_tax_regime(v: &Value) -> &'static str {
    match v["taxRegime"].as_str() {
        Some(raw) => match fold_label(raw.trim()).as_str() {
            "exempt" | "isento" | "isenta" => "exempt",
            "taxable" | "tributavel" => "taxable",
            _ => "unknown",
        },
        None => "unknown",
    }
}

/// Alíquota efetiva em bps (inteiro 0–10000), tolerante a legado numérico.
pub(super) fn effective_tax_rate_bps(v: &Value) -> Option<i64> {
    let raw = &v["taxRateBps"];
    let n = raw.as_i64().or_else(|| {
        raw.as_f64().and_then(|f| {
            if f.fract() == 0.0 && f >= i64::MIN as f64 && f <= i64::MAX as f64 {
                Some(f as i64)
            } else {
                None
            }
        })
    })?;
    if (0..=10000).contains(&n) { Some(n) } else { None }
}

/// Geografia efetiva (Fase 4.5): texto limpo ou "Não informado" (legado).
pub(super) fn effective_geography(v: &Value) -> String {
    let geo = clean_label(s(v, "geography"));
    if geo.is_empty() { "Não informado".into() } else { geo }
}

/// Normaliza os campos estruturados de investimento (Fases 4.4/4.5):
/// `taxRegime` (`exempt`/`taxable`/`unknown`, ausente → `unknown`),
/// `taxRateBps` opcional em bps, `taxationNotes`, `geography` e
/// `assetClass` (sugerida, texto livre aceito). O campo legado livre
/// `taxation` migra para `taxationNotes` quando este está ausente.
pub(super) fn normalize_investment_fields(v: &mut Value) -> R<()> {
    if !v.is_object() {
        return Err("Investimento inválido".into());
    }
    // Migração do campo livre legado `taxation` → `taxationNotes`.
    if v.get("taxationNotes").map(|x| x.is_null()).unwrap_or(true) {
        if let Some(legacy) = v.get("taxation").and_then(Value::as_str) {
            let cleaned = clean_label(legacy);
            if !cleaned.is_empty() {
                v["taxationNotes"] = json!(cleaned);
            }
        }
    }
    if let Some(obj) = v.as_object_mut() {
        obj.remove("taxation");
    }
    let regime = match v.get("taxRegime").cloned() {
        None | Some(Value::Null) => "unknown",
        Some(Value::String(text)) => match fold_label(text.trim()).as_str() {
            "" | "unknown" | "desconhecido" | "desconhecida" => "unknown",
            "exempt" | "isento" | "isenta" => "exempt",
            "taxable" | "tributavel" => "taxable",
            _ => {
                return Err(
                    "Regime de tributação inválido (taxRegime: exempt, taxable ou unknown)"
                        .into(),
                )
            }
        },
        Some(_) => {
            return Err(
                "Regime de tributação inválido (taxRegime: exempt, taxable ou unknown)".into(),
            )
        }
    };
    let rate: Option<i64> = match v.get("taxRateBps").cloned() {
        None | Some(Value::Null) => None,
        Some(raw) => {
            let n = raw.as_i64().or_else(|| {
                raw.as_f64().and_then(|f| {
                    if f.fract() == 0.0 && f >= i64::MIN as f64 && f <= i64::MAX as f64 {
                        Some(f as i64)
                    } else {
                        None
                    }
                })
            });
            match n {
                Some(n) if (0..=10000).contains(&n) => Some(n),
                _ => {
                    return Err(
                        "Alíquota de tributação inválida (taxRateBps inteiro em bps, 0 a 10000)"
                            .into(),
                    )
                }
            }
        }
    };
    v["taxRegime"] = json!(regime);
    match regime {
        "exempt" => {
            if rate.map(|n| n > 0).unwrap_or(false) {
                return Err(
                    "Investimento isento não tem alíquota de imposto (taxRateBps)".into(),
                );
            }
            v["taxRateBps"] = json!(0);
        }
        "taxable" => match rate {
            Some(0) => {
                return Err(
                    "Alíquota de tributação deve ser positiva para investimento tributável"
                        .into(),
                )
            }
            Some(n) => v["taxRateBps"] = json!(n),
            None => {
                if let Some(obj) = v.as_object_mut() {
                    obj.remove("taxRateBps");
                }
            }
        },
        _ => {
            if rate.map(|n| n > 0).unwrap_or(false) {
                return Err(
                    "Defina taxRegime como taxable para informar a alíquota (taxRateBps)".into(),
                );
            }
            if let Some(obj) = v.as_object_mut() {
                obj.remove("taxRateBps");
            }
        }
    }
    match v.get("taxationNotes").cloned() {
        None | Some(Value::Null) => {
            if let Some(obj) = v.as_object_mut() {
                obj.remove("taxationNotes");
            }
        }
        Some(Value::String(text)) => {
            let cleaned = clean_label(&text);
            if cleaned.chars().count() > 500 {
                return Err("Observação de tributação deve ter no máximo 500 caracteres".into());
            }
            if cleaned.is_empty() {
                if let Some(obj) = v.as_object_mut() {
                    obj.remove("taxationNotes");
                }
            } else {
                v["taxationNotes"] = json!(cleaned);
            }
        }
        Some(_) => return Err("Observação de tributação inválida".into()),
    }
    match v.get("geography").cloned() {
        None | Some(Value::Null) => {
            if let Some(obj) = v.as_object_mut() {
                obj.remove("geography");
            }
        }
        Some(Value::String(text)) => {
            let cleaned = clean_label(&text);
            if cleaned.chars().count() > 60 {
                return Err("Exposição geográfica deve ter no máximo 60 caracteres".into());
            }
            if cleaned.is_empty() {
                if let Some(obj) = v.as_object_mut() {
                    obj.remove("geography");
                }
            } else {
                v["geography"] = json!(cleaned);
            }
        }
        Some(_) => return Err("Exposição geográfica inválida".into()),
    }
    match v.get("assetClass").cloned() {
        None | Some(Value::Null) => {}
        Some(Value::String(text)) => {
            let cleaned = clean_label(&text);
            if cleaned.chars().count() > 60 {
                return Err("Classe do ativo deve ter no máximo 60 caracteres".into());
            }
            if cleaned.is_empty() {
                if let Some(obj) = v.as_object_mut() {
                    obj.remove("assetClass");
                }
            } else {
                v["assetClass"] = json!(cleaned);
            }
        }
        Some(_) => return Err("Classe do ativo inválida".into()),
    }
    Ok(())
}
fn today() -> String {
    chrono::Local::now().date_naive().to_string()
}
fn date(d: &str) -> R<()> {
    let parsed = NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| "Data inválida")?;
    if parsed.to_string() != d || d > today().as_str() {
        return Err("Informe data válida até hoje".into());
    }
    Ok(())
}
fn uid() -> String {
    Uuid::new_v4().to_string()
}
fn decimal(x: &str) -> R<i128> {
    let (a, b) = x.split_once('.').unwrap_or((x, ""));
    if a.is_empty() || b.len() > 8 || !a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit()) {
        return Err("Decimal inválido (até 8 casas)".into());
    }
    format!("{a}{b:0<8}")
        .parse::<i128>()
        .ok()
        .filter(|v| *v <= 1_000_000_000_000_000_000_000)
        .ok_or("Decimal fora do limite".into())
}
fn fmt(n: i128) -> String {
    format!("{}.{:08}", n / SCALE, n % SCALE)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}
fn mul(a: i128, b: i128, den: i128) -> R<i128> {
    let n = a.checked_mul(b).ok_or("Valor excessivo")?;
    let adj = if n < 0 { -den / 2 } else { den / 2 };
    n.checked_add(adj)
        .and_then(|x| x.checked_div(den))
        .ok_or("Valor excessivo".into())
}
fn money(n: i128) -> R<i64> {
    if n.unsigned_abs() > 9_007_199_254_740_991 {
        return Err("Valor fora do limite".into());
    }
    Ok(n as i64)
}
fn value(q: i128, p: i128) -> R<i64> {
    money(mul(q, p, SCALE * SCALE / 100)?)
}
fn convert(n: i64, r: i128) -> R<i64> {
    money(mul(n as i128, r, SCALE)?)
}
fn latest<'a>(state: &'a Value, table: &str, key: &str, x: &str, d: &str) -> Option<&'a Value> {
    array(state, table)
        .iter()
        .filter(|v| s(v, key) == x && s(v, "date") <= d)
        .max_by_key(|v| s(v, "date"))
}
fn quote(state: &Value, c: &str, d: &str) -> R<Option<i128>> {
    let code = normalize_currency_code(c).unwrap_or_else(|| c.to_string());
    if code == "BRL" {
        return Ok(Some(SCALE));
    }
    latest(state, "rates", "currency", &code, d)
        .map(|v| decimal(s(v, "rate")))
        .transpose()
}
/// Cotação (escala 1e8) de `currency` para BRL na data, quando registrada
/// manualmente em `rates`; `None` significa ausência de cotação (total parcial).
#[allow(dead_code)]
pub(super) fn exchange_rate(state: &Value, currency: &str, date: &str) -> R<Option<i128>> {
    quote(state, currency, date)
}
/// Data da cotação mais recente de `currency` até `date`, quando houver.
pub(super) fn exchange_rate_date(state: &Value, currency: &str, date: &str) -> Option<String> {
    let code = normalize_currency_code(currency).unwrap_or_else(|| currency.to_string());
    if code == "BRL" {
        return Some(date.to_string());
    }
    latest(state, "rates", "currency", &code, date).map(|v| s(v, "date").to_string())
}
/// Converte um valor em centavos da moeda informada para centavos BRL pela
/// cotação da data; `None` quando não há cotação registrada.
pub(super) fn convert_amount(
    state: &Value,
    currency: &str,
    date: &str,
    amount: i64,
) -> R<Option<i64>> {
    quote(state, currency, date)?
        .map(|r| convert(amount, r))
        .transpose()
}
/// Converte centavos BRL para centavos da moeda informada pela cotação da
/// data (inversa de `convert_amount`); `None` sem cotação registrada.
pub(super) fn convert_brl_to_currency(
    state: &Value,
    currency: &str,
    date: &str,
    amount_brl: i64,
) -> R<Option<i64>> {
    match quote(state, currency, date)? {
        Some(rate) if rate > 0 => Ok(Some(money(mul(amount_brl as i128, SCALE, rate)?)?)),
        _ => Ok(None),
    }
}
fn push(state: &mut Value, k: &str, v: Value) {
    state[k].as_array_mut().unwrap().push(v)
}
fn prepare(v: &mut Value) -> R<()> {
    if s(v, "date").is_empty() {
        v["date"] = json!(today())
    }
    date(s(v, "date"))?;
    normalize_currency_field(v)?;
    if !s(v, "quantity").is_empty() || !s(v, "price").is_empty() {
        let q = decimal(s(v, "quantity"))?;
        let p = decimal(s(v, "price"))?;
        if p == 0 || s(v, "symbol").trim().is_empty() {
            return Err("Informe código e preço positivo".into());
        }
        let calculated = value(q, p)?;
        if !v["amount"].is_null() && v["amount"] != calculated {
            return Err("Valor total diverge de quantidade vezes preço".into());
        }
        v["amount"] = json!(calculated);
    }
    if !s(v, "averageCost").is_empty() {
        decimal(s(v, "averageCost"))?;
    }
    money(
        v["amount"]
            .as_i64()
            .filter(|n| *n >= 0)
            .ok_or("Valor inválido")? as i128,
    )?;
    Ok(())
}
fn key(v: &Value) -> [String; 4] {
    ["memberId", "accountId", "custodian", "symbol"].map(|k| s(v, k).trim().to_uppercase())
}
fn refs(state: &Value, v: &Value) -> R<()> {
    for (k, t) in [
        ("memberId", "members"),
        ("accountId", "accounts"),
        ("goalId", "goals"),
    ] {
        if !s(v, k).is_empty() && !exists(state, t, s(v, k)) {
            return Err(format!("Referência inválida: {k}"));
        }
    }
    Ok(())
}
pub(super) fn validate(state: &Value, table: &str, v: &mut Value) -> R<()> {
    if table == "accounts" {
        let code = normalize_currency_field(v)?;
        if array(state, table)
            .iter()
            .any(|a| id(a) == id(v) && normalized_stored_currency(a) != code)
        {
            return Err("A moeda de uma conta existente é fixa".into());
        }
        // Fase 3.3: campos de financiamento/empréstimo (`loan*`) validados e
        // normalizados aqui; contas comuns têm os campos removidos.
        super::amortization::normalize_loan_account(state, v)?;
    }
    if table == "investments" {
        // Fases 4.4/4.5: tributação estruturada, geografia e taxonomia.
        normalize_investment_fields(v)?;
        prepare(v)?;
        refs(state, v)?;
        for old in array(state, table) {
            if id(old) == id(v) {
                if currency(old) != currency(v)
                    || old["quantity"] != v["quantity"]
                    || old["price"] != v["price"]
                {
                    return Err("Use uma operação para alterar a posição".into());
                }
            } else if !s(v, "symbol").is_empty() && key(old) == key(v) {
                return Err("Posição já cadastrada".into());
            }
            if !s(v, "symbol").is_empty()
                && s(old, "symbol") == s(v, "symbol")
                && currency(old) != currency(v)
            {
                return Err("Código já usado em outra moeda".into());
            }
        }
    }
    Ok(())
}
pub(super) fn record(state: &mut Value, v: &Value, flow: Value) {
    // Fase 4.4: toda avaliação registra origem (`source`, padrão `manual`
    // quando a posição não declara outra) e `updatedAt` do registro.
    // Avaliações antigas sem esses campos continuam válidas (a UI/os
    // analíticos exibem “não informada” para elas).
    let source = {
        let cleaned = clean_label(s(v, "source"));
        if cleaned.is_empty() {
            "manual".to_owned()
        } else {
            cleaned.chars().take(120).collect::<String>()
        }
    };
    push(
        state,
        "investmentValuations",
        json!({"id":uid(),"investmentId":id(v),"date":v["date"],"amount":v["amount"],"price":v["price"],"priceDate":v["priceDate"],"quantity":v["quantity"],"averageCost":v["averageCost"],"flow":flow,"source":source,"updatedAt":chrono::Utc::now().to_rfc3339(),"batch":v["batch"]}),
    );
}
fn put_series(state: &mut Value, table: &str, mut v: Value) -> R<()> {
    date(s(&v, "date"))?;
    if id(&v).is_empty() {
        v["id"] = json!(uid())
    }
    if table == "assets" {
        let asset_currency = normalize_currency_field(&mut v)?;
        refs(state, &v)?;
        if !matches!(s(&v, "kind"), "asset" | "liability") || s(&v, "name").trim().is_empty() {
            return Err("Bem ou dívida inválido".into());
        }
        // Fase 1: vencimento opcional (usado em "próximos vencimentos").
        // `date()` rejeita datas futuras (avaliações), então valida-se aqui.
        if !v["dueDate"].is_null() {
            let due = v["dueDate"]
                .as_str()
                .ok_or("Data de vencimento da dívida inválida")?;
            let parsed = NaiveDate::parse_from_str(due, "%Y-%m-%d")
                .map_err(|_| "Data de vencimento da dívida inválida")?;
            if parsed.to_string() != due {
                return Err("Data de vencimento da dívida inválida".into());
            }
            if s(&v, "kind") != "liability" {
                return Err("Somente dívidas possuem data de vencimento".into());
            }
        }
        money(
            v["amount"]
                .as_i64()
                .filter(|x| *x >= 0)
                .ok_or("Valor inválido")? as i128,
        )?;
        if !s(&v, "assetId").is_empty()
            && (s(&v, "kind") != "liability" || s(&v, "assetId") == id(&v))
        {
            return Err("Vínculo de dívida inválido".into());
        }
        if !s(&v, "assetId").is_empty()
            && !array(state, table)
                .iter()
                .any(|a| a["kind"] == "asset" && a["id"] == v["assetId"])
        {
            return Err("Bem vinculado inválido".into());
        }
        if array(state, table).iter().any(|a| {
            id(a) == id(&v) && (normalized_stored_currency(a) != asset_currency || a["kind"] != v["kind"])
        }) {
            return Err("Moeda e tipo são fixos".into());
        }
    } else {
        let (k, f) = if table == "prices" {
            ("symbol", "price")
        } else {
            ("currency", "rate")
        };
        if k == "currency" {
            // Fase 3.5: qualquer código ISO 4217 (exceto BRL, cuja cotação
            // para si mesma é sempre 1) pode ter cotação manual em `rates`.
            let code = normalize_currency_field(&mut v)?;
            if code == "BRL" {
                return Err(
                    "Cotação cambial para BRL não é necessária: a taxa BRL/BRL é fixa em 1."
                        .into(),
                );
            }
        }
        if s(&v, k).trim().is_empty() || decimal(s(&v, f))? == 0 {
            return Err("Cotação inválida".into());
        }
    }
    let k = match table {
        "assets" => "id",
        "prices" => "symbol",
        _ => "currency",
    };
    state[table]
        .as_array_mut()
        .unwrap()
        .retain(|a| a[k] != v[k] || a["date"] != v["date"]);
    push(state, table, v);
    Ok(())
}
mod positions;
mod transfers;
pub(super) fn handle(state: &mut Value, a: &Value) -> R<bool> {
    match s(a, "type") {
        "investment_transfer" | "investment_valuation" => transfers::apply(state, a)?,
        "import_positions" | "undo_positions" => positions::apply(state, a)?,
        "put" if matches!(s(a, "collection"), "assets" | "prices" | "rates") => {
            put_series(state, s(a, "collection"), a["item"].clone())?
        }
        _ => return Ok(false),
    }
    Ok(true)
}
fn marked(state: &Value, v: &Value, event: &Value, d: &str) -> R<(i64, String, String)> {
    let mut p = s(event, "price");
    let mut pd = event["priceDate"].as_str().unwrap_or(s(event, "date"));
    let q = s(event, "quantity");
    if !q.is_empty() {
        if let Some(pr) = latest(state, "prices", "symbol", s(v, "symbol"), d) {
            if s(pr, "date") >= pd {
                p = s(pr, "price");
                pd = s(pr, "date")
            }
        }
        if !p.is_empty() {
            return Ok((value(decimal(q)?, decimal(p)?)?, p.into(), pd.into()));
        }
    }
    Ok((event["amount"].as_i64().unwrap_or(0), p.into(), pd.into()))
}
fn unknown() -> Value {
    json!({"gain":null,"twr":null,"xirr":null,"reason":"Histórico ou câmbio insuficiente"})
}
fn performance(state: &Value, v: &Value, events: &[&Value], end: &str, closing: i64) -> R<Value> {
    let start = events
        .iter()
        .rposition(|e| e["flow"]["reset"] == true)
        .unwrap_or(0);
    let events = &events[start..];
    let Some(first) = events.first() else {
        return Ok(unknown());
    };
    let d = s(first, "date");
    // A legacy valuation without flow metadata cannot distinguish deposits from gains.
    if events.iter().any(|e| e.get("flow").is_none())
        && array(state, "transactions").iter().any(|t| {
            t["investmentId"] == v["id"]
                && s(t, "date") <= end
                && s(t, "date") >= d
                && t.get("portfolioV2").is_none()
        })
    {
        return Ok(unknown());
    }
    let Some(initial_rate) = quote(state, currency(v), d)? else {
        return Ok(unknown());
    };
    let opening = convert(first["amount"].as_i64().unwrap_or(0), initial_rate)?;
    let mut daily = BTreeMap::<String, i64>::new();
    let mut fx = 0;
    let mut last_rate = initial_rate;
    let mut prev = *first;
    for event in events.iter().skip(1) {
        let day = s(event, "date");
        let Some(r) = quote(state, currency(v), day)? else {
            return Ok(unknown());
        };
        let flow = &event["flow"];
        let before = marked(state, v, prev, day)?.0;
        let boundary = if flow["amount"].is_number() {
            before
        } else {
            event["amount"].as_i64().unwrap_or(0)
        };
        fx = add(fx, convert(boundary, r - last_rate)?)?;
        if let Some(amount) = flow["amount"].as_i64() {
            let effective = if s(flow, "rate").is_empty() {
                r
            } else {
                decimal(s(flow, "rate"))?
            };
            let net = daily.entry(day.to_string()).or_default();
            *net = add(*net, convert(amount, effective)?)?;
        }
        last_rate = r;
        prev = event;
    }
    let end_rate = quote(state, currency(v), end)?.unwrap_or(last_rate);
    fx = add(
        fx,
        convert(marked(state, v, prev, end)?.0, end_rate - last_rate)?,
    )?;
    // A date has one closing valuation. Count distributions, costs and
    // changes in quantity once, even when several events share that date.
    let mut flows = Vec::with_capacity(daily.len());
    for (day, net) in daily {
        let ev = events
            .iter()
            .rev()
            .find(|e| s(e, "date") == day)
            .ok_or("Avaliação ausente")?;
        let rate = quote(state, currency(v), &day)?.ok_or("Câmbio ausente")?;
        let after = convert(marked(state, v, ev, &day)?.0, rate)?;
        flows.push((day, net, Some(add(after, -net)?)));
    }
    let mut result = crate::returns::performance(d, end, opening, closing, &flows);
    result["start"] = json!(d);
    result["opening"] = json!(opening);
    result["flows"] = json!(flows);
    result["fxGain"] = json!(fx);
    if let Some(g) = result["gain"].as_i64() {
        result["priceGain"] = json!(add(g, -fx)?)
    }
    Ok(result)
}
fn combined(state: &Value, rows: &[Value], end: &str) -> R<Value> {
    let items: Vec<_> = rows.iter().filter(|r| r["kind"] == "investment").collect();
    if items.len() == 1 {
        return Ok(items[0]["performance"].clone());
    }
    if items.is_empty() || items.iter().any(|r| r["performance"]["opening"].is_null()) {
        return Ok(unknown());
    }
    let start = items
        .iter()
        .map(|r| s(&r["performance"], "start"))
        .min()
        .unwrap();
    let (mut opening, mut closing) = (0, 0);
    let mut flows: Vec<(String, i64, Option<i64>)> = vec![];
    for r in &items {
        let p = &r["performance"];
        let a = p["opening"].as_i64().unwrap();
        if s(p, "start") == start {
            opening = add(opening, a)?
        } else {
            flows.push((s(p, "start").to_owned(), a, None))
        }
        closing = add(closing, r["brl"].as_i64().unwrap())?;
        for f in array(p, "flows") {
            flows.push((
                f[0].as_str().unwrap().to_owned(),
                f[1].as_i64().unwrap(),
                None,
            ))
        }
    }
    // Consolidate flows per day, valuing the other positions at the same boundary.
    let mut daily = BTreeMap::<String, i64>::new();
    for (day, n, _) in flows {
        let net = daily.entry(day).or_default();
        *net = add(*net, n)?;
    }
    let mut flows = vec![];
    for (day, n) in daily {
        let mut boundary = 0;
        for r in &items {
            let p = &r["performance"];
            if s(p, "start") > day.as_str() || (s(p, "start") == day && day != start) {
                continue;
            }
            let before = if let Some(f) = array(p, "flows").iter().find(|x| x[0] == day) {
                f[2].as_i64()
            } else if let Some(ev) =
                latest(state, "investmentValuations", "investmentId", id(r), &day)
            {
                let amount = marked(state, r, ev, &day)?.0;
                quote(state, currency(r), &day)?
                    .map(|rate| convert(amount, rate))
                    .transpose()?
            } else {
                None
            };
            let Some(before) = before else {
                return Ok(unknown());
            };
            boundary = add(boundary, before)?;
        }
        flows.push((day, n, Some(boundary)));
    }
    Ok(crate::returns::performance(
        start, end, opening, closing, &flows,
    ))
}
pub(super) fn report(
    state: &Value,
    d: &str,
    balances: &HashMap<String, i64>,
    metrics: bool,
) -> R<Value> {
    date(d)?;
    let mut rows = vec![];
    // Fase 3.3: passivos manuais vinculados a um financiamento saem dos
    // totais — só o saldo devedor calculado da conta `loan` conta.
    let linked_liabilities: HashMap<String, String> = array(state, "accounts")
        .iter()
        .filter(|a| a["type"].as_str() == Some("loan"))
        .filter_map(|a| {
            let link = a["loanLiabilityId"].as_str().filter(|s| !s.is_empty())?;
            Some((link.to_owned(), id(a).to_owned()))
        })
        .collect();
    let (mut assets, mut debts, mut invested, mut cash) = (0, 0, 0, 0);
    let mut partial = false;
    for table in ["accounts", "investments", "assets"] {
        let mut seen = HashSet::new();
        for source in array(state, table) {
            if !seen.insert(id(source)) {
                continue;
            }
            let mut row = source.clone();
            let mut events = vec![];
            match table {
                "accounts" => {
                    if source["type"].as_str() == Some("loan") {
                        // Saldo devedor calculado na data consultada (nunca o
                        // saldo de lançamentos, que a conta `loan` não tem).
                        row["kind"] = json!("loan");
                        let outstanding = super::amortization::loan_terms(source)
                            .map(|t| {
                                let at = NaiveDate::parse_from_str(d, "%Y-%m-%d")
                                    .unwrap_or(t.start);
                                super::amortization::outstanding_at(&t, at)
                            })
                            .unwrap_or(0);
                        row["amount"] = json!(outstanding);
                        row["outstandingBalance"] = json!(outstanding);
                    } else {
                        row["kind"] = json!("account");
                        row["amount"] = json!(balances.get(id(source)).copied().unwrap_or(0));
                    }
                }
                "assets" => {
                    let Some(a) = latest(state, table, "id", id(source), d) else {
                        continue;
                    };
                    row = a.clone();
                    row["priceDate"] = a["date"].clone();
                    if a["kind"].as_str() == Some("liability") {
                        if let Some(loan_id) = linked_liabilities.get(id(a)) {
                            row["linkedLoanAccountId"] = json!(loan_id);
                            row["excludedFromTotals"] = json!(true);
                        }
                    }
                }
                _ => {
                    events = array(state, "investmentValuations")
                        .iter()
                        .filter(|e| e["investmentId"] == source["id"] && s(e, "date") <= d)
                        .collect();
                    events.sort_by_key(|e| s(e, "date"));
                    if let Some(ev) = events.last() {
                        let (amount, p, pd) = marked(state, source, ev, d)?;
                        row["amount"] = json!(amount);
                        row["price"] = json!(p);
                        row["priceDate"] = json!(pd);
                        row["quantity"] = ev["quantity"].clone();
                        row["averageCost"] = ev["averageCost"].clone();
                    } else if array(state, "investmentValuations")
                        .iter()
                        .any(|e| e["investmentId"] == source["id"])
                    {
                        continue;
                    }
                    row["kind"] = json!("investment");
                }
            }
            let c = currency(&row).to_string();
            row["currency"] = json!(c);
            if let Some(r) = quote(state, &c, d)? {
                let amount = row["amount"].as_i64().ok_or("Valor ausente")?;
                let brl = convert(amount, r)?;
                row["brl"] = json!(brl);
                if let Some(q) = latest(state, "rates", "currency", &c, d) {
                    row["rateDate"] = q["date"].clone()
                }
                if row["excludedFromTotals"] == true {
                    // Passivo manual vinculado a financiamento: já contado
                    // pelo saldo devedor da conta `loan`; fora dos totais.
                } else if row["kind"] == "liability" || row["kind"] == "loan" || brl < 0 {
                    debts = add(debts, brl.abs())?
                } else {
                    assets = add(assets, brl)?
                }
                // Financiamento não é caixa: seu saldo devedor não entra no
                // total disponível (nem como ativo).
                if table == "accounts" && row["kind"] != "loan" {
                    cash = add(cash, brl)?
                }
                if table == "investments" {
                    invested = add(invested, brl)?;
                    if metrics {
                        row["performance"] = performance(state, source, &events, d, brl)?
                    }
                }
            } else {
                partial = true;
                row["brl"] = Value::Null;
                row["performance"] = unknown()
            }
            rows.push(row);
        }
    }
    let perf = if metrics {
        combined(state, &rows, d)?
    } else {
        Value::Null
    };
    Ok(
        json!({"date":d,"rows":rows,"assets":assets,"liabilities":debts,"netWorth":add(assets,-debts)?,"partial":partial,"cash":cash,"investments":invested,"performance":perf}),
    )
}
pub(super) fn balances_at(state: &Value, d: &str) -> R<HashMap<String, i64>> {
    let mut b = HashMap::new();
    for a in array(state, "accounts") {
        // Conta `loan` não tem saldo de lançamentos (sempre zero aqui; o
        // devedor entra no patrimônio pelo cronograma, ver `report`).
        let initial = if a["type"].as_str() == Some("loan") {
            0
        } else {
            a["initialBalance"].as_i64().unwrap_or(0)
        };
        b.insert(id(a).to_owned(), initial);
    }
    for tx in array(state, "transactions") {
        if matches!(s(tx, "status"), "cancelled" | "planned") || s(tx, "date") > d {
            continue;
        }
        let n = tx["amount"].as_i64().ok_or("Valor inválido")?;
        let a = b.get_mut(s(tx, "accountId")).ok_or("Conta inválida")?;
        *a = add(
            *a,
            if matches!(s(tx, "kind"), "income" | "refund" | "investment_redemption") {
                n
            } else {
                -n
            },
        )?;
        if tx["kind"] == "transfer" {
            let a = b
                .get_mut(s(tx, "destinationAccountId"))
                .ok_or("Destino inválido")?;
            *a = add(*a, n)?;
        }
    }
    Ok(b)
}
pub(super) fn brl(state: &Value, account_id: &str, d: &str, amount: i64) -> R<Option<i64>> {
    let account = array(state, "accounts")
        .iter()
        .find(|v| id(v) == account_id)
        .ok_or("Conta ausente")?;
    quote(state, currency(account), d)?
        .map(|r| convert(amount, r))
        .transpose()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn put(state: &mut Value, table: &str, item: Value) -> Value {
        execute(state, json!({"type":"put","collection":table,"item":item})).unwrap()
    }
    fn at(state: &mut Value, d: &str) -> Value {
        execute(state, json!({"type":"snapshot","date":d})).unwrap()["portfolio"].clone()
    }
    #[test]
    fn returns_account_for_distributions_fees_and_full_redemption() {
        for (kind, amount, fee, expected_gain, expected_twr) in [
            ("dividend", 1000, 0, 1000, 0.1),
            ("contribution", 2000, 100, -100, -0.01),
        ] {
            let mut st = json!({"accounts":[{"id":"cash","initialBalance":100000}]});
            put(
                &mut st,
                "investments",
                json!({"id":"i","amount":10000,"date":"2023-01-01"}),
            );
            execute(&mut st, json!({"type":"investment_transfer","kind":kind,"investmentId":"i","accountId":"cash","amount":amount,"fee":fee,"date":"2023-06-01"})).unwrap();
            let p = at(&mut st, "2024-01-01")["performance"].clone();
            assert_eq!(p["gain"], expected_gain);
            assert!(
                (p["twr"].as_f64().unwrap() - expected_twr).abs() < 1e-10,
                "{p}"
            );
        }
        let mut st = json!({"accounts":[{"id":"cash","initialBalance":100000}]});
        put(
            &mut st,
            "investments",
            json!({"id":"i","amount":10000,"date":"2023-01-01"}),
        );
        execute(&mut st, json!({"type":"investment_valuation","investmentId":"i","amount":11000,"date":"2023-05-01"})).unwrap();
        execute(&mut st, json!({"type":"investment_transfer","kind":"redemption","investmentId":"i","accountId":"cash","amount":11000,"date":"2023-06-01"})).unwrap();
        let p = at(&mut st, "2024-01-01")["performance"].clone();
        assert_eq!(p["gain"], 1000);
        assert!((p["twr"].as_f64().unwrap() - 0.1).abs() < 1e-10, "{p}");
    }
    #[test]
    fn foreign_prices_are_dated_and_missing_rates_are_partial() {
        let mut st = json!({});
        let r = put(
            &mut st,
            "investments",
            json!({"id":"i","name":"ETF","currency":"USD","symbol":"X","quantity":"0.5","price":"200","date":"2023-01-01"}),
        );
        assert_eq!(r["portfolio"]["partial"], true);
        put(
            &mut st,
            "rates",
            json!({"currency":"USD","date":"2023-01-02","rate":"5"}),
        );
        assert!(at(&mut st, "2023-01-01")["rows"][0]["brl"].is_null());
        put(
            &mut st,
            "rates",
            json!({"currency":"USD","date":"2023-01-01","rate":"5"}),
        );
        put(
            &mut st,
            "rates",
            json!({"currency":"USD","date":"2024-01-01","rate":"5.20"}),
        );
        let r = put(
            &mut st,
            "prices",
            json!({"symbol":"X","date":"2024-02-01","price":"210"}),
        );
        assert_eq!(r["summary"]["netWorth"], 54600);
        assert_eq!(r["monthlyHistory"][0]["netWorth"], 50000);
        let a = at(&mut st, "2024-01-01");
        assert_eq!(a["netWorth"], 52000);
        assert_eq!(a["performance"]["fxGain"], 2000);
        assert_eq!(a["performance"]["priceGain"], 0);
    }
    #[test]
    fn assets_debts_and_negative_accounts_are_counted_once() {
        let mut st = json!({"accounts":[{"id":"card","initialBalance":-1000}]});
        put(
            &mut st,
            "assets",
            json!({"id":"home","kind":"asset","name":"Casa","amount":40000000,"date":"2023-01-01"}),
        );
        put(
            &mut st,
            "assets",
            json!({"id":"loan","kind":"liability","name":"Financiamento","amount":15000000,"assetId":"home","date":"2023-01-01"}),
        );
        let r = put(
            &mut st,
            "assets",
            json!({"id":"loan","kind":"liability","name":"Financiamento","amount":14000000,"assetId":"home","date":"2024-01-01"}),
        );
        assert_eq!(r["portfolio"]["liabilities"], 14001000);
        assert_eq!(at(&mut st, "2023-12-01")["netWorth"], 24999000);
    }
    #[test]
    fn two_positions_and_a_contribution() {
        let mut st = json!({"accounts":[{"id":"cash","initialBalance":100000}]});
        for id in ["a", "b"] {
            put(
                &mut st,
                "investments",
                json!({"id":id,"amount":100000,"date":"2023-01-01"}),
            );
        }
        execute(&mut st,json!({"type":"investment_transfer","kind":"contribution","investmentId":"a","accountId":"cash","amount":30000,"date":"2023-06-01"})).unwrap();
        let r = at(&mut st, "2024-01-01");
        assert_eq!(r["netWorth"], 300000);
        assert_eq!(r["performance"]["gain"], 0);
        assert_eq!(r["performance"]["twr"], 0.0);
        let copy = st.clone();
        assert!(execute(&mut st,json!({"type":"investment_transfer","kind":"redemption","investmentId":"a","accountId":"cash","amount":130001,"date":"2023-06-02"})).is_err());
        assert_eq!(st, copy);
    }
    #[test]
    fn same_symbol_two_custodians_and_fractional_rounding() {
        let mut st = json!({});
        for custodian in ["A", "B"] {
            put(
                &mut st,
                "investments",
                json!({"symbol":"F","custodian":custodian,"quantity":"0.00000001","price":"500000","date":"2023-01-01"}),
            );
        }
        assert_eq!(at(&mut st, "2023-01-01")["netWorth"], 2);
        let snap = put(
            &mut st,
            "prices",
            json!({"symbol":"F","price":"2000000","date":"2023-02-01"}),
        );
        assert_eq!(snap["summary"]["investments"], 4);
    }
    #[test]
    fn additional_iso_currency_gbp_partial_without_rate() {
        let mut st = json!({});
        // Qualquer código ISO 4217 de três letras é aceito e normalizado;
        // inválidos são rejeitados. BRL é o padrão quando ausente.
        put(
            &mut st,
            "accounts",
            json!({"id":"gbp_acc","name":"Conta GBP","currency":"gbp","initialBalance":100000}),
        );
        assert_eq!(st["accounts"][0]["currency"], "GBP");
        put(
            &mut st,
            "investments",
            json!({"id":"gbp_inv","name":"Fundo GBP","currency":"GBP","symbol":"FGBP","amount":20000,"date":"2023-01-01"}),
        );
        put(
            &mut st,
            "assets",
            json!({"id":"gbp_asset","kind":"asset","name":"Bem GBP","currency":"GBP","amount":30000,"date":"2023-01-01"}),
        );
        put(
            &mut st,
            "assets",
            json!({"id":"gbp_debt","kind":"liability","name":"Dívida GBP","currency":"GBP","amount":10000,"date":"2023-01-01"}),
        );
        for bad in [
            json!({"id":"x","currency":"GB","initialBalance":0}),
            json!({"id":"y","currency":"GB1","initialBalance":0}),
        ] {
            assert!(
                execute(&mut st, json!({"type":"put","collection":"accounts","item":bad})).is_err()
            );
        }
        // Sem cotação GBP: totais parciais explícitos (nada convertido).
        let before = at(&mut st, "2024-01-01");
        assert_eq!(before["partial"], true, "{before}");
        assert_eq!(before["netWorth"], 0);
        assert_eq!(before["assets"], 0);
        assert_eq!(before["liabilities"], 0);
        for row in before["rows"].as_array().unwrap() {
            assert!(row["brl"].is_null(), "{row}");
        }
        // Cotação manual em `rates` para GBP converte tudo (BRL continua
        // dispensado: taxa BRL/BRL é rejeitada como desnecessária).
        assert!(execute(
            &mut st,
            json!({"type":"put","collection":"rates","item":{"currency":"BRL","date":"2023-01-01","rate":"1"}})
        )
        .is_err());
        put(
            &mut st,
            "rates",
            json!({"currency":"gbp","date":"2023-01-01","rate":"6"}),
        );
        let after = at(&mut st, "2024-01-01");
        assert_eq!(after["partial"], false, "{after}");
        assert_eq!(after["assets"], 100000 * 6 + 20000 * 6 + 30000 * 6);
        assert_eq!(after["liabilities"], 10000 * 6);
        assert_eq!(after["cash"], 100000 * 6);
    }
    #[test]
    fn loan_outstanding_by_date_and_linked_liability_not_double_counted() {
        let mut st = json!({});
        put(
            &mut st,
            "accounts",
            json!({"id":"cash","name":"Banco","initialBalance":100000,"currency":"BRL"}),
        );
        put(
            &mut st,
            "accounts",
            json!({"id":"loan","name":"Financiamento","type":"loan","currency":"BRL",
                "loanPrincipal":300000,"loanAnnualRateBps":0,"loanTermMonths":3,
                "loanSystem":"price","loanStartDate":"2023-01-05","loanDueDay":10}),
        );
        put(
            &mut st,
            "assets",
            json!({"id":"manual","kind":"liability","name":"Financiamento manual","amount":150000,"currency":"BRL","date":"2023-01-01"}),
        );
        // Antes do desembolso: nada devido.
        let before = at(&mut st, "2023-01-04");
        assert_eq!(before["liabilities"], 150000, "{before}"); // só o manual
        assert_eq!(before["cash"], 100000);
        assert_eq!(before["netWorth"], 100000 - 150000);
        // Entre desembolso e primeira parcela: principal cheio.
        let at_start = at(&mut st, "2023-01-06");
        assert_eq!(at_start["liabilities"], 300000 + 150000);
        // Após duas parcelas vencidas (10/jan e 10/fev): 1/3 restante,
        // contado uma única vez mesmo com o passivo manual sem vínculo.
        let mid = at(&mut st, "2023-02-15");
        assert_eq!(mid["liabilities"], 100000 + 150000);
        assert_eq!(mid["cash"], 100000, "loan nunca entra no caixa");
        assert_eq!(mid["netWorth"], 100000 - 250000);
        // Vinculando o manual ao financiamento, o total cai pela metade
        // exata do manual — nunca os dois.
        let loan_row = st["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == "loan")
            .unwrap()
            .clone();
        let mut linked = loan_row.clone();
        linked["loanLiabilityId"] = json!("manual");
        put(&mut st, "accounts", linked);
        let mid_linked = at(&mut st, "2023-02-15");
        assert_eq!(mid_linked["liabilities"], 100000);
        assert_eq!(mid_linked["netWorth"], 0);
        let manual_row = mid_linked["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "manual")
            .unwrap();
        assert_eq!(manual_row["excludedFromTotals"], true);
        let loan_portfolio_row = mid_linked["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "loan")
            .unwrap();
        assert_eq!(loan_portfolio_row["kind"], json!("loan"));
        assert_eq!(loan_portfolio_row["outstandingBalance"], 100000);
        // Após a quitação pelo cronograma (10/mar), o devedor zera e o
        // manual vinculado continua fora dos totais (até desvincular).
        let settled = at(&mut st, "2023-03-15");
        assert_eq!(settled["liabilities"], 0);
        assert_eq!(settled["netWorth"], 100000);
    }

}
