import type {
  BuildDiagnostic,
  LspDiagnostic,
  LspPosition,
  LspRange,
  ProblemItem,
} from './types';

export function lspPosition(line: number, column: number): LspPosition {
  return { line: Math.max(0, line - 1), character: Math.max(0, column - 1) };
}

export function severityForLsp(value: number | null): ProblemItem['severity'] {
  switch (value) {
    case 1:
      return 'error';
    case 2:
      return 'warning';
    case 3:
      return 'info';
    case 4:
      return 'hint';
    default:
      return 'info';
  }
}

export function offsetForPosition(document: string, position: LspPosition): number {
  const boundedLine = Math.max(0, position.line);
  let offset = 0;
  for (let line = 0; line < boundedLine; line += 1) {
    const nextNewline = document.indexOf('\n', offset);
    if (nextNewline < 0) return document.length;
    offset = nextNewline + 1;
  }
  const end = document.indexOf('\n', offset);
  const lineEnd = end < 0 ? document.length : end;
  const slice = document.slice(offset, lineEnd);
  const utf16Column = Math.max(0, position.character);
  return offset + Math.min(utf16Column, slice.length);
}

export function rangeForProblem(problem: ProblemItem): LspRange {
  return {
    start: { line: Math.max(0, problem.line - 1), character: Math.max(0, problem.column - 1) },
    end: { line: Math.max(0, problem.endLine - 1), character: Math.max(0, problem.endColumn - 1) },
  };
}

export function mapLspDiagnostic(
  path: string,
  language: string,
  diagnostic: LspDiagnostic,
  version: number | null,
): ProblemItem {
  const source = diagnostic.source || language;
  return {
    id: `lsp:${path}:${diagnostic.range.start.line}:${diagnostic.range.start.character}:${source}:${diagnostic.message}`,
    path,
    line: diagnostic.range.start.line + 1,
    column: diagnostic.range.start.character + 1,
    endLine: diagnostic.range.end.line + 1,
    endColumn: diagnostic.range.end.character + 1,
    severity: severityForLsp(diagnostic.severity),
    message: diagnostic.message,
    source,
    language,
    origin: 'lsp',
    version: version ?? undefined,
    lspDiagnostic: diagnostic,
  };
}

export function mapBuildDiagnostic(
  path: string,
  line: number,
  column: number,
  severity: 'error' | 'warning',
  message: string,
  source = 'compiler',
): ProblemItem {
  return {
    id: `build:${path}:${line}:${column}:${source}:${message}`,
    path,
    line,
    column,
    endLine: line,
    endColumn: column + 1,
    severity,
    message,
    source,
    language: '',
    origin: 'compiler',
  };
}

/**
 * Retains partial lines between process-output events so diagnostics split
 * across PTY/pipe chunks are parsed once the terminating newline arrives.
 */
export class CompilerDiagnosticStream {
  private pending = '';
  private rustSeverity: BuildDiagnostic['severity'] | null = null;
  private pythonLocation: { path: string; line: number } | null = null;

  constructor(private readonly source = 'Build') {}

  push(chunk: string): BuildDiagnostic[] {
    this.pending += chunk;
    const lines = this.pending.split(/\r\n|\n|\r/);
    this.pending = lines.pop() || '';
    return lines.flatMap((line) => this.parseLine(line));
  }

  flush(): BuildDiagnostic[] {
    if (!this.pending) return [];
    const line = this.pending;
    this.pending = '';
    return this.parseLine(line);
  }

  private parseLine(line: string): BuildDiagnostic[] {
    const rustHeader = line.match(/^\s*(error|warning)(?:\[[^\]]+\])?:/);
    if (rustHeader) this.rustSeverity = rustHeader[1] === 'warning' ? 'warning' : 'error';

    const gcc = line.match(
      /^(.*):(\d+):(\d+):\s*(fatal error|error|warning|note):\s*(.*)$/,
    );
    if (gcc) {
      const [, path, row, column, rawSeverity, message] = gcc;
      if (rawSeverity === 'note') return [];
      return [this.create(path, row, column, rawSeverity === 'warning' ? 'warning' : 'error', message)];
    }

    const msvc = line.match(
      /^(.*)\((\d+),(\d+)\):\s*(fatal error|error|warning)\s*(?:[A-Za-z]+\d+:)?\s*(.*)$/,
    );
    if (msvc) {
      const [, path, row, column, rawSeverity, message] = msvc;
      return [this.create(path, row, column, rawSeverity === 'warning' ? 'warning' : 'error', message)];
    }

    const javac = line.match(/^(.*):(\d+):\s*(error|warning):\s*(.*)$/);
    if (javac) {
      const [, path, row, rawSeverity, message] = javac;
      return [this.create(path, row, '1', rawSeverity === 'warning' ? 'warning' : 'error', message)];
    }

    const go = line.match(/^(.*):(\d+):(\d+):\s*(.+)$/);
    if (go) {
      const [, path, row, column, message] = go;
      return [this.create(path, row, column, 'error', message)];
    }

    const rustLocation = line.match(/^\s*-->\s+(.+):(\d+):(\d+)\s*$/);
    if (rustLocation) {
      const [, path, row, column] = rustLocation;
      const severity = this.rustSeverity || 'error';
      this.rustSeverity = null;
      return [this.create(path, row, column, severity, 'Rust compiler diagnostic')];
    }

    const pythonFile = line.match(/^\s*File "(.+)", line (\d+)(?:, .*)?$/);
    if (pythonFile) {
      this.pythonLocation = { path: pythonFile[1], line: Number(pythonFile[2]) };
      return [];
    }
    const pythonError = line.match(
      /^\s*(SyntaxError|NameError|TypeError|ImportError|ModuleNotFoundError|IndentationError|AttributeError|ValueError):\s*(.*)$/,
    );
    if (pythonError && this.pythonLocation) {
      const location = this.pythonLocation;
      this.pythonLocation = null;
      return [this.create(location.path, String(location.line), '1', 'error', `${pythonError[1]}: ${pythonError[2]}`)];
    }

    return [];
  }

  private create(
    path: string,
    row: string,
    column: string,
    severity: BuildDiagnostic['severity'],
    message: string,
  ): BuildDiagnostic {
    return {
      path,
      line: Number(row),
      column: Number(column),
      severity,
      message,
      source: this.source,
    };
  }
}

export function parseCompilerDiagnostics(data: string, source = 'Build'): BuildDiagnostic[] {
  const stream = new CompilerDiagnosticStream(source);
  return [...stream.push(data), ...stream.flush()];
}

export function mergeProblems(
  existing: ProblemItem[],
  incoming: ProblemItem[],
): ProblemItem[] {
  const byId = new Map<string, ProblemItem>();
  for (const item of [...existing, ...incoming]) {
    const key = [
      item.path,
      item.line,
      item.column,
      item.endLine,
      item.endColumn,
      item.severity,
      item.message.trim().replace(/\s+/g, ' '),
    ].join('\0');
    const previous = byId.get(key);
    if (!previous || (item.origin === 'lsp' && previous.origin !== 'lsp')) byId.set(key, item);
  }
  return [...byId.values()].sort(
    (a, b) =>
      a.path.localeCompare(b.path) ||
      a.line - b.line ||
      a.column - b.column ||
      a.severity.localeCompare(b.severity),
  );
}

export function replaceProblemsForPath(
  existing: ProblemItem[],
  path: string,
  incoming: ProblemItem[],
  shouldReplace: (item: ProblemItem) => boolean,
): ProblemItem[] {
  return mergeProblems(
    existing.filter((item) => item.path !== path || !shouldReplace(item)),
    incoming,
  );
}
