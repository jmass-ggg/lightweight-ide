import { describe, expect, it } from 'vitest';
import { editorShortcutAction, shortcutAction } from './shortcuts';

function key(
  value: string,
  flags: Partial<Pick<KeyboardEvent, 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey'>> = {},
) {
  return {
    key: value,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    ...flags,
  };
}

describe('application keyboard shortcuts', () => {
  it('maps the editor and panel shortcuts on Linux and Windows', () => {
    expect(shortcutAction(key('j', { ctrlKey: true }), 'Linux x86_64')).toBe('toggle-terminal');
    expect(shortcutAction(key('b', { ctrlKey: true }), 'Linux x86_64')).toBe('toggle-explorer');
    expect(shortcutAction(key('s', { ctrlKey: true }), 'Linux x86_64')).toBe('save');
    expect(shortcutAction(key('p', { ctrlKey: true, shiftKey: true }), 'Linux x86_64')).toBe(
      'command-palette',
    );
  });

  it('uses Command for macOS equivalents', () => {
    expect(shortcutAction(key('s', { metaKey: true }), 'MacIntel')).toBe('save');
    expect(shortcutAction(key('a', { metaKey: true, altKey: true }), 'MacIntel')).toBe(
      'toggle-agents',
    );
  });

  it('keeps F5 run and stop keys distinct', () => {
    expect(shortcutAction(key('F5'), 'Linux x86_64')).toBe('run');
    expect(shortcutAction(key('F5', { shiftKey: true }), 'Linux x86_64')).toBe('stop-run');
  });

  it('does not map unrelated modified keys', () => {
    expect(shortcutAction(key('c', { ctrlKey: true }), 'Linux x86_64')).toBeUndefined();
    expect(shortcutAction(key('f', { ctrlKey: true, shiftKey: true }), 'Linux x86_64')).toBeUndefined();
  });

  it('maps completion, signatures, definitions, and fixes', () => {
    expect(editorShortcutAction(key(' ', { ctrlKey: true }), 'Linux')).toBe('trigger-completion');
    expect(
      editorShortcutAction(key(' ', { ctrlKey: true, shiftKey: true }), 'Linux'),
    ).toBe('signature-help');
    expect(editorShortcutAction(key('F12'), 'Linux')).toBe('goto-definition');
    expect(editorShortcutAction(key('.', { ctrlKey: true }), 'Linux')).toBe('quick-fix');
  });
});
