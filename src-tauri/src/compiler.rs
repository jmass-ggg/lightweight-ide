use crate::{
    errors::{AppError, AppResult},
    settings::{CommandTemplate, CustomRun, Settings},
    workspace::WorkspaceManager,
};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

#[derive(Clone, Debug)]
pub struct CommandSpec {
    pub label: String,
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Debug)]
pub struct RunPlan {
    pub working_directory: PathBuf,
    pub commands: Vec<CommandSpec>,
    _temporary_directory: TempDir,
}

pub fn build_plan(
    workspace: &WorkspaceManager,
    requested_file: &Path,
    settings: &Settings,
) -> AppResult<RunPlan> {
    settings.validate()?;
    let file = workspace.resolve_existing(requested_file)?;
    if !file.is_file() {
        return Err(AppError::invalid_path(
            "The active path is not a source file.",
        ));
    }
    let root = workspace.root()?;
    let extension = file
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let temporary_directory = tempfile::Builder::new()
        .prefix("lumen-run-")
        .tempdir()
        .map_err(|error| AppError::new("TEMP_DIRECTORY", error.to_string()))?;
    let output = temporary_directory.path().join(executable_name(
        file.file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("program"),
    ));
    let file_arg = file.to_string_lossy().into_owned();
    let root_arg = root.to_string_lossy().into_owned();
    let output_arg = output.to_string_lossy().into_owned();

    let commands = if let Some(custom) = settings
        .custom_runs
        .iter()
        .find(|custom| custom_matches(custom, &extension))
    {
        custom_commands(custom, &file_arg, &root_arg, &output_arg)?
    } else {
        built_in_commands(
            &file,
            &extension,
            &file_arg,
            &output,
            temporary_directory.path(),
        )?
    };

    Ok(RunPlan {
        working_directory: root,
        commands,
        _temporary_directory: temporary_directory,
    })
}

fn built_in_commands(
    file: &Path,
    extension: &str,
    file_arg: &str,
    output: &Path,
    temporary_directory: &Path,
) -> AppResult<Vec<CommandSpec>> {
    let output_arg = output.to_string_lossy().into_owned();
    match extension {
        "c" => {
            let compiler = resolve_tool(&["gcc", "clang"], "C compiler (GCC or Clang)")?;
            Ok(vec![
                CommandSpec {
                    label: "Build".into(),
                    program: compiler,
                    args: vec![
                        "-std=c17".into(),
                        file_arg.to_owned(),
                        "-o".into(),
                        output_arg.clone(),
                    ],
                },
                execute_spec(output_arg),
            ])
        }
        "cc" | "cpp" | "cxx" | "c++" => {
            let compiler = resolve_tool(&["g++", "clang++"], "C++ compiler (G++ or Clang++)")?;
            Ok(vec![
                CommandSpec {
                    label: "Build".into(),
                    program: compiler,
                    args: vec![
                        "-std=c++20".into(),
                        file_arg.to_owned(),
                        "-o".into(),
                        output_arg.clone(),
                    ],
                },
                execute_spec(output_arg),
            ])
        }
        "rs" => {
            let compiler = resolve_tool(&["rustc"], "Rust compiler (rustc)")?;
            Ok(vec![
                CommandSpec {
                    label: "Build".into(),
                    program: compiler,
                    args: vec![file_arg.to_owned(), "-o".into(), output_arg.clone()],
                },
                execute_spec(output_arg),
            ])
        }
        "py" => {
            let interpreter = resolve_tool(&["python3", "python"], "Python interpreter")?;
            Ok(vec![CommandSpec {
                label: "Run".into(),
                program: interpreter,
                args: vec![file_arg.to_owned()],
            }])
        }
        "js" | "mjs" | "cjs" => {
            let interpreter = resolve_tool(&["node"], "Node.js")?;
            Ok(vec![CommandSpec {
                label: "Run".into(),
                program: interpreter,
                args: vec![file_arg.to_owned()],
            }])
        }
        "java" => {
            let compiler = resolve_tool(&["javac"], "Java compiler (javac)")?;
            let runtime = resolve_tool(&["java"], "Java runtime")?;
            let class_name = file
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or_else(|| AppError::invalid_path("Java source name is not valid UTF-8."))?;
            Ok(vec![
                CommandSpec {
                    label: "Build".into(),
                    program: compiler,
                    args: vec![
                        "-d".into(),
                        temporary_directory.to_string_lossy().into_owned(),
                        file_arg.to_owned(),
                    ],
                },
                CommandSpec {
                    label: "Run".into(),
                    program: runtime,
                    args: vec![
                        "-cp".into(),
                        temporary_directory.to_string_lossy().into_owned(),
                        class_name.to_owned(),
                    ],
                },
            ])
        }
        "go" => {
            let runtime = resolve_tool(&["go"], "Go toolchain")?;
            Ok(vec![CommandSpec {
                label: "Build + run".into(),
                program: runtime,
                args: vec!["run".into(), file_arg.to_owned()],
            }])
        }
        _ => Err(AppError::new(
            "UNSUPPORTED_LANGUAGE",
            format!(
                "No built-in run command is configured for .{extension} files. Add a custom run entry in settings.json."
            ),
        )),
    }
}

