use crate::{
    errors::{AppError, AppResult},
    workspace::WorkspaceManager,
};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Component, Path, PathBuf},
    process::Command,
};

const DEFAULT_IGNORES: &[&str] = &[".git", "node_modules", "target", "build", "dist"];
const MAX_PAGE_SIZE: usize = 500;
const MAX_SEARCH_ENTRIES: usize = 40_000;
const MAX_SEARCH_RESULTS: usize = 2_000;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub git_status: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryPage {
    pub entries: Vec<FileEntry>,
    pub next_offset: Option<usize>,
}

pub fn list_directory(
    workspace: &WorkspaceManager,
    requested: &Path,
    offset: usize,
    limit: usize,
    show_hidden: bool,
    show_generated: bool,
    extra_ignored_directories: &[String],
) -> AppResult<DirectoryPage> {
    let directory = workspace.resolve_existing(requested)?;
    if !directory.is_dir() {
        return Err(AppError::invalid_path(
            "The requested path is not a directory.",
        ));
    }
    let limit = limit.clamp(1, MAX_PAGE_SIZE);
    let entries = fs::read_dir(&directory)
        .map_err(|error| AppError::io("Read directory", &directory, error))?;
    let mut visible = Vec::new();

    for item in entries {
        let item = item.map_err(|error| AppError::io("Read directory entry", &directory, error))?;
        let file_type = item
            .file_type()
            .map_err(|error| AppError::io("Read file type", &item.path(), error))?;
        if file_type.is_symlink() {
            continue;
        }
        let name = item.file_name().to_string_lossy().into_owned();
        if is_hidden_from_explorer(
            &name,
            show_hidden,
            show_generated,
            extra_ignored_directories,
        ) {
            continue;
        }
        let path = item.path();
        let size = item.metadata().map(|meta| meta.len()).unwrap_or(0);
        visible.push(FileEntry {
            name,
            path: path.to_string_lossy().into_owned(),
            is_dir: file_type.is_dir(),
            size,
            git_status: None,
        });
    }

    visible.sort_by(|left, right| {
        right
            .is_dir
            .cmp(&left.is_dir)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.name.cmp(&right.name))
    });
    let total = visible.len();
    let mut page = visible
        .into_iter()
        .skip(offset)
        .take(limit)
        .collect::<Vec<_>>();
    let has_more = offset.saturating_add(page.len()) < total;
    add_git_status(workspace, &directory, &mut page);
    Ok(DirectoryPage {
        next_offset: has_more.then_some(offset + page.len()),
        entries: page,
    })
}

pub fn search_workspace(
    workspace: &WorkspaceManager,
    query: &str,
    requested_limit: usize,
) -> AppResult<Vec<FileEntry>> {
    let root = workspace.root()?;
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(Vec::new());
    }
    let result_limit = requested_limit.clamp(1, MAX_SEARCH_RESULTS);
    let mut pending = vec![(root.clone(), 0usize)];
    let mut results = Vec::new();
    let mut visited = 0usize;

    while let Some((directory, depth)) = pending.pop() {
        if depth > 40 || visited >= MAX_SEARCH_ENTRIES || results.len() >= result_limit {
            break;
        }
        let Ok(items) = fs::read_dir(&directory) else {
            continue;
        };
        for item in items.flatten() {
            visited += 1;
            if visited >= MAX_SEARCH_ENTRIES {
                break;
            }
            let path = item.path();
            let Ok(file_type) = item.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let name = item.file_name().to_string_lossy().into_owned();
            if is_ignored(&name) {
                continue;
            }
            if file_type.is_dir() {
                pending.push((path.clone(), depth + 1));
            }
            if name.to_lowercase().contains(&needle) {
                let size = item.metadata().map(|meta| meta.len()).unwrap_or(0);
                results.push(FileEntry {
                    name,
                    path: path.to_string_lossy().into_owned(),
                    is_dir: file_type.is_dir(),
                    size,
                    git_status: None,
                });
                if results.len() >= result_limit {
                    break;
                }
            }
        }
    }

    results.sort_by_key(|entry| entry.path.to_lowercase());
    Ok(results)
}

pub fn read_file(workspace: &WorkspaceManager, requested: &Path) -> AppResult<String> {
    let path = workspace.resolve_existing(requested)?;
    if !path.is_file() {
        return Err(AppError::invalid_path("The requested path is not a file."));
    }
    fs::read_to_string(&path).map_err(|error| AppError::io("Read file", &path, error))
}

