<script lang="ts">
  import { onDestroy } from 'svelte';
  import { api, onWorkspaceChanged } from '../api';
  import type { DirectoryPage, FileEntry, WorkspaceInfo } from '../types';
  import TreeNode from './TreeNode.svelte';

  let {
    workspace = null,
    selectedPath = null,
    onOpenFile = () => {},
    onRenamePath = () => {},
    onDeletePath = () => {},
    onOpenWorkspace = () => {},
    onOpenTerminal = () => {},
    onError = () => {},
    showHiddenFiles = false,
    showGeneratedDirectories = false,
    extraIgnoredDirectories = [],
    onVisibilityChange = () => {},
    onExtraIgnoredDirectoriesChange = () => {},
  }: {
    workspace?: WorkspaceInfo | null;
    selectedPath?: string | null;
    onOpenFile?: (path: string) => void;
    onRenamePath?: (oldPath: string, newPath: string) => void;
    onDeletePath?: (path: string) => void;
    onOpenWorkspace?: () => void;
    onOpenTerminal?: (path: string, group: 'terminal' | 'agents') => void;
    onError?: (message: string) => void;
    showHiddenFiles?: boolean;
    showGeneratedDirectories?: boolean;
    extraIgnoredDirectories?: string[];
    onVisibilityChange?: (showHidden: boolean, showGenerated: boolean) => void;
    onExtraIgnoredDirectoriesChange?: (directories: string[]) => void;
  } = $props();

  interface CachedDirectory {
    entries: FileEntry[];
    nextOffset: number | null;
    loading: boolean;
  }

  interface MenuState {
    entry: FileEntry;
    x: number;
    y: number;
  }

  let directories = $state<Record<string, CachedDirectory>>({});
  let expanded = $state(new Set<string>());
  let selectedEntry = $state<FileEntry | null>(null);
  let observedRoot = $state('');
  let scrollHost = $state<HTMLDivElement | null>(null);
  let filenameInput = $state<HTMLInputElement | null>(null);
  let refreshTimer: ReturnType<typeof setTimeout> | undefined;
  let contextMenu = $state<MenuState | null>(null);
  let moreActionsOpen = $state(false);
  let creating = $state<'file' | 'folder' | null>(null);
  let creatingParent = $state('');
  let createName = $state('');
  let clipboardPath = $state<string | null>(null);
  let clipboardMode = $state<'copy' | 'cut'>('copy');
  let dragPath = $state<string | null>(null);
  let expandedKey = $state('');
  let unlistenWorkspace: (() => void) | undefined;
  let directoryGeneration = 0;
  let visibilityKey = '';
  let observedSelectedPath: string | null = null;
  const generatedDirectoryNames = new Set(['node_modules', 'target', 'build', 'dist']);

  $effect(() => {
    const root = workspace?.root;
    if (root && root !== observedRoot) {
      directoryGeneration += 1;
      observedRoot = root;
      directories = {};
      expandedKey = `lumen:expanded:${root}`;
      try {
        expanded = new Set([root, ...JSON.parse(localStorage.getItem(expandedKey) || '[]')]);
      } catch {
        expanded = new Set([root]);
      }
      void loadDirectory(root);
      for (const path of expanded) {
        if (path !== root && pathVisibleInExplorer(path)) void loadDirectory(path);
      }
    }
  });

  $effect(() => {
    const key = `${showHiddenFiles}:${showGeneratedDirectories}:${extraIgnoredDirectories.join('\0')}`;
    if (visibilityKey && visibilityKey !== key && workspace?.root) void refresh();
    visibilityKey = key;
  });

  $effect(() => {
    if (selectedPath !== observedSelectedPath) {
      observedSelectedPath = selectedPath;
      if (selectedEntry?.isDir) selectedEntry = null;
    }
  });

  $effect(() => {
    if (expandedKey) {
      try {
        localStorage.setItem(
          expandedKey,
          JSON.stringify([...expanded].filter((path) => path !== workspace?.root)),
        );
      } catch {
        // Storage may be unavailable in a restricted WebView profile.
      }
    }
  });

  async function loadDirectory(path: string, append = false) {
    const generation = directoryGeneration;
    const previous = directories[path];
    if (previous?.loading) return;
    const offset = append ? previous?.nextOffset ?? null : 0;
    if (offset === null) return;
    directories = {
      ...directories,
      [path]: {
        entries: append ? previous?.entries ?? [] : [],
        nextOffset: append ? previous?.nextOffset ?? null : null,
        loading: true,
      },
    };
    try {
      const page: DirectoryPage = await api.listDirectory(path, offset, 250, {
        showHidden: showHiddenFiles,
        showGenerated: showGeneratedDirectories,
        extraIgnoredDirectories,
      });
      if (generation !== directoryGeneration) return;
      const current = directories[path];
      directories = {
        ...directories,
        [path]: {
          entries: append ? [...(current?.entries ?? []), ...page.entries] : page.entries,
          nextOffset: page.nextOffset,
          loading: false,
        },
      };
    } catch (error) {
      if (generation !== directoryGeneration) return;
      directories = {
        ...directories,
        [path]: { entries: previous?.entries ?? [], nextOffset: null, loading: false },
      };
      onError(error instanceof Error ? error.message : 'Could not read this directory.');
    }
  }

  function toggle(entry: FileEntry) {
    if (!entry.isDir) return;
    const next = new Set(expanded);
    if (next.has(entry.path)) {
      next.delete(entry.path);
      expanded = next;
      return;
    }
    next.add(entry.path);
    expanded = next;
    if (!directories[entry.path]) void loadDirectory(entry.path);
  }

  function toggleWorkspaceRoot() {
    const root = workspace?.root;
    if (!root) return;
    const next = new Set(expanded);
    if (next.has(root)) next.delete(root);
    else next.add(root);
    expanded = next;
    if (!directories[root]) void loadDirectory(root);
  }

  function selectedParent(): string | null {
    if (selectedEntry?.isDir) return selectedEntry.path;
    if (selectedEntry?.path) return parentPath(selectedEntry.path);
    return workspace?.root ?? null;
  }

  function parentPath(path: string): string {
    const separator = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'));
    return separator <= 0 ? path.slice(0, 1) : path.slice(0, separator);
  }

  function pathVisibleInExplorer(path: string): boolean {
    const root = workspace?.root;
    if (!root || path === root) return true;
    if (!path.startsWith(`${root}/`) && !path.startsWith(`${root}\\`)) return false;
    const relative = path.slice(root.length).split(/[\\/]/).filter(Boolean);
    return !relative.some((name) =>
      name === '.git' ||
      (!showHiddenFiles && name.startsWith('.')) ||
      (!showGeneratedDirectories && generatedDirectoryNames.has(name)) ||
      extraIgnoredDirectories.includes(name),
    );
  }

  function beginCreate(type: 'file' | 'folder', parent = selectedParent()) {
    if (!parent) {
      onOpenWorkspace();
      return;
    }
    contextMenu = null;
    creating = type;
    creatingParent = parent;
    createName = '';
    if (parent === workspace?.root) expanded = new Set([...expanded, parent]);
    if (parent !== workspace?.root) {
      expanded = new Set([...expanded, parent]);
      if (!directories[parent]) void loadDirectory(parent);
      else if (directories[parent]?.nextOffset !== null && directories[parent]?.entries.length === 250) {
        void loadAll(parent);
      }
    }
    requestAnimationFrame(() => filenameInput?.focus());
  }

  function bindCreateInput(node: HTMLInputElement) {
    filenameInput = node;
    requestAnimationFrame(() => node.focus());
  }

  function attachInput(node: HTMLInputElement) {
    bindCreateInput(node);
  }

  async function loadAll(path: string) {
    while (directories[path]?.nextOffset !== null && !directories[path]?.loading) {
      await loadDirectory(path, true);
    }
  }

  async function commitCreate() {
    const name = createName.trim();
    if (!name || !creating) return cancelCreate();
    const type = creating;
    const parent = creatingParent;
    try {
      const path = await api.createEntry(parent, name, type === 'folder');
      creating = null;
      createName = '';
      expanded = new Set([...expanded, parent]);
      if (type === 'folder') {
        await loadDirectory(parent);
        expanded = new Set([...expanded, path]);
        void loadDirectory(path);
      } else {
        await loadDirectory(parent);
        onOpenFile(path);
      }
    } catch (error) {
      onError(error instanceof Error ? error.message : `Could not create ${type}.`);
      filenameInput?.focus();
    }
  }

  function cancelCreate() {
    creating = null;
    createName = '';
  }

  function onCreateKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter') {
      event.preventDefault();
      void commitCreate();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      cancelCreate();
    }
  }

  async function rename(entry = selectedEntry) {
    contextMenu = null;
    if (!entry || !workspace || entry.path === workspace.root) return;
    const newName = window.prompt('Rename to', entry.name);
    if (!newName?.trim() || newName.trim() === entry.name) return;
    try {
      const newPath = await api.renameEntry(entry.path, newName.trim());
      onRenamePath(entry.path, newPath);
      selectedEntry = { ...entry, name: newName.trim(), path: newPath };
      await refresh();
    } catch (error) {
      onError(error instanceof Error ? error.message : 'Could not rename this entry.');
    }
  }

  async function deleteEntry(entry = selectedEntry) {
    contextMenu = null;
    if (!entry || !workspace || entry.path === workspace.root) return;
    const kind = entry.isDir ? 'folder and its contents' : 'file';
    if (!window.confirm(`Delete this ${kind}?\n\n${entry.path}`)) return;
    try {
      await api.deleteEntry(entry.path);
      onDeletePath(entry.path);
      if (selectedEntry?.path === entry.path) selectedEntry = null;
      expanded = new Set(
        [...expanded].filter((path) => path !== entry.path && !path.startsWith(`${entry.path}/`)),
      );
      await refresh();
    } catch (error) {
      onError(error instanceof Error ? error.message : 'Could not delete this entry.');
    }
  }

  async function duplicate(entry = selectedEntry) {
    contextMenu = null;
    if (!entry || entry.isDir) return;
    try {
      const newPath = await api.duplicateEntry(entry.path);
      await loadDirectory(parentPath(entry.path));
      onOpenFile(newPath);
    } catch (error) {
      onError(error instanceof Error ? error.message : 'Could not duplicate this file.');
    }
  }

  function setClipboard(entry: FileEntry, mode: 'copy' | 'cut') {
    clipboardPath = entry.path;
    clipboardMode = mode;
    contextMenu = null;
  }

  async function paste(parent = selectedParent()) {
    contextMenu = null;
    if (!parent || !clipboardPath || !workspace) return;
    const source = clipboardPath;
    try {
      const newPath =
        clipboardMode === 'cut'
          ? await api.moveEntry(source, parent)
          : await api.copyEntry(source, parent);
      if (clipboardMode === 'cut') {
        onRenamePath(source, newPath);
        clipboardPath = null;
      }
      expanded = new Set([...expanded, parent]);
      await refresh();
    } catch (error) {
      onError(error instanceof Error ? error.message : 'Could not paste this entry.');
    }
  }

  async function copyPath(entry: FileEntry, relative = false) {
    contextMenu = null;
    const path = relative && workspace ? entry.path.slice(workspace.root.length).replace(/^[/\\]/, '') : entry.path;
    try {
      await navigator.clipboard.writeText(path);
    } catch {
      onError('Clipboard access is unavailable.');
    }
  }

  async function reveal(entry: FileEntry) {
    contextMenu = null;
    try {
      await api.revealInFileManager(entry.path);
    } catch (error) {
      onError(error instanceof Error ? error.message : 'Could not open the system file manager.');
    }
  }

  async function openTerminal(entry: FileEntry, group: 'terminal' | 'agents') {
    contextMenu = null;
    onOpenTerminal(entry.isDir ? entry.path : parentPath(entry.path), group);
  }

  async function refresh() {
    const paths = [...expanded].filter((path) => pathVisibleInExplorer(path));
    directoryGeneration += 1;
    directories = {};
    await Promise.all(paths.map((path) => loadDirectory(path)));
  }

  function scheduleRefresh() {
    if (refreshTimer) clearTimeout(refreshTimer);
    refreshTimer = setTimeout(() => void refresh(), 180);
  }

  function selectEntry(entry: FileEntry) {
    selectedEntry = entry;
  }

  function loadMore(path: string) {
    void loadDirectory(path, true);
  }

  function onContextMenu(entry: FileEntry, x: number, y: number) {
    moreActionsOpen = false;
    selectedEntry = entry;
    contextMenu = { entry, x: Math.min(x, window.innerWidth - 224), y: Math.min(y, window.innerHeight - 390) };
  }

  function openWorkspaceContextMenu(x: number, y: number) {
    if (!workspace) return;
    onContextMenu(
      { name: workspace.name, path: workspace.root, isDir: true, size: 0 },
      x,
      y,
    );
  }

  function editIgnoredDirectories() {
    const value = window.prompt(
      'Directory names to hide, separated by commas',
      extraIgnoredDirectories.join(', '),
    );
    if (value === null) return;
    onExtraIgnoredDirectoriesChange(
      [...new Set(value.split(',').map((name) => name.trim()).filter(Boolean))],
    );
    moreActionsOpen = false;
  }

  function onWorkspaceKeydown(event: KeyboardEvent) {
    if (event.key !== 'ContextMenu' && !(event.shiftKey && event.key === 'F10')) return;
    event.preventDefault();
    const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
    openWorkspaceContextMenu(bounds.left, bounds.bottom);
  }

  function onKeydown(event: KeyboardEvent) {
    if (!contextMenu && !scrollHost?.contains(document.activeElement) && document.activeElement !== scrollHost) return;
    if (event.key === 'Escape') {
      contextMenu = null;
      cancelCreate();
    } else if (event.key === 'Delete' && selectedEntry) {
      void deleteEntry();
    } else if (event.key === 'F2' && selectedEntry) {
      void rename();
    } else if (event.key === 'Enter' && selectedEntry && document.activeElement === scrollHost) {
      if (selectedEntry.isDir) toggle(selectedEntry);
      else onOpenFile(selectedEntry.path);
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'c' && selectedEntry) {
      setClipboard(selectedEntry, 'copy');
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'x' && selectedEntry) {
      setClipboard(selectedEntry, 'cut');
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'v') {
      void paste();
    }
  }

  function onDragStart(entry: FileEntry) {
    dragPath = entry.path;
  }

  async function onDrop(entry: FileEntry) {
    const source = dragPath;
    dragPath = null;
    if (!source || !entry.isDir || source === entry.path) return;
    try {
      const moved = await api.moveEntry(source, entry.path);
      onRenamePath(source, moved);
      expanded = new Set([...expanded, entry.path]);
      await refresh();
    } catch (error) {
      onError(error instanceof Error ? error.message : 'Could not move this entry.');
    }
  }

  async function handleScroll() {
    if (!scrollHost) return;
    if (scrollHost.scrollTop + scrollHost.clientHeight >= scrollHost.scrollHeight - 80) {
      const root = workspace?.root;
      if (root && directories[root]?.nextOffset !== null && !directories[root]?.loading) {
        await loadDirectory(root, true);
      }
    }
  }

  onDestroy(() => {
    if (refreshTimer) clearTimeout(refreshTimer);
    unlistenWorkspace?.();
  });

  $effect(() => {
    if (workspace?.root && !unlistenWorkspace) {
      void onWorkspaceChanged(() => scheduleRefresh()).then((unlisten) => {
        unlistenWorkspace = unlisten;
      });
    }
  });
