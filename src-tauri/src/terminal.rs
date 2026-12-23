use crate::{
    agent::{AgentCatalog, AgentKind, default_shell},
    errors::{AppError, AppResult},
    workspace::canonical_directory,
};
use portable_pty::{Child, ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;
use std::{
    collections::{HashMap, VecDeque},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

const HISTORY_LIMIT: usize = 1024 * 1024;
const OUTPUT_BATCH_LIMIT: usize = 32 * 1024;
const STATE_RUNNING: u8 = 0;
const STATE_STOPPED: u8 = 1;
const STATE_CLOSED: u8 = 2;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalInfo {
    pub id: String,
    pub kind: String,
    pub group: String,
    pub agent_id: Option<String>,
    pub title: String,
    pub cwd: String,
    pub state: String,
    pub cols: u16,
    pub rows: u16,
    pub process_id: Option<u32>,
}

struct TerminalSession {
    info: Mutex<TerminalInfo>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Mutex<Box<dyn Write + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    history: Mutex<VecDeque<u8>>,
    state: AtomicU8,
}

impl TerminalSession {
    fn is_running(&self) -> bool {
        self.state.load(Ordering::Acquire) == STATE_RUNNING
    }

    fn state_name(&self) -> &'static str {
        match self.state.load(Ordering::Acquire) {
            STATE_RUNNING => "running",
            STATE_CLOSED => "closed",
            _ => "stopped",
        }
    }

    fn update_info_state(&self) {
        if let Ok(mut info) = self.info.lock() {
            info.state = self.state_name().to_owned();
        }
    }
}

#[derive(Default)]
pub struct TerminalManager {
    sessions: Mutex<HashMap<String, Arc<TerminalSession>>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TerminalOutput {
    session_id: String,
    data: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TerminalExit {
    session_id: String,
    exit_code: i32,
}

impl TerminalManager {
    pub fn start_shell(
        &self,
        app: AppHandle,
        requested_cwd: Option<&Path>,
        group: &str,
        cols: u16,
        rows: u16,
    ) -> AppResult<TerminalInfo> {
        let cwd = match requested_cwd {
            Some(path) if group == "agents" => canonical_directory(path)?,
            Some(path) => path
                .canonicalize()
                .map_err(|error| AppError::io("Resolve terminal directory", path, error))?,
            None => std::env::current_dir()
                .map_err(|error| AppError::new("WORKING_DIRECTORY", error.to_string()))?,
        };
        let (program, args) = default_shell()?;
        let mut command = CommandBuilder::new(program);
        command.args(args);
        command.cwd(&cwd);
        self.spawn(
            app,
            "shell",
            group,
            None,
            "Shell".into(),
            cwd,
            command,
            cols,
            rows,
        )
    }

    pub fn group_sessions(&self, group: &str) -> AppResult<Vec<TerminalInfo>> {
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Terminal sessions are unavailable."))?;
        let mut result = sessions
            .values()
            .filter_map(|session| {
                session.update_info_state();
                session
                    .info
                    .lock()
                    .ok()
                    .and_then(|info| (info.group == group).then(|| info.clone()))
            })
            .collect::<Vec<_>>();
        result.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)] // Keep session launch inputs explicit at the manager boundary.
    pub fn start_agent(
        &self,
        app: AppHandle,
        catalog: &AgentCatalog,
        kind: AgentKind,
        requested_cwd: &Path,
        allow_shared_workspace: bool,
        cols: u16,
        rows: u16,
    ) -> AppResult<TerminalInfo> {
        let cwd = canonical_directory(requested_cwd)?;
        let conflicts = self.agent_conflicts(&cwd)?;
        if !conflicts.is_empty() && !allow_shared_workspace {
            return Err(AppError::new(
                "SHARED_WORKSPACE_CONFIRMATION",
                format!(
                    "An agent is already active in this directory ({}). Confirm shared edits before launching another.",
                    conflicts.join(", ")
                ),
            ));
        }
        let command = catalog.command(kind, &cwd)?;
        self.spawn(
            app,
            "agent",
            "agents",
            Some(kind.id().to_owned()),
            kind.label().to_owned(),
            cwd,
            command,
            cols,
            rows,
        )
    }

    pub fn agent_conflicts(&self, requested_cwd: &Path) -> AppResult<Vec<String>> {
        let cwd = canonical_directory(requested_cwd)?;
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Terminal sessions are unavailable."))?;
        Ok(sessions
            .values()
            .filter(|session| session.is_running())
            .filter_map(|session| {
                let info = session.info.lock().ok()?;
                (info.kind == "agent" && Path::new(&info.cwd) == cwd).then_some(info.title.clone())
            })
            .collect())
    }

    #[allow(clippy::too_many_arguments)] // PTY creation needs these independent process and sizing inputs.
    fn spawn(
        &self,
        app: AppHandle,
        kind: &str,
        group: &str,
        agent_id: Option<String>,
        title: String,
        cwd: PathBuf,
        mut command: CommandBuilder,
        cols: u16,
        rows: u16,
    ) -> AppResult<TerminalInfo> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: rows.clamp(2, 500),
                cols: cols.clamp(2, 500),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| AppError::new("PTY_ERROR", error.to_string()))?;
        command.cwd(&cwd);
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|error| AppError::new("PROCESS_START", error.to_string()))?;
        let process_id = child.process_id();
        let killer = child.clone_killer();
        let reader = match pair.master.try_clone_reader() {
            Ok(reader) => reader,
            Err(error) => {
                let mut killer = killer;
                let _ = killer.kill();
                return Err(AppError::new("PTY_ERROR", error.to_string()));
            }
        };
        let writer = match pair.master.take_writer() {
            Ok(writer) => writer,
            Err(error) => {
                let mut killer = killer;
                let _ = killer.kill();
                return Err(AppError::new("PTY_ERROR", error.to_string()));
            }
        };
        let id = Uuid::new_v4().to_string();
        let info = TerminalInfo {
            id: id.clone(),
            kind: kind.to_owned(),
            group: group.to_owned(),
            agent_id,
            title,
            cwd: cwd.to_string_lossy().into_owned(),
            state: "running".into(),
            cols: cols.clamp(2, 500),
            rows: rows.clamp(2, 500),
            process_id,
        };
        let session = Arc::new(TerminalSession {
            info: Mutex::new(info.clone()),
            master: Mutex::new(pair.master),
            writer: Mutex::new(writer),
            killer: Mutex::new(killer),
            history: Mutex::new(VecDeque::new()),
            state: AtomicU8::new(STATE_RUNNING),
        });
        self.sessions
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Terminal sessions are unavailable."))?
            .insert(id.clone(), Arc::clone(&session));

        spawn_output_threads(app.clone(), id.clone(), reader, Arc::clone(&session));
        spawn_wait_thread(app, id, child, session);
        Ok(info)
    }

    pub fn list(&self) -> AppResult<Vec<TerminalInfo>> {
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Terminal sessions are unavailable."))?;
        let mut items = sessions
            .values()
            .filter_map(|session| {
                session.update_info_state();
                session.info.lock().ok().map(|info| info.clone())
            })
            .collect::<Vec<_>>();
        items.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(items)
    }

    pub fn buffer(&self, id: &str) -> AppResult<String> {
        let session = self.get(id)?;
        let mut history = session
            .history
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Terminal output is unavailable."))?;
        Ok(String::from_utf8_lossy(history.make_contiguous()).into_owned())
    }

    pub fn write(&self, id: &str, data: &str) -> AppResult<()> {
        let session = self.get(id)?;
        if !session.is_running() {
            return Err(AppError::new(
                "SESSION_STOPPED",
                "This terminal session has stopped.",
            ));
        }
        session
            .writer
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Terminal input is unavailable."))?
            .write_all(data.as_bytes())
            .map_err(|error| AppError::new("TERMINAL_WRITE", error.to_string()))
    }

    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> AppResult<()> {
        let session = self.get(id)?;
        let cols = cols.clamp(2, 500);
        let rows = rows.clamp(2, 500);
        session
            .master
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Terminal resize is unavailable."))?
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| AppError::new("PTY_RESIZE", error.to_string()))?;
        if let Ok(mut info) = session.info.lock() {
            info.cols = cols;
            info.rows = rows;
        }
        Ok(())
    }

    pub fn clear(&self, id: &str) -> AppResult<()> {
        let session = self.get(id)?;
        session
            .history
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Terminal output is unavailable."))?
            .clear();
        Ok(())
    }

    pub fn stop(&self, id: &str) -> AppResult<()> {
        let session = self.get(id)?;
        if !session.is_running() {
            return Ok(());
        }
        session
            .killer
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Terminal process is unavailable."))?
            .kill()
            .map_err(|error| AppError::new("PROCESS_STOP", error.to_string()))
    }

    pub fn close(&self, id: &str) -> AppResult<()> {
        let session = self
            .sessions
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Terminal sessions are unavailable."))?
            .remove(id)
            .ok_or_else(|| AppError::new("SESSION_NOT_FOUND", "Terminal session was not found."))?;
        let was_running = session.is_running();
        session.state.store(STATE_CLOSED, Ordering::Release);
        session.update_info_state();
        if was_running && let Ok(mut killer) = session.killer.lock() {
            let _ = killer.kill();
        }
        Ok(())
    }

    pub fn restart(
        &self,
        app: AppHandle,
        catalog: &AgentCatalog,
        id: &str,
        cols: u16,
        rows: u16,
    ) -> AppResult<TerminalInfo> {
        let previous = {
            let session = self.get(id)?;
            session
                .info
                .lock()
                .map_err(|_| AppError::new("STATE_ERROR", "Terminal session is unavailable."))?
                .clone()
        };
        self.close(id)?;
        if previous.kind == "agent" {
            let agent_id = previous.agent_id.as_deref().ok_or_else(|| {
                AppError::new("UNKNOWN_AGENT", "This terminal has no agent type.")
            })?;
            let kind = agent_id.parse::<AgentKind>()?;
            self.start_agent(
                app,
                catalog,
                kind,
                Path::new(&previous.cwd),
                true,
                cols,
                rows,
            )
        } else {
            self.start_shell(
                app,
                Some(Path::new(&previous.cwd)),
                &previous.group,
                cols,
                rows,
            )
        }
    }

    pub fn close_all(&self) {
        let sessions = if let Ok(mut sessions) = self.sessions.lock() {
            std::mem::take(&mut *sessions)
        } else {
            HashMap::new()
        };
        for session in sessions.into_values() {
            session.state.store(STATE_CLOSED, Ordering::Release);
            if let Ok(mut killer) = session.killer.lock() {
                let _ = killer.kill();
            }
        }
    }

    fn get(&self, id: &str) -> AppResult<Arc<TerminalSession>> {
        self.sessions
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Terminal sessions are unavailable."))?
            .get(id)
            .cloned()
            .ok_or_else(|| AppError::new("SESSION_NOT_FOUND", "Terminal session was not found."))
    }
}

