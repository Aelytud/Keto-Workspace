<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import {
    AccessManager,
    BarGauge,
    Button,
    Callout,
    ChartPanel,
    Checkbox,
    ConfirmDialog,
    EmptyState,
    ErrorState,
    Input,
    LoadingBar,
    PageHeader,
    Panel,
    Skeleton,
    Status,
    Tabs,
    Table,
    TagInput,
    errorMessage,
    pushToast,
    type BarGaugeItem,
    type TabItem,
    type TableColumn
  } from '@aelytud/kronos-ui';
  import { api } from '$lib/api/client.js';
  import { ketoApi } from '$lib/api/keto.js';
  import CrdEditorDialog from '$lib/components/CrdEditorDialog.svelte';
  import { session } from '$lib/state/session.svelte.js';
  import { gitopsManagerLabel } from '$lib/workspace.js';
  import type {
    ClusterCapacity,
    CrdEntryDto,
    CrdKindParam,
    NodeCapacity,
    TemplateAccessPolicy,
    TemplateAccessTargetDto,
    WorkspaceDto
  } from '$lib/types/keto.js';

  type AdminTab = 'sessions' | 'capacity' | 'templates' | 'quotas' | 'network-policies' | 'access';

  const visibleTabs = $derived.by<TabItem[]>(() => {
    const items: TabItem[] = [];
    if (session.isAdmin || session.can('workspaces.manage')) {
      items.push({ value: 'sessions', label: 'Live sessions' });
    }
    if (session.isAdmin || session.can('capacity.read')) {
      items.push({ value: 'capacity', label: 'Cluster & GPU' });
    }
    if (session.isAdmin || session.canAny('templates.read', 'templates.manage')) {
      items.push({ value: 'templates', label: 'Templates' });
    }
    if (session.isAdmin || session.canAny('quotas.read', 'quotas.manage')) {
      items.push({ value: 'quotas', label: 'Quotas' });
    }
    if (session.isAdmin || session.canAny('network_policies.read', 'network_policies.manage')) {
      items.push({ value: 'network-policies', label: 'Network policies' });
    }
    if (session.canViewAccess) {
      items.push({ value: 'access', label: 'Access & Groups' });
    }
    return items;
  });

  const requestedTab = $derived(page.url.searchParams.get('tab') as AdminTab | null);

  let activeTab = $state<AdminTab>('sessions');
  $effect(() => {
    const allowedIds = visibleTabs.map((t) => t.value as AdminTab);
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

  let tplPolicy = $state<TemplateAccessPolicy>({ groups: [], users: [] });
  let tplTargets = $state<TemplateAccessTargetDto[]>([]);
  let tplRbacGroups = $state<string[]>([]);
  let tplAccessLoaded = $state(false);
  let tplAccessSaving = $state(false);
  let newGroupName = $state('');
  let newGroupDesc = $state('');
  let newUserName = $state('');

  const canManageCurrentCrd = $derived.by(() => {
    if (session.isAdmin) return true;
    if (activeTab === 'templates') return session.can('templates.manage');
    if (activeTab === 'quotas') return session.can('quotas.manage');
    if (activeTab === 'network-policies') return session.can('network_policies.manage');
    return false;
  });

  function toggleTplItem(list: string[], name: string): string[] {
    return list.includes(name) ? list.filter((x) => x !== name) : [...list, name];
  }

  function addAccessGroup(): void {
    const name = newGroupName.trim();
    if (!name) return;
    if (tplPolicy.groups.some((g) => g.name.toLowerCase() === name.toLowerCase())) {
      pushToast({ title: `Group "${name}" already exists`, tone: 'warning' });
      return;
    }
    tplPolicy = {
      ...tplPolicy,
      groups: [
        ...tplPolicy.groups,
        { name, description: newGroupDesc.trim() || null, members: [], templates: [] }
      ]
    };
    newGroupName = '';
    newGroupDesc = '';
  }

  function removeAccessGroup(idx: number): void {
    tplPolicy = {
      ...tplPolicy,
      groups: tplPolicy.groups.filter((_, i) => i !== idx)
    };
  }

  function addAccessUser(): void {
    const username = newUserName.trim();
    if (!username) return;
    if (tplPolicy.users.some((u) => u.username.toLowerCase() === username.toLowerCase())) {
      pushToast({ title: `User "${username}" already exists`, tone: 'warning' });
      return;
    }
    tplPolicy = {
      ...tplPolicy,
      users: [...tplPolicy.users, { username, templates: [] }]
    };
    newUserName = '';
  }

  function removeAccessUser(idx: number): void {
    tplPolicy = {
      ...tplPolicy,
      users: tplPolicy.users.filter((_, i) => i !== idx)
    };
  }

  async function saveTemplateAccess(): Promise<void> {
    tplAccessSaving = true;
    try {
      tplPolicy = await ketoApi.adminSaveTemplateAccess(tplPolicy);
      pushToast({ title: 'App & desktop access saved', tone: 'success' });
    } catch (err) {
      pushToast({ title: 'Could not save access policy', description: errorMessage(err), tone: 'danger' });
    } finally {
      tplAccessSaving = false;
    }
  }

  async function loadTab(): Promise<void> {
    if (activeTab === 'access') {
      error = null;
      loading = true;
      try {
        const res = await ketoApi.adminGetTemplateAccess();
        tplPolicy = res.policy;
        tplTargets = res.templates;
        tplRbacGroups = res.rbacGroups;
        tplAccessLoaded = true;
      } catch (err) {
        error = errorMessage(err);
      } finally {
        loading = false;
      }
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
    { key: 'node', label: 'Node', mono: true, muted: true, text: (r) => r.status.nodeName || '' },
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
    <Status tone="warning">GitOps ({gitopsManagerLabel(entry.gitops.manager)})</Status>
  {:else}
    <Status tone="info" quiet>UI managed</Status>
  {/if}
{/snippet}

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'Keto Workspace' }, { label: 'Admin console' }]}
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
      <Tabs items={visibleTabs} value={activeTab} onchange={switchTab} />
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
    <div class="u-main-body kx-access-stack">
      <Panel title="Apps & desktops access" pill="Default deny">
        {#snippet aside()}
          {#if session.canManageAccess || session.can('templates.manage')}
            <Button size="sm" variant="primary" loading={tplAccessSaving} onclick={() => void saveTemplateAccess()}>Save access</Button>
          {/if}
        {/snippet}
        <div class="kx-acl">
          <Callout tone="info" word="Default deny">
            Users without an explicit group or user assignment see zero apps or desktops. Match Authentik group names (e.g. <span class="u-mono">grp-friends</span>) or list usernames directly inside custom Keto groups.
          </Callout>

          <section class="kx-acl-sec">
            <div class="kx-acl-head">
              <h3>Groups ({tplPolicy.groups.length})</h3>
              {#if tplRbacGroups.length > 0}
                <span class="kx-acl-hint">Known Authentik groups: {tplRbacGroups.join(', ')}</span>
              {/if}
            </div>
            {#if session.canManageAccess || session.can('templates.manage')}
              <div class="kx-acl-add">
                <Input bind:value={newGroupName} placeholder="Group name (e.g. friends or grp-friends)" />
                <Input bind:value={newGroupDesc} placeholder="Description (optional)" />
                <Button size="sm" onclick={addAccessGroup}>Add group</Button>
              </div>
            {/if}
            {#if tplAccessLoaded && tplPolicy.groups.length === 0}
              <p class="kx-acl-empty">No app access groups configured yet.</p>
            {:else}
              <div class="kx-acl-cards">
                {#each tplPolicy.groups as g, gi (g.name)}
                  <div class="kx-acl-card">
                    <div class="kx-acl-card-top">
                      <div>
                        <strong>{g.name}</strong>
                        {#if g.description}<span> · {g.description}</span>{/if}
                      </div>
                      {#if session.canManageAccess || session.can('templates.manage')}
                        <Button size="sm" variant="ghost" onclick={() => removeAccessGroup(gi)}>Remove</Button>
                      {/if}
                    </div>
                    <TagInput
                      bind:value={g.members}
                      label="Extra member usernames (in addition to Authentik group members)"
                      placeholder="Add username..."
                      disabled={!session.canManageAccess && !session.can('templates.manage')}
                    />
                    <div class="kx-acl-tpls">
                      <span class="kx-acl-tpls-lbl">Allowed apps & desktops:</span>
                      <div class="kx-acl-checks">
                        {#each tplTargets as tpl (tpl.name)}
                          <Checkbox
                            label={tpl.displayName}
                            checked={g.templates.includes(tpl.name)}
                            disabled={!session.canManageAccess && !session.can('templates.manage')}
                            onchange={() => {
                              g.templates = toggleTplItem(g.templates, tpl.name);
                            }}
                          />
                        {/each}
                      </div>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
          </section>

          <section class="kx-acl-sec">
            <div class="kx-acl-head">
              <h3>Individual users ({tplPolicy.users.length})</h3>
            </div>
            {#if session.canManageAccess || session.can('templates.manage')}
              <div class="kx-acl-add">
                <Input bind:value={newUserName} placeholder="Username (e.g. alice)" />
                <Button size="sm" onclick={addAccessUser}>Add user</Button>
              </div>
            {/if}
            {#if tplAccessLoaded && tplPolicy.users.length === 0}
              <p class="kx-acl-empty">No direct user overrides configured.</p>
            {:else}
              <div class="kx-acl-cards">
                {#each tplPolicy.users as u, ui (u.username)}
                  <div class="kx-acl-card">
                    <div class="kx-acl-card-top">
                      <strong>{u.username}</strong>
                      {#if session.canManageAccess || session.can('templates.manage')}
                        <Button size="sm" variant="ghost" onclick={() => removeAccessUser(ui)}>Remove</Button>
                      {/if}
                    </div>
                    <div class="kx-acl-tpls">
                      <span class="kx-acl-tpls-lbl">Allowed apps & desktops:</span>
                      <div class="kx-acl-checks">
                        {#each tplTargets as tpl (tpl.name)}
                          <Checkbox
                            label={tpl.displayName}
                            checked={u.templates.includes(tpl.name)}
                            disabled={!session.canManageAccess && !session.can('templates.manage')}
                            onchange={() => {
                              u.templates = toggleTplItem(u.templates, tpl.name);
                            }}
                          />
                        {/each}
                      </div>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
          </section>
        </div>
      </Panel>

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
        <p class="x-sum">
          {capacity.readyNodes} of {capacity.nodes.length} nodes ready{#if capacity.readyNodes < capacity.nodes.length} (<strong>{capacity.nodes.length - capacity.readyNodes} not reachable</strong>){/if}.
          Machines have reserved {(capacity.requestedCpuMillicores / 1000).toFixed(1)} of {(capacity.totalCpuMillicores / 1000).toFixed(1)} CPU cores
          and {(capacity.requestedMemoryBytes / 1024 ** 3).toFixed(1)} of {formatGiB(capacity.totalMemoryBytes)} memory.
        </p>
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

<style>
  .x-sum { margin: 0; font-size: 14px; line-height: 22px; color: var(--ink-muted); font-variant-numeric: tabular-nums; }
  .x-sum strong { color: var(--ink); font-weight: 500; }
  .kx-access-stack { display: flex; flex-direction: column; gap: 20px; }
  .kx-acl { display: flex; flex-direction: column; gap: 20px; }
  .kx-acl-sec { display: flex; flex-direction: column; gap: 10px; }
  .kx-acl-head { display: flex; flex-wrap: wrap; align-items: baseline; justify-content: space-between; gap: 8px; }
  .kx-acl-head h3 { margin: 0; font-size: 14px; font-weight: 600; color: var(--ink); }
  .kx-acl-hint { font-size: 12px; color: var(--ink-subtle); }
  .kx-acl-add { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .kx-acl-add > :global(.u-field) { flex: 1; min-width: 180px; }
  .kx-acl-empty { margin: 0; font-size: 13px; color: var(--ink-muted); }
  .kx-acl-cards { display: flex; flex-direction: column; gap: 10px; }
  .kx-acl-card { display: flex; flex-direction: column; gap: 10px; padding: 12px 14px; border-radius: var(--radius-md); background: var(--bg-200); box-shadow: inset 0 0 0 1px var(--line); }
  .kx-acl-card-top { display: flex; align-items: center; justify-content: space-between; gap: 8px; font-size: 13px; }
  .kx-acl-card-top span { color: var(--ink-muted); }
  .kx-acl-tpls { display: flex; flex-direction: column; gap: 6px; }
  .kx-acl-tpls-lbl { font-size: 12px; color: var(--ink-muted); }
  .kx-acl-checks { display: flex; flex-wrap: wrap; gap: 8px 16px; }
</style>