</script>

  <svelte:window onclick={(event) => {
    contextMenu = null;
    if (!(event.target instanceof Element) || !event.target.closest('.explorer-more-wrap')) {
      moreActionsOpen = false;
    }
  }} />

<section class="explorer">
  <header class="panel-heading">
    <span class="panel-heading-label">PROJECT</span>
    <div class="panel-actions">
      <button class="icon-button" title="New File" aria-label="New File" onclick={() => beginCreate('file')}>＋</button>
      <button class="icon-button" title="New Folder" aria-label="New Folder" onclick={() => beginCreate('folder')}>▱</button>
      <button class="icon-button" title="Refresh Explorer" aria-label="Refresh Explorer" onclick={() => void refresh()}>↻</button>
      <button class="icon-button" title="Collapse All Folders" aria-label="Collapse All Folders" onclick={() => (expanded = new Set(workspace ? [workspace.root] : []))}>⊟</button>
      <div class="explorer-more-wrap">
        <button
          class={{ 'icon-button': true, active: moreActionsOpen }}
          title="More Explorer Actions"
          aria-label="More Explorer Actions"
          aria-expanded={moreActionsOpen}
          onclick={(event) => {
            event.stopPropagation();
            moreActionsOpen = !moreActionsOpen;
          }}
        >···</button>
        {#if moreActionsOpen}
          <div class="explorer-more-menu" role="menu" tabindex="-1">
            <button role="menuitemcheckbox" aria-checked={showHiddenFiles} onclick={() => {
              onVisibilityChange(!showHiddenFiles, showGeneratedDirectories);
              moreActionsOpen = false;
            }}>
              <span>{showHiddenFiles ? '✓' : ''}</span> Show Hidden Files
            </button>
            <button role="menuitemcheckbox" aria-checked={showGeneratedDirectories} onclick={() => {
              onVisibilityChange(showHiddenFiles, !showGeneratedDirectories);
              moreActionsOpen = false;
            }}>
              <span>{showGeneratedDirectories ? '✓' : ''}</span> Show Generated Directories
            </button>
            <button role="menuitem" onclick={editIgnoredDirectories}>Configure Ignored Names…</button>
            <div class="menu-separator"></div>
            <button role="menuitem" onclick={() => {
              moreActionsOpen = false;
              onOpenWorkspace();
            }}>Open Folder…</button>
          </div>
        {/if}
      </div>
    </div>
  </header>
  {#if workspace}
    <button
      class={{ 'workspace-label': true, collapsed: !expanded.has(workspace.root) }}
      aria-expanded={expanded.has(workspace.root)}
      aria-label={`${workspace.name} workspace root`}
      title={workspace.root}
      onclick={toggleWorkspaceRoot}
      oncontextmenu={(event) => {
        event.preventDefault();
        openWorkspaceContextMenu(event.clientX, event.clientY);
      }}
      onkeydown={onWorkspaceKeydown}
    >
      <span class="workspace-caret">{expanded.has(workspace.root) ? '⌄' : '›'}</span>
      <span class="tree-symbol folder-symbol">{expanded.has(workspace.root) ? '▾' : '▸'}</span>
      <span>{workspace.name}</span>
    </button>
    <div
      class="file-tree"
      bind:this={scrollHost}
      role="tree"
      tabindex="0"
      onscroll={handleScroll}
      onkeydown={onKeydown}
    >
      {#if expanded.has(workspace.root) && creating && creatingParent === workspace.root}
        <div class="inline-tree-create" style="--depth:1">
          <span>{creating === 'folder' ? '▱' : '◈'}</span>
          <input
            {@attach attachInput}
            value={createName}
            oninput={(event) => (createName = (event.currentTarget as HTMLInputElement).value)}
            onkeydown={onCreateKeydown}
            placeholder={creating === 'folder' ? 'Folder name' : 'Filename.ext'}
            aria-label={creating === 'folder' ? 'New folder name' : 'New file name'}
          />
        </div>
      {/if}
      {#if expanded.has(workspace.root) && directories[workspace.root]}
        {#each directories[workspace.root].entries as entry (entry.path)}
          <TreeNode
            {entry}
            depth={1}
            selectedPath={selectedEntry?.isDir ? selectedEntry.path : selectedPath}
            expanded={expanded.has(entry.path)}
            loading={directories[entry.path]?.loading ?? false}
            children={directories[entry.path]?.entries ?? []}
            nextOffset={directories[entry.path]?.nextOffset ?? null}
            expandedPaths={expanded}
            directoryMap={directories}
            onToggle={toggle}
            onOpen={(item) => onOpenFile(item.path)}
            onSelect={selectEntry}
            onLoadMore={loadMore}
            {onContextMenu}
            {onDragStart}
            {onDrop}
            creatingParent={creatingParent}
            creatingType={creating}
            {createName}
            onCreateName={(value) => (createName = value)}
            {onCreateKeydown}
            onBindCreateInput={bindCreateInput}
          />
        {/each}
        {#if directories[workspace.root].loading && directories[workspace.root].entries.length === 0}
          <div class="explorer-placeholder">Loading files…</div>
        {:else if directories[workspace.root].entries.length === 0}
          <div class="explorer-placeholder">This folder is empty.</div>
        {/if}
      {:else if expanded.has(workspace.root)}
        <div class="explorer-placeholder">Loading files…</div>
      {/if}
    </div>
    <footer class="explorer-footer">
      <span>{selectedEntry ? selectedEntry.name : `${Object.keys(directories).length} folders loaded`}</span>
      {#if clipboardPath}<button class="quiet-button" onclick={() => void paste()}>Paste</button>{/if}
    </footer>
    {#if contextMenu}
      <div
        class="explorer-context-menu"
        style={`left:${contextMenu.x}px;top:${contextMenu.y}px`}
        role="menu"
        tabindex="-1"
        onclick={(event) => event.stopPropagation()}
        onkeydown={(event) => event.stopPropagation()}
      >
        <button role="menuitem" onclick={() => beginCreate('file', contextMenu?.entry.isDir ? contextMenu.entry.path : parentPath(contextMenu!.entry.path))}>New File</button>
        <button role="menuitem" onclick={() => beginCreate('folder', contextMenu?.entry.isDir ? contextMenu.entry.path : parentPath(contextMenu!.entry.path))}>New Folder</button>
        <button role="menuitem" onclick={() => { const item = contextMenu!.entry; contextMenu = null; if (item.isDir) toggle(item); else onOpenFile(item.path); }}>Open</button>
        <button role="menuitem" onclick={() => void openTerminal(contextMenu!.entry, 'terminal')}>Open in Integrated Terminal</button>
        <button role="menuitem" onclick={() => void openTerminal(contextMenu!.entry, 'agents')}>Open in AI Agent Terminal</button>
        <div class="menu-separator"></div>
        <button role="menuitem" onclick={() => void rename(contextMenu!.entry)}>Rename</button>
        <button role="menuitem" disabled={contextMenu.entry.isDir} onclick={() => void duplicate(contextMenu!.entry)}>Duplicate File</button>
        <button role="menuitem" onclick={() => setClipboard(contextMenu!.entry, 'cut')}>Cut</button>
        <button role="menuitem" onclick={() => setClipboard(contextMenu!.entry, 'copy')}>Copy</button>
        <button role="menuitem" disabled={!clipboardPath} onclick={() => void paste(contextMenu!.entry.isDir ? contextMenu!.entry.path : parentPath(contextMenu!.entry.path))}>Paste</button>
        <div class="menu-separator"></div>
        <button role="menuitem" onclick={() => void copyPath(contextMenu!.entry)}>Copy Absolute Path</button>
        <button role="menuitem" onclick={() => void copyPath(contextMenu!.entry, true)}>Copy Relative Path</button>
        <button role="menuitem" onclick={() => void reveal(contextMenu!.entry)}>Reveal in System File Manager</button>
        <button class="danger-text" role="menuitem" onclick={() => void deleteEntry(contextMenu!.entry)}>Delete</button>
      </div>
    {/if}
  {:else}
    <div class="explorer-empty">
      <div class="empty-mark">⌘</div>
      <p>Open a project folder to browse and edit its files.</p>
      <button class="primary-button" onclick={onOpenWorkspace}>Open folder</button>
    </div>
  {/if}
</section>

<style>
  :global(.inline-tree-create) {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 3px 8px 3px calc(8px + var(--depth) * 15px);
    color: var(--accent);
  }
  :global(.inline-tree-create input) {
    min-width: 0;
    width: 100%;
    padding: 3px 5px;
    background: var(--panel-raised);
    border: 1px solid var(--accent);
    border-radius: 3px;
    color: var(--text);
    font: 12px var(--mono);
    outline: none;
  }
  .explorer-context-menu {
    position: fixed;
    z-index: 30;
    min-width: 218px;
    padding: 4px;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--panel-raised);
    box-shadow: 0 8px 24px #0007;
  }
  .explorer-context-menu button {
    display: block;
    width: 100%;
    padding: 6px 9px;
    text-align: left;
    border: 0;
    border-radius: 3px;
    background: transparent;
    color: var(--text);
    font: 12px var(--sans);
    cursor: pointer;
  }
  .explorer-context-menu button:hover:not(:disabled) { background: var(--hover); }
  .explorer-context-menu button:disabled { opacity: .4; }
  .menu-separator { height: 1px; margin: 4px; background: var(--border); }
</style>
