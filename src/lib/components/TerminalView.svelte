<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import type { UnlistenFn } from '@tauri-apps/api/event';
  import { Terminal } from '@xterm/xterm';
  import { FitAddon } from '@xterm/addon-fit';
  import '@xterm/xterm/css/xterm.css';
  import {
    api,
    onTerminalExit,
    onTerminalOutput,
  } from '../api';
  import type { AgentAvailability, TerminalSession, WorkspaceInfo } from '../types';

  let {
    workspace = null,
    group = 'terminal',
    active = true,
    requestedCwd = null,
    agentKind = $bindable('claude'),
    allowSharedWorkspace = $bindable(false),
    onSessions = () => {},
    onAgents = () => {},
    onError = () => {},
    onActivity = () => {},
  }: {
    workspace?: WorkspaceInfo | null;
    group?: 'terminal' | 'agents';
    active?: boolean;
    requestedCwd?: string | null;
    agentKind?: string;
    allowSharedWorkspace?: boolean;
    onSessions?: (items: TerminalSession[]) => void;
    onAgents?: (items: AgentAvailability[]) => void;
    onError?: (message: string) => void;
    onActivity?: (message: string) => void;
  } = $props();

  let host = $state<HTMLDivElement | null>(null);
  let sessions = $state<TerminalSession[]>([]);
  let selectedId = $state('');
  let terminal: Terminal | null = null;
  let fit: FitAddon | null = null;
  let outputUnlisten: UnlistenFn | undefined;
  let exitUnlisten: UnlistenFn | undefined;
  let resizeObserver: ResizeObserver | undefined;
  let resizeTimer: ReturnType<typeof setTimeout> | undefined;
  let loading = $state(false);
  let conflicts = $state<string[]>([]);
  let availability = $state<AgentAvailability[]>([]);
  let restoreVersion = 0;
  let attachedId = '';

  let current = $derived(sessions.find((session) => session.id === selectedId) || null);
  let selectedAgent = $derived(availability.find((agent) => agent.id === agentKind) || null);

  async function refresh() {
    try {
      sessions = await api.terminalGroupList(group);
      onSessions(sessions);
      if (selectedId && sessions.some((session) => session.id === selectedId)) return;
      selectedId = sessions.at(-1)?.id || '';
    } catch (error) {
      onError(error instanceof Error ? error.message : 'Could not read terminal sessions.');
    }
  }

  async function loadAgents() {
    if (group !== 'agents') return;
    try {
      availability = await api.availableAgents();
      onAgents(availability);
    } catch {
      availability = [];
    }
  }

  async function createSession() {
    if (loading) return;
    loading = true;
    try {
      let session: TerminalSession;
      if (group === 'agents') {
        if (!requestedCwd) throw new Error('Choose an agent working directory first.');
        if (agentKind === 'shell') {
          session = await api.startGroupedShell(
            requestedCwd,
            'agents',
            terminal?.cols || 100,
            terminal?.rows || 30,
          );
        } else {
          conflicts = await api.agentConflicts(requestedCwd);
          const allowShared = allowSharedWorkspace || conflicts.length === 0;
          session = await api.startAgent(
            agentKind,
            requestedCwd,
            allowShared,
            terminal?.cols || 100,
            terminal?.rows || 30,
          );
        }
      } else {
        session = await api.startGroupedShell(
          requestedCwd || workspace?.root || null,
          group,
          terminal?.cols || 100,
          terminal?.rows || 30,
        );
      }
      sessions = [...sessions, session];
      selectedId = session.id;
      onSessions(sessions);
      onActivity(`${session.kind === 'agent' ? 'Agent' : 'Terminal'} session started in ${session.cwd}`);
    } catch (error) {
      const message = error instanceof Error ? error.message : 'Could not start this terminal session.';
      if (message.includes('already active') || message.includes('shared edits')) {
        if (window.confirm(`${message}\n\nStart another agent in this directory?`)) {
          allowSharedWorkspace = true;
          try {
            const session = await api.startAgent(
              agentKind,
              requestedCwd || workspace?.root || '',
              true,
              terminal?.cols || 100,
              terminal?.rows || 30,
            );
            sessions = [...sessions, session];
            selectedId = session.id;
            onSessions(sessions);
          } catch (retryError) {
            onError(retryError instanceof Error ? retryError.message : message);
          }
        }
      } else {
        onError(message);
      }
    } finally {
      loading = false;
    }
  }

  async function closeSession(id: string) {
    const index = sessions.findIndex((session) => session.id === id);
    try {
      await api.terminalClose(id);
      sessions = sessions.filter((session) => session.id !== id);
      onSessions(sessions);
      if (selectedId === id) {
        selectedId = sessions[Math.max(0, index - 1)]?.id || sessions[0]?.id || '';
      }
    } catch (error) {
      onError(error instanceof Error ? error.message : 'Could not close this session.');
    }
  }

  async function restartSession(id: string) {
    try {
      const session = await api.terminalRestart(id, terminal?.cols || 100, terminal?.rows || 30);
      sessions = sessions.map((item) => (item.id === id ? session : item));
      selectedId = session.id;
      onSessions(sessions);
    } catch (error) {
      onError(error instanceof Error ? error.message : 'Could not restart this session.');
    }
  }

  function write(data: string) {
    if (!selectedId || !current || current.state !== 'running') return;
    void api.terminalWrite(selectedId, data).catch((error) =>
      onError(error instanceof Error ? error.message : 'Terminal input failed.'),
    );
  }

  async function clear() {
    if (!selectedId || !terminal) return;
    terminal.clear();
    try {
      await api.terminalClear(selectedId);
    } catch {
      // xterm clear is still useful if the session was just stopped.
    }
  }

  async function stopSession(id: string) {
    try {
      await api.terminalStop(id);
    } catch (error) {
      onError(error instanceof Error ? error.message : 'Could not stop this session.');
    }
  }

  function resize() {
    if (!fit || !terminal || !selectedId) return;
    try {
      fit.fit();
      if (resizeTimer) clearTimeout(resizeTimer);
      resizeTimer = setTimeout(() => {
        if (!selectedId || !terminal) return;
        void api.terminalResize(selectedId, terminal.cols, terminal.rows).catch(() => {});
      }, 100);
    } catch {
      // xterm may not have been laid out by the WebView yet.
    }
  }

  async function attachSession(session: TerminalSession | null) {
    if (session?.id === attachedId && terminal) return;
    attachedId = session?.id || '';
    const version = ++restoreVersion;
    terminal?.dispose();
    terminal = null;
    fit = null;
    if (!session || !host) return;
    const instance = new Terminal({
      allowProposedApi: false,
      cursorBlink: true,
      convertEol: false,
      fontFamily: '"JetBrains Mono", "Cascadia Code", "SFMono-Regular", Consolas, monospace',
      fontSize: 12,
      scrollback: 3000,
      theme: {
        background: '#171a1f',
        foreground: '#cbd2dc',
        cursor: '#76d5d4',
        selectionBackground: '#284448',
        black: '#171a1f',
        red: '#ef727b',
        green: '#85c997',
        yellow: '#e7b354',
        blue: '#75a9e8',
        magenta: '#c196df',
        cyan: '#76d5d4',
        white: '#cbd2dc',
      },
    });
    const fitAddon = new FitAddon();
    instance.loadAddon(fitAddon);
    instance.open(host);
    instance.focus();
    terminal = instance;
    fit = fitAddon;
    resize();
    instance.onData(write);
    try {
      const buffer = await api.terminalBuffer(session.id);
      if (version !== restoreVersion || selectedId !== session.id) return;
      instance.write(buffer);
    } catch (error) {
      onError(error instanceof Error ? error.message : 'Could not restore terminal output.');
    }
  }

  function onKeydown(event: KeyboardEvent) {
    if (!terminal || !active) return;
    const isMac = /Mac/.test(navigator.platform);
    const primary = isMac ? event.metaKey : event.ctrlKey;
    if (primary && event.key.toLowerCase() === 'j') return;
    if (primary && event.key.toLowerCase() === 'c' && !terminal.hasSelection()) {
      write('\u0003');
      event.preventDefault();
    } else if (primary && event.key.toLowerCase() === 'v') {
      event.preventDefault();
      void navigator.clipboard.readText().then((text) => write(text)).catch(() => {});
    }
  }

  onMount(() => {
    void refresh();
    void loadAgents();
    void onTerminalOutput((event) => {
      if (event.sessionId === selectedId) terminal?.write(event.data);
    }).then((unlisten) => (outputUnlisten = unlisten));
    void onTerminalExit((event) => {
      sessions = sessions.map((session) =>
        session.id === event.sessionId ? { ...session, state: 'stopped' } : session,
      );
      onSessions(sessions);
      if (event.sessionId === selectedId) terminal?.write(`\r\n[process exited: ${event.exitCode}]\r\n`);
    }).then((unlisten) => (exitUnlisten = unlisten));

    resizeObserver = new ResizeObserver(() => resize());
    if (host) resizeObserver.observe(host);
    return () => {
      outputUnlisten?.();
      exitUnlisten?.();
      resizeObserver?.disconnect();
      if (resizeTimer) clearTimeout(resizeTimer);
      terminal?.dispose();
    };
  });

  onDestroy(() => {
    outputUnlisten?.();
    exitUnlisten?.();
    resizeObserver?.disconnect();
    if (resizeTimer) clearTimeout(resizeTimer);
    terminal?.dispose();
  });

  $effect(() => {
    if (selectedId && host) {
      const session = sessions.find((item) => item.id === selectedId) || null;
      void attachSession(session);
    }
  });

  $effect(() => {
    if (active) requestAnimationFrame(() => resize());
  });
