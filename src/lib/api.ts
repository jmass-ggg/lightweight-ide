import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AgentAvailability,
  AppErrorPayload,
  AppSettings,
  BuildDiagnostic,
  DirectoryPage,
  FileEntry,
  LspDiagnosticBatch,
  LspPosition,
  LspRange,
  LspServerStatus,
  LspTextChange,
  ProcessMetrics,
  RunExitEvent,
  RunOutputEvent,
  TerminalExitEvent,
  TerminalInfo,
  TerminalOutputEvent,
  TerminalSession,
  WorkspaceInfo,
} from './types';

export class BridgeError extends Error {
  code?: string;

  constructor(payload: unknown) {
    const value = payload as AppErrorPayload | string;
    const message = typeof value === 'string' ? value : value?.message;
    super(message || 'The application operation failed.');
    this.name = 'BridgeError';
    if (typeof value === 'object' && value) this.code = value.code;
  }
}

export function isDesktopRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isDesktopRuntime()) {
    throw new BridgeError('Native features are available when Lumen runs as a desktop app.');
  }
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw new BridgeError(error);
  }
}

export const api = {
  chooseWorkspace: () => call<string | null>('choose_workspace'),
  pickDirectory: () => call<string | null>('pick_directory'),
  openWorkspace: (path: string) => call<WorkspaceInfo>('open_workspace', { path }),
  workspaceInfo: () => call<WorkspaceInfo | null>('workspace_info'),
  listDirectory: (
    path: string,
    offset = 0,
    limit = 250,
    visibility: {
      showHidden: boolean;
      showGenerated: boolean;
      extraIgnoredDirectories: string[];
    } = { showHidden: false, showGenerated: false, extraIgnoredDirectories: [] },
  ) =>
    call<DirectoryPage>('list_directory', {
      path,
      offset,
      limit,
      showHidden: visibility.showHidden,
      showGenerated: visibility.showGenerated,
      extraIgnoredDirectories: visibility.extraIgnoredDirectories,
    }),
  searchWorkspace: (query: string, limit = 500) =>
    call<FileEntry[]>('search_workspace', { query, limit }),
  readFile: (path: string) => call<string>('read_file', { path }),
  writeFile: (path: string, content: string, expectedContent?: string) =>
    call<string>('write_file', { path, content, expectedContent: expectedContent ?? null }),
  saveFileAs: (suggestedName: string, content: string) =>
    call<string | null>('save_file_as', { suggestedName, content }),
  createEntry: (parent: string, name: string, isDirectory: boolean) =>
    call<string>('create_entry', { parent, name, isDirectory }),
  renameEntry: (path: string, newName: string) =>
    call<string>('rename_entry', { path, newName }),
  deleteEntry: (path: string) => call<void>('delete_entry', { path }),
  duplicateEntry: (path: string) => call<string>('duplicate_entry', { path }),
  lspServerStatus: (language: string) =>
    call<LspServerStatus>('lsp_server_status', { language }),
  lspOpenDocument: (
    language: string,
    path: string,
    text: string,
    version: number,
  ) =>
    call<LspServerStatus>('lsp_open_document', {
      language,
      path,
      text,
      version,
    }),
  lspChangeDocument: (
    language: string,
    path: string,
    version: number,
    changes: LspTextChange[],
    fullText: string,
  ) =>
    call<void>('lsp_change_document', {
      language,
      path,
      version,
      changes,
      fullText,
    }),
  lspCloseDocument: (language: string, path: string) =>
    call<void>('lsp_close_document', { language, path }),
  lspCompletion: (
    language: string,
    path: string,
    position: LspPosition,
    requestToken: string,
    triggerCharacter?: string,
  ) =>
    call<unknown>('lsp_completion', {
      language,
      path,
      line: position.line,
      character: position.character,
      requestToken,
      triggerCharacter: triggerCharacter ?? null,
    }),
  lspHover: (language: string, path: string, position: LspPosition) =>
    call<unknown>('lsp_hover', {
      language,
      path,
      line: position.line,
      character: position.character,
    }),
  lspSignatureHelp: (language: string, path: string, position: LspPosition) =>
    call<unknown>('lsp_signature_help', {
      language,
      path,
      line: position.line,
      character: position.character,
    }),
  lspDefinition: (language: string, path: string, position: LspPosition) =>
    call<unknown>('lsp_definition', {
      language,
      path,
      line: position.line,
      character: position.character,
    }),
  lspReferences: (language: string, path: string, position: LspPosition) =>
    call<unknown>('lsp_references', {
      language,
      path,
      line: position.line,
      character: position.character,
    }),
  lspCodeActions: (
    language: string,
    path: string,
    range: LspRange,
    diagnostics: unknown[],
  ) =>
    call<unknown[]>('lsp_code_actions', {
      language,
      path,
      range,
      diagnostics,
    }),
  lspCancelRequest: (requestToken: string) =>
    call<void>('lsp_cancel_request', { requestToken }),
  lspApplyCodeAction: (
    language: string,
    action: unknown,
    openDocuments: Array<[string, string]>,
  ) =>
    call<Array<[string, string]>>('lsp_apply_code_action', {
      language,
      action,
      openDocuments,
    }),
  copyEntry: (path: string, parent: string) =>
    call<string>('copy_entry', { path, parent }),
  moveEntry: (path: string, parent: string) =>
    call<string>('move_entry', { path, parent }),
  revealInFileManager: (path: string) =>
    call<void>('reveal_in_file_manager', { path }),
  startGroupedShell: (cwd: string | null, group: string, cols: number, rows: number) =>
    call<TerminalSession>('start_shell', { cwd, group, cols, rows }),
  availableAgents: () => call<AgentAvailability[]>('available_agents'),
  agentConflicts: (cwd: string) => call<string[]>('agent_conflicts', { cwd }),
  startAgent: (
    kind: string,
    cwd: string,
    allowSharedWorkspace: boolean,
    cols: number,
    rows: number,
  ) =>
    call<TerminalSession>('start_agent', {
      kind,
      cwd,
      allowSharedWorkspace,
      cols,
      rows,
    }),
  startShell: (cwd: string | null, cols: number, rows: number) =>
    call<TerminalSession>('start_shell', { cwd, group: 'terminal', cols, rows }),
  terminalList: () => call<TerminalSession[]>('terminal_list'),
  terminalGroupList: (group: string) =>
    call<TerminalSession[]>('terminal_group_list', { group }),
  terminalBuffer: (sessionId: string) =>
    call<string>('terminal_buffer', { sessionId }),
  terminalWrite: (sessionId: string, data: string) =>
    call<void>('terminal_write', { sessionId, data }),
  terminalResize: (sessionId: string, cols: number, rows: number) =>
    call<void>('terminal_resize', { sessionId, cols, rows }),
  terminalClear: (sessionId: string) =>
    call<void>('terminal_clear', { sessionId }),
  terminalStop: (sessionId: string) =>
    call<void>('terminal_stop', { sessionId }),
  terminalClose: (sessionId: string) =>
    call<void>('terminal_close', { sessionId }),
  terminalRestart: (sessionId: string, cols: number, rows: number) =>
    call<TerminalSession>('terminal_restart', { sessionId, cols, rows }),
  runFile: (path: string) => call<string>('run_file', { path }),
  stopRun: (runId: string) => call<void>('stop_run', { runId }),
  getSettings: () => call<AppSettings>('get_settings'),
  saveSettings: (settings: AppSettings) =>
    call<AppSettings>('save_settings', { settings }),
  metricsSnapshot: () => call<ProcessMetrics>('metrics_snapshot'),
};

