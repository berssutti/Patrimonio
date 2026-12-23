//! Perfis, permissões, visibilidade e divisão de despesas (MVP06).
//!
//! Contrato: `docs/ARQUITETURA.md` (perfis, permissões e divisão de despesas). Este módulo é a
//! fronteira de autorização/redação por perfil: o orquestrador chama
//! [`authorize`]/[`authorize_read`] antes de executar, [`prepare_put`]
//! antes de gravar e [`redact_for_viewer`]/[`enrich`] para montar o
//! snapshot visível ao perfil. Sem perfis cadastrados (`viewer == None`)
//! tudo é permitido, preservando cofres e testes legados.

use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

const MAX_MONEY: i64 = 9_007_199_254_740_991;

const MODULES: [&str; 15] = [
    "overview",
    "accounts",
    "transactions",
    "cards",
    "budgets",
    "investments",
    "portfolio",
    "goals",
    "simulations",
    "reports",
    "imports",
    "openFinance",
    "ai",
    "family",
    "sync",
];

/// Todas as coleções do documento da família (espelho de `domain::COLLECTIONS`).
pub(crate) const ALL_COLLECTIONS: [&str; 32] = [
    "accounts",
    "transactions",
    "categories",
    "members",
    "goals",
    "investments",
    "cards",
    "recurrences",
    "imports",
    "importBatches",
    "importRules",
    "investmentValuations",
    "rates",
    "prices",
    "assets",
    "positionBatches",
    "goalAllocations",
    "budgets",
    "reconciliations",
    "users",
    "goalContributions",
    "syncTombstones",
    "diagnosisSettings",
    "merchants",
    "tags",
    "indexSeries",
    "fundCompositions",
    "employmentProfiles",
    "scenarios",
    "successionPlans",
    "educationPlans",
    "alerts",
];

const ERR_ALTERAR: &str = "Sem permissão para alterar este registro.";
const ERR_EXCLUIR: &str = "Sem permissão para excluir este registro.";
const ERR_ULTIMO_OWNER: &str = "É necessário manter ao menos um perfil proprietário ativo.";

#[derive(Clone, Debug)]
pub struct Viewer {
    pub user_id: String,
    pub name: String,
    pub role: String, // "owner" | "adult" | "dependent"
    pub member_id: String, // "" se não vinculado
    pub permissions: Value, // objeto normalizado
}

// ---------- helpers básicos ----------

fn arr<'a>(state: &'a Value, name: &str) -> &'a [Value] {
    state[name].as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

fn find_by_id<'a>(state: &'a Value, collection: &str, id: &str) -> Option<&'a Value> {
    if id.is_empty() {
        return None;
    }
    arr(state, collection).iter().find(|v| text(v, "id") == id)
}

fn member_exists(state: &Value, member_id: &str) -> bool {
    !member_id.is_empty() && find_by_id(state, "members", member_id).is_some()
}

fn active_of(v: &Value) -> bool {
    v["active"].as_bool().unwrap_or(true)
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn remove_keys(v: &mut Value, keys: &[&str]) {
    if let Some(obj) = v.as_object_mut() {
        for key in keys {
            obj.remove(*key);
        }
    }
}

fn stamp_updated(item: &mut Value, device_id: Option<&str>) {
    item["updatedAt"] = json!(now_rfc3339());
    if let Some(device) = device_id.filter(|d| !d.is_empty()) {
        item["updatedBy"] = json!(device.to_owned());
    }
}

fn perm_bool(viewer: &Viewer, key: &str) -> bool {
    viewer.permissions[key].as_bool().unwrap_or(false)
}

fn perm_bool_from(privacy: &Value, key: &str) -> bool {
    privacy["permissions"][key].as_bool().unwrap_or(false)
}

fn module_enabled(viewer: &Viewer, module: &str) -> bool {
    viewer.permissions["modules"][module]
        .as_bool()
        .unwrap_or(false)
}

fn module_map(viewer: &Viewer) -> HashMap<String, bool> {
    MODULES
        .iter()
        .map(|m| (m.to_string(), module_enabled(viewer, m)))
        .collect()
}

fn mod_on(map: &HashMap<String, bool>, module: &str) -> bool {
    map.get(module).copied().unwrap_or(false)
}

fn account_is_brl(account: &Value) -> bool {
    match account.get("currency") {
        None | Some(Value::Null) => true,
        Some(v) => v.as_str() == Some("BRL"),
    }
}

fn date_of(v: &Value) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(text(v, "date"), "%Y-%m-%d").ok()
}

fn bps_of(part: i128, total: i128) -> i64 {
    if total <= 0 {
        return 0;
    }
    ((part * 10000 + total / 2) / total) as i64
}

// ---------- visibilidade de recursos ----------

/// Titulares de uma conta (Fase 3.2): `memberIds[]` quando presente e não
/// vazio (deduplicado, na ordem gravada); conta antiga sem o campo deriva
/// de `memberId` (primeiro titular). Para os demais recursos (sem
/// `memberIds`), equivale a `[memberId]` quando informado.
pub(crate) fn account_holders(resource: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    if let Some(list) = resource["memberIds"].as_array() {
        for entry in list {
            if let Some(member) = entry.as_str().filter(|s| !s.is_empty()) {
                if seen.insert(member.to_owned()) {
                    out.push(member.to_owned());
                }
            }
        }
    }
    if out.is_empty() {
        let member = text(resource, "memberId");
        if !member.is_empty() {
            out.push(member.to_owned());
        }
    }
    out
}

/// Visibilidade efetiva: sem titular e sem `createdBy` o recurso é
/// legado e conta como `joint`; valor ausente/inválido também vira `joint`.
fn effective_visibility(resource: &Value) -> &'static str {
    let has_owner_field = !account_holders(resource).is_empty()
        || !text(resource, "createdBy").is_empty();
    if !has_owner_field {
        return "joint";
    }
    match resource["visibility"].as_str() {
        Some("private") => "private",
        Some("aggregate") => "aggregate",
        Some("shared") => "shared",
        _ => "joint",
    }
}

fn is_owner_of(resource: &Value, viewer: &Viewer) -> bool {
    // Fase 3.2: qualquer titular (memberIds) é dono para efeito de
    // visibilidade/gerenciamento — `private` multi-titular só aparece para
    // algum dos titulares, nunca para terceiros.
    let holders = account_holders(resource);
    (!viewer.member_id.is_empty()
        && holders.iter().any(|h| h == &viewer.member_id))
        || (!text(resource, "createdBy").is_empty()
            && text(resource, "createdBy") == viewer.user_id)
}

fn can_view_details(resource: &Value, viewer: &Viewer) -> bool {
    is_owner_of(resource, viewer) || matches!(effective_visibility(resource), "joint" | "shared")
}

fn can_manage(resource: &Value, viewer: &Viewer) -> bool {
    is_owner_of(resource, viewer) || effective_visibility(resource) == "joint"
}

fn is_aggregate_of_other(resource: &Value, viewer: &Viewer) -> bool {
    !is_owner_of(resource, viewer) && effective_visibility(resource) == "aggregate"
}

/// Resolve `(sourceKind, sourceId)` de uma alocação, aceitando os aliases
/// legados (`kind`, `investmentId`, `accountId`).
fn allocation_source(alloc: &Value) -> (String, String) {
    let kind_raw = text(alloc, "sourceKind").to_owned();
    let kind_alt = text(alloc, "kind").to_owned();
    let inv = text(alloc, "investmentId").to_owned();
    let acc = text(alloc, "accountId").to_owned();
    let kind = if !kind_raw.is_empty() {
        kind_raw
    } else if !kind_alt.is_empty() {
        kind_alt
    } else if !inv.is_empty() {
        "investment".to_owned()
    } else if !acc.is_empty() {
        "account".to_owned()
    } else {
        String::new()
    };
    let mut source = text(alloc, "sourceId").to_owned();
    if source.is_empty() {
        source = if kind == "investment" {
            inv
        } else if kind == "account" {
            acc
        } else if !inv.is_empty() {
            inv
        } else {
            acc
        };
    }
    (kind, source)
}

/// Membro atribuível de uma movimentação.
///
/// Conta com um único titular (comportamento legado): `memberId` da
/// transação ou, se ausente/inexistente, o titular da conta.
///
/// Conta com múltiplos titulares (Fase 3.2): a atribuição exige `memberId`
/// no lançamento **e** que ele seja um dos titulares; sem isso (ou com
/// integrante que não é titular) o lançamento fica **não atribuído** — nunca
/// cai silenciosamente no primeiro titular.
fn attributed_member(state: &Value, tx: &Value, account: &Value) -> Option<String> {
    let holders = account_holders(account);
    let from_tx = text(tx, "memberId");
    if holders.len() > 1 {
        if !from_tx.is_empty()
            && holders.iter().any(|h| h == from_tx)
            && member_exists(state, from_tx)
        {
            return Some(from_tx.to_owned());
        }
        return None;
    }
    if !from_tx.is_empty() && member_exists(state, from_tx) {
        return Some(from_tx.to_owned());
    }
    if let Some(first) = holders.first() {
        if member_exists(state, first) {
            return Some(first.clone());
        }
    }
    None
}

/// Valida a coerência da atribuição na escrita: em conta com múltiplos
/// titulares, um `memberId` informado precisa ser um dos titulares.
pub(crate) fn validate_attribution_holder(account: &Value, item: &Value) -> Result<(), String> {
    let member = text(item, "memberId");
    if member.is_empty() {
        return Ok(());
    }
    let holders = account_holders(account);
    if holders.len() > 1 && !holders.iter().any(|h| h == member) {
        return Err("Integrante não é titular da conta.".into());
    }
    Ok(())
}

// ---------- perfis, PIN e permissões ----------

pub fn has_users(state: &Value) -> bool {
    state["users"]
        .as_array()
        .map(|a| !a.is_empty())
        .unwrap_or(false)
}

pub fn public_profiles(state: &Value) -> Value {
    let profiles: Vec<Value> = arr(state, "users")
        .iter()
        .filter(|u| u.is_object())
        .map(|u| {
            json!({
                "id": text(u, "id"),
                "name": text(u, "name"),
                "role": text(u, "role"),
                "memberId": text(u, "memberId"),
                "active": active_of(u),
                "hasPin": !text(u, "pinHash").is_empty(),
            })
        })
        .collect();
    Value::Array(profiles)
}

pub fn viewer_for(state: &Value, user_id: &str) -> Result<Viewer, String> {
    let user = find_by_id(state, "users", user_id).ok_or("Perfil não encontrado.")?;
    if user["active"].as_bool() == Some(false) {
        return Err("Perfil inativo.".into());
    }
    let role = text(user, "role").to_owned();
    let permissions = normalize_permissions(&role, &user["permissions"])
        .unwrap_or_else(|_| default_permissions(&role));
    Ok(Viewer {
        user_id: text(user, "id").to_owned(),
        name: text(user, "name").to_owned(),
        role,
        member_id: text(user, "memberId").to_owned(),
        permissions,
    })
}

/// Hash do PIN com Argon2id (PHC string) e salt aleatório por hash.
///
/// Parâmetros leves de propósito: 4096 KiB de memória, 2 iterações e
/// 1 lane, saída de 16 bytes. O PIN é curto (4–12 dígitos), então o
/// custo alto do cofre não adicionaria muita segurança prática contra
/// força bruta local; o objetivo aqui é não guardar o PIN em claro e
/// tornar cada perfil verificável sem custo perceptível na UI.
/// O PHC embute os parâmetros, então `verify_pin` funciona mesmo se
/// os parâmetros forem elevados no futuro.
pub fn hash_pin(pin: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    let params = Params::new(4096, 2, 1, Some(16))
        .map_err(|_| "Não foi possível processar o PIN.".to_string())?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password(pin.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|_| "Não foi possível processar o PIN.".to_string())
}

pub fn verify_pin(pin: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(pin.as_bytes(), &parsed)
        .is_ok()
}

fn modules_object(flags: &[(&str, bool)]) -> Value {
    let mut map = Map::new();
    for (name, on) in flags {
        map.insert(name.to_string(), json!(on));
    }
    Value::Object(map)
}

pub fn default_permissions(role: &str) -> Value {
    let (modules, read_only, manage_users, view_aggregates, export_data, manage_integrations) =
        match role {
            "owner" => (
                modules_object(&MODULES.iter().map(|m| (*m, true)).collect::<Vec<_>>()),
                false,
                true,
                true,
                true,
                true,
            ),
            "dependent" => (
                modules_object(&[
                    ("overview", true),
                    ("accounts", true),
                    ("transactions", true),
                    ("cards", true),
                    ("budgets", true),
                    ("investments", false),
                    ("portfolio", true),
                    ("goals", true),
                    ("simulations", true),
                    ("reports", false),
                    ("imports", false),
                    ("openFinance", false),
                    ("ai", false),
                    ("family", true),
                    ("sync", false),
                ]),
                true,
                false,
                false,
                false,
                false,
            ),
            _ => (
                // "adult" (e qualquer papel desconhecido): padrão de adulto.
                modules_object(&[
                    ("overview", true),
                    ("accounts", true),
                    ("transactions", true),
                    ("cards", true),
                    ("budgets", true),
                    ("investments", true),
                    ("portfolio", true),
                    ("goals", true),
                    ("simulations", true),
                    ("reports", true),
                    ("imports", false),
                    ("openFinance", false),
                    ("ai", true),
                    ("family", true),
                    ("sync", false),
                ]),
                false,
                false,
                true,
                true,
                false,
            ),
        };
    json!({
        "modules": modules,
        "readOnly": read_only,
        "manageUsers": manage_users,
        "viewAggregates": view_aggregates,
        "exportData": export_data,
        "manageIntegrations": manage_integrations,
    })
}

pub fn normalize_permissions(role: &str, input: &Value) -> Result<Value, String> {
    if role == "owner" {
        return Ok(default_permissions("owner"));
    }
    if role != "adult" && role != "dependent" {
        return Err("Papel inválido.".into());
    }
    let mut result = default_permissions(role);
    if input.is_null() {
        return Ok(result);
    }
    let obj = input.as_object().ok_or("Permissões inválidas.")?;
    if let Some(modules) = obj.get("modules").filter(|v| !v.is_null()) {
        let modules_obj = modules.as_object().ok_or("Permissões inválidas.")?;
        if let Some(current) = result
            .get_mut("modules")
            .and_then(Value::as_object_mut)
        {
            for (key, value) in modules_obj {
                if MODULES.contains(&key.as_str()) {
                    let on = value.as_bool().ok_or("Permissões inválidas.")?;
                    current.insert(key.clone(), json!(on));
                }
                // Chaves desconhecidas em `modules` são ignoradas.
            }
        }
    }
    for flag in [
        "readOnly",
        "manageUsers",
        "viewAggregates",
        "exportData",
        "manageIntegrations",
    ] {
        if let Some(value) = obj.get(flag).filter(|v| !v.is_null()) {
            let on = value.as_bool().ok_or("Permissões inválidas.")?;
            result[flag] = json!(on);
        }
    }
    Ok(result)
}

pub fn legacy_privacy() -> Value {
    let owner = default_permissions("owner");
    json!({
        "legacy": true,
        "restricted": false,
        "userId": Value::Null,
        "name": "",
        "role": "owner",
        "memberId": "",
        "readOnly": false,
        "modules": owner["modules"].clone(),
        "permissions": {
            "manageUsers": true,
            "viewAggregates": true,
            "exportData": true,
            "manageIntegrations": true,
        },
        "hidden": {
            "accounts": 0, "transactions": 0, "investments": 0, "goals": 0,
            "cards": 0, "budgets": 0, "assets": 0, "diagnosisSettings": 0,
            "merchants": 0, "indexSeries": 0, "fundCompositions": 0,
            "employmentProfiles": 0, "scenarios": 0,
            "successionPlans": 0, "educationPlans": 0,
        },
        "aggregate": Value::Null,
    })
}

// ---------- helpers para comandos fora do domínio ----------

pub fn require_module(viewer: Option<&Viewer>, module: &str) -> Result<(), String> {
    match viewer {
        None => Ok(()),
        Some(v) if module_enabled(v, module) => Ok(()),
        Some(_) => Err(format!("Módulo indisponível para este perfil: {module}.")),
    }
}

pub fn require_permission(viewer: Option<&Viewer>, key: &str) -> Result<(), String> {
    match viewer {
        None => Ok(()),
        Some(v) if perm_bool(v, key) => Ok(()),
        Some(_) => Err(match key {
            "manageUsers" => "Sem permissão para gerenciar perfis.".into(),
            "exportData" => "Sem permissão para exportar dados.".into(),
            "manageIntegrations" => "Sem permissão para gerenciar integrações.".into(),
            "viewAggregates" => "Sem permissão para ver agregados.".into(),
            _ => "Sem permissão para esta ação.".into(),
        }),
    }
}

pub fn is_owner_or_manager(viewer: Option<&Viewer>) -> bool {
    match viewer {
        None => true,
        Some(v) => perm_bool(v, "manageUsers"),
    }
}

/// Remove `pinHash` de qualquer objeto (expondo `hasPin`) e descarta `pin`.
pub fn strip_private_fields(result: &mut Value) {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                if let Some(old) = map.remove("pinHash") {
                    let has_pin = old.as_str().map(|s| !s.is_empty()).unwrap_or(false);
                    map.insert("hasPin".into(), json!(has_pin));
                }
                map.remove("pin");
                for child in map.values_mut() {
                    strip(child);
                }
            }
            Value::Array(items) => {
                for child in items.iter_mut() {
                    strip(child);
                }
            }
            _ => {}
        }
    }
    strip(result);
}

// ---------- autorização ----------

fn check_module(viewer: &Viewer, module: &str) -> Result<(), String> {
    if module_enabled(viewer, module) {
        Ok(())
    } else {
        Err(format!("Módulo indisponível para este perfil: {module}."))
    }
}

fn module_for_collection(collection: &str) -> &'static str {
    match collection {
        "accounts" => "accounts",
        "cards" => "cards",
        "budgets" => "budgets",
        "investments" => "investments",
        "assets" => "portfolio",
        "goals" | "goalAllocations" | "goalContributions" => "goals",
        "members" | "users" => "family",
        "diagnosisSettings" => "overview",
        // Fase 2: estabelecimentos conhecidos são um auxílio da
        // categorização em Importações (como as regras de importação);
        // sem o módulo, a coleção some do snapshot e das sugestões.
        "merchants" => "imports",
        // Fase 3.4: tags são rótulos de lançamentos; sem o módulo
        // `transactions`, a coleção some do snapshot (e das ferramentas
        // de IA) e não pode ser escrita nem referenciada.
        "tags" => "transactions",
        // Fase 4A: séries de índices/benchmarks alimentam os analíticos de
        // investimentos; sem o módulo, somem do snapshot e da IA.
        "indexSeries" => "investments",
        // Fase 4.6: composições de fundos alimentam o look-through dos
        // analíticos de investimentos; sem o módulo, somem do snapshot/IA.
        "fundCompositions" => "investments",
        // Fase 5.2: vínculos empregatícios são dado de família/RH do
        // integrante (salário é sensível e tem visibilidade própria). Os
        // simuladores leem só o snapshot redigido: sem este módulo, o
        // simulador de carreira/fluxo cai para a renda derivada dos
        // lançamentos visíveis, nunca para o salário de outro integrante.
        "employmentProfiles" => "family",
        // Fase 5.3: cenários salvos são o artefato persistido dos
        // simuladores; sem o módulo `simulations`, somem do snapshot/IA e
        // não podem ser escritos nem excluídos.
        "scenarios" => "simulations",
        // Fase 7A: sucessão e educação são dados de família/dependentes
        // (UI em Família, como os vínculos empregatícios); sem o módulo,
        // somem do snapshot/IA e não podem ser escritos.
        "successionPlans" | "educationPlans" => "family",
        // Fase 8B: alertas vivem no módulo da visão geral (a central lê
        // condições calculadas sobre a visão redigida); o estado por
        // entidade é ainda filtrado na redação abaixo.
        "alerts" => "overview",
        _ => "transactions",
    }
}

fn count_active_owners(state: &Value) -> usize {
    arr(state, "users")
        .iter()
        .filter(|u| text(u, "role") == "owner" && active_of(u))
        .count()
}

fn account_manageable(state: &Value, account_id: &str, viewer: &Viewer) -> Option<bool> {
    find_by_id(state, "accounts", account_id).map(|a| can_manage(a, viewer))
}

fn authorize_account_manageable(
    state: &Value,
    account_id: &str,
    viewer: &Viewer,
    message: &str,
) -> Result<(), String> {
    if account_manageable(state, account_id, viewer) == Some(false) {
        Err(message.to_string())
    } else {
        Ok(())
    }
}

