//! A small stdio LSP client. Servers are started lazily and shared by workspace
//! and language. The client owns every child process and closes idle servers.

use crate::{
    errors::{AppError, AppResult},
    workspace::WorkspaceManager,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc, Condvar, Mutex, Weak,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};
use url::Url;

const MAX_MESSAGE_BYTES: usize = 32 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
const SYNC_FULL: u8 = 1;
const SYNC_INCREMENTAL: u8 = 2;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct SessionKey {
    root: PathBuf,
    language: String,
}

fn session_key(root: PathBuf, language: &str) -> SessionKey {
    let language = normalize_language(language);
    SessionKey {
        root,
        language: server_language(language).to_owned(),
    }
}

type CancellationMap = Arc<Mutex<HashMap<String, (Weak<LspSession>, u64)>>>;

fn normalize_language(language: &str) -> &str {
    language
}

fn server_language(language: &str) -> &str {
    match language {
        "c" | "cpp" => "cpp",
        "javascript" | "typescript" => "typescript",
        other => other,
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LspServerStatus {
    pub language: String,
    pub label: String,
    pub installed: bool,
    pub command_path: Option<String>,
    pub installation_hint: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LspPosition {
    pub line: u32,
    pub character: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LspRange {
    pub start: LspPosition,
    pub end: LspPosition,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LspTextChange {
    pub range: LspRange,
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LspDiagnostic {
    range: LspRange,
    severity: Option<u8>,
    message: String,
    source: Option<String>,
    code: Option<Value>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticBatch {
    path: String,
    language: String,
    version: Option<i64>,
    diagnostics: Vec<LspDiagnostic>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerOutput {
    language: String,
    data: String,
}

#[derive(Clone)]
struct DocumentState {
    language: String,
    version: i64,
    text: String,
}

struct LspSession {
    key: SessionKey,
    app: AppHandle,
    stdin: Mutex<ChildStdin>,
    child: Mutex<Child>,
    pending: Arc<Mutex<HashMap<u64, Sender<Value>>>>,
    next_id: AtomicU64,
    sync_kind: AtomicU8,
    documents: Mutex<HashMap<String, DocumentState>>,
    cancellations: CancellationMap,
    last_active: Mutex<Instant>,
    reaper_signal: Arc<(Mutex<bool>, Condvar)>,
    dead: AtomicBool,
}

pub struct LspManager {
    sessions: Arc<Mutex<HashMap<SessionKey, Arc<LspSession>>>>,
    cancellations: CancellationMap,
    idle_seconds: Arc<AtomicU64>,
    reaper_signal: Arc<(Mutex<bool>, Condvar)>,
}

impl Default for LspManager {
    fn default() -> Self {
        let sessions = Arc::new(Mutex::new(HashMap::new()));
        let idle_seconds = Arc::new(AtomicU64::new(600));
        let reaper_signal = Arc::new((Mutex::new(false), Condvar::new()));
        let weak_sessions = Arc::downgrade(&sessions);
        let weak_idle_seconds = Arc::downgrade(&idle_seconds);
        let weak_reaper_signal = Arc::downgrade(&reaper_signal);
        let _ = thread::Builder::new()
            .name("lumen-lsp-idle-reaper".into())
            .spawn(move || {
                lsp_reaper_loop(weak_sessions, weak_idle_seconds, weak_reaper_signal);
            });
        Self {
            sessions,
            cancellations: Arc::new(Mutex::new(HashMap::new())),
            idle_seconds,
            reaper_signal,
        }
    }
}

impl Drop for LspManager {
    fn drop(&mut self) {
        self.shutdown_all();
    }
}

impl LspManager {
    pub fn status(language: &str) -> LspServerStatus {
        let (label, program, _args, hint) = server_spec(language);
        let command = find_server(language, program);
        LspServerStatus {
            language: language.to_owned(),
            label: label.to_owned(),
            installed: command.is_some(),
            command_path: command.map(|path| path.to_string_lossy().into_owned()),
            installation_hint: hint.to_owned(),
        }
    }

    #[allow(clippy::too_many_arguments)] // These values describe one opened document and its LSP session.
    pub fn open_document(
        &self,
        app: AppHandle,
        workspace: &WorkspaceManager,
        language: &str,
        requested_path: &Path,
        text: String,
        version: i64,
        idle_seconds: u64,
    ) -> AppResult<LspServerStatus> {
        let language = normalize_language(language);
        let status = Self::status(language);
        if !status.installed {
            return Ok(status);
        }
        self.idle_seconds
            .store(idle_seconds.max(1), Ordering::Release);
        self.prune_idle(Duration::from_secs(idle_seconds));
        let root = workspace.root()?;
        let path = workspace.resolve_existing(requested_path)?;
        if !path.is_file() {
            return Err(AppError::invalid_path(
                "The language server document must be an existing file.",
            ));
        }
        let session = self.get_or_start(app, root, language)?;
        let uri = file_uri(&path)?;
        let mut documents = session.documents.lock().map_err(|_| {
            AppError::new("LSP_STATE", "Language server documents are unavailable.")
        })?;
        if let Some(previous) = documents.get_mut(uri.as_str()) {
            previous.version = version.max(previous.version + 1);
            previous.text = text.clone();
            let sent_version = previous.version;
            drop(documents);
            session.notify(
                "textDocument/didChange",
                json!({
                    "textDocument": {"uri": uri.as_str(), "version": sent_version},
                    "contentChanges": [{"text": text}]
                }),
            )?;
        } else {
            documents.insert(
                uri.to_string(),
                DocumentState {
                    language: language.to_owned(),
                    version,
                    text: text.clone(),
                },
            );
            drop(documents);
            session.notify(
                "textDocument/didOpen",
                json!({
                    "textDocument": {
                        "uri": uri.as_str(),
                        "languageId": language,
                        "version": version,
                        "text": text
                    }
                }),
            )?;
        }
        session.touch();
        Ok(status)
    }

    pub fn change_document(
        &self,
        workspace: &WorkspaceManager,
        language: &str,
        requested_path: &Path,
        version: i64,
        changes: Vec<LspTextChange>,
        full_text: String,
    ) -> AppResult<()> {
        let language = normalize_language(language);
        let session = self.session_for(workspace, language)?;
        let path = workspace.resolve_existing(requested_path)?;
        let uri = file_uri(&path)?;
        let mut documents = session.documents.lock().map_err(|_| {
            AppError::new("LSP_STATE", "Language server documents are unavailable.")
        })?;
        let document = documents.get_mut(uri.as_str()).ok_or_else(|| {
            AppError::new(
                "LSP_DOCUMENT_CLOSED",
                "This language server document is closed.",
            )
        })?;
        document.version = version.max(document.version + 1);
        document.text = full_text;
        let sent_version = document.version;
        let content_changes = if session.sync_kind.load(Ordering::Acquire) == SYNC_FULL {
            json!([{"text": document.text}])
        } else {
            serde_json::to_value(changes)
                .map_err(|error| AppError::new("LSP_PROTOCOL", error.to_string()))?
        };
        drop(documents);
        session.notify(
            "textDocument/didChange",
            json!({
                "textDocument": {"uri": uri.as_str(), "version": sent_version},
                "contentChanges": content_changes
            }),
        )?;
        session.touch();
        Ok(())
    }

    pub fn close_document(
        &self,
        workspace: &WorkspaceManager,
        language: &str,
        requested_path: &Path,
    ) -> AppResult<()> {
        let root = workspace.root()?;
        let language = normalize_language(language);
        let key = session_key(root, language);
        let session = self
            .sessions
            .lock()
            .map_err(|_| AppError::new("LSP_STATE", "Language server state is unavailable."))?
            .get(&key)
            .cloned();
        let Some(session) = session else {
            return Ok(());
        };
        let path = workspace.resolve_existing(requested_path)?;
        let uri = file_uri(&path)?;
        let removed = session
            .documents
            .lock()
            .map_err(|_| AppError::new("LSP_STATE", "Language server documents are unavailable."))?
            .remove(uri.as_str())
            .is_some();
        if removed {
            session.notify(
                "textDocument/didClose",
                json!({"textDocument": {"uri": uri.as_str()}}),
            )?;
        }
        session.touch();
        Ok(())
    }

    #[allow(clippy::too_many_arguments)] // Preserve the protocol request inputs without an extra wrapper type.
    pub fn request(
        &self,
        workspace: &WorkspaceManager,
        language: &str,
        requested_path: &Path,
        line: u32,
        character: u32,
        method: &str,
        token: Option<String>,
        trigger_character: Option<String>,
    ) -> AppResult<Value> {
        let language = normalize_language(language);
        let session = self.session_for(workspace, language)?;
        let path = workspace.resolve_existing(requested_path)?;
        let uri = file_uri(&path)?;
        let mut params = json!({
            "textDocument": {"uri": uri.as_str()},
            "position": {"line": line, "character": character}
        });
        if method == "textDocument/completion" || method == "textDocument/signatureHelp" {
            params["context"] = if let Some(trigger_character) = trigger_character {
                json!({"triggerKind": 2, "triggerCharacter": trigger_character})
            } else {
                json!({"triggerKind": 1})
            };
        } else if method == "textDocument/references" {
            params["context"] = json!({"includeDeclaration": true});
        }
        let result = session.request(method, params, token.as_deref(), REQUEST_TIMEOUT)?;
        session.touch();
        Ok(result)
    }

    pub fn code_actions(
        &self,
        workspace: &WorkspaceManager,
        language: &str,
        requested_path: &Path,
        range: LspRange,
        diagnostics: Vec<Value>,
    ) -> AppResult<Value> {
        let language = normalize_language(language);
        let session = self.session_for(workspace, language)?;
        let path = workspace.resolve_existing(requested_path)?;
        let uri = file_uri(&path)?;
        let params = json!({
            "textDocument": {"uri": uri.as_str()},
            "range": range,
            "context": {"diagnostics": diagnostics, "only": ["quickfix", "refactor", "source.organizeImports"]}
        });
        let result = session.request("textDocument/codeAction", params, None, REQUEST_TIMEOUT)?;
        session.touch();
        Ok(result)
    }

    pub fn cancel_request(&self, token: &str) -> AppResult<()> {
        let entry = self
            .cancellations
            .lock()
            .map_err(|_| AppError::new("LSP_STATE", "Language server state is unavailable."))?
            .remove(token);
        if let Some((session, request_id)) = entry
            && let Some(session) = session.upgrade()
        {
            session.cancel(request_id)?;
        }
        Ok(())
    }

    pub fn apply_code_action(
        &self,
        workspace: &WorkspaceManager,
        language: &str,
        action: Value,
        open_documents: Vec<(String, String)>,
    ) -> AppResult<Vec<(String, String)>> {
        let language = normalize_language(language);
        let mut document_overrides = HashMap::new();
        for (path, contents) in open_documents {
            let canonical = workspace.resolve_existing(Path::new(&path))?;
            document_overrides.insert(canonical, contents);
        }
        let mut edit = if let Some(edit) = action.get("edit") {
            Some(edit.clone())
        } else if let Some(command) = action.get("command") {
            let mut command_request = if command.is_string() {
                json!({
                    "command": command,
                    "arguments": action.get("arguments").cloned().unwrap_or_else(|| json!([]))
                })
            } else {
                command.clone()
            };
            if command_request.get("arguments").is_none() {
                command_request["arguments"] = json!([]);
            }
            let session = self.session_for(workspace, language)?;
            let result = session.request(
                "workspace/executeCommand",
                command_request,
                None,
                REQUEST_TIMEOUT,
            )?;
            result.get("edit").cloned()
        } else {
            None
        };
        let Some(edit) = edit.take() else {
            return Err(AppError::new(
                "LSP_ACTION_UNSUPPORTED",
                "This action does not provide a direct workspace edit.",
            ));
        };
        let mut changes = Vec::new();
        if let Some(documents) = edit.get("changes").and_then(Value::as_object) {
            for (uri, edits) in documents {
                let path = Url::parse(uri)
                    .ok()
                    .and_then(|url| url.to_file_path().ok())
                    .ok_or_else(|| {
                        AppError::invalid_path("Code action referenced an invalid file URI.")
                    })?;
                let canonical = workspace.resolve_existing(&path)?;
                let edits = edits.as_array().ok_or_else(|| {
                    AppError::new(
                        "LSP_ACTION",
                        "Language server returned an invalid edit list.",
                    )
                })?;
                changes.push((
                    canonical.to_string_lossy().into_owned(),
                    apply_text_edits_to_content(
                        &canonical,
                        document_overrides.get(&canonical),
                        edits,
                    )?,
                ));
            }
        }
        if let Some(documents) = edit.get("documentChanges").and_then(Value::as_array) {
            for change in documents {
                let Some(document) = change.get("textDocument") else {
                    return Err(AppError::new(
                        "LSP_ACTION_UNSUPPORTED",
                        "This action contains a file operation that requires separate confirmation.",
                    ));
                };
                let uri = document.get("uri").and_then(Value::as_str).ok_or_else(|| {
                    AppError::new("LSP_ACTION", "Code action has an invalid URI.")
                })?;
                let path = Url::parse(uri)
                    .ok()
                    .and_then(|url| url.to_file_path().ok())
                    .ok_or_else(|| {
                        AppError::invalid_path("Code action referenced an invalid file URI.")
                    })?;
                let canonical = workspace.resolve_existing(&path)?;
                let edits = change
                    .get("edits")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        AppError::new("LSP_ACTION", "Language server returned invalid edits.")
                    })?;
                changes.push((
                    canonical.to_string_lossy().into_owned(),
                    apply_text_edits_to_content(
                        &canonical,
                        document_overrides.get(&canonical),
                        edits,
                    )?,
                ));
            }
        }
        Ok(changes)
    }

    pub fn prune_idle(&self, idle: Duration) {
        prune_idle_sessions(&self.sessions, idle);
    }

    pub fn shutdown_all(&self) {
        let sessions = self
            .sessions
            .lock()
            .map(|mut sessions| {
                sessions
                    .drain()
                    .map(|(_, session)| session)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for session in sessions {
            session.shutdown();
        }
    }

    fn session_for(
        &self,
        workspace: &WorkspaceManager,
        language: &str,
    ) -> AppResult<Arc<LspSession>> {
        let language = normalize_language(language);
        let root = workspace.root()?;
        let key = session_key(root, language);
        self.sessions
            .lock()
            .map_err(|_| AppError::new("LSP_STATE", "Language server state is unavailable."))?
            .get(&key)
            .filter(|session| !session.dead.load(Ordering::Acquire))
            .cloned()
            .ok_or_else(|| {
                let status = Self::status(language);
                if !status.installed {
                    AppError::new(
                        "LSP_NOT_INSTALLED",
                        format!(
                            "{} is unavailable. {}",
                            status.label, status.installation_hint
                        ),
                    )
                } else {
                    AppError::new(
                        "LSP_NOT_RUNNING",
                        "Open a file in this language before requesting language intelligence.",
                    )
                }
            })
    }

    fn get_or_start(
        &self,
        app: AppHandle,
        root: PathBuf,
        language: &str,
    ) -> AppResult<Arc<LspSession>> {
        let language = normalize_language(language);
        let key = session_key(root, language);
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AppError::new("LSP_STATE", "Language server state is unavailable."))?;
        if let Some(session) = sessions.get(&key)
            && !session.dead.load(Ordering::Acquire)
        {
            session.touch();
            return Ok(Arc::clone(session));
        }
        let session = LspSession::start(
            app,
            key.clone(),
            Arc::clone(&self.cancellations),
            Arc::clone(&self.reaper_signal),
        )?;
        sessions.insert(key, Arc::clone(&session));
        Ok(session)
    }
}

fn lsp_reaper_loop(
    sessions: Weak<Mutex<HashMap<SessionKey, Arc<LspSession>>>>,
    idle_seconds: Weak<AtomicU64>,
    signal: Weak<(Mutex<bool>, Condvar)>,
) {
    loop {
        let Some(session_map) = sessions.upgrade() else {
            break;
        };
        let idle = Duration::from_secs(
            idle_seconds
                .upgrade()
                .map(|seconds| seconds.load(Ordering::Acquire).max(1))
                .unwrap_or(600),
        );
        let delay = next_reaper_delay(&session_map, idle);
        drop(session_map);

        let Some(signal) = signal.upgrade() else {
            break;
        };
        let Ok(state) = signal.0.lock() else {
            break;
        };
        let Ok((mut state, _)) = signal
            .1
            .wait_timeout_while(state, delay, |pending| !*pending)
        else {
            break;
        };
        *state = false;
        drop(state);
        drop(signal);

        if let Some(session_map) = sessions.upgrade() {
            prune_idle_sessions(&session_map, idle);
        } else {
            break;
        }
    }
}

fn next_reaper_delay(
    sessions: &Mutex<HashMap<SessionKey, Arc<LspSession>>>,
    idle: Duration,
) -> Duration {
    let now = Instant::now();
    let mut next = idle;
    if let Ok(sessions) = sessions.lock() {
        for session in sessions.values() {
            let empty = session
                .documents
                .lock()
                .map(|documents| documents.is_empty())
                .unwrap_or(true);
            if !empty {
                continue;
            }
            let age = session
                .last_active
                .lock()
                .map(|last_active| now.saturating_duration_since(*last_active))
                .unwrap_or_default();
            next = next.min(idle.saturating_sub(age));
        }
    }
    next.max(Duration::from_millis(50))
}

fn prune_idle_sessions(sessions: &Mutex<HashMap<SessionKey, Arc<LspSession>>>, idle: Duration) {
    let now = Instant::now();
    let expired = sessions
        .lock()
        .map(|sessions| {
            sessions
                .iter()
                .filter_map(|(key, session)| {
                    let empty = session
                        .documents
                        .lock()
                        .map(|documents| documents.is_empty())
                        .unwrap_or(true);
                    let old = session
                        .last_active
                        .lock()
                        .map(|time| now.saturating_duration_since(*time) >= idle)
                        .unwrap_or(false);
                    (empty && old).then_some(key.clone())
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if expired.is_empty() {
        return;
    }
    let expired_sessions = sessions
        .lock()
        .map(|mut sessions| {
            expired
                .iter()
                .filter_map(|key| sessions.remove(key))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for session in expired_sessions {
        session.shutdown();
    }
}

impl LspSession {
    fn start(
        app: AppHandle,
        key: SessionKey,
        cancellations: CancellationMap,
        reaper_signal: Arc<(Mutex<bool>, Condvar)>,
    ) -> AppResult<Arc<Self>> {
        let (label, executable, args, hint) = server_spec(&key.language);
        let program = find_server(&key.language, executable).ok_or_else(|| {
            AppError::new(
                "LSP_NOT_INSTALLED",
                format!("{label} is not installed. {hint}"),
            )
        })?;
        let mut child = Command::new(&program)
            .args(args)
            .current_dir(&key.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| {
                AppError::new(
                    "LSP_START",
                    format!("Could not start {label} at {}: {error}", program.display()),
                )
            })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| AppError::new("LSP_START", "Language server stdin is unavailable."))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AppError::new("LSP_START", "Language server stdout is unavailable."))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| AppError::new("LSP_START", "Language server stderr is unavailable."))?;
        let pending = Arc::new(Mutex::new(HashMap::new()));
        let session = Arc::new(Self {
            key: key.clone(),
            app: app.clone(),
            stdin: Mutex::new(stdin),
            child: Mutex::new(child),
            pending: Arc::clone(&pending),
            next_id: AtomicU64::new(1),
            sync_kind: AtomicU8::new(SYNC_INCREMENTAL),
            documents: Mutex::new(HashMap::new()),
            cancellations,
            last_active: Mutex::new(Instant::now()),
            reaper_signal,
            dead: AtomicBool::new(false),
        });
        let reader_session = Arc::downgrade(&session);
        thread::Builder::new()
            .name(format!("lumen-lsp-{}-reader", key.language))
            .spawn(move || read_server_messages(stdout, reader_session, pending))
            .map_err(|error| AppError::new("LSP_START", error.to_string()))?;
        let stderr_app = app.clone();
        let stderr_language = key.language.clone();
        thread::Builder::new()
            .name(format!("lumen-lsp-{}-stderr", key.language))
            .spawn(move || read_server_stderr(stderr, stderr_app, stderr_language))
            .map_err(|error| AppError::new("LSP_START", error.to_string()))?;

        let root_uri = Url::from_directory_path(&key.root).map_err(|_| {
            AppError::invalid_path("Workspace path cannot be represented as a file URI.")
        })?;
        let initialize_result = session.request(
            "initialize",
            initialize_params(&root_uri),
            None,
            Duration::from_secs(45),
        )?;
        let sync = initialize_result
            .pointer("/capabilities/textDocumentSync")
            .and_then(|value| value.get("change").or(Some(value)))
            .and_then(Value::as_u64)
            .unwrap_or(2);
        session.sync_kind.store(
            if sync == 1 {
                SYNC_FULL
            } else {
                SYNC_INCREMENTAL
            },
            Ordering::Release,
        );
        session.notify("initialized", json!({}))?;
        session.touch();
        Ok(session)
    }

    fn notify(&self, method: &str, params: Value) -> AppResult<()> {
        let message = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });
        let mut stdin = self
            .stdin
            .lock()
            .map_err(|_| AppError::new("LSP_STATE", "Language server input is unavailable."))?;
        write_message(&mut *stdin, &message)
    }

    fn request(
        self: &Arc<Self>,
        method: &str,
        params: Value,
        token: Option<&str>,
        timeout: Duration,
    ) -> AppResult<Value> {
        if self.dead.load(Ordering::Acquire) {
            return Err(AppError::new(
                "LSP_EXITED",
                "The language server has stopped.",
            ));
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::channel();
        self.pending
            .lock()
            .map_err(|_| AppError::new("LSP_STATE", "Language server requests are unavailable."))?
            .insert(id, sender);
        if let Some(token) = token {
            self.cancellations
                .lock()
                .map_err(|_| {
                    AppError::new("LSP_STATE", "Language server requests are unavailable.")
                })?
                .insert(token.to_owned(), (Arc::downgrade(self), id));
        }
        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        let write_result = self
            .stdin
            .lock()
            .map_err(|_| AppError::new("LSP_STATE", "Language server input is unavailable."))
            .and_then(|mut stdin| write_message(&mut *stdin, &message));
        if let Err(error) = write_result {
            self.pending
                .lock()
                .ok()
                .map(|mut pending| pending.remove(&id));
            self.remove_token(token, id);
            return Err(error);
        }
        let response = receiver.recv_timeout(timeout);
        self.pending
            .lock()
            .ok()
            .map(|mut pending| pending.remove(&id));
        self.remove_token(token, id);
        let response = response.map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => {
                AppError::new("LSP_TIMEOUT", format!("{method} request timed out."))
            }
            mpsc::RecvTimeoutError::Disconnected => {
                AppError::new("LSP_EXITED", "The language server stopped before replying.")
            }
        })?;
        if let Some(error) = response.get("error") {
            return Err(AppError::new(
                "LSP_REQUEST",
                error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("The language server rejected this request."),
            ));
        }
        Ok(response.get("result").cloned().unwrap_or(Value::Null))
    }

    fn remove_token(&self, token: Option<&str>, request_id: u64) {
        if let Some(token) = token
            && let Ok(mut tokens) = self.cancellations.lock()
            && tokens.get(token).is_some_and(|(_, id)| *id == request_id)
        {
            tokens.remove(token);
        }
    }

    fn cancel(&self, request_id: u64) -> AppResult<()> {
        self.pending
            .lock()
            .ok()
            .and_then(|mut pending| pending.remove(&request_id));
        self.notify("$/cancelRequest", json!({"id": request_id}))
    }

    fn touch(&self) {
        if let Ok(mut last_active) = self.last_active.lock() {
            *last_active = Instant::now();
        }
        if let Ok(mut signaled) = self.reaper_signal.0.lock() {
            *signaled = true;
            self.reaper_signal.1.notify_one();
        }
    }

    fn shutdown(&self) {
        if self.dead.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Ok(mut stdin) = self.stdin.lock() {
            let _ = write_message(
                &mut *stdin,
                &json!({"jsonrpc": "2.0", "id": self.next_id.fetch_add(1, Ordering::Relaxed), "method": "shutdown", "params": null}),
            );
            let _ = write_message(
                &mut *stdin,
                &json!({"jsonrpc": "2.0", "method": "exit", "params": null}),
            );
        }
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn initialize_params(root_uri: &Url) -> Value {
    json!({
        "processId": std::process::id(),
        "clientInfo": {"name": "Lumen Editor", "version": env!("CARGO_PKG_VERSION")},
        "rootUri": root_uri.as_str(),
        "workspaceFolders": [{
            "uri": root_uri.as_str(),
            "name": root_uri.path_segments().and_then(|mut parts| parts.next_back()).unwrap_or("workspace")
        }],
        "capabilities": {
            "general": {
                "positionEncodings": ["utf-16"]
            },
            "workspace": {
                "applyEdit": false,
                "workspaceEdit": {"documentChanges": true},
                "configuration": true,
                "workspaceFolders": true,
                "didChangeConfiguration": {"dynamicRegistration": false},
                "symbol": {"dynamicRegistration": false}
            },
            "textDocument": {
                "synchronization": {
                    "dynamicRegistration": false,
                    "willSave": false,
                    "willSaveWaitUntil": false,
                    "didSave": true
                },
                "completion": {
                    "dynamicRegistration": false,
                    "contextSupport": true,
                    "completionItem": {
                        "snippetSupport": true,
                        "documentationFormat": ["markdown", "plaintext"],
                        "deprecatedSupport": true,
                        "preselectSupport": true,
                        "resolveSupport": {"properties": ["documentation", "detail"]}
                    }
                },
                "hover": {"dynamicRegistration": false, "contentFormat": ["markdown", "plaintext"]},
                "signatureHelp": {
                    "dynamicRegistration": false,
                    "signatureInformation": {
                        "documentationFormat": ["markdown", "plaintext"],
                        "parameterInformation": {"labelOffsetSupport": true}
                    }
                },
                "definition": {"dynamicRegistration": false, "linkSupport": true},
                "references": {"dynamicRegistration": false},
                "publishDiagnostics": {
                    "relatedInformation": true,
                    "versionSupport": true,
                    "tagSupport": {"valueSet": [1, 2]},
                    "codeDescriptionSupport": true,
                    "dataSupport": true
                },
                "codeAction": {
                    "dynamicRegistration": false,
                    "codeActionLiteralSupport": {
                        "codeActionKind": {
                            "valueSet": ["quickfix", "refactor", "refactor.extract", "refactor.inline", "refactor.rewrite", "source", "source.organizeImports"]
                        }
                    },
                    "resolveSupport": {"properties": ["edit", "command"]}
                }
            }
        },
        "trace": "off"
    })
}

fn server_spec(
    language: &str,
) -> (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
) {
    match server_language(language) {
        "cpp" => (
            "clangd",
            "clangd",
            &[],
            "Install clangd or set LUMEN_CLANGD_PATH to its executable.",
        ),
        "rust" => (
            "rust-analyzer",
            "rust-analyzer",
            &[],
            "Install rust-analyzer or set LUMEN_RUST_ANALYZER_PATH to its executable.",
        ),
        "python" => (
            "Pyright",
            "pyright-langserver",
            &["--stdio"],
            "Install Pyright with `npm install -g pyright` or set LUMEN_PYRIGHT_LANGSERVER_PATH.",
        ),
        "typescript" => (
            "TypeScript Language Server",
            "typescript-language-server",
            &["--stdio"],
            "Install with `npm install -g typescript typescript-language-server` or set LUMEN_TYPESCRIPT_LANGUAGE_SERVER_PATH.",
        ),
        "go" => (
            "gopls",
            "gopls",
            &[],
            "Install with `go install golang.org/x/tools/gopls@latest`.",
        ),
        "java" => (
            "Eclipse JDT Language Server",
            "jdtls",
            &[],
            "Install Eclipse JDT Language Server and expose its `jdtls` launcher on PATH.",
        ),
        "html" => (
            "HTML Language Server",
            "vscode-html-language-server",
            &["--stdio"],
            "Install with `npm install -g vscode-langservers-extracted`.",
        ),
        "css" => (
            "CSS Language Server",
            "vscode-css-language-server",
            &["--stdio"],
            "Install with `npm install -g vscode-langservers-extracted`.",
        ),
        _ => (
            "Language Server",
            "",
            &[],
            "This file type does not have a configured language server.",
        ),
    }
}

fn find_server(language: &str, executable: &str) -> Option<PathBuf> {
    let override_name = match server_language(language) {
        "cpp" => Some("LUMEN_CLANGD_PATH"),
        "rust" => Some("LUMEN_RUST_ANALYZER_PATH"),
        "python" => Some("LUMEN_PYRIGHT_LANGSERVER_PATH"),
        "typescript" => Some("LUMEN_TYPESCRIPT_LANGUAGE_SERVER_PATH"),
        "go" => Some("LUMEN_GOPLS_PATH"),
        "java" => Some("LUMEN_JDTLS_PATH"),
        "html" => Some("LUMEN_HTML_LANGUAGE_SERVER_PATH"),
        "css" => Some("LUMEN_CSS_LANGUAGE_SERVER_PATH"),
        _ => None,
    };
    if let Some(configured) = override_name
        .and_then(std::env::var_os)
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .and_then(|path| path.canonicalize().ok())
    {
        return Some(configured);
    }
    which::which(executable).ok()
}

fn file_uri(path: &Path) -> AppResult<Url> {
    Url::from_file_path(path).map_err(|_| {
        AppError::invalid_path(format!(
            "Path cannot be represented as a language server URI: {}",
            path.display()
        ))
    })
}

fn apply_text_edits_to_content(
    path: &Path,
    override_text: Option<&String>,
    edits: &[Value],
) -> AppResult<String> {
    let mut text = match override_text {
        Some(text) => text.clone(),
        None => std::fs::read_to_string(path)
            .map_err(|error| AppError::io("Read code action target", path, error))?,
    };
    let mut changes = edits
        .iter()
        .map(|edit| {
            let range = edit.get("range").ok_or_else(|| {
                AppError::new(
                    "LSP_ACTION",
                    "Language server returned an edit without a range.",
                )
            })?;
            let start = serde_json::from_value::<LspPosition>(
                range.get("start").cloned().unwrap_or(Value::Null),
            )
            .map_err(|error| AppError::new("LSP_ACTION", error.to_string()))?;
            let end = serde_json::from_value::<LspPosition>(
                range.get("end").cloned().unwrap_or(Value::Null),
            )
            .map_err(|error| AppError::new("LSP_ACTION", error.to_string()))?;
            let new_text = edit
                .get("newText")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    AppError::new("LSP_ACTION", "Language server returned invalid text.")
                })?
                .to_owned();
            Ok((
                byte_offset(&text, &start),
                byte_offset(&text, &end),
                new_text,
            ))
        })
        .collect::<AppResult<Vec<_>>>()?;
    changes.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| right.1.cmp(&left.1)));
    for (start, end, replacement) in changes {
        if start > end
            || end > text.len()
            || !text.is_char_boundary(start)
            || !text.is_char_boundary(end)
        {
            return Err(AppError::new(
                "LSP_ACTION",
                "Language server returned an out-of-range edit.",
            ));
        }
        text.replace_range(start..end, &replacement);
    }
    Ok(text)
}

fn byte_offset(text: &str, position: &LspPosition) -> usize {
    let mut offset = 0usize;
    for _ in 0..position.line {
        let Some(next) = text[offset..].find('\n') else {
            return text.len();
        };
        offset += next + 1;
    }
    let line_end = text[offset..]
        .find('\n')
        .map(|length| offset + length)
        .unwrap_or(text.len());
    let content_end = if line_end > offset && text.as_bytes()[line_end - 1] == b'\r' {
        line_end - 1
    } else {
        line_end
    };
    let target = position.character as usize;
    let mut utf16_offset = 0usize;
    for (byte_index, character) in text[offset..content_end].char_indices() {
        if utf16_offset >= target {
            return offset + byte_index;
        }
        let next = utf16_offset + character.len_utf16();
        if next > target {
            // A UTF-16 position can fall between a surrogate pair. Clamp it
            // to the start of the Unicode scalar value instead of splitting UTF-8.
            return offset + byte_index;
        }
        utf16_offset = next;
    }
    content_end
}

fn write_message(writer: &mut impl Write, message: &Value) -> AppResult<()> {
    let body = serde_json::to_vec(message)
        .map_err(|error| AppError::new("LSP_PROTOCOL", error.to_string()))?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())
        .and_then(|()| writer.write_all(&body))
        .and_then(|()| writer.flush())
        .map_err(|error| AppError::new("LSP_IO", error.to_string()))
}

fn read_server_messages(
    stdout: ChildStdout,
    session: Weak<LspSession>,
    pending: Arc<Mutex<HashMap<u64, Sender<Value>>>>,
) {
    let mut reader = BufReader::new(stdout);
    while let Some(message) = read_message(&mut reader) {
        let Some(id) = message.get("id").and_then(Value::as_u64) else {
            if message.get("method").and_then(Value::as_str)
                == Some("textDocument/publishDiagnostics")
            {
                if let Some(session) = session.upgrade() {
                    emit_diagnostics(&session, message.get("params").unwrap_or(&Value::Null));
                }
            } else if message.get("method").and_then(Value::as_str) == Some("window/logMessage")
                && let (Some(session), Some(text)) = (
                    session.upgrade(),
                    message.pointer("/params/message").and_then(Value::as_str),
                )
            {
                let _ = session.app.emit(
                    "lsp://output",
                    ServerOutput {
                        language: session.key.language.clone(),
                        data: format!("{text}\n"),
                    },
                );
            }
            continue;
        };

        if message.get("method").is_some() {
            if let Some(session) = session.upgrade() {
                answer_server_request(&session, &message);
            }
            continue;
        }
        let sender = pending
            .lock()
            .ok()
            .and_then(|mut pending| pending.remove(&id));
        if let Some(sender) = sender {
            let _ = sender.send(message);
        }
    }

    if let Some(session) = session.upgrade() {
        session.dead.store(true, Ordering::Release);
        if let Ok(mut pending) = session.pending.lock() {
            for (_, sender) in pending.drain() {
                let _ =
                    sender.send(json!({"error": {"message": "Language server process ended."}}));
            }
        }
        if let Ok(documents) = session.documents.lock() {
            for uri in documents.keys() {
                if let Ok(url) = Url::parse(uri)
                    && let Ok(path) = url.to_file_path()
                {
                    let _ = session.app.emit(
                        "lsp://diagnostics",
                        DiagnosticBatch {
                            path: path.to_string_lossy().into_owned(),
                            language: session.key.language.clone(),
                            version: None,
                            diagnostics: Vec::new(),
                        },
                    );
                }
            }
        }
        let _ = session.app.emit(
            "lsp://output",
            ServerOutput {
                language: session.key.language.clone(),
                data: "Language server process exited.\n".into(),
            },
        );
    }
}

fn read_message(reader: &mut impl BufRead) -> Option<Value> {
    let mut content_length = None;
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            content_length = value.trim().parse::<usize>().ok();
        }
    }
    let length = content_length?;
    if length > MAX_MESSAGE_BYTES {
        return None;
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn answer_server_request(session: &LspSession, message: &Value) {
    let Some(id) = message.get("id").cloned() else {
        return;
    };
    let method = message
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let result =
        match method {
            "workspace/configuration" => message
                .pointer("/params/items")
                .and_then(Value::as_array)
                .map(|items| Value::Array(vec![Value::Null; items.len()]))
                .unwrap_or_else(|| json!([])),
            "workspace/workspaceFolders" => {
                let root_uri = Url::from_directory_path(&session.key.root)
                    .ok()
                    .map(|url| url.to_string());
                json!(root_uri.map(|uri| vec![json!({
                "uri": uri,
                "name": session.key.root.file_name().unwrap_or_default().to_string_lossy()
            })]).unwrap_or_default())
            }
            "client/registerCapability"
            | "workspace/didChangeConfiguration"
            | "window/workDoneProgress/create" => Value::Null,
            _ => Value::Null,
        };
    if let Ok(mut stdin) = session.stdin.lock() {
        let _ = write_message(
            &mut *stdin,
            &json!({"jsonrpc": "2.0", "id": id, "result": result}),
        );
    }
}

fn emit_diagnostics(session: &LspSession, params: &Value) {
    let Some(uri) = params.get("uri").and_then(Value::as_str) else {
        return;
    };
    let Ok(url) = Url::parse(uri) else {
        return;
    };
    let Ok(path) = url.to_file_path() else {
        return;
    };
    let diagnostics = params
        .get("diagnostics")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(LspDiagnostic {
                        range: serde_json::from_value(item.get("range")?.clone()).ok()?,
                        severity: item
                            .get("severity")
                            .and_then(Value::as_u64)
                            .map(|value| value as u8),
                        message: item.get("message")?.as_str()?.to_owned(),
                        source: item
                            .get("source")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        code: item.get("code").cloned(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let language = session
        .documents
        .lock()
        .ok()
        .and_then(|documents| documents.get(uri).map(|document| document.language.clone()))
        .unwrap_or_else(|| session.key.language.clone());
    let _ = session.app.emit(
        "lsp://diagnostics",
        DiagnosticBatch {
            path: path.to_string_lossy().into_owned(),
            language,
            version: params.get("version").and_then(Value::as_i64),
            diagnostics,
        },
    );
}

fn read_server_stderr(stderr: ChildStderr, app: AppHandle, language: String) {
    for line in BufReader::new(stderr).lines().map_while(Result::ok) {
        let _ = app.emit(
            "lsp://output",
            ServerOutput {
                language: language.clone(),
                data: format!("{line}\n"),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_language_servers_have_install_guidance_and_commands() {
        for language in [
            "c",
            "cpp",
            "rust",
            "python",
            "javascript",
            "typescript",
            "go",
            "java",
            "html",
            "css",
        ] {
            let (label, command, _args, hint) = server_spec(language);
            assert!(!label.is_empty());
            assert!(!command.is_empty());
            assert!(!hint.is_empty());
        }
    }

    #[test]
    fn file_uri_preserves_spaces() {
        let path = PathBuf::from("/tmp/project with spaces/main.cpp");
        let uri = file_uri(&path).expect("valid file URI");
        assert!(uri.as_str().contains("%20"));
    }

    #[test]
    fn language_ids_remain_distinct_while_compatible_servers_are_shared() {
        assert_eq!(normalize_language("javascript"), "javascript");
        assert_eq!(normalize_language("html"), "html");
        assert_eq!(normalize_language("css"), "css");
        assert_eq!(
            session_key(PathBuf::from("/tmp/project"), "javascript").language,
            "typescript"
        );
        assert_eq!(
            session_key(PathBuf::from("/tmp/project"), "typescript").language,
            "typescript"
        );
        assert_ne!(
            session_key(PathBuf::from("/tmp/project"), "html"),
            session_key(PathBuf::from("/tmp/project"), "css")
        );
        assert_eq!(server_spec("javascript").0, "TypeScript Language Server");
        assert_eq!(server_spec("html").1, "vscode-html-language-server");
        assert_eq!(server_spec("css").1, "vscode-css-language-server");
    }

    #[test]
    fn lsp_positions_use_utf16_columns_and_clamp_crlf_lines() {
        let text = "α😀x\r\nnext";
        assert_eq!(
            byte_offset(
                text,
                &LspPosition {
                    line: 0,
                    character: 0
                }
            ),
            0
        );
        assert_eq!(
            byte_offset(
                text,
                &LspPosition {
                    line: 0,
                    character: 1
                }
            ),
            2
        );
        assert_eq!(
            byte_offset(
                text,
                &LspPosition {
                    line: 0,
                    character: 2
                }
            ),
            2
        );
        assert_eq!(
            byte_offset(
                text,
                &LspPosition {
                    line: 0,
                    character: 3
                }
            ),
            6
        );
        assert_eq!(
            byte_offset(
                text,
                &LspPosition {
                    line: 0,
                    character: 4
                }
            ),
            7
        );
        assert_eq!(
            byte_offset(
                text,
                &LspPosition {
                    line: 0,
                    character: 5
                }
            ),
            7
        );
        assert_eq!(
            byte_offset(
                text,
                &LspPosition {
                    line: 0,
                    character: 99
                }
            ),
            7
        );
        assert_eq!(
            byte_offset(
                text,
                &LspPosition {
                    line: 1,
                    character: 2
                }
            ),
            11
        );
    }
}