export function onTerminalOutput(
  handler: (event: TerminalOutputEvent) => void,
): Promise<UnlistenFn> {
  return listen<TerminalOutputEvent>('terminal://output', (event) => handler(event.payload));
}

export function onTerminalExit(
  handler: (event: TerminalExitEvent) => void,
): Promise<UnlistenFn> {
  return listen<TerminalExitEvent>('terminal://exit', (event) => handler(event.payload));
}

export function onWorkspaceChanged(
  handler: (paths: string[]) => void,
): Promise<UnlistenFn> {
  return listen<{ paths: string[] }>('workspace://changed', (event) =>
    handler(event.payload.paths),
  );
}

export function onRunOutput(handler: (event: RunOutputEvent) => void): Promise<UnlistenFn> {
  return listen<RunOutputEvent>('run://output', (event) => handler(event.payload));
}

export function onRunExit(handler: (event: RunExitEvent) => void): Promise<UnlistenFn> {
  return listen<RunExitEvent>('run://exit', (event) => handler(event.payload));
}

export function onLspDiagnostics(
  handler: (event: LspDiagnosticBatch) => void,
): Promise<UnlistenFn> {
  return listen<LspDiagnosticBatch>('lsp://diagnostics', (event) => handler(event.payload));
}

export function onLspOutput(
  handler: (language: string, data: string) => void,
): Promise<UnlistenFn> {
  return listen<{ language: string; data: string }>('lsp://output', (event) =>
    handler(event.payload.language, event.payload.data),
  );
}
