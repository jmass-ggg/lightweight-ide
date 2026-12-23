use crate::{
    agent::{AgentAvailability, AgentCatalog, AgentKind},
    errors::{AppError, AppResult},
    filesystem::{self, DirectoryPage, FileEntry},
    lsp::{LspManager, LspRange, LspServerStatus, LspTextChange},
    metrics::{self, MetricsSnapshot},
    process::RunManager,
    settings::{Settings, SettingsStore},
    terminal::{TerminalInfo, TerminalManager},
    watcher::WorkspaceWatcher,
    workspace::{WorkspaceInfo, WorkspaceManager},
};
use serde_json::Value;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub async fn choose_workspace(app: AppHandle) -> AppResult<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let selection = app
            .dialog()
            .file()
            .set_title("Open Project Folder")
            .blocking_pick_folder();
        selection
            .map(|file| {
                file.into_path()
                    .map(|path| path.to_string_lossy().into_owned())
                    .map_err(|error| AppError::new("DIALOG_ERROR", error.to_string()))
            })
            .transpose()
    })
    .await
    .map_err(|error| AppError::new("DIALOG_ERROR", error.to_string()))?
}

#[tauri::command]
pub async fn pick_directory(app: AppHandle) -> AppResult<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let selection = app
            .dialog()
            .file()
            .set_title("Choose Working Directory")
            .blocking_pick_folder();
        selection
            .map(|file| {
                file.into_path()
                    .map(|path| path.to_string_lossy().into_owned())
                    .map_err(|error| AppError::new("DIALOG_ERROR", error.to_string()))
            })
            .transpose()
    })
    .await
    .map_err(|error| AppError::new("DIALOG_ERROR", error.to_string()))?
}

#[tauri::command]
pub fn open_workspace(
    app: AppHandle,
    path: String,
    workspace: State<'_, WorkspaceManager>,
    watcher: State<'_, WorkspaceWatcher>,
    settings_store: State<'_, SettingsStore>,
) -> AppResult<WorkspaceInfo> {
    let info = workspace.open(Path::new(&path))?;
    let settings = settings_store.read(&app)?;
    watcher.watch(
        app,
        Path::new(&info.root),
        settings.show_generated_directories,
        &settings.extra_ignored_directories,
    )?;
    Ok(info)
}

#[tauri::command]
pub fn workspace_info(workspace: State<'_, WorkspaceManager>) -> AppResult<Option<WorkspaceInfo>> {
    workspace.current_info()
}

#[tauri::command]
pub fn list_directory(
    workspace: State<'_, WorkspaceManager>,
    path: String,
    offset: usize,
    limit: usize,
    show_hidden: bool,
    show_generated: bool,
    extra_ignored_directories: Vec<String>,
) -> AppResult<DirectoryPage> {
    filesystem::list_directory(
        &workspace,
        Path::new(&path),
        offset,
        limit,
        show_hidden,
        show_generated,
        &extra_ignored_directories,
    )
}

#[tauri::command]
pub fn search_workspace(
    workspace: State<'_, WorkspaceManager>,
    query: String,
    limit: usize,
) -> AppResult<Vec<FileEntry>> {
    filesystem::search_workspace(&workspace, &query, limit)
}

#[tauri::command]
pub fn read_file(workspace: State<'_, WorkspaceManager>, path: String) -> AppResult<String> {
    filesystem::read_file(&workspace, Path::new(&path))
}

#[tauri::command]
pub fn write_file(
    workspace: State<'_, WorkspaceManager>,
    path: String,
    content: String,
    expected_content: Option<String>,
) -> AppResult<String> {
    filesystem::write_file(
        &workspace,
        Path::new(&path),
        &content,
        expected_content.as_deref(),
    )
}

