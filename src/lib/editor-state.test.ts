import { describe, expect, it } from 'vitest';
import { updateTabContent } from './editor-state';
import type { EditorTab } from './types';

function tab(path: string | null, content: string): EditorTab {
  return {
    path,
    name: path ? path.split('/').at(-1)! : 'Untitled',
    content,
    savedContent: content,
    dirty: false,
    cursor: 0,
    language: 'Plain Text',
    externalChange: false,
  };
}

describe('editor tab content updates', () => {
  it('retains edits to untitled buffers and marks them dirty', () => {
    const untitled = tab(null, '');
    const result = updateTabContent([untitled], null, 'hello');

    expect(result[0]).toMatchObject({
      path: null,
      content: 'hello',
      dirty: true,
      externalChange: false,
    });
  });

  it('clears the dirty flag when content matches the saved version', () => {
    const saved = tab('/project/main.rs', 'fn main() {}');
    const changed = updateTabContent([saved], saved.path, 'fn main() { }');
    const restored = updateTabContent(changed, saved.path, saved.savedContent);

    expect(restored[0].content).toBe(saved.savedContent);
    expect(restored[0].dirty).toBe(false);
  });
});