pub fn write_file(
    workspace: &WorkspaceManager,
    requested: &Path,
    content: &str,
    expected_content: Option<&str>,
) -> AppResult<String> {
    let path = if requested.exists() {
        workspace.resolve_existing(requested)?
    } else {
        workspace.resolve_new(requested)?
    };
    if path.is_dir() {
        return Err(AppError::invalid_path(
            "A directory cannot be saved as a file.",
        ));
    }
    if let Some(expected) = expected_content {
        let current = fs::read_to_string(&path)
            .map_err(|error| AppError::io("Check file before save", &path, error))?;
        if current != expected {
            return Err(AppError::new(
                "FILE_CHANGED",
                "The file changed on disk while it was being saved. No changes were written.",
            ));
        }
    }
    fs::write(&path, content).map_err(|error| AppError::io("Write file", &path, error))?;
    Ok(path.to_string_lossy().into_owned())
}

pub fn write_user_selected_file(path: &Path, content: &str) -> AppResult<String> {
    let parent = path
        .parent()
        .ok_or_else(|| AppError::invalid_path("The selected path has no parent directory."))?;
    let canonical_parent = parent
        .canonicalize()
        .map_err(|error| AppError::io("Resolve save destination", parent, error))?;
    let file_name = path
        .file_name()
        .ok_or_else(|| AppError::invalid_path("The selected path has no file name."))?;
    let destination = canonical_parent.join(file_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&destination)
        .map_err(|error| AppError::io("Save file", &destination, error))?;
    file.write_all(content.as_bytes())
        .map_err(|error| AppError::io("Save file", &destination, error))?;
    Ok(destination.to_string_lossy().into_owned())
}

pub fn create_entry(
    workspace: &WorkspaceManager,
    parent: &Path,
    name: &str,
    is_directory: bool,
) -> AppResult<String> {
    validate_leaf_name(name)?;
    let parent = workspace.resolve_existing(parent)?;
    if !parent.is_dir() {
        return Err(AppError::invalid_path(
            "The selected parent is not a directory.",
        ));
    }
    let destination = parent.join(name);
    if is_directory {
        fs::create_dir(&destination)
            .map_err(|error| AppError::io("Create directory", &destination, error))?;
    } else {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)
            .map_err(|error| AppError::io("Create file", &destination, error))?;
    }
    Ok(destination.to_string_lossy().into_owned())
}

pub fn rename_entry(
    workspace: &WorkspaceManager,
    requested: &Path,
    new_name: &str,
) -> AppResult<String> {
    validate_leaf_name(new_name)?;
    let old_path = workspace.resolve_existing(requested)?;
    let parent = old_path
        .parent()
        .ok_or_else(|| AppError::invalid_path("The workspace root cannot be renamed."))?;
    let root = workspace.root()?;
    if old_path == root {
        return Err(AppError::invalid_path(
            "The workspace root cannot be renamed.",
        ));
    }
    let destination = parent.join(new_name);
    if destination.exists() {
        return Err(AppError::new(
            "ALREADY_EXISTS",
            "A file or directory with that name already exists.",
        ));
    }
    fs::rename(&old_path, &destination)
        .map_err(|error| AppError::io("Rename entry", &old_path, error))?;
    Ok(destination.to_string_lossy().into_owned())
}

pub fn delete_entry(workspace: &WorkspaceManager, requested: &Path) -> AppResult<()> {
    let path = workspace.resolve_existing(requested)?;
    if path == workspace.root()? {
        return Err(AppError::invalid_path(
            "The open workspace root cannot be deleted.",
        ));
    }
    if path.is_dir() {
        fs::remove_dir_all(&path).map_err(|error| AppError::io("Delete directory", &path, error))
    } else {
        fs::remove_file(&path).map_err(|error| AppError::io("Delete file", &path, error))
    }
}

pub fn duplicate_file(workspace: &WorkspaceManager, requested: &Path) -> AppResult<String> {
    let source = workspace.resolve_existing(requested)?;
    if !source.is_file() {
        return Err(AppError::invalid_path("Only files can be duplicated."));
    }
    let parent = source
        .parent()
        .ok_or_else(|| AppError::invalid_path("The selected file has no parent directory."))?;
    let stem = source
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or_else(|| AppError::invalid_path("The selected filename is not valid UTF-8."))?;
    let extension = source.extension().and_then(|value| value.to_str());
    for index in 1..=10_000 {
        let mut name = format!("{stem} copy");
        if index > 1 {
            name.push_str(&format!(" {index}"));
        }
        if let Some(extension) = extension {
            name.push('.');
            name.push_str(extension);
        }
        let destination = parent.join(name);
        if !destination.exists() {
            fs::copy(&source, &destination)
                .map_err(|error| AppError::io("Duplicate file", &destination, error))?;
            return Ok(destination.to_string_lossy().into_owned());
        }
    }
    Err(AppError::new(
        "DUPLICATE_LIMIT",
        "Could not find an unused duplicate filename.",
    ))
}

