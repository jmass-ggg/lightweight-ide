import { fireEvent, render, waitFor } from '@testing-library/svelte';
import { expect, it, vi } from 'vitest';
import CodeEditor from './CodeEditor.svelte';

it('mounts an editable CodeMirror surface and reports typed changes', async () => {
  const onChange = vi.fn();
  const { container } = render(CodeEditor, {
    props: {
      file: {
        path: null,
        name: 'Untitled',
        content: '',
        savedContent: '',
        dirty: false,
        cursor: 0,
        language: 'Plain Text',
        externalChange: false,
      },
      onChange,
    },
  });

  const editor = container.querySelector<HTMLElement>('.cm-content');
  expect(editor).not.toBeNull();
  expect(editor?.getAttribute('contenteditable')).toBe('true');

  editor!.textContent = 'hello';
  await fireEvent.input(editor!, { inputType: 'insertText', data: 'hello' });
  await waitFor(() => expect(onChange).toHaveBeenCalledWith(null, 'hello'));
});
