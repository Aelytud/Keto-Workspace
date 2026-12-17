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
    type TabItem,
    type TableColumn
  } from '@aelytud/kronos-ui';
  import { ketoApi } from '$lib/api/keto.js';
  import CrdEditorDrawer from '$lib/components/CrdEditorDrawer.svelte';
  import { canAccessNetworkPolicies, canAccessQuotas } from '$lib/state/admin.js';
  import { session } from '$lib/state/session.svelte.js';
  import type { CrdEntryDto } from '$lib/types/keto.js';
  import { gitopsManagerLabel } from '$lib/workspace.js';

  type SettingsTab = 'quotas' | 'network-policies';

  const canQuotas = $derived(canAccessQuotas());
  const canNetpols = $derived(canAccessNetworkPolicies());

  const tabItems = $derived.by<TabItem[]>(() => {
    const items: TabItem[] = [];
    if (canQuotas) items.push({ value: 'quotas', label: 'Quotas' });
    if (canNetpols) items.push({ value: 'network-policies', label: 'Network policies' });
    return items;
  });

  const activeTab = $derived.by<SettingsTab>(() => {
    const param = page.url.searchParams.get('tab');
    if ((param === 'network-policies' || param === 'network') && canNetpols) {
      return 'network-policies';
    }
    if (param === 'quotas' && canQuotas) return 'quotas';
    return (tabItems[0]?.value as SettingsTab | undefined) ?? 'quotas';
  });

  const canManageCurrent = $derived.by(() => {
    if (session.isAdmin) return true;
    return activeTab === 'quotas'
      ? session.can('quotas.manage')
      : session.can('network_policies.manage');
  });

  function selectTab(next: string): void {
    void goto(`/settings?tab=${encodeURIComponent(next)}`, {
      replaceState: true,
      keepFocus: true,
      noScroll: true
    });
  }

  let crds = $state<CrdEntryDto[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);

  let editorOpen = $state(false);
  let editorEntry = $state<CrdEntryDto | null>(null);
  let deleteTarget = $state<CrdEntryDto | null>(null);
  let deleting = $state(false);

  async function loadCrds(): Promise<void> {
    if (tabItems.length === 0) {
      loading = false;
      return;
    }
    loading = true;
    error = null;
    try {
      crds = await ketoApi.adminListCrds(activeTab);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    void activeTab;
    void tabItems.length;
    void loadCrds();
  });

  function openCreate(): void {
    editorEntry = null;
    editorOpen = true;
  }

  function openEdit(entry: CrdEntryDto): void {
    editorEntry = entry;
    editorOpen = true;
  }

  async function confirmDelete(): Promise<void> {
    if (!deleteTarget || deleteTarget.gitops.managed) return;
    const target = deleteTarget;
    deleting = true;
    error = null;
    try {
      await ketoApi.adminDeleteCrd(activeTab, target.name);
      deleteTarget = null;
      pushToast({ title: `Deleted ${target.name}`, tone: 'danger' });
      await loadCrds();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      deleting = false;
    }
  }

  function asRecord(v: unknown): Record<string, unknown> {
    return v && typeof v === 'object' && !Array.isArray(v)
      ? (v as Record<string, unknown>)
      : {};
  }

  function asString(v: unknown, fallback = ''): string {
    return typeof v === 'string' ? v : fallback;
  }

  function quotaScopeText(entry: CrdEntryDto): string {
    const scope = asRecord(asRecord(entry.object).spec).scope;
    const s = asRecord(scope);
    const t = asString(s.type, 'Default');
    const subj = asString(s.subject);
    return subj ? `${t}: ${subj}` : t;
  }

  function quotaLimitsText(entry: CrdEntryDto): string {
    const limits = asRecord(asRecord(asRecord(entry.object).spec).limits);
    const parts = [
      limits.maxConcurrentWorkspaces !== undefined ? `${limits.maxConcurrentWorkspaces} conc` : null,
      asString(limits.maxTotalCpu) ? `${asString(limits.maxTotalCpu)} CPU` : null,
      asString(limits.maxTotalMemory) || null,
      typeof limits.maxTotalGpu === 'number' && limits.maxTotalGpu > 0 ? `${limits.maxTotalGpu} GPU` : null
    ].filter(Boolean);
    return parts.join(' · ') || '—';
  }

  function netpolModeText(entry: CrdEntryDto): string {
    return asString(asRecord(asRecord(entry.object).spec).mode, 'InternetOnly');
  }

  function netpolDnsText(entry: CrdEntryDto): string {
    const allow = asRecord(asRecord(entry.object).spec).allowDns;
    return allow === false ? 'DNS blocked' : 'DNS allowed';
  }

  type CrdRow = CrdEntryDto & Record<string, unknown>;

  const quotaColumns: TableColumn<CrdRow>[] = [
    { key: 'name', label: 'Name', mono: true, sortable: true },
    { key: 'scope', label: 'Scope', text: (r) => quotaScopeText(r) },
    { key: 'limits', label: 'Limits', mono: true, muted: true, text: (r) => quotaLimitsText(r) },
    { key: 'namespace', label: 'Namespace', mono: true, muted: true },
    { key: 'gitops', label: 'Management', render: gitopsCell }
  ];

  const netpolColumns: TableColumn<CrdRow>[] = [
    { key: 'name', label: 'Name', mono: true, sortable: true },
    { key: 'mode', label: 'Isolation mode', text: (r) => netpolModeText(r) },
    { key: 'dns', label: 'Cluster DNS', muted: true, text: (r) => netpolDnsText(r) },
    { key: 'namespace', label: 'Namespace', mono: true, muted: true },
    { key: 'gitops', label: 'Management', render: gitopsCell }
  ];

  const columns = $derived(activeTab === 'quotas' ? quotaColumns : netpolColumns);

  const headerMeta = $derived.by<MetaItem[]>(() => {
    if (tabItems.length === 0) return [];
    const label = activeTab === 'quotas' ? 'quotas' : 'policies';
    return [{ value: crds.length, label }];
  });