pub fn authorize(state: &Value, action: &Value, viewer: Option<&Viewer>) -> Result<(), String> {
    let Some(viewer) = viewer else {
        return Ok(());
    };
    let action_type = text(action, "type");
    // Ações somente leitura não passam por aqui (ver `authorize_read`).
    if matches!(
        action_type,
        ""
            | "snapshot"
            | "simulate"
            | "monte_carlo"
            | "retirement_plan"
            | "real_estate_plan"
            | "expense_split_preview"
            | "simulate_debt"
            | "simulate_cash_flow"
            | "simulate_career"
            | "simulate_monte_carlo"
            | "simulate_retirement_mc"
            | "simulate_income_loss"
    ) {
        return Ok(());
    }
    if perm_bool(viewer, "readOnly") {
        return Err("Este perfil é somente leitura.".into());
    }
    match action_type {
        "put" | "delete" => authorize_put_delete(state, action, viewer, action_type == "put"),
        "reconcile" => {
            check_module(viewer, "transactions")?;
            let mut ids = vec![text(action, "sourceId").to_owned()];
            let target = text(action, "targetId");
            if !target.is_empty() {
                ids.push(target.to_owned());
            }
            for tx_id in ids {
                if let Some(tx) = find_by_id(state, "transactions", &tx_id) {
                    authorize_account_manageable(
                        state,
                        text(tx, "accountId"),
                        viewer,
                        ERR_ALTERAR,
                    )?;
                }
            }
            Ok(())
        }
        "undo_reconciliation" => {
            check_module(viewer, "transactions")?;
            if let Some(record) =
                find_by_id(state, "reconciliations", text(action, "reconciliationId"))
            {
                authorize_account_manageable(
                    state,
                    text(&record["source"], "accountId"),
                    viewer,
                    ERR_ALTERAR,
                )?;
            }
            Ok(())
        }
        "import_batch" => {
            check_module(viewer, "transactions")?;
            authorize_account_manageable(state, text(action, "accountId"), viewer, ERR_ALTERAR)
        }
        "undo_import" => {
            check_module(viewer, "transactions")?;
            if let Some(batch) =
                find_by_id(state, "importBatches", text(action, "batchId"))
            {
                authorize_account_manageable(
                    state,
                    text(batch, "accountId"),
                    viewer,
                    ERR_ALTERAR,
                )?;
            }
            Ok(())
        }
        "generate_recurrence" => {
            check_module(viewer, "transactions")?;
            if let Some(recurrence) =
                find_by_id(state, "recurrences", text(action, "id"))
            {
                if !can_manage(recurrence, viewer) {
                    return Err(ERR_ALTERAR.into());
                }
            }
            Ok(())
        }
        "installment_purchase" => {
            check_module(viewer, "transactions")?;
            authorize_account_manageable(
                state,
                text(&action["item"], "accountId"),
                viewer,
                ERR_ALTERAR,
            )
        }
        "investment_transfer" | "investment_valuation" | "import_positions"
        | "undo_positions" | "import_index_series" | "import_fund_compositions" => {
            check_module(viewer, "investments")
        }
        // Fase 8B: ler/dispensar/reabrir alerta exige a visão geral
        // (perfil somente leitura já foi barrado acima).
        "alert_read" | "alert_dismiss" | "alert_reopen" => {
            check_module(viewer, "overview")
        }
        _ => Ok(()),
    }
}

fn authorize_put_delete(
    state: &Value,
    action: &Value,
    viewer: &Viewer,
    is_put: bool,
) -> Result<(), String> {
    let collection = text(action, "collection");
    if collection == "syncTombstones" {
        return Err("Registro interno não pode ser alterado diretamente.".into());
    }
    if collection == "alerts" {
        return Err("Alertas só mudam pelas ações de leitura/dispensa (alert_read/alert_dismiss/alert_reopen).".into());
    }
    if (collection == "users" || collection == "members") && !perm_bool(viewer, "manageUsers") {
        return Err("Sem permissão para gerenciar a família.".into());
    }
    // Fase 1: limiares do diagnóstico só são editáveis pelo proprietário ou
    // por perfil com `manageUsers` (autorização no backend, não só na UI).
    if collection == "diagnosisSettings" && !perm_bool(viewer, "manageUsers") {
        return Err("Sem permissão para configurar os limiares do diagnóstico.".into());
    }
    check_module(viewer, module_for_collection(collection))?;

    if is_put {
        authorize_put_ownership(state, action, viewer, collection)
    } else {
        authorize_delete_ownership(state, action, viewer, collection)
    }
}

