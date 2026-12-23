<script lang="ts">
  import type { EditorTab } from '../types';

  let {
    tabs = [],
    activePath = null,
    onSelect = () => {},
    onClose = () => {},
  }: {
    tabs?: EditorTab[];
    activePath?: string | null;
    onSelect?: (path: string | null) => void;
    onClose?: (path: string | null) => void;
  } = $props();

  function shortName(tab: EditorTab): string {
    return tab.name || 'Untitled';
  }

  function fileMark(tab: EditorTab): string {
    const extension = tab.name.split('.').pop()?.toLowerCase() || '';
    const marks: Record<string, string> = {
      c: 'C',
      h: 'H',
      cc: 'C++',
      cpp: 'C++',
      cxx: 'C++',
      rs: 'Rs',
      py: 'Py',
      js: 'JS',
      jsx: 'JS',
      ts: 'TS',
      tsx: 'TS',
      json: '{}',
      toml: 'T',
      md: 'M↓',
    };
    return marks[extension] || '·';
  }
</script>

<div class="editor-tabs" role="tablist" aria-label="Open files">
  {#each tabs as tab (tab.path ?? tab.name)}
    <div
      class={{ 'editor-tab': true, active: tab.path === activePath }}
      role="tab"
      aria-selected={tab.path === activePath}
    >
      <button class="tab-select" onclick={() => onSelect(tab.path)} title={tab.path || tab.name}>
        <span class="file-mark" aria-hidden="true">{fileMark(tab)}</span>
        <span class="tab-name">{shortName(tab)}</span>
        {#if tab.dirty}<span class="dirty-dot" aria-label="Unsaved changes"></span>{/if}
        {#if tab.externalChange}<span class="conflict-dot" title="Changed on disk"></span>{/if}
      </button>
      <button
        class="tab-close"
        aria-label={`Close ${shortName(tab)}`}
        title="Close tab"
        onclick={() => onClose(tab.path)}
      >×</button>
    </div>
  {/each}
  {#if tabs.length === 0}
    <div class="tabs-empty">No files open</div>
  {/if}
</div>
