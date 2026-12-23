use serde::Serialize;
use std::{io, path::Path};

#[derive(Debug, Serialize, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[error("{message}")]
pub struct AppError {
    pub code: String,
    pub message: String,
}

impl AppError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn io(action: &str, path: &Path, error: io::Error) -> Self {
        Self::new("IO_ERROR", format!("{action} {}: {error}", path.display()))
    }

    pub fn invalid_path(message: impl Into<String>) -> Self {
        Self::new("INVALID_PATH", message)
    }

    pub fn no_workspace() -> Self {
        Self::new(
            "NO_WORKSPACE",
            "Open a project folder before using this operation.",
        )
    }
}

pub type AppResult<T> = Result<T, AppError>;
