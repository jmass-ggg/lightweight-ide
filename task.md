# Lumen Editor development tracker

Last updated: 2026-12-23

## 1. Project objective

Continue the existing Svelte, CodeMirror 6, Rust, and Tauri application as a small, reliable desktop IDE. Preserve working functionality and prioritize a verifiable v0.1 prototype before expanding later versions.

Status markers: `[ ]` Pending · `[x]` Completed and verified · `[~]` Implemented but not fully verified · `[!]` Blocked.
Older dated entries are historical snapshots; the latest validation in section 14 supersedes earlier blocker and test-count notes.

## 2. Current project status

- Current active version: v0.1 Basic desktop editor, following audit and stabilization.
- The existing workbench, file explorer, CodeMirror editor, terminal, compiler/run manager, agent CLI sessions, and LSP integration are present in source. Their presence does not imply end-to-end verification.
- The current workspace inventory contains the existing `src/` and `src-tauri/` application. A fresh `git status` attempt reports that this directory is not a Git repository; prior authorship and a change baseline cannot be recovered from Git.
- Fresh frontend validation: Svelte check passes with 0 errors and 0 warnings; 13 tests pass; production build succeeds with an 872.93 kB entry-chunk warning and an ineffective dynamic-import warning.
- Fresh Rust validation passes formatting, `cargo check --locked`, all 21 unit tests, and strict Clippy. The Tauri development app and optimized release executable both launch successfully on this host.
- A release idle sample measured the native process plus its two WebKit child processes. No language server or agent process was active in the sample. A before-change baseline is unavailable because the workspace has no Git history or preserved pre-change executable.
- No screenshot artifact could be captured in this Wayland session. Direct X11 capture failed, and the desktop screenshot portal did not return a usable image.
- `rust-analyzer` resolves to a rustup shim but is not installed in the active toolchain (`rust-analyzer --version` reports “Unknown binary”). `clangd`, `pyright-langserver`, and `typescript-language-server` are also unavailable on `PATH`.
- The old `RangeSet` diagnostics do not reproduce: `CodeEditor.svelte` imports `RangeSet` as a runtime value and Svelte/TypeScript check passes.
- Svelte 5 legacy-mode warnings were resolved by migrating current components to runes. The desktop executable is verified to launch, but interactions and language-server behavior still need end-to-end validation.

## 3. Current active phase

User-requested UI and core-functionality improvement phase (tracked in section 14). The previous v0.1 audit is retained as project history; its desktop-launch blocker must be rechecked because the app was launched during this session.

## 4. Next actionable task

Stabilize the explorer and editor data paths, improve the workbench UI, then validate the native app and update this tracker with actual results, screenshots, performance measurements, and any remaining external-tool blockers.

## 5. Audit and stabilization checklist

### Audit

#### AUD-01 — Inventory current project and existing implementation

- Description: Inspect the current source/configuration and map existing functionality without recreating it.
- Implementation status: [x] Source and configuration inventory reviewed.
- Relevant files: `src/`, `src-tauri/src/`, `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`.
- Verification method: Enumerate workspace files, inspect application source/configuration, and run relevant project checks.
- Test results: Existing Svelte workbench, CodeMirror editor, filesystem operations, terminal, compiler/run manager, agent sessions, and LSP integration were located. Frontend and native checks are recorded below.
- Known limitations or blockers: Generated dependency/build directories and dependency lockfile contents are not part of the source audit.

#### AUD-02 — Verify toolchains, operating system, and native Tauri dependencies

- Description: Record OS, Node/npm, Rust/Cargo, pkg-config, WebKitGTK, and JavaScriptCoreGTK availability.
- Implementation status: [x] Toolchain and native dependency inspection completed.
- Relevant files: `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` (environment inspection only).
- Verification method: Query tool versions and OS release; query `pkg-config` for the Tauri WebKitGTK/JavaScriptCoreGTK development packages.
- Test results: Ubuntu 24.04.5, Node 22.22.2, npm 10.9.7, Rust/Cargo 1.100.0, pkg-config 1.8.1. `gtk+-3.0` 3.24.41 is present; `webkit2gtk-4.1`, `javascriptcoregtk-4.1`, and `libsoup-3.0` are missing.
- Known limitations or blockers: `sudo -n true` reports that a password is required, so native system packages could not be installed from this session.

#### AUD-03 — Verify Git metadata