fn authorize_put_ownership(
    state: &Value,
    action: &Value,
    viewer: &Viewer,
    collection: &str,
) -> Result<(), String> {
    let item = &action["item"];
    let item_id = text(item, "id").to_owned();
    let existing = find_by_id(state, collection, &item_id);

    match collection {
        "accounts" | "assets" | "goals" | "budgets" | "recurrences"
        | "employmentProfiles" | "scenarios" | "successionPlans" | "educationPlans" => {
            if let Some(record) = existing {
                if !can_manage(record, viewer) {
                    return Err(ERR_ALTERAR.into());
                }
            }
            // Fase 3.3: vincular um passivo manual ao financiamento exige
            // poder gerenciá-lo (nunca esconder nos totais a dívida alheia).
            if collection == "accounts" {
                let link = text(item, "loanLiabilityId");
                if !link.is_empty() {
                    if let Some(liability) = find_by_id(state, "assets", link) {
                        if !can_manage(liability, viewer) {
                            return Err(ERR_ALTERAR.into());
                        }
                    }
                }
            }
            Ok(())
        }
        "investments" => {
            let account_flag = account_manageable(state, text(item, "accountId"), viewer);
            match existing {
                // Conta gerenciável basta, assim como o registro existente.
                Some(record) if can_manage(record, viewer) || account_flag == Some(true) => Ok(()),
                Some(_) => Err(ERR_ALTERAR.into()),
                None if account_flag == Some(false) => Err(ERR_ALTERAR.into()),
                None => Ok(()),
            }
        }
        "cards" => {
            if let Some(record) = existing {
                if !can_manage(record, viewer) {
                    return Err(ERR_ALTERAR.into());
                }
            }
            authorize_account_manageable(state, text(item, "accountId"), viewer, ERR_ALTERAR)
        }
        "transactions" => {
            let mut origin_ids: Vec<String> = Vec::new();
            if let Some(tx) = existing {
                let origin = text(tx, "accountId");
                if !origin.is_empty() {
                    origin_ids.push(origin.to_owned());
                }
            }
            let item_origin = text(item, "accountId");
            if !item_origin.is_empty() && !origin_ids.iter().any(|o| o == item_origin) {
                origin_ids.push(item_origin.to_owned());
            }
            for origin in &origin_ids {
                authorize_account_manageable(state, origin, viewer, ERR_ALTERAR)?;
            }
            let mut dest_ids: Vec<String> = Vec::new();
            for candidate in [
                text(item, "destinationAccountId"),
                existing.map(|tx| text(tx, "destinationAccountId")).unwrap_or(""),
            ] {
                if !candidate.is_empty() && !dest_ids.iter().any(|d| d == candidate) {
                    dest_ids.push(candidate.to_owned());
                }
            }
            for dest in &dest_ids {
                if let Some(account) = find_by_id(state, "accounts", dest) {
                    if !can_view_details(account, viewer) {
                        return Err(ERR_ALTERAR.into());
                    }
                }
            }
            Ok(())
        }
        "goalAllocations" => {
            let mut goal_id = text(item, "goalId").to_owned();
            if goal_id.is_empty() {
                if let Some(record) = existing {
                    goal_id = text(record, "goalId").to_owned();
                }
            }
            if let Some(goal) = find_by_id(state, "goals", &goal_id) {
                if !can_manage(goal, viewer) {
                    return Err(ERR_ALTERAR.into());
                }
            }
            Ok(())
        }
        "goalContributions" => {
            let mut goal_id = text(item, "goalId").to_owned();
            if goal_id.is_empty() {
                if let Some(record) = existing {
                    goal_id = text(record, "goalId").to_owned();
                }
            }
            if let Some(goal) = find_by_id(state, "goals", &goal_id) {
                if !can_view_details(goal, viewer) {
                    return Err(ERR_ALTERAR.into());
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn authorize_delete_ownership(
    state: &Value,
    action: &Value,
    viewer: &Viewer,
    collection: &str,
) -> Result<(), String> {
    let target_id = text(action, "id");
    match collection {
        "users" => {
            if let Some(user) = find_by_id(state, "users", target_id) {
                if text(user, "role") == "owner"
                    && active_of(user)
                    && count_active_owners(state) <= 1
                {
                    return Err(ERR_ULTIMO_OWNER.into());
                }
            }
            Ok(())
        }
        "transactions" => {
            let Some(tx) = find_by_id(state, "transactions", target_id) else {
                return Ok(());
            };
            authorize_account_manageable(state, text(tx, "accountId"), viewer, ERR_EXCLUIR)?;
            let dest = text(tx, "destinationAccountId");
            if !dest.is_empty() {
                if let Some(account) = find_by_id(state, "accounts", dest) {
                    if !can_view_details(account, viewer) {
                        return Err(ERR_EXCLUIR.into());
                    }
                }
            }
            Ok(())
        }
        "goalAllocations" => {
            if let Some(record) = find_by_id(state, "goalAllocations", target_id) {
                if let Some(goal) = find_by_id(state, "goals", text(record, "goalId")) {
                    if !can_manage(goal, viewer) {
                        return Err(ERR_EXCLUIR.into());
                    }
                }
            }
            Ok(())
        }
        "goalContributions" => {
            if let Some(record) = find_by_id(state, "goalContributions", target_id) {
                if let Some(goal) = find_by_id(state, "goals", text(record, "goalId")) {
                    if !can_view_details(goal, viewer) {
                        return Err(ERR_EXCLUIR.into());
                    }
                }
            }
            Ok(())
        }
        "accounts" | "cards" | "investments" | "assets" | "goals" | "budgets"
        | "recurrences" | "employmentProfiles" | "scenarios" | "successionPlans" | "educationPlans" => {
            if let Some(record) = find_by_id(state, collection, target_id) {
                if !can_manage(record, viewer) {
                    return Err(ERR_EXCLUIR.into());
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

pub fn authorize_read(action: &Value, viewer: Option<&Viewer>) -> Result<(), String> {
    let Some(viewer) = viewer else {
        return Ok(());
    };
    match text(action, "type") {
        "simulate" | "monte_carlo" | "retirement_plan" | "real_estate_plan"
        | "simulate_debt" | "simulate_cash_flow" | "simulate_career"
        | "simulate_monte_carlo" | "simulate_retirement_mc" | "simulate_income_loss" => {
            require_module(Some(viewer), "simulations")
        }
        "expense_split_preview" => require_module(Some(viewer), "transactions"),
        _ => Ok(()),
    }
}

// ---------- prepare_put ----------

fn validate_splits(
    state: &Value,
    splits: &[Value],
    total: i64,
) -> Result<Vec<(String, i64)>, String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut sum: i128 = 0;
    let mut cleaned = Vec::new();
    for split in splits {
        let member_id = text(split, "memberId");
        if member_id.is_empty() || !member_exists(state, member_id) {
            return Err("Integrante não encontrado.".into());
        }
        if !seen.insert(member_id.to_owned()) {
            return Err("Integrante duplicado na divisão.".into());
        }
        let amount = split["amount"]
            .as_i64()
            .filter(|n| *n > 0)
            .ok_or("Valor da divisão inválido.")?;
        sum += amount as i128;
        cleaned.push((member_id.to_owned(), amount));
    }
    if sum != total as i128 {
        return Err("A soma da divisão deve ser igual ao valor da despesa.".into());
    }
    Ok(cleaned)
}

fn prepare_resource(
    state: &Value,
    collection: &str,
    item: &mut Value,
    viewer: Option<&Viewer>,
    device_id: Option<&str>,
) -> Result<(), String> {
    let existing = find_by_id(state, collection, text(item, "id"));

    // visibility
    if item.get("visibility").is_some_and(|v| !v.is_null()) {
        let valid = matches!(
            item["visibility"].as_str(),
            Some("private" | "aggregate" | "shared" | "joint")
        );
        if !valid {
            return Err("Visibilidade inválida.".into());
        }
    } else if let Some(existing) = &existing {
        match existing["visibility"].as_str() {
            Some(v @ ("private" | "aggregate" | "shared" | "joint")) => {
                item["visibility"] = json!(v.to_owned())
            }
            _ => item["visibility"] = json!("joint"),
        }
    } else {
        item["visibility"] = json!("joint");
    }

    // createdBy
    if existing.is_none() {
        if let Some(v) = viewer.filter(|v| !v.user_id.is_empty()) {
            item["createdBy"] = json!(v.user_id.clone());
        }
    } else if let Some(existing) = &existing {
        let created_by = text(existing, "createdBy");
        if !created_by.is_empty() {
            item["createdBy"] = json!(created_by.to_owned());
        }
    }

    // memberId: transações não herdam o integrante do perfil automaticamente;
    // sem memberId explícito, a atribuição de quem pagou usa o titular da conta.
    if text(item, "memberId").is_empty() {
        if existing.is_none() {
            // Fase 3.1: objetivo da família (`ownerKind = "family"`) não
            // herda o integrante do perfil como titular.
            let is_family_goal =
                collection == "goals" && matches!(item["ownerKind"].as_str(), Some("family"));
            if collection != "transactions" && !is_family_goal {
                if let Some(v) = viewer.filter(|v| !v.member_id.is_empty()) {
                    item["memberId"] = json!(v.member_id.clone());
                }
            }
        } else if let Some(existing) = &existing {
            let member = text(existing, "memberId");
            if !member.is_empty() {
                item["memberId"] = json!(member.to_owned());
            } else {
                remove_keys(item, &["memberId"]);
            }
        }
    }
    if collection == "budgets" {
        let member = text(item, "memberId");
        if !member.is_empty() && !member_exists(state, member) {
            return Err("Integrante não encontrado.".into());
        }
    }

    // Fase 3.2: titulares da conta. `memberIds[]` explícito é validado
    // (integrantes existentes, deduplicado na ordem informada) e passa a ser
    // a lista completa; `memberId` gravado é normalizado para o primeiro
    // titular. Sem `memberIds`, deriva de `memberId` (conta antiga ou cliente
    // legado): na criação, o titular informado ou o integrante do perfil;
    // na edição, os titulares já gravados são preservados quando o
    // `memberId` não muda (um cliente só com `memberId` pode trocar o
    // primeiro titular, reduzindo a conta àquele único titular).
    if collection == "accounts" {
        let existing_holders = existing.map(account_holders).unwrap_or_default();
        let explicit_ids = item.get("memberIds").cloned();
        let mut holders: Vec<String> = Vec::new();
        match &explicit_ids {
            Some(Value::Array(list)) => {
                let mut seen: HashSet<String> = HashSet::new();
                for entry in list {
                    let member = entry
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or("Integrante não encontrado.")?;
                    if !member_exists(state, member) {
                        return Err("Integrante não encontrado.".into());
                    }
                    if seen.insert(member.to_owned()) {
                        holders.push(member.to_owned());
                    }
                }
            }
            None | Some(Value::Null) => {}
            Some(_) => return Err("Titulares inválidos.".into()),
        }
        if !matches!(explicit_ids, Some(Value::Array(_))) {
            let current_member = text(item, "memberId").to_owned();
            if existing.is_some() {
                let changed_first = !current_member.is_empty()
                    && existing_holders
                        .first()
                        .map(|first| first != &current_member)
                        .unwrap_or(true);
                if changed_first {
                    if !member_exists(state, &current_member) {
                        return Err("Integrante não encontrado.".into());
                    }
                    holders = vec![current_member];
                } else {
                    holders = existing_holders.clone();
                }
            } else if !current_member.is_empty() {
                if !member_exists(state, &current_member) {
                    return Err("Integrante não encontrado.".into());
                }
                holders = vec![current_member];
            }
        }
        item["memberIds"] = json!(holders);
        if let Some(first) = holders.first() {
            item["memberId"] = json!(first.clone());
        } else {
            remove_keys(item, &["memberId"]);
        }
    }

    stamp_updated(item, device_id);
    Ok(())
}

fn prepare_transaction(
    state: &Value,
    item: &mut Value,
    viewer: Option<&Viewer>,
    device_id: Option<&str>,
) -> Result<(), String> {
    prepare_resource(state, "transactions", item, viewer, device_id)?;

    // Fase 3.2: em conta com múltiplos titulares, o `memberId` do lançamento,
    // quando informado, precisa ser um dos titulares (sem `memberId`, o
    // lançamento fica não atribuído nos relatórios — ver `attributed_member`).
    if let Some(account) = find_by_id(state, "accounts", text(item, "accountId")) {
        validate_attribution_holder(account, item)?;
    }

    let splits_value = item.get("splits").cloned();
    match splits_value {
        None | Some(Value::Null) => {
            remove_keys(item, &["splits", "splitMode"]);
            return Ok(());
        }
        Some(value) => {
            let splits = value
                .as_array()
                .cloned()
                .ok_or("Divisão de despesas inválida.")?;
            if splits.is_empty() {
                remove_keys(item, &["splits", "splitMode"]);
                return Ok(());
            }
            if text(item, "kind") != "expense" {
                return Err("Divisão de despesas só se aplica a despesas.".into());
            }
            let account_id = text(item, "accountId").to_owned();
            match find_by_id(state, "accounts", &account_id) {
                Some(account) if account_is_brl(account) => {}
                _ => {
                    return Err("Divisão de despesas exige conta em reais (BRL).".into());
                }
            }
            if let Some(mode) = item.get("splitMode").filter(|v| !v.is_null()) {
                if !matches!(
                    mode.as_str(),
                    Some("equal" | "proportional_income" | "custom")
                ) {
                    return Err("Modo de divisão inválido.".into());
                }
            } else {
                remove_keys(item, &["splitMode"]);
            }
            let amount = item["amount"]
                .as_i64()
                .filter(|n| *n > 0)
                .ok_or("Valor da despesa inválido.")?;
            let cleaned = validate_splits(state, &splits, amount)?;
            item["splits"] = json!(cleaned
                .iter()
                .map(|(member_id, value)| json!({"memberId": member_id, "amount": value}))
                .collect::<Vec<_>>());
            Ok(())
        }
    }
}

fn prepare_goal_contribution(
    state: &Value,
    item: &mut Value,
    viewer: Option<&Viewer>,
    device_id: Option<&str>,
) -> Result<(), String> {
    let existing = find_by_id(state, "goalContributions", text(item, "id"));

    let mut goal_id = text(item, "goalId").to_owned();
    if goal_id.is_empty() {
        if let Some(existing) = &existing {
            goal_id = text(existing, "goalId").to_owned();
            if !goal_id.is_empty() {
                item["goalId"] = json!(goal_id.clone());
            }
        }
    }
    if goal_id.is_empty() || find_by_id(state, "goals", &goal_id).is_none() {
        return Err("Objetivo não encontrado.".into());
    }

    let mut member_id = text(item, "memberId").to_owned();
    if member_id.is_empty() {
        if let Some(v) = viewer.filter(|v| !v.member_id.is_empty()) {
            member_id = v.member_id.clone();
            item["memberId"] = json!(member_id.clone());
        } else if let Some(existing) = &existing {
            member_id = text(existing, "memberId").to_owned();
            if !member_id.is_empty() {
                item["memberId"] = json!(member_id.clone());
            }
        }
    }
    if member_id.is_empty() || !member_exists(state, &member_id) {
        return Err("Integrante não encontrado.".into());
    }

    item["amount"]
        .as_i64()
        .filter(|n| *n > 0 && *n <= MAX_MONEY)
        .ok_or("Valor do aporte inválido.")?;

    let date_text = text(item, "date").to_owned();
    let parsed = chrono::NaiveDate::parse_from_str(&date_text, "%Y-%m-%d")
        .map_err(|_| "Data do aporte inválida.")?;
    if parsed.format("%Y-%m-%d").to_string() != date_text {
        return Err("Data do aporte inválida.".into());
    }

    if let Some(note) = item.get("note").cloned() {
        if note.is_null() {
            remove_keys(item, &["note"]);
        } else {
            let note_text = note.as_str().ok_or("Observação do aporte inválida.")?;
            if note_text.chars().count() > 200 {
                return Err(
                    "Observação do aporte deve ter no máximo 200 caracteres.".into(),
                );
            }
        }
    }

    if existing.is_none() {
        if let Some(v) = viewer.filter(|v| !v.user_id.is_empty()) {
            item["createdBy"] = json!(v.user_id.clone());
        }
        if text(item, "createdAt").is_empty() {
            item["createdAt"] = json!(now_rfc3339());
        }
    } else if let Some(existing) = &existing {
        let created_by = text(existing, "createdBy");
        if !created_by.is_empty() {
            item["createdBy"] = json!(created_by.to_owned());
        }
        if text(item, "createdAt").is_empty() {
            let created_at = text(existing, "createdAt");
            if !created_at.is_empty() {
                item["createdAt"] = json!(created_at.to_owned());
            }
        }
    }

    stamp_updated(item, device_id);
    Ok(())
}

// Preserva a data gravada nas edições. Registros legados sem data
// aceitam a data recebida, assim como os novos.
fn preserve_created_at(state: &Value, collection: &str, item: &mut Value) {
    let saved = find_by_id(state, collection, text(item, "id"))
        .map(|existing| text(existing, "createdAt"))
        .filter(|date| !date.is_empty());
    if let Some(date) = saved {
        item["createdAt"] = json!(date);
    } else if text(item, "createdAt").is_empty() {
        item["createdAt"] = json!(now_rfc3339());
    }
}

fn prepare_user(
    state: &Value,
    item: &mut Value,
    viewer: Option<&Viewer>,
) -> Result<(), String> {
    if let Some(v) = viewer {
        if !perm_bool(v, "manageUsers") {
            return Err("Sem permissão para gerenciar perfis.".into());
        }
    }

    let existing = find_by_id(state, "users", text(item, "id"));
    let is_creation = existing.is_none();

    // nome
    let name_clean = text(item, "name").trim().to_owned();
    if name_clean.is_empty() || name_clean.chars().count() > 80 {
        return Err("Nome do perfil inválido.".into());
    }
    item["name"] = json!(name_clean);

    // papel (primeiro perfil é forçado a owner)
    let is_first = is_creation && arr(state, "users").is_empty();
    let role_input = item["role"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(role) = &role_input {
        if !matches!(role.as_str(), "owner" | "adult" | "dependent") {
            return Err("Papel inválido.".into());
        }
    }
    let role: String = if is_first {
        "owner".to_owned()
    } else if let Some(role) = role_input {
        role
    } else if let Some(existing) = &existing {
        match existing["role"].as_str() {
            Some(r @ ("owner" | "adult" | "dependent")) => r.to_owned(),
            _ => "adult".to_owned(),
        }
    } else {
        "adult".to_owned()
    };

    // ativo
    let active: bool = match item.get("active") {
        None | Some(Value::Null) => existing.map(active_of).unwrap_or(true),
        Some(v) => v.as_bool().ok_or("Status do perfil inválido.")?,
    };

    // proteção do último owner ativo (antes do hash, para não custar à toa)
    let edited_id = if is_creation {
        None
    } else {
        let id = text(item, "id");
        if id.is_empty() {
            None
        } else {
            Some(id.to_owned())
        }
    };
    let mut owners = 0usize;
    for user in arr(state, "users") {
        if edited_id.as_deref() == Some(text(user, "id")) {
            if role == "owner" && active {
                owners += 1;
            }
        } else if text(user, "role") == "owner" && active_of(user) {
            owners += 1;
        }
    }
    if is_creation && role == "owner" && active {
        owners += 1;
    }
    if owners == 0 {
        return Err(ERR_ULTIMO_OWNER.into());
    }

    // integrante vinculado
    match item.get("memberId").cloned() {
        None | Some(Value::Null) => {
            let preserved = existing.map(|ex| text(ex, "memberId")).unwrap_or_default();
            if preserved.is_empty() {
                remove_keys(item, &["memberId"]);
            } else {
                item["memberId"] = json!(preserved);
            }
        }
        Some(v) => {
            let member = v.as_str().ok_or("Integrante não encontrado.")?;
            if member.is_empty() {
                remove_keys(item, &["memberId"]);
            } else if !member_exists(state, member) {
                return Err("Integrante não encontrado.".into());
            } else {
                item["memberId"] = json!(member.to_owned());
            }
        }
    }

    // PIN: definido e validado por `prepare_put`; o hash nunca expõe o PIN.
    let pin_value = item.get("pin").cloned();
    let clear_pin = item["clearPin"].as_bool().unwrap_or(false);
    let mut new_hash: Option<Option<String>> = None;
    if let Some(pin) = &pin_value {
        if !pin.is_null() {
            let pin_text = pin.as_str().ok_or("PIN deve ter de 4 a 12 dígitos.")?;
            if !pin_text.is_empty() {
                let digits_ok = pin_text.bytes().all(|b| b.is_ascii_digit());
                if !digits_ok
                    || !(4..=12).contains(&pin_text.chars().count())
                {
                    return Err("PIN deve ter de 4 a 12 dígitos.".into());
                }
                new_hash = Some(Some(hash_pin(pin_text)?));
            }
        }
    }
    if new_hash.is_none() && clear_pin {
        new_hash = Some(None);
    }
    remove_keys(item, &["pin", "clearPin", "pinHash"]);
    match new_hash {
        Some(Some(hash)) => item["pinHash"] = json!(hash),
        Some(None) => {}
        None => {
            if let Some(existing) = &existing {
                let old_hash = text(existing, "pinHash");
                if !old_hash.is_empty() {
                    item["pinHash"] = json!(old_hash.to_owned());
                }
            }
        }
    }

    item["role"] = json!(role);
    item["active"] = json!(active);

    if is_creation {
        if text(item, "createdAt").is_empty() {
            item["createdAt"] = json!(now_rfc3339());
        }
        if let Some(v) = viewer.filter(|v| !v.user_id.is_empty()) {
            item["createdBy"] = json!(v.user_id.clone());
        }
    } else if let Some(existing) = &existing {
        let created_at = text(existing, "createdAt");
        if !created_at.is_empty() {
            item["createdAt"] = json!(created_at.to_owned());
        } else if text(item, "createdAt").is_empty() {
            item["createdAt"] = json!(now_rfc3339());
        }
        let created_by = text(existing, "createdBy");
        if !created_by.is_empty() {
            item["createdBy"] = json!(created_by.to_owned());
        }
    }
    item["updatedAt"] = json!(now_rfc3339());

    let permissions_input = item.get("permissions").cloned().unwrap_or(Value::Null);
    let permissions = if role == "owner" {
        default_permissions("owner")
    } else {
        normalize_permissions(&role, &permissions_input)?
    };
    item["permissions"] = permissions;
    Ok(())
}

pub fn prepare_put(
    state: &Value,
    collection: &str,
    item: &mut Value,
    viewer: Option<&Viewer>,
    device_id: Option<&str>,
) -> Result<(), String> {
    if !item.is_object() {
        return Err("Item inválido.".into());
    }
    match collection {
        "users" => prepare_user(state, item, viewer),
        "goalContributions" => prepare_goal_contribution(state, item, viewer, device_id),
        "transactions" => prepare_transaction(state, item, viewer, device_id),
        "accounts" | "cards" | "investments" | "assets" | "goals" | "budgets"
        | "recurrences" => prepare_resource(state, collection, item, viewer, device_id),
        "merchants" | "tags" | "indexSeries" | "fundCompositions" => {
            preserve_created_at(state, collection, item);
            stamp_updated(item, device_id);
            Ok(())
        }
        "employmentProfiles" | "scenarios" | "successionPlans" | "educationPlans" => {
            prepare_resource(state, collection, item, viewer, device_id)?;
            preserve_created_at(state, collection, item);
            Ok(())
        }
        "goalAllocations" | "categories" | "members" | "diagnosisSettings" => {
            stamp_updated(item, device_id);
            Ok(())
        }
        _ => Ok(()),
    }
}

// ---------- redação para o viewer ----------

fn sanitize_card_refs(tx: &mut Value, kept_card_ids: &HashSet<String>) {
    let card_id = text(tx, "cardId").to_owned();
    if !card_id.is_empty() && !kept_card_ids.contains(&card_id) {
        remove_keys(tx, &["cardId", "invoiceKey"]);
        return;
    }
    let invoice_key = text(tx, "invoiceKey").to_owned();
    if !invoice_key.is_empty() {
        let card_prefix = invoice_key.split(':').next().unwrap_or("");
        if !kept_card_ids.contains(card_prefix) {
            remove_keys(tx, &["invoiceKey"]);
        }
    }
}

/// Remove de `tagIds[]` referências a tags não mantidas na visão redigida
/// (defensivo: com o módulo ligado todas as tags ficam; desligado, as
/// transações somem junto).
fn sanitize_tag_refs(tx: &mut Value, kept_tag_ids: &HashSet<String>) {
    if let Some(list) = tx["tagIds"].as_array().cloned() {
        tx["tagIds"] = json!(list
            .iter()
            .filter(|entry| {
                entry
                    .as_str()
                    .map(|id| kept_tag_ids.contains(id))
                    .unwrap_or(false)
            })
            .cloned()
            .collect::<Vec<_>>());
    }
}

fn compute_aggregate(state: &Value, viewer: &Viewer) -> Value {
    if !perm_bool(viewer, "viewAggregates") {
        return Value::Null;
    }
    let agg_accounts: Vec<Value> = arr(state, "accounts")
        .iter()
        .filter(|r| is_aggregate_of_other(r, viewer))
        .cloned()
        .collect();
    let agg_investments: Vec<Value> = arr(state, "investments")
        .iter()
        .filter(|r| is_aggregate_of_other(r, viewer))
        .cloned()
        .collect();
    let agg_assets: Vec<Value> = arr(state, "assets")
        .iter()
        .filter(|r| is_aggregate_of_other(r, viewer))
        .cloned()
        .collect();
    let agg_cards: Vec<Value> = arr(state, "cards")
        .iter()
        .filter(|r| is_aggregate_of_other(r, viewer))
        .cloned()
        .collect();
    if agg_accounts.is_empty()
        && agg_investments.is_empty()
        && agg_assets.is_empty()
        && agg_cards.is_empty()
    {
        return Value::Null;
    }

    let agg_account_ids: HashSet<String> = agg_accounts
        .iter()
        .map(|r| text(r, "id").to_owned())
        .collect();
    let agg_investment_ids: HashSet<String> = agg_investments
        .iter()
        .map(|r| text(r, "id").to_owned())
        .collect();
    let agg_card_ids: HashSet<String> =
        agg_cards.iter().map(|r| text(r, "id").to_owned()).collect();

    // Transações que afetam saldos das contas aggregate. Transferências
    // cruzando a fronteira são convertidas (mantendo o sinal no lado
    // aggregate) para que `snapshot_raw` não falhe por conta ausente.
    let mut agg_transactions: Vec<Value> = Vec::new();
    for tx in arr(state, "transactions") {
        let origin = text(tx, "accountId");
        let dest = text(tx, "destinationAccountId");
        let kind = text(tx, "kind");
        let origin_in = agg_account_ids.contains(origin);
        let dest_in = kind == "transfer" && agg_account_ids.contains(dest);
        if !origin_in && !dest_in {
            continue;
        }
        let mut copy = tx.clone();
        if origin_in && dest_in {
            if kind != "transfer" {
                copy["kind"] = json!("transfer");
                remove_keys(&mut copy, &["investmentId"]);
            }
            sanitize_card_refs(&mut copy, &agg_card_ids);
        } else if origin_in {
            let positive =
                matches!(kind, "income" | "refund" | "investment_redemption");
            copy["kind"] = json!(if positive { "income" } else { "expense" });
            remove_keys(
                &mut copy,
                &[
                    "destinationAccountId",
                    "investmentId",
                    "cardId",
                    "invoiceKey",
                    "refundOf",
                    "splits",
                    "splitMode",
                ],
            );
        } else {
            copy["kind"] = json!("income");
            copy["accountId"] = json!(dest.to_owned());
            remove_keys(
                &mut copy,
                &[
                    "destinationAccountId",
                    "investmentId",
                    "cardId",
                    "invoiceKey",
                    "refundOf",
                    "splits",
                    "splitMode",
                ],
            );
        }
        // Agregado só expõe totais: tags não são copiadas para o estado
        // agregado (elas também não existem lá) — sem isso o snapshot
        // agregado falharia por referência pendurada.
        remove_keys(&mut copy, &["tagIds"]);
        agg_transactions.push(copy);
    }

    let mut agg_map = Map::new();
    for name in ALL_COLLECTIONS {
        agg_map.insert(name.to_string(), json!([]));
    }
    if let Some(name) = state.get("name") {
        agg_map.insert("name".into(), name.clone());
    }
    let mut agg_state = Value::Object(agg_map);
    agg_state["accounts"] = json!(agg_accounts);
    agg_state["investments"] = json!(agg_investments);
    agg_state["assets"] = json!(agg_assets);
    agg_state["cards"] = json!(agg_cards);
    agg_state["transactions"] = json!(agg_transactions);
    agg_state["investmentValuations"] = json!(arr(state, "investmentValuations")
        .iter()
        .filter(|v| agg_investment_ids.contains(text(v, "investmentId")))
        .cloned()
        .collect::<Vec<_>>());
    agg_state["positionBatches"] = json!(arr(state, "positionBatches")
        .iter()
        .filter(|v| agg_investment_ids.contains(text(v, "investmentId")))
        .cloned()
        .collect::<Vec<_>>());
    for keep in ["prices", "rates", "categories", "members"] {
        agg_state[keep] = json!(arr(state, keep).to_vec());
    }

    let field = |snap: &Value, section: &str, key: &str| -> Value {
        snap.get(section)
            .and_then(|s| s.get(key))
            .cloned()
            .unwrap_or(Value::Null)
    };
    match crate::domain::snapshot_raw(&agg_state) {
        Ok(snap) => json!({
            "present": true,
            "cash": field(&snap, "summary", "cash"),
            "investments": field(&snap, "summary", "investments"),
            "assets": field(&snap, "portfolio", "assets"),
            "liabilities": field(&snap, "portfolio", "liabilities"),
            "netWorth": field(&snap, "summary", "netWorth"),
            "partial": field(&snap, "summary", "partial"),
        }),
        // Sem totais agregados em caso de estado aggregate inconsistente;
        // a redação em si continua válida e sem vazamento.
        Err(_) => Value::Null,
    }
}

pub fn redact_for_viewer(state: &Value, viewer: &Viewer) -> Result<(Value, Value), String> {
    if state.is_null() {
        // Estado vazio tratado como documento sem coleções.
    } else if !state.is_object() {
        return Err("Estado financeiro inválido.".into());
    }
    let flags = module_map(viewer);

    // Conjuntos visíveis (módulo ligado + can_view_details), calculados
    // sobre o estado original. Módulo desligado esvazia a coleção e,
    // por dependência, o que referencia os registros escondidos.
    let accounts_visible: HashSet<String> = if mod_on(&flags, "accounts") {
        arr(state, "accounts")
            .iter()
            .filter(|r| can_view_details(r, viewer))
            .map(|r| text(r, "id").to_owned())
            .collect()
    } else {
        HashSet::new()
    };
    let investments_visible: HashSet<String> = if mod_on(&flags, "investments") {
        arr(state, "investments")
            .iter()
            .filter(|r| can_view_details(r, viewer))
            .map(|r| text(r, "id").to_owned())
            .collect()
    } else {
        HashSet::new()
    };
    let goals_visible: HashSet<String> = if mod_on(&flags, "goals") {
        arr(state, "goals")
            .iter()
            .filter(|r| can_view_details(r, viewer))
            .map(|r| text(r, "id").to_owned())
            .collect()
    } else {
        HashSet::new()
    };
    let account_visible = |account_id: &str| -> bool {
        account_id.is_empty() || accounts_visible.contains(account_id)
    };

    let accounts_filtered: Vec<Value> = arr(state, "accounts")
        .iter()
        .filter(|r| accounts_visible.contains(text(r, "id")))
        .cloned()
        .collect();
    let investments_filtered: Vec<Value> = arr(state, "investments")
        .iter()
        .filter(|r| investments_visible.contains(text(r, "id")))
        .cloned()
        .collect();
    let goals_filtered: Vec<Value> = arr(state, "goals")
        .iter()
        .filter(|r| goals_visible.contains(text(r, "id")))
        .cloned()
        .collect();
    let assets_filtered: Vec<Value> = if mod_on(&flags, "portfolio") {
        arr(state, "assets")
            .iter()
            .filter(|r| can_view_details(r, viewer))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let budgets_filtered: Vec<Value> = if mod_on(&flags, "budgets") {
        arr(state, "budgets")
            .iter()
            .filter(|r| can_view_details(r, viewer))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let cards_filtered: Vec<Value> = if mod_on(&flags, "cards") {
        arr(state, "cards")
            .iter()
            .filter(|r| {
                can_view_details(r, viewer)
                    && account_visible(text(r, "accountId"))
                    // Com accountId informado, a conta precisa existir e ser visível.
                    && (text(r, "accountId").is_empty()
                        || find_by_id(state, "accounts", text(r, "accountId")).is_some())
            })
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let kept_card_ids: HashSet<String> =
        cards_filtered.iter().map(|r| text(r, "id").to_owned()).collect();

    // Fase 3.4: tags são recurso da família do módulo `transactions`;
    // sem o módulo, somem do snapshot (e das ferramentas de IA).
    let tags_filtered: Vec<Value> = if mod_on(&flags, "transactions") {
        arr(state, "tags").to_vec()
    } else {
        Vec::new()
    };
    let kept_tag_ids: HashSet<String> =
        tags_filtered.iter().map(|r| text(r, "id").to_owned()).collect();

    let transactions_filtered: Vec<Value> = if mod_on(&flags, "transactions") {
        let mut kept: Vec<Value> = Vec::new();
        for tx in arr(state, "transactions") {
            let origin = text(tx, "accountId");
            if !accounts_visible.contains(origin) {
                continue;
            }
            if text(tx, "kind") == "transfer"
                && !accounts_visible.contains(text(tx, "destinationAccountId"))
            {
                continue;
            }
            if text(tx, "kind").starts_with("investment_")
                && !investments_visible.contains(text(tx, "investmentId"))
            {
                continue;
            }
            let mut copy = tx.clone();
            sanitize_card_refs(&mut copy, &kept_card_ids);
            sanitize_tag_refs(&mut copy, &kept_tag_ids);
            kept.push(copy);
        }
        kept
    } else {
        Vec::new()
    };
    let kept_tx_ids: HashSet<String> =
        transactions_filtered.iter().map(|r| text(r, "id").to_owned()).collect();

    let recurrences_filtered: Vec<Value> = if mod_on(&flags, "transactions") {
        arr(state, "recurrences")
            .iter()
            .filter(|r| can_view_details(r, viewer) && account_visible(text(r, "accountId")))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let by_account = |collection: &str| -> Vec<Value> {
        if mod_on(&flags, "transactions") && mod_on(&flags, "imports") {
            arr(state, collection)
                .iter()
                .filter(|r| account_visible(text(r, "accountId")))
                .cloned()
                .collect()
        } else {
            Vec::new()
        }
    };
    let import_batches_filtered = by_account("importBatches");
    let import_rules_filtered = by_account("importRules");
    let imports_filtered: Vec<Value> =
        if mod_on(&flags, "transactions") && mod_on(&flags, "imports") {
            arr(state, "imports").to_vec()
        } else {
            Vec::new()
        };
    // Fase 2: estabelecimentos conhecidos são recurso da família ligado
    // ao módulo de importações; sem o módulo, somem do snapshot (e,
    // portanto, das sugestões determinísticas e das ferramentas de IA).
    let merchants_filtered: Vec<Value> = if mod_on(&flags, "imports") {
        arr(state, "merchants").to_vec()
    } else {
        Vec::new()
    };
    // Fase 4A: séries de índices são recurso da família do módulo
    // `investments`; sem o módulo, somem do snapshot (e dos analíticos/IA).
    let index_series_filtered: Vec<Value> = if mod_on(&flags, "investments") {
        arr(state, "indexSeries").to_vec()
    } else {
        Vec::new()
    };
    // Fase 4.6: composições de fundos são recurso da família do módulo
    // `investments`; sem o módulo, somem do snapshot (e do look-through/IA).
    let fund_compositions_filtered: Vec<Value> = if mod_on(&flags, "investments") {
        arr(state, "fundCompositions").to_vec()
    } else {
        Vec::new()
    };
    // Fase 5.2: vínculos empregatícios são filtrados por módulo `family` e
    // pela visibilidade do recurso (`can_view_details`); `aggregate` de
    // outro integrante fica escondido (salário não entra nos agregados).
    let employment_profiles_filtered: Vec<Value> = if mod_on(&flags, "family") {
        arr(state, "employmentProfiles")
            .iter()
            .filter(|r| can_view_details(r, viewer))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    // Fase 5.3: cenários salvos são filtrados pelo módulo `simulations` e
    // pela visibilidade do recurso (`can_view_details`); `aggregate` de
    // outro integrante fica escondido (cenário não entra nos agregados).
    let scenarios_filtered: Vec<Value> = if mod_on(&flags, "simulations") {
        arr(state, "scenarios")
            .iter()
            .filter(|r| can_view_details(r, viewer))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    // Fase 7A: sucessão e educação são filtradas pelo módulo `family` e
    // pela visibilidade do recurso (`can_view_details`); `aggregate` de
    // outro integrante fica escondido (não entra nos agregados).
    let succession_filtered: Vec<Value> = if mod_on(&flags, "family") {
        arr(state, "successionPlans")
            .iter()
            .filter(|r| can_view_details(r, viewer))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let education_filtered: Vec<Value> = if mod_on(&flags, "family") {
        arr(state, "educationPlans")
            .iter()
            .filter(|r| can_view_details(r, viewer))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    // Fase 8B: o estado persistido do alerta só é mantido quando a
    // entidade de origem é visível ao perfil (módulo + recurso). A
    // condição em si é recalculada sobre esta visão redigida; este
    // filtro é defesa em profundidade para registros mesclados.
    let kept_budget_ids: HashSet<String> =
        budgets_filtered.iter().map(|r| text(r, "id").to_owned()).collect();
    let alerts_filtered: Vec<Value> = if mod_on(&flags, "overview") {
        arr(state, "alerts")
            .iter()
            .filter(|r| match text(r, "kind") {
                "diagnosis" => true,
                "budget_over" => {
                    mod_on(&flags, "budgets")
                        && (text(r, "budgetId").is_empty()
                            || kept_budget_ids.contains(text(r, "budgetId")))
                }
                "goal_attention" => goals_visible.contains(text(r, "goalId")),
                "invoice_open" => mod_on(&flags, "cards"),
                "sync_failure" => mod_on(&flags, "sync"),
                "report_new" => mod_on(&flags, "ai"),
                // Fase 10 (0.12.0): alerta de backup pendente só existe para
                // quem pode fazer backup (proprietário/`manageUsers`).
                "backup_missing" => perm_bool(viewer, "manageUsers"),
                _ => false,
            })
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let valuations_filtered: Vec<Value> = if mod_on(&flags, "investments") {
        arr(state, "investmentValuations")
            .iter()
            .filter(|r| {
                text(r, "investmentId").is_empty()
                    || investments_visible.contains(text(r, "investmentId"))
            })
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let position_batches_filtered: Vec<Value> = if mod_on(&flags, "investments") {
        arr(state, "positionBatches")
            .iter()
            .filter(|r| {
                text(r, "investmentId").is_empty()
                    || investments_visible.contains(text(r, "investmentId"))
            })
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let goal_allocations_filtered: Vec<Value> = if mod_on(&flags, "goals") {
        arr(state, "goalAllocations")
            .iter()
            .filter(|alloc| {
                if !goals_visible.contains(text(alloc, "goalId")) {
                    return false;
                }
                let (kind, source) = allocation_source(alloc);
                if source.is_empty() {
                    return true;
                }
                match kind.as_str() {
                    "investment" => investments_visible.contains(&source),
                    "account" => accounts_visible.contains(&source),
                    _ => accounts_visible.contains(&source)
                        || investments_visible.contains(&source),
                }
            })
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let goal_contributions_filtered: Vec<Value> = if mod_on(&flags, "goals") {
        arr(state, "goalContributions")
            .iter()
            .filter(|c| goals_visible.contains(text(c, "goalId")))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let reconciliations_filtered: Vec<Value> = if mod_on(&flags, "transactions") {
        arr(state, "reconciliations")
            .iter()
            .filter(|record| {
                ["source", "target"].iter().all(|side| {
                    let referenced = text(&record[*side], "id");
                    referenced.is_empty() || kept_tx_ids.contains(referenced)
                })
            })
            .cloned()
            .collect()
    } else {
        Vec::new()
    };

    // users: owner vê todos; demais, só o próprio. pinHash nunca sai.
    let users_filtered: Vec<Value> = arr(state, "users")
        .iter()
        .filter(|u| viewer.role == "owner" || text(u, "id") == viewer.user_id)
        .map(|u| {
            let mut copy = u.clone();
            let has_pin = !text(&copy, "pinHash").is_empty();
            remove_keys(&mut copy, &["pinHash", "pin"]);
            copy["hasPin"] = json!(has_pin);
            copy
        })
        .collect();

    let mut redacted = if state.is_null() {
        json!({})
    } else {
        state.clone()
    };
    redacted["accounts"] = json!(accounts_filtered);
    redacted["transactions"] = json!(transactions_filtered);
    redacted["categories"] = json!(arr(state, "categories").to_vec());
    redacted["members"] = json!(arr(state, "members").to_vec());
    redacted["goals"] = json!(goals_filtered);
    redacted["investments"] = json!(investments_filtered);
    redacted["cards"] = json!(cards_filtered);
    redacted["recurrences"] = json!(recurrences_filtered);
    redacted["imports"] = json!(imports_filtered);
    redacted["importBatches"] = json!(import_batches_filtered);
    redacted["importRules"] = json!(import_rules_filtered);
    redacted["investmentValuations"] = json!(valuations_filtered);
    redacted["rates"] = json!(if mod_on(&flags, "investments") {
        arr(state, "rates").to_vec()
    } else {
        Vec::new()
    });
    redacted["prices"] = json!(if mod_on(&flags, "investments") {
        arr(state, "prices").to_vec()
    } else {
        Vec::new()
    });
    redacted["assets"] = json!(assets_filtered);
    redacted["positionBatches"] = json!(position_batches_filtered);
    redacted["goalAllocations"] = json!(goal_allocations_filtered);
    redacted["budgets"] = json!(budgets_filtered);
    redacted["reconciliations"] = json!(reconciliations_filtered);
    redacted["users"] = json!(users_filtered);
    redacted["goalContributions"] = json!(goal_contributions_filtered);
    redacted["syncTombstones"] = json!([]);
    // Fase 1: os limiares permanecem no estado de trabalho para o motor do
    // diagnóstico calcular sobre o snapshot redigido; `enrich` remove o
    // registro bruto da saída de quem não tem `manageUsers`.
    redacted["diagnosisSettings"] = json!(arr(state, "diagnosisSettings").to_vec());
    redacted["merchants"] = json!(merchants_filtered);
    redacted["tags"] = json!(tags_filtered);
    redacted["indexSeries"] = json!(index_series_filtered);
    redacted["fundCompositions"] = json!(fund_compositions_filtered);
    redacted["employmentProfiles"] = json!(employment_profiles_filtered);
    redacted["scenarios"] = json!(scenarios_filtered);
    redacted["successionPlans"] = json!(succession_filtered);
    redacted["educationPlans"] = json!(education_filtered);
    redacted["alerts"] = json!(alerts_filtered);

    let hidden_count = |collection: &str| -> i64 {
        let original = arr(state, collection).len() as i64;
        let kept = redacted[collection].as_array().map(Vec::len).unwrap_or(0) as i64;
        (original - kept).max(0)
    };
    let mut modules = Map::new();
    for name in MODULES {
        modules.insert(name.to_string(), json!(mod_on(&flags, name)));
    }
    let privacy = json!({
        "legacy": false,
        "restricted": true,
        "userId": viewer.user_id,
        "name": viewer.name,
        "role": viewer.role,
        "memberId": viewer.member_id,
        "readOnly": perm_bool(viewer, "readOnly"),
        "modules": Value::Object(modules),
        "permissions": {
            "manageUsers": perm_bool(viewer, "manageUsers"),
            "viewAggregates": perm_bool(viewer, "viewAggregates"),
            "exportData": perm_bool(viewer, "exportData"),
            "manageIntegrations": perm_bool(viewer, "manageIntegrations"),
        },
        "hidden": {
            "accounts": hidden_count("accounts"),
            "transactions": hidden_count("transactions"),
            "investments": hidden_count("investments"),
            "goals": hidden_count("goals"),
            "cards": hidden_count("cards"),
            "budgets": hidden_count("budgets"),
            "assets": hidden_count("assets"),
            "diagnosisSettings": if perm_bool(viewer, "manageUsers") {
                hidden_count("diagnosisSettings")
            } else {
                arr(state, "diagnosisSettings").len() as i64
            },
            "merchants": hidden_count("merchants"),
            "tags": hidden_count("tags"),
            "indexSeries": hidden_count("indexSeries"),
            "fundCompositions": hidden_count("fundCompositions"),
            "employmentProfiles": hidden_count("employmentProfiles"),
            "scenarios": hidden_count("scenarios"),
            "successionPlans": hidden_count("successionPlans"),
            "educationPlans": hidden_count("educationPlans"),
            "alerts": hidden_count("alerts"),
        },
        "aggregate": compute_aggregate(state, viewer),
    });
    Ok((redacted, privacy))
}

// ---------- divisão de despesas: relatório ----------

#[derive(Clone, Default)]
struct MemberAgg {
    paid: i64,
    share: i64,
}

#[derive(Default)]
struct PeriodAgg {
    members: HashMap<String, MemberAgg>,
    unassigned_paid: i64,
    unassigned_share: i64,
    total: i64,
    split: i64,
    unsplit: i64,
}

fn apply_expense(
    agg: &mut PeriodAgg,
    amount: i64,
    payer: Option<&str>,
    splits: Option<&[(String, i64)]>,
) {
    agg.total = agg.total.saturating_add(amount);
    match payer {
        Some(member) => {
            let entry = agg.members.entry(member.to_owned()).or_default();
            entry.paid = entry.paid.saturating_add(amount);
        }
        None => agg.unassigned_paid = agg.unassigned_paid.saturating_add(amount),
    }
    match splits {
        Some(list) => {
            agg.split = agg.split.saturating_add(amount);
            for (member, value) in list {
                let entry = agg.members.entry(member.clone()).or_default();
                entry.share = entry.share.saturating_add(*value);
            }
        }
        None => {
            agg.unsplit = agg.unsplit.saturating_add(amount);
            match payer {
                Some(member) => {
                    let entry = agg.members.entry(member.to_owned()).or_default();
                    entry.share = entry.share.saturating_add(amount);
                }
                None => {
                    agg.unassigned_share = agg.unassigned_share.saturating_add(amount)
                }
            }
        }
    }
}

fn member_lines(members: &[(String, String)], agg: &PeriodAgg) -> Value {
    Value::Array(
        members
            .iter()
            .map(|(id, name)| {
                let found = agg.members.get(id).cloned().unwrap_or_default();
                json!({
                    "memberId": id,
                    "name": name,
                    "paid": found.paid,
                    "share": found.share,
                    "balance": found.paid.saturating_sub(found.share),
                })
            })
            .collect(),
    )
}

fn expense_split_report(state: &Value) -> Value {
    let members: Vec<(String, String)> = arr(state, "members")
        .iter()
        .map(|m| (text(m, "id").to_owned(), text(m, "name").to_owned()))
        .collect();
    let mut accounts: HashMap<String, &Value> = HashMap::new();
    for account in arr(state, "accounts") {
        accounts.insert(text(account, "id").to_owned(), account);
    }
    let today = chrono::Local::now().date_naive();
    let mut overall = PeriodAgg::default();
    let mut months: BTreeMap<String, PeriodAgg> = BTreeMap::new();

    for tx in arr(state, "transactions") {
        if text(tx, "kind") != "expense" {
            continue;
        }
        if matches!(text(tx, "status"), "cancelled" | "planned") {
            continue;
        }
        let Some(date) = date_of(tx) else {
            continue;
        };
        if date > today {
            continue;
        }
        let Some(amount) = tx["amount"].as_i64().filter(|n| *n > 0) else {
            continue;
        };
        let Some(account) = accounts.get(text(tx, "accountId")).copied() else {
            continue;
        };
        if !account_is_brl(account) {
            continue;
        }
        let payer = attributed_member(state, tx, account);
        let valid_splits = tx["splits"]
            .as_array()
            .filter(|list| !list.is_empty())
            .and_then(|list| validate_splits(state, list, amount).ok());
        apply_expense(&mut overall, amount, payer.as_deref(), valid_splits.as_deref());
        let month_key = date.format("%Y-%m").to_string();
        let bucket = months.entry(month_key).or_default();
        apply_expense(bucket, amount, payer.as_deref(), valid_splits.as_deref());
    }

    let mut months_map = Map::new();
    for (key, agg) in &months {
        months_map.insert(
            key.clone(),
            json!({
                "members": member_lines(&members, agg),
                "unassignedPaid": agg.unassigned_paid,
                "unassignedShare": agg.unassigned_share,
                "totalExpense": agg.total,
                "splitExpense": agg.split,
                "unsplitExpense": agg.unsplit,
            }),
        );
    }
    json!({
        "members": member_lines(&members, &overall),
        "unassignedPaid": overall.unassigned_paid,
        "unassignedShare": overall.unassigned_share,
        "totalExpense": overall.total,
        "splitExpense": overall.split,
        "unsplitExpense": overall.unsplit,
        "months": Value::Object(months_map),
    })
}

pub fn enrich(state: &Value, result: &mut Value, privacy: &Value) -> Result<(), String> {
    if !result.is_object() {
        return Err("Resultado inválido.".into());
    }

    // Fonte dos cálculos: as coleções do próprio resultado quando presentes
    // (snapshot já calculado sobre o estado redigido); caso contrário, o
    // estado recebido. Isso mantém o relatório dentro do que o perfil vê
    // mesmo se o chamador passar o estado completo em `state`.
    let pick = |name: &str| -> Vec<Value> {
        match result.get(name).and_then(Value::as_array) {
            Some(list) => list.clone(),
            None => arr(state, name).to_vec(),
        }
    };
    let source = json!({
        "members": pick("members"),
        "accounts": pick("accounts"),
        "transactions": pick("transactions"),
        "goals": pick("goals"),
        "goalContributions": pick("goalContributions"),
    });

    let expense_split = expense_split_report(&source);
    result["expenseSplit"] = expense_split;

    // goalContributions: apenas de objetivos presentes no estado redigido.
    let goal_ids: HashSet<String> = arr(&source, "goals")
        .iter()
        .map(|g| text(g, "id").to_owned())
        .collect();
    let contributions: Vec<Value> = arr(&source, "goalContributions")
        .iter()
        .filter(|c| goal_ids.contains(text(c, "goalId")))
        .cloned()
        .collect();
    result["goalContributions"] = json!(contributions);

    let mut summary = Map::new();
    for goal in arr(&source, "goals") {
        let goal_id = text(goal, "id").to_owned();
        let mut total: i64 = 0;
        let mut count: i64 = 0;
        let mut by_member: BTreeMap<String, i64> = BTreeMap::new();
        let mut last_date: Option<String> = None;
        for contribution in contributions
            .iter()
            .filter(|c| text(c, "goalId") == goal_id)
        {
            total = total.saturating_add(contribution["amount"].as_i64().unwrap_or(0));
            count += 1;
            let member = text(contribution, "memberId");
            if !member.is_empty() {
                let entry = by_member.entry(member.to_owned()).or_insert(0);
                *entry = entry.saturating_add(contribution["amount"].as_i64().unwrap_or(0));
            }
            let date = text(contribution, "date");
            if !date.is_empty()
                && last_date.as_deref().map(|d| date > d).unwrap_or(true)
            {
                last_date = Some(date.to_owned());
            }
        }
        summary.insert(
            goal_id,
            json!({
                "total": total,
                "byMember": by_member,
                "count": count,
                "lastDate": last_date,
            }),
        );
    }
    result["goalContributionSummary"] = Value::Object(summary);

    // users: owner (e legado) vê todos; demais, só o próprio registro.
    let legacy = privacy["legacy"].as_bool().unwrap_or(false);
    let role = text(privacy, "role");
    let user_id = text(privacy, "userId");
    let users_filtered: Vec<Value> = result["users"]
        .as_array()
        .map(|users| {
            users
                .iter()
                .filter(|u| {
                    legacy || role == "owner" || (!user_id.is_empty() && text(u, "id") == user_id)
                })
                .map(|u| {
                    let mut copy = u.clone();
                    let has_pin = !text(&copy, "pinHash").is_empty()
                        || copy.get("hasPin").and_then(Value::as_bool).unwrap_or(false);
                    copy["hasPin"] = json!(has_pin);
                    copy
                })
                .collect()
        })
        .unwrap_or_default();
    result["users"] = json!(users_filtered);

    // Fase 1: quem não tem `manageUsers` não recebe o registro bruto de
    // limiares (os limiares efetivos seguem visíveis dentro de cada dimensão
    // do diagnóstico, por transparência do cálculo). Sem o módulo da visão
    // geral, diagnóstico/métricas/alertas do dashboard são removidos.
    let can_manage_settings = legacy || perm_bool_from(privacy, "manageUsers");
    if !can_manage_settings {
        result["diagnosisSettings"] = json!([]);
    }
    // Fase 4A: sem o módulo de investimentos, os analíticos saem do
    // snapshot (e das ferramentas de IA) — nada de vazar dados do módulo
    // negado. Sem o módulo de transações, os proventos (que nascem de
    // lançamentos) viram indisponíveis com motivo, nunca “zero” presumido.
    let investments_off =
        !legacy && privacy["modules"]["investments"] == Value::Bool(false);
    if investments_off {
        if let Some(obj) = result.as_object_mut() {
            obj.remove("investmentAnalytics");
        }
    } else if !legacy && privacy["modules"]["transactions"] == Value::Bool(false) {
        if let Some(income) = result["investmentAnalytics"]["income"].as_object_mut() {
            income.insert("available".into(), json!(false));
            income.insert(
                "reason".into(),
                json!("Proventos indisponíveis: o módulo de transações está desligado para este perfil e os lançamentos com dividend=true não são visíveis."),
            );
            income.insert("totalBrl".into(), Value::Null);
            income.insert("byInvestment".into(), json!([]));
            income.insert("byMonth".into(), json!([]));
            income.insert("byYear".into(), json!([]));
        }
    }
    // Fase 7A: sem o módulo `family`, resumos sucessório/educacional
    // derivados saem do snapshot (as coleções já vêm vazias da redação).
    let family_off = !legacy && privacy["modules"]["family"] == Value::Bool(false);
    if family_off {
        if let Some(obj) = result.as_object_mut() {
            obj.remove("successionSummary");
            obj.remove("educationSummary");
        }
    }
    let overview_off = !legacy && privacy["modules"]["overview"] == Value::Bool(false);
    if overview_off {
        if let Some(obj) = result.as_object_mut() {
            for key in [
                "diagnosis",
                "dashboardMetrics",
                "upcomingBills",
                "investmentDistributionByClass",
                "investmentDistributionByGeography",
                "dashboardAlerts",
                "alerts",
                "alertSummary",
            ] {
                obj.remove(key);
            }
        }
    }

    if let Some(obj) = result.as_object_mut() {
        obj.remove("syncTombstones");
    }
    strip_private_fields(result);
    result["privacy"] = privacy.clone();
    Ok(())
}

// ---------- divisão de despesas: prévia ----------

fn all_member_ids(state: &Value) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut ids = Vec::new();
    for member in arr(state, "members") {
        let id = text(member, "id");
        if !id.is_empty() && seen.insert(id.to_owned()) {
            ids.push(id.to_owned());
        }
    }
    ids
}

fn validate_member_ids(state: &Value, value: &Value) -> Result<Vec<String>, String> {
    let list = value
        .as_array()
        .ok_or("Selecione ao menos um integrante.")?;
    if list.is_empty() {
        return Err("Selecione ao menos um integrante.".into());
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut ids = Vec::new();
    for entry in list {
        let id = entry.as_str().filter(|s| !s.is_empty());
        let Some(id) = id else {
            return Err("Integrante não encontrado.".into());
        };
        if !member_exists(state, id) {
            return Err("Integrante não encontrado.".into());
        }
        if !seen.insert(id.to_owned()) {
            return Err("Integrante duplicado na divisão.".into());
        }
        ids.push(id.to_owned());
    }
    Ok(ids)
}

pub fn expense_split_preview(state: &Value, action: &Value) -> Result<Value, String> {
    let params = action
        .get("parameters")
        .filter(|v| !v.is_null())
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !params.is_object() {
        return Err("Parâmetros de divisão inválidos.".into());
    }
    let method = text(&params, "method").to_owned();
    if !matches!(method.as_str(), "equal" | "proportional_income" | "custom") {
        return Err("Método de divisão inválido.".into());
    }

    let today = chrono::Local::now().date_naive();

    // Valor: da despesa referenciada ou do parâmetro `amount`.
    let expense_id = text(&params, "expenseId").to_owned();
    let amount: i64 = if !expense_id.is_empty() {
        let tx = find_by_id(state, "transactions", &expense_id)
            .ok_or("Despesa não encontrada.")?;
        if text(tx, "kind") != "expense" {
            return Err("Divisão de despesas só se aplica a despesas.".into());
        }
        if matches!(text(tx, "status"), "cancelled" | "planned") {
            return Err("Despesa inválida para divisão.".into());
        }
        match date_of(tx) {
            Some(date) if date <= today => {}
            _ => return Err("Despesa inválida para divisão.".into()),
        }
        match find_by_id(state, "accounts", text(tx, "accountId")) {
            Some(account) if account_is_brl(account) => {}
            _ => {
                return Err(
                    "Divisão de despesas exige conta em reais (BRL).".into(),
                );
            }
        }
        let tx_amount = tx["amount"]
            .as_i64()
            .filter(|n| *n > 0)
            .ok_or("Despesa inválida para divisão.")?;
        if let Some(given) = params.get("amount").filter(|v| !v.is_null()) {
            if given.as_i64() != Some(tx_amount) {
                return Err("Valor informado difere do valor da despesa.".into());
            }
        }
        tx_amount
    } else {
        params["amount"]
            .as_i64()
            .filter(|n| *n > 0 && *n <= MAX_MONEY)
            .ok_or("Valor da divisão inválido.")?
    };

    if method == "custom" {
        let splits = params["splits"]
            .as_array()
            .filter(|list| !list.is_empty())
            .ok_or("Divisão personalizada inválida.")?;
        let cleaned = validate_splits(state, splits, amount)?;
        let total = amount as i128;
        let out: Vec<Value> = cleaned
            .iter()
            .map(|(member_id, value)| {
                json!({
                    "memberId": member_id,
                    "amount": value,
                    "shareBps": bps_of(*value as i128, total),
                })
            })
            .collect();
        return Ok(json!({
            "amount": amount,
            "method": method,
            "splits": out,
            "incomeFrom": Value::Null,
            "incomeTo": Value::Null,
            "incomes": {},
            "warnings": [],
        }));
    }

    let member_ids: Vec<String> = match params.get("memberIds").filter(|v| !v.is_null()) {
        Some(value) => validate_member_ids(state, value)?,
        None => {
            let ids = all_member_ids(state);
            if ids.is_empty() {
                return Err("Nenhum integrante cadastrado.".into());
            }
            ids
        }
    };

    if method == "equal" {
        let n = member_ids.len() as i64;
        let base = amount / n;
        let remainder = amount % n;
        let total = amount as i128;
        let out: Vec<Value> = member_ids
            .iter()
            .enumerate()
            .map(|(index, member_id)| {
                let value = base + if (index as i64) < remainder { 1 } else { 0 };
                json!({
                    "memberId": member_id,
                    "amount": value,
                    "shareBps": bps_of(value as i128, total),
                })
            })
            .collect();
        return Ok(json!({
            "amount": amount,
            "method": method,
            "splits": out,
            "incomeFrom": Value::Null,
            "incomeTo": Value::Null,
            "incomes": {},
            "warnings": [],
        }));
    }

    // proporcional_income: janela de 90 dias (hoje - 89 .. hoje)
    let from = today
        .checked_sub_days(chrono::Days::new(89))
        .ok_or("Data inválida.")?;
    let selected: HashSet<&str> = member_ids.iter().map(String::as_str).collect();
    let mut incomes: HashMap<String, i64> = member_ids
        .iter()
        .map(|id| (id.clone(), 0))
        .collect();
    let mut accounts: HashMap<String, &Value> = HashMap::new();
    for account in arr(state, "accounts") {
        accounts.insert(text(account, "id").to_owned(), account);
    }
    for tx in arr(state, "transactions") {
        if text(tx, "kind") != "income" {
            continue;
        }
        if matches!(text(tx, "status"), "cancelled" | "planned") {
            continue;
        }
        let Some(date) = date_of(tx) else {
            continue;
        };
        if date < from || date > today {
            continue;
        }
        let Some(value) = tx["amount"].as_i64().filter(|n| *n > 0) else {
            continue;
        };
        let Some(account) = accounts.get(text(tx, "accountId")).copied() else {
            continue;
        };
        if !account_is_brl(account) {
            continue;
        }
        if let Some(member) = attributed_member(state, tx, account) {
            if selected.contains(member.as_str()) {
                if let Some(entry) = incomes.get_mut(&member) {
                    *entry = entry.saturating_add(value);
                }
            }
        }
    }
    let total_income: i128 = incomes.values().map(|v| *v as i128).sum();
    if total_income <= 0 {
        return Err("Sem receitas no período para rateio proporcional.".into());
    }

    let total_amount = amount as i128;
    let mut floors: Vec<i128> = Vec::with_capacity(member_ids.len());
    let mut remainders: Vec<i128> = Vec::with_capacity(member_ids.len());
    let mut allocated: i128 = 0;
    for member_id in &member_ids {
        let income = incomes.get(member_id).copied().unwrap_or(0) as i128;
        let numerator = total_amount * income;
        let floor = numerator / total_income;
        floors.push(floor);
        remainders.push(numerator - floor * total_income);
        allocated += floor;
    }
    let remaining = usize::try_from(total_amount - allocated).unwrap_or(0);
    let mut order: Vec<usize> = (0..member_ids.len()).collect();
    order.sort_by(|&a, &b| remainders[b].cmp(&remainders[a]).then(a.cmp(&b)));
    for &index in order.iter().take(remaining) {
        floors[index] += 1;
    }

    let mut incomes_map = Map::new();
    let mut out: Vec<Value> = Vec::with_capacity(member_ids.len());
    for (index, member_id) in member_ids.iter().enumerate() {
        let income = incomes.get(member_id).copied().unwrap_or(0);
        incomes_map.insert(member_id.clone(), json!(income));
        out.push(json!({
            "memberId": member_id,
            "amount": floors[index] as i64,
            "shareBps": bps_of(income as i128, total_income),
            "income": income,
        }));
    }
    Ok(json!({
        "amount": amount,
        "method": method,
        "splits": out,
        "incomeFrom": from.to_string(),
        "incomeTo": today.to_string(),
        "incomes": Value::Object(incomes_map),
        "warnings": [],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, Duration};

    fn today() -> chrono::NaiveDate {
        chrono::Local::now().date_naive()
    }
    fn day(offset: i64) -> String {
        (today() + Duration::days(offset)).to_string()
    }
    fn today_s() -> String {
        today().to_string()
    }

    fn ids(list: &Value) -> Vec<String> {
        list.as_array()
            .map(|a| {
                a.iter()
                    .map(|v| v["id"].as_str().unwrap_or("").to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn add_user(
        state: &mut Value,
        id: &str,
        name: &str,
        role: &str,
        member_id: &str,
        pin: Option<&str>,
        permissions: Value,
        viewer: Option<&Viewer>,
    ) -> Value {
        let mut item = json!({
            "id": id, "name": name, "role": role, "active": true,
            "permissions": permissions,
        });
        if !member_id.is_empty() {
            item["memberId"] = json!(member_id);
        }
        if let Some(pin) = pin {
            item["pin"] = json!(pin);
        }
        prepare_put(state, "users", &mut item, viewer, None).unwrap();
        state["users"]
            .as_array_mut()
            .unwrap()
            .push(item.clone());
        item
    }

    fn sample_state() -> Value {
        let t = today_s();
        json!({
            "name": "Família Teste",
            "members": [
                {"id": "m1", "name": "Ana"},
                {"id": "m2", "name": "Beto"},
                {"id": "m3", "name": "Caio"}
            ],
            "categories": [{"id": "cat1", "name": "Geral"}],
            "accounts": [
                {"id": "acc_m1_private", "memberId": "m1", "visibility": "private", "initialBalance": 10000},
                {"id": "acc_m2_private", "memberId": "m2", "visibility": "private", "initialBalance": 20000},
                {"id": "acc_m2_shared", "memberId": "m2", "visibility": "shared", "initialBalance": 30000},
                {"id": "acc_m2_joint", "memberId": "m2", "visibility": "joint", "initialBalance": 40000},
                {"id": "acc_m2_aggregate", "memberId": "m2", "visibility": "aggregate", "initialBalance": 50000},
                {"id": "acc_legacy", "initialBalance": 6000}
            ],
            "transactions": [
                {"id": "tx_agg_income", "accountId": "acc_m2_aggregate", "kind": "income", "amount": 5000, "date": t, "status": "realized"}
            ],
            "goals": [
                {"id": "goal_m2_joint", "memberId": "m2", "visibility": "joint", "name": "Viagem", "target": 100000, "current": 0},
                {"id": "goal_m1_private", "memberId": "m1", "visibility": "private", "name": "Reserva", "target": 50000, "current": 0}
            ],
            "goalAllocations": [
                {"id": "alloc1", "goalId": "goal_m2_joint", "sourceKind": "account", "sourceId": "acc_m2_joint", "amount": 1000}
            ],
            "goalContributions": [
                {"id": "gc1", "goalId": "goal_m2_joint", "memberId": "m1", "amount": 1000, "date": t}
            ],
            "investments": [
                {"id": "inv_m1_joint", "memberId": "m1", "visibility": "joint", "amount": 1000, "currency": "BRL"}
            ],
            "investmentValuations": [
                {"id": "val1", "investmentId": "inv_m1_joint", "date": t, "amount": 1000}
            ],
            "positionBatches": [{"id": "pb1", "investmentId": "inv_m1_joint"}],
            "prices": [{"id": "price1", "symbol": "AAA", "date": t, "price": "1.00"}],
            "rates": [{"id": "rate1", "currency": "USD", "date": t, "rate": "5.00"}],
            "cards": [
                {"id": "card_m1", "accountId": "acc_m1_private", "memberId": "m1", "visibility": "joint", "limit": 1000, "closingDay": 1, "dueDay": 10}
            ],
            "recurrences": [
                {"id": "rec1", "accountId": "acc_m1_private", "memberId": "m1", "visibility": "joint", "kind": "expense", "amount": 100, "date": t}
            ],
            "importBatches": [{"id": "batch1", "accountId": "acc_m1_private", "count": 1}],
            "importRules": [{"id": "rule1", "accountId": "acc_m1_private"}],
            "imports": [{"id": "imp1"}],
            "reconciliations": [{"id": "recon1", "source": {"id": "tx_agg_income"}}],
            "users": [],
            "syncTombstones": [{"id": "tomb1", "collection": "accounts", "recordId": "x", "deletedAt": t}]
        })
    }

    /// Owner o1 (m1) + adulto a1 (m1) sobre `sample_state`.
    fn with_owner_adult() -> (Value, Viewer, Viewer) {
        let mut state = sample_state();
        add_user(&mut state, "o1", "Olivia", "owner", "m1", Some("1234"), json!({}), None);
        let owner = viewer_for(&state, "o1").unwrap();
        add_user(
            &mut state,
            "a1",
            "Ana",
            "adult",
            "m1",
            None,
            json!({}),
            Some(&owner),
        );
        let adult = viewer_for(&state, "a1").unwrap();
        (state, owner, adult)
    }

    fn manual_viewer(role: &str, member_id: &str, permissions: Value) -> Viewer {
        Viewer {
            user_id: "manual".into(),
            name: "Manual".into(),
            role: role.into(),
            member_id: member_id.into(),
            permissions,
        }
    }

    // ----- PIN / perfis públicos -----

    #[test]
    fn pin_hash_verify_and_invalid_formats() {
        let hash = hash_pin("1234").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_pin("1234", &hash));
        assert!(!verify_pin("1235", &hash));
        assert!(!verify_pin("", &hash));
        assert!(!verify_pin("1234", "não é um hash"));
        assert!(!verify_pin("1234", ""));
        let other = hash_pin("1234").unwrap();
        assert_ne!(hash, other, "salt aleatório por hash");
        assert!(verify_pin("1234", &other));
    }

    #[test]
    fn public_profiles_and_strip_hide_pin_hash() {
        let (state, _, _) = with_owner_adult();
        let profiles = public_profiles(&state);
        let list = profiles.as_array().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["hasPin"], true);
        assert_eq!(list[1]["hasPin"], false);
        for profile in list {
            assert!(profile.get("pinHash").is_none());
            assert!(profile.get("pin").is_none());
        }
        assert_eq!(list[0]["memberId"], "m1");
        assert_eq!(list[0]["role"], "owner");

        // enrich/strip: hash nunca aparece, hasPin exposto.
        let state2 = sample_state();
        let mut result2 = json!({
            "users": [{"id": "u1", "name": "X", "pinHash": "$argon2id$fake", "pin": "1234"}],
            "syncTombstones": [{"id": "t1"}]
        });
        enrich(&state2, &mut result2, &legacy_privacy()).unwrap();
        assert_eq!(result2["users"][0]["hasPin"], true);
        assert!(result2["users"][0].get("pinHash").is_none());
        assert!(result2["users"][0].get("pin").is_none());
        assert!(result2.get("syncTombstones").is_none());
    }

    #[test]
    fn first_owner_created_in_legacy_and_pin_validation() {
        let mut state = sample_state();
        let mut item = json!({
            "id": "first", "name": "  Olivia  ", "role": "adult",
            "pin": "9876", "pinHash": "lixo-do-input",
            "permissions": {"modules": {"accounts": false}, "readOnly": true}
        });
        prepare_put(&mut state, "users", &mut item, None, None).unwrap();
        assert_eq!(item["role"], "owner", "primeiro perfil é forçado a owner");
        assert_eq!(item["name"], "Olivia");
        assert_eq!(item["permissions"], default_permissions("owner"));
        assert!(item.get("pin").is_none());
        assert!(item.get("clearPin").is_none());
        let hash = item["pinHash"].as_str().unwrap();
        assert!(verify_pin("9876", hash));
        assert!(item["createdAt"].as_str().map(|s| !s.is_empty()).unwrap_or(false));
        assert_eq!(item["active"], true);

        for bad_pin in ["123", "1234567890123", "12a4", "12 34"] {
            let mut bad = json!({"id": "x", "name": "Y", "pin": bad_pin});
            assert!(
                prepare_put(&mut state, "users", &mut bad, None, None).is_err(),
                "pin {bad_pin} deveria ser rejeitado"
            );
        }
        let mut bad_name = json!({"id": "x", "name": "   "});
        assert_eq!(
            prepare_put(&mut state, "users", &mut bad_name, None, None).unwrap_err(),
            "Nome do perfil inválido."
        );
        let mut bad_role = json!({"id": "x", "name": "Y", "role": "admin"});
        assert!(prepare_put(&mut state, "users", &mut bad_role, None, None).is_err());
    }

    #[test]
    fn pin_preserved_on_edit_and_clear_pin() {
        let (mut state, owner, _) = with_owner_adult();
        let stored = state["users"][0].clone();
        let mut edit = stored.clone();
        edit["name"] = json!("Olivia Nova");
        prepare_put(&mut state, "users", &mut edit, Some(&owner), None).unwrap();
        assert_eq!(edit["pinHash"], stored["pinHash"], "hash preservado sem novo PIN");
        assert_eq!(edit["createdAt"], stored["createdAt"]);

        let mut cleared = stored.clone();
        cleared["clearPin"] = json!(true);
        prepare_put(&mut state, "users", &mut cleared, Some(&owner), None).unwrap();
        assert!(cleared.get("pinHash").is_none());

        let mut new_pin = stored.clone();
        new_pin["pin"] = json!("5555");
        prepare_put(&mut state, "users", &mut new_pin, Some(&owner), None).unwrap();
        assert!(verify_pin("5555", new_pin["pinHash"].as_str().unwrap()));
        assert!(!verify_pin("1234", new_pin["pinHash"].as_str().unwrap()));
    }

    #[test]
    fn adult_and_dependent_cannot_manage_users() {
        let (mut state, owner, adult) = with_owner_adult();
        add_user(
            &mut state,
            "d1",
            "Duda",
            "dependent",
            "m2",
            None,
            json!({}),
            Some(&owner),
        );
        let dependent = viewer_for(&state, "d1").unwrap();

        for viewer in [&adult, &dependent] {
            let mut item = json!({"id": "novo", "name": "Novo", "role": "adult"});
            assert_eq!(
                prepare_put(&mut state, "users", &mut item, Some(viewer), None).unwrap_err(),
                "Sem permissão para gerenciar perfis."
            );
            let action = json!({"type": "put", "collection": "users", "item": {"id": "novo", "name": "Novo"}});
            // Dependente padrão é readOnly: essa checagem vem antes no authorize.
            let expected = if viewer.role == "dependent" {
                "Este perfil é somente leitura."
            } else {
                "Sem permissão para gerenciar a família."
            };
            assert_eq!(authorize(&state, &action, Some(viewer)).unwrap_err(), expected);
            let member_action = json!({"type": "put", "collection": "members", "item": {"id": "m9", "name": "Z"}});
            if viewer.role == "dependent" {
                // readOnly dispara antes para dependente padrão.
                assert_eq!(
                    authorize(&state, &member_action, Some(viewer)).unwrap_err(),
                    "Este perfil é somente leitura."
                );
            } else {
                assert_eq!(
                    authorize(&state, &member_action, Some(viewer)).unwrap_err(),
                    "Sem permissão para gerenciar a família."
                );
            }
        }
        // Owner gerencia.
        let mut item = json!({"id": "novo", "name": "Novo", "role": "adult"});
        prepare_put(&mut state, "users", &mut item, Some(&owner), None).unwrap();
    }

    #[test]
    fn last_active_owner_is_protected() {
        let (mut state, owner, _) = with_owner_adult();
        let stored_owner = state["users"][0].clone();

        let mut demote = stored_owner.clone();
        demote["role"] = json!("adult");
        assert_eq!(
            prepare_put(&mut state, "users", &mut demote, Some(&owner), None).unwrap_err(),
            "É necessário manter ao menos um perfil proprietário ativo."
        );

        let mut deactivate = stored_owner.clone();
        deactivate["active"] = json!(false);
        assert!(prepare_put(&mut state, "users", &mut deactivate, Some(&owner), None).is_err());

        let delete = json!({"type": "delete", "collection": "users", "id": "o1"});
        assert_eq!(
            authorize(&state, &delete, Some(&owner)).unwrap_err(),
            "É necessário manter ao menos um perfil proprietário ativo."
        );

        // Com um segundo owner ativo, rebaixar o primeiro é permitido.
        add_user(&mut state, "o2", "Otto", "owner", "m2", None, json!({}), Some(&owner));
        let owner2 = viewer_for(&state, "o2").unwrap();
        let mut demote2 = stored_owner.clone();
        demote2["role"] = json!("adult");
        prepare_put(&mut state, "users", &mut demote2, Some(&owner2), None).unwrap();
        assert_eq!(demote2["role"], "adult");
        // Aplica a edição no estado (como o put do domínio faria ao gravar).
        let users = state["users"].as_array_mut().unwrap();
        let index = users.iter().position(|u| u["id"] == "o1").unwrap();
        users[index] = demote2;
        // E excluir o segundo (agora único owner ativo) volta a ser bloqueado.
        let delete2 = json!({"type": "delete", "collection": "users", "id": "o2"});
        assert!(authorize(&state, &delete2, Some(&owner2)).is_err());
    }

    #[test]
    fn normalize_permissions_defaults_and_merging() {
        // owner força tudo, ignorando o input.
        let owner = normalize_permissions(
            "owner",
            &json!({"modules": {"accounts": false}, "readOnly": true, "manageUsers": false}),
        )
        .unwrap();
        assert_eq!(owner, default_permissions("owner"));
        assert_eq!(owner["modules"]["sync"], true);

        let adult = normalize_permissions("adult", &Value::Null).unwrap();
        assert_eq!(adult["modules"]["imports"], false);
        assert_eq!(adult["modules"]["openFinance"], false);
        assert_eq!(adult["modules"]["sync"], false);
        assert_eq!(adult["modules"]["accounts"], true);
        assert_eq!(adult["modules"]["ai"], true);
        assert_eq!(adult["readOnly"], false);
        assert_eq!(adult["manageUsers"], false);
        assert_eq!(adult["viewAggregates"], true);
        assert_eq!(adult["exportData"], true);
        assert_eq!(adult["manageIntegrations"], false);

        let dependent = normalize_permissions("dependent", &json!({})).unwrap();
        for module in [
            "overview", "accounts", "transactions", "cards", "budgets", "goals",
            "simulations", "portfolio", "family",
        ] {
            assert_eq!(dependent["modules"][module], true, "{module}");
        }
        for module in ["investments", "reports", "imports", "openFinance", "ai", "sync"] {
            assert_eq!(dependent["modules"][module], false, "{module}");
        }
        assert_eq!(dependent["readOnly"], true);
        assert_eq!(dependent["viewAggregates"], false);
        assert_eq!(
            dependent["modules"].as_object().unwrap().len(),
            15,
            "objeto completo com as 15 chaves"
        );

        // Mescla parcial; desconhecidas ignoradas.
        let merged = normalize_permissions(
            "adult",
            &json!({"modules": {"imports": true, "moduloQueNaoExiste": true}, "readOnly": true, "chaveX": 1}),
        )
        .unwrap();
        assert_eq!(merged["modules"]["imports"], true);
        assert_eq!(merged["modules"]["sync"], false);
        assert_eq!(merged["readOnly"], true);
        assert!(merged["modules"].get("moduloQueNaoExiste").is_none());
        assert_eq!(merged["modules"].as_object().unwrap().len(), 15);

        assert!(normalize_permissions("adult", &json!({"modules": {"accounts": "sim"}})).is_err());
        assert!(normalize_permissions("adult", &json!("texto")).is_err());
        assert!(normalize_permissions("admin", &json!({})).is_err());
    }

    #[test]
    fn viewer_for_and_legacy_privacy() {
        let (state, owner, adult) = with_owner_adult();
        assert!(has_users(&state));
        assert!(!has_users(&sample_state()));
        assert!(!has_users(&json!({})));
        assert_eq!(adult.user_id, "a1");
        assert_eq!(adult.member_id, "m1");
        assert_eq!(adult.role, "adult");
        assert_eq!(adult.permissions["modules"]["accounts"], true);
        assert_eq!(owner.permissions["manageUsers"], true);
        assert!(viewer_for(&state, "inexistente").is_err());

        let mut raw = state.clone();
        raw["users"][1]["active"] = json!(false);
        assert_eq!(viewer_for(&raw, "a1").unwrap_err(), "Perfil inativo.");

        // Usuário cru com permissões parciais é normalizado no viewer_for.
        let mut raw2 = sample_state();
        raw2["users"] = json!([{
            "id": "u9", "name": "Cru", "role": "adult", "active": true,
            "permissions": {"modules": {"accounts": false}}
        }]);
        let viewer = viewer_for(&raw2, "u9").unwrap();
        assert_eq!(viewer.permissions["modules"]["accounts"], false);
        assert_eq!(viewer.permissions["modules"]["transactions"], true);

        let legacy = legacy_privacy();
        assert_eq!(legacy["legacy"], true);
        assert_eq!(legacy["restricted"], false);
        assert_eq!(legacy["userId"], Value::Null);
        assert_eq!(legacy["role"], "owner");
        assert_eq!(legacy["modules"]["sync"], true);
        assert_eq!(legacy["modules"].as_object().unwrap().len(), 15);
        assert_eq!(legacy["permissions"]["manageUsers"], true);
        assert_eq!(legacy["hidden"]["accounts"], 0);
        assert_eq!(legacy["aggregate"], Value::Null);
    }

    // ----- redação / visibilidade -----

    #[test]
    fn redact_visibility_private_shared_joint_aggregate_legacy() {
        let (state, _, adult) = with_owner_adult();
        let (redacted, privacy) = redact_for_viewer(&state, &adult).unwrap();

        let visible = ids(&redacted["accounts"]);
        assert!(visible.contains(&"acc_m1_private".to_string()), "própria privada");
        assert!(visible.contains(&"acc_m2_shared".to_string()), "shared de outro lê");
        assert!(visible.contains(&"acc_m2_joint".to_string()), "joint de outro lê");
        assert!(visible.contains(&"acc_legacy".to_string()), "legado é joint");
        assert!(!visible.contains(&"acc_m2_private".to_string()), "privada de outro some");
        assert!(!visible.contains(&"acc_m2_aggregate".to_string()), "aggregate não detalha");
        assert_eq!(privacy["hidden"]["accounts"], 2);
        assert_eq!(privacy["hidden"]["transactions"], 1, "tx da conta aggregate some");

        assert_eq!(privacy["legacy"], false);
        assert_eq!(privacy["restricted"], true);
        assert_eq!(privacy["userId"], "a1");
        assert_eq!(privacy["role"], "adult");
        assert_eq!(privacy["memberId"], "m1");
        assert_eq!(privacy["modules"]["accounts"], true);

        // Agregado: conta aggregate (50000) + receita de 5000 na mesma conta.
        let agg = &privacy["aggregate"];
        assert_eq!(agg["present"], true);
        assert_eq!(agg["cash"], 55000);
        assert_eq!(agg["investments"], 0);
        assert_eq!(agg["assets"], 55000);
        assert_eq!(agg["liabilities"], 0);
        assert_eq!(agg["netWorth"], 55000);
        assert_eq!(agg["partial"], false);

        // Snapshot sobre o redigido: totais sem privada alheia nem aggregate.
        let snap = crate::domain::snapshot_raw(&redacted).unwrap();
        assert_eq!(snap["summary"]["cash"], 10000 + 30000 + 40000 + 6000);

        // users: não-owner vê só o próprio, sem pinHash.
        let users = redacted["users"].as_array().unwrap();
        assert_eq!(users.len(), 1);
        assert_eq!(users[0]["id"], "a1");
        assert!(users[0].get("pinHash").is_none());
        assert!(redacted["syncTombstones"].as_array().unwrap().is_empty());

        // goals: joint de outro e própria privada aparecem.
        let goals = ids(&redacted["goals"]);
        assert!(goals.contains(&"goal_m2_joint".to_string()));
        assert!(goals.contains(&"goal_m1_private".to_string()));
    }

    #[test]
    fn redact_owner_sees_all_users_and_aggregate_with_investment_and_asset() {
        let (mut state, owner, adult) = with_owner_adult();
        let t = today_s();
        state["investments"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "inv_agg", "memberId": "m2", "visibility": "aggregate", "amount": 70000, "currency": "BRL"}));
        state["assets"] = json!([
            {"id": "asset_agg", "kind": "asset", "memberId": "m2", "visibility": "aggregate", "amount": 30000, "date": t, "currency": "BRL", "name": "Casa"},
            {"id": "asset_joint", "kind": "asset", "memberId": "m2", "visibility": "joint", "amount": 8000, "date": t, "currency": "BRL", "name": "Carro"}
        ]);

        let (redacted_adult, privacy_adult) = redact_for_viewer(&state, &adult).unwrap();
        let agg = &privacy_adult["aggregate"];
        assert_eq!(agg["cash"], 55000);
        assert_eq!(agg["investments"], 70000);
        // portfolio.assets é o total de ativos (caixa + investimentos + bens).
        assert_eq!(agg["assets"], 55000 + 70000 + 30000);
        assert_eq!(agg["netWorth"], 55000 + 70000 + 30000);
        assert!(ids(&redacted_adult["investments"]).iter().all(|id| id != "inv_agg"));
        assert!(ids(&redacted_adult["assets"]).iter().all(|id| id != "asset_agg"));
        assert!(ids(&redacted_adult["assets"]).contains(&"asset_joint".to_string()));

        let (redacted_owner, _) = redact_for_viewer(&state, &owner).unwrap();
        assert_eq!(redacted_owner["users"].as_array().unwrap().len(), 2);
        assert!(redacted_owner["users"][0].get("pinHash").is_none());
        assert_eq!(redacted_owner["users"][0]["hasPin"], true);
    }

    #[test]
    fn aggregate_null_without_permission_or_resources() {
        let (mut state, owner, _) = with_owner_adult();
        add_user(
            &mut state,
            "a2",
            "Sem Agregado",
            "adult",
            "m1",
            None,
            json!({"viewAggregates": false}),
            Some(&owner),
        );
        let viewer = viewer_for(&state, "a2").unwrap();
        let (_, privacy) = redact_for_viewer(&state, &viewer).unwrap();
        assert_eq!(privacy["aggregate"], Value::Null);
        assert_eq!(privacy["permissions"]["viewAggregates"], false);

        // Sem recursos aggregate de outros: null mesmo com permissão.
        let mut bare = sample_state();
        bare["accounts"] = json!([
            {"id": "only", "memberId": "m2", "visibility": "joint", "initialBalance": 100}
        ]);
        bare["transactions"] = json!([]);
        bare["users"] = json!([{
            "id": "u1", "name": "U", "role": "adult", "memberId": "m1", "active": true,
            "permissions": default_permissions("adult")
        }]);
        let viewer2 = viewer_for(&bare, "u1").unwrap();
        let (_, privacy2) = redact_for_viewer(&bare, &viewer2).unwrap();
        assert_eq!(privacy2["aggregate"], Value::Null);
    }

    #[test]
    fn redact_over_execute_built_state() {
        // Monta o estado com o motor existente (como o orquestrador fará).
        let mut state = json!({});
        let put = |s: &mut Value, collection: &str, item: Value| {
            crate::domain::execute(s, json!({"type": "put", "collection": collection, "item": item}))
                .unwrap();
        };
        put(&mut state, "members", json!({"id": "m1", "name": "Ana"}));
        put(&mut state, "members", json!({"id": "m2", "name": "Beto"}));
        put(&mut state, "accounts", json!({"id": "acc_agg", "memberId": "m2", "visibility": "aggregate", "initialBalance": 50000}));
        put(&mut state, "accounts", json!({"id": "acc_joint", "memberId": "m2", "visibility": "joint", "initialBalance": 7000}));
        put(
            &mut state,
            "transactions",
            json!({"id": "tx1", "accountId": "acc_agg", "kind": "income", "amount": 5000, "date": today_s()}),
        );

        // Usuários entram via prepare_put + push (papel do domínio pós-integração).
        add_user(&mut state, "o1", "Olivia", "owner", "m1", Some("1234"), json!({}), None);
        let owner = viewer_for(&state, "o1").unwrap();
        add_user(&mut state, "a1", "Ana", "adult", "m1", None, json!({}), Some(&owner));
        let adult = viewer_for(&state, "a1").unwrap();

        let (redacted, privacy) = redact_for_viewer(&state, &adult).unwrap();
        assert_eq!(privacy["aggregate"]["cash"], 55000);
        assert_eq!(ids(&redacted["accounts"]), vec!["acc_joint".to_string()]);
        let snap = crate::domain::snapshot_raw(&redacted).unwrap();
        assert_eq!(snap["summary"]["cash"], 7000);
    }

    #[test]
    fn disabled_modules_empty_collections() {
        let (mut state, owner, _) = with_owner_adult();
        add_user(
            &mut state,
            "no_tx",
            "Sem Transações",
            "adult",
            "m1",
            None,
            json!({"modules": {"transactions": false}}),
            Some(&owner),
        );
        let viewer = viewer_for(&state, "no_tx").unwrap();
        let (redacted, _) = redact_for_viewer(&state, &viewer).unwrap();
        assert!(redacted["transactions"].as_array().unwrap().is_empty());
        assert!(redacted["recurrences"].as_array().unwrap().is_empty());
        assert!(redacted["importBatches"].as_array().unwrap().is_empty());
        assert!(redacted["importRules"].as_array().unwrap().is_empty());
        assert!(redacted["reconciliations"].as_array().unwrap().is_empty());
        assert!(redacted["imports"].as_array().unwrap().is_empty());
        assert!(!redacted["accounts"].as_array().unwrap().is_empty());

        add_user(
            &mut state,
            "no_goals_inv",
            "Sem Objetivos",
            "adult",
            "m1",
            None,
            json!({"modules": {"goals": false, "investments": false, "budgets": false, "portfolio": false, "cards": false}}),
            Some(&owner),
        );
        let viewer2 = viewer_for(&state, "no_goals_inv").unwrap();
        let (redacted2, _) = redact_for_viewer(&state, &viewer2).unwrap();
        assert!(redacted2["goals"].as_array().unwrap().is_empty());
        assert!(redacted2["goalAllocations"].as_array().unwrap().is_empty());
        assert!(redacted2["goalContributions"].as_array().unwrap().is_empty());
        assert!(redacted2["investments"].as_array().unwrap().is_empty());
        assert!(redacted2["investmentValuations"].as_array().unwrap().is_empty());
        assert!(redacted2["positionBatches"].as_array().unwrap().is_empty());
        assert!(redacted2["prices"].as_array().unwrap().is_empty());
        assert!(redacted2["rates"].as_array().unwrap().is_empty());
        assert!(redacted2["assets"].as_array().unwrap().is_empty());
        assert!(redacted2["cards"].as_array().unwrap().is_empty());
        // users/members mínimos permanecem para o perfil funcionar.
        assert!(!redacted2["users"].as_array().unwrap().is_empty());
        assert!(!redacted2["members"].as_array().unwrap().is_empty());

        add_user(
            &mut state,
            "no_accounts",
            "Sem Contas",
            "adult",
            "m1",
            None,
            json!({"modules": {"accounts": false}}),
            Some(&owner),
        );
        let viewer3 = viewer_for(&state, "no_accounts").unwrap();
        let (redacted3, _) = redact_for_viewer(&state, &viewer3).unwrap();
        assert!(redacted3["accounts"].as_array().unwrap().is_empty());
    }

    // ----- autorização -----

    #[test]
    fn shared_reads_but_only_joint_edits_and_readonly_blocks() {
        let (state, _, adult) = with_owner_adult();
        let put_account = |id: &str| {
            json!({"type": "put", "collection": "accounts", "item": {"id": id, "memberId": "m2", "initialBalance": 1}})
        };
        assert!(authorize(&state, &put_account("acc_m2_joint"), Some(&adult)).is_ok());
        assert_eq!(
            authorize(&state, &put_account("acc_m2_shared"), Some(&adult)).unwrap_err(),
            "Sem permissão para alterar este registro."
        );
        assert!(authorize(&state, &put_account("acc_m2_private"), Some(&adult)).is_err());
        assert!(authorize(&state, &put_account("acc_m2_aggregate"), Some(&adult)).is_err());
        assert!(authorize(&state, &put_account("acc_m1_private"), Some(&adult)).is_ok());
        assert!(authorize(&state, &put_account("acc_legacy"), Some(&adult)).is_ok());

        let delete_account = |id: &str| json!({"type": "delete", "collection": "accounts", "id": id});
        assert!(authorize(&state, &delete_account("acc_m2_joint"), Some(&adult)).is_ok());
        assert_eq!(
            authorize(&state, &delete_account("acc_m2_shared"), Some(&adult)).unwrap_err(),
            "Sem permissão para excluir este registro."
        );

        // readOnly bloqueia qualquer mutação, mas leitura/snapshot passam.
        let readonly = manual_viewer("adult", "m1", {
            let mut p = default_permissions("adult");
            p["readOnly"] = json!(true);
            p
        });
        assert_eq!(
            authorize(&state, &put_account("acc_m1_private"), Some(&readonly)).unwrap_err(),
            "Este perfil é somente leitura."
        );
        assert!(authorize(&state, &json!({"type": "snapshot"}), Some(&readonly)).is_ok());
        assert!(authorize_read(&json!({"type": "simulate"}), Some(&readonly)).is_ok());
    }

    #[test]
    fn authorize_module_checks_and_read_actions() {
        let (state, owner, adult) = with_owner_adult();
        let no_tx = manual_viewer("adult", "m1", {
            let mut p = default_permissions("adult");
            p["modules"]["transactions"] = json!(false);
            p
        });
        let put_tx = json!({"type": "put", "collection": "transactions", "item": {"id": "t", "accountId": "acc_m1_private"}});
        assert_eq!(
            authorize(&state, &put_tx, Some(&no_tx)).unwrap_err(),
            "Módulo indisponível para este perfil: transactions."
        );
        assert!(authorize_read(&json!({"type": "expense_split_preview"}), Some(&no_tx)).is_err());
        assert!(authorize_read(&json!({"type": "simulate"}), Some(&no_tx)).is_ok());

        let no_sim = manual_viewer("dependent", "m1", {
            let mut p = default_permissions("dependent");
            p["modules"]["simulations"] = json!(false);
            p
        });
        for action_type in ["simulate", "monte_carlo", "retirement_plan", "real_estate_plan"] {
            assert!(
                authorize_read(&json!({"type": action_type}), Some(&no_sim)).is_err(),
                "{action_type}"
            );
        }
        assert!(authorize_read(&json!({"type": "snapshot"}), Some(&no_sim)).is_ok());
        assert!(authorize_read(&json!({"type": "qualquerOutra"}), Some(&no_sim)).is_ok());
        assert!(authorize_read(&json!({"type": "simulate"}), None).is_ok());
        assert!(authorize(&state, &put_tx, None).is_ok(), "legado: acesso total");

        // syncTombstones nunca é alterável por perfil autenticado.
        let tomb = json!({"type": "put", "collection": "syncTombstones", "item": {"id": "x"}});
        assert_eq!(
            authorize(&state, &tomb, Some(&adult)).unwrap_err(),
            "Registro interno não pode ser alterado diretamente."
        );
        let _ = owner;
    }

    #[test]
    fn authorize_transactions_cards_investments_ownership() {
        let (state, _, adult) = with_owner_adult();

        // Criação: origem precisa ser gerenciável; destino, ao menos visível.
        let create_tx = |account: &str, dest: Option<&str>| {
            let mut item = json!({"id": "new_tx", "accountId": account, "kind": "expense", "amount": 100});
            if let Some(dest) = dest {
                item["kind"] = json!("transfer");
                item["destinationAccountId"] = json!(dest);
            }
            json!({"type": "put", "collection": "transactions", "item": item})
        };
        assert!(authorize(&state, &create_tx("acc_m2_private", None), Some(&adult)).is_err());
        assert!(authorize(&state, &create_tx("acc_m2_shared", None), Some(&adult)).is_err());
        assert!(authorize(&state, &create_tx("acc_m2_joint", None), Some(&adult)).is_ok());
        assert!(authorize(&state, &create_tx("acc_m1_private", Some("acc_m2_private")), Some(&adult)).is_err());
        assert!(authorize(&state, &create_tx("acc_m1_private", Some("acc_m2_shared")), Some(&adult)).is_ok());

        // Edição/exclusão seguem a conta de origem existente.
        let mut st = state.clone();
        st["transactions"] = json!([
            {"id": "tx_own", "accountId": "acc_m1_private", "kind": "expense", "amount": 10},
            {"id": "tx_shared", "accountId": "acc_m2_shared", "kind": "expense", "amount": 10},
            {"id": "tx_joint", "accountId": "acc_m2_joint", "kind": "expense", "amount": 10}
        ]);
        for (id, ok) in [("tx_own", true), ("tx_joint", true), ("tx_shared", false)] {
            let put = json!({"type": "put", "collection": "transactions", "item": {"id": id, "accountId": "acc_m1_private", "kind": "expense", "amount": 10}});
            assert_eq!(authorize(&st, &put, Some(&adult)).is_ok(), ok, "put {id}");
            let del = json!({"type": "delete", "collection": "transactions", "id": id});
            assert_eq!(authorize(&st, &del, Some(&adult)).is_ok(), ok, "delete {id}");
        }

        // installment_purchase e import_batch: conta gerenciável.
        let installment = json!({"type": "installment_purchase", "item": {"accountId": "acc_m2_private"}});
        assert!(authorize(&st, &installment, Some(&adult)).is_err());
        let installment_ok = json!({"type": "installment_purchase", "item": {"accountId": "acc_m2_joint"}});
        assert!(authorize(&st, &installment_ok, Some(&adult)).is_ok());
        let import_batch = json!({"type": "import_batch", "accountId": "acc_m2_private", "rows": []});
        assert!(authorize(&st, &import_batch, Some(&adult)).is_err());

        // Cards: conta vinculada gerenciável na criação.
        let card_bad = json!({"type": "put", "collection": "cards", "item": {"id": "c_new", "accountId": "acc_m2_private"}});
        assert!(authorize(&st, &card_bad, Some(&adult)).is_err());
        let card_ok = json!({"type": "put", "collection": "cards", "item": {"id": "c_new", "accountId": "acc_m2_joint"}});
        assert!(authorize(&st, &card_ok, Some(&adult)).is_ok());

        // Investments: criação com conta privada de outro é barrada.
        let inv_bad = json!({"type": "put", "collection": "investments", "item": {"id": "i_new", "accountId": "acc_m2_private", "amount": 10}});
        assert!(authorize(&st, &inv_bad, Some(&adult)).is_err());
        let inv_ok = json!({"type": "put", "collection": "investments", "item": {"id": "i_new", "amount": 10}});
        assert!(authorize(&st, &inv_ok, Some(&adult)).is_ok());
    }

    #[test]
    fn authorize_goal_allocations_and_contributions() {
        let (mut state, _, adult) = with_owner_adult();
        state["goals"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "goal_m2_shared", "memberId": "m2", "visibility": "shared", "name": "S", "target": 100, "current": 0}));
        state["goals"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "goal_m2_private", "memberId": "m2", "visibility": "private", "name": "P", "target": 100, "current": 0}));

        // Aporte: objetivo apenas visível (shared/joint ok; private não).
        for (goal, ok) in [
            ("goal_m2_shared", true),
            ("goal_m2_joint", true),
            ("goal_m2_private", false),
            ("goal_m1_private", true),
        ] {
            let action = json!({"type": "put", "collection": "goalContributions", "item": {"id": "gc_new", "goalId": goal, "memberId": "m1", "amount": 100, "date": today_s()}});
            assert_eq!(authorize(&state, &action, Some(&adult)).is_ok(), ok, "{goal}");
        }

        // Alocação: objetivo gerenciável (shared não basta).
        for (goal, ok) in [
            ("goal_m2_shared", false),
            ("goal_m2_joint", true),
            ("goal_m2_private", false),
        ] {
            let action = json!({"type": "put", "collection": "goalAllocations", "item": {"id": "al_new", "goalId": goal, "sourceKind": "account", "sourceId": "acc_m1_private", "amount": 100}});
            assert_eq!(authorize(&state, &action, Some(&adult)).is_ok(), ok, "{goal}");
        }

        // Exclusão de aporte segue a visibilidade do objetivo.
        state["goalContributions"] = json!([
            {"id": "gc_shared", "goalId": "goal_m2_shared", "memberId": "m1", "amount": 10, "date": today_s()},
            {"id": "gc_private", "goalId": "goal_m2_private", "memberId": "m1", "amount": 10, "date": today_s()}
        ]);
        let del_ok = json!({"type": "delete", "collection": "goalContributions", "id": "gc_shared"});
        let del_bad = json!({"type": "delete", "collection": "goalContributions", "id": "gc_private"});
        assert!(authorize(&state, &del_ok, Some(&adult)).is_ok());
        assert!(authorize(&state, &del_bad, Some(&adult)).is_err());
    }

    #[test]
    fn require_helpers() {
        let (state, owner, adult) = with_owner_adult();
        assert!(require_module(None, "ai").is_ok());
        assert!(require_module(Some(&adult), "ai").is_ok());
        let no_ai = manual_viewer("adult", "m1", {
            let mut p = default_permissions("adult");
            p["modules"]["ai"] = json!(false);
            p
        });
        assert_eq!(
            require_module(Some(&no_ai), "ai").unwrap_err(),
            "Módulo indisponível para este perfil: ai."
        );
        assert!(require_permission(None, "manageUsers").is_ok());
        assert!(require_permission(Some(&owner), "manageUsers").is_ok());
        assert!(require_permission(Some(&adult), "manageUsers").is_err());
        assert!(is_owner_or_manager(None));
        assert!(is_owner_or_manager(Some(&owner)));
        assert!(!is_owner_or_manager(Some(&adult)));
        let _ = state;
    }

    // ----- prepare_put: recursos, transações, aportes -----

    #[test]
    fn prepare_put_preserves_creation_and_resource_visibility() {
        for collection in [
            "merchants", "tags", "indexSeries", "fundCompositions",
            "employmentProfiles", "scenarios", "successionPlans", "educationPlans",
        ] {
            let mut state = json!({});
            let mut item = json!({"id": "record"});
            prepare_put(&state, collection, &mut item, None, Some("device")).unwrap();
            assert!(!text(&item, "createdAt").is_empty());
            assert_eq!(item["updatedBy"], "device");
            let resource = matches!(
                collection, "employmentProfiles" | "scenarios" | "successionPlans" | "educationPlans"
            );
            assert_eq!(item.get("visibility").is_some(), resource);

            state[collection] = json!([{"id": "record", "createdAt": "original"}]);
            item["createdAt"] = json!("incoming");
            prepare_put(&state, collection, &mut item, None, None).unwrap();
            assert_eq!(item["createdAt"], "original");

            state[collection][0]["createdAt"] = Value::Null;
            item["createdAt"] = json!("legacy");
            prepare_put(&state, collection, &mut item, None, None).unwrap();
            assert_eq!(item["createdAt"], "legacy");
        }
    }

    #[test]
    fn prepare_put_resources_visibility_created_by_updated_at() {
        let (state, _, adult) = with_owner_adult();

        let mut item = json!({"id": "acc_new", "initialBalance": 100});
        prepare_put(&state, "accounts", &mut item, Some(&adult), Some("dev-1")).unwrap();
        assert_eq!(item["visibility"], "joint");
        assert_eq!(item["createdBy"], "a1");
        assert_eq!(item["memberId"], "m1", "memberId vem do viewer");
        assert_eq!(item["updatedBy"], "dev-1");
        assert!(item["updatedAt"].as_str().map(|s| !s.is_empty()).unwrap_or(false));

        let mut bad = json!({"id": "acc_bad", "visibility": "amigos"});
        assert_eq!(
            prepare_put(&state, "accounts", &mut bad, Some(&adult), None).unwrap_err(),
            "Visibilidade inválida."
        );

        // Sem device: updatedBy não é criado.
        let mut item2 = json!({"id": "acc_new2", "initialBalance": 1});
        prepare_put(&state, "accounts", &mut item2, Some(&adult), None).unwrap();
        assert!(item2.get("updatedBy").is_none());

        // Edição preserva visibility/createdBy/memberId existentes.
        let mut edit = json!({"id": "acc_m2_private", "initialBalance": 5, "createdBy": "spoof"});
        prepare_put(&state, "accounts", &mut edit, Some(&adult), None).unwrap();
        assert_eq!(edit["visibility"], "private");
        assert_eq!(edit["memberId"], "m2");

        // Budgets: memberId informado precisa existir.
        let mut budget = json!({"id": "bud_x", "memberId": "m99"});
        assert_eq!(
            prepare_put(&state, "budgets", &mut budget, Some(&adult), None).unwrap_err(),
            "Integrante não encontrado."
        );

        // Item não-objeto é rejeitado.
        let mut not_object = json!("texto");
        assert!(prepare_put(&state, "accounts", &mut not_object, Some(&adult), None).is_err());
    }

    #[test]
    fn prepare_put_transaction_splits() {
        let (mut state, _, adult) = with_owner_adult();
        state["accounts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "acc_usd", "currency": "USD", "initialBalance": 0}));

        let mut ok = json!({
            "id": "tx_split", "accountId": "acc_m1_private", "kind": "expense",
            "amount": 10000, "date": today_s(), "splitMode": "custom",
            "splits": [
                {"memberId": "m1", "amount": 6000, "shareBps": 6000},
                {"memberId": "m2", "amount": 4000}
            ]
        });
        prepare_put(&state, "transactions", &mut ok, Some(&adult), Some("dev-9")).unwrap();
        assert_eq!(ok["splits"][0], json!({"memberId": "m1", "amount": 6000}));
        assert_eq!(ok["splitMode"], "custom");
        assert_eq!(ok["visibility"], "joint");
        assert_eq!(ok["createdBy"], "a1");
        assert_eq!(ok["updatedBy"], "dev-9");

        let cases: Vec<(Value, &str)> = vec![
            (
                json!({"id": "t1", "accountId": "acc_m1_private", "kind": "income", "amount": 100, "splits": [{"memberId": "m1", "amount": 100}]}),
                "Divisão de despesas só se aplica a despesas.",
            ),
            (
                json!({"id": "t2", "accountId": "acc_usd", "kind": "expense", "amount": 100, "splits": [{"memberId": "m1", "amount": 100}]}),
                "Divisão de despesas exige conta em reais (BRL).",
            ),
            (
                json!({"id": "t3", "accountId": "acc_m1_private", "kind": "expense", "amount": 100, "splits": [{"memberId": "m1", "amount": 60}]}),
                "A soma da divisão deve ser igual ao valor da despesa.",
            ),
            (
                json!({"id": "t4", "accountId": "acc_m1_private", "kind": "expense", "amount": 100, "splits": [{"memberId": "m1", "amount": 50}, {"memberId": "m1", "amount": 50}]}),
                "Integrante duplicado na divisão.",
            ),
            (
                json!({"id": "t5", "accountId": "acc_m1_private", "kind": "expense", "amount": 100, "splits": [{"memberId": "m99", "amount": 100}]}),
                "Integrante não encontrado.",
            ),
            (
                json!({"id": "t6", "accountId": "acc_m1_private", "kind": "expense", "amount": 100, "splits": [{"memberId": "m1", "amount": 0}, {"memberId": "m2", "amount": 100}]}),
                "Valor da divisão inválido.",
            ),
            (
                json!({"id": "t7", "accountId": "acc_m1_private", "kind": "expense", "amount": 100, "splitMode": "magico", "splits": [{"memberId": "m1", "amount": 100}]}),
                "Modo de divisão inválido.",
            ),
        ];
        for (mut item, message) in cases {
            assert_eq!(
                prepare_put(&state, "transactions", &mut item, Some(&adult), None).unwrap_err(),
                message,
                "{item}"
            );
        }

        // splits vazio limpa divisão e modo.
        let mut cleared = json!({
            "id": "t8", "accountId": "acc_m1_private", "kind": "expense",
            "amount": 100, "splits": [], "splitMode": "equal"
        });
        prepare_put(&state, "transactions", &mut cleared, Some(&adult), None).unwrap();
        assert!(cleared.get("splits").is_none());
        assert!(cleared.get("splitMode").is_none());

        // splitMode sem splits é removido.
        let mut no_splits = json!({
            "id": "t9", "accountId": "acc_m1_private", "kind": "expense",
            "amount": 100, "splitMode": "equal"
        });
        prepare_put(&state, "transactions", &mut no_splits, Some(&adult), None).unwrap();
        assert!(no_splits.get("splitMode").is_none());
    }

    #[test]
    fn prepare_put_goal_contributions_validation() {
        let (state, _, adult) = with_owner_adult();

        let mut ok = json!({
            "id": "gc_new", "goalId": "goal_m2_joint", "amount": 2500,
            "date": today_s(), "note": "mensalidade"
        });
        prepare_put(&state, "goalContributions", &mut ok, Some(&adult), Some("dev-2")).unwrap();
        assert_eq!(ok["memberId"], "m1", "memberId preenchido a partir do viewer");
        assert_eq!(ok["createdBy"], "a1");
        assert_eq!(ok["updatedBy"], "dev-2");
        assert!(ok["createdAt"].as_str().map(|s| !s.is_empty()).unwrap_or(false));

        let cases: Vec<(Value, &str)> = vec![
            (
                json!({"goalId": "goal_x", "memberId": "m1", "amount": 100, "date": today_s()}),
                "Objetivo não encontrado.",
            ),
            (
                json!({"goalId": "goal_m2_joint", "memberId": "m99", "amount": 100, "date": today_s()}),
                "Integrante não encontrado.",
            ),
            (
                json!({"goalId": "goal_m2_joint", "memberId": "m1", "amount": 0, "date": today_s()}),
                "Valor do aporte inválido.",
            ),
            (
                json!({"goalId": "goal_m2_joint", "memberId": "m1", "amount": 9_007_199_254_740_992_i64, "date": today_s()}),
                "Valor do aporte inválido.",
            ),
            (
                json!({"goalId": "goal_m2_joint", "memberId": "m1", "amount": 100, "date": "22/12/2026"}),
                "Data do aporte inválida.",
            ),
            (
                json!({"goalId": "goal_m2_joint", "memberId": "m1", "amount": 100, "date": "2026-13-01"}),
                "Data do aporte inválida.",
            ),
        ];
        for (mut item, message) in cases {
            assert_eq!(
                prepare_put(&state, "goalContributions", &mut item, Some(&adult), None).unwrap_err(),
                message,
                "{item}"
            );
        }

        let mut long_note = json!({
            "goalId": "goal_m2_joint", "memberId": "m1", "amount": 100,
            "date": today_s(), "note": "x".repeat(201)
        });
        assert!(prepare_put(&state, "goalContributions", &mut long_note, Some(&adult), None).is_err());
    }

    // ----- expense_split_preview -----

    fn preview_state() -> Value {
        // Contas dos membros + rendas recentes.
        let mut state = sample_state();
        state["accounts"] = json!([
            {"id": "acc_m1", "memberId": "m1", "initialBalance": 0},
            {"id": "acc_m2", "memberId": "m2", "initialBalance": 0},
            {"id": "acc_usd", "memberId": "m1", "currency": "USD", "initialBalance": 0}
        ]);
        state["transactions"] = json!([
            {"id": "inc_m1", "accountId": "acc_m1", "kind": "income", "amount": 600000, "date": day(-10), "status": "realized"},
            {"id": "inc_m2_edge", "accountId": "acc_m2", "kind": "income", "amount": 400000, "date": day(-89), "status": "realized"},
            {"id": "inc_m2_old", "accountId": "acc_m2", "kind": "income", "amount": 999999, "date": day(-90), "status": "realized"},
            {"id": "inc_m1_planned", "accountId": "acc_m1", "kind": "income", "amount": 777000, "date": today_s(), "status": "planned"},
            {"id": "exp_brl", "accountId": "acc_m1", "kind": "expense", "amount": 5000, "date": today_s(), "status": "realized"},
            {"id": "exp_usd", "accountId": "acc_usd", "kind": "expense", "amount": 5000, "date": today_s(), "status": "realized"}
        ]);
        state
    }

    #[test]
    fn preview_equal_with_remainder_cents() {
        let state = preview_state();
        let action = json!({"type": "expense_split_preview", "parameters": {
            "amount": 10001, "method": "equal", "memberIds": ["m2", "m1", "m3"]
        }});
        let result = expense_split_preview(&state, &action).unwrap();
        let splits = result["splits"].as_array().unwrap();
        assert_eq!(splits[0]["memberId"], "m2");
        assert_eq!(splits[0]["amount"], 3334, "resto vai para os primeiros");
        assert_eq!(splits[1]["amount"], 3334);
        assert_eq!(splits[2]["amount"], 3333);
        assert_eq!(splits[0]["shareBps"], 3334);
        assert_eq!(splits[2]["shareBps"], 3333);
        assert_eq!(result["incomeFrom"], Value::Null);
        assert_eq!(result["incomes"], json!({}));

        // Padrão: todos os membros, na ordem cadastrada.
        let action2 = json!({"type": "expense_split_preview", "parameters": {"amount": 9000, "method": "equal"}});
        let result2 = expense_split_preview(&state, &action2).unwrap();
        assert_eq!(result2["splits"].as_array().unwrap().len(), 3);
        assert_eq!(result2["splits"][0]["amount"], 3000);

        // Erros de memberIds / método / valor.
        for params in [
            json!({"amount": 100, "method": "equal", "memberIds": []}),
            json!({"amount": 100, "method": "equal", "memberIds": ["m1", "m1"]}),
            json!({"amount": 100, "method": "equal", "memberIds": ["m99"]}),
            json!({"amount": 100, "method": "magico"}),
            json!({"amount": 0, "method": "equal"}),
            json!({"method": "equal"}),
        ] {
            assert!(
                expense_split_preview(&state, &json!({"type": "expense_split_preview", "parameters": params})).is_err(),
                "{params}"
            );
        }
    }

    #[test]
    fn preview_proportional_income_window_and_rounding() {
        let state = preview_state();
        let action = json!({"type": "expense_split_preview", "parameters": {
            "amount": 10001, "method": "proportional_income", "memberIds": ["m1", "m2"]
        }});
        let result = expense_split_preview(&state, &action).unwrap();
        // Renda 600000 (m1, -10d) x 400000 (m2, -89d dentro; -90d fora; planned fora).
        assert_eq!(result["incomes"]["m1"], 600000);
        assert_eq!(result["incomes"]["m2"], 400000);
        assert_eq!(result["incomeFrom"], day(-89));
        assert_eq!(result["incomeTo"], today_s());
        let splits = result["splits"].as_array().unwrap();
        // Ideal: 6000,6 e 4000,4 -> maior resto para m1.
        assert_eq!(splits[0]["amount"], 6001);
        assert_eq!(splits[1]["amount"], 4000);
        assert_eq!(splits[0]["shareBps"], 6000);
        assert_eq!(splits[1]["shareBps"], 4000);
        assert_eq!(splits[0]["income"], 600000);

        // Subconjunto: tudo para quem tem renda no período.
        let only_m2 = json!({"type": "expense_split_preview", "parameters": {
            "amount": 7000, "method": "proportional_income", "memberIds": ["m2"]
        }});
        let result2 = expense_split_preview(&state, &only_m2).unwrap();
        assert_eq!(result2["splits"][0]["amount"], 7000);

        // Sem renda dos selecionados no período.
        let broke = preview_state();
        let action3 = json!({"type": "expense_split_preview", "parameters": {
            "amount": 1000, "method": "proportional_income", "memberIds": ["m3"]
        }});
        assert_eq!(
            expense_split_preview(&broke, &action3).unwrap_err(),
            "Sem receitas no período para rateio proporcional."
        );
    }

    #[test]
    fn preview_custom_and_expense_id() {
        let state = preview_state();

        let custom = json!({"type": "expense_split_preview", "parameters": {
            "amount": 10000, "method": "custom",
            "splits": [{"memberId": "m2", "amount": 3333}, {"memberId": "m1", "amount": 6667}]
        }});
        let result = expense_split_preview(&state, &custom).unwrap();
        assert_eq!(result["splits"][0]["memberId"], "m2");
        assert_eq!(result["splits"][0]["shareBps"], 3333);
        assert_eq!(result["splits"][1]["shareBps"], 6667);

        for params in [
            json!({"amount": 10000, "method": "custom", "splits": [{"memberId": "m1", "amount": 1}]}),
            json!({"amount": 10000, "method": "custom"}),
            json!({"amount": 10000, "method": "custom", "splits": [{"memberId": "m1", "amount": 5000}, {"memberId": "m1", "amount": 5000}]}),
            json!({"amount": 10000, "method": "custom", "splits": [{"memberId": "m99", "amount": 10000}]}),
        ] {
            assert!(
                expense_split_preview(&state, &json!({"type": "expense_split_preview", "parameters": params})).is_err(),
                "{params}"
            );
        }

        // expenseId válido deriva o valor.
        let by_expense = json!({"type": "expense_split_preview", "parameters": {
            "expenseId": "exp_brl", "method": "equal", "memberIds": ["m1", "m2"]
        }});
        let result = expense_split_preview(&state, &by_expense).unwrap();
        assert_eq!(result["amount"], 5000);
        assert_eq!(result["splits"][0]["amount"], 2500);

        // amount divergente do expenseId.
        let mismatch = json!({"type": "expense_split_preview", "parameters": {
            "expenseId": "exp_brl", "amount": 5001, "method": "equal"
        }});
        assert!(expense_split_preview(&state, &mismatch).is_err());

        // Conta não-BRL, tipo errado e id inexistente.
        for expense_id in ["exp_usd", "inc_m1", "nao_existe"] {
            let action = json!({"type": "expense_split_preview", "parameters": {
                "expenseId": expense_id, "method": "equal"
            }});
            assert!(expense_split_preview(&state, &action).is_err(), "{expense_id}");
        }
        let usd = json!({"type": "expense_split_preview", "parameters": {
            "expenseId": "exp_usd", "method": "equal"
        }});
        assert_eq!(
            expense_split_preview(&state, &usd).unwrap_err(),
            "Divisão de despesas exige conta em reais (BRL)."
        );
    }

    // ----- relatório expenseSplit / goalContributionSummary (enrich) -----

    #[test]
    fn enrich_expense_split_report() {
        let prev_month_last_day = {
            let first = today().with_day(1).unwrap();
            (first - Duration::days(1)).to_string()
        };
        let mut state = sample_state();
        state["accounts"] = json!([
            {"id": "acc_m1", "memberId": "m1", "initialBalance": 0},
            {"id": "acc_m2", "memberId": "m2", "initialBalance": 0},
            {"id": "acc_sem_membro", "initialBalance": 0},
            {"id": "acc_usd", "currency": "USD", "initialBalance": 0}
        ]);
        state["transactions"] = json!([
            {"id": "e1", "accountId": "acc_m1", "kind": "expense", "amount": 10000, "date": today_s(), "status": "realized"},
            {"id": "e2", "accountId": "acc_m2", "kind": "expense", "amount": 9000, "date": today_s(), "status": "realized",
             "splits": [{"memberId": "m1", "amount": 6000}, {"memberId": "m2", "amount": 3000}]},
            {"id": "e3", "accountId": "acc_sem_membro", "kind": "expense", "amount": 5000, "date": today_s(), "status": "realized"},
            {"id": "e4_old", "accountId": "acc_m1", "kind": "expense", "amount": 2000, "date": prev_month_last_day, "status": "realized"},
            {"id": "e5_planned", "accountId": "acc_m1", "kind": "expense", "amount": 9999, "date": today_s(), "status": "planned"},
            {"id": "e6_usd", "accountId": "acc_usd", "kind": "expense", "amount": 8888, "date": today_s(), "status": "realized"},
            {"id": "e7_future", "accountId": "acc_m1", "kind": "expense", "amount": 7777, "date": day(1), "status": "realized"}
        ]);

        let mut result = json!({});
        enrich(&state, &mut result, &legacy_privacy()).unwrap();
        let report = &result["expenseSplit"];
        assert_eq!(report["totalExpense"], 10000 + 9000 + 5000 + 2000);
        assert_eq!(report["splitExpense"], 9000);
        assert_eq!(report["unsplitExpense"], 10000 + 5000 + 2000);
        assert_eq!(report["unassignedPaid"], 5000);
        assert_eq!(report["unassignedShare"], 5000);

        let lines = report["members"].as_array().unwrap();
        assert_eq!(lines.len(), 3, "uma linha por membro, mesmo com zeros");
        // m1: pagou e1+e4 (12000); parte = 12000 (sem split) + 6000 (split e2).
        assert_eq!(lines[0]["memberId"], "m1");
        assert_eq!(lines[0]["paid"], 12000);
        assert_eq!(lines[0]["share"], 18000);
        assert_eq!(lines[0]["balance"], -6000);
        // m2: pagou e2 (9000); parte = 3000 do split.
        assert_eq!(lines[1]["paid"], 9000);
        assert_eq!(lines[1]["share"], 3000);
        assert_eq!(lines[1]["balance"], 6000);
        // m3: zeros.
        assert_eq!(lines[2]["paid"], 0);
        assert_eq!(lines[2]["share"], 0);
        assert_eq!(lines[2]["balance"], 0);

        let current_month = today_s()[..7].to_string();
        let prev_month = prev_month_last_day[..7].to_string();
        let months = report["months"].as_object().unwrap();
        assert!(months.contains_key(&current_month));
        assert!(months.contains_key(&prev_month));
        assert_eq!(months[&current_month]["totalExpense"], 24000);
        assert_eq!(months[&prev_month]["totalExpense"], 2000);
        assert_eq!(months[&prev_month]["members"][0]["paid"], 2000);
    }

    #[test]
    fn enrich_goal_contribution_summary_and_filtering() {
        let (mut state, owner, _) = with_owner_adult();
        state["goalContributions"] = json!([
            {"id": "c1", "goalId": "goal_m2_joint", "memberId": "m1", "amount": 1000, "date": day(-20)},
            {"id": "c2", "goalId": "goal_m2_joint", "memberId": "m2", "amount": 2000, "date": day(-5)},
            {"id": "c3", "goalId": "goal_m2_joint", "memberId": "m1", "amount": 500, "date": day(-30)},
            {"id": "cX", "goalId": "goal_inexistente", "memberId": "m1", "amount": 999, "date": today_s()}
        ]);

        let mut result = json!({});
        enrich(&state, &mut result, &legacy_privacy()).unwrap();
        let summary = &result["goalContributionSummary"];
        assert_eq!(summary["goal_m2_joint"]["total"], 3500);
        assert_eq!(summary["goal_m2_joint"]["count"], 3);
        assert_eq!(summary["goal_m2_joint"]["byMember"]["m1"], 1500);
        assert_eq!(summary["goal_m2_joint"]["byMember"]["m2"], 2000);
        assert_eq!(summary["goal_m2_joint"]["lastDate"], day(-5));
        // Goal visível sem aportes entra com zeros.
        assert_eq!(summary["goal_m1_private"]["total"], 0);
        assert_eq!(summary["goal_m1_private"]["count"], 0);
        assert_eq!(summary["goal_m1_private"]["lastDate"], Value::Null);
        assert_eq!(summary["goal_m1_private"]["byMember"], json!({}));
        // Aporte de goal ausente é filtrado da lista.
        assert_eq!(result["goalContributions"].as_array().unwrap().len(), 3);
        assert!(result["goalContributions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["id"] != "cX"));

        // privacy do owner é anexada e users continuam sem hash.
        let (_, privacy) = redact_for_viewer(&state, &owner).unwrap();
        let mut result2 = json!({"users": state["users"].clone(), "syncTombstones": []});
        enrich(&state, &mut result2, &privacy).unwrap();
        assert_eq!(result2["privacy"]["userId"], "o1");
        assert_eq!(result2["users"].as_array().unwrap().len(), 2);
        assert!(result2["users"][0].get("pinHash").is_none());
        assert!(result2.get("syncTombstones").is_none());
    }

    #[test]
    fn enrich_prefers_result_collections_when_present() {
        let (state, adult) = {
            let (state, _, adult) = with_owner_adult();
            (state, adult)
        };
        let (_, privacy) = redact_for_viewer(&state, &adult).unwrap();
        // Resultado (sobre o redigido) sem transações visíveis: o relatório
        // não pode ressuscitar despesas do estado completo passado ao lado.
        let mut result = json!({
            "transactions": [], "accounts": [], "members": state["members"].clone(),
            "goals": [], "goalContributions": [], "users": []
        });
        enrich(&state, &mut result, &privacy).unwrap();
        assert_eq!(result["expenseSplit"]["totalExpense"], 0);
        assert_eq!(result["goalContributions"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn enrich_filters_users_for_non_owner() {
        let (state, _, adult) = with_owner_adult();
        let (_, privacy) = redact_for_viewer(&state, &adult).unwrap();
        // Mesmo que o snapshot bruto traga todos, enrich filtra para o próprio.
        let mut result = json!({"users": state["users"].clone()});
        enrich(&state, &mut result, &privacy).unwrap();
        let users = result["users"].as_array().unwrap();
        assert_eq!(users.len(), 1);
        assert_eq!(users[0]["id"], "a1");
        assert!(users[0].get("pinHash").is_none());
    }

    #[test]
    fn diagnosis_settings_write_requires_manage_users() {
        let (state, owner, adult) = with_owner_adult();
        let put = json!({"type":"put","collection":"diagnosisSettings","item":{"id":"diagnosis-default","debtGoodBps":1500}});
        let err = authorize(&state, &put, Some(&adult)).unwrap_err();
        assert!(err.contains("limiares"), "{err}");
        authorize(&state, &put, Some(&owner)).unwrap();
        // Adulto com manageUsers explícito também pode.
        let manager = manual_viewer(
            "adult",
            "m1",
            json!({"modules":{"overview":true},"manageUsers":true}),
        );
        authorize(&state, &put, Some(&manager)).unwrap();
        // Exclusão segue a mesma regra.
        let delete = json!({"type":"delete","collection":"diagnosisSettings","id":"diagnosis-default"});
        assert!(authorize(&state, &delete, Some(&adult)).is_err());
        authorize(&state, &delete, Some(&owner)).unwrap();
        // Legado (sem viewer) mantém o comportamento antigo.
        authorize(&state, &put, None).unwrap();
    }

    #[test]
    fn diagnosis_settings_redacted_from_output_but_used_in_computation() {
        let (mut state, owner, adult) = with_owner_adult();
        state["diagnosisSettings"] = json!([{"id":"diagnosis-default","liquidityGoodMonthsX10":99}]);
        let (redacted, privacy) = redact_for_viewer(&state, &adult).unwrap();
        // O estado de trabalho mantém os limiares para o motor calcular.
        assert_eq!(redacted["diagnosisSettings"].as_array().unwrap().len(), 1);
        assert_eq!(privacy["hidden"]["diagnosisSettings"], json!(1));

        let mut result = json!({
            "users": [], "diagnosisSettings": state["diagnosisSettings"].clone(),
            "diagnosis": {"dimensions": []}
        });
        enrich(&redacted, &mut result, &privacy).unwrap();
        assert_eq!(result["diagnosisSettings"], json!([]));

        let (_, owner_privacy) = redact_for_viewer(&state, &owner).unwrap();
        let mut owner_result = json!({
            "users": [], "diagnosisSettings": state["diagnosisSettings"].clone()
        });
        enrich(&redacted, &mut owner_result, &owner_privacy).unwrap();
        assert_eq!(owner_result["diagnosisSettings"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn diagnosis_snapshot_does_not_leak_denied_module_or_resource() {
        let (mut state, _, adult) = with_owner_adult();
        state["investments"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"inv_m2_private","memberId":"m2","visibility":"private","amount":999999,"currency":"BRL","assetClass":"ClasseSegredoM2","issuer":"EmissorSegredoM2","date": today_s()}));
        state["diagnosisSettings"] =
            json!([{"id":"diagnosis-default","liquidityGoodMonthsX10":42}]);

        // Adulto (m1): investimento privado de m2 não entra no diagnóstico.
        let mut working = state.clone();
        let snap = crate::domain::execute_as(
            &mut working,
            json!({"type":"snapshot"}),
            Some(&adult),
        )
        .unwrap();
        let text = snap.to_string();
        assert!(!text.contains("ClasseSegredoM2"), "{text}");
        assert!(!text.contains("EmissorSegredoM2"), "{text}");
        assert!(!text.contains("inv_m2_private"));
        // O registro bruto de limiares não sai para quem não gerencia perfis,
        // mas o limiar efetivo aparece transparentemente na dimensão.
        assert_eq!(snap["diagnosisSettings"], json!([]));
        let liquidity = snap["diagnosis"]["dimensions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["id"] == "liquidity")
            .unwrap();
        assert_eq!(liquidity["threshold"]["good"], json!(4.2));

        // Sem o módulo de investimentos, diversificação é no_data (não vaza).
        let mut perms = default_permissions("adult");
        perms["modules"]["investments"] = json!(false);
        let no_inv = manual_viewer("adult", "m1", perms);
        let mut working2 = state.clone();
        let snap2 = crate::domain::execute_as(
            &mut working2,
            json!({"type":"snapshot"}),
            Some(&no_inv),
        )
        .unwrap();
        let diversification = snap2["diagnosis"]["dimensions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["id"] == "diversification")
            .unwrap();
        assert_eq!(diversification["status"], "no_data");
        assert!(!snap2.to_string().contains("inv_m1_joint"));

        // Sem o módulo da visão geral, o diagnóstico some do snapshot.
        let mut perms2 = default_permissions("adult");
        perms2["modules"]["overview"] = json!(false);
        let no_overview = manual_viewer("adult", "m1", perms2);
        let mut working3 = state.clone();
        let snap3 = crate::domain::execute_as(
            &mut working3,
            json!({"type":"snapshot"}),
            Some(&no_overview),
        )
        .unwrap();
        assert!(snap3.get("diagnosis").is_none());
        assert!(snap3.get("dashboardAlerts").is_none());
    }

    #[test]
    fn merchants_require_imports_module_and_are_redacted_without_it() {
        let (mut state, owner, adult) = with_owner_adult();
        state["merchants"] = json!([{
            "id": "m-padaria", "name": "Padaria Central",
            "aliases": ["Padaria Central"], "categoryId": "cat1",
            "kind": "expense", "createdAt": "2026-01-01T00:00:00Z",
            "updatedAt": "2026-01-01T00:00:00Z"
        }]);
        let put = json!({"type":"put","collection":"merchants","item":{"id":"m2","name":"Posto","categoryId":"cat1","kind":"expense"}});

        // Adulto padrão não tem o módulo de importações: escrita negada
        // e leitura redigida (nada vaza para snapshot/IA).
        let err = authorize(&state, &put, Some(&adult)).unwrap_err();
        assert!(err.contains("Módulo indisponível"), "{err}");
        let (redacted, privacy) = redact_for_viewer(&state, &adult).unwrap();
        assert_eq!(redacted["merchants"].as_array().unwrap().len(), 0);
        assert_eq!(privacy["hidden"]["merchants"], json!(1));

        // Proprietário e adulto com o módulo passam; dependente (somente
        // leitura) é recusado antes de qualquer análise de módulo.
        authorize(&state, &put, Some(&owner)).unwrap();
        let mut perms = default_permissions("adult");
        perms["modules"]["imports"] = json!(true);
        let with_imports = manual_viewer("adult", "m1", perms);
        authorize(&state, &put, Some(&with_imports)).unwrap();
        let (redacted2, _) = redact_for_viewer(&state, &with_imports).unwrap();
        assert_eq!(redacted2["merchants"].as_array().unwrap().len(), 1);
        let dependent = manual_viewer("dependent", "m1", default_permissions("dependent"));
        let err = authorize(&state, &put, Some(&dependent)).unwrap_err();
        assert!(err.contains("somente leitura"), "{err}");

        // Exclusão segue o mesmo módulo.
        let delete = json!({"type":"delete","collection":"merchants","id":"m-padaria"});
        assert!(authorize(&state, &delete, Some(&adult)).is_err());
        authorize(&state, &delete, Some(&owner)).unwrap();

        // Snapshot sobre o perfil sem o módulo não expõe estabelecimentos.
        let mut working = state.clone();
        let snap = crate::domain::execute_as(
            &mut working,
            json!({"type":"snapshot"}),
            Some(&adult),
        )
        .unwrap();
        assert_eq!(snap["merchants"].as_array().unwrap().len(), 0);
        let mut working_owner = state.clone();
        let snap_owner = crate::domain::execute_as(
            &mut working_owner,
            json!({"type":"snapshot"}),
            Some(&owner),
        )
        .unwrap();
        assert_eq!(snap_owner["merchants"].as_array().unwrap().len(), 1);

        // prepare_put carimba createdAt na criação, preserva na edição
        // e sempre atualiza updatedAt (merge por dispositivo).
        let mut created = json!({
            "id": "m-new", "name": "Loja Nova", "aliases": ["Loja Nova"],
            "categoryId": "cat1", "kind": "expense"
        });
        prepare_put(&state, "merchants", &mut created, Some(&owner), Some("dev-1")).unwrap();
        let created_at = created["createdAt"].as_str().unwrap().to_string();
        assert!(!created_at.is_empty());
        assert!(created["updatedAt"].as_str().unwrap().len() >= created_at.len());
        assert_eq!(created["updatedBy"], json!("dev-1"));
        state["merchants"]
            .as_array_mut()
            .unwrap()
            .push(created.clone());
        let mut edited = created.clone();
        edited["name"] = json!("Loja Nova Editada");
        prepare_put(&state, "merchants", &mut edited, Some(&owner), None).unwrap();
        assert_eq!(edited["createdAt"], json!(created_at));
    }

    #[test]
    fn index_series_require_investments_module_and_are_redacted_without_it() {
        let (mut state, owner, adult) = with_owner_adult();
        state["indexSeries"] = json!([{
            "id": "idx-cdi-1", "name": "CDI", "kind": "cdi",
            "date": "2024-01-01", "value": "100", "source": "manual",
            "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z"
        }]);
        let mut perms = default_permissions("adult");
        perms["modules"]["investments"] = json!(false);
        let without_inv = manual_viewer("adult", "m1", perms);
        let put = json!({"type":"put","collection":"indexSeries","item":{"id":"idx2","name":"IPCA","date":"2024-01-01","value":"50"}});
        let import_action = json!({"type":"import_index_series","rows":[{"name":"CDI","date":"2024-02-01","value":"101"}]});

        // Sem o módulo: escrita/importação negadas e leitura redigida.
        let err = authorize(&state, &put, Some(&without_inv)).unwrap_err();
        assert!(err.contains("Módulo indisponível"), "{err}");
        assert!(authorize(&state, &import_action, Some(&without_inv)).is_err());
        let (redacted, privacy) = redact_for_viewer(&state, &without_inv).unwrap();
        assert_eq!(redacted["indexSeries"].as_array().unwrap().len(), 0);
        assert_eq!(privacy["hidden"]["indexSeries"], json!(1));

        // Com o módulo (owner e adulto padrão): liberado e visível.
        authorize(&state, &put, Some(&owner)).unwrap();
        authorize(&state, &put, Some(&adult)).unwrap();
        authorize(&state, &import_action, Some(&adult)).unwrap();
        let (redacted2, _) = redact_for_viewer(&state, &adult).unwrap();
        assert_eq!(redacted2["indexSeries"].as_array().unwrap().len(), 1);

        let dependent = manual_viewer("dependent", "m1", default_permissions("dependent"));
        let err = authorize(&state, &put, Some(&dependent)).unwrap_err();
        assert!(err.contains("somente leitura"), "{err}");

        // Exclusão segue o mesmo módulo.
        let delete = json!({"type":"delete","collection":"indexSeries","id":"idx-cdi-1"});
        assert!(authorize(&state, &delete, Some(&without_inv)).is_err());
        authorize(&state, &delete, Some(&owner)).unwrap();

        // Snapshot sem o módulo: coleção vazia e analíticos removidos.
        let mut working = state.clone();
        let snap = crate::domain::execute_as(
            &mut working,
            json!({"type":"snapshot"}),
            Some(&without_inv),
        )
        .unwrap();
        assert_eq!(snap["indexSeries"].as_array().unwrap().len(), 0);
        assert!(snap.get("investmentAnalytics").is_none(), "analíticos não podem vazar sem o módulo");

        // prepare_put carimba createdAt/updatedAt e updatedBy do dispositivo.
        let mut created = json!({"id":"idx-new","name":"CDI","kind":"cdi","date":"2024-03-01","value":"102"});
        prepare_put(&state, "indexSeries", &mut created, Some(&owner), Some("dev-1")).unwrap();
        let created_at = created["createdAt"].as_str().unwrap().to_string();
        assert!(!created_at.is_empty());
        assert!(created["updatedAt"].as_str().unwrap().len() >= created_at.len());
        assert_eq!(created["updatedBy"], json!("dev-1"));
        assert!(created.get("visibility").is_none());
    }

    #[test]
    fn fund_compositions_require_investments_module_and_are_redacted_without_it() {
        // Fase 4.6: mesmo regime de indexSeries, no módulo `investments`.
        let (mut state, owner, adult) = with_owner_adult();
        state["fundCompositions"] = json!([{
            "id": "comp-1", "symbol": "WRLD11", "asOf": "2024-06-01", "source": "manual",
            "holdings": [{"ticker": "AAPL", "name": "Apple", "weightBps": 5000, "country": "Estados Unidos", "currency": "USD", "sector": "Tecnologia"}],
            "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z"
        }]);
        let mut perms = default_permissions("adult");
        perms["modules"]["investments"] = json!(false);
        let without_inv = manual_viewer("adult", "m1", perms);
        let put = json!({"type":"put","collection":"fundCompositions","item":{"id":"comp-2","symbol":"VT","asOf":"2024-06-01","holdings":[{"ticker":"AAPL","weightBps":10000}]}});
        let import_action = json!({"type":"import_fund_compositions","rows":[{"symbol":"VT","asOf":"2024-06-01","holdings":[{"ticker":"AAPL","weightBps":10000}]}]});

        let err = authorize(&state, &put, Some(&without_inv)).unwrap_err();
        assert!(err.contains("Módulo indisponível"), "{err}");
        assert!(authorize(&state, &import_action, Some(&without_inv)).is_err());
        let (redacted, privacy) = redact_for_viewer(&state, &without_inv).unwrap();
        assert_eq!(redacted["fundCompositions"].as_array().unwrap().len(), 0);
        assert_eq!(privacy["hidden"]["fundCompositions"], json!(1));

        authorize(&state, &put, Some(&owner)).unwrap();
        authorize(&state, &put, Some(&adult)).unwrap();
        authorize(&state, &import_action, Some(&adult)).unwrap();
        let (redacted2, _) = redact_for_viewer(&state, &adult).unwrap();
        assert_eq!(redacted2["fundCompositions"].as_array().unwrap().len(), 1);

        let dependent = manual_viewer("dependent", "m1", default_permissions("dependent"));
        let err = authorize(&state, &put, Some(&dependent)).unwrap_err();
        assert!(err.contains("somente leitura"), "{err}");

        let delete = json!({"type":"delete","collection":"fundCompositions","id":"comp-1"});
        assert!(authorize(&state, &delete, Some(&without_inv)).is_err());
        authorize(&state, &delete, Some(&owner)).unwrap();

        // Snapshot sem o módulo: coleção some e os analíticos (com o
        // look-through) são removidos pelo enrich.
        let mut working = state.clone();
        let snap = crate::domain::execute_as(
            &mut working,
            json!({"type":"snapshot"}),
            Some(&without_inv),
        )
        .unwrap();
        assert_eq!(snap["fundCompositions"].as_array().unwrap().len(), 0);
        assert!(snap.get("investmentAnalytics").is_none(), "look-through não pode vazar sem o módulo");

        // prepare_put carimba createdAt/updatedAt e updatedBy do dispositivo.
        let mut created = json!({"id":"comp-new","symbol":"AVUV","asOf":"2024-06-01","holdings":[{"ticker":"X","weightBps":10000}]});
        prepare_put(&state, "fundCompositions", &mut created, Some(&owner), Some("dev-1")).unwrap();
        let created_at = created["createdAt"].as_str().unwrap().to_string();
        assert!(!created_at.is_empty());
        assert!(created["updatedAt"].as_str().unwrap().len() >= created_at.len());
        assert_eq!(created["updatedBy"], json!("dev-1"));
        assert!(created.get("visibility").is_none());
    }

    #[test]
    fn tags_require_transactions_module_and_are_redacted_without_it() {
        let (mut state, owner, adult) = with_owner_adult();
        state["tags"] = json!([{
            "id": "tag-viagem", "name": "Viagem", "color": "#112233",
            "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z"
        }]);
        state["accounts"] = json!([{
            "id": "acc1", "name": "Conta", "type": "checking", "currency": "BRL",
            "initialBalance": 100000, "memberId": "m1", "visibility": "joint"
        }]);
        state["transactions"] = json!([{
            "id": "tx1", "kind": "expense", "accountId": "acc1", "amount": 1000,
            "date": "2026-01-10", "description": "Hotel", "status": "realized",
            "tagIds": ["tag-viagem"]
        }]);
        // Adulto padrão deste fixture não tem... (ver with_owner_adult): usa
        // um manual view sem o módulo para a negação e o owner para liberar.
        let mut perms = default_permissions("adult");
        perms["modules"]["transactions"] = json!(false);
        let without_tx = manual_viewer("adult", "m1", perms);
        let put = json!({"type":"put","collection":"tags","item":{"id":"tag-nova","name":"Nova"}});

        let err = authorize(&state, &put, Some(&without_tx)).unwrap_err();
        assert!(err.contains("Módulo indisponível"), "{err}");
        let (redacted, privacy) = redact_for_viewer(&state, &without_tx).unwrap();
        assert_eq!(redacted["tags"].as_array().unwrap().len(), 0);
        assert_eq!(privacy["hidden"]["tags"], json!(1));

        authorize(&state, &put, Some(&owner)).unwrap();
        authorize(&state, &put, Some(&adult)).unwrap();
        let (redacted2, _) = redact_for_viewer(&state, &adult).unwrap();
        assert_eq!(redacted2["tags"].as_array().unwrap().len(), 1);
        assert_eq!(redacted2["transactions"][0]["tagIds"], json!(["tag-viagem"]));

        let dependent = manual_viewer("dependent", "m1", default_permissions("dependent"));
        let err = authorize(&state, &put, Some(&dependent)).unwrap_err();
        assert!(err.contains("somente leitura"), "{err}");

        // Exclusão segue o mesmo módulo.
        let delete = json!({"type":"delete","collection":"tags","id":"tag-viagem"});
        assert!(authorize(&state, &delete, Some(&without_tx)).is_err());
        authorize(&state, &delete, Some(&owner)).unwrap();

        // prepare_put carimba createdAt/updatedAt (merge por dispositivo).
        let mut created = json!({"id": "tag-nova", "name": "Nova"});
        prepare_put(&state, "tags", &mut created, Some(&owner), Some("dev-1")).unwrap();
        let created_at = created["createdAt"].as_str().unwrap().to_string();
        assert!(!created_at.is_empty());
        assert_eq!(created["updatedBy"], json!("dev-1"));
        state["tags"].as_array_mut().unwrap().push(created.clone());
        let mut edited = created.clone();
        edited["name"] = json!("Nova Editada");
        prepare_put(&state, "tags", &mut edited, Some(&owner), None).unwrap();
        assert_eq!(edited["createdAt"], json!(created_at));
    }

    #[test]
    fn prepare_put_account_holders_multi_and_legacy() {
        let (state, _, adult) = with_owner_adult();

        // Lista explícita: deduplica na ordem e normaliza memberId.
        let mut item = json!({"id": "acc_multi", "initialBalance": 1, "memberIds": ["m2", "m1", "m2"]});
        prepare_put(&state, "accounts", &mut item, Some(&adult), None).unwrap();
        assert_eq!(item["memberIds"], json!(["m2", "m1"]));
        assert_eq!(item["memberId"], json!("m2"));

        // Erros: integrante inexistente, não-texto, vazio, lista inválida.
        for bad in [
            json!({"id": "b1", "memberIds": ["m99"]}),
            json!({"id": "b2", "memberIds": ["m1", 2]}),
            json!({"id": "b3", "memberIds": [""]}),
            json!({"id": "b4", "memberIds": "m1"}),
        ] {
            let mut bad = bad;
            assert!(prepare_put(&state, "accounts", &mut bad, Some(&adult), None).is_err(), "{bad}");
        }

        // Só `memberId`: deriva a lista de um titular.
        let mut legacy = json!({"id": "acc_leg", "initialBalance": 1, "memberId": "m2"});
        prepare_put(&state, "accounts", &mut legacy, Some(&adult), None).unwrap();
        assert_eq!(legacy["memberIds"], json!(["m2"]));
        assert_eq!(legacy["memberId"], json!("m2"));

        // Sem titular informado: herda o integrante do perfil (adult = m1).
        let mut inherited = json!({"id": "acc_new", "initialBalance": 1});
        prepare_put(&state, "accounts", &mut inherited, Some(&adult), None).unwrap();
        assert_eq!(inherited["memberIds"], json!(["m1"]));
        assert_eq!(inherited["memberId"], json!("m1"));

        // Edição parcial de conta antiga (só memberId gravado) preserva a
        // lista derivada; edição com a lista completa a substitui.
        let mut edit = json!({"id": "acc_m2_private", "initialBalance": 5});
        prepare_put(&state, "accounts", &mut edit, Some(&adult), None).unwrap();
        assert_eq!(edit["memberIds"], json!(["m2"]));
        let mut edit_multi = json!({"id": "acc_m2_private", "initialBalance": 5, "memberIds": ["m2", "m3"]});
        prepare_put(&state, "accounts", &mut edit_multi, Some(&adult), None).unwrap();
        assert_eq!(edit_multi["memberIds"], json!(["m2", "m3"]));
        assert_eq!(edit_multi["memberId"], json!("m2"));
    }

    #[test]
    fn attributed_member_multi_holder_rules() {
        let state = json!({
            "members": [{"id": "m1"}, {"id": "m2"}, {"id": "m3"}]
        });
        let multi = json!({"id": "multi", "memberIds": ["m1", "m2"], "memberId": "m1"});
        let single = json!({"id": "single", "memberId": "m1"});
        let legacy = json!({"id": "legacy", "memberIds": ["m1"], "memberId": "m1"});
        // Multi-titular: sem memberId fica não atribuído.
        assert_eq!(attributed_member(&state, &json!({"id": "t1"}), &multi), None);
        // Multi-titular com titular: atribuído.
        assert_eq!(
            attributed_member(&state, &json!({"id": "t2", "memberId": "m2"}), &multi),
            Some("m2".to_owned())
        );
        // Multi-titular com não titular: não atribuído no relatório.
        assert_eq!(
            attributed_member(&state, &json!({"id": "t3", "memberId": "m3"}), &multi),
            None
        );
        // Titular único (legado): sem memberId cai para o titular da conta;
        // com memberId de outro pagador, vale o informado.
        assert_eq!(
            attributed_member(&state, &json!({"id": "t4"}), &single),
            Some("m1".to_owned())
        );
        assert_eq!(
            attributed_member(&state, &json!({"id": "t5", "memberId": "m2"}), &single),
            Some("m2".to_owned())
        );
        assert_eq!(
            attributed_member(&state, &json!({"id": "t6"}), &legacy),
            Some("m1".to_owned())
        );
        // Coerência na escrita: só multi-titular valida titularidade.
        assert!(validate_attribution_holder(&multi, &json!({"memberId": "m2"})).is_ok());
        assert!(validate_attribution_holder(&multi, &json!({})).is_ok());
        assert!(validate_attribution_holder(&multi, &json!({"memberId": "m3"})).is_err());
        assert!(validate_attribution_holder(&single, &json!({"memberId": "m3"})).is_ok());
    }

    #[test]
    fn authorize_loan_link_requires_manageable_liability() {
        let (mut state, _, adult) = with_owner_adult();
        state["assets"] = json!([
            {"id": "liab_private_m2", "kind": "liability", "memberId": "m2", "visibility": "private", "amount": 1000, "date": today_s()},
            {"id": "liab_joint_m2", "kind": "liability", "memberId": "m2", "visibility": "joint", "amount": 1000, "date": today_s()}
        ]);
        let loan_put = |link: &str| {
            json!({"type": "put", "collection": "accounts", "item": {
                "id": "loan_new", "type": "loan", "loanPrincipal": 100000,
                "loanLiabilityId": link
            }})
        };
        // Adulto (m1) não gerencia o passivo privado de m2: vínculo recusado.
        assert_eq!(
            authorize(&state, &loan_put("liab_private_m2"), Some(&adult)).unwrap_err(),
            "Sem permissão para alterar este registro."
        );
        // Passivo conjunto é gerenciável por qualquer perfil com o módulo.
        assert!(authorize(&state, &loan_put("liab_joint_m2"), Some(&adult)).is_ok());
        // Sem vínculo, nada muda.
        assert!(authorize(&state, &loan_put(""), Some(&adult)).is_ok());
    }
}