pub fn copy_entry(
    workspace: &WorkspaceManager,
    requested: &Path,
    requested_parent: &Path,
) -> AppResult<String> {
    let source = workspace.resolve_existing(requested)?;
    let parent = workspace.resolve_existing(requested_parent)?;
    if !parent.is_dir() {
        return Err(AppError::invalid_path(
            "The destination must be a directory.",
        ));
    }
    let name = source
        .file_name()
        .ok_or_else(|| AppError::invalid_path("The selected entry has no filename."))?;
    let destination = parent.join(name);
    if destination.exists() {
        return Err(AppError::new(
            "ALREADY_EXISTS",
            "An entry with that name already exists in the destination folder.",
        ));
    }
    copy_tree(&source, &destination)?;
    Ok(destination.to_string_lossy().into_owned())
}

fn copy_tree(source: &Path, destination: &Path) -> AppResult<()> {
    let metadata = fs::symlink_metadata(source)
        .map_err(|error| AppError::io("Read copy source", source, error))?;
    if metadata.file_type().is_symlink() {
        return Err(AppError::invalid_path(
            "Symbolic links cannot be copied from the explorer.",
        ));
    }
    if metadata.is_dir() {
        fs::create_dir(destination)
            .map_err(|error| AppError::io("Create copied directory", destination, error))?;
        for item in fs::read_dir(source)
            .map_err(|error| AppError::io("Read copy source directory", source, error))?
        {
            let item =
                item.map_err(|error| AppError::io("Read copy source entry", source, error))?;
            if is_ignored(&item.file_name().to_string_lossy()) {
                continue;
            }
            copy_tree(&item.path(), &destination.join(item.file_name()))?;
        }
    } else if metadata.is_file() {
        fs::copy(source, destination)
            .map_err(|error| AppError::io("Copy file", destination, error))?;
    } else {
        return Err(AppError::invalid_path(
            "Only regular files and folders can be copied.",
        ));
    }
    Ok(())
}

pub fn move_entry(
    workspace: &WorkspaceManager,
    requested: &Path,
    requested_parent: &Path,
) -> AppResult<String> {
    let source = workspace.resolve_existing(requested)?;
    let parent = workspace.resolve_existing(requested_parent)?;
    if !parent.is_dir() {
        return Err(AppError::invalid_path(
            "The destination must be a directory.",
        ));
    }
    if source == workspace.root()? {
        return Err(AppError::invalid_path(
            "The workspace root cannot be moved.",
        ));
    }
    if source.is_dir() && parent.starts_with(&source) {
        return Err(AppError::invalid_path(
            "A folder cannot be moved inside itself.",
        ));
    }
    if source.parent() == Some(parent.as_path()) {
        return Ok(source.to_string_lossy().into_owned());
    }
    let name = source
        .file_name()
        .ok_or_else(|| AppError::invalid_path("The selected entry has no filename."))?;
    let destination = parent.join(name);
    if destination.exists() {
        return Err(AppError::new(
            "ALREADY_EXISTS",
            "An entry with that name already exists in the destination folder.",
        ));
    }
    fs::rename(&source, &destination)
        .map_err(|error| AppError::io("Move entry", &source, error))?;
    Ok(destination.to_string_lossy().into_owned())
}

pub fn reveal_in_file_manager(workspace: &WorkspaceManager, requested: &Path) -> AppResult<()> {
    let path = workspace.resolve_existing(requested)?;
    #[cfg(target_os = "linux")]
    let result = Command::new("xdg-open")
        .arg(if path.is_dir() {
            &path
        } else {
            path.parent().unwrap_or(&path)
        })
        .spawn();
    #[cfg(target_os = "macos")]
    let result = if path.is_dir() {
        Command::new("open").arg(path).spawn()
    } else {
        Command::new("open").arg("-R").arg(path).spawn()
    };
    #[cfg(target_os = "windows")]
    let result = if path.is_dir() {
        Command::new("explorer").arg(path).spawn()
    } else {
        Command::new("explorer")
            .arg(format!("/select,{}", path.to_string_lossy()))
            .spawn()
    };
    result
        .map(|_| ())
        .map_err(|error| AppError::new("FILE_MANAGER", error.to_string()))
}

