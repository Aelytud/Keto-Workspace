<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import {
    AccessManager,
    BarGauge,
    Button,
    ChartPanel,
    ConfirmDialog,
    EmptyState,
    ErrorState,
    KpiStrip,
    LoadingBar,
    PageHeader,
    Panel,
    Skeleton,
    Status,
    SubNav,
    Table,
    errorMessage,
    pushToast,
    type BarGaugeItem,
    type KpiItem,
    type SubNavItem,
    type TableColumn
  } from '@aelytud/kronos-ui';
  import { api } from '$lib/api/client.js';
  import { ketoApi } from '$lib/api/keto.js';
  import CrdEditorDialog from '$lib/components/CrdEditorDialog.svelte';
  import { session } from '$lib/state/session.svelte.js';
  import type {
    ClusterCapacity,
    CrdEntryDto,
    CrdKindParam,
    NodeCapacity,
    WorkspaceDto
  } from '$lib/types/keto.js';

  type AdminTab = 'sessions' | 'capacity' | 'templates' | 'quotas' | 'network-policies' | 'access';

  const visibleTabs = $derived.by<SubNavItem[]>(() => {
    const items: SubNavItem[] = [];
    if (session.isAdmin || session.can('workspaces.manage')) {
      items.push({ id: 'sessions', label: 'Live sessions', icon: 'layers' });
    }
    if (session.isAdmin || session.can('capacity.read')) {
      items.push({ id: 'capacity', label: 'Cluster & GPU', icon: 'cpu' });
    }
    if (session.isAdmin || session.canAny('templates.read', 'templates.manage')) {
      items.push({ id: 'templates', label: 'Templates', icon: 'box' });
    }
    if (session.isAdmin || session.canAny('quotas.read', 'quotas.manage')) {
      items.push({ id: 'quotas', label: 'Quotas', icon: 'gauge' });
    }
    if (session.isAdmin || session.canAny('network_policies.read', 'network_policies.manage')) {
      items.push({ id: 'network-policies', label: 'Network policies', icon: 'network' });
    }
    if (session.canViewAccess) {
      items.push({ id: 'access', label: 'Access & Groups', icon: 'shield' });
    }
    return items;
  });

  const requestedTab = $derived(page.url.searchParams.get('tab') as AdminTab | null);

  let activeTab = $state<AdminTab>('sessions');
  $effect(() => {
    const allowedIds = visibleTabs.map((t) => t.id as AdminTab);
    if (requestedTab && allowedIds.includes(requestedTab)) {
      activeTab = requestedTab;
    } else if (allowedIds[0] && !allowedIds.includes(activeTab)) {
      activeTab = allowedIds[0];
    }
  });

  function switchTab(next: string): void {
    activeTab = next as AdminTab;
    void goto(`/admin?tab=${encodeURIComponent(next)}`, { replaceState: true, noScroll: true });
  }

  let sessions = $state<WorkspaceDto[]>([]);
  let capacity = $state<ClusterCapacity | null>(null);
  let crds = $state<CrdEntryDto[]>([]);
  let loading = $state(false);
  let error = $state<string | null>(null);

  let editorOpen = $state(false);
  let editorKind = $state<CrdKindParam>('templates');
  let editorEntry = $state<CrdEntryDto | null>(null);
  let deleteTarget = $state<{ kind: CrdKindParam; entry: CrdEntryDto } | null>(null);

  const canManageCurrentCrd = $derived.by(() => {
    if (session.isAdmin) return true;
    if (activeTab === 'templates') return session.can('templates.manage');
    if (activeTab === 'quotas') return session.can('quotas.manage');
    if (activeTab === 'network-policies') return session.can('network_policies.manage');
    return false;
  });

  async function loadTab(): Promise<void> {
    if (activeTab === 'access') {
      error = null;
      loading = false;
      return;
    }
    if (visibleTabs.length === 0) {
      loading = false;
      return;
    }
    loading = true;
    error = null;
    try {
      if (activeTab === 'sessions') {
        sessions = await ketoApi.adminListWorkspaces();
      } else if (activeTab === 'capacity') {
        capacity = await ketoApi.adminCapacity();
      } else {
        crds = await ketoApi.adminListCrds(activeTab);
      }
    } catch (err) {
      error = errorMessage(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    void activeTab;
    void visibleTabs.length;
    void loadTab();
  });

  async function handleForceStop(id: string): Promise<void> {
    error = null;
    try {
      await ketoApi.adminForceStop(id);
      pushToast({ title: `Force stopped ${id}`, tone: 'warning' });
      await loadTab();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  function openCreateCrd(kind: CrdKindParam): void {
    editorKind = kind;
    editorEntry = null;
    editorOpen = true;
  }

  function openEditCrd(kind: CrdKindParam, entry: CrdEntryDto): void {
    editorKind = kind;
    editorEntry = entry;
    editorOpen = true;
  }

  async function confirmDeleteCrd(): Promise<void> {
    if (!deleteTarget) return;
    const { kind, entry } = deleteTarget;
    deleteTarget = null;
    if (entry.gitops.managed) return;
    error = null;
    try {
      await ketoApi.adminDeleteCrd(kind, entry.name);
      pushToast({ title: `Deleted ${entry.name}`, tone: 'danger' });
      await loadTab();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  function formatGiB(bytes: number): string {
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GiB`;
  }

  type WsRow = WorkspaceDto & Record<string, unknown>;
  type NodeRow = NodeCapacity & Record<string, unknown>;
  type CrdRow = CrdEntryDto & Record<string, unknown>;

  const sessionColumns: TableColumn<WsRow>[] = [
    { key: 'name', label: 'Workspace', mono: true, sortable: true },
    { key: 'owner', label: 'Owner', text: (r) => r.spec.owner.username },
    { key: 'template', label: 'Template', mono: true, muted: true, text: (r) => r.spec.templateRef },
    { key: 'node', label: 'Node', mono: true, muted: true, text: (r) => r.status.nodeName || '–' },
    { key: 'conns', label: 'Conns', num: true, text: (r) => r.status.activeConnections },
    { key: 'phase', label: 'Phase', render: sessionPhaseCell }
  ];

  const nodeColumns: TableColumn<NodeRow>[] = [
    { key: 'name', label: 'Node', mono: true, sortable: true },
    {
      key: 'cpu',
      label: 'CPU requested',
      mono: true,
      num: true,
      text: (n) =>
        `${(n.cpuRequestedMillicores / 1000).toFixed(1)} / ${(n.cpuAllocatableMillicores / 1000).toFixed(1)} vCPU`
    },
    {
      key: 'mem',
      label: 'Memory requested',
      mono: true,
      num: true,
      text: (n) => `${formatGiB(n.memoryRequestedBytes)} / ${formatGiB(n.memoryAllocatableBytes)}`
    },
    { key: 'ready', label: 'State', render: nodeStateCell }
  ];

  const crdColumns: TableColumn<CrdRow>[] = [
    { key: 'name', label: 'Name', mono: true, sortable: true },
    { key: 'kind', label: 'Kind', muted: true },
    { key: 'namespace', label: 'Namespace', mono: true, muted: true },
    { key: 'gitops', label: 'Management', render: crdGitOpsCell }
  ];

  const capacityKpis = $derived.by<KpiItem[]>(() => {
    if (!capacity) return [];
    const allReady = capacity.readyNodes === capacity.nodes.length;
    return [
      {
        label: 'Ready nodes',
        color: allReady ? undefined : 'amber',
        value: `${capacity.readyNodes} / ${capacity.nodes.length}`
      },
      {
        label: 'CPU requested',
        value: (capacity.requestedCpuMillicores / 1000).toFixed(1),
        unit: `/ ${(capacity.totalCpuMillicores / 1000).toFixed(1)} vCPU`
      },
      {
        label: 'Memory requested',
        value: (capacity.requestedMemoryBytes / (1024 * 1024 * 1024)).toFixed(1),
        unit: `/ ${formatGiB(capacity.totalMemoryBytes)}`
      }
    ];
  });

  const cpuNodeGauges = $derived.by<BarGaugeItem[]>(() =>
    (capacity?.nodes ?? []).map((n) => ({
      label: n.name,
      value: Number((n.cpuRequestedMillicores / 1000).toFixed(2)),
      max: Math.max(1, Number((n.cpuAllocatableMillicores / 1000).toFixed(2))),
      display: `${(n.cpuRequestedMillicores / 1000).toFixed(1)} / ${(n.cpuAllocatableMillicores / 1000).toFixed(1)} vCPU`,
      warnAt: 0.8,
      dangerAt: 0.95
    }))
  );

  const memNodeGauges = $derived.by<BarGaugeItem[]>(() =>
    (capacity?.nodes ?? []).map((n) => ({
      label: n.name,
      value: Number((n.memoryRequestedBytes / 1024 ** 3).toFixed(2)),
      max: Math.max(1, Number((n.memoryAllocatableBytes / 1024 ** 3).toFixed(2))),
      display: `${formatGiB(n.memoryRequestedBytes)} / ${formatGiB(n.memoryAllocatableBytes)}`,
      warnAt: 0.8,
      dangerAt: 0.95
    }))
  );

  const gpuBars = $derived.by<BarGaugeItem[]>(() =>
    (capacity?.gpus ?? []).map((g) => ({
      label: g.resourceName,
      value: g.allocated,
      max: Math.max(1, g.total),
      display: `${g.allocated} used · ${g.available} free / ${g.total}`,
      warnAt: 0.8,
      dangerAt: 0.95
    }))
  );
</script>

{#snippet sessionPhaseCell(r: WsRow)}
  <Status tone={r.status.phase === 'Ready' ? 'success' : r.status.phase === 'Failed' ? 'danger' : 'warning'}>
    {r.status.phase}
  </Status>
{/snippet}

{#snippet nodeStateCell(n: NodeRow)}
  <Status tone={n.ready ? 'success' : 'danger'}>{n.ready ? 'Ready' : 'NotReady'}</Status>
{/snippet}

{#snippet crdGitOpsCell(entry: CrdRow)}
  {#if entry.gitops.managed}
    <Status tone="warning">GitOps ({entry.gitops.manager ?? 'managed'})</Status>
  {:else}
    <Status tone="info" quiet>UI managed</Status>
  {/if}
{/snippet}

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'Keto' }, { label: 'Admin console' }]}
    title="Admin console"
    description="Cluster utilization, active sessions, GitOps-aware CRD management, and Authentik group RBAC."
  >
    {#snippet actions()}
      {#if activeTab !== 'access'}
        <Button icon="refresh" loading={loading} onclick={loadTab}>Refresh</Button>
      {/if}
      {#if (activeTab === 'templates' || activeTab === 'quotas' || activeTab === 'network-policies') && canManageCurrentCrd}
        <Button
          variant="primary"
          icon="plus"
          shortcut="c"
          onclick={() => openCreateCrd(activeTab as CrdKindParam)}
        >
          New {activeTab}
        </Button>
      {/if}
    {/snippet}
  </PageHeader>

  {#if visibleTabs.length > 0}
    <div style="padding: 0 var(--space-6); border-bottom: 1px solid var(--border-subtle)">
      <SubNav items={visibleTabs} active={activeTab} onchange={switchTab} />
    </div>
  {/if}

  {#if loading}
    <LoadingBar />
  {/if}

  {#if visibleTabs.length === 0}
    <div class="u-main-body">
      <EmptyState
        title="No admin permissions"
        description="Your account does not hold permissions for admin console tabs."
      />
    </div>
  {:else if error}
    <div class="u-main-body">
      <ErrorState title="Admin request failed" description={error} onretry={loadTab} />
    </div>
  {:else if activeTab === 'access'}
    <div class="u-main-body">
      <AccessManager {api} canManage={session.canManageAccess} />
    </div>
  {:else if activeTab === 'sessions'}
    <div class="u-main-body">
      {#if loading && sessions.length === 0}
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
                onclick={() => handleForceStop(r.name)}
              />
            {/if}
          {/snippet}
        </Table>
      {/if}
    </div>
  {:else if activeTab === 'capacity'}
    {#if loading && !capacity}
      <div class="u-main-body"><Skeleton lines={6} /></div>
    {:else if capacity}
      <div class="u-board">
        <Panel title="Cluster utilization">
          <KpiStrip items={capacityKpis} />
        </Panel>
        <div class="k-charts-2">
          <ChartPanel title="Node CPU allocation" description="Requested vCPU vs allocatable node capacity">
            <BarGauge items={cpuNodeGauges} />
          </ChartPanel>
          <ChartPanel title="Node memory allocation" description="Requested GiB vs allocatable node memory">
            <BarGauge items={memNodeGauges} />
          </ChartPanel>
        </div>
        {#if gpuBars.length > 0}
          <ChartPanel title="Cluster GPU pools" description="Allocated accelerators across node pools">
            <BarGauge items={gpuBars} />
          </ChartPanel>
        {/if}
        <Panel title="Nodes" flush>
          <Table columns={nodeColumns} rows={capacity.nodes as NodeRow[]} rowKey={(n) => n.name} />
        </Panel>
      </div>
    {/if}
  {:else}
    <div class="u-main-body">
      {#if loading && crds.length === 0}
        <Skeleton lines={5} />
      {:else if crds.length === 0}
        <EmptyState
          title="No {activeTab} configured."
          description="Create a custom resource or sync one via GitOps."
        >
          {#snippet action()}
            {#if canManageCurrentCrd}
              <Button
                size="sm"
                variant="primary"
                icon="plus"
                onclick={() => openCreateCrd(activeTab as CrdKindParam)}
              >
                Create {activeTab}
              </Button>
            {/if}
          {/snippet}
        </EmptyState>
      {:else}
        <Table
          columns={crdColumns}
          rows={crds as CrdRow[]}
          rowKey={(e) => e.name}
          onrowclick={(e) => openEditCrd(activeTab as CrdKindParam, e)}
        >
          {#snippet rowActions(entry)}
            <div class="flex items-center gap-1">
              <Button
                size="sm"
                variant="ghost"
                onclick={() => openEditCrd(activeTab as CrdKindParam, entry)}
              >
                {entry.gitops.managed || !canManageCurrentCrd ? 'View YAML' : 'Edit'}
              </Button>
              {#if !entry.gitops.managed && canManageCurrentCrd}
                <Button
                  size="sm"
                  variant="danger"
                  icon="trash"
                  label="Delete"
                  onclick={() =>
                    (deleteTarget = { kind: activeTab as CrdKindParam, entry })}
                />
              {/if}
            </div>
          {/snippet}
        </Table>
      {/if}
    </div>
  {/if}
</div>

<CrdEditorDialog
  bind:open={editorOpen}
  kind={editorKind}
  entry={editorEntry}
  onsaved={loadTab}
/>

<ConfirmDialog
  open={deleteTarget !== null}
  title="Delete {deleteTarget?.entry.kind ?? 'CRD'}"
  description="This permanently removes {deleteTarget?.entry.name ?? ''} from the cluster."
  confirmLabel="Delete CRD"
  tone="danger"
  onclose={() => (deleteTarget = null)}
  onconfirm={confirmDeleteCrd}
/>
