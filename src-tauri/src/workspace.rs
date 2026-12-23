use crate::errors::{AppError, AppResult};
use serde::Serialize;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::RwLock,
};

#[derive(Default)]
pub struct WorkspaceManager {
    root: RwLock<Option<PathBuf>>,
    approved_external_files: RwLock<HashSet<PathBuf>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceInfo {
    pub root: String,
    pub name: String,
    pub git_branch: Option<String>,
}

impl WorkspaceManager {
    pub fn open(&self, requested: &Path) -> AppResult<WorkspaceInfo> {
        let root = requested
            .canonicalize()
            .map_err(|error| AppError::io("Open workspace", requested, error))?;
        if !root.is_dir() {
            return Err(AppError::invalid_path(
                "The selected workspace path is not a directory.",
            ));
        }

        *self
            .root
            .write()
            .map_err(|_| AppError::new("STATE_ERROR", "Workspace state is unavailable."))? =
            Some(root.clone());

        Ok(workspace_info(&root))
    }

    pub fn root(&self) -> AppResult<PathBuf> {
        self.root
            .read()
            .map_err(|_| AppError::new("STATE_ERROR", "Workspace state is unavailable."))?
            .clone()
            .ok_or_else(AppError::no_workspace)
    }

    pub fn current_info(&self) -> AppResult<Option<WorkspaceInfo>> {
        let root = self
            .root
            .read()
            .map_err(|_| AppError::new("STATE_ERROR", "Workspace state is unavailable."))?
            .clone();
        Ok(root.map(|path| workspace_info(&path)))
    }

    pub fn resolve_existing(&self, requested: &Path) -> AppResult<PathBuf> {
        let root = self.root()?;
        let candidate = if requested.is_absolute() {
            requested.to_path_buf()
        } else {
            root.join(requested)
        };
        let canonical = candidate
            .canonicalize()
            .map_err(|error| AppError::io("Resolve path", &candidate, error))?;

        if canonical.starts_with(&root) {
            return Ok(canonical);
        }

        let approved = self
            .approved_external_files
            .read()
            .map_err(|_| AppError::new("STATE_ERROR", "File access state is unavailable."))?;
        if approved.contains(&canonical) && canonical.is_file() {
            return Ok(canonical);
        }

        Err(AppError::invalid_path(
            "This path is outside the open workspace.",
        ))
    }

    pub fn resolve_new(&self, requested: &Path) -> AppResult<PathBuf> {
        let root = self.root()?;
        let candidate = if requested.is_absolute() {
            requested.to_path_buf()
        } else {
            root.join(requested)
        };
        let parent = candidate
            .parent()
            .ok_or_else(|| AppError::invalid_path("The path has no parent directory."))?;
        let canonical_parent = parent
            .canonicalize()
            .map_err(|error| AppError::io("Resolve parent directory", parent, error))?;
        if !canonical_parent.starts_with(&root) {
            return Err(AppError::invalid_path(
                "New files must stay inside the open workspace.",
            ));
        }
        let name = candidate
            .file_name()
            .ok_or_else(|| AppError::invalid_path("The path has no file name."))?;
        let destination = canonical_parent.join(name);
        if destination.exists() {
            let resolved = destination
                .canonicalize()
                .map_err(|error| AppError::io("Resolve path", &destination, error))?;
            if !resolved.starts_with(&root) {
                return Err(AppError::invalid_path(
                    "The destination resolves outside the open workspace.",
                ));
            }
            return Ok(resolved);
        }
        Ok(destination)
    }

    pub fn approve_external_file(&self, path: &Path) -> AppResult<PathBuf> {
        let canonical = path
            .canonicalize()
            .map_err(|error| AppError::io("Approve file", path, error))?;
        if !canonical.is_file() {
            return Err(AppError::invalid_path(
                "The selected destination is not a regular file.",
            ));
        }
        self.approved_external_files
            .write()
            .map_err(|_| AppError::new("STATE_ERROR", "File access state is unavailable."))?
            .insert(canonical.clone());
        Ok(canonical)
    }
}

pub fn canonical_directory(requested: &Path) -> AppResult<PathBuf> {
    let path = requested
        .canonicalize()
        .map_err(|error| AppError::io("Resolve directory", requested, error))?;
    if !path.is_dir() {
        return Err(AppError::invalid_path(
            "The selected working directory is not a directory.",
        ));
    }
    Ok(path)
}

pub fn workspace_info(root: &Path) -> WorkspaceInfo {
    let name = root
        .file_name()
        .and_then(|part| part.to_str())
        .unwrap_or_else(|| root.to_str().unwrap_or("Workspace"))
        .to_string();
    WorkspaceInfo {
        root: root.to_string_lossy().into_owned(),
        name,
        git_branch: read_git_branch(root),
    }
}

fn read_git_branch(root: &Path) -> Option<String> {
    let git_entry = root.join(".git");
    let git_dir = if git_entry.is_dir() {
        git_entry
    } else {
        let contents = fs::read_to_string(&git_entry).ok()?;
        let target = contents.trim().strip_prefix("gitdir: ")?;
        let target = PathBuf::from(target);
        if target.is_absolute() {
            target
        } else {
            root.join(target)
        }
    };
    let head = fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let value = head.trim();
    if let Some(reference) = value.strip_prefix("ref: ") {
        if fs::read_to_string(git_dir.join(reference)).is_ok() {
            return Some(
                reference
                    .strip_prefix("refs/heads/")
                    .unwrap_or(reference)
                    .to_owned(),
            );
        }
        let packed_refs = fs::read_to_string(git_dir.join("packed-refs")).ok()?;
        let packed = packed_refs.lines().find_map(|line| {
            let mut parts = line.split_whitespace();
            let _hash = parts.next()?;
            let name = parts.next()?;
            (name == reference).then_some(name)
        })?;
        return Some(
            packed
                .strip_prefix("refs/heads/")
                .unwrap_or(packed)
                .to_owned(),
        );
    }
    if value.len() >= 8 {
        Some(value[..8].to_owned())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn only_resolves_files_inside_open_workspace() {
        let workspace_dir = tempdir().unwrap();
        let outside_dir = tempdir().unwrap();
        let file = workspace_dir.path().join("source file.cpp");
        fs::write(&file, "int main() {}").unwrap();
        let outside = outside_dir.path().join("outside.txt");
        fs::write(&outside, "secret").unwrap();

        let manager = WorkspaceManager::default();
        manager.open(workspace_dir.path()).unwrap();
        assert_eq!(
            manager
                .resolve_existing(Path::new("source file.cpp"))
                .unwrap(),
            file.canonicalize().unwrap()
        );
        assert!(manager.resolve_existing(&outside).is_err());
    }

    #[test]
    fn rejects_parent_traversal_for_new_files() {
        let workspace_dir = tempdir().unwrap();
        let manager = WorkspaceManager::default();
        manager.open(workspace_dir.path()).unwrap();
        assert!(manager.resolve_new(Path::new("../outside.txt")).is_err());
    }

    #[test]
    fn reports_git_branch_from_head_file() {
        let workspace_dir = tempdir().unwrap();
        let git_dir = workspace_dir.path().join(".git");
        fs::create_dir_all(git_dir.join("refs/heads/feature")).unwrap();
        fs::write(git_dir.join("HEAD"), "ref: refs/heads/feature/editor\n").unwrap();
        fs::write(
            git_dir.join("refs/heads/feature/editor"),
            "0123456789abcdef\n",
        )
        .unwrap();
        assert_eq!(
            workspace_info(workspace_dir.path()).git_branch.as_deref(),
            Some("feature/editor")
        );
    }
}
