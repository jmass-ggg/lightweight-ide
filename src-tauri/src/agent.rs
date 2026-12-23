use crate::errors::{AppError, AppResult};
use portable_pty::CommandBuilder;
use serde::{Deserialize, Serialize};
use std::{path::Path, str::FromStr};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    Claude,
    Codex,
    Gemini,
}

impl AgentKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Gemini => "gemini",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "OpenAI Codex",
            Self::Gemini => "Gemini CLI",
        }
    }

    pub fn installation_hint(self) -> &'static str {
        match self {
            Self::Claude => "Install Claude Code and ensure `claude` is on PATH.",
            Self::Codex => "Install OpenAI Codex CLI and ensure `codex` is on PATH.",
            Self::Gemini => "Install Gemini CLI and ensure `gemini` is on PATH.",
        }
    }
}

impl FromStr for AgentKind {
    type Err = AppError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "claude" => Ok(Self::Claude),
            "codex" => Ok(Self::Codex),
            "gemini" => Ok(Self::Gemini),
            _ => Err(AppError::new(
                "UNKNOWN_AGENT",
                "Choose Claude Code, OpenAI Codex, or Gemini CLI.",
            )),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAvailability {
    pub id: String,
    pub label: String,
    pub installed: bool,
    pub command_path: Option<String>,
    pub installation_hint: String,
}

#[derive(Default)]
pub struct AgentCatalog;

impl AgentCatalog {
    pub fn list(&self) -> Vec<AgentAvailability> {
        [AgentKind::Claude, AgentKind::Codex, AgentKind::Gemini]
            .into_iter()
            .map(|kind| {
                let command = which::which(kind.id()).ok();
                AgentAvailability {
                    id: kind.id().to_owned(),
                    label: kind.label().to_owned(),
                    installed: command.is_some(),
                    command_path: command.map(|path| path.to_string_lossy().into_owned()),
                    installation_hint: kind.installation_hint().to_owned(),
                }
            })
            .collect()
    }

    pub fn command(&self, kind: AgentKind, cwd: &Path) -> AppResult<CommandBuilder> {
        let program = which::which(kind.id()).map_err(|_| {
            AppError::new(
                "AGENT_NOT_INSTALLED",
                format!(
                    "{} is not installed. {}",
                    kind.label(),
                    kind.installation_hint()
                ),
            )
        })?;
        let mut command = CommandBuilder::new(program);
        command.cwd(cwd);
        Ok(command)
    }
}

pub fn default_shell() -> AppResult<(String, Vec<String>)> {
    #[cfg(windows)]
    {
        let shell = std::env::var_os("COMSPEC")
            .map(std::path::PathBuf::from)
            .or_else(|| which::which("powershell.exe").ok())
            .or_else(|| which::which("cmd.exe").ok())
            .ok_or_else(|| AppError::new("SHELL_NOT_FOUND", "No system shell was found."))?;
        return Ok((shell.to_string_lossy().into_owned(), Vec::new()));
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var_os("SHELL")
            .map(std::path::PathBuf::from)
            .filter(|path| path.is_file())
            .or_else(|| which::which("bash").ok())
            .or_else(|| which::which("sh").ok())
            .ok_or_else(|| AppError::new("SHELL_NOT_FOUND", "No system shell was found."))?;
        Ok((shell.to_string_lossy().into_owned(), Vec::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unknown_agent_names() {
        assert!("shell; rm -rf /".parse::<AgentKind>().is_err());
        assert_eq!("codex".parse::<AgentKind>().unwrap(), AgentKind::Codex);
    }

    #[test]
    fn returns_a_nonempty_default_shell() {
        let (program, _) = default_shell().unwrap();
        assert!(!program.is_empty());
    }
}
