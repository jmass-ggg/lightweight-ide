<script lang="ts">
  import type { FileEntry } from '../types';
  import TreeNode from './TreeNode.svelte';

  let {
    entry,
    depth = 0,
    selectedPath = null,
    expanded = false,
    loading = false,
    children = [],
    nextOffset = null,
    expandedPaths = new Set<string>(),
    directoryMap = {},
    onToggle = () => {},
    onOpen = () => {},
    onSelect = () => {},
    onLoadMore = () => {},
    onContextMenu = () => {},
    onDragStart = () => {},
    onDrop = () => {},
    creatingParent = '',
    creatingType = null,
    createName = '',
    onCreateName = () => {},
    onCreateKeydown = () => {},
    onBindCreateInput = () => {},
  }: {
    entry: FileEntry;
    depth?: number;
    selectedPath?: string | null;
    expanded?: boolean;
    loading?: boolean;
    children?: FileEntry[];
    nextOffset?: number | null;
    expandedPaths?: Set<string>;
    directoryMap?: Record<
      string,
      { entries: FileEntry[]; nextOffset: number | null; loading: boolean }
    >;
    onToggle?: (entry: FileEntry) => void;
    onOpen?: (entry: FileEntry) => void;
    onSelect?: (entry: FileEntry) => void;
    onLoadMore?: (path: string) => void;
    onContextMenu?: (entry: FileEntry, x: number, y: number) => void;
    onDragStart?: (entry: FileEntry) => void;
    onDrop?: (entry: FileEntry) => void;
    creatingParent?: string;
    creatingType?: 'file' | 'folder' | null;
    createName?: string;
    onCreateName?: (value: string) => void;
    onCreateKeydown?: (event: KeyboardEvent) => void;
    onBindCreateInput?: (node: HTMLInputElement) => void;
  } = $props();

  function fileTone(name: string): string {
    const extension = name.split('.').pop()?.toLowerCase();
    if (['rs', 'c', 'h', 'cpp', 'cc', 'cxx'].includes(extension || '')) return 'tone-cyan';
    if (['ts', 'tsx', 'js', 'jsx'].includes(extension || '')) return 'tone-yellow';
    if (['py'].includes(extension || '')) return 'tone-green';
    if (['json', 'toml', 'yaml', 'yml'].includes(extension || '')) return 'tone-amber';
    if (['md', 'markdown'].includes(extension || '')) return 'tone-blue';
    return 'tone-muted';
  }

  function fileGlyph(name: string): string {
    const extension = name.split('.').pop()?.toLowerCase() || '';
    const glyphs: Record<string, string> = {
      c: 'C',
      h: 'H',
      cc: 'C++',
      cpp: 'C++',
      cxx: 'C++',
      hpp: 'H',
      rs: 'Rs',
      py: 'Py',
      js: 'JS',
      jsx: 'JS',
      ts: 'TS',
      tsx: 'TS',
      json: '{}',
      toml: 'T',
      md: 'M↓',
      html: '<>',
      css: '#',
      yml: 'Y',
      yaml: 'Y',
    };
    return glyphs[extension] || '·';
  }

  function activate() {
    onSelect(entry);
    if (entry.isDir) onToggle(entry);
    else onOpen(entry);
  }
</script>

<div class="tree-node">
  <button
    class={{ 'tree-row': true, active: selectedPath === entry.path }}
    role="treeitem"
    style={`--depth:${depth}`}
    title={entry.path}
    aria-selected={selectedPath === entry.path}
    onclick={activate}
    oncontextmenu={(event) => {
      event.preventDefault();
      onSelect(entry);
      onContextMenu(entry, event.clientX, event.clientY);
    }}
    draggable={true}
    ondragstart={() => onDragStart(entry)}
    ondragover={(event) => entry.isDir && event.preventDefault()}
    ondrop={(event) => {
      if (!entry.isDir) return;
      event.preventDefault();
      onDrop(entry);
    }}
    onkeydown={(event) => {
      if (event.key === 'ArrowRight' && entry.isDir && !expanded) {
        event.preventDefault();
        onToggle(entry);
      }
      if (event.key === 'ArrowLeft' && entry.isDir && expanded) {
        event.preventDefault();
        onToggle(entry);
      }
      if (event.key === 'Enter') activate();
    }}
    ondblclick={() => !entry.isDir && onOpen(entry)}
  >
    {#if entry.isDir}
      <span class="tree-chevron">{expanded ? '⌄' : '›'}</span>
      <span class="tree-symbol folder-symbol">{expanded ? '▾' : '▸'}</span>
    {:else}
      <span class="tree-chevron spacer"></span>
      <span class={`file-type-icon ${fileTone(entry.name)}`}>{fileGlyph(entry.name)}</span>
    {/if}
    <span class="tree-name">{entry.name}</span>
    {#if entry.gitStatus}
      <span
        class={`git-status git-${entry.gitStatus}`}
        title={`Git ${entry.gitStatus}`}
        aria-label={`Git ${entry.gitStatus}`}
      >{entry.gitStatus === 'added' ? 'A' : entry.gitStatus === 'deleted' ? 'D' : 'M'}</span>
    {/if}
    {#if loading}<span class="tree-loading"></span>{/if}
  </button>

  {#if expanded && entry.isDir}
    <div class="tree-children">
      {#if creatingType && creatingParent === entry.path}
        <div class="inline-tree-create" style={`--depth:${depth + 1}`}>
          <span>{creatingType === 'folder' ? '▱' : '◈'}</span>
          <input
            {@attach onBindCreateInput}
            value={createName}
            oninput={(event) => onCreateName((event.currentTarget as HTMLInputElement).value)}
            onkeydown={onCreateKeydown}
            placeholder={creatingType === 'folder' ? 'Folder name' : 'Filename.ext'}
            aria-label={creatingType === 'folder' ? 'New folder name' : 'New file name'}
          />
        </div>
      {/if}
      {#each children as child (child.path)}
        <TreeNode
          entry={child}
          depth={depth + 1}
          selectedPath={selectedPath}
          expanded={expandedPaths.has(child.path)}
          loading={directoryMap[child.path]?.loading ?? false}
          children={directoryMap[child.path]?.entries ?? []}
          nextOffset={directoryMap[child.path]?.nextOffset ?? null}
          {expandedPaths}
          {directoryMap}
          onToggle={onToggle}
          onOpen={onOpen}
          onSelect={onSelect}
          onLoadMore={onLoadMore}
          onContextMenu={onContextMenu}
          onDragStart={onDragStart}
          onDrop={onDrop}
          {creatingParent}
          {creatingType}
          {createName}
          onCreateName={onCreateName}
          onCreateKeydown={onCreateKeydown}
          onBindCreateInput={onBindCreateInput}
        />
      {/each}
      {#if nextOffset !== null}
        <button
          class="tree-load-more"
          style={`--depth:${depth + 1}`}
          onclick={() => onLoadMore(entry.path)}
        >Load more…</button>
      {:else if children.length === 0 && !loading}
        <div class="tree-empty" style={`--depth:${depth + 1}`}>Empty folder</div>
      {/if}
    </div>
  {/if}
</div>