</script>

{#snippet gitopsCell(entry: CrdRow)}
  {#if entry.gitops.managed}
    <Status tone="warning">GitOps ({gitopsManagerLabel(entry.gitops.manager)})</Status>
  {:else}
    <Status tone="info" quiet>UI managed</Status>
  {/if}
{/snippet}

<PageLayout variant="settings">
  {#snippet header()}
    <PageHeader
      breadcrumbs={[{ label: 'System' }, { label: 'Settings' }]}
      title="Settings"
      description="Configure workspace resource quotas and network egress policies."
      meta={headerMeta}
      tabs={tabItems.length > 0 ? tabItems : undefined}
      {activeTab}
      ontabchange={selectTab}
    >
      {#snippet actions()}
        {#if tabItems.length > 0}
          <Button icon="refresh" {loading} onclick={loadCrds}>Refresh</Button>
          {#if canManageCurrent}
            <Button variant="primary" icon="plus" shortcut="c" onclick={openCreate}>
              New {activeTab === 'quotas' ? 'quota' : 'network policy'}
            </Button>
          {/if}
        {/if}
      {/snippet}
    </PageHeader>

    {#if loading && crds.length > 0}
      <LoadingBar />
    {/if}
  {/snippet}

  {#if tabItems.length === 0}
    <EmptyState
      title="Access restricted"
      description="Your account does not hold permissions to view quotas or network policies."
    />
  {:else if error}
    <ErrorState title="Could not load {activeTab}" description={error} onretry={loadCrds} />
  {:else if loading && crds.length === 0}
    <Skeleton lines={5} />
  {:else if crds.length === 0}
    <EmptyState
      title="No {activeTab === 'quotas' ? 'quotas' : 'network policies'} configured."
      description="Create a custom resource or sync one via GitOps."
    >
      {#snippet action()}
        {#if canManageCurrent}
          <Button size="sm" variant="primary" icon="plus" onclick={openCreate}>
            Create {activeTab === 'quotas' ? 'quota' : 'network policy'}
          </Button>
        {/if}
      {/snippet}
    </EmptyState>
  {:else}
    <Table
      {columns}
      rows={crds as CrdRow[]}
      rowKey={(e) => e.name}
      onrowclick={openEdit}
    >
      {#snippet rowActions(entry)}
        <div class="flex items-center gap-1">
          <Button size="sm" variant="ghost" onclick={() => openEdit(entry)}>
            {entry.gitops.managed || !canManageCurrent ? 'View YAML' : 'Edit'}
          </Button>
          {#if !entry.gitops.managed && canManageCurrent}
            <Button
              size="sm"
              variant="danger"
              icon="trash"
              label="Delete"
              onclick={() => (deleteTarget = entry)}
            />
          {/if}
        </div>
      {/snippet}
    </Table>
  {/if}
</PageLayout>

<CrdEditorDrawer
  bind:open={editorOpen}
  kind={activeTab}
  entry={editorEntry}
  onsaved={loadCrds}
/>

<ConfirmDialog
  open={deleteTarget !== null}
  title="Delete {deleteTarget?.kind ?? 'CRD'}"
  description="This permanently removes {deleteTarget?.name ?? ''} from the cluster."
  confirmLabel="Delete"
  tone="danger"
  loading={deleting}
  onclose={() => (deleteTarget = null)}
  onconfirm={confirmDelete}
/>
