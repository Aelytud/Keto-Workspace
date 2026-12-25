<script lang="ts">
  import {
    Button,
    Callout,
    RefreshButton,
    ConfirmDialog,
    EmptyState,
    ErrorState,
    FilterBar,
    PageHeader,
    PageLayout,
    Table,
    applyFilters,
    errorMessage,
    pushToast,
    type ActiveFilter,
    type FilterField,
    type MetaItem,
    type TableColumn, Reveal
  } from '@aelytud/kronos-ui';
  import { ketoApi } from '$lib/api/keto.js';
  import CrdEditorDrawer from '$lib/components/CrdEditorDrawer.svelte';
  import { canAccessTemplates } from '$lib/state/admin.js';
  import { session } from '$lib/state/session.svelte.js';
  import type { CrdEntryDto } from '$lib/types/keto.js';
  import TemplateLogo from '$lib/components/TemplateLogo.svelte';
  import { formatCpuQuantity, formatStorageQuantity, gitopsManagerLabel } from '$lib/workspace.js';

  const canView = $derived(canAccessTemplates());
  const canManage = $derived(session.isAdmin || session.can('templates.manage'));

  let crds = $state<CrdEntryDto[]>([]);
  let loading = $state(true);
  let loaded = $state(false);
  let error = $state<string | null>(null);

  let search = $state('');
  let filters = $state<ActiveFilter[]>([]);

  let editorOpen = $state(false);
  let editorEntry = $state<CrdEntryDto | null>(null);
  let editorMode = $state<'form' | 'yaml'>('form');
  let deleteTarget = $state<CrdEntryDto | null>(null);
  let deleting = $state(false);

  function asRecord(v: unknown): Record<string, unknown> {
    return v && typeof v === 'object' && !Array.isArray(v)
      ? (v as Record<string, unknown>)
      : {};
  }

  function asString(v: unknown, fallback = ''): string {
    return typeof v === 'string' ? v : fallback;
  }

  function tplSpec(entry: CrdEntryDto): Record<string, unknown> {
    return asRecord(asRecord(entry.object).spec);
  }

  function tplDisplayName(entry: CrdEntryDto): string {
    return asString(tplSpec(entry).displayName, entry.name);
  }

  function tplCategory(entry: CrdEntryDto): string {
    return asString(tplSpec(entry).category, 'Desktop');
  }

  function tplPersistence(entry: CrdEntryDto): string {
    const p = asRecord(tplSpec(entry).persistence);
    return asString(p.mode, 'ephemeral') === 'persistent' ? 'Kept' : 'Not kept';
  }

  function tplResourcesSummary(entry: CrdEntryDto): string {
    const res = asRecord(tplSpec(entry).resources);
    const lims = asRecord(res.limits);
    const gpu = asRecord(res.gpu);
    const parts = [
      asString(lims.cpu) ? formatCpuQuantity(asString(lims.cpu)) : null,
      asString(lims.memory) ? formatStorageQuantity(asString(lims.memory)) : null,
      typeof gpu.count === 'number' && gpu.count > 0 ? `${gpu.count} GPU` : null
    ].filter(Boolean);
    return parts.join(', ');
  }

  function tplImage(entry: CrdEntryDto): string {
    return asString(asRecord(tplSpec(entry).container).image);
  }

  async function loadTemplates(): Promise<void> {
    if (!canView) {
      loading = false;
      return;
    }
    loading = true;
    try {
      crds = await ketoApi.adminListCrds('templates');
      loaded = true;
      error = null;
    } catch (err) {
      error = errorMessage(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    void canView;
    void loadTemplates();
  });

  function openCreateYaml(): void {
    editorEntry = null;
    editorMode = 'yaml';
    editorOpen = true;
  }

  function openEdit(entry: CrdEntryDto): void {
    editorEntry = entry;
    editorMode = entry.gitops.managed ? 'yaml' : 'form';
    editorOpen = true;
  }

  async function confirmDelete(): Promise<void> {
    if (!deleteTarget || deleteTarget.gitops.managed) return;
    const target = deleteTarget;
    deleting = true;
    try {
      await ketoApi.adminDeleteCrd('templates', target.name);
      deleteTarget = null;
      pushToast({ title: `${tplDisplayName(target)} deleted`, tone: 'success' });
      await loadTemplates();
    } catch (err) {
      pushToast({ title: `Could not delete ${tplDisplayName(target)}`, description: errorMessage(err), tone: 'danger' });
    } finally {
      deleting = false;
    }
  }

  const filterFields = $derived.by<FilterField[]>(() => {
    const categories = Array.from(new Set(crds.map((c) => tplCategory(c)))).sort();
    return [
      {
        key: 'category',
        label: 'Category',
        options: categories.map((c) => ({ value: c, label: c }))
      },
      {
        key: 'persistence',
        label: 'Files',
        options: [
          { value: 'Kept', label: 'Kept' },
          { value: 'Not kept', label: 'Not kept' }
        ]
      },
      {
        key: 'management',
        label: 'Edited in',
        options: [
          { value: 'gitops', label: 'Git' },
          { value: 'ui', label: 'Keto' }
        ]
      }
    ];
  });

  function readField(entry: CrdEntryDto, field: string): unknown {
    switch (field) {
      case 'name':
        return entry.name;
      case 'displayName':
        return tplDisplayName(entry);
      case 'category':
        return tplCategory(entry);
      case 'persistence':
        return tplPersistence(entry);
      case 'image':
        return tplImage(entry);
      case 'management':
        return entry.gitops.managed ? 'gitops' : 'ui';
      default:
        return '';
    }
  }

  const filtered = $derived(
    applyFilters(crds, filters, readField, search, [
      'name',
      'displayName',
      'category',
      'image'
    ])
  );

  type TemplateRow = CrdEntryDto & Record<string, unknown>;

  const columns: TableColumn<TemplateRow>[] = [
    { key: 'displayName', label: 'Name', sortable: true, sortValue: tplDisplayName, render: nameCell },
    { key: 'category', label: 'Category', sortable: true, sortValue: tplCategory, text: (r) => tplCategory(r) },
    { key: 'resources', label: 'Size', text: (r) => tplResourcesSummary(r) },
    { key: 'persistence', label: 'Files', text: (r) => tplPersistence(r) },
    { key: 'gitops', label: 'Edited in', optional: true, text: (r) => (r.gitops.managed ? gitopsManagerLabel(r.gitops.manager) : 'Keto') }
  ];

  const headerMeta = $derived<MetaItem[]>(loaded ? [{ value: crds.length, label: crds.length === 1 ? 'template' : 'templates' }] : []);
</script>

{#snippet nameCell(entry: TemplateRow)}
  <span class="tp-name">
    <TemplateLogo template={{ name: entry.name, displayName: tplDisplayName(entry), category: tplCategory(entry), icon: asString(tplSpec(entry).icon) || undefined }} size={20} />
    <span>{tplDisplayName(entry)}</span>
  </span>
{/snippet}

<PageLayout>
  {#snippet header()}
    <PageHeader
      title="Templates"
      description="The apps and desktops people can start."
      loading={canView && !loaded && !error}
      meta={canView ? headerMeta : undefined}
    >
      {#snippet actions()}
        {#if canView}
          <RefreshButton onrefresh={async () => { await loadTemplates(); return !error; }}>Refresh</RefreshButton>
          {#if canManage}
            <Button icon="code" onclick={openCreateYaml}>Add YAML</Button>
            <Button variant="primary" icon="plus" shortcut="c" href="/machines/new">
              New machine
            </Button>
          {/if}
        {/if}
      {/snippet}
    </PageHeader>

    
  {/snippet}

  {#if !canView}
    <EmptyState
      title="Not for you"
      description="Ask an administrator if you should manage templates."
    />
  {:else if error && !loaded}
    <ErrorState title="The templates could not be loaded" description={error} onretry={loadTemplates} />
  {:else if !loaded}
    <Table {columns} rows={[]} loading skeletonRows={6} />
  {:else if crds.length === 0}
    <EmptyState
      title="No templates yet"
      description="Add a machine, and people can start it from the start page."
    >
      {#snippet action()}
        {#if canManage}
          <Button size="sm" variant="primary" icon="plus" href="/machines/new">New machine</Button>
        {/if}
      {/snippet}
    </EmptyState>
  {:else}
    <Reveal when={error}><Callout tone="danger" word="No connection">{error} This is the last known state.</Callout></Reveal>
    <FilterBar
      fields={filterFields}
      bind:filters
      bind:search
      searchPlaceholder="Search name, category or image"
      summary="{filtered.length} of {crds.length}"
    />

    {#if filtered.length === 0}
      <EmptyState
        title="No template matches"
        description="Change the search or remove a filter."
      >
        {#snippet action()}<Button size="sm" onclick={() => ((search = ''), (filters = []))}>Show all templates</Button>{/snippet}
      </EmptyState>
    {:else}
      <Table
        {columns}
        rows={filtered as TemplateRow[]}
        rowKey={(e) => e.name}
        onrowclick={openEdit}
      >
        {#snippet rowActions(entry)}
          <Button size="sm" variant="ghost" onclick={() => openEdit(entry)}>{entry.gitops.managed || !canManage ? 'View' : 'Edit'}</Button>
          {#if !entry.gitops.managed && canManage}
            <Button size="sm" variant="ghost" onclick={() => (deleteTarget = entry)}>Delete</Button>
          {/if}
        {/snippet}
      </Table>
    {/if}
  {/if}
</PageLayout>

<CrdEditorDrawer
  bind:open={editorOpen}
  kind="templates"
  entry={editorEntry}
  initialMode={editorMode}
  readonly={!canManage}
  onsaved={loadTemplates}
/>

<ConfirmDialog
  open={deleteTarget !== null}
  title={`Delete ${deleteTarget ? tplDisplayName(deleteTarget) : ''}?`}
  description="Nobody can start it any more. Sessions that are open keep running."
  confirmLabel="Delete template"
  tone="danger"
  loading={deleting}
  onclose={() => (deleteTarget = null)}
  onconfirm={confirmDelete}
/>

<style>
  .tp-name { display: inline-flex; align-items: center; gap: var(--space-3); min-width: 0; font-weight: 500; }
  .tp-name > span:last-child { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 360px; }
</style>
