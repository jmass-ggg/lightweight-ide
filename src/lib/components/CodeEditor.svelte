<script lang="ts">
  import { onMount } from 'svelte';
  import {
    EditorState,
    Compartment,
    RangeSetBuilder,
    RangeSet,
    StateEffect,
    StateField,
  } from '@codemirror/state';
  import {
    bracketMatching,
    HighlightStyle,
    foldGutter,
    foldKeymap,
    indentOnInput,
    indentUnit,
    syntaxHighlighting,
  } from '@codemirror/language';
  import {
    defaultKeymap,
    history,
    historyKeymap,
    indentWithTab,
  } from '@codemirror/commands';
  import {
    acceptCompletion,
    autocompletion,
    closeBrackets,
    closeBracketsKeymap,
    CompletionContext,
    insertCompletionText,
    pickedCompletion,
    snippet,
    snippetCompletion,
    startCompletion,
    type Completion,
    type CompletionSource,
  } from '@codemirror/autocomplete';
  import {
  EditorView,
  Decoration,
  GutterMarker,
  gutterLineClass,
  hoverTooltip,
    keymap,
    lineNumbers,
    gutter,
    highlightActiveLine,
    highlightActiveLineGutter,
    showTooltip,
    type Tooltip,
  } from '@codemirror/view';
  import { tags as syntaxTags } from '@lezer/highlight';
  import { openSearchPanel, searchKeymap } from '@codemirror/search';
  import {
    setDiagnostics,
    lintGutter,
    type Diagnostic,
  } from '@codemirror/lint';
  import { api } from '../api';
  import { lspLanguageForPath, loadLanguage } from '../languages';
  import { lspPosition, offsetForPosition } from '../lsp';
  import type {
    CursorPosition,
    EditorTab,
    LspRange,
    ProblemItem,
    ThemeName,
  } from '../types';

  let {
    file,
    fontSize = 14,
    theme = 'dark',
    findRequest = 0,
    replaceRequest = 0,
    diagnosticBatch = [],
    openDocuments = [],
    onChange = () => {},
    onCursor = () => {},
    onProblems = () => {},
    onApplyWorkspaceChanges = async () => {},
    onServerStatus = () => {},
    onGoTo = () => {},
    onQuickFix = () => {},
  }: {
    file: EditorTab;
    fontSize?: number;
    theme?: ThemeName;
    findRequest?: number;
    replaceRequest?: number;
    diagnosticBatch?: ProblemItem[];
    openDocuments?: Array<[string, string]>;
    onChange?: (path: string | null, content: string) => void;
    onCursor?: (path: string | null, cursor: number, position: CursorPosition) => void;
    onProblems?: (items: ProblemItem[]) => void;
    onApplyWorkspaceChanges?: (changes: Array<[string, string]>) => Promise<void>;
    onServerStatus?: (language: string, status: string, hint?: string) => void;
    onGoTo?: (path: string, line: number, column: number) => void;
    onQuickFix?: (problem: ProblemItem, actions: unknown[]) => void;
  } = $props();

  let host: HTMLDivElement;
  let view = $state<EditorView | null>(null);
  let activePath: string | null = null;
  let activeLanguage = '';
  let appliedContent = '';
  let applyingExternalChange = false;
  let languageGeneration = 0;
  let documentVersion = 1;
  let lastFindRequest = $state(0);
  let lastReplaceRequest = $state(0);
  let latestDiagnostics = $state<ProblemItem[]>([]);
  let diagnosticSignature = $state('');
  let signatureHelp = '';
  let signatureTimer: ReturnType<typeof setTimeout> | undefined;
  let lspQueue: Promise<void> = Promise.resolve();
  let lspOpenTask: Promise<void> = Promise.resolve();
  let lspOpenPath = '';
  let lspOpenPending = false;
  const languageSlot = new Compartment();
  const indentationSlot = new Compartment();
  const themeSlot = new Compartment();
  const syntaxSlot = new Compartment();
  const fontSlot = new Compartment();
  const completionSlot = new Compartment();
  const hoverSlot = new Compartment();
  const signatureSlot = new Compartment();
  const diagnosticsSlot = new Compartment();

  function syntaxHighlight(themeName: ThemeName) {
    const light = themeName === 'light';
    const colors = light
      ? {
          keyword: '#7042a6',
          type: '#006e9d',
          function: '#185d9e',
          property: '#276d3a',
          string: '#a44722',
          number: '#9a6100',
          comment: '#66717d',
          operator: '#303944',
          meta: '#007f83',
        }
      : {
          keyword: '#c792ea',
          type: '#79c8f2',
          function: '#8ac8ff',
          property: '#a8d7a2',
          string: '#e6a27a',
          number: '#e6bf78',
          comment: '#929eaa',
          operator: '#d1d8e1',
          meta: '#78d8d1',
        };
    return HighlightStyle.define([
      { tag: [syntaxTags.keyword, syntaxTags.controlKeyword, syntaxTags.definitionKeyword, syntaxTags.moduleKeyword], color: colors.keyword },
      { tag: [syntaxTags.typeName, syntaxTags.className, syntaxTags.namespace], color: colors.type },
      { tag: syntaxTags.function(syntaxTags.variableName), color: colors.function },
      { tag: [syntaxTags.propertyName, syntaxTags.attributeName], color: colors.property },
      { tag: [syntaxTags.string, syntaxTags.docString, syntaxTags.character], color: colors.string },
      { tag: [syntaxTags.number, syntaxTags.bool, syntaxTags.null, syntaxTags.atom], color: colors.number },
      { tag: [syntaxTags.comment, syntaxTags.lineComment, syntaxTags.blockComment], color: colors.comment, fontStyle: 'italic' },
      { tag: [syntaxTags.operator, syntaxTags.operatorKeyword, syntaxTags.punctuation], color: colors.operator },
      { tag: [syntaxTags.meta, syntaxTags.annotation], color: colors.meta },
      { tag: syntaxTags.heading, color: colors.type, fontWeight: '700' },
      { tag: syntaxTags.link, color: colors.meta, textDecoration: 'underline' },
    ]);
  }

  function enqueueLsp(task: () => Promise<void>): Promise<void> {
    const next = lspQueue.then(task, task);
    lspQueue = next.catch(() => {});
    return next;
  }

  async function ensureLspReady(path: string, language: string): Promise<boolean> {
    if (lspOpenPath === path && lspOpenPending) await lspOpenTask;
    return path === activePath && language === activeLanguage && !lspOpenPending;
  }
  const lineDecorationEffect = StateEffect.define<RangeSet<Decoration>>();
  const lineNumberClassEffect = StateEffect.define<RangeSet<GutterMarker>>();
  const lineDecorationField = StateField.define<RangeSet<Decoration>>({
    create: () => Decoration.none,
    update(value, transaction) {
      for (const effect of transaction.effects) {
        if (effect.is(lineDecorationEffect)) return effect.value;
      }
      return transaction.docChanged ? value.map(transaction.changes) : value;
    },
    provide: (field) => EditorView.decorations.from(field),
  });
  const lineNumberClassField = StateField.define<RangeSet<GutterMarker>>({
    create: () => RangeSet.empty,
    update(value, transaction) {
      for (const effect of transaction.effects) {
        if (effect.is(lineNumberClassEffect)) return effect.value;
      }
      return transaction.docChanged ? value.map(transaction.changes) : value;
    },
    provide: (field) => gutterLineClass.from(field),
  });
  let lspGeneration = 0;

  class ProblemLineMarker extends GutterMarker {
    tone: string;
    problem: ProblemItem | null;
    onQuickFix: (() => void) | null;
    constructor(tone: string, problem: ProblemItem | null, onQuickFix: (() => void) | null) {
      super();
      this.tone = tone;
      this.problem = problem;
      this.onQuickFix = onQuickFix;
    }
    toDOM() {
      const marker = document.createElement('span');
      marker.className = `cm-problem-gutter cm-problem-${this.tone}`;
      const severity = document.createElement('span');
      severity.textContent = this.tone === 'error' ? '●' : this.tone === 'warning' ? '▲' : '·';
      marker.appendChild(severity);
      if (this.problem && this.onQuickFix) {
        const button = document.createElement('button');
        button.className = 'cm-quickfix-gutter-button';
        button.type = 'button';
        button.title = 'Show available code actions';
        button.setAttribute('aria-label', 'Show available code actions');
        button.textContent = '✣';
        button.addEventListener('mousedown', (event) => {
          event.preventDefault();
          event.stopPropagation();
        });
        button.addEventListener('click', (event) => {
          event.preventDefault();
          event.stopPropagation();
          this.onQuickFix?.();
        });
        marker.appendChild(button);
      }
      return marker;
    }
    eq(other: GutterMarker) {
      return other instanceof ProblemLineMarker &&
        other.tone === this.tone &&
        other.problem?.id === this.problem?.id;
    }
  }

  class ProblemLineClass extends GutterMarker {
    readonly elementClass: string;
    constructor(tone: string) {
      super();
      this.elementClass = `cm-problem-line-number cm-problem-${tone}`;
    }
    eq(other: GutterMarker) {
      return other instanceof ProblemLineClass && other.elementClass === this.elementClass;
    }
  }

  function editorTheme(currentTheme: ThemeName) {
    const light = currentTheme === 'light';
    return EditorView.theme(
      {
        '&': {
          height: '100%',
          color: light ? '#20242b' : '#d8dce3',
          backgroundColor: light ? '#f8f9fb' : '#181c22',
          fontSize: `${fontSize}px`,
        },
        '.cm-scroller': {
          fontFamily: '"JetBrains Mono", "Cascadia Code", "SFMono-Regular", Consolas, monospace',
          lineHeight: '1.58',
          overflow: 'auto',
        },
        '.cm-content': { caretColor: light ? '#007e83' : '#78d8d1', padding: '8px 0 28px' },
        '.cm-line': { padding: '0 16px' },
        '.cm-gutters': {
          backgroundColor: light ? '#f1f3f6' : '#181c22',
          color: light ? '#8a929d' : '#626a76',
          border: 'none',
          borderRight: `1px solid ${light ? '#e4e7ec' : '#2b323b'}`,
          paddingRight: '7px',
        },
        '.cm-activeLine': { backgroundColor: light ? '#eff4f7' : '#20262d' },
        '.cm-activeLineGutter': {
          color: light ? '#434d5a' : '#aab2bd',
          backgroundColor: light ? '#eff4f7' : '#20262d',
        },
        '.cm-cursor, .cm-dropCursor': { borderLeftColor: light ? '#007e83' : '#78d8d1' },
        '.cm-selectionBackground, ::selection': {
          backgroundColor: light ? '#b8e5e4 !important' : '#284448 !important',
        },
        '.cm-search': {
          backgroundColor: light ? '#ffffff' : '#20252c',
          color: light ? '#20242b' : '#d8dce3',
          borderBottom: `1px solid ${light ? '#d8dde4' : '#303740'}`,
        },
        '.cm-search input': {
          backgroundColor: light ? '#fff' : '#171a1f',
          color: light ? '#20242b' : '#d8dce3',
          border: `1px solid ${light ? '#cbd1d9' : '#3b424c'}`,
        },
        '.cm-search button': {
          color: light ? '#3b4652' : '#bdc5d0',
          backgroundColor: light ? '#f2f4f7' : '#2a3038',
          border: `1px solid ${light ? '#d6dbe2' : '#3b424c'}`,
        },
      },
      { dark: !light },
    );
  }

  function fontTheme() {
    return EditorView.theme({ '&': { fontSize: `${fontSize}px` } });
  }

  function positionFor(doc: string, offset: number): CursorPosition {
    const bounded = Math.max(0, Math.min(offset, doc.length));
    const lines = doc.slice(0, bounded).split('\n');
    return { line: lines.length, column: lines[lines.length - 1].length + 1 };
  }

  function toLspPosition(doc: string, offset: number) {
    const position = positionFor(doc, offset);
    return lspPosition(position.line, position.column);
  }

  function toLspRange(doc: string, from: number, to: number): LspRange {
    return { start: toLspPosition(doc, from), end: toLspPosition(doc, to) };
  }

  function markdownText(value: unknown): string {
    if (typeof value === 'string') return value;
    if (Array.isArray(value)) {
      return value
        .map((part) =>
          typeof part === 'string'
            ? part
            : (part as { value?: string })?.value || '',
        )
        .join('\n');
    }
    if (value && typeof value === 'object' && 'value' in value) {
      return String((value as { value: unknown }).value);
    }
    return '';
  }

  function lspCompletions(): CompletionSource {
    return async (context: CompletionContext) => {
      if (!activePath || !activeLanguage) return null;
      const word = context.matchBefore(/[\w$.:<>-]*/);
      if ((!word || word.from === word.to) && !context.explicit) return null;
      const path = activePath;
      const language = activeLanguage;
      const requestToken = `${path}:${Date.now()}:${Math.random()}`;
      const previousCharacter = context.pos > 0
        ? context.state.sliceDoc(context.pos - 1, context.pos)
        : '';
      const triggerCharacters: Record<string, string[]> = {
        cpp: ['.', ':', '>'],
        rust: ['.', ':'],
        python: ['.'],
        javascript: ['.', '"', "'", '/', '@', '<'],
        typescript: ['.', '"', "'", '/', '@', '<'],
      };
      const triggerCharacter = triggerCharacters[language]?.includes(previousCharacter)
        ? previousCharacter
        : undefined;
      context.addEventListener(
        'abort',
        () => void api.lspCancelRequest(requestToken).catch(() => {}),
        { onDocChange: true },
      );
      try {
        if (!(await ensureLspReady(path, language))) return null;
        const response = await api.lspCompletion(
          language,
          path,
          toLspPosition(context.state.doc.toString(), context.pos),
          requestToken,
          triggerCharacter,
        );
        if (context.aborted || path !== activePath || language !== activeLanguage) return null;
        const list = Array.isArray(response)
          ? response
          : (response as { items?: unknown[] } | null)?.items || [];
        const options = list.flatMap((raw) => {
          if (!raw || typeof raw !== 'object') return [];
          const item = raw as Record<string, unknown>;
          const label = String(item.label || '');
          if (!label) return [];
          const textEdit = item.textEdit as
            | { range?: LspRange; insert?: LspRange; replace?: LspRange; newText?: string }
            | undefined;
          const insertText = String(textEdit?.newText ?? item.insertText ?? label);
          const additionalTextEdits = Array.isArray(item.additionalTextEdits)
            ? item.additionalTextEdits as Array<{ range: LspRange; newText: string }>
            : [];
          const documentation =
            typeof item.documentation === 'string'
              ? item.documentation
              : (item.documentation as { value?: string } | undefined)?.value;
          let completion: Completion = {
            label,
            detail: String(item.detail || ''),
            type: completionKind(Number(item.kind)),
            info: documentation || undefined,
            boost: item.preselect === true ? 1 : undefined,
          };
          const insertTextFormat = Number(item.insertTextFormat || 1);
          if (insertTextFormat === 2) {
            completion = snippetCompletion(insertText, completion);
          }
          const editRange = textEdit?.replace || textEdit?.range || textEdit?.insert;
          if (editRange || additionalTextEdits.length) {
            completion.apply = (editor, selected, from, to) => {
              const document = editor.state.doc.toString();
              const start = editRange ? offsetForPosition(document, editRange.start) : from;
              const end = editRange ? offsetForPosition(document, editRange.end) : to;
              const extraChanges = additionalTextEdits
                .map((edit) => ({
                  from: offsetForPosition(document, edit.range.start),
                  to: offsetForPosition(document, edit.range.end),
                  insert: edit.newText,
                }))
                .filter((edit) => edit.from <= edit.to && (edit.to <= start || edit.from >= end));
              const adjustedOffset = (offset: number) =>
                offset + extraChanges
                  .filter((edit) => edit.to <= offset)
                  .reduce((shift, edit) => shift + edit.insert.length - (edit.to - edit.from), 0);
              if (insertTextFormat === 2) {
                if (extraChanges.length) {
                  editor.dispatch({
                    changes: extraChanges
                      .sort((left, right) => left.from - right.from)
                      .map((edit) => ({ from: edit.from, to: edit.to, insert: edit.insert })),
                  });
                }
                snippet(insertText)(editor, selected, adjustedOffset(start), adjustedOffset(end));
              } else {
                if (extraChanges.length) {
                  const changes = [
                    ...extraChanges,
                    { from: start, to: end, insert: insertText },
                  ].sort((left, right) => left.from - right.from);
                  const shiftBefore = extraChanges
                    .filter((edit) => edit.to <= start)
                    .reduce((shift, edit) => shift + edit.insert.length - (edit.to - edit.from), 0);
                  editor.dispatch({
                    changes,
                    selection: { anchor: start + shiftBefore + insertText.length },
                    annotations: pickedCompletion.of(selected),
                  });
                } else {
                  editor.dispatch(insertCompletionText(editor.state, insertText, start, end));
                }
              }
            };
          } else if (insertTextFormat !== 2) {
            completion.apply = insertText;
          }
          return [completion];
        });
        if (!options.length) return null;
        return { from: word?.from ?? context.pos, options, validFor: /^[\w$.:<>-]*$/ };
      } catch (error) {
        if (!context.aborted) {
          onServerStatus(language, 'error', error instanceof Error ? error.message : String(error));
        }
        return null;
      }
    };
  }

  function completionExtension(language: string) {
    return autocompletion({
      activateOnTyping: true,
      maxRenderedOptions: 80,
      override: language ? [lspCompletions()] : [],
    });
  }

  function completionKind(kind: number): string {
    const kinds: Record<number, string> = {
      2: 'method', 3: 'function', 4: 'constructor', 5: 'field', 6: 'variable',
      7: 'class', 8: 'interface', 9: 'module', 10: 'property', 12: 'keyword',
      13: 'snippet', 14: 'color', 15: 'file', 17: 'constant', 19: 'enum',
      22: 'struct', 25: 'type',
    };
    return kinds[kind] || 'text';
  }

  function indentationFor(path: string | null) {
    const extension = path?.split('.').pop()?.toLowerCase() || '';
    const size = ['rs', 'c', 'h', 'cc', 'cpp', 'cxx', 'hpp', 'java', 'py'].includes(extension)
      ? 4
      : 2;
    return indentUnit.of(' '.repeat(size));
  }

  function signatureTooltipExtension() {
    return signatureHelp
      ? showTooltip.of({
          pos: view?.state.selection.main.head || 0,
          above: true,
          create() {
            const dom = document.createElement('div');
            dom.className = 'cm-signature-tooltip';
            dom.textContent = signatureHelp;
            return { dom };
          },
        })
      : [];
  }

  async function requestSignature() {
    if (!view || !activePath || !activeLanguage) return;
    const path = activePath;
    const language = activeLanguage;
    try {
      if (!(await ensureLspReady(path, language)) || !view) return;
      const result = (await api.lspSignatureHelp(
        language,
        path,
        toLspPosition(view.state.doc.toString(), view.state.selection.main.head),
      )) as {
        signatures?: Array<{ label?: string; documentation?: unknown }>;
        activeSignature?: number;
      };
      const active = result.signatures?.[result.activeSignature || 0];
      const documentation =
        typeof active?.documentation === 'string'
          ? active.documentation
          : (active?.documentation as { value?: string } | undefined)?.value || '';
      signatureHelp = [active?.label, documentation].filter(Boolean).join('\n');
      view.dispatch({ effects: signatureSlot.reconfigure(signatureTooltipExtension()) });
    } catch {
      signatureHelp = '';
      view.dispatch({ effects: signatureSlot.reconfigure([]) });
    }
  }

  async function goToDefinition() {
    if (!view || !activePath || !activeLanguage) return false;
    const path = activePath;
    const language = activeLanguage;
    try {
      if (!(await ensureLspReady(path, language)) || !view) return false;
      const result = await api.lspDefinition(
        language,
        path,
        toLspPosition(view.state.doc.toString(), view.state.selection.main.head),
      );
      const location = Array.isArray(result) ? result[0] : result;
      const value = location as {
        uri?: string;
        targetUri?: string;
        range?: LspRange;
        targetSelectionRange?: LspRange;
      };
      const uri = value?.targetUri || value?.uri;
      const range = value?.targetSelectionRange || value?.range;
      if (!uri || !range) return false;
      const targetPath = decodeURIComponent(new URL(uri).pathname);
      onGoTo(targetPath, range.start.line + 1, range.start.character + 1);
      return true;
    } catch (error) {
      onServerStatus(language, 'error', error instanceof Error ? error.message : String(error));
      return true;
    }
  }

  async function getActions(problem: ProblemItem, from: number, to: number) {
    if (!activePath || !activeLanguage || problem.path !== activePath || !view) return;
    const path = activePath;
    const language = activeLanguage;
    try {
      if (!(await ensureLspReady(path, language)) || !view) return;
      const response = await api.lspCodeActions(
        language,
        path,
        toLspRange(view.state.doc.toString(), from, to),
        problem.lspDiagnostic ? [problem.lspDiagnostic] : [],
      );
      if (response.length) onQuickFix(problem, response);
    } catch (error) {
      onServerStatus(activeLanguage, 'error', error instanceof Error ? error.message : String(error));
    }
  }

  function installDiagnostics(items: ProblemItem[]) {
    if (!view) return;
    const doc = view.state.doc.toString();
    const mapped: Diagnostic[] = items.map((problem) => {
      const from = offsetForPosition(doc, {
        line: Math.max(0, problem.line - 1),
        character: Math.max(0, problem.column - 1),
      });
      const to = Math.max(
        from,
        offsetForPosition(doc, {
          line: Math.max(0, problem.endLine - 1),
          character: Math.max(0, problem.endColumn - 1),
        }),
      );
      return {
        from,
        to,
        severity: problem.severity === 'hint' ? 'hint' : problem.severity,
        source: problem.source,
        message: `${problem.message}\n${problem.path}:${problem.line}:${problem.column} · ${problem.source}`,
        markClass: problem.severity === 'info' ? 'cm-lumen-info' : undefined,
        actions: problem.lspDiagnostic
          ? [{ name: 'Quick Fix…', apply: (_editor, start, end) => void getActions(problem, start, end) }]
          : undefined,
      };
    });
    view.dispatch(setDiagnostics(view.state, mapped));
    const lineBuilder = new RangeSetBuilder<GutterMarker>();
    const lineDecorations = new RangeSetBuilder<Decoration>();
    const lineNumberClasses = new RangeSetBuilder<GutterMarker>();
    const lines = new Map<number, { tone: ProblemItem['severity']; quickFix?: ProblemItem }>();
    for (const problem of items) {
      const line = Math.max(1, Math.min(view.state.doc.lines, problem.line));
      const previous = lines.get(line);
      if (!previous) {
        lines.set(line, {
          tone: problem.severity,
          quickFix: problem.lspDiagnostic ? problem : undefined,
        });
      } else {
        if (severityRank(problem.severity) < severityRank(previous.tone)) previous.tone = problem.severity;
        if (!previous.quickFix && problem.lspDiagnostic) previous.quickFix = problem;
      }
    }
    for (const [lineNumber, marker] of [...lines.entries()].sort((a, b) => a[0] - b[0])) {
      const line = view.state.doc.line(lineNumber);
      lineBuilder.add(
        line.from,
        line.from,
        new ProblemLineMarker(
          marker.tone,
          marker.quickFix || null,
          marker.quickFix
            ? () => void getActions(marker.quickFix!, line.from, line.to)
            : null,
        ),
      );
      lineNumberClasses.add(line.from, line.from, new ProblemLineClass(marker.tone));
      lineDecorations.add(
        line.from,
        line.from,
        Decoration.line({ class: `cm-line-has-${marker.tone}` }),
      );
    }
    const markers = lineBuilder.finish();
    const numberClasses = lineNumberClasses.finish();
    const decorations = lineDecorations.finish();
    view.dispatch({
      effects: [
        diagnosticsSlot.reconfigure([
          lintGutter(),
          gutter({
            class: 'cm-problem-gutter-wrap',
            markers: () => markers,
            lineMarkerChange: () => true,
          }),
        ]),
        lineDecorationEffect.of(decorations),
        lineNumberClassEffect.of(numberClasses),
      ],
    });
    onProblems(items);
  }

  function severityRank(severity: ProblemItem['severity']): number {
    return severity === 'error' ? 0 : severity === 'warning' ? 1 : severity === 'info' ? 2 : 3;
  }

  async function openLsp(path: string, language: string, text: string) {
    const generation = ++lspGeneration;
    lspOpenPath = path;
    lspOpenPending = true;
    const task = enqueueLsp(async () => {
      const status = await api.lspOpenDocument(language, path, text, documentVersion);
      if (generation !== lspGeneration || path !== activePath || language !== activeLanguage) return;
      onServerStatus(language, status.installed ? 'ready' : 'missing', status.installationHint);

      let synchronizedText = text;
      while (generation === lspGeneration && path === activePath && view) {
        const latestText = view.state.doc.toString();
        if (latestText === synchronizedText) break;
        await api.lspChangeDocument(
          language,
          path,
          documentVersion,
          [{ range: toLspRange(synchronizedText, 0, synchronizedText.length), text: latestText }],
          latestText,
        );
        synchronizedText = latestText;
      }
    });
    lspOpenTask = task
      .catch((error) => {
        if (generation === lspGeneration) {
          onServerStatus(language, 'error', error instanceof Error ? error.message : String(error));
        }
      })
      .finally(() => {
        if (generation === lspGeneration) lspOpenPending = false;
      });
    await lspOpenTask;
  }

  function closeLsp(path: string, language: string) {
    if (lspOpenPath === path) {
      lspGeneration += 1;
      lspOpenPending = false;
    }
    void enqueueLsp(() => api.lspCloseDocument(language, path)).catch(() => {});
  }

  async function setLanguage(path: string | null) {
    if (!view) return;
    const generation = ++languageGeneration;
    const extension = path ? await loadLanguage(path) : null;
    if (!view || generation !== languageGeneration) return;
    view.dispatch({ effects: languageSlot.reconfigure(extension ?? []) });
  }

  function hoverExtension() {
    return hoverTooltip(async (editor, pos) => {
      if (!activePath || !activeLanguage) return null;
      const path = activePath;
      const language = activeLanguage;
      if (!(await ensureLspReady(path, language))) return null;
      const result = (await api.lspHover(language, path, toLspPosition(editor.state.doc.toString(), pos))) as {
        contents?: unknown;
        range?: LspRange;
      };
      if (path !== activePath || language !== activeLanguage) return null;
      const content = result?.contents;
      const text = typeof content === 'string'
        ? content
        : Array.isArray(content)
          ? content.map((item) => typeof item === 'string' ? item : (item as { value?: string })?.value || '').join('\n')
          : (content as { value?: string } | undefined)?.value || '';
      if (!text) return null;
      return {
        pos: result.range ? offsetForPosition(editor.state.doc.toString(), result.range.start) : pos,
        end: result.range ? offsetForPosition(editor.state.doc.toString(), result.range.end) : pos,
        create() {
          const dom = document.createElement('div');
          dom.className = 'cm-lsp-hover';
          dom.textContent = text;
          return { dom };
        },
      };
    }, { hoverTime: 450, hideOnChange: true });
  }

  function notifyCursor() {
    if (!view) return;
    const head = view.state.selection.main.head;
    onCursor(activePath, head, positionFor(view.state.doc.toString(), head));
  }

  function find() {
    if (view) {
      openSearchPanel(view);
      view.focus();
    }
  }

  function replace() {
    if (view) {
      openSearchPanel(view);
      view.focus();
    }
  }

  export async function applyCodeAction(problem: ProblemItem, action: unknown) {
    if (!activeLanguage || problem.path !== activePath) return;
    if (!window.confirm('Apply this language server code action?')) return;
    try {
      const changes = await api.lspApplyCodeAction(
        activeLanguage,
        action,
        openDocuments,
      );
      if (!changes.length) return;
      const otherChanges: Array<[string, string]> = [];
      for (const [path, content] of changes) {
        if (path === activePath && view) {
          view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: content } });
        } else {
          otherChanges.push([path, content]);
        }
      }
      if (otherChanges.length) await onApplyWorkspaceChanges(otherChanges);
    } catch (error) {
      onServerStatus(activeLanguage, 'error', error instanceof Error ? error.message : String(error));
    }
  }

  export async function navigateTo(
    line: number,
    column = 1,
    endLine = line,
    endColumn = column + 1,
  ) {
    if (!view) return;
    const doc = view.state.doc.toString();
    const position = offsetForPosition(doc, {
      line: Math.max(0, line - 1),
      character: Math.max(0, column - 1),
    });
    const end = Math.max(
      position,
      offsetForPosition(doc, {
        line: Math.max(0, endLine - 1),
        character: Math.max(0, endColumn - 1),
      }),
    );
    view.dispatch({
      selection: { anchor: position, head: end },
      scrollIntoView: true,
      effects: EditorView.scrollIntoView(position, { y: 'center' }),
    });
    view.focus();
  }

  export function findInFile() {
    find();
  }

  export function focusEditor() {
    view?.focus();
  }

  export function replaceInFile() {
    replace();
  }

  export async function requestQuickFix(problem: ProblemItem) {
    if (!view) return;
    const from = offsetForPosition(view.state.doc.toString(), {
      line: problem.line - 1,
      character: problem.column - 1,
    });
    const to = offsetForPosition(view.state.doc.toString(), {
      line: problem.endLine - 1,
      character: problem.endColumn - 1,
    });
    await getActions(problem, from, to);
  }

  async function getActiveActions() {
    if (!view || !activePath || !activeLanguage) return;
    const head = view.state.selection.main.head;
    const current = latestDiagnostics.find((problem) => {
      const doc = view!.state.doc.toString();
      const from = offsetForPosition(doc, {
        line: problem.line - 1,
        character: problem.column - 1,
      });
      const to = offsetForPosition(doc, {
        line: problem.endLine - 1,
        character: problem.endColumn - 1,
      });
      return problem.path === activePath && head >= from && head <= Math.max(from, to);
    });
    if (current) await getActions(current, head, head);
  }

  function syncFile(next: EditorTab) {
    if (!view) return;
    const pathChanged = next.path !== activePath;
    const contentChangedExternally = !pathChanged && next.content !== appliedContent;
    if (!pathChanged && !contentChangedExternally) return;
    const oldPath = activePath;
    const oldLanguage = activeLanguage;
    if (oldPath && oldLanguage && pathChanged) {
      closeLsp(oldPath, oldLanguage);
    }
    activePath = next.path;
    activeLanguage = next.path ? lspLanguageForPath(next.path) || '' : '';
    applyingExternalChange = pathChanged;
    documentVersion += 1;
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: next.content },
      selection: { anchor: Math.min(next.cursor, next.content.length) },
    });
    applyingExternalChange = false;
    if (pathChanged) {
      view.dispatch(setDiagnostics(view.state, []));
      view.dispatch({ effects: lineDecorationEffect.of(Decoration.none) });
      view.dispatch({ effects: lineNumberClassEffect.of(RangeSet.empty) });
      void setLanguage(next.path);
      view.dispatch({
        effects: [
          indentationSlot.reconfigure(indentationFor(next.path)),
          completionSlot.reconfigure(completionExtension(activeLanguage)),
          hoverSlot.reconfigure(activeLanguage ? hoverExtension() : []),
          diagnosticsSlot.reconfigure([lintGutter()]),
          lineDecorationEffect.of(Decoration.none),
        ],
      });
    }
    if (activePath && activeLanguage) void openLsp(activePath, activeLanguage, next.content);
    notifyCursor();
  }

  onMount(() => {
    activePath = file.path;
    activeLanguage = file.path ? lspLanguageForPath(file.path) || '' : '';
    appliedContent = file.content;
    const state = EditorState.create({
      doc: file.content,
      extensions: [
        lineNumbers(),
        foldGutter(),
        highlightActiveLineGutter(),
        highlightActiveLine(),
        history(),
        indentOnInput(),
        indentationSlot.of(indentationFor(file.path)),
        bracketMatching(),
        closeBrackets(),
        syntaxSlot.of(syntaxHighlighting(syntaxHighlight(theme), { fallback: true })),
        languageSlot.of([]),
        themeSlot.of(editorTheme(theme)),
        fontSlot.of(fontTheme()),
        completionSlot.of(completionExtension(activeLanguage)),
        hoverSlot.of(activeLanguage ? hoverExtension() : []),
        signatureSlot.of([]),
        diagnosticsSlot.of([lintGutter()]),
        lineDecorationField,
        lineNumberClassField,
        keymap.of([
          { key: 'Mod-Space', run: startCompletion, preventDefault: true },
          { key: 'Mod-Shift-Space', run: () => { void requestSignature(); return true; }, preventDefault: true },
          { key: 'F12', run: () => { void goToDefinition(); return true; } },
          { key: 'Mod-.', run: () => { void getActiveActions(); return true; } },
          { key: 'Tab', run: acceptCompletion },
          { key: 'Mod-f', run: () => { find(); return true; } },
          { key: 'Mod-h', run: () => { replace(); return true; } },
          ...closeBracketsKeymap,
          ...foldKeymap,
          ...searchKeymap,
          ...historyKeymap,
          indentWithTab,
          ...defaultKeymap,
        ]),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            const previous = appliedContent;
            appliedContent = update.state.doc.toString();
            if (!applyingExternalChange) onChange(activePath, appliedContent);
            if (!applyingExternalChange && activePath && activeLanguage) {
              const changes: Array<{ range: LspRange; text: string }> = [];
              update.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
                changes.push({
                  range: toLspRange(previous, fromA, toA),
                  text: inserted.toString(),
                });
              });
              changes.sort((left, right) => {
                const leftOffset = offsetForPosition(previous, left.range.start);
                const rightOffset = offsetForPosition(previous, right.range.start);
                return rightOffset - leftOffset;
              });
              documentVersion += 1;
              if (!lspOpenPending) {
                const path = activePath;
                const language = activeLanguage;
                const version = documentVersion;
                const content = appliedContent;
                void enqueueLsp(() =>
                  api.lspChangeDocument(language, path, version, changes, content),
                ).catch((error) =>
                  onServerStatus(language, 'error', error instanceof Error ? error.message : String(error)),
                );
              }
            }
            signatureHelp = '';
          }
          if (update.selectionSet || update.docChanged) {
            notifyCursor();
            if (signatureTimer) clearTimeout(signatureTimer);
            signatureTimer = setTimeout(() => {
              if (signatureHelp && view) void requestSignature();
            }, 180);
          }
        }),
      ],
    });
    view = new EditorView({ state, parent: host });
    if (activePath && activeLanguage) void openLsp(activePath, activeLanguage, file.content);
    void setLanguage(activePath);
    notifyCursor();

    return () => {
      languageGeneration += 1;
      lspGeneration += 1;
      lspOpenPending = false;
      if (signatureTimer) clearTimeout(signatureTimer);
      if (activePath && activeLanguage) closeLsp(activePath, activeLanguage);
      view?.destroy();
      view = null;
    };
  });

  $effect(() => {
    if (view && diagnosticBatch) {
      const items = diagnosticBatch.filter((item) => item.path === file.path);
      const signature = items
        .map((item) => `${item.id}:${item.version ?? ''}:${item.severity}:${item.message}`)
        .join('|');
      if (signature !== diagnosticSignature) {
        diagnosticSignature = signature;
        latestDiagnostics = items;
        installDiagnostics(items);
      }
    }
  });

  $effect(() => {
    if (view && file) syncFile(file);
  });

  $effect(() => {
    if (view && lastFindRequest !== findRequest) {
      lastFindRequest = findRequest;
      find();
    }
  });

  $effect(() => {
    if (view && lastReplaceRequest !== replaceRequest) {
      lastReplaceRequest = replaceRequest;
      replace();
    }
  });

  $effect(() => {
    if (view) {
      view.dispatch({ effects: themeSlot.reconfigure(editorTheme(theme)) });
      view.dispatch({ effects: syntaxSlot.reconfigure(syntaxHighlighting(syntaxHighlight(theme), { fallback: true })) });
      view.dispatch({ effects: fontSlot.reconfigure(fontTheme()) });
    }
  });