fn custom_commands(
    custom: &CustomRun,
    file: &str,
    workspace: &str,
    output: &str,
) -> AppResult<Vec<CommandSpec>> {
    let mut commands = Vec::with_capacity(2);
    if let Some(build) = &custom.build {
        commands.push(template_spec("Build", build, file, workspace, output)?);
    }
    commands.push(template_spec("Run", &custom.run, file, workspace, output)?);
    Ok(commands)
}

fn template_spec(
    label: &str,
    template: &CommandTemplate,
    file: &str,
    workspace: &str,
    output: &str,
) -> AppResult<CommandSpec> {
    if template.program.trim().is_empty() {
        return Err(AppError::new(
            "INVALID_SETTINGS",
            "A configured command is missing its executable.",
        ));
    }
    Ok(CommandSpec {
        label: label.to_owned(),
        program: template.program.clone(),
        args: template
            .args
            .iter()
            .map(|argument| {
                argument
                    .replace("{file}", file)
                    .replace("{workspace}", workspace)
                    .replace("{output}", output)
            })
            .collect(),
    })
}

fn execute_spec(output: String) -> CommandSpec {
    #[cfg(windows)]
    let (program, args) = (output, Vec::new());
    #[cfg(not(windows))]
    let (program, args) = (output, Vec::new());
    CommandSpec {
        label: "Run".into(),
        program,
        args,
    }
}

fn executable_name(stem: &str) -> String {
    #[cfg(windows)]
    {
        format!("{stem}.exe")
    }
    #[cfg(not(windows))]
    {
        stem.to_owned()
    }
}

fn resolve_tool(candidates: &[&str], label: &str) -> AppResult<String> {
    candidates
        .iter()
        .find_map(|candidate| which::which(candidate).ok())
        .map(|path| path.to_string_lossy().into_owned())
        .ok_or_else(|| {
            AppError::new(
                "COMPILER_NOT_FOUND",
                format!("{label} was not found on PATH."),
            )
        })
}

fn custom_matches(custom: &CustomRun, extension: &str) -> bool {
    custom.extensions.iter().any(|candidate| {
        candidate
            .trim()
            .trim_start_matches('.')
            .eq_ignore_ascii_case(extension)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{CommandTemplate, CustomRun};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn custom_commands_keep_paths_with_spaces_as_single_arguments() {
        let root = tempdir().unwrap();
        let source = root.path().join("my project").join("hello world.toy");
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, "input").unwrap();
        let workspace = WorkspaceManager::default();
        workspace.open(root.path()).unwrap();
        let settings = Settings {
            custom_runs: vec![CustomRun {
                name: "Toy".into(),
                extensions: vec![".toy".into()],
                build: Some(CommandTemplate {
                    program: "toolchain".into(),
                    args: vec![
                        "build".into(),
                        "{file}".into(),
                        "-o".into(),
                        "{output}".into(),
                    ],
                }),
                run: CommandTemplate {
                    program: "launcher".into(),
                    args: vec!["--root".into(), "{workspace}".into(), "{output}".into()],
                },
            }],
            ..Settings::default()
        };

        let plan = build_plan(&workspace, &source, &settings).unwrap();
        assert_eq!(plan.commands.len(), 2);
        assert_eq!(
            plan.commands[0].args[1],
            source.canonicalize().unwrap().to_string_lossy()
        );
        assert!(plan.commands[0].args[1].contains("hello world.toy"));
        assert_eq!(plan.commands[1].program, "launcher");
    }

    #[test]
    fn refuses_unsupported_file_types_without_configuration() {
        let root = tempdir().unwrap();
        let source = root.path().join("sample.unknown");
        fs::write(&source, "contents").unwrap();
        let workspace = WorkspaceManager::default();
        workspace.open(root.path()).unwrap();
        assert_eq!(
            build_plan(&workspace, &source, &Settings::default())
                .unwrap_err()
                .code,
            "UNSUPPORTED_LANGUAGE"
        );
    }

    #[test]
    fn compiler_arguments_do_not_join_paths_into_a_shell_string() {
        let root = tempdir().unwrap();
        let source = root.path().join("hello world.cpp");
        fs::write(
            &source,
            "#include <iostream>\nint main() { std::cout << \"ok\"; }\n",
        )
        .unwrap();
        let workspace = WorkspaceManager::default();
        workspace.open(root.path()).unwrap();
        let plan = build_plan(&workspace, &source, &Settings::default()).unwrap();
        assert!(
            plan.commands[0]
                .args
                .iter()
                .any(|arg| arg.ends_with("hello world.cpp"))
        );
    }
}