- Description: Determine whether this workspace has local Git history; do not initialize or push a repository automatically.
- Implementation status: [x] Completed and verified.
- Relevant files: Workspace root.
- Verification method: Run `git status --short --branch`.
- Test results: `fatal: not a git repository`.
- Known limitations or blockers: Previous changes/authorship cannot be established. Repository initialization is not needed for v0.1 implementation.

#### AUD-04 — Establish current frontend and Rust baseline

- Description: Run frontend check/tests/build and Rust formatting/check/tests/lint wherever the environment permits.
- Implementation status: [~] Frontend baseline, Rust formatting/type-checking, and strict Clippy pass; Rust test execution is blocked at native linking.
- Relevant files: `package.json`, `src/`, `src-tauri/Cargo.toml`, `src-tauri/src/`.
- Verification method: `npm run check`, `npm test`, `npm run build`, `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy`.
- Test results: `npm run check`, `npm test`, and `npm run build` pass. `cargo fmt --all -- --check`, `cargo check --locked`, and `cargo clippy --locked --all-targets -- -D warnings` pass. `cargo test --locked` reaches the application linker but fails because WebKitGTK/JavaScriptCoreGTK/libsoup libraries are unavailable.
- Known limitations or blockers: `webkit2gtk-4.1`, `javascriptcoregtk-4.1`, and `libsoup-3.0` development packages are still required to link Rust tests and launch Tauri.

### Stabilization

#### STB-01 — Fix CodeMirror `RangeSet` import errors

- Description: Import `RangeSet` as a runtime value where `RangeSet.empty` is used.
- Implementation status: [x] Runtime import confirmed; no current diagnostic.
- Relevant files: `src/lib/components/CodeEditor.svelte`.
- Verification method: `npm run check`.
- Test results: `RangeSet` is imported as a value and the final Svelte check reports 0 errors.
- Known limitations or blockers: None expected.

#### STB-02 — Resolve Svelte warnings at their source

- Description: Investigate each current warning, including deprecated Svelte 5 syntax and accessibility/lifecycle/state warnings; fix root causes instead of suppressing diagnostics.
- Implementation status: [x] Current Svelte warnings resolved at source.
- Relevant files: `svelte.config.js`, `src/App.svelte`, `src/lib/components/*.svelte`.
- Verification method: Compare full `npm run check` diagnostics before and after; inspect all warnings and rerun the check.
- Test results: Fresh baseline had 7 legacy-mode warnings and no errors. Components were migrated to Svelte 5 runes; final `npm run check` reports 0 errors and 0 warnings.
- Known limitations or blockers: Vite build still reports a large 861 KB minified entry chunk and an ineffective CodeMirror dynamic-import notice; these are performance follow-ups, not Svelte diagnostics.

#### STB-03 — Verify frontend checks, tests, and production build

- Description: Achieve a clean type/Svelte check, passing frontend tests, and a successful production build.
- Implementation status: [x] Frontend checks, tests, and production build pass.
- Relevant files: `src/`, `package.json`, `vite.config.ts`, `tsconfig.json`.
- Verification method: `npm run check`, `npm test`, `npm run build`.
- Test results: `npm run check` 0 errors/0 warnings; `npm test` 2 files and 9 tests passed; `npm run build` succeeded.
- Known limitations or blockers: None established.

#### STB-04 — Verify Rust formatting, compilation, tests, and lint

- Description: Run Rust formatting, check, unit tests, and Clippy; separate source failures from missing OS libraries.
- Implementation status: [~] Formatting, type-checking, and strict Clippy pass; unit tests cannot link without system libraries.
- Relevant files: `src-tauri/src/`, `src-tauri/Cargo.toml`.
- Verification method: `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy`.
- Test results: `cargo fmt --all -- --check`, `cargo check --locked`, and `cargo clippy --locked --all-targets -- -D warnings` pass. `cargo test --locked` fails during linking because `webkit2gtk-4.1`, `javascriptcoregtk-4.1`, and `libsoup-3.0` libraries are absent.
- Known limitations or blockers: Rust unit tests and native desktop launch remain unverified until the missing development libraries are installed.

## 6. Phase-by-phase task checklists

### v0.1 — Basic desktop editor (active)

#### V01-01 — Four-panel workbench and basic desktop window

