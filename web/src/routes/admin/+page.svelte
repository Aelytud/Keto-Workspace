<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import {
    Button,
    ConfirmDialog,
    EmptyState,
    ErrorState,
    LoadingBar,
    PageHeader,
    PageLayout,
    Skeleton,
    Status,
    Table,
    errorMessage,
    pushToast,
    type MetaItem,
    type TableColumn
  } from '@aelytud/kronos-ui';
  import { ketoApi } from '$lib/api/keto.js';
  import { canAccessLiveSessions, legacyAdminRedirect } from '$lib/state/admin.js';
  import type { WorkspaceDto } from '$lib/types/keto.js';

  const legacyTarget = $derived(legacyAdminRedirect(page.url.searchParams.get('tab')));
  const canView = $derived(canAccessLiveSessions());

  let sessions = $state<WorkspaceDto[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let forceStopTarget = $state<WorkspaceDto | null>(null);
  let stopping = $state(false);

  $effect(() => {
    if (legacyTarget) {
      void goto(legacyTarget, { replaceState: true });
    }
  });

  async function loadSessions(): Promise<void> {
    if (!canView || legacyTarget) {
      loading = false;
      return;
    }
    loading = true;
    error = null;
    try {
      sessions = await ketoApi.adminListWorkspaces();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    void canView;
    void legacyTarget;
    void loadSessions();
  });

  async function confirmForceStop(): Promise<void> {
    if (!forceStopTarget) return;
    const id = forceStopTarget.name;
    stopping = true;
    error = null;
    try {
      await ketoApi.adminForceStop(id);
      forceStopTarget = null;
      pushToast({ title: `Force stopped ${id}`, tone: 'warning' });
      await loadSessions();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      stopping = false;
    }
  }

  type WsRow = WorkspaceDto & Record<string, unknown>;

  const sessionColumns: TableColumn<WsRow>[] = [
    { key: 'name', label: 'Workspace', mono: true, sortable: true },
    { key: 'owner', label: 'Owner', text: (r) => r.spec.owner.username },
    { key: 'template', label: 'Template', mono: true, muted: true, text: (r) => r.spec.templateRef },
    { key: 'node', label: 'Node', mono: true, muted: true, text: (r) => r.status.nodeName || '' },
    { key: 'conns', label: 'Conns', num: true, text: (r) => r.status.activeConnections },
    { key: 'phase', label: 'Phase', render: sessionPhaseCell }
  ];

  const headerMeta = $derived.by<MetaItem[]>(() => {
    const running = sessions.filter((s) => s.status.phase === 'Ready').length;
    const failed = sessions.filter((s) => s.status.phase === 'Failed').length;
    const items: MetaItem[] = [
      { value: sessions.length, label: 'sessions' },
      { value: running, label: 'ready', tone: running > 0 ? 'success' : undefined }
    ];
    if (failed > 0) {
      items.push({ value: failed, label: 'failed', tone: 'danger' });
    }
    return items;
  });
</script>

{#snippet sessionPhaseCell(r: WsRow)}
  <Status tone={r.status.phase === 'Ready' ? 'success' : r.status.phase === 'Failed' ? 'danger' : 'warning'}>
    {r.status.phase}
  </Status>
{/snippet}

{#if !legacyTarget}
  <PageLayout>
    {#snippet header()}
      <PageHeader
        breadcrumbs={[{ label: 'Workspaces', href: '/workspaces' }, { label: 'Live sessions' }]}
        title="Live sessions"
        description="Inspect and control active user workspaces across the cluster."
        meta={canView ? headerMeta : undefined}
      >
        {#snippet actions()}
          {#if canView}
            <Button icon="refresh" {loading} onclick={loadSessions}>Refresh</Button>
          {/if}
        {/snippet}
      </PageHeader>

      {#if loading && sessions.length > 0}
        <LoadingBar />
      {/if}
    {/snippet}

    {#if !canView}
      <EmptyState
        title="Access restricted"
        description="Your account needs the workspaces.manage permission to view live cluster sessions."
      />
    {:else if error}
      <ErrorState title="Could not load live sessions" description={error} onretry={loadSessions} />
    {:else if loading && sessions.length === 0}
      <Skeleton lines={5} />
    {:else if sessions.length === 0}
      <EmptyState
        title="No active workspaces in the cluster."
        description="Sessions launched by users will appear here."
      />
    {:else}
      <Table columns={sessionColumns} rows={sessions as WsRow[]} rowKey={(r) => r.name}>
        {#snippet rowActions(r)}
          {#if r.spec.desiredState === 'Running'}
            <Button
              size="sm"
              variant="danger"
              icon="power"
              label="Force stop"
              onclick={() => (forceStopTarget = r)}
            />
          {/if}
        {/snippet}
      </Table>
    {/if}
  </PageLayout>

  <ConfirmDialog
    open={forceStopTarget !== null}
    title="Force stop workspace"
    description="This immediately stops {forceStopTarget?.name ?? ''} owned by {forceStopTarget?.spec.owner.username ?? ''}. Any unsaved work inside ephemeral sessions will be lost."
    confirmLabel="Force stop"
    tone="danger"
    loading={stopping}
    onclose={() => (forceStopTarget = null)}
    onconfirm={confirmForceStop}
  />
{/if}
