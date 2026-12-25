mod archive;
mod backup;
mod bedrock_addons;
mod crash;
mod curseforge;
mod discord;
mod downloader;
mod library;
mod models;
mod modpack;
mod mods;
mod playit;
mod process;
mod storage;

use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use uuid::Uuid;

use crate::models::{
    AppConfig, ArchivedInstance, BackupItem, BedrockAddonEntry, ClientPackResult,
    CloneInstanceRequest, CopyServerDataRequest, CreateInstanceRequest, ImportModpackRequest,
    ImportModpackResult, InstanceConfig, LibraryModItem, LibraryOverview, LibraryTemplatesInfo,
    ModEntry, ModSearchHit, ModSide, ModVersionOption, ModpackPreview, PlayitStatus, RuntimeStats,
    ServerLogEvent, ServerProperties, ServerType, SystemMemoryInfo, UpdateInstanceConfigRequest,
    VersionItem,
};
use crate::process::ProcessManager;

struct AppState {
    process: ProcessManager,
    playit: playit::PlayitManager,
}

#[tauri::command]
fn get_system_memory() -> SystemMemoryInfo {
    storage::get_system_memory()
}

#[tauri::command]
fn get_app_data_dir() -> String {
    storage::base_dir().to_string_lossy().to_string()
}

#[tauri::command]
fn get_app_config() -> AppConfig {
    storage::load_app_config()
}