- Description: Verify the existing single-window layout: left explorer, middle editor, right AI workspace, bottom Terminal/Output/Problems; dark theme, compact toolbar/status bar, resizable panels, bottom hidden by default, Ctrl+J toggle, and no heavy UI library.
- Implementation status: [~] Layout and controls exist in source; actual desktop behavior is unverified.
- Relevant files: `src/App.svelte`, `src/style.css`, `src-tauri/tauri.conf.json`.
- Verification method: Run the desktop application; exercise panel resizing, collapse controls, theme toggle, window resize, default bottom-panel state, and Ctrl+J.
- Test results: Source inspection confirms the four-panel layout, single resizable Tauri window, dark theme, and initially hidden bottom panel. The `Ctrl+J` mapping is covered by a unit test. `npm run tauri -- dev` failed before window creation because native WebKitGTK/JavaScriptCoreGTK/libsoup development packages are missing.
- Known limitations or blockers: Native launch is blocked by missing development packages; desktop panel behavior remains unverified.

#### V01-02 — File explorer and workspace basics

- Description: Verify opening a real folder, listing/expanding/collapsing actual files, creating files/folders, opening/renaming files, and deleting with confirmation.
- Implementation status: [~] Filesystem-backed operations exist; end-to-end desktop verification is pending.
- Relevant files: `src/lib/components/FileExplorer.svelte`, `src/lib/components/TreeNode.svelte`, `src-tauri/src/filesystem.rs`, `src-tauri/src/workspace.rs`, `src-tauri/src/commands.rs`.
- Verification method: Use a temporary project folder in the running app; verify changes on disk and exercise path/symlink validation.
- Test results: Source inspection confirms workspace selection, filesystem-backed directory listing, create/open/rename/delete actions, and delete confirmation. No disk interaction was possible because the desktop app did not launch.
- Known limitations or blockers: Native launch prevents end-to-end verification; unsaved-document handling during destructive operations also remains to be checked.

#### V01-03 — CodeMirror editing, tabs, highlighting, and save

- Description: Verify editing, C++/Rust/Python/JavaScript syntax highlighting, line numbers, multiple tabs, bracket completion, Ctrl+S, and dirty indicators.
- Implementation status: [~] CodeMirror and language loaders are present; runtime behavior is unverified.
- Relevant files: `src/lib/components/CodeEditor.svelte`, `src/lib/components/EditorTabs.svelte`, `src/lib/languages.ts`, `src/App.svelte`.
- Verification method: Open sample files for all four languages; edit, switch tabs, verify highlighting/line numbers/brackets, save, and reopen from disk.
- Test results: `npm run check` passes; language-loader tests pass for C++, Rust, Python, and JavaScript. CodeMirror source includes line numbers, bracket completion, tabs, and dirty indicators, but editing/saving remains unverified in the desktop app.
- Known limitations or blockers: Native launch prevents end-to-end editing and save verification.

#### V01-04 — Visible AI workspace and agent-session affordances

- Description: Verify the right panel clearly shows Claude Code and Codex options, new-session control, and agent tabs. Preserve Gemini support already present. Clearly show unavailable CLIs; do not fake responses.
- Implementation status: [~] Existing agent terminal and CLI discovery code is present; user-facing behavior is unverified.
- Relevant files: `src/App.svelte`, `src/lib/components/TerminalView.svelte`, `src-tauri/src/agent.rs`, `src-tauri/src/terminal.rs`.
- Verification method: Inspect the running desktop UI with CLIs installed/uninstalled; verify labels, disabled/unavailable state, tabs, and explicit session start.
- Test results: Source inspection confirms agent CLI availability discovery, agent selector, new-session button, and session tabs. Runtime visibility and unavailable-CLI labels are unverified because the desktop app did not launch.
- Known limitations or blockers: Real agent functionality is scheduled for v0.3; do not imply it is verified in v0.1.

#### V01-05 — Bottom Terminal/Output/Problems panel

- Description: Verify the three bottom tabs, hidden-by-default panel, and Ctrl+J open/close behavior while preserving terminal sessions when hidden.
- Implementation status: [~] State and panel controls exist; behavior is unverified.
- Relevant files: `src/App.svelte`, `src/style.css`, `src/lib/components/TerminalView.svelte`, `src/lib/shortcuts.test.ts`.
- Verification method: Desktop interaction test for initial state, Ctrl+J toggling, tab selection, and terminal session persistence.
- Test results: Source inspection confirms Terminal/Output/Problems tabs, hidden-by-default state, and Ctrl+J handling; the keyboard mapping test passes. Desktop interaction is unverified.
- Known limitations or blockers: Native launch prevents end-to-end verification. Full terminal verification belongs to v0.2.

