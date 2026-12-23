mod agent;
mod commands;
mod compiler;
mod errors;
mod filesystem;
mod lsp;
mod metrics;
mod process;
mod settings;
mod terminal;
mod watcher;
mod workspace;

use agent::AgentCatalog;
use lsp::LspManager;
use process::RunManager;
use settings::SettingsStore;
use tauri::Manager;
use terminal::TerminalManager;
use watcher::WorkspaceWatcher;
use workspace::WorkspaceManager;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(WorkspaceManager::default())
        .manage(WorkspaceWatcher::default())
        .manage(TerminalManager::default())
        .manage(RunManager::default())
        .manage(LspManager::default())
        .manage(SettingsStore::default())
        .manage(AgentCatalog)
        .invoke_handler(tauri::generate_handler![
            commands::choose_workspace,
            commands::pick_directory,
            commands::open_workspace,
            commands::workspace_info,
            commands::list_directory,
            commands::search_workspace,
            commands::read_file,
            commands::write_file,
            commands::save_file_as,
            commands::create_entry,
            commands::rename_entry,
            commands::delete_entry,
            commands::duplicate_entry,
            commands::copy_entry,
            commands::move_entry,
            commands::reveal_in_file_manager,
            commands::lsp_server_status,
            commands::lsp_open_document,
            commands::lsp_change_document,
            commands::lsp_close_document,
            commands::lsp_completion,
            commands::lsp_hover,
            commands::lsp_signature_help,
            commands::lsp_definition,
            commands::lsp_references,
            commands::lsp_code_actions,
            commands::lsp_cancel_request,
            commands::lsp_apply_code_action,
            commands::lsp_apply_workspace_edit,
            commands::available_agents,
            commands::agent_conflicts,
            commands::start_agent,
            commands::start_shell,
            commands::terminal_list,
            commands::terminal_group_list,
            commands::terminal_buffer,
            commands::terminal_write,
            commands::terminal_resize,
            commands::terminal_clear,
            commands::terminal_stop,
            commands::terminal_close,
            commands::terminal_restart,
            commands::run_file,
            commands::stop_run,
            commands::get_settings,
            commands::save_settings,
            commands::metrics_snapshot
        ])
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                window.state::<TerminalManager>().close_all();
                window.state::<RunManager>().stop_all();
                window.state::<LspManager>().shutdown_all();
                window.state::<WorkspaceWatcher>().stop();
            }
        })
        .run(tauri::generate_context!())
        .expect("failed to run Lumen Editor");
}