fn add_git_status(workspace: &WorkspaceManager, directory: &Path, entries: &mut [FileEntry]) {
    if entries.is_empty() {
        return;
    }
    let Ok(root) = workspace.root() else {
        return;
    };
    let Ok(relative_directory) = directory.strip_prefix(&root) else {
        return;
    };
    let mut command = Command::new("git");
    command.arg("-C").arg(&root).args([
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--",
    ]);
    for entry in entries.iter() {
        let Ok(relative) = Path::new(&entry.path).strip_prefix(&root) else {
            continue;
        };
        command.arg(relative);
    }
    let Ok(output) = command.output() else {
        return;
    };
    if !output.status.success() {
        return;
    }
    let mut statuses = HashMap::<String, &'static str>::new();
    for record in output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|record| record.len() > 3)
    {
        let state = String::from_utf8_lossy(&record[..2]);
        let mut path_bytes = &record[3..];
        if state.contains('R') || state.contains('C') {
            path_bytes = output
                .stdout
                .split(|byte| *byte == 0)
                .find(|candidate| *candidate == path_bytes)
                .unwrap_or(path_bytes);
        }
        let Ok(mut path) = std::str::from_utf8(path_bytes) else {
            continue;
        };
        if let Some(stripped) = path.strip_prefix("./") {
            path = stripped;
        }
        let relative = if relative_directory.as_os_str().is_empty() {
            PathBuf::from(path)
        } else {
            let prefix = relative_directory.to_string_lossy().to_string()
                + std::path::MAIN_SEPARATOR.to_string().as_str();
            let Some(stripped) = path.strip_prefix(&prefix) else {
                continue;
            };
            PathBuf::from(stripped)
        };
        let Some(name) = relative.components().next().and_then(|part| match part {
            Component::Normal(value) => value.to_str(),
            _ => None,
        }) else {
            continue;
        };
        let status = if state.contains('?') || state.contains('A') {
            "added"
        } else if state.contains('D') {
            "deleted"
        } else if state.contains('M') || state.contains('R') || state.contains('C') {
            "modified"
        } else {
            continue;
        };
        statuses
            .entry(name.to_owned())
            .and_modify(|current| {
                if status == "added" || (*current != "added" && status == "deleted") {
                    *current = status;
                }
            })
            .or_insert(status);
    }
    for entry in entries {
        entry.git_status = statuses.get(&entry.name).map(|status| (*status).to_owned());
    }
}

pub fn is_ignored(name: &str) -> bool {
    DEFAULT_IGNORES.contains(&name)
}

pub fn is_always_ignored(name: &str) -> bool {
    name == ".git"
}

pub fn is_generated_directory(name: &str) -> bool {
    DEFAULT_IGNORES[1..].contains(&name)
}

fn is_hidden_from_explorer(
    name: &str,
    show_hidden: bool,
    show_generated: bool,
    extra_ignored_directories: &[String],
) -> bool {
    is_always_ignored(name)
        || (!show_hidden && name.starts_with('.'))
        || (!show_generated && is_generated_directory(name))
        || extra_ignored_directories
            .iter()
            .any(|ignored| ignored.trim() == name)
}