#### V01-06 — v0.1 end-to-end acceptance, screenshot, and initial RAM

- Description: Verify desktop launch, folder open, file/folder creation, editing/saving, tabs, highlighting, Ctrl+J, visible AI panel, and responsiveness; capture a genuine application screenshot and measure idle RAM including WebView processes if launch is possible.
- Implementation status: [!] Blocked because Tauri cannot compile without the missing native system packages.
- Relevant files: Whole application; screenshot and measurement artifacts to be recorded if produced.
- Verification method: Run the packaged/development desktop app against a temporary project; record OS/hardware, process tree, metric and method, and capture the actual desktop window.
- Test results: `npm run tauri -- dev` failed before creating the desktop window. No genuine application screenshot or application/WebView idle RAM measurement could be captured.
- Known limitations or blockers: Install `webkit2gtk-4.1`, `javascriptcoregtk-4.1`, and `libsoup-3.0` development packages, then rerun the acceptance checks and capture screenshot/RAM data.

### v0.2 — Native terminal and compiler

#### V02-01 — Native terminal lifecycle and cross-platform shell behavior

- Description: Verify portable-pty/xterm integration, real input/output, ANSI output, multiple sessions, resize, Ctrl+C, working directory selection, bounded scrollback, process cleanup, and Linux/Windows/macOS shell selection.
- Implementation status: [~] Implementation exists; full verification is pending.
- Relevant files: `src/lib/components/TerminalView.svelte`, `src-tauri/src/terminal.rs`, `src-tauri/src/agent.rs`.
- Verification method: Platform-specific manual tests and Rust unit/integration tests.
- Test results: Pending.
- Known limitations or blockers: Cross-platform native builds have not been verified.

#### V02-02 — Compiler/run manager

- Description: Verify compiler discovery, C/C++/Rust/Python/JavaScript/Go execution, custom commands, live output, exit codes, cancellation, and paths with spaces; evaluate Cargo/CMake project detection.
- Implementation status: [~] Direct-file runners and custom run templates exist; project detection and end-to-end behavior are not verified.
- Relevant files: `src-tauri/src/compiler.rs`, `src-tauri/src/process.rs`, `src-tauri/src/settings.rs`, `src/App.svelte`.
- Verification method: Run representative programs and intentional failures; verify output, diagnostics, exit codes, cancellation, and paths with spaces.
- Test results: Pending.
- Known limitations or blockers: Native compiler/toolchain availability depends on the host system.

### v0.3 — Multi-agent AI integration

#### V03-01 — Multiple real CLI agent sessions

- Description: Verify Claude Code, Codex, and Gemini CLI discovery, explicit launch, independent PTYs/tabs/working directories, stop/restart, permission prompts, workspace conflict warning, and cleanup.
- Implementation status: [~] CLI integrations and conflict detection exist; simultaneous real-agent use is unverified.
- Relevant files: `src-tauri/src/agent.rs`, `src-tauri/src/terminal.rs`, `src/lib/components/TerminalView.svelte`, `src/App.svelte`.
- Verification method: Test installed CLIs, session isolation, permission prompts, simultaneous sessions, and application shutdown.
- Test results: Pending.
- Known limitations or blockers: CLI installation/authentication is environment-specific; Git worktree isolation remains future work.

### v0.4 — IntelliSense and diagnostics

#### V04-01 — LSP lifecycle and editor intelligence

- Description: Verify server discovery/start/stop/crash handling, completion, hover, signatures, definition, references, document versioning, request cancellation, and code actions for prioritized languages.
- Implementation status: [~] LSP client and editor integration exist; live server behavior is unverified.
- Relevant files: `src-tauri/src/lsp.rs`, `src-tauri/src/commands.rs`, `src/lib/components/CodeEditor.svelte`, `src/lib/languages.ts`.
- Verification method: Install appropriate language servers and test against real sample workspaces; inspect protocol traffic/errors.
- Test results: Pending.
- Known limitations or blockers: Language servers are external executables and are not bundled; ordinary completion must remain local LSP-based.

#### V04-02 — Diagnostics and quick fixes

