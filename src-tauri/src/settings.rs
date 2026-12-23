use crate::errors::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Manager};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandTemplate {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomRun {
    pub name: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    pub build: Option<CommandTemplate>,
    pub run: CommandTemplate,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_font_size")]
    pub font_size: u8,
    #[serde(default = "default_explorer_width")]
    pub explorer_width: u16,
    #[serde(default = "default_agent_width")]
    pub agent_width: u16,
    #[serde(default = "default_bottom_height")]
    pub bottom_height: u16,
    #[serde(default)]
    pub custom_runs: Vec<CustomRun>,
    #[serde(default)]
    pub extra_ignored_directories: Vec<String>,
    #[serde(default)]
    pub show_hidden_files: bool,
    #[serde(default)]
    pub show_generated_directories: bool,
    #[serde(default)]
    pub custom_commands: HashMap<String, String>,
    #[serde(default = "default_lsp_idle_seconds")]
    pub lsp_idle_seconds: u16,
}

fn default_theme() -> String {
    "dark".into()
}

fn default_font_size() -> u8 {
    14
}

fn default_explorer_width() -> u16 {
    250
}

fn default_agent_width() -> u16 {
    400
}

fn default_bottom_height() -> u16 {
    240
}

fn default_lsp_idle_seconds() -> u16 {
    600
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            font_size: default_font_size(),
            explorer_width: default_explorer_width(),
            agent_width: default_agent_width(),
            bottom_height: default_bottom_height(),
            custom_runs: Vec::new(),
            extra_ignored_directories: Vec::new(),
            show_hidden_files: false,
            show_generated_directories: false,
            custom_commands: HashMap::new(),
            lsp_idle_seconds: default_lsp_idle_seconds(),
        }
    }
}

impl Settings {
    pub fn validate(&self) -> AppResult<()> {
        if self.theme != "dark" && self.theme != "light" {
            return Err(AppError::new(
                "INVALID_SETTINGS",
                "Theme must be either 'dark' or 'light'.",
            ));
        }
        if !(9..=32).contains(&self.font_size) {
            return Err(AppError::new(
                "INVALID_SETTINGS",
                "Editor font size must be between 9 and 32 pixels.",
            ));
        }
        if !(160..=480).contains(&self.explorer_width)
            || !(280..=720).contains(&self.agent_width)
            || !(120..=720).contains(&self.bottom_height)
            || !(60..=3600).contains(&self.lsp_idle_seconds)
        {
            return Err(AppError::new(
                "INVALID_SETTINGS",
                "A panel size is outside the supported range.",
            ));
        }
        for custom in &self.custom_runs {
            if custom.name.trim().is_empty()
                || custom.run.program.trim().is_empty()
                || custom
                    .build
                    .as_ref()
                    .is_some_and(|build| build.program.trim().is_empty())
            {
                return Err(AppError::new(
                    "INVALID_SETTINGS",
                    "Custom run entries need a name and a program.",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct SettingsStore {
    write_lock: Mutex<()>,
}

impl SettingsStore {
    pub fn read(&self, app: &AppHandle) -> AppResult<Settings> {
        let path = settings_path(app)?;
        let content = match fs::read_to_string(&path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Settings::default());
            }
            Err(error) => return Err(AppError::io("Read settings", &path, error)),
        };
        let settings: Settings = serde_json::from_str(&content)
            .map_err(|error| AppError::new("INVALID_SETTINGS", error.to_string()))?;
        settings.validate()?;
        Ok(settings)
    }

    pub fn write(&self, app: &AppHandle, settings: Settings) -> AppResult<Settings> {
        settings.validate()?;
        let _guard = self
            .write_lock
            .lock()
            .map_err(|_| AppError::new("STATE_ERROR", "Settings store is unavailable."))?;
        let path = settings_path(app)?;
        let parent = path
            .parent()
            .ok_or_else(|| AppError::new("SETTINGS_PATH", "Settings directory is unavailable."))?;
        fs::create_dir_all(parent)
            .map_err(|error| AppError::io("Create settings directory", parent, error))?;
        let serialized = serde_json::to_vec_pretty(&settings)
            .map_err(|error| AppError::new("SETTINGS_ERROR", error.to_string()))?;
        fs::write(&path, serialized)
            .map_err(|error| AppError::io("Write settings", &path, error))?;
        Ok(settings)
    }
}

fn settings_path(app: &AppHandle) -> AppResult<PathBuf> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|error| AppError::new("SETTINGS_PATH", error.to_string()))?;
    Ok(dir.join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_font_size_and_empty_custom_programs() {
        let invalid_font = Settings {
            font_size: 4,
            ..Settings::default()
        };
        assert!(invalid_font.validate().is_err());

        let invalid_command = Settings {
            custom_runs: vec![CustomRun {
                name: "Tool".into(),
                extensions: vec![".toy".into()],
                build: None,
                run: CommandTemplate {
                    program: " ".into(),
                    args: vec![],
                },
            }],
            ..Settings::default()
        };
        assert!(invalid_command.validate().is_err());
    }
}
