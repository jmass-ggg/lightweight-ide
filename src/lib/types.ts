export interface WorkspaceInfo {
  root: string;
  name: string;
  gitBranch: string | null;
}

export interface FileEntry {
  name: string;
  path: string;
  isDir: boolean;
  size: number;
  gitStatus?: 'modified' | 'added' | 'deleted' | string | null;
}

export interface DirectoryPage {
  entries: FileEntry[];
  nextOffset: number | null;
}

export interface EditorTab {
  path: string | null;
  name: string;
  content: string;
  savedContent: string;
  dirty: boolean;
  cursor: number;
  language: string;
  externalChange: boolean;
}

export interface CursorPosition {
  line: number;
  column: number;
}

export type ThemeName = 'dark' | 'light';

export interface CommandTemplate {
  program: string;
  args: string[];
}

export interface CustomRun {
  name: string;
  extensions: string[];
  build: CommandTemplate | null;
  run: CommandTemplate;
}

export interface AppSettings {
  theme: ThemeName;
  fontSize: number;
  explorerWidth: number;
  agentWidth: number;
  bottomHeight: number;
  customRuns: CustomRun[];
  extraIgnoredDirectories: string[];
  showHiddenFiles: boolean;
  showGeneratedDirectories: boolean;
  customCommands: Record<string, string>;
  lspIdleSeconds: number;
}

export interface AgentAvailability {
  id: 'claude' | 'codex' | 'gemini';
  label: string;
  installed: boolean;
  commandPath: string | null;
  installationHint: string;
}

export interface TerminalSession {
  id: string;
  kind: 'shell' | 'agent';
  group?: string;
  agentId: string | null;
  title: string;
  cwd: string;
  state: 'running' | 'stopped' | 'closed';
  cols: number;
  rows: number;
  processId: number | null;
}

export type TerminalInfo = TerminalSession;

export interface LspPosition {
  line: number;
  character: number;
}

export interface LspRange {
  start: LspPosition;
  end: LspPosition;
}

export interface LspDiagnostic {
  range: LspRange;
  severity: number | null;
  message: string;
  source: string | null;
  code: string | number | null;
}

export interface EditorDiagnostic extends LspDiagnostic {
  path: string;
  language: string;
  version: number | null;
  lsp: true;
}

export interface LspDiagnosticBatch {
  path: string;
  language: string;
  version: number | null;
  diagnostics: LspDiagnostic[];
}

export interface ProblemItem {
  id: string;
  path: string;
  line: number;
  column: number;
  endLine: number;
  endColumn: number;
  severity: 'error' | 'warning' | 'info' | 'hint';
  message: string;
  source: string;
  language: string;
  origin: 'lsp' | 'compiler';
  version?: number;
  lspDiagnostic?: LspDiagnostic;
}

export interface LspServerStatus {
  language: string;
  label: string;
  installed: boolean;
  commandPath: string | null;
  installationHint: string;
}

export interface LspTextChange {
  range: LspRange;
  text: string;
}

export interface BuildDiagnostic {
  path: string;
  line: number;
  column: number;
  severity: 'error' | 'warning';
  message: string;
  source: string;
}

export interface ProcessMetrics {
  nativeProcessRssKb: number | null;
  platform: string;
}

export interface RunOutputEvent {
  runId: string;
  stage: string;
  stream: string;
  data: string;
}

export interface RunExitEvent {
  runId: string;
  exitCode: number;
  cancelled: boolean;
}

export interface TerminalOutputEvent {
  sessionId: string;
  data: string;
}

export interface TerminalExitEvent {
  sessionId: string;
  exitCode: number;
}

export interface AppErrorPayload {
  code?: string;
  message?: string;
}