</script>

<div bind:this={host} class="code-editor" aria-label="Source code editor"></div>

<style>
  :global(.cm-line.cm-line-has-error) { background: color-mix(in srgb, #f05d68 6%, transparent); }
  :global(.cm-line.cm-line-has-warning) { background: color-mix(in srgb, #e7b354 5%, transparent); }
  :global(.cm-line.cm-line-has-info) { background: color-mix(in srgb, #65aee8 4%, transparent); }
  :global(.cm-line.cm-line-has-hint) { background: color-mix(in srgb, #65aee8 3%, transparent); }
  :global(.cm-problem-gutter) { font-size: 8px; line-height: 1; }
  :global(.cm-problem-gutter) { display: inline-flex; align-items: center; gap: 4px; }
  :global(.cm-quickfix-gutter-button) {
    border: 0;
    padding: 0;
    color: var(--accent);
    background: transparent;
    font-size: 10px;
    line-height: 1;
    cursor: pointer;
  }
  :global(.cm-lineNumbers .cm-gutterElement.cm-problem-line-number) { font-weight: 700; }
  :global(.cm-problem-error) { color: #f16b75; }
  :global(.cm-problem-warning) { color: #e7b354; }
  :global(.cm-problem-info), :global(.cm-problem-hint) { color: #65aee8; }
  :global(.cm-lintRange-error),
  :global(.cm-lintRange-warning),
  :global(.cm-lintRange-info),
  :global(.cm-lintRange-hint),
  :global(.cm-lumen-info) {
    background-image: none !important;
    text-decoration-line: underline;
    text-decoration-style: wavy;
    text-underline-offset: 2px;
  }
  :global(.cm-lintRange-error) { text-decoration-color: #f16b75 !important; }
  :global(.cm-lintRange-warning) { text-decoration-color: #e7b354 !important; }
  :global(.cm-lintRange-info),
  :global(.cm-lintRange-hint),
  :global(.cm-lumen-info) { text-decoration-color: #65aee8 !important; }
  :global(.cm-lsp-hover), :global(.cm-signature-tooltip) {
    max-width: 540px;
    max-height: 260px;
    overflow: auto;
    white-space: pre-wrap;
    padding: 9px 11px;
    color: var(--text);
    background: var(--panel-raised);
    border: 1px solid var(--border);
    border-radius: 4px;
    font: 12px/1.5 var(--mono);
  }
</style>