</script>

<section class="terminal-view">
  <div class="terminal-session-tabs">
      {#each sessions as session (session.id)}
      <div class={{ 'terminal-session-tab': true, active: session.id === selectedId }}>
        <button class="terminal-tab-select" title={`${session.title} · ${session.cwd}`} onclick={() => (selectedId = session.id)}>
          <span class={`terminal-state state-${session.state}`}></span>
          <span>{session.title}</span>
          {#if group === 'agents'}<span class="agent-cwd">{session.cwd.split(/[\\/]/).at(-1)}</span>{/if}
        </button>
        {#if session.state !== 'running'}
          <button class="terminal-restart" title="Restart session" aria-label="Restart session" onclick={() => void restartSession(session.id)}>↻</button>
        {/if}
        <button class="terminal-close" title="Close session" aria-label="Close session" onclick={() => void closeSession(session.id)}>×</button>
      </div>
    {/each}
    {#if group === 'agents'}
      <select bind:value={agentKind} aria-label="Session type" title="Choose AI agent or shell">
        <option value="shell">Regular Shell</option>
        {#each availability as agent}
          <option value={agent.id} disabled={!agent.installed}>{agent.label}{agent.installed ? '' : ' (not installed)'}</option>
        {/each}
      </select>
    {/if}
    <button class="terminal-add" title={group === 'agents' ? 'New agent session' : 'New terminal'} aria-label={group === 'agents' ? 'New agent session' : 'New terminal'} disabled={loading} onclick={() => void createSession()}>＋</button>
    {#if current}
      <button class="terminal-add" title="Clear terminal" aria-label="Clear terminal" onclick={() => void clear()}>⌫</button>
      {#if current.state === 'running'}
        <button class="terminal-add" title="Stop process" aria-label="Stop process" onclick={() => void stopSession(current.id)}>■</button>
      {/if}
    {/if}
    <span class="terminal-spacer"></span>
    {#if group === 'agents' && requestedCwd}
      <span class="agent-directory" title={requestedCwd}>{requestedCwd.split(/[\\/]/).at(-1)}</span>
    {/if}
  </div>
  {#if group === 'agents' && sessions.some((session) => session.state === 'running') && requestedCwd && sessions.filter((session) => session.state === 'running' && session.cwd === requestedCwd).length > 1}
    <div class="agent-conflict-warning">Multiple agents are using this directory. Their edits may conflict.</div>
  {/if}
  <div class={{ 'xterm-host': true, 'terminal-inactive': !active }} bind:this={host} onkeydown={onKeydown} role="textbox" aria-multiline="true" tabindex="0" aria-label={group === 'agents' ? 'AI agent terminal' : 'Integrated terminal'}></div>
  {#if !sessions.length}
    <div class="terminal-welcome">
      <span>{group === 'agents' ? 'Agent sessions run only when you start them.' : 'Start a shell session for this workspace.'}</span>
      {#if group === 'agents' && availability.length}
        {#if selectedAgent && !selectedAgent.installed}
          <small>{selectedAgent.installationHint}</small>
        {/if}
      {/if}
      <button onclick={() => void createSession()} disabled={loading}>{group === 'agents' ? 'Start agent' : 'New terminal'}</button>
    </div>
  {/if}
</section>
