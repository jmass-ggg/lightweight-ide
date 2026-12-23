export type ShortcutAction =
  | 'toggle-terminal'
  | 'toggle-explorer'
  | 'toggle-agents'
  | 'save'
  | 'save-as'
  | 'quick-open'
  | 'command-palette'
  | 'close-tab'
  | 'next-tab'
  | 'find'
  | 'replace'
  | 'new-file'
  | 'new-terminal'
  | 'run'
  | 'stop-run';

export type EditorShortcutAction = 'trigger-completion' | 'signature-help' | 'goto-definition' | 'quick-fix';

export function editorShortcutAction(
  event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey'>,
  platform = typeof navigator === 'undefined' ? '' : navigator.platform,
): EditorShortcutAction | undefined {
  const mac = /Mac|iPhone|iPad/.test(platform);
  const primary = mac ? event.metaKey : event.ctrlKey;
  const key = event.key.toLowerCase();
  if (primary && key === ' ' && !event.shiftKey) return 'trigger-completion';
  if (primary && event.shiftKey && key === ' ') return 'signature-help';
  if (key === 'f12' && !event.shiftKey) return 'goto-definition';
  if (primary && key === '.' && !event.shiftKey) return 'quick-fix';
  return undefined;
}

export function shortcutAction(
  event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey'>,
  platform = typeof navigator === 'undefined' ? '' : navigator.platform,
): ShortcutAction | undefined {
  const mac = /Mac|iPhone|iPad/.test(platform);
  const primary = mac ? event.metaKey : event.ctrlKey;
  const key = event.key.toLowerCase();

  if (key === 'f5' && event.shiftKey) return 'stop-run';
  if (key === 'f5' && !event.shiftKey) return 'run';
  if (!primary) return undefined;

  if (event.altKey && key === 'a' && !event.shiftKey) return 'toggle-agents';
  if (event.altKey) return undefined;

  if (key === 'j' && !event.shiftKey) return 'toggle-terminal';
  if (key === 'b' && !event.shiftKey) return 'toggle-explorer';
  if (key === 's' && event.shiftKey) return 'save-as';
  if (key === 's') return 'save';
  if (key === 'p' && event.shiftKey) return 'command-palette';
  if (key === 'p') return 'quick-open';
  if (key === 'w' && !event.shiftKey) return 'close-tab';
  if (key === 'tab') return 'next-tab';
  if (key === 'f' && event.shiftKey) return undefined;
  if (key === 'f') return 'find';
  if (key === 'h') return 'replace';
  if (key === 'n' && event.shiftKey) return 'new-file';
  if (key === 't' && event.shiftKey) return 'new-terminal';
  return undefined;
}