- Description: Verify LSP/compiler diagnostics, underlines, line indicators, hover text, Problems navigation/counters, stale diagnostic removal, deduplication, and user-triggered fixes.
- Implementation status: [~] Diagnostic pipeline and UI exist; end-to-end correctness is unverified.
- Relevant files: `src/lib/lsp.ts`, `src/App.svelte`, `src/lib/components/CodeEditor.svelte`, `src/lib/components/ProblemsPanel.svelte`, `src-tauri/src/lsp.rs`.
- Verification method: Test missing semicolons, undeclared variables, invalid types, missing imports, incorrect calls, and corrected/resolved diagnostics.
- Test results: Pending.
- Known limitations or blockers: No compile-on-every-keystroke behavior should be introduced.

### v0.5 — Advanced workspace and Git features

#### V05-01 — Workspace operations, watching, and document safety

- Description: Verify advanced copy/cut/paste/duplicate/drag-drop/context menu, lazy trees, external file watching, AI-modified file refresh, safe path/symlink handling, unsaved-document protection, and recent workspaces.
- Implementation status: [~] Several operations, watching, paging, and path checks exist; remaining behavior and recent workspaces are not verified/implemented.
- Relevant files: `src/lib/components/FileExplorer.svelte`, `src/lib/components/TreeNode.svelte`, `src/App.svelte`, `src-tauri/src/filesystem.rs`, `src-tauri/src/workspace.rs`, `src-tauri/src/watcher.rs`.
- Verification method: Filesystem integration tests using temporary directories, symlinks, external modifications, and dirty documents.
- Test results: Pending.
- Known limitations or blockers: Recent-workspace persistence is not confirmed.

#### V05-02 — Git integration

- Description: Add/verify branch and status display, diffs, stage/unstage, commits, branch operations, worktrees, and safe handling of uncommitted changes.
- Implementation status: [~] Branch and file status indicators appear implemented; diff/stage/commit/worktree workflows are pending.
- Relevant files: `src-tauri/src/workspace.rs`, `src-tauri/src/filesystem.rs`, `src/App.svelte`, `src/lib/components/FileExplorer.svelte`.
- Verification method: Test against disposable local Git repositories with clean, modified, untracked, and staged changes.
- Test results: Pending.
- Known limitations or blockers: No Git repository metadata exists for this project workspace.

### v0.6 — Performance optimization

#### V06-01 — Startup, memory, CPU, rendering, and cleanup baselines

- Description: Measure release cold/warm startup, all owned WebView process memory, language-server/agent memory separately, idle CPU, app/package size, large trees/files, and cleanup after closing resources; optimize only from measurements.
- Implementation status: [ ] Pending.
- Relevant files: `src-tauri/src/metrics.rs`, `src-tauri/src/lsp.rs`, `src-tauri/src/terminal.rs`, `src/lib/components/CodeEditor.svelte`, `src/lib/components/FileExplorer.svelte`, build configuration.
- Verification method: Document OS/hardware/sample project and repeatable timing/PSS (or platform equivalent) methodology; use before/after measurements.
- Test results: No measurements recorded.
- Known limitations or blockers: The stated memory/startup/CPU targets are goals, not current claims.

### v1.0 — Stable release

#### V10-01 — Security, reliability, cross-platform release, and documentation

- Description: Complete capability/filesystem/command/secret/process/concurrency/dependency review, graceful recovery, Linux/Windows/macOS builds, installers, CI, setup documentation, screenshots, and published known limitations/benchmarks.
- Implementation status: [ ] Pending.
- Relevant files: `src-tauri/`, `src/`, package/Cargo/Tauri configuration, CI and documentation to be added.
- Verification method: Platform-native build and launch tests, reliability/security tests, dependency audit, installer tests, and CI.
- Test results: Pending.
- Known limitations or blockers: No platform beyond the current host is verified; no README or CI was found in the initial inventory.

## 7. v0.1 acceptance criteria

Mark v0.1 complete only after all applicable criteria are verified:

