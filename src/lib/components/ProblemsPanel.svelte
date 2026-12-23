<script lang="ts">
  import type { ProblemItem } from '../types';

  let {
    problems = [],
    workspaceRoot = '',
    onNavigate = () => {},
    onFixWithAgent = () => {},
    onQuickFix = () => {},
  }: {
    problems?: ProblemItem[];
    workspaceRoot?: string;
    onNavigate?: (
      path: string,
      line: number,
      column: number,
      endLine: number,
      endColumn: number,
    ) => void;
    onFixWithAgent?: (problem: ProblemItem) => void;
    onQuickFix?: (problem: ProblemItem) => void;
  } = $props();

  let severity = $state('all');
  let groupByFile = $state(true);

  let filtered = $derived(
    problems.filter((problem) => severity === 'all' || problem.severity === severity),
  );
  let errors = $derived(problems.filter((problem) => problem.severity === 'error').length);
  let warnings = $derived(problems.filter((problem) => problem.severity === 'warning').length);
  let grouped = $derived(groupByFile
    ? [...new Set(filtered.map((item) => item.path))].map((path) => ({
        path,
        items: filtered.filter((item) => item.path === path),
      }))
    : [{ path: '', items: filtered }]);

  function relativePath(path: string): string {
    if (workspaceRoot && path.startsWith(`${workspaceRoot}/`)) return path.slice(workspaceRoot.length + 1);
    return path;
  }

  function symbol(problem: ProblemItem): string {
    return problem.severity === 'error' ? '●' : problem.severity === 'warning' ? '▲' : '·';
  }
</script>

<section class="problems-panel">
  <header class="problems-toolbar">
    <div class="problem-counts">
      <strong>Problems</strong>
      <span class="count error-count" title="Errors">{errors} errors</span>
      <span class="count warning-count" title="Warnings">{warnings} warnings</span>
    </div>
    <div class="problem-filters">
      <select bind:value={severity} aria-label="Filter diagnostics by severity">
        <option value="all">All severities</option>
        <option value="error">Errors</option>
        <option value="warning">Warnings</option>
        <option value="info">Information</option>
        <option value="hint">Hints</option>
      </select>
      <button
        class={{ 'problem-filter-button': true, active: !groupByFile }}
        title={groupByFile ? 'Show as a flat list' : 'Group by file'}
        aria-label={groupByFile ? 'Show as a flat list' : 'Group by file'}
        onclick={() => (groupByFile = !groupByFile)}
      >☷</button>
    </div>
  </header>
  <div class="problem-list">
    {#if filtered.length === 0}
      <div class="problem-empty">No problems detected.</div>
    {:else}
      {#each grouped as group (group.path)}
        {#if groupByFile}
          <div class="problem-file-heading">
            <span>▸</span>
            <span>{relativePath(group.path)}</span>
            <span class="problem-file-total">{group.items.length}</span>
          </div>
        {/if}
        {#each group.items as problem (problem.id)}
          <div class="problem-row-wrap">
            <button
              class="problem-row"
              onclick={() => onNavigate(
                problem.path,
                problem.line,
                problem.column,
                problem.endLine,
                problem.endColumn,
              )}
              title={`${problem.path}:${problem.line}:${problem.column} · ${problem.source}`}
            >
              <span class={`problem-severity severity-${problem.severity}`}>{symbol(problem)}</span>
              <span class="problem-message">{problem.message}</span>
              <span class="problem-location">{problem.line}:{problem.column}</span>
              <span class="problem-source">{problem.source}</span>
            </button>
            <button
              class="problem-action"
              title="Choose an AI agent to review this diagnostic"
              aria-label="Fix with AI"
              onclick={() => onFixWithAgent(problem)}
            >✦</button>
            {#if problem.lspDiagnostic}
              <button
                class="problem-action"
                title="Show language server quick fixes"
                aria-label="Show quick fixes"
                onclick={() => onQuickFix(problem)}
              >✣</button>
            {/if}
          </div>
        {/each}
      {/each}
    {/if}
  </div>
</section>
