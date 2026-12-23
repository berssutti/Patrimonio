mod ai;
mod audit;
mod backup;
mod device_sync;
mod domain;
mod family;
mod import_xlsx;
mod integrity;
#[cfg(test)]
mod homologacao;
mod ledger;
mod trash;
mod open_finance;
mod returns;
mod updater;
mod vault;
#[cfg(feature = "desktop")]
mod desktop {
    use super::ai::{self, AiRuntime, SharedVault};
    use super::backup;
    use super::device_sync;
    use super::family::{self, Viewer};
    use super::import_xlsx;
    use super::open_finance::{self, OpenFinanceRuntime};
    use super::updater;
    use super::vault::{atomic, Vault};
    use rfd::FileDialog;
    use serde_json::{json, Value};
    use std::{
        path::Path,
        sync::{Arc, Mutex, MutexGuard},
    };
    use tauri::{Manager, State};
    use zeroize::Zeroizing;
    type AppState<'a> = State<'a, SharedVault>;

    /// Perfil ativo da sessão. Vive apenas em memória e é limpo ao bloquear,
    /// restaurar ou trocar de perfil. O cofre continua sendo aberto pela senha
    /// mestra; o perfil define o que a interface e a IA podem ver e fazer.
    #[derive(Default)]
    struct SessionRuntime {
        active: Mutex<Option<String>>,
    }
    impl SessionRuntime {
        fn active(&self) -> Option<String> {
            self.active.lock().ok().and_then(|guard| guard.clone())
        }
        fn set(&self, id: Option<String>) {
            if let Ok(mut guard) = self.active.lock() {
                *guard = id;
            }
        }
    }
    type Result<T> = std::result::Result<T, String>;
    fn access<'a>(s: &'a AppState) -> Result<MutexGuard<'a, Vault>> {
        s.inner()
            .lock()
            .map_err(|_| "Reinicie o aplicativo.".into())
    }
    fn locked_vault(s: &AppState) -> Result<Arc<Mutex<Vault>>> {
        Ok(s.inner().clone())
    }
    /// Resolve o perfil ativo a partir do cofre desbloqueado. Sem perfis
    /// cadastrados retorna `None` (modo legado com acesso total).
    fn current_viewer(vault: &Vault, session: &SessionRuntime) -> Result<Option<Viewer>> {
        if vault.locked() {
            return Err("Espaço bloqueado.".into());
        }
        let document = vault.ai_document()?;
        if !family::has_users(&document) {
            return Ok(None);
        }
        let id = session
            .active()
            .ok_or("Selecione um perfil para continuar.")?;
        Ok(Some(family::viewer_for(&document, &id)?))
    }
    fn require_not_read_only(viewer: &Option<Viewer>) -> Result<()> {
        if let Some(v) = viewer {
            if v.permissions["readOnly"] == true {
                return Err("Este perfil é somente leitura.".into());
            }
        }
        Ok(())
    }
    fn require_admin(viewer: &Option<Viewer>, denied: &str) -> Result<()> {
        if !family::is_owner_or_manager(viewer.as_ref()) {
            return Err(denied.into());
        }
        if let Some(v) = viewer {
            if v.permissions["manageUsers"] != true {
                return Err(denied.into());
            }
        }
        require_not_read_only(viewer)
    }
    fn module_viewer(
        s: &AppState,
        session: &SessionRuntime,
        module: &str,
    ) -> Result<Option<Viewer>> {
        let viewer = {
            let vault = access(s)?;
            current_viewer(&vault, session)?
        };
        family::require_module(viewer.as_ref(), module)?;
        Ok(viewer)
    }
    fn integration_viewer(
        s: &AppState,
        session: &SessionRuntime,
        module: &str,
    ) -> Result<Option<Viewer>> {
        let viewer = module_viewer(s, session, module)?;
        family::require_permission(viewer.as_ref(), "manageIntegrations")?;
        require_not_read_only(&viewer)?;
        Ok(viewer)
    }

    /// Fase 8A: registra o perfil ativo como autor das auditorias dos
    /// serviços fora de `execute` (Open Finance, sincronização entre
    /// dispositivos, backup/restauração, credenciais) e limpa ao final.
    /// Sem perfil (legado), o autor gravado é vazio.
    fn begin_audit(s: &AppState, session: &SessionRuntime) {
        if let Ok(mut vault) = access(s) {
            vault.set_audit_user(session.active().as_deref());
        }
    }
    fn end_audit(s: &AppState) {
        if let Ok(mut vault) = access(s) {
            vault.set_audit_user(None);
        }
    }

    /// Limpa tudo que é sensível à sessão/espaço aberto: perfil ativo,
    /// chaves de IA em memória, aprovações pendentes e token do gateway
    /// Open Finance. Chamado ao bloquear, restaurar e a cada troca de
    /// espaço, para nada vazar de um espaço para outro.
    fn clear_sensitive(
        session: &SessionRuntime,
        runtime: &AiRuntime,
        open_finance: &OpenFinanceRuntime,
    ) {
        session.set(None);
        runtime.clear();
        open_finance.clear();
    }
    fn unlock_response(snapshot: Value, document: &Value) -> Value {
        if family::has_users(document) {
            // Não devolve dados financeiros antes da escolha do perfil.
            return json!({
                "profilesRequired": true,
                "familyName": document["name"],
                "profiles": family::public_profiles(document)
            });
        }
        snapshot
    }
    #[tauri::command]
    fn status(s: AppState) -> Result<Value> {
        let v = access(&s)?;
        let spaces = v.spaces()?;
        Ok(json!({
            "locked":v.locked(),
            "exists":v.exists(),
            "activeSpaceId":v.active_space_id(),
            "spaceCount":spaces["spaces"].as_array().map(|list| list.len()).unwrap_or(0),
        }))
    }
    #[tauri::command]
    async fn create(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        open_finance: State<'_, OpenFinanceRuntime>,
        name: String,
        password: String,
    ) -> Result<Value> {
        let snapshot = access(&s)?.create(&name, &Zeroizing::new(password))?;
        clear_sensitive(&session, &runtime, &open_finance);
        Ok(snapshot)
    }
    #[tauri::command]
    async fn unlock(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        password: String,
    ) -> Result<Value> {
        let (snapshot, document) = {
            let mut vault = access(&s)?;
            let snapshot = vault.unlock(&Zeroizing::new(password))?;
            let document = vault.ai_document()?;
            (snapshot, document)
        };
        session.set(None);
        Ok(unlock_response(snapshot, &document))
    }
    #[tauri::command]
    fn lock(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        open_finance: State<'_, OpenFinanceRuntime>,
    ) -> Result<()> {
        access(&s)?.lock();
        session.set(None);
        runtime.clear();
        open_finance.clear();
        Ok(())
    }
    #[tauri::command]
    async fn execute(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        action: Value,
    ) -> Result<Value> {
        let viewer_id = session.active();
        let legacy_before = {
            let vault = access(&s)?;
            if vault.locked() {
                false
            } else {
                !family::has_users(&vault.ai_document()?)
            }
        };
        let creates_user =
            action["type"] == "put" && action["collection"] == "users";
        let result = access(&s)?.execute_for(action, viewer_id.as_deref())?;
        if legacy_before && creates_user {
            let owner_id = result["users"].as_array().and_then(|users| {
                users
                    .iter()
                    .find(|user| user["role"] == "owner")
                    .and_then(|user| user["id"].as_str())
                    .map(str::to_owned)
            });
            if let Some(owner_id) = owner_id {
                // Histórico de IA criado antes dos perfis pertence ao primeiro
                // proprietário; falha aqui não invalida a criação do perfil.
                let _ = access(&s)?.adopt_legacy_ai_conversations(&owner_id);
            }
        }
        Ok(result)
    }
    #[tauri::command]
    async fn credentials(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        current: String,
        next: Option<String>,
    ) -> Result<String> {
        let viewer = {
            let vault = access(&s)?;
            current_viewer(&vault, &session)?
        };
        require_admin(&viewer, "Sem permissão para alterar as credenciais do espaço.")?;
        let current = Zeroizing::new(current);
        let next = next.map(Zeroizing::new);
        begin_audit(&s, &session);
        let result = access(&s)?.credentials(&current, next.as_ref().map(|v| v.as_str()));
        end_audit(&s);
        result
    }
    #[tauri::command]
    fn family_profiles(s: AppState) -> Result<Value> {
        let document = access(&s)?.ai_document()?;
        Ok(family::public_profiles(&document))
    }
    #[tauri::command]
    fn family_select_user(
        s: AppState,
        session: State<'_, SessionRuntime>,
        user_id: String,
        pin: Option<String>,
    ) -> Result<Value> {
        let mut vault = access(&s)?;
        if vault.locked() {
            return Err("Espaço bloqueado.".into());
        }
        let document = vault.ai_document()?;
        let user = document["users"]
            .as_array()
            .and_then(|users| {
                users
                    .iter()
                    .find(|user| user["id"].as_str() == Some(user_id.as_str()))
            })
            .cloned()
            .ok_or("Perfil não encontrado.")?;
        if user["active"] == false {
            return Err("Perfil desativado.".into());
        }
        if let Some(hash) = user["pinHash"].as_str().filter(|hash| !hash.is_empty()) {
            let pin = pin.as_deref().ok_or("Informe o PIN do perfil.")?;
            if !family::verify_pin(pin, hash) {
                return Err("PIN incorreto.".into());
            }
        }
        family::viewer_for(&document, &user_id)?;
        let snapshot = vault.execute_for(json!({"type": "snapshot"}), Some(&user_id))?;
        drop(vault);
        session.set(Some(user_id));
        Ok(snapshot)
    }
    #[tauri::command]
    fn family_logout(session: State<'_, SessionRuntime>) -> Result<Value> {
        session.set(None);
        Ok(json!({"active": false}))
    }
    fn destination(v: &Vault, p: &Path) -> Result<()> {
        if v.locked()
            || p.parent()
                .and_then(|d| d.canonicalize().ok())
                .is_none_or(|d| d.starts_with(&v.root))
        {
            return Err(
                "Escolha um destino fora da pasta de dados e mantenha o espaço desbloqueado."
                    .into(),
            );
        }
        Ok(())
    }
    #[tauri::command]
    async fn backup(s: AppState<'_>, session: State<'_, SessionRuntime>) -> Result<bool> {
        let viewer = {
            let v = access(&s)?;
            current_viewer(&v, &session)?
        };
        require_admin(&viewer, "Sem permissão para fazer backup.")?;
        let Some(p) = FileDialog::new()
            .set_file_name("familia.patrimonio")
            .add_filter("Backup", &["patrimonio"])
            .save_file()
        else {
            return Ok(false);
        };
        let v = access(&s)?;
        destination(&v, &p)?;
        drop(v);
        begin_audit(&s, &session);
        let result = {
            let vault = access(&s)?;
            match vault.backup(&p) {
                Ok(()) => {
                    // 0.12.0: backup manual bem-sucedido também atualiza o
                    // indicador de "último backup" e silencia o alerta de atraso.
                    backup::record_manual_success(&vault.root, &p);
                    Ok(true)
                }
                Err(error) => Err(error),
            }
        };
        end_audit(&s);
        result
    }
    /// 0.12.0: estado do backup automático (indicador, próxima execução,
    /// retenção e histórico). Restrito a administradores, como os backups.
    #[tauri::command]
    fn backup_status(s: AppState, session: State<'_, SessionRuntime>) -> Result<Value> {
        let viewer = {
            let v = access(&s)?;
            current_viewer(&v, &session)?
        };
        require_admin(&viewer, "Sem permissão para ver os backups.")?;
        let vault = access(&s)?;
        Ok(backup::status(&vault))
    }
    /// 0.12.0: salva a configuração do backup automático (pasta, frequência,
    /// retenção e ativação), validada no backend (pasta fora da raiz do cofre
    /// e gravável). Devolve o estado atualizado.
    #[tauri::command]
    fn backup_configure(
        s: AppState,
        session: State<'_, SessionRuntime>,
        settings: Value,
    ) -> Result<Value> {
        let viewer = {
            let v = access(&s)?;
            current_viewer(&v, &session)?
        };
        require_admin(&viewer, "Sem permissão para configurar o backup.")?;
        let vault = access(&s)?;
        backup::configure(&vault, &settings)
    }
    /// 0.12.0: escolhe a pasta de backup automático pelo diálogo nativo.
    #[tauri::command]
    fn backup_pick_folder(
        s: AppState,
        session: State<'_, SessionRuntime>,
    ) -> Result<Option<String>> {
        let viewer = {
            let v = access(&s)?;
            current_viewer(&v, &session)?
        };
        require_admin(&viewer, "Sem permissão para configurar o backup.")?;
        Ok(FileDialog::new()
            .pick_folder()
            .map(|path| path.to_string_lossy().into_owned()))
    }
    /// 0.12.0: executa o backup automático se estiver vencido. Chamado pela
    /// interface ao desbloquear e periodicamente enquanto o shell está aberto
    /// (não há segundo plano com o aplicativo fechado). Falha vira estado no
    /// payload, nunca erro de comando.
    #[tauri::command]
    fn backup_run_due(s: AppState, session: State<'_, SessionRuntime>) -> Result<Value> {
        let viewer = {
            let v = access(&s)?;
            current_viewer(&v, &session)?
        };
        require_admin(&viewer, "Sem permissão para executar o backup automático.")?;
        let vault = access(&s)?;
        Ok(backup::run_due(&vault))
    }
    /// 0.12.0: força uma cópia automática agora para a pasta configurada,
    /// ignorando o intervalo (ação explícita do administrador).
    #[tauri::command]
    fn backup_run_now(s: AppState, session: State<'_, SessionRuntime>) -> Result<Value> {
        let viewer = {
            let v = access(&s)?;
            current_viewer(&v, &session)?
        };
        require_admin(&viewer, "Sem permissão para executar o backup automático.")?;
        let vault = access(&s)?;
        backup::run_now(&vault)
    }
    /// 0.12.0: pré-visualiza um `.patrimonio` escolhido pelo usuário: abre uma
    /// cópia temporária com a senha informada, roda `PRAGMA integrity_check` e
    /// resume contagens e totais, sem tocar no espaço ativo.
    #[tauri::command]
    async fn backup_inspect(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        password: String,
    ) -> Result<Value> {
        let viewer = {
            let v = access(&s)?;
            current_viewer(&v, &session)?
        };
        require_admin(&viewer, "Sem permissão para conferir backups.")?;
        if password.is_empty() {
            return Err("Informe a senha do backup.".into());
        }
        let Some(p) = FileDialog::new()
            .add_filter("Backup", &["patrimonio"])
            .pick_file()
        else {
            return Ok(json!({"cancelled": true}));
        };
        let password = Zeroizing::new(password);
        let inspected = Vault::inspect_backup(&p, &password)?;
        let mut payload = inspected;
        if let Some(object) = payload.as_object_mut() {
            object.insert("cancelled".into(), json!(false));
        }
        Ok(payload)
    }
    #[tauri::command]
    async fn restore(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        open_finance: State<'_, OpenFinanceRuntime>,
        password: String,
    ) -> Result<bool> {
        let unlocked_viewer = {
            let v = access(&s)?;
            if v.locked() {
                None
            } else {
                Some(current_viewer(&v, &session)?)
            }
        };
        if let Some(viewer) = unlocked_viewer {
            require_admin(&viewer, "Sem permissão para restaurar backups.")?;
        }
        let password = Zeroizing::new(password);
        let Some(p) = FileDialog::new()
            .add_filter("Backup", &["patrimonio"])
            .pick_file()
        else {
            return Ok(false);
        };
        begin_audit(&s, &session);
        // 0.12.0: com pasta de backup configurada, cria uma cópia de segurança
        // do espaço ativo antes da restauração destrutiva. Sem pasta
        // configurada, segue como antes (a pasta antiga continua preservada
        // pelo próprio mecanismo de troca atômica do cofre).
        let restored = (|| -> Result<()> {
            let mut vault = access(&s)?;
            backup::safety_backup(&vault)?;
            vault.restore(&p, &password)
        })();
        end_audit(&s);
        restored?;
        session.set(None);
        runtime.clear();
        open_finance.clear();
        Ok(true)
    }

    fn destination_outside_root(v: &Vault, p: &Path) -> Result<()> {
        let root = v.root.canonicalize().unwrap_or_else(|_| v.root.clone());
        if p.parent()
            .and_then(|d| d.canonicalize().ok())
            .is_none_or(|d| d.starts_with(&root))
        {
            return Err("Escolha um destino fora da pasta de dados.".into());
        }
        Ok(())
    }
    fn require_space_admin_when_unlocked(
        s: &AppState,
        session: &SessionRuntime,
        denied: &str,
    ) -> Result<()> {
        let vault = access(s)?;
        if vault.locked() {
            return Ok(());
        }
        let viewer = current_viewer(&vault, session)?;
        require_admin(&viewer, denied)
    }

    /// Fase 7B: lista os espaços financeiros (metadados do índice) e o ativo.
    /// Não exige perfil nem desbloqueio — é o que a tela de bloqueio mostra.
    #[tauri::command]
    fn spaces_list(s: AppState) -> Result<Value> {
        access(&s)?.spaces()
    }
    /// Cria um espaço adicional e o deixa aberto; o anterior é bloqueado e
    /// a sessão/IA/Open Finance são limpas. Com outro espaço aberto, exige
    /// perfil administrador dele; bloqueado, basta a nova senha.
    #[tauri::command]
    async fn space_create(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        open_finance: State<'_, OpenFinanceRuntime>,
        name: String,
        password: String,
    ) -> Result<Value> {
        require_space_admin_when_unlocked(
            &s,
            &session,
            "Sem permissão para criar um novo espaço.",
        )?;
        let snapshot = access(&s)?.create_space(&name, &Zeroizing::new(password))?;
        clear_sensitive(&session, &runtime, &open_finance);
        Ok(snapshot)
    }
    /// Seleciona outro espaço e bloqueia o atual, limpando perfil, chaves
    /// de IA em memória, aprovações pendentes e token do Open Finance.
    #[tauri::command]
    fn space_select(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        open_finance: State<'_, OpenFinanceRuntime>,
        id: String,
    ) -> Result<Value> {
        let payload = access(&s)?.select_space(&id)?;
        clear_sensitive(&session, &runtime, &open_finance);
        Ok(payload)
    }
    /// Seleciona e desbloqueia um espaço pela senha mestra dele (a mesma
    /// regra de `unlock`, com a escolha de perfil quando ele tem perfis).
    #[tauri::command]
    fn space_unlock(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        open_finance: State<'_, OpenFinanceRuntime>,
        id: String,
        password: String,
    ) -> Result<Value> {
        access(&s)?.select_space(&id)?;
        clear_sensitive(&session, &runtime, &open_finance);
        let (snapshot, document) = {
            let mut vault = access(&s)?;
            let snapshot = vault.unlock(&Zeroizing::new(password))?;
            let document = vault.ai_document()?;
            (snapshot, document)
        };
        session.set(None);
        Ok(unlock_response(snapshot, &document))
    }
    #[tauri::command]
    fn space_rename(
        s: AppState,
        session: State<'_, SessionRuntime>,
        id: String,
        name: String,
    ) -> Result<Value> {
        require_space_admin_when_unlocked(
            &s,
            &session,
            "Sem permissão para renomear o espaço.",
        )?;
        access(&s)?.rename_space(&id, &name)
    }
    /// Exclusão irreversível: o backend exige a confirmação textual (nome
    /// exato do espaço) e a senha mestra válida do espaço excluído.
    #[tauri::command]
    fn space_delete(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        open_finance: State<'_, OpenFinanceRuntime>,
        id: String,
        password: String,
        confirmation: String,
    ) -> Result<Value> {
        require_space_admin_when_unlocked(
            &s,
            &session,
            "Sem permissão para excluir o espaço.",
        )?;
        let result =
            access(&s)?.delete_space(&id, &Zeroizing::new(password), &confirmation)?;
        if result["wasActive"] == true {
            clear_sensitive(&session, &runtime, &open_finance);
        }
        Ok(result)
    }
    /// Exporta o backup `.patrimonio` de um espaço (aberto ou não).
    #[tauri::command]
    async fn space_export_backup(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        id: String,
    ) -> Result<bool> {
        require_space_admin_when_unlocked(
            &s,
            &session,
            "Sem permissão para exportar o backup do espaço.",
        )?;
        let Some(p) = FileDialog::new()
            .set_file_name("espaco.patrimonio")
            .add_filter("Backup", &["patrimonio"])
            .save_file()
        else {
            return Ok(false);
        };
        let v = access(&s)?;
        destination_outside_root(&v, &p)?;
        drop(v);
        begin_audit(&s, &session);
        let result = {
            let vault = access(&s)?;
            match vault.backup_space(&id, &p) {
                Ok(()) => {
                    backup::record_manual_success(&vault.root, &p);
                    Ok(true)
                }
                Err(error) => Err(error),
            }
        };
        end_audit(&s);
        result
    }
    /// Importa um backup como espaço NOVO (nunca sobrescreve outro), já
    /// selecionado e bloqueado, com sessão/IA/Open Finance limpas.
    #[tauri::command]
    async fn space_import_backup(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        open_finance: State<'_, OpenFinanceRuntime>,
        password: String,
        name: Option<String>,
    ) -> Result<Value> {
        require_space_admin_when_unlocked(
            &s,
            &session,
            "Sem permissão para importar um backup.",
        )?;
        let Some(p) = FileDialog::new()
            .add_filter("Backup", &["patrimonio"])
            .pick_file()
        else {
            return Ok(json!({"cancelled": true}));
        };
        begin_audit(&s, &session);
        let imported = access(&s)?.import_space(
            &p,
            &Zeroizing::new(password),
            name.as_deref(),
        );
        end_audit(&s);
        let entry = imported?;
        clear_sensitive(&session, &runtime, &open_finance);
        let mut payload = entry;
        if let Some(object) = payload.as_object_mut() {
            object.insert("cancelled".into(), json!(false));
        }
        Ok(payload)
    }

    #[tauri::command]
    fn ai_settings(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        require_admin(&viewer, "Sem permissão para ver as configurações de IA.")?;
        let vault = access(&s)?;
        ai::settings_payload(&vault, runtime.inner())
    }
    #[tauri::command]
    fn ai_save_settings(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        settings: Value,
        api_key: Option<String>,
        api_keys: Option<std::collections::HashMap<String, String>>,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        require_admin(&viewer, "Sem permissão para alterar as configurações de IA.")?;
        let vault = access(&s)?;
        ai::save_settings_with_endpoint_keys(
            &vault,
            runtime.inner(),
            settings,
            api_key,
            api_keys.as_ref(),
        )
    }
    #[tauri::command]
    fn ai_clear_key(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        require_admin(&viewer, "Sem permissão para alterar as configurações de IA.")?;
        let vault = access(&s)?;
        ai::clear_key(&vault, runtime.inner())
    }
    #[tauri::command]
    async fn ai_test_connection(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        settings: Option<Value>,
        api_key: Option<String>,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        require_admin(&viewer, "Sem permissão para testar a conexão de IA.")?;
        let vault = locked_vault(&s)?;
        let runtime = runtime.inner().clone();
        tauri::async_runtime::spawn_blocking(move || {
            ai::test_connection(&vault, &runtime, settings, api_key)
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?
    }
    #[tauri::command]
    fn ai_list_conversations(s: AppState, session: State<'_, SessionRuntime>) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let scope = viewer
            .as_ref()
            .map(|v| v.user_id.as_str())
            .unwrap_or("");
        let vault = access(&s)?;
        ai::store::list_conversations_for(&vault, scope)
    }
    #[tauri::command]
    fn ai_create_conversation(s: AppState, session: State<'_, SessionRuntime>) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let scope = viewer
            .as_ref()
            .map(|v| v.user_id.as_str())
            .unwrap_or("");
        let vault = access(&s)?;
        ai::store::create_conversation_for(&vault, scope)
    }
    #[tauri::command]
    fn ai_get_conversation(
        s: AppState,
        session: State<'_, SessionRuntime>,
        id: String,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let scope = viewer
            .as_ref()
            .map(|v| v.user_id.as_str())
            .unwrap_or("");
        let vault = access(&s)?;
        ai::store::get_conversation_for(&vault, &id, scope)
    }
    #[tauri::command]
    fn ai_delete_conversation(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        id: String,
    ) -> Result<()> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let viewer_id = viewer.as_ref().map(|v| v.user_id.as_str());
        let vault = access(&s)?;
        ai::delete_conversation_for(&vault, runtime.inner(), &id, viewer_id)
    }
    #[tauri::command]
    async fn ai_send_message(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        conversation_id: String,
        text: String,
        // Fase 6.5: contexto opcional da tela (retrocompatível). Valor
        // inválido é ignorado (a mensagem segue sem contexto); o backend
        // limpa/valida cada campo e aplica a privacidade antes do envio.
        context: Option<Value>,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let viewer_id = viewer.map(|v| v.user_id);
        let screen_context = context.and_then(|value| {
            serde_json::from_value::<ai::AssistantScreenContext>(value).ok()
        });
        let vault = locked_vault(&s)?;
        let runtime = runtime.inner().clone();
        tauri::async_runtime::spawn_blocking(move || {
            ai::send_message_for_context(
                &vault,
                &runtime,
                &conversation_id,
                &text,
                viewer_id.as_deref(),
                screen_context.as_ref(),
            )
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?
    }
    #[tauri::command]
    async fn ai_approve(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        approval_id: String,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let viewer_id = viewer.map(|v| v.user_id);
        let vault = locked_vault(&s)?;
        let runtime = runtime.inner().clone();
        tauri::async_runtime::spawn_blocking(move || {
            ai::approve_for(&vault, &runtime, &approval_id, viewer_id.as_deref())
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?
    }
    #[tauri::command]
    fn ai_cancel(runtime: State<'_, AiRuntime>, approval_id: String) {
        ai::cancel(runtime.inner(), &approval_id);
    }
    #[tauri::command]
    fn ai_monthly_review(
        s: AppState,
        session: State<'_, SessionRuntime>,
        month: Option<String>,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let viewer_id = viewer.as_ref().map(|v| v.user_id.clone());
        let vault = access(&s)?;
        ai::tools::monthly_review_for_viewer(&vault, month.as_deref(), viewer_id.as_deref())
    }
    /// Fase 6.6 (backend): relatórios proativos do perfil ativo. Exigem o
    /// módulo `ai` (como as conversas); a geração é determinística/local.
    /// A UI chama `ai_ensure_due_reports` ao abrir e periodicamente
    /// enquanto aberta — sem segundo plano com o app fechado.
    #[tauri::command]
    fn ai_list_reports(s: AppState, session: State<'_, SessionRuntime>) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let viewer_id = viewer.as_ref().map(|v| v.user_id.clone());
        let vault = access(&s)?;
        ai::reports::list_reports_for(&vault, viewer_id.as_deref())
    }
    #[tauri::command]
    fn ai_get_report(
        s: AppState,
        session: State<'_, SessionRuntime>,
        id: String,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let viewer_id = viewer.as_ref().map(|v| v.user_id.clone());
        let vault = access(&s)?;
        ai::reports::get_report_for(&vault, viewer_id.as_deref(), &id)
    }
    #[tauri::command]
    fn ai_mark_report_read(
        s: AppState,
        session: State<'_, SessionRuntime>,
        id: String,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let viewer_id = viewer.as_ref().map(|v| v.user_id.clone());
        let vault = access(&s)?;
        ai::reports::mark_report_read_for(&vault, viewer_id.as_deref(), &id)
    }
    #[tauri::command]
    fn ai_ensure_due_reports(s: AppState, session: State<'_, SessionRuntime>) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let viewer_id = viewer.as_ref().map(|v| v.user_id.clone());
        let vault = access(&s)?;
        ai::reports::ensure_due_reports(&vault, viewer_id.as_deref())
    }
    #[tauri::command]
    fn ai_generate_report(
        s: AppState,
        session: State<'_, SessionRuntime>,
        period: Option<String>,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let viewer_id = viewer.as_ref().map(|v| v.user_id.clone());
        let vault = access(&s)?;
        match period.as_deref() {
            Some(period) => {
                ai::reports::generate_report_for_period(&vault, viewer_id.as_deref(), period)
            }
            None => ai::reports::ensure_due_reports(&vault, viewer_id.as_deref()),
        }
    }
    #[tauri::command]
    fn ai_category_suggestions(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        limit: Option<usize>,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let viewer_id = viewer.map(|v| v.user_id);
        let vault = access(&s)?;
        ai::category_suggestions_for(&vault, runtime.inner(), limit, viewer_id.as_deref())
    }
    #[tauri::command]
    async fn ai_categorize_with_ai(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        limit: Option<usize>,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let viewer_id = viewer.map(|v| v.user_id);
        let vault = locked_vault(&s)?;
        let runtime = runtime.inner().clone();
        tauri::async_runtime::spawn_blocking(move || {
            ai::categorize_with_ai_for(&vault, &runtime, limit, viewer_id.as_deref())
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?
    }
    #[tauri::command]
    async fn ai_categorize_approve(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, AiRuntime>,
        approval_id: String,
    ) -> Result<Value> {
        let viewer = module_viewer(&s, &session, "ai")?;
        let viewer_id = viewer.map(|v| v.user_id);
        let vault = locked_vault(&s)?;
        let runtime = runtime.inner().clone();
        tauri::async_runtime::spawn_blocking(move || {
            ai::categorize_approve_for(&vault, &runtime, &approval_id, viewer_id.as_deref())
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?
    }
    #[tauri::command]
    fn ai_categorize_cancel(runtime: State<'_, AiRuntime>, approval_id: String) {
        ai::categorize_cancel(runtime.inner(), &approval_id);
    }
    #[tauri::command]
    fn open_finance_overview(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
    ) -> Result<Value> {
        let _viewer = module_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        open_finance::overview(&vault, runtime.inner())
    }
    #[tauri::command]
    fn open_finance_configure_gateway(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
        gateway_url: String,
        access_token: Option<String>,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        open_finance::configure_gateway(&vault, runtime.inner(), &gateway_url, access_token)
    }
    #[tauri::command]
    fn open_finance_clear_gateway_token(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        open_finance::clear_gateway_token(&vault, runtime.inner())
    }
    #[tauri::command]
    fn open_finance_configure_pluggy(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
        client_id: Option<String>,
        client_secret: Option<String>,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        open_finance::configure_pluggy(&vault, runtime.inner(), client_id, client_secret)
    }
    #[tauri::command]
    fn open_finance_clear_pluggy_credentials(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        open_finance::clear_pluggy_credentials(&vault, runtime.inner())
    }
    #[tauri::command]
    async fn open_finance_test_pluggy(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let runtime = runtime.inner().clone();
        let result = tauri::async_runtime::spawn_blocking(move || open_finance::test_pluggy(&runtime))
            .await
            .map_err(|_| "Operação interrompida.".to_string())?;
        result
    }
    #[tauri::command]
    async fn open_finance_pluggy_authorization(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
        connection_id: String,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        let runtime = runtime.inner().clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            open_finance::pluggy_authorization(&vault, &runtime, &connection_id)
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?;
        result
    }
    #[tauri::command]
    async fn open_finance_complete_pluggy_connection(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
        connection_id: String,
        item_id: String,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        let runtime = runtime.inner().clone();
        begin_audit(&s, &session);
        let result = tauri::async_runtime::spawn_blocking(move || {
            open_finance::complete_pluggy_connection(&vault, &runtime, &connection_id, &item_id)
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?;
        end_audit(&s);
        result
    }
    #[tauri::command]
    async fn open_finance_catalog(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
        provider: String,
    ) -> Result<Value> {
        let _viewer = module_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        let runtime = runtime.inner().clone();
        tauri::async_runtime::spawn_blocking(move || {
            open_finance::catalog(&vault, &runtime, &provider)
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?
    }
    #[tauri::command]
    async fn open_finance_connect(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
        provider: String,
        institution_id: String,
        institution_name: Option<String>,
        permissions: Vec<String>,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        let runtime = runtime.inner().clone();
        begin_audit(&s, &session);
        let result = tauri::async_runtime::spawn_blocking(move || {
            open_finance::connect_with_name(
                &vault,
                &runtime,
                &provider,
                &institution_id,
                permissions,
                institution_name.as_deref(),
            )
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?;
        end_audit(&s);
        result
    }
    #[tauri::command]
    async fn open_finance_authorization_status(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
        connection_id: String,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        let runtime = runtime.inner().clone();
        begin_audit(&s, &session);
        let result = tauri::async_runtime::spawn_blocking(move || {
            open_finance::authorization_status(&vault, &runtime, &connection_id)
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?;
        end_audit(&s);
        result
    }
    #[tauri::command]
    async fn open_finance_sync(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
        connection_id: String,
        force: Option<bool>,
        trigger: Option<String>,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        let runtime = runtime.inner().clone();
        begin_audit(&s, &session);
        let result = tauri::async_runtime::spawn_blocking(move || {
            open_finance::sync(
                &vault,
                &runtime,
                &connection_id,
                force.unwrap_or(false),
                trigger.as_deref(),
            )
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?;
        end_audit(&s);
        result
    }
    #[tauri::command]
    fn open_finance_review_resolve(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
        review_id: String,
        decision: String,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        begin_audit(&s, &session);
        let result = open_finance::review_resolve(&vault, runtime.inner(), &review_id, &decision);
        end_audit(&s);
        result
    }
    #[tauri::command]
    async fn open_finance_reconnect(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
        connection_id: String,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        let runtime = runtime.inner().clone();
        begin_audit(&s, &session);
        let result = tauri::async_runtime::spawn_blocking(move || {
            open_finance::reconnect(&vault, &runtime, &connection_id)
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?;
        end_audit(&s);
        result
    }
    #[tauri::command]
    async fn open_finance_revoke(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
        connection_id: String,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        let runtime = runtime.inner().clone();
        begin_audit(&s, &session);
        let result = tauri::async_runtime::spawn_blocking(move || {
            open_finance::revoke(&vault, &runtime, &connection_id)
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?;
        end_audit(&s);
        result
    }
    #[tauri::command]
    fn open_finance_set_sync_policy(
        s: AppState,
        session: State<'_, SessionRuntime>,
        runtime: State<'_, OpenFinanceRuntime>,
        connection_id: String,
        auto_sync_enabled: bool,
        sync_interval_hours: Option<i64>,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "openFinance")?;
        let vault = s.inner().clone();
        begin_audit(&s, &session);
        let result = open_finance::set_sync_policy(
            &vault,
            runtime.inner(),
            &connection_id,
            auto_sync_enabled,
            sync_interval_hours,
        );
        end_audit(&s);
        result
    }
    /// Fase 8A: consulta paginada da auditoria detalhada (filtros de
    /// período/operação/coleção/usuário/entidade/texto). A autorização
    /// (proprietário/`manageUsers`) é aplicada no backend, inclusive aqui.
    #[tauri::command]
    fn audit_list(
        s: AppState,
        session: State<'_, SessionRuntime>,
        filters: Option<Value>,
    ) -> Result<Value> {
        let viewer_id = session.active();
        let vault = access(&s)?;
        vault.audit_list_for(
            viewer_id.as_deref(),
            filters.as_ref().unwrap_or(&Value::Null),
        )
    }
    /// Fase 8A: exporta a auditoria filtrada em CSV para um arquivo
    /// escolhido pelo usuário. A autorização é aplicada antes de gerar o
    /// conteúdo; perfil comum recebe erro e nenhum arquivo é aberto.
    #[tauri::command]
    async fn audit_export_csv(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        filters: Option<Value>,
    ) -> Result<bool> {
        let viewer_id = session.active();
        let csv = {
            let vault = access(&s)?;
            vault.audit_csv_for(
                viewer_id.as_deref(),
                filters.as_ref().unwrap_or(&Value::Null),
            )?
        };
        let Some(p) = FileDialog::new()
            .set_file_name("auditoria.csv")
            .add_filter("CSV", &["csv"])
            .save_file()
        else {
            return Ok(false);
        };
        let v = access(&s)?;
        destination(&v, &p)?;
        atomic(&p, &[csv.as_bytes()])?;
        Ok(true)
    }
    /// 0.12.0: central de integridade financeira (somente leitura; restrita a
    /// administradores no backend, como a auditoria e o livro-razão).
    #[tauri::command]
    fn integrity_check(s: AppState, session: State<'_, SessionRuntime>) -> Result<Value> {
        let viewer_id = session.active();
        let vault = access(&s)?;
        vault.integrity_check_for(viewer_id.as_deref())
    }
    /// 0.12.0: lixeira de movimentações excluídas (somente leitura).
    #[tauri::command]
    fn trash_list(s: AppState, session: State<'_, SessionRuntime>) -> Result<Value> {
        let viewer_id = session.active();
        let vault = access(&s)?;
        vault.trash_list_for(viewer_id.as_deref())
    }
    /// 0.12.0: restaura uma movimentação excluída pelo fluxo normal do
    /// domínio (autorização, validação, livro-razão e auditoria), devolvendo
    /// o snapshot atualizado.
    #[tauri::command]
    fn trash_restore(
        s: AppState,
        session: State<'_, SessionRuntime>,
        audit_id: i64,
    ) -> Result<Value> {
        let viewer_id = session.active();
        let mut vault = access(&s)?;
        vault.trash_restore_for(viewer_id.as_deref(), audit_id)
    }
    /// Fase 8C (item 8.5): atualizações assinadas. O endpoint é opcional
    /// (ambiente `PATRIMONIO_UPDATER_ENDPOINT` vence o `tauri.conf.json`);
    /// sem endpoint ou sem rede, os comandos devolvem o estado explícito
    /// (`not_configured`/`offline`) sem erro e sem afetar o uso offline.
    fn updater_endpoint(app: &tauri::AppHandle) -> Option<String> {
        if let Some(endpoint) = updater::configured_endpoint_from_env() {
            return Some(endpoint);
        }
        let plugins = serde_json::to_value(&app.config().plugins).ok()?;
        plugins["updater"]["endpoints"]
            .as_array()
            .and_then(|endpoints| endpoints.first())
            .and_then(|endpoint| endpoint.as_str())
            .map(str::trim)
            .filter(|endpoint| !endpoint.is_empty())
            .map(str::to_string)
    }
    fn updater_authorized(s: &AppState, session: &SessionRuntime) -> Result<()> {
        let viewer = {
            let vault = access(s)?;
            current_viewer(&vault, session)?
        };
        updater::authorize_updater(viewer.as_ref())
    }
    /// Leitura de status: qualquer perfil ativo (inclusive somente-leitura).
    #[tauri::command]
    fn updater_status(app: tauri::AppHandle, s: AppState, session: State<'_, SessionRuntime>) -> Result<Value> {
        {
            let vault = access(&s)?;
            let _viewer = current_viewer(&vault, &session)?;
        }
        Ok(updater::status_payload(updater_endpoint(&app).as_deref()))
    }
    /// Checa o manifest remoto. Exige proprietário/`manageUsers`; falha de
    /// rede ou endpoint ausente vira estado no payload, nunca erro de
    /// comando — a UI nunca trava por causa da rede.
    #[tauri::command]
    async fn updater_check(
        app: tauri::AppHandle,
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
    ) -> Result<Value> {
        updater_authorized(&s, &session)?;
        let endpoint = updater_endpoint(&app);
        let payload = tauri::async_runtime::spawn_blocking(move || {
            updater::check_for_update(
                endpoint.as_deref(),
                updater::CURRENT_VERSION,
                &updater::ReqwestFetcher,
            )
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())?;
        Ok(payload)
    }
    /// Baixa o pacote e verifica a assinatura minisign **antes** de abrir o
    /// diálogo de destino: assinatura inválida não escreve arquivo nenhum.
    /// A instalação é manual (`dpkg -i` no arquivo verificado).
    #[tauri::command]
    async fn updater_download(
        app: tauri::AppHandle,
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
    ) -> Result<Value> {
        updater_authorized(&s, &session)?;
        let endpoint = updater_endpoint(&app);
        let downloaded = tauri::async_runtime::spawn_blocking(move || {
            updater::download_verified_package(
                endpoint.as_deref(),
                updater::CURRENT_VERSION,
                &updater::ReqwestFetcher,
            )
        })
        .await
        .map_err(|_| "Operação interrompida.".to_string())??;
        let Some(p) = FileDialog::new()
            .set_file_name(format!(
                "Patrimonio_{}_amd64.deb",
                downloaded.version
            ))
            .add_filter("Pacote Debian", &["deb"])
            .save_file()
        else {
            return Ok(json!({"cancelled": true, "saved": false}));
        };
        let vault = access(&s)?;
        destination(&vault, &p)?;
        drop(vault);
        atomic(&p, &[downloaded.bytes.as_slice()])?;
        Ok(json!({
            "cancelled": false,
            "saved": true,
            "version": downloaded.version,
            "notes": downloaded.notes,
            "verified": true,
            "fileName": p.file_name().map(|name| name.to_string_lossy().into_owned()),
        }))
    }
    /// Fase 8A: estado de verificação do livro-razão persistido contra o
    /// documento (somente leitura; restrito a administradores).
    #[tauri::command]
    fn ledger_status(s: AppState, session: State<'_, SessionRuntime>) -> Result<Value> {
        let viewer_id = session.active();
        access(&s)?.ledger_status_for(viewer_id.as_deref())
    }
    /// Fase 8A: reconstrói o livro-razão a partir do documento (sem
    /// alterá-lo), audita a reconstrução e devolve o novo estado
    /// (restrito a administradores não somente-leitura).
    #[tauri::command]
    fn ledger_rebuild(s: AppState, session: State<'_, SessionRuntime>) -> Result<Value> {
        let viewer_id = session.active();
        access(&s)?.ledger_rebuild_for(viewer_id.as_deref())
    }
    #[tauri::command]
    async fn export_csv(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        csv: String,
    ) -> Result<bool> {
        let viewer = {
            let v = access(&s)?;
            current_viewer(&v, &session)?
        };
        family::require_permission(viewer.as_ref(), "exportData")?;
        let Some(p) = FileDialog::new()
            .set_file_name("movimentacoes.csv")
            .add_filter("CSV", &["csv"])
            .save_file()
        else {
            return Ok(false);
        };
        let v = access(&s)?;
        destination(&v, &p)?;
        atomic(&p, &[csv.as_bytes()])?;
        Ok(true)
    }
    /// Fase 2: lista as planilhas de um `.xlsx` enviado pela interface
    /// (base64). Somente leitura: nunca toca o cofre; exige o módulo de
    /// importações e o espaço desbloqueado, como o restante da tela.
    #[tauri::command]
    fn import_xlsx_sheets(
        s: AppState,
        session: State<'_, SessionRuntime>,
        data_base64: String,
        file_name: String,
    ) -> Result<Value> {
        let _viewer = module_viewer(&s, &session, "imports")?;
        let bytes = import_xlsx::decode_base64_limited(&data_base64)?;
        let sheets = import_xlsx::sheet_names(&bytes, &file_name)?;
        Ok(json!({"sheets": sheets}))
    }
    /// Fase 2: lê a planilha escolhida (ou a primeira) como linhas de
    /// texto, para o fluxo comum de mapeamento/prévia de CSV/OFX.
    #[tauri::command]
    fn import_parse_xlsx(
        s: AppState,
        session: State<'_, SessionRuntime>,
        data_base64: String,
        file_name: String,
        sheet_name: Option<String>,
    ) -> Result<Value> {
        let _viewer = module_viewer(&s, &session, "imports")?;
        let bytes = import_xlsx::decode_base64_limited(&data_base64)?;
        let (sheet, rows) =
            import_xlsx::parse_sheet(&bytes, &file_name, sheet_name.as_deref())?;
        Ok(json!({"sheetName": sheet, "rows": rows}))
    }
    #[tauri::command]
    fn device_sync_overview(s: AppState, session: State<'_, SessionRuntime>) -> Result<Value> {
        let _viewer = module_viewer(&s, &session, "sync")?;
        let vault = access(&s)?;
        device_sync::overview(&vault)
    }
    #[tauri::command]
    fn device_sync_configure(
        s: AppState,
        session: State<'_, SessionRuntime>,
        device_name: String,
        folder_path: String,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "sync")?;
        let vault = access(&s)?;
        device_sync::configure(&vault, &device_name, &folder_path)
    }
    #[tauri::command]
    fn device_sync_pick_folder(
        s: AppState,
        session: State<'_, SessionRuntime>,
    ) -> Result<Option<String>> {
        let _viewer = integration_viewer(&s, &session, "sync")?;
        Ok(FileDialog::new()
            .pick_folder()
            .map(|path| path.to_string_lossy().into_owned()))
    }
    #[tauri::command]
    async fn device_sync_now(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        passphrase: String,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "sync")?;
        let passphrase = Zeroizing::new(passphrase);
        begin_audit(&s, &session);
        let result = {
            let mut vault = access(&s)?;
            device_sync::sync_folder(&mut vault, passphrase.as_str())
        };
        end_audit(&s);
        result
    }
    #[tauri::command]
    async fn device_sync_export(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        passphrase: String,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "sync")?;
        let passphrase = Zeroizing::new(passphrase);
        let Some(p) = FileDialog::new()
            .set_file_name("familia.patrimonio-sync")
            .add_filter("Pacote de sincronização", &["patrimonio-sync"])
            .save_file()
        else {
            return Ok(json!({"cancelled": true}));
        };
        let vault = access(&s)?;
        destination(&vault, &p)?;
        let mut payload = device_sync::export_to(&vault, passphrase.as_str(), &p)?;
        if let Some(object) = payload.as_object_mut() {
            object.insert("cancelled".into(), json!(false));
        }
        Ok(payload)
    }
    #[tauri::command]
    async fn device_sync_import(
        s: AppState<'_>,
        session: State<'_, SessionRuntime>,
        passphrase: String,
    ) -> Result<Value> {
        let _viewer = integration_viewer(&s, &session, "sync")?;
        let passphrase = Zeroizing::new(passphrase);
        let Some(p) = FileDialog::new()
            .add_filter("Pacote de sincronização", &["patrimonio-sync"])
            .pick_file()
        else {
            return Ok(json!({"cancelled": true}));
        };
        begin_audit(&s, &session);
        let imported = {
            let mut vault = access(&s)?;
            device_sync::import_from(&mut vault, passphrase.as_str(), &p)
        };
        end_audit(&s);
        let mut payload = imported?;
        if let Some(object) = payload.as_object_mut() {
            object.insert("cancelled".into(), json!(false));
        }
        Ok(payload)
    }
    pub fn run() {
        tauri::Builder::default()
            .setup(|app| {
                let v =
                    Vault::new(app.path().app_local_data_dir()?).map_err(std::io::Error::other)?;
                app.manage(Arc::new(Mutex::new(v)));
                app.manage(AiRuntime::default());
                app.manage(OpenFinanceRuntime::default());
                app.manage(SessionRuntime::default());
                Ok(())
            })
            .invoke_handler(tauri::generate_handler![
                credentials,
                status,
                create,
                unlock,
                execute,
                lock,
                backup,
                backup_status,
                backup_configure,
                backup_pick_folder,
                backup_run_due,
                backup_run_now,
                backup_inspect,
                restore,
                integrity_check,
                trash_list,
                trash_restore,
                spaces_list,
                space_create,
                space_select,
                space_unlock,
                space_rename,
                space_delete,
                space_export_backup,
                space_import_backup,
                export_csv,
                audit_list,
                audit_export_csv,
                ledger_status,
                ledger_rebuild,
                updater_status,
                updater_check,
                updater_download,
                import_xlsx_sheets,
                import_parse_xlsx,
                ai_settings,
                ai_save_settings,
                ai_clear_key,
                ai_test_connection,
                ai_list_conversations,
                ai_create_conversation,
                ai_get_conversation,
                ai_delete_conversation,
                ai_send_message,
                ai_approve,
                ai_cancel,
                ai_monthly_review,
                ai_list_reports,
                ai_get_report,
                ai_mark_report_read,
                ai_ensure_due_reports,
                ai_generate_report,
                ai_category_suggestions,
                ai_categorize_with_ai,
                ai_categorize_approve,
                ai_categorize_cancel,
                open_finance_overview,
                open_finance_configure_gateway,
                open_finance_clear_gateway_token,
                open_finance_configure_pluggy,
                open_finance_clear_pluggy_credentials,
                open_finance_test_pluggy,
                open_finance_pluggy_authorization,
                open_finance_complete_pluggy_connection,
                open_finance_catalog,
                family_profiles,
                family_select_user,
                family_logout,
                device_sync_overview,
                device_sync_configure,
                device_sync_pick_folder,
                device_sync_now,
                device_sync_export,
                device_sync_import,
                open_finance_connect,
                open_finance_authorization_status,
                open_finance_sync,
                open_finance_review_resolve,
                open_finance_reconnect,
                open_finance_revoke,
                open_finance_set_sync_policy
            ])
            .run(tauri::generate_context!())
            .expect("Falha ao iniciar o Patrimônio");
    }
}
fn main() {
    #[cfg(feature = "desktop")]
    desktop::run();
}

#[cfg(test)]
mod load_test;