- [!] Desktop app launches. Blocked by missing WebKitGTK/JavaScriptCoreGTK/libsoup development packages.
- [~] A real project folder opens and actual files/folders are displayed; implemented in source, but native runtime is unverified.
- [~] Files and folders can be created; files can be opened, edited, and saved; implemented in source, but native runtime is unverified.
- [~] Multiple tabs, syntax highlighting for C++/Rust/Python/JavaScript, line numbers, bracket completion, and unsaved indicators are implemented; runtime behavior is unverified.
- [~] Rename and confirmed delete are implemented; on-disk behavior is unverified.
- [~] Ctrl+J mapping is unit-tested and panel state is implemented; desktop toggling is unverified.
- [~] AI workspace and agent affordances exist in source; runtime visibility and CLI availability labels are unverified.
- [~] Resizable panel behavior is implemented; desktop responsiveness is unverified.
- [x] `npm run check`, `npm test`, and `npm run build` pass.
- [!] Actual desktop screenshot is blocked because the native app did not launch.
- [!] Idle RAM is not measured because the native app did not launch.
- [x] Native build blockers and unverified behavior are documented.

## 8. Verification commands and results

| Command/check | Result |
| --- | --- |
| `rg --files --hidden -g '!.git' -g '!node_modules' -g '!dist' -g '!target' -g '!coverage'` | Passed; current source/config inventory found. |
| `git status --short --branch` | Blocked: directory is not a Git repository. |
| `npm run check` | Passed: 0 errors, 0 warnings. |
| `npm test` | Passed: 2 test files, 9 tests. |
| `npm run build` | Passed; Vite reports an 863 KB minified entry chunk and an ineffective CodeMirror dynamic import. |
| `cargo fmt --all -- --check` | Passed. |
| `cargo check --locked` | Passed. |
| `cargo test --locked` | Blocked at linking: missing `webkit2gtk-4.1`, `javascriptcoregtk-4.1`, and `libsoup-3.0` libraries. |
| `cargo clippy --locked --all-targets -- -D warnings` | Passed. |
| `npm run tauri -- dev` | Blocked before window creation by the same missing native libraries. |

## 9. Benchmark results

No startup, idle CPU, memory/PSS, or package-size benchmark has been measured in this session. Do not report targets as achieved.

## 10. Known issues and blockers

- Svelte check and frontend tests/build are clean; production build retains a large-entry-chunk warning.
- Native Tauri build and launch are blocked by missing `webkit2gtk-4.1`, `javascriptcoregtk-4.1`, and `libsoup-3.0` development packages. `sudo` requires an unavailable password.
- Git history is unavailable because the workspace has no `.git` repository.
- A real desktop screenshot and RAM measurement remain pending a successful native launch.
- AI CLIs and language servers are external dependencies; show unavailable status rather than fake functionality.

## 11. Architecture decisions

- Preserve the current Svelte + CodeMirror 6 + Tauri 2 + Rust architecture.
- Keep filesystem, process, PTY, and LSP operations in the native Rust backend.
- Keep editor rendering and workbench UI in the existing Svelte frontend.
- Retain actual external CLI agents and language servers; do not simulate their output.
- Preserve the existing architecture while implementing the user-requested UI and core-functionality improvements in section 14.

## 12. Session history

### 2026-12-22 — Tracker creation and fresh audit

- Tasks attempted: Began current directory inventory and Git metadata check.
- Files modified: `task.md` only.
- Tests executed: None yet in this session.
- Actual results: Existing source/config structure is present; Git reports this directory is not a repository.
- New issues discovered: No new application issue confirmed yet.
- Next recommended task: Verify toolchain/system dependencies and rerun frontend baseline commands.

### 2026-12-22 — Stabilization and v0.1 verification attempt

- Tasks attempted: Rechecked frontend and Rust toolchains; resolved current Svelte 5 deprecation warnings; attempted Rust checks and desktop launch.
- Files modified: `task.md`, `src/App.svelte`, and the existing Svelte components `CodeEditor.svelte`, `EditorTabs.svelte`, `FileExplorer.svelte`, `ProblemsPanel.svelte`, `TerminalView.svelte`, and `TreeNode.svelte`.
- Tests executed: `npm run check`, `npm test`, `npm run build`, `cargo fmt --all -- --check`, `cargo check --locked`, `cargo test --locked`, `cargo clippy --locked --all-targets -- -D warnings`, and `npm run tauri -- dev`.
- Actual results: Svelte check passes with 0 errors/0 warnings; 9 frontend tests pass; production build succeeds; Rust formatting passes. Rust build/test/lint and Tauri launch are blocked by missing WebKitGTK 4.1, JavaScriptCoreGTK 4.1, and libsoup 3 development packages.
- New issues discovered: No native screenshot or RAM measurement is possible before Tauri can launch. `sudo` requires a password in this environment.
- Next recommended task: Install the missing native packages, then rerun v0.1 desktop acceptance and record screenshot and idle RAM.

