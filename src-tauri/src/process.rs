use crate::{
    compiler::{self, CommandSpec},
    errors::{AppError, AppResult},
    settings::Settings,
    workspace::WorkspaceManager,
};
use serde::Serialize;
use std::{
    collections::HashMap,
    io::Read,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

#[derive(Default)]
pub struct RunManager {
    tasks: Arc<Mutex<HashMap<String, Arc<RunTask>>>>,
}

struct RunTask {
    child: Mutex<Option<Child>>,
    cancelled: AtomicBool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RunOutput {
    run_id: String,
    stage: String,
    stream: String,
    data: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RunState {
    run_id: String,
    state: String,
    stage: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RunExit {
    run_id: String,
    exit_code: i32,
    cancelled: bool,
}

enum OutputMessage {
    Chunk {
        stream: &'static str,
        bytes: Vec<u8>,
    },
    Closed,
}

impl RunManager {
    pub fn start(
        &self,
        app: AppHandle,
        workspace: &WorkspaceManager,
        file: &Path,
        settings: &Settings,
    ) -> AppResult<String> {
        let plan = compiler::build_plan(workspace, file, settings)?;
        if plan.commands.is_empty() {
            return Err(AppError::new(
                "EMPTY_RUN_PLAN",
                "The selected file has no build or run steps.",
            ));
        }
        let id = Uuid::new_v4().to_string();
        let task = Arc::new(RunTask {
            child: Mutex::new(None),
            cancelled: AtomicBool::new(false),
        });
        self.tasks
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Run state is unavailable."))?
            .insert(id.clone(), Arc::clone(&task));
        let tasks = Arc::clone(&self.tasks);
        let worker_id = id.clone();
        thread::Builder::new()
            .name(format!("lumen-run-{worker_id}"))
            .spawn(move || {
                let mut exit_code = 0;
                for command in &plan.commands {
                    if task.cancelled.load(Ordering::Acquire) {
                        break;
                    }
                    let _ = app.emit(
                        "run://state",
                        RunState {
                            run_id: worker_id.clone(),
                            state: "running".into(),
                            stage: Some(command.label.clone()),
                        },
                    );
                    match execute_command(&app, &worker_id, &task, command, &plan.working_directory)
                    {
                        Ok(code) => {
                            exit_code = code;
                            if code != 0 {
                                break;
                            }
                        }
                        Err(error) => {
                            let _ = app.emit(
                                "run://output",
                                RunOutput {
                                    run_id: worker_id.clone(),
                                    stage: command.label.clone(),
                                    stream: "stderr".into(),
                                    data: format!("{error}\r\n"),
                                },
                            );
                            exit_code = 1;
                            break;
                        }
                    }
                }
                let cancelled = task.cancelled.load(Ordering::Acquire);
                let _ = app.emit(
                    "run://exit",
                    RunExit {
                        run_id: worker_id.clone(),
                        exit_code,
                        cancelled,
                    },
                );
                let _ = app.emit(
                    "run://state",
                    RunState {
                        run_id: worker_id.clone(),
                        state: "stopped".into(),
                        stage: None,
                    },
                );
                if let Ok(mut tasks) = tasks.lock() {
                    tasks.remove(&worker_id);
                }
            })
            .map_err(|error| {
                if let Ok(mut tasks) = self.tasks.lock() {
                    tasks.remove(&id);
                }
                AppError::new("PROCESS_START", error.to_string())
            })?;
        Ok(id)
    }

    pub fn stop(&self, id: &str) -> AppResult<()> {
        let task = self
            .tasks
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Run state is unavailable."))?
            .get(id)
            .cloned()
            .ok_or_else(|| AppError::new("RUN_NOT_FOUND", "No active run was found."))?;
        task.cancelled.store(true, Ordering::Release);
        if let Ok(mut child) = task.child.lock()
            && let Some(child) = child.as_mut()
        {
            let _ = child.kill();
        }
        Ok(())
    }

    pub fn stop_all(&self) {
        let tasks = self
            .tasks
            .lock()
            .map(|tasks| tasks.values().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        for task in tasks {
            task.cancelled.store(true, Ordering::Release);
            if let Ok(mut child) = task.child.lock()
                && let Some(child) = child.as_mut()
            {
                let _ = child.kill();
            }
        }
    }
}

fn execute_command(
    app: &AppHandle,
    run_id: &str,
    task: &Arc<RunTask>,
    command: &CommandSpec,
    working_directory: &Path,
) -> AppResult<i32> {
    let mut child = Command::new(&command.program)
        .args(&command.args)
        .current_dir(working_directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            AppError::new(
                "PROCESS_START",
                format!("Could not start {}: {error}", command.program),
            )
        })?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    {
        let mut slot = task
            .child
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Run process state is unavailable."))?;
        *slot = Some(child);
        if task.cancelled.load(Ordering::Acquire)
            && let Some(child) = slot.as_mut()
        {
            let _ = child.kill();
        }
    }

    let (sender, receiver) = mpsc::sync_channel(128);
    spawn_pipe_reader(sender.clone(), stdout, "stdout");
    spawn_pipe_reader(sender.clone(), stderr, "stderr");
    drop(sender);

    let mut exit_status = None;
    let mut closed_pipes = 0;
    loop {
        match receiver.recv_timeout(Duration::from_millis(18)) {
            Ok(OutputMessage::Chunk { stream, bytes }) => {
                emit_chunk(app, run_id, &command.label, stream, &bytes);
            }
            Ok(OutputMessage::Closed) => closed_pipes += 1,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        while let Ok(message) = receiver.try_recv() {
            match message {
                OutputMessage::Chunk { stream, bytes } => {
                    emit_chunk(app, run_id, &command.label, stream, &bytes);
                }
                OutputMessage::Closed => closed_pipes += 1,
            }
        }
        if exit_status.is_none() {
            let mut child = task
                .child
                .lock()
                .map_err(|_| AppError::new("STATE_ERROR", "Run process state is unavailable."))?;
            if let Some(process) = child.as_mut() {
                match process.try_wait() {
                    Ok(Some(status)) => {
                        exit_status = Some(status.code().unwrap_or(1));
                    }
                    Ok(None) => {}
                    Err(error) => {
                        return Err(AppError::new("PROCESS_WAIT", error.to_string()));
                    }
                }
            } else {
                return Ok(1);
            }
            if exit_status.is_some() {
                child.take();
            }
        }
        if exit_status.is_some() && closed_pipes >= 2 {
            break;
        }
    }
    if let Ok(mut child) = task.child.lock() {
        child.take();
    }
    Ok(exit_status.unwrap_or(1))
}

fn spawn_pipe_reader(
    sender: mpsc::SyncSender<OutputMessage>,
    pipe: Option<impl Read + Send + 'static>,
    stream: &'static str,
) {
    thread::spawn(move || {
        if let Some(mut pipe) = pipe {
            let mut buffer = [0u8; 8192];
            loop {
                match pipe.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(length) => {
                        if sender
                            .send(OutputMessage::Chunk {
                                stream,
                                bytes: buffer[..length].to_vec(),
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }
        }
        let _ = sender.send(OutputMessage::Closed);
    });
}

fn emit_chunk(app: &AppHandle, run_id: &str, stage: &str, stream: &str, bytes: &[u8]) {
    let _ = app.emit(
        "run://output",
        RunOutput {
            run_id: run_id.to_owned(),
            stage: stage.to_owned(),
            stream: stream.to_owned(),
            data: String::from_utf8_lossy(bytes).into_owned(),
        },
    );
}