fn spawn_output_threads(
    app: AppHandle,
    id: String,
    mut reader: Box<dyn Read + Send>,
    session: Arc<TerminalSession>,
) {
    let (sender, receiver) = mpsc::sync_channel::<Vec<u8>>(64);
    thread::Builder::new()
        .name(format!("lumen-pty-read-{id}"))
        .spawn(move || {
            let mut bytes = [0u8; 8192];
            loop {
                match reader.read(&mut bytes) {
                    Ok(0) | Err(_) => break,
                    Ok(length) => {
                        if sender.send(bytes[..length].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        })
        .ok();

    thread::Builder::new()
        .name(format!("lumen-pty-output-{id}"))
        .spawn(move || {
            let mut connected = true;
            while connected {
                let mut batch = Vec::with_capacity(OUTPUT_BATCH_LIMIT);
                match receiver.recv_timeout(Duration::from_millis(16)) {
                    Ok(first) => batch.extend(first),
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                while batch.len() < OUTPUT_BATCH_LIMIT {
                    match receiver.try_recv() {
                        Ok(next) => batch.extend(next),
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            connected = false;
                            break;
                        }
                    }
                }
                if batch.is_empty() {
                    continue;
                }
                append_history(&session, &batch);
                let data = String::from_utf8_lossy(&batch).into_owned();
                let _ = app.emit(
                    "terminal://output",
                    TerminalOutput {
                        session_id: id.clone(),
                        data,
                    },
                );
            }
        })
        .ok();
}

fn append_history(session: &TerminalSession, data: &[u8]) {
    if let Ok(mut history) = session.history.lock() {
        bounded_history_append(&mut history, data, HISTORY_LIMIT);
    }
}

fn bounded_history_append(history: &mut VecDeque<u8>, data: &[u8], limit: usize) {
    history.extend(data);
    if history.len() > limit {
        let excess = history.len() - limit;
        history.drain(..excess);
    }
}

fn spawn_wait_thread(
    app: AppHandle,
    id: String,
    mut child: Box<dyn Child + Send>,
    session: Arc<TerminalSession>,
) {
    thread::Builder::new()
        .name(format!("lumen-pty-wait-{id}"))
        .spawn(move || {
            let code = child
                .wait()
                .map(|status| {
                    let code = status.exit_code() as i32;
                    if status.success() || code != 0 {
                        code
                    } else {
                        1
                    }
                })
                .unwrap_or(1);
            if session.state.load(Ordering::Acquire) != STATE_CLOSED {
                session.state.store(STATE_STOPPED, Ordering::Release);
                session.update_info_state();
                let _ = app.emit(
                    "terminal://exit",
                    TerminalExit {
                        session_id: id,
                        exit_code: code,
                    },
                );
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_history_stays_within_a_fixed_limit() {
        let mut history = VecDeque::new();
        bounded_history_append(
            &mut history,
            &vec![b'x'; HISTORY_LIMIT + 100],
            HISTORY_LIMIT,
        );
        assert_eq!(history.len(), HISTORY_LIMIT);
    }
}
