<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import {
    Button,
    Callout,
    RefreshButton,
    ConfirmDialog,
    EmptyState,
    ErrorState,
    PageHeader,
    PageLayout,
    Table,
    errorMessage,
    pushToast,
    type TabItem,
    type TableColumn, Reveal
  } from '@aelytud/kronos-ui';
  import { ketoApi } from '$lib/api/keto.js';
  import CrdEditorDrawer from '$lib/components/CrdEditorDrawer.svelte';
  import { canAccessNetworkPolicies, canAccessQuotas } from '$lib/state/admin.js';
  import { session } from '$lib/state/session.svelte.js';
  import type { CrdEntryDto } from '$lib/types/keto.js';
  import { formatCpuQuantity, formatStorageQuantity, gitopsManagerLabel } from '$lib/workspace.js';

  type SettingsTab = 'quotas' | 'network-policies';

  const canQuotas = $derived(canAccessQuotas());
  const canNetpols = $derived(canAccessNetworkPolicies());

  const tabItems = $derived.by<TabItem[]>(() => {
    const items: TabItem[] = [];
    if (canQuotas) items.push({ value: 'quotas', label: 'Quotas' });
    if (canNetpols) items.push({ value: 'network-policies', label: 'Network' });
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
  let loaded = $state(false);
  let shownTab: SettingsTab | null = null;
  let error = $state<string | null>(null);

  let editorOpen = $state(false);
  let editorEntry = $state<CrdEntryDto | null>(null);
  let deleteTarget = $state<CrdEntryDto | null>(null);
  let deleting = $state(false);

  async function loadCrds(): Promise<void> {
    if (tabItems.length === 0) {
      return;
    }
    // The answer of the tab that was left must not fill the table of this one.
    const wanted = activeTab;
    if (shownTab !== wanted) {
      crds = [];
      error = null;
      shownTab = wanted;
      loaded = false;
    }
    try {
      const list = await ketoApi.adminListCrds(wanted);
      if (activeTab !== wanted) return;
      crds = list;
      loaded = true;
      error = null;
    } catch (err) {
      if (activeTab === wanted) error = errorMessage(err);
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
    try {
      await ketoApi.adminDeleteCrd(activeTab, target.name);
      deleteTarget = null;
      pushToast({ title: `${target.name} deleted`, tone: 'success' });
      await loadCrds();
    } catch (err) {
      pushToast({ title: `Could not delete ${target.name}`, description: errorMessage(err), tone: 'danger' });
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
    return t === 'Default' ? 'Everyone without their own' : t === 'User' ? subj : `Group ${subj}`;
  }

  /** One limit, or that there is none. */
  function limitText(entry: CrdEntryDto, key: string, format: (raw: string) => string = (raw) => raw): string {
    const v = asRecord(asRecord(asRecord(entry.object).spec).limits)[key];
    return v === undefined || v === null || v === '' ? 'No limit' : format(String(v));
  }

  const MODES: Record<string, string> = {
    InternetOnly: 'The internet, not the home network',
    CustomEgress: 'Only what the rules allow',
    Airgapped: 'Nothing'
  };
  function netpolModeText(entry: CrdEntryDto): string {
    const mode = asString(asRecord(asRecord(entry.object).spec).mode, 'InternetOnly');
    return MODES[mode] ?? mode;
  }

  type CrdRow = CrdEntryDto & Record<string, unknown>;

  const from = (r: CrdRow) => (r.gitops.managed ? gitopsManagerLabel(r.gitops.manager) : 'Keto');
  const quotaColumns: TableColumn<CrdRow>[] = [
    { key: 'name', label: 'Name', sortable: true },
    { key: 'scope', label: 'Applies to', text: quotaScopeText },
    { key: 'open', label: 'Open at once', text: (r) => limitText(r, 'maxConcurrentWorkspaces') },
    { key: 'cpu', label: 'CPU', text: (r) => limitText(r, 'maxTotalCpu', formatCpuQuantity) },
    { key: 'memory', label: 'Memory', text: (r) => limitText(r, 'maxTotalMemory', formatStorageQuantity) },
    { key: 'gpu', label: 'GPUs', text: (r) => limitText(r, 'maxTotalGpu') },
    { key: 'storage', label: 'Storage', text: (r) => limitText(r, 'maxTotalStorage', formatStorageQuantity) },
    { key: 'gitops', label: 'Edited in', optional: true, text: from }
  ];

  const netpolColumns: TableColumn<CrdRow>[] = [
    { key: 'name', label: 'Name', sortable: true },
    { key: 'mode', label: 'Sessions can reach', text: netpolModeText },
    { key: 'dns', label: 'Look up names', text: (r) => (asRecord(asRecord(r.object).spec).allowDns === false ? 'No' : 'Yes') },
    { key: 'gitops', label: 'Edited in', optional: true, text: from }
  ];

  const columns = $derived(activeTab === 'quotas' ? quotaColumns : netpolColumns);

</script>

<PageLayout variant="settings">
  {#snippet header()}
    <PageHeader
      title="Settings"
      description={activeTab === 'quotas' ? 'How much each person may use at once.' : 'What sessions can reach from inside.'}
      tabs={tabItems.length > 0 ? tabItems : undefined}
      {activeTab}
      ontabchange={selectTab}
    >
      {#snippet actions()}
        {#if tabItems.length > 0}
          <RefreshButton onrefresh={async () => { await loadCrds(); return !error; }}>Refresh</RefreshButton>
          {#if canManageCurrent}
            <Button variant="primary" icon="plus" shortcut="c" onclick={openCreate}>
              New {activeTab === 'quotas' ? 'quota' : 'network policy'}
            </Button>
          {/if}
        {/if}
      {/snippet}
    </PageHeader>

  {/snippet}

  {#if tabItems.length === 0}
    <EmptyState
      title="Not for you"
      description="Ask an administrator if you should manage quotas or the network."
    />
  {:else if error && !loaded}
    <ErrorState title={activeTab === 'quotas' ? 'The quotas could not be loaded' : 'The network policies could not be loaded'} description={error} onretry={loadCrds} />
  {:else if !loaded}
    <Table {columns} rows={[]} loading skeletonRows={3} />
  {:else if crds.length === 0}
    <EmptyState
      title={activeTab === 'quotas' ? 'No quotas yet' : 'No network policies yet'}
      description={activeTab === 'quotas' ? 'Everyone may use as much as the cluster has.' : 'A template names the policy its sessions follow.'}
    >
      {#snippet action()}
        {#if canManageCurrent}
          <Button size="sm" variant="primary" icon="plus" onclick={openCreate}>
            New {activeTab === 'quotas' ? 'quota' : 'network policy'}
          </Button>
        {/if}
      {/snippet}
    </EmptyState>
  {:else}
    <Reveal when={error}><Callout tone="danger" word="No connection">{error} This is the last known state.</Callout></Reveal>
    <Table
      {columns}
      rows={crds as CrdRow[]}
      rowKey={(e) => e.name}
      onrowclick={openEdit}
    >
      {#snippet rowActions(entry)}
        <Button size="sm" variant="ghost" onclick={() => openEdit(entry)}>{entry.gitops.managed || !canManageCurrent ? 'View' : 'Edit'}</Button>
        {#if !entry.gitops.managed && canManageCurrent}
          <Button size="sm" variant="ghost" onclick={() => (deleteTarget = entry)}>Delete</Button>
        {/if}
      {/snippet}
    </Table>
  {/if}
</PageLayout>

<CrdEditorDrawer
  bind:open={editorOpen}
  kind={activeTab}
  entry={editorEntry}
  readonly={!canManageCurrent}
  onsaved={loadCrds}
/>

<ConfirmDialog
  open={deleteTarget !== null}
  title={`Delete ${deleteTarget?.name ?? ''}?`}
  description={activeTab === 'quotas' ? 'Whoever it applied to follows the next quota that fits, or none.' : 'Templates that name it lose their network rules.'}
  confirmLabel="Delete"
  tone="danger"
  loading={deleting}
  onclose={() => (deleteTarget = null)}
  onconfirm={confirmDelete}
/>