#[tauri::command]
pub async fn save_file_as(
    app: AppHandle,
    workspace: State<'_, WorkspaceManager>,
    suggested_name: String,
    content: String,
) -> AppResult<Option<String>> {
    let path = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Save File As")
            .set_file_name(suggested_name)
            .blocking_save_file()
            .map(|file| {
                file.into_path()
                    .map_err(|error| AppError::new("DIALOG_ERROR", error.to_string()))
            })
            .transpose()
    })
    .await
    .map_err(|error| AppError::new("DIALOG_ERROR", error.to_string()))??;
    let Some(path) = path else {
        return Ok(None);
    };
    let saved = filesystem::write_user_selected_file(&path, &content)?;
    workspace.approve_external_file(Path::new(&saved))?;
    Ok(Some(saved))
}

#[tauri::command]
pub fn create_entry(
    workspace: State<'_, WorkspaceManager>,
    parent: String,
    name: String,
    is_directory: bool,
) -> AppResult<String> {
    filesystem::create_entry(&workspace, Path::new(&parent), &name, is_directory)
}

#[tauri::command]
pub fn rename_entry(
    workspace: State<'_, WorkspaceManager>,
    path: String,
    new_name: String,
) -> AppResult<String> {
    filesystem::rename_entry(&workspace, Path::new(&path), &new_name)
}

#[tauri::command]
pub fn delete_entry(workspace: State<'_, WorkspaceManager>, path: String) -> AppResult<()> {
    filesystem::delete_entry(&workspace, Path::new(&path))
}

#[tauri::command]
pub fn duplicate_entry(workspace: State<'_, WorkspaceManager>, path: String) -> AppResult<String> {
    filesystem::duplicate_file(&workspace, Path::new(&path))
}

#[tauri::command]
pub fn copy_entry(
    workspace: State<'_, WorkspaceManager>,
    path: String,
    parent: String,
) -> AppResult<String> {
    filesystem::copy_entry(&workspace, Path::new(&path), Path::new(&parent))
}

#[tauri::command]
pub fn move_entry(
    workspace: State<'_, WorkspaceManager>,
    path: String,
    parent: String,
) -> AppResult<String> {
    filesystem::move_entry(&workspace, Path::new(&path), Path::new(&parent))
}

#[tauri::command]
pub fn reveal_in_file_manager(
    workspace: State<'_, WorkspaceManager>,
    path: String,
) -> AppResult<()> {
    filesystem::reveal_in_file_manager(&workspace, Path::new(&path))
}