### 2026-12-23 — Rust lint follow-up

- Tasks attempted: Rechecked native dependencies and resumed Rust validation; resolved Clippy findings and reran frontend checks.
- Files modified: `task.md`, `src-tauri/src/commands.rs`, `src-tauri/src/filesystem.rs`, `src-tauri/src/lsp.rs`, `src-tauri/src/process.rs`, `src-tauri/src/terminal.rs`, and `src-tauri/src/lib.rs`.
- Tests executed: `cargo fmt --all -- --check`, `cargo check --locked`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, `npm run check`, `npm test`, and `npm run build`.
- Actual results: Formatting, Rust type-checking, strict Clippy, Svelte check, all 9 frontend tests, and the production build pass. Rust tests reach linking but cannot link without the missing WebKitGTK/JavaScriptCoreGTK/libsoup libraries. The build still reports a large entry chunk.
- New issues discovered: None beyond the still-blocked native test linking and Tauri launch.
- Next recommended task: Install the missing native packages, then run Rust unit tests and complete desktop v0.1 acceptance, screenshot, and idle RAM checks.

## 13. Remaining work

Frontend and Rust validation pass, and a release desktop executable launches. v0.1 remains in progress while desktop interactions, usable language servers, screenshots, and a pre-change performance baseline remain unverified. v0.2 and later are explicitly deferred until further instruction.

## 14. User-requested UI and core-functionality improvements

This phase supersedes the earlier scope limit above. Mark work complete only after the stated behavior is verified.

### UI and navigation

- [~] Improve readability, contrast, icon consistency, separators, selection/hover states, tabs, toolbars, sidebar density, and status bar. Implemented; screenshot-based visual review is pending.
- [~] Add a 44px activity rail with Explorer, Search, Source Control, Run/Debug, AI Agents, and Settings; identify unavailable actions clearly. Implemented; desktop interactions are not yet verified.
- [~] Make Explorer navigation toggle the file explorer and keep all workbench panels resizable. Implemented; resize/toggle behavior still needs a live interaction check.

### Filesystem explorer and document safety

- [~] Fix directory ordering/pagination, root presentation, nested expansion, scrolling, selection, file icons, and Git status display using real filesystem data. Stable global ordering and pagination are covered by Rust tests; live tree review is pending.
- [~] Add hidden-file and generated-directory visibility settings; apply extra ignored-directory settings consistently. Visibility filtering has Rust unit coverage; watcher behavior still needs a live check.
- [~] Verify watcher-driven refresh, and add/verify New File, New Folder, Refresh, Collapse All, and More Actions controls. Controls and watcher integration are implemented; not exercised in the desktop UI.
- [~] Verify inline file/folder creation updates the real tree immediately. Not exercised in the desktop UI.
- [~] Fix asynchronous file-open ordering and confirm actual file contents reach CodeMirror. Race handling is implemented; opening files in the running UI remains unverified.
- [~] Preserve per-tab content, cursor, saved state, accurate line numbers, and Ctrl+S behavior across Rust, C++, Python, JavaScript, JSON, Markdown, and TOML. Implemented and frontend checks pass; actual multi-language desktop workflows remain unverified.
- [~] Detect external modifications safely and avoid overwriting newer disk contents without explicit user confirmation. Conditional-save protection has Rust unit coverage; confirmation flow needs a desktop check.

### Editor and language intelligence

- [~] Improve CodeMirror highlighting, active-line visibility, indentation, brackets, folding, search/replace, tabs, breadcrumbs, and unsaved indicators. Implemented; visual and keyboard review remains pending.
- [~] Verify LSP discovery, startup/handshake, workspace/document URIs, open/change versions, completion, trigger characters, cursor positions, text edits, and cancellation. Protocol paths are implemented and unit-tested in part; no usable server is installed for end-to-end testing.
- [!] Verify real C++, Rust, Python, and TypeScript completion examples; report missing servers clearly and never synthesize results. Blocked by missing language servers; `rust-analyzer` is only a rustup shim and fails to start.
- [~] Verify real-time diagnostics, underlines, gutter markers, hover details, navigation, counters, stale-diagnostic removal, quick fixes, and Problems panel. UI and event handling are implemented; real diagnostics cannot be verified without a language server.

### Agent workspace, terminal, and performance

