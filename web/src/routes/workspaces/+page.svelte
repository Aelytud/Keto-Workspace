<script lang="ts">
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import {
    Button,
    ConfirmDialog,
    EmptyState,
    ErrorState,
    Input,
    Inspector,
    KeyValue,
    LoadingBar,
    PageHeader,
    Section,
    Segmented,
    SessionCard,
    Skeleton,
    Status,
    Table,
    Timeline,
    pushToast,
    type MetaItem,
    type RailIconName,
    type TableColumn,
    type TimelineItem,
    type Tone
  } from '@aelytud/kronos-ui';
  import { ketoApi } from '$lib/api/keto.js';
  import { errorMessage } from '@aelytud/kronos-ui';
  import { getQuota, refreshQuota } from '$lib/state/session.svelte.js';
  import type { WorkspaceDto, WorkspacePhase } from '$lib/types/keto.js';

  const quota = $derived(getQuota());

  let workspaces = $state<WorkspaceDto[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let busyId = $state<string | null>(null);
  let search = $state('');
  let viewMode = $state<'cards' | 'table'>('cards');
  let selectedName = $state<string | null>(page.url.searchParams.get('ws'));
  let resetTargetId = $state<string | null>(null);
  let deleteTargetId = $state<string | null>(null);

  async function loadWorkspaces(): Promise<void> {
    loading = true;
    error = null;
    try {
      const [list] = await Promise.all([ketoApi.getWorkspaces(), refreshQuota()]);
      workspaces = list;
      if (!selectedName && list[0]) {
        selectedName = list[0].name;
      }
    } catch (err) {
      error = errorMessage(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    void loadWorkspaces();
  });

  function phaseTone(phase: WorkspacePhase): Tone | undefined {
    if (phase === 'Ready') return 'success';
    if (phase === 'Failed') return 'danger';
    if (phase === 'Stopped' || phase === 'Stopping') return undefined;
    return 'warning';
  }

  function sessionState(phase: WorkspacePhase): 'starting' | 'running' | 'stopping' | 'stopped' | 'error' {
    if (phase === 'Ready') return 'running';
    if (phase === 'Failed') return 'error';
    if (phase === 'Stopping') return 'stopping';
    if (phase === 'Stopped') return 'stopped';
    return 'starting';
  }

  function wsIcon(ws: WorkspaceDto): RailIconName {
    const raw = (ws.template?.icon ?? '').trim().toLowerCase();
    const cat = (ws.template?.category ?? ws.spec.templateRef).toLowerCase();
    if (raw === 'terminal' || raw === 'globe' || raw === 'code' || raw === 'monitor' || raw === 'container' || raw === 'gamepad' || raw === 'box') {
      return raw;
    }
    if (cat.includes('browser') || cat.includes('firefox') || cat.includes('chrome')) return 'globe';
    if (cat.includes('code') || cat.includes('dev') || cat.includes('ide')) return 'code';
    if (cat.includes('game')) return 'gamepad';
    return 'monitor';
  }

  function wsHue(seed: string): number {
    return [...seed].reduce((a, c) => (a * 31 + c.charCodeAt(0)) % 360, 19);
  }

  const filtered = $derived.by(() => {
    const q = search.trim().toLowerCase();
    if (!q) return workspaces;
    return workspaces.filter(
      (ws) =>
        ws.name.toLowerCase().includes(q) ||
        ws.spec.templateRef.toLowerCase().includes(q) ||
        (ws.template?.displayName.toLowerCase().includes(q) ?? false) ||
        (ws.status.nodeName?.toLowerCase().includes(q) ?? false)
    );
  });

  const selectedWs = $derived(
    filtered.find((w) => w.name === selectedName) ?? filtered[0] ?? null
  );

  const headerMeta = $derived.by<MetaItem[]>(() => {
    const running = workspaces.filter((w) => w.status.phase === 'Ready').length;
    const failed = workspaces.filter((w) => w.status.phase === 'Failed').length;
    const items: MetaItem[] = [
      { value: workspaces.length, label: 'workspaces' },
      { value: running, label: 'ready', tone: running > 0 ? 'success' : undefined }
    ];
    if (failed > 0) {
      items.push({ value: failed, label: 'failed', tone: 'danger' });
    }
    if (quota?.effective?.limits.maxConcurrentWorkspaces !== undefined) {
      items.push({
        value: `${quota.usage.concurrentWorkspaces} / ${quota.effective.limits.maxConcurrentWorkspaces}`,
        label: 'sessions'
      });
    }
    return items;
  });

  async function handleResume(ws: WorkspaceDto): Promise<void> {
    busyId = ws.name;
    error = null;
    try {
      const updated = await ketoApi.launchWorkspace(ws.spec.templateRef);
      await goto(`/workspace/${encodeURIComponent(updated.name)}`);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busyId = null;
    }
  }

  async function handleStop(id: string): Promise<void> {
    busyId = id;
    error = null;
    try {
      await ketoApi.stopWorkspace(id);
      pushToast({ title: `Stopped ${id}`, tone: 'info' });
      await loadWorkspaces();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busyId = null;
    }
  }

  async function handleExtend(id: string): Promise<void> {
    busyId = id;
    error = null;
    try {
      await ketoApi.extendWorkspace(id);
      pushToast({ title: `Extended idle timeout for ${id}`, tone: 'success' });
      await loadWorkspaces();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busyId = null;
    }
  }

  async function confirmReset(): Promise<void> {
    if (!resetTargetId) return;
    const id = resetTargetId;
    resetTargetId = null;
    busyId = id;
    error = null;
    try {
      await ketoApi.resetWorkspacePvc(id);
      pushToast({ title: `Reset PVC for ${id}`, tone: 'warning' });
      await loadWorkspaces();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busyId = null;
    }
  }

  async function confirmDelete(): Promise<void> {
    if (!deleteTargetId) return;
    const id = deleteTargetId;
    deleteTargetId = null;
    busyId = id;
    error = null;
    try {
      await ketoApi.deleteWorkspace(id);
      pushToast({ title: `Deleted ${id}`, tone: 'danger' });
      await loadWorkspaces();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busyId = null;
    }
  }

  type WsRow = WorkspaceDto & Record<string, unknown>;

  const columns: TableColumn<WsRow>[] = [
    {
      key: 'name',
      label: 'Workspace',
      sortable: true,
      sortValue: (r) => r.name,
      render: nameCell
    },
    { key: 'template', label: 'Template', muted: true, text: (r) => r.template?.displayName || r.spec.templateRef },
    {
      key: 'storage',
      label: 'Storage',
      muted: true,
      text: (r) => (r.spec.ephemeral ? 'Ephemeral' : r.spec.pvcName || 'Persistent')
    },
    { key: 'node', label: 'Node', mono: true, muted: true, text: (r) => r.status.nodeName || '–' },
    { key: 'conns', label: 'Conns', num: true, text: (r) => r.status.activeConnections },
    { key: 'phase', label: 'Phase', render: phaseCell }
  ];

  const selectedTimeline = $derived<TimelineItem[]>(
    (selectedWs?.status.recentEvents ?? []).map((ev) => ({
      time: ev.timestamp ? new Date(ev.timestamp).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) : '–',
      title: ev.reason,
      detail: ev.message,
      tone: ev.eventType === 'Warning' ? 'warning' : 'info'
    }))
  );
</script>

{#snippet nameCell(r: WsRow)}
  <span class="u-name u-mono">{r.name}</span>
{/snippet}

{#snippet phaseCell(r: WsRow)}
  <Status tone={phaseTone(r.status.phase)}>{r.status.phase}</Status>
{/snippet}

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'Workspaces', href: '/' }, { label: 'Sessions' }]}
    title="Sessions"
    meta={headerMeta}
  >
    {#snippet actions()}
      <Button icon="refresh" loading={loading} onclick={loadWorkspaces}>Refresh</Button>
      <Button href="/" variant="primary" icon="plus" shortcut="c">Launch app</Button>
    {/snippet}
  </PageHeader>

  {#if loading && workspaces.length > 0}
    <LoadingBar />
  {/if}

  <div class="u-main-body">
    {#if error}
      <ErrorState title="Workspace request failed" description={error} onretry={loadWorkspaces} />
    {/if}

    <div class="u-toolbar">
      <Input icon="search" placeholder="Filter workspaces" hotkey="/" bind:value={search} />
      <Segmented
        items={[
          { value: 'cards', label: 'Cards' },
          { value: 'table', label: 'Table' }
        ]}
        value={viewMode}
        onchange={(v) => (viewMode = v === 'table' ? 'table' : 'cards')}
      />
      <span class="u-spacer"></span>
      <span class="u-muted" style:font-size="13px">{filtered.length} shown</span>
    </div>

    {#if loading && workspaces.length === 0}
      <Skeleton lines={5} />
    {:else if filtered.length === 0}
      <EmptyState
        title="No running or saved workspaces yet."
        description="Launch a desktop or browser environment from the catalog."
        backdrop="contours"
      >
        {#snippet action()}
          <Button href="/" variant="primary" size="sm">Browse catalog</Button>
        {/snippet}
      </EmptyState>
    {:else if viewMode === 'cards'}
      <div class="k-session-grid">
        {#each filtered as ws (ws.name)}
          <SessionCard
            name={ws.name}
            detail={ws.template?.displayName || ws.spec.templateRef}
            state={sessionState(ws.status.phase)}
            icon={wsIcon(ws)}
            hue={wsHue(ws.template?.displayName || ws.name)}
            started={ws.status.startedAt ? new Date(ws.status.startedAt).getTime() : undefined}
            facts={[
              ws.spec.ephemeral ? 'Ephemeral' : 'Persistent',
              ws.status.nodeName || 'Scheduling',
              `${ws.status.activeConnections} conn${ws.status.activeConnections === 1 ? '' : 's'}`
            ]}
            openLabel={ws.status.phase === 'Ready' ? 'Connect' : 'Open stream'}
            onopen={() => void goto(`/workspace/${encodeURIComponent(ws.name)}`)}
          >
            {#snippet actions()}
              {#if ws.spec.desiredState === 'Running'}
                <Button
                  size="sm"
                  variant="success"
                  icon="external"
                  href={`/workspace/${encodeURIComponent(ws.name)}`}
                >
                  Connect
                </Button>
                {#if ws.status.phase === 'Ready'}
                  <Button
                    size="sm"
                    variant="warning"
                    icon="clock"
                    loading={busyId === ws.name}
                    onclick={() => handleExtend(ws.name)}
                  >
                    Extend
                  </Button>
                {/if}
                <Button
                  size="sm"
                  variant="danger"
                  icon="power"
                  loading={busyId === ws.name}
                  onclick={() => handleStop(ws.name)}
                >
                  Stop
                </Button>
              {:else}
                <Button
                  size="sm"
                  variant="success"
                  icon="power"
                  loading={busyId === ws.name}
                  onclick={() => handleResume(ws)}
                >
                  Start
                </Button>
              {/if}
              <Button
                size="sm"
                variant="ghost"
                onclick={() => (selectedName = ws.name)}
              >
                Inspect
              </Button>
            {/snippet}
          </SessionCard>
        {/each}
      </div>
    {:else}
      <Table
        {columns}
        rows={filtered as WsRow[]}
        rowKey={(r) => r.name}
        selected={selectedWs?.name ?? null}
        onrowclick={(r) => (selectedName = r.name)}
      >
        {#snippet rowActions(r)}
          {#if r.spec.desiredState === 'Running'}
            <Button
              size="sm"
              variant="ghost"
              icon="external"
              label="Connect"
              href={`/workspace/${encodeURIComponent(r.name)}`}
            />
          {:else}
            <Button
              size="sm"
              variant="ghost"
              icon="power"
              label="Start"
              loading={busyId === r.name}
              onclick={() => handleResume(r)}
            />
          {/if}
        {/snippet}
      </Table>
    {/if}
  </div>
</div>

{#if selectedWs}
  <Inspector
    title={selectedWs.template?.displayName || selectedWs.spec.templateRef}
    subtitle="{selectedWs.name} · {selectedWs.status.nodeName || 'unscheduled'}"
  >
    {#snippet status()}
      <Status tone={phaseTone(selectedWs.status.phase)}>{selectedWs.status.phase}</Status>
    {/snippet}

    {#snippet actions()}
      {#if selectedWs.spec.desiredState === 'Running'}
        <Button
          size="sm"
          variant="success"
          icon="external"
          href={`/workspace/${encodeURIComponent(selectedWs.name)}`}
        >
          Connect
        </Button>
        {#if selectedWs.status.phase === 'Ready'}
          <Button
            size="sm"
            variant="warning"
            icon="clock"
            loading={busyId === selectedWs.name}
            onclick={() => handleExtend(selectedWs.name)}
          >
            Extend
          </Button>
        {/if}
        <Button
          size="sm"
          variant="danger"
          icon="power"
          loading={busyId === selectedWs.name}
          onclick={() => handleStop(selectedWs.name)}
        >
          Stop
        </Button>
      {:else}
        <Button
          size="sm"
          variant="success"
          icon="power"
          loading={busyId === selectedWs.name}
          onclick={() => handleResume(selectedWs)}
        >
          Start
        </Button>
      {/if}
      {#if selectedWs.resetAllowed}
        <Button
          size="sm"
          variant="ghost"
          icon="refresh"
          label="Reset PVC"
          loading={busyId === selectedWs.name}
          onclick={() => (resetTargetId = selectedWs.name)}
        />
      {/if}
      <Button
        size="sm"
        variant="danger"
        icon="trash"
        label="Delete workspace"
        loading={busyId === selectedWs.name}
        onclick={() => (deleteTargetId = selectedWs.name)}
      />
    {/snippet}

    <Section title="Details">
      <KeyValue
        items={[
          { label: 'ID', value: selectedWs.name, mono: true, copy: true },
          { label: 'Template', value: selectedWs.spec.templateRef, mono: true },
          { label: 'Mode', value: selectedWs.spec.ephemeral ? 'Ephemeral' : 'Persistent' },
          { label: 'PVC', value: selectedWs.spec.pvcName || '–', mono: true },
          { label: 'Node', value: selectedWs.status.nodeName || '–', mono: true },
          { label: 'Connections', value: selectedWs.status.activeConnections }
        ]}
      />
    </Section>

    {#if selectedTimeline.length > 0}
      <Section title="Recent events">
        <Timeline dense items={selectedTimeline} />
      </Section>
    {/if}
  </Inspector>
{/if}

<ConfirmDialog
  open={resetTargetId !== null}
  title="Reset persistent PVC"
  description="This permanently deletes and recreates the PVC volume for this workspace."
  confirmLabel="Reset PVC"
  tone="danger"
  onclose={() => (resetTargetId = null)}
  onconfirm={confirmReset}
/>

<ConfirmDialog
  open={deleteTargetId !== null}
  title="Delete workspace"
  description="This permanently deletes the workspace and its associated pod."
  confirmLabel="Delete workspace"
  tone="danger"
  onclose={() => (deleteTargetId = null)}
  onconfirm={confirmDelete}
/>