fn validate_leaf_name(name: &str) -> AppResult<()> {
    if name.trim().is_empty()
        || name == "."
        || name == ".."
        || Path::new(name)
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(AppError::invalid_path(
            "Use a single file or directory name without path separators.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn paginates_directories_and_ignores_build_outputs() {
        let root = tempdir().unwrap();
        fs::create_dir(root.path().join("target")).unwrap();
        for number in 0..4 {
            fs::write(root.path().join(format!("file-{number}.txt")), "x").unwrap();
        }
        let workspace = WorkspaceManager::default();
        workspace.open(root.path()).unwrap();

        let first = list_directory(&workspace, root.path(), 0, 2, false, false, &[]).unwrap();
        assert_eq!(first.entries.len(), 2);
        assert!(first.next_offset.is_some());
        let second = list_directory(
            &workspace,
            root.path(),
            first.next_offset.unwrap(),
            2,
            false,
            false,
            &[],
        )
        .unwrap();
        assert_eq!(second.entries.len(), 2);
        assert!(second.next_offset.is_none());
        assert!(first.entries.iter().all(|entry| !entry.name.eq("target")));
    }

    #[test]
    fn explorer_visibility_settings_include_hidden_and_generated_entries() {
        let root = tempdir().unwrap();
        fs::write(root.path().join(".gitignore"), "target/\n").unwrap();
        fs::write(root.path().join(".env"), "APP=1\n").unwrap();
        fs::create_dir(root.path().join(".github")).unwrap();
        fs::create_dir(root.path().join("node_modules")).unwrap();
        fs::create_dir(root.path().join("vendor-cache")).unwrap();
        let workspace = WorkspaceManager::default();
        workspace.open(root.path()).unwrap();

        let defaults = list_directory(&workspace, root.path(), 0, 50, false, false, &[]).unwrap();
        let default_names = defaults
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>();
        assert!(!default_names.contains(&".gitignore"));
        assert!(!default_names.contains(&"node_modules"));

        let visible = list_directory(
            &workspace,
            root.path(),
            0,
            50,
            true,
            true,
            &["vendor-cache".to_owned()],
        )
        .unwrap();
        let visible_names = visible
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>();
        assert!(visible_names.contains(&".gitignore"));
        assert!(visible_names.contains(&".env"));
        assert!(visible_names.contains(&".github"));
        assert!(visible_names.contains(&"node_modules"));
        assert!(!visible_names.contains(&"vendor-cache"));
        assert!(!visible_names.contains(&".git"));
    }

    #[test]
    fn directory_pages_follow_a_stable_global_order() {
        let root = tempdir().unwrap();
        fs::create_dir(root.path().join("z-folder")).unwrap();
        fs::create_dir(root.path().join("a-folder")).unwrap();
        for name in ["z-file.rs", "a-file.rs", "M-file.rs"] {
            fs::write(root.path().join(name), "").unwrap();
        }
        let workspace = WorkspaceManager::default();
        workspace.open(root.path()).unwrap();

        let first = list_directory(&workspace, root.path(), 0, 2, true, true, &[]).unwrap();
        let second = list_directory(
            &workspace,
            root.path(),
            first.next_offset.unwrap(),
            2,
            true,
            true,
            &[],
        )
        .unwrap();
        let third = list_directory(
            &workspace,
            root.path(),
            second.next_offset.unwrap(),
            2,
            true,
            true,
            &[],
        )
        .unwrap();
        let names = first
            .entries
            .into_iter()
            .chain(second.entries)
            .chain(third.entries)
            .map(|entry| entry.name)
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            [
                "a-folder",
                "z-folder",
                "a-file.rs",
                "M-file.rs",
                "z-file.rs"
            ]
        );
        assert!(third.next_offset.is_none());
    }

    #[test]
    fn supports_file_names_with_spaces_and_confirms_create_delete_paths() {
        let root = tempdir().unwrap();
        let workspace = WorkspaceManager::default();
        workspace.open(root.path()).unwrap();
        let path = create_entry(&workspace, root.path(), "hello world.cpp", false).unwrap();
        write_file(&workspace, Path::new(&path), "int main() {}\n", None).unwrap();
        assert_eq!(
            read_file(&workspace, Path::new(&path)).unwrap(),
            "int main() {}\n"
        );
        delete_entry(&workspace, Path::new(&path)).unwrap();
        assert!(!PathBuf::from(path).exists());
    }

    #[test]
    fn conditional_save_does_not_overwrite_external_changes() {
        let root = tempdir().unwrap();
        let workspace = WorkspaceManager::default();
        workspace.open(root.path()).unwrap();
        let path = create_entry(&workspace, root.path(), "main.rs", false).unwrap();
        write_file(&workspace, Path::new(&path), "fn main() {}\n", None).unwrap();
        fs::write(&path, "fn main() { println!(\"external\"); }\n").unwrap();

        let result = write_file(
            &workspace,
            Path::new(&path),
            "fn main() { println!(\"editor\"); }\n",
            Some("fn main() {}\n"),
        );
        assert_eq!(result.unwrap_err().code, "FILE_CHANGED");
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "fn main() { println!(\"external\"); }\n"
        );
    }

    #[test]
    fn does_not_follow_symlinks_outside_the_workspace() {
        let root = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let secret = outside.path().join("secret.txt");
        fs::write(&secret, "no").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&secret, root.path().join("link.txt")).unwrap();
        let workspace = WorkspaceManager::default();
        workspace.open(root.path()).unwrap();
        #[cfg(unix)]
        assert!(read_file(&workspace, Path::new("link.txt")).is_err());
    }
}