#[tauri::command]
pub fn lsp_server_status(language: String) -> LspServerStatus {
    LspManager::status(&language)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // Keep the frontend IPC fields as direct Tauri command parameters.
pub fn lsp_open_document(
    app: AppHandle,
    lsp: State<'_, LspManager>,
    workspace: State<'_, WorkspaceManager>,
    settings_store: State<'_, SettingsStore>,
    language: String,
    path: String,
    text: String,
    version: i64,
) -> AppResult<LspServerStatus> {
    let idle_seconds = settings_store.read(&app)?.lsp_idle_seconds as u64;
    lsp.open_document(
        app,
        &workspace,
        &language,
        Path::new(&path),
        text,
        version,
        idle_seconds,
    )
}

#[tauri::command]
pub fn lsp_change_document(
    lsp: State<'_, LspManager>,
    workspace: State<'_, WorkspaceManager>,
    language: String,
    path: String,
    version: i64,
    changes: Vec<LspTextChange>,
    full_text: String,
) -> AppResult<()> {
    lsp.change_document(
        &workspace,
        &language,
        Path::new(&path),
        version,
        changes,
        full_text,
    )
}

#[tauri::command]
pub fn lsp_close_document(
    lsp: State<'_, LspManager>,
    workspace: State<'_, WorkspaceManager>,
    language: String,
    path: String,
) -> AppResult<()> {
    lsp.close_document(&workspace, &language, Path::new(&path))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // Preserve the direct IPC fields for completion requests.
pub fn lsp_completion(
    lsp: State<'_, LspManager>,
    workspace: State<'_, WorkspaceManager>,
    language: String,
    path: String,
    line: u32,
    character: u32,
    request_token: Option<String>,
    trigger_character: Option<String>,
) -> AppResult<Value> {
    lsp.request(
        &workspace,
        &language,
        Path::new(&path),
        line,
        character,
        "textDocument/completion",
        request_token,
        trigger_character,
    )
}

#[tauri::command]
pub fn lsp_hover(
    lsp: State<'_, LspManager>,
    workspace: State<'_, WorkspaceManager>,
    language: String,
    path: String,
    line: u32,
    character: u32,
) -> AppResult<Value> {
    lsp.request(
        &workspace,
        &language,
        Path::new(&path),
        line,
        character,
        "textDocument/hover",
        None,
        None,
    )
}

#[tauri::command]
pub fn lsp_signature_help(
    lsp: State<'_, LspManager>,
    workspace: State<'_, WorkspaceManager>,
    language: String,
    path: String,
    line: u32,
    character: u32,
) -> AppResult<Value> {
    lsp.request(
        &workspace,
        &language,
        Path::new(&path),
        line,
        character,
        "textDocument/signatureHelp",
        None,
        None,
    )
}

#[tauri::command]
pub fn lsp_definition(
    lsp: State<'_, LspManager>,
    workspace: State<'_, WorkspaceManager>,
    language: String,
    path: String,
    line: u32,
    character: u32,
) -> AppResult<Value> {
    lsp.request(
        &workspace,
        &language,
        Path::new(&path),
        line,
        character,
        "textDocument/definition",
        None,
        None,
    )
}

#[tauri::command]
pub fn lsp_references(
    lsp: State<'_, LspManager>,
    workspace: State<'_, WorkspaceManager>,
    language: String,
    path: String,
    line: u32,
    character: u32,
) -> AppResult<Value> {
    lsp.request(
        &workspace,
        &language,
        Path::new(&path),
        line,
        character,
        "textDocument/references",
        None,
        None,
    )
}

#[tauri::command]
pub fn lsp_code_actions(
    lsp: State<'_, LspManager>,
    workspace: State<'_, WorkspaceManager>,
    language: String,
    path: String,
    range: LspRange,
    diagnostics: Vec<Value>,
) -> AppResult<Value> {
    lsp.code_actions(&workspace, &language, Path::new(&path), range, diagnostics)
}

#[tauri::command]
pub fn lsp_cancel_request(lsp: State<'_, LspManager>, request_token: String) -> AppResult<()> {
    lsp.cancel_request(&request_token)
}

#[tauri::command]
pub fn lsp_apply_code_action(
    lsp: State<'_, LspManager>,
    workspace: State<'_, WorkspaceManager>,
    language: String,
    action: Value,
    open_documents: Vec<(String, String)>,
) -> AppResult<Vec<(String, String)>> {
    lsp.apply_code_action(&workspace, &language, action, open_documents)
}

#[tauri::command]
pub fn lsp_apply_workspace_edit(
    workspace: State<'_, WorkspaceManager>,
    path: String,
    content: String,
) -> AppResult<String> {
    filesystem::write_file(&workspace, Path::new(&path), &content, None)
}

#[tauri::command]
pub fn available_agents(catalog: State<'_, AgentCatalog>) -> Vec<AgentAvailability> {
    catalog.list()
}

#[tauri::command]
pub fn agent_conflicts(
    terminals: State<'_, TerminalManager>,
    cwd: String,
) -> AppResult<Vec<String>> {
    terminals.agent_conflicts(Path::new(&cwd))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // Keep the frontend IPC fields as direct Tauri command parameters.
pub fn start_agent(
    app: AppHandle,
    catalog: State<'_, AgentCatalog>,
    terminals: State<'_, TerminalManager>,
    kind: String,
    cwd: String,
    allow_shared_workspace: bool,
    cols: u16,
    rows: u16,
) -> AppResult<TerminalInfo> {
    let kind = kind.parse::<AgentKind>()?;
    terminals.start_agent(
        app,
        &catalog,
        kind,
        Path::new(&cwd),
        allow_shared_workspace,
        cols,
        rows,
    )
}

#[tauri::command]
pub fn start_shell(
    app: AppHandle,
    terminals: State<'_, TerminalManager>,
    workspace: State<'_, WorkspaceManager>,
    cwd: Option<String>,
    group: Option<String>,
    cols: u16,
    rows: u16,
) -> AppResult<TerminalInfo> {
    let cwd = cwd.map(PathBuf::from).or_else(|| {
        workspace
            .current_info()
            .ok()
            .flatten()
            .map(|info| PathBuf::from(info.root))
    });
    terminals.start_shell(
        app,
        cwd.as_deref(),
        group.as_deref().unwrap_or("terminal"),
        cols,
        rows,
    )
}

#[tauri::command]
pub fn terminal_list(terminals: State<'_, TerminalManager>) -> AppResult<Vec<TerminalInfo>> {
    terminals.list()
}

#[tauri::command]
pub fn terminal_group_list(
    terminals: State<'_, TerminalManager>,
    group: String,
) -> AppResult<Vec<TerminalInfo>> {
    terminals.group_sessions(&group)
}

#[tauri::command]
pub fn terminal_buffer(
    terminals: State<'_, TerminalManager>,
    session_id: String,
) -> AppResult<String> {
    terminals.buffer(&session_id)
}

#[tauri::command]
pub fn terminal_write(
    terminals: State<'_, TerminalManager>,
    session_id: String,
    data: String,
) -> AppResult<()> {
    terminals.write(&session_id, &data)
}

#[tauri::command]
pub fn terminal_resize(
    terminals: State<'_, TerminalManager>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> AppResult<()> {
    terminals.resize(&session_id, cols, rows)
}

#[tauri::command]
pub fn terminal_clear(terminals: State<'_, TerminalManager>, session_id: String) -> AppResult<()> {
    terminals.clear(&session_id)
}

#[tauri::command]
pub fn terminal_stop(terminals: State<'_, TerminalManager>, session_id: String) -> AppResult<()> {
    terminals.stop(&session_id)
}

#[tauri::command]
pub fn terminal_close(terminals: State<'_, TerminalManager>, session_id: String) -> AppResult<()> {
    terminals.close(&session_id)
}

#[tauri::command]
pub fn terminal_restart(
    app: AppHandle,
    catalog: State<'_, AgentCatalog>,
    terminals: State<'_, TerminalManager>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> AppResult<TerminalInfo> {
    terminals.restart(app, &catalog, &session_id, cols, rows)
}

#[tauri::command]
pub fn run_file(
    app: AppHandle,
    runner: State<'_, RunManager>,
    workspace: State<'_, WorkspaceManager>,
    settings_store: State<'_, SettingsStore>,
    path: String,
) -> AppResult<String> {
    let settings = settings_store.read(&app)?;
    runner.start(app, &workspace, Path::new(&path), &settings)
}

#[tauri::command]
pub fn stop_run(runner: State<'_, RunManager>, run_id: String) -> AppResult<()> {
    runner.stop(&run_id)
}

#[tauri::command]
pub fn get_settings(app: AppHandle, store: State<'_, SettingsStore>) -> AppResult<Settings> {
    store.read(&app)
}

#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    store: State<'_, SettingsStore>,
    workspace: State<'_, WorkspaceManager>,
    watcher: State<'_, WorkspaceWatcher>,
    settings: Settings,
) -> AppResult<Settings> {
    let saved = store.write(&app, settings)?;
    if let Some(info) = workspace.current_info()? {
        watcher.watch(
            app,
            Path::new(&info.root),
            saved.show_generated_directories,
            &saved.extra_ignored_directories,
        )?;
    }
    Ok(saved)
}

#[tauri::command]
pub fn metrics_snapshot() -> MetricsSnapshot {
    metrics::snapshot()
}
