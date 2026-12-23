use crate::{
    errors::{AppError, AppResult},
    filesystem::{is_always_ignored, is_generated_directory},
};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Emitter};

#[derive(Default)]
pub struct WorkspaceWatcher {
    watcher: Mutex<Option<RecommendedWatcher>>,
    config: Mutex<Option<WatchConfig>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct WatchConfig {
    root: PathBuf,
    show_generated: bool,
    extra_ignored_directories: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkspaceChange {
    paths: Vec<String>,
}

impl WorkspaceWatcher {
    pub fn watch(
        &self,
        app: AppHandle,
        root: &Path,
        show_generated: bool,
        extra_ignored_directories: &[String],
    ) -> AppResult<()> {
        let config = WatchConfig {
            root: root.to_path_buf(),
            show_generated,
            extra_ignored_directories: extra_ignored_directories.to_vec(),
        };
        if self
            .config
            .lock()
            .map(|current| current.as_ref() == Some(&config))
            .unwrap_or(false)
        {
            return Ok(());
        }
        self.stop();
        let extra_ignored_directories = config.extra_ignored_directories.clone();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let Ok(event) = event else {
                    return;
                };
                let paths = event
                    .paths
                    .into_iter()
                    .filter(|path| {
                        !path.components().any(|component| {
                            component.as_os_str().to_str().is_some_and(|name| {
                                is_always_ignored(name)
                                    || (!show_generated && is_generated_directory(name))
                                    || extra_ignored_directories
                                        .iter()
                                        .any(|ignored| ignored == name)
                            })
                        })
                    })
                    .map(|path| path.to_string_lossy().into_owned())
                    .collect::<Vec<_>>();
                if !paths.is_empty() {
                    let _ = app.emit("workspace://changed", WorkspaceChange { paths });
                }
            })
            .map_err(|error| AppError::new("WATCHER_ERROR", error.to_string()))?;
        watcher
            .watch(root, RecursiveMode::Recursive)
            .map_err(|error| AppError::new("WATCHER_ERROR", error.to_string()))?;
        *self
            .watcher
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Filesystem watcher is unavailable."))? =
            Some(watcher);
        *self
            .config
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Filesystem watcher is unavailable."))? =
            Some(config);
        Ok(())
    }

    pub fn stop(&self) {
        if let Ok(mut watcher) = self.watcher.lock() {
            watcher.take();
        }
        if let Ok(mut config) = self.config.lock() {
            config.take();
        }
    }
}