#[tauri::command]
fn save_app_config(cfg: AppConfig) -> Result<(), String> {
    storage::save_app_config(&cfg).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_instances() -> Result<Vec<InstanceConfig>, String> {
    storage::list_instances().map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_mc_versions(server_type: ServerType) -> Result<Vec<VersionItem>, String> {
    downloader::list_mc_versions(server_type)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_loader_versions(
    server_type: ServerType,
    mc_version: String,
) -> Result<Vec<String>, String> {
    downloader::list_loader_versions(server_type, &mc_version)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn create_instance(
    app: AppHandle,
    req: CreateInstanceRequest,
) -> Result<InstanceConfig, String> {
    if req.name.trim().is_empty() {
        return Err("サーバー名を入力してください".to_string());
    }
    if !req.eula_accepted {
        return Err("Minecraft EULA に同意する必要があります".to_string());
    }

    storage::ensure_base_dirs().map_err(|e| e.to_string())?;

    let is_bedrock = req.server_type == ServerType::Bedrock;
    let id = Uuid::new_v4().to_string();
    let java_major = if is_bedrock {
        0
    } else {
        downloader::required_java_for_mc(&req.mc_version)
    };
    let port = req.port.unwrap_or(if is_bedrock { 19132 } else { 25565 });
    let inst_dir = storage::instance_dir(&id);
    std::fs::create_dir_all(&inst_dir).map_err(|e| format!("フォルダ作成エラー: {}", e))?;

    let setup_result: Result<InstanceConfig, anyhow::Error> = async {
        let loader_version = if is_bedrock {
            downloader::download_bedrock_server(&req.mc_version, &inst_dir, Some(&app)).await?;
            None
        } else {
            // Forge / NeoForge インストーラー実行のため Java を先に準備する
            let java_exe = downloader::ensure_java_runtime(java_major, Some(&app)).await?;
            downloader::download_server_jar(
                req.server_type,
                &req.mc_version,
                &inst_dir,
                &java_exe,
                req.loader_version.as_deref(),
                Some(&app),
            )
            .await?
        };

        storage::write_eula(&inst_dir, req.eula_accepted)?;

        let motd = req
            .motd
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| format!("{} - CraftDock", req.name.trim()));
        if is_bedrock {
            storage::update_single_property(&inst_dir, "server-name", &motd)?;
            storage::update_single_property(&inst_dir, "gamemode", &req.gamemode)?;
            storage::update_single_property(&inst_dir, "difficulty", &req.difficulty)?;
            storage::update_single_property(&inst_dir, "max-players", &req.max_players.max(1).to_string())?;
            storage::update_single_property(&inst_dir, "server-port", &port.to_string())?;
        } else {
            let props = ServerProperties {
                motd,
                difficulty: req.difficulty,
                gamemode: req.gamemode,
                max_players: req.max_players.max(1),
                server_port: port,
                ..ServerProperties::default()
            };
            storage::write_server_properties(&inst_dir, &props)?;
        }

        let config = InstanceConfig {
            id: id.clone(),
            name: req.name.trim().to_string(),
            server_type: req.server_type,
            mc_version: req.mc_version,
            port,
            memory_mb: req.memory_mb.max(512),
            eula_accepted: true,
            auto_backup: req.auto_backup,
            java_major,
            created_at: chrono::Utc::now().to_rfc3339(),
            last_started_at: None,
            loader_version,
            discord_webhook_url: None,
            geyser_enabled: false,
        };
        storage::save_instance_config(&config)?;
        Ok(config)
    }
    .await;

    match setup_result {
        Ok(config) => {
            let _ = app.emit(
                "setup-progress",
                models::SetupProgressEvent {
                    stage: "done".to_string(),
                    message: "作成完了".to_string(),
                    percent: 100,
                },
            );
            Ok(config)
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&inst_dir);
            Err(e.to_string())
        }
    }
}

#[tauri::command]
async fn delete_instance(state: State<'_, AppState>, id: String) -> Result<(), String> {
    if state.process.running_instance_id().await.as_deref() == Some(id.as_str()) {
        return Err("稼働中のサーバーは削除できません".to_string());
    }
    storage::delete_instance_files(&id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn clone_instance(
    state: State<'_, AppState>,
    req: CloneInstanceRequest,
) -> Result<InstanceConfig, String> {
    if req.include_world
        && state.process.running_instance_id().await.as_deref() == Some(req.source_id.as_str())
    {
        return Err("ワールドごと複製する場合は、先にサーバーを停止してください".to_string());
    }
    tokio::task::spawn_blocking(move || storage::clone_instance(&req))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_instance_config(req: UpdateInstanceConfigRequest) -> Result<InstanceConfig, String> {
    let mut cfg = storage::load_instance_config(&req.id).map_err(|e| e.to_string())?;
    if req.name.trim().is_empty() {
        return Err("サーバー名を入力してください".to_string());
    }
    cfg.name = req.name.trim().to_string();
    cfg.port = req.port;
    cfg.memory_mb = req.memory_mb.max(512);
    cfg.auto_backup = req.auto_backup;
    cfg.discord_webhook_url = req
        .discord_webhook_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    storage::save_instance_config(&cfg).map_err(|e| e.to_string())?;
    storage::update_single_property(
        &storage::instance_dir(&cfg.id),
        "server-port",
        &cfg.port.to_string(),
    )
    .map_err(|e| e.to_string())?;
    Ok(cfg)
}

#[tauri::command]
async fn copy_server_data(req: CopyServerDataRequest) -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(move || storage::copy_server_data(&req))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_server_properties(id: String) -> Result<ServerProperties, String> {
    let cfg = storage::load_instance_config(&id).map_err(|e| e.to_string())?;
    storage::read_server_properties(&storage::instance_dir(&id), cfg.port)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_server_properties(id: String, props: ServerProperties) -> Result<(), String> {
    let mut cfg = storage::load_instance_config(&id).map_err(|e| e.to_string())?;
    storage::write_server_properties(&storage::instance_dir(&id), &props)
        .map_err(|e| e.to_string())?;
    if cfg.port != props.server_port {
        cfg.port = props.server_port;
        storage::save_instance_config(&cfg).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn start_server(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    state
        .process
        .start_server(app, id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn stop_server(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state
        .process
        .stop_server(&app)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn restart_server(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    state
        .process
        .restart_server(app, id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn force_kill_server(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state
        .process
        .force_kill_server(&app)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_server_command(
    app: AppHandle,
    state: State<'_, AppState>,
    command: String,
) -> Result<(), String> {
    state
        .process
        .send_command(&app, &command)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_runtime_stats(state: State<'_, AppState>) -> Result<RuntimeStats, String> {
    Ok(state.process.get_stats().await)
}

#[tauri::command]
async fn get_server_logs(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<ServerLogEvent>, String> {
    Ok(state.process.get_logs(&id).await)
}

#[tauri::command]
fn list_backups(id: String) -> Result<Vec<BackupItem>, String> {
    backup::list_backups(&id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn create_backup(id: String) -> Result<BackupItem, String> {
    tokio::task::spawn_blocking(move || backup::create_backup(&id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn restore_backup(
    state: State<'_, AppState>,
    id: String,
    filename: String,
) -> Result<(), String> {
    if state.process.running_instance_id().await.as_deref() == Some(id.as_str()) {
        return Err("稼働中のサーバーには復元できません".to_string());
    }
    tokio::task::spawn_blocking(move || backup::restore_backup(&id, &filename))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_backup(id: String, filename: String) -> Result<(), String> {
    backup::delete_backup(&id, &filename).map_err(|e| e.to_string())
}

// --- Mod / プラグイン管理 ---

#[tauri::command]
async fn pick_bedrock_addon_files() -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter("Bedrock Addon", &["mcaddon", "mcpack", "zip"])
            .pick_files()
            .map(|list| list.into_iter().map(|p| p.to_string_lossy().to_string()).collect())
            .unwrap_or_default()
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_bedrock_addons(id: String) -> Result<Vec<BedrockAddonEntry>, String> {
    bedrock_addons::list_bedrock_addons(&id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn install_bedrock_addons(
    id: String,
    file_paths: Vec<String>,
) -> Result<Vec<BedrockAddonEntry>, String> {
    tokio::task::spawn_blocking(move || bedrock_addons::install_bedrock_addons(&id, &file_paths))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_bedrock_addon(
    id: String,
    pack_type: String,
    uuid: String,
    enabled: bool,
) -> Result<Vec<BedrockAddonEntry>, String> {
    bedrock_addons::toggle_bedrock_addon(&id, &pack_type, &uuid, enabled)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_bedrock_addon(
    id: String,
    pack_type: String,
    uuid: String,
) -> Result<Vec<BedrockAddonEntry>, String> {
    bedrock_addons::remove_bedrock_addon(&id, &pack_type, &uuid).map_err(|e| e.to_string())
}

#[tauri::command]
async fn install_geyser_and_floodgate(id: String) -> Result<Vec<ModEntry>, String> {
    mods::install_geyser_and_floodgate(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_mods(id: String) -> Result<Vec<ModEntry>, String> {
    mods::list_mods(&id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn search_mods(id: String, query: String) -> Result<Vec<ModSearchHit>, String> {
    mods::search_mods(&id, &query)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn install_modrinth_mod(id: String, project_id: String) -> Result<Vec<ModEntry>, String> {
    mods::install_modrinth_mod(&id, &project_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_modrinth_versions(
    id: String,
    project_id: String,
) -> Result<Vec<ModVersionOption>, String> {
    mods::list_modrinth_versions(&id, &project_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn install_modrinth_mod_version(
    id: String,
    project_id: String,
    version_id: String,
) -> Result<Vec<ModEntry>, String> {
    mods::install_modrinth_mod_version(&id, &project_id, Some(&version_id))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn add_local_mod(
    id: String,
    filename: String,
    data_base64: String,
    server_side: ModSide,
    client_side: ModSide,
) -> Result<Vec<ModEntry>, String> {
    mods::add_local_mod(&id, &filename, &data_base64, server_side, client_side)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_mod(id: String, mod_id: String, enabled: bool) -> Result<Vec<ModEntry>, String> {
    mods::toggle_mod(&id, &mod_id, enabled).map_err(|e| e.to_string())
}

#[tauri::command]
fn update_mod_sides(
    id: String,
    mod_id: String,
    server_side: ModSide,
    client_side: ModSide,
) -> Result<Vec<ModEntry>, String> {
    mods::update_mod_sides(&id, &mod_id, server_side, client_side).map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_mod(id: String, mod_id: String) -> Result<Vec<ModEntry>, String> {
    mods::remove_mod(&id, &mod_id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_client_mod_pack(id: String) -> Result<ClientPackResult, String> {
    tokio::task::spawn_blocking(move || mods::export_client_mod_pack(&id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn copy_mods_from_instance(
    target_id: String,
    source_id: String,
    mod_ids: Vec<String>,
) -> Result<Vec<ModEntry>, String> {
    tokio::task::spawn_blocking(move || {
        mods::copy_mods_from_instance(&target_id, &source_id, &mod_ids)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

// --- CurseForge ---

#[tauri::command]
async fn search_curseforge_mods(id: String, query: String) -> Result<Vec<ModSearchHit>, String> {
    curseforge::search_curseforge_mods(&id, &query)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn install_curseforge_mod(id: String, mod_id: String) -> Result<Vec<ModEntry>, String> {
    curseforge::install_curseforge_mod(&id, &mod_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_curseforge_versions(
    id: String,
    mod_id: String,
) -> Result<Vec<ModVersionOption>, String> {
    curseforge::list_curseforge_versions(&id, &mod_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn install_curseforge_mod_version(
    id: String,
    mod_id: String,
    file_id: u64,
) -> Result<Vec<ModEntry>, String> {
    curseforge::install_curseforge_mod_version(&id, &mod_id, Some(file_id))
        .await
        .map_err(|e| e.to_string())
}

// --- Modパック読み込み ---

#[tauri::command]
async fn pick_modpack_file() -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter("Modpack", &["mrpack", "zip"])
            .pick_file()
            .map(|p| p.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn inspect_modpack(file_path: String) -> Result<ModpackPreview, String> {
    modpack::inspect_modpack(std::path::Path::new(&file_path)).map_err(|e| e.to_string())
}

#[tauri::command]
async fn import_modpack(
    app: AppHandle,
    req: ImportModpackRequest,
) -> Result<ImportModpackResult, String> {
    modpack::import_modpack(app, req)
        .await
        .map_err(|e| e.to_string())
}

// --- インスタンス圧縮（アーカイブ） ---

#[tauri::command]
async fn archive_instance(
    state: State<'_, AppState>,
    id: String,
) -> Result<ArchivedInstance, String> {
    if state.process.running_instance_id().await.as_deref() == Some(id.as_str()) {
        return Err("稼働中のサーバーは圧縮できません".to_string());
    }
    tokio::task::spawn_blocking(move || archive::archive_instance(&id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_archived_instances() -> Result<Vec<ArchivedInstance>, String> {
    archive::list_archived_instances().map_err(|e| e.to_string())
}

#[tauri::command]
async fn restore_archived_instance(id: String) -> Result<InstanceConfig, String> {
    tokio::task::spawn_blocking(move || archive::restore_archived_instance(&id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_archived_instance(id: String) -> Result<(), String> {
    archive::delete_archived_instance(&id).map_err(|e| e.to_string())
}

// --- Discord Webhook ---

#[tauri::command]
async fn get_playit_status(state: State<'_, AppState>) -> Result<PlayitStatus, String> {
    Ok(state.playit.get_status().await)
}

#[tauri::command]
async fn install_playit() -> Result<(), String> {
    playit::install_playit().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn start_playit(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PlayitStatus, String> {
    state.playit.start(app).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn stop_playit(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PlayitStatus, String> {
    state.playit.stop(&app).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_discord_webhook(url: String) -> Result<(), String> {
    discord::send_webhook(&url, "✅ CraftDock テスト通知")
        .await
        .map_err(|e| e.to_string())
}

// --- 共有ライブラリ ---

#[tauri::command]
async fn get_library_overview() -> Result<LibraryOverview, String> {
    tokio::task::spawn_blocking(library::get_library_overview)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn add_local_mod_to_library(
    filename: String,
    data_base64: String,
    server_side: ModSide,
    client_side: ModSide,
    mc_version: Option<String>,
    server_type: Option<ServerType>,
) -> Result<Vec<LibraryModItem>, String> {
    library::add_local_mod_to_library(
        &filename,
        &data_base64,
        server_side,
        client_side,
        mc_version,
        server_type,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_library_mod(mod_id: String) -> Result<Vec<LibraryModItem>, String> {
    library::delete_library_mod(&mod_id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn apply_library_mods_to_instance(
    id: String,
    mod_ids: Vec<String>,
) -> Result<Vec<ModEntry>, String> {
    tokio::task::spawn_blocking(move || library::apply_library_mods_to_instance(&id, &mod_ids))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn delete_library_server_item(kind: String, key: String) -> Result<LibraryOverview, String> {
    tokio::task::spawn_blocking(move || library::delete_library_server_item(&kind, &key))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_templates_from_instance(
    id: String,
    save_ops: bool,
    save_whitelist: bool,
) -> Result<Vec<String>, String> {
    library::save_templates_from_instance(&id, save_ops, save_whitelist).map_err(|e| e.to_string())
}

#[tauri::command]
fn apply_templates_to_instance(
    id: String,
    apply_ops: bool,
    apply_whitelist: bool,
) -> Result<Vec<String>, String> {
    library::apply_templates_to_instance(&id, apply_ops, apply_whitelist).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_library_template(kind: String) -> Result<LibraryTemplatesInfo, String> {
    library::delete_library_template(&kind).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_instance_folder(id: String) -> Result<(), String> {
    storage::validate_instance_id(&id).map_err(|e| e.to_string())?;
    let dir = storage::instance_dir(&id);
    if !dir.exists() {
        return Err("インスタンスフォルダが見つかりません".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("フォルダを開けませんでした: {}", e))?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = dir;
    }
    Ok(())
}

#[tauri::command]
async fn confirm_app_exit(
    app: AppHandle,
    state: State<'_, AppState>,
    stop_first: bool,
    force: bool,
) -> Result<(), String> {
    if force {
        let _ = state.process.force_kill_server(&app).await;
    } else if stop_first && state.process.is_active().await {
        state
            .process
            .stop_server(&app)
            .await
            .map_err(|e| e.to_string())?;
    }
    app.exit(0);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = storage::ensure_base_dirs();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            process: ProcessManager::default(),
            playit: playit::PlayitManager::default(),
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                let is_active = tauri::async_runtime::block_on(state.process.is_active());
                if is_active {
                    api.prevent_close();
                    let _ = window.app_handle().emit("app-close-requested", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_system_memory,
            get_app_data_dir,
            get_app_config,
            save_app_config,
            list_instances,
            list_mc_versions,
            list_loader_versions,
            create_instance,
            delete_instance,
            clone_instance,
            update_instance_config,
            copy_server_data,
            get_server_properties,
            save_server_properties,
            start_server,
            stop_server,
            restart_server,
            force_kill_server,
            send_server_command,
            get_runtime_stats,
            get_server_logs,
            list_backups,
            create_backup,
            restore_backup,
            delete_backup,
            pick_bedrock_addon_files,
            list_bedrock_addons,
            install_bedrock_addons,
            toggle_bedrock_addon,
            remove_bedrock_addon,
            install_geyser_and_floodgate,
            list_mods,
            search_mods,
            install_modrinth_mod,
            list_modrinth_versions,
            install_modrinth_mod_version,
            add_local_mod,
            toggle_mod,
            update_mod_sides,
            remove_mod,
            export_client_mod_pack,
            copy_mods_from_instance,
            search_curseforge_mods,
            install_curseforge_mod,
            list_curseforge_versions,
            install_curseforge_mod_version,
            pick_modpack_file,
            inspect_modpack,
            import_modpack,
            archive_instance,
            list_archived_instances,
            restore_archived_instance,
            delete_archived_instance,
            get_playit_status,
            install_playit,
            start_playit,
            stop_playit,
            test_discord_webhook,
            get_library_overview,
            add_local_mod_to_library,
            delete_library_mod,
            apply_library_mods_to_instance,
            delete_library_server_item,
            save_templates_from_instance,
            apply_templates_to_instance,
            delete_library_template,
            open_instance_folder,
            confirm_app_exit,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