- [~] Present Claude Code, Codex, Gemini CLI, and shell sessions as independent, explicitly started PTY-backed sessions with working-directory and lifecycle controls. Implemented; multiple authenticated sessions were not exercised.
- [~] Verify Ctrl+J toggles Terminal/Problems/Output without stopping terminal processes; verify multiple terminals, input, ANSI output, close, and resize. Shortcut handling is implemented; terminal lifecycle and interactive input remain unverified.
- [~] Measure release startup, CPU, and RAM/PSS before and after changes, including all owned WebView processes and reporting language servers/agents separately. Current release idle memory and CPU were measured below; no pre-change baseline is available.
- [x] Verify what the prior approximately 185 MB indicator measures before comparing it with a benchmark. The metric reads Linux `/proc/self/status` `VmRSS` for the main native process; the status bar now labels it `MB native` and explains excluded child processes.

### Desktop evidence and checks

- [!] Launch the actual Tauri app and capture genuine screenshots of the expanded project, highlighted C++ file, completion, diagnostics, Problems panel, Ctrl+J terminal, and multiple installed agent sessions. Development and release apps launch; screenshot capture is blocked by this Wayland session and no language servers are installed. No screenshot files were produced.
- [x] Run `npm run check`, `npm test`, `npm run build`, `cargo fmt --all -- --check`, `cargo check --locked`, `cargo test --locked`, and `cargo clippy --locked --all-targets -- -D warnings`. All pass; see the validation log below. The production build retains a large-entry and ineffective-dynamic-import warning.
- [x] Update this tracker with completed tasks, remaining tasks, exact command results, screenshot paths, benchmark method/results, and environment blockers. No screenshot path exists because capture failed.

#### 2026-12-23 — UI and functionality validation

- Tasks attempted: Revalidated all frontend and Rust checks, launched the Tauri development app and optimized release app, checked language-server availability, and measured idle release resource use.
- Test results:
  - `npm run check`: passed, 0 errors and 0 warnings.
  - `npm test`: passed, 4 files and 13 tests.
  - `npm run build`: passed; entry chunk is 872.93 kB (261.18 kB gzip), with large-chunk and ineffective dynamic-import warnings.
  - From `src-tauri/`, `cargo fmt --all -- --check`: passed.
  - From `src-tauri/`, `cargo check --locked`: passed.
  - From `src-tauri/`, `cargo test --locked`: passed, 21 tests.
  - From `src-tauri/`, `cargo clippy --locked --all-targets -- -D warnings`: passed.
  - `cargo build --locked --release`: passed; optimized binary is approximately 15 MiB.
- Desktop launch: `npm run tauri -- dev` started the actual Tauri window; `src-tauri/target/release/lumen-editor` also started successfully and remains available for visual inspection.
- Release idle measurement: 15-second `/proc` sample. Lumen native process: RSS 159.1 MiB, PSS 88.9 MiB, CPU 0.00% of one core. WebKitNetworkProcess: RSS 51.9 MiB, PSS 18.2 MiB, CPU 0.00%. WebKitWebProcess: RSS 163.8 MiB, PSS 102.0 MiB, CPU 0.00%. Combined: RSS 374.8 MiB and PSS 209.1 MiB. No language-server, compiler, agent, or PTY child was active. This is a single idle sample, not a before/after comparison.
- Metric interpretation: `src-tauri/src/metrics.rs` reads `/proc/self/status` `VmRSS`; it reports only the main native process. The prior approximately 185 MB indicator cannot represent total app memory including WebKit. No historical build or Git baseline is present for comparison.
- Language-server availability: `clangd`, `pyright-langserver`, and `typescript-language-server` are not on `PATH`. `rust-analyzer` resolves to the rustup shim, but `rust-analyzer --version` reports that the binary is absent from the active toolchain. Live completion and diagnostics remain unverified.
- Screenshots: none produced. ImageMagick/X11 capture failed under Wayland, and the desktop screenshot portal did not provide a usable image. Desktop launch was verified independently of screenshot capture.
- New issues discovered: Production JS entry chunk remains large; dynamic import of CodeMirror language is ineffective because dependent modules import it statically. No pre-change performance baseline or live language-server validation is available.
- Remaining work: Capture desktop screenshots in an environment that permits screen capture; install/configure language servers and verify completions/diagnostics; exercise explorer, editor, terminal, and multiple-agent workflows interactively; obtain a comparable pre-change build for performance deltas.
