<script lang="ts">
  import {
    Button,
    ConfirmDialog,
    EmptyState,
    ErrorState,
    FilterBar,
    LoadingBar,
    PageHeader,
    PageLayout,
    Skeleton,
    Status,
    Table,
    applyFilters,
    errorMessage,
    pushToast,
    type ActiveFilter,
    type FilterField,
    type MetaItem,
    type TableColumn
  } from '@aelytud/kronos-ui';
  import { ketoApi } from '$lib/api/keto.js';
  import CrdEditorDrawer from '$lib/components/CrdEditorDrawer.svelte';
  import { canAccessTemplates } from '$lib/state/admin.js';
  import { session } from '$lib/state/session.svelte.js';
  import type { CrdEntryDto } from '$lib/types/keto.js';
  import { gitopsManagerLabel } from '$lib/workspace.js';

  const canView = $derived(canAccessTemplates());
  const canManage = $derived(session.isAdmin || session.can('templates.manage'));

  let crds = $state<CrdEntryDto[]>([]);
  let loading = $state(true);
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
    return asString(p.mode, 'ephemeral') === 'persistent' ? 'Persistent' : 'Ephemeral';
  }

  function tplResourcesSummary(entry: CrdEntryDto): string {
    const res = asRecord(tplSpec(entry).resources);
    const lims = asRecord(res.limits);
    const gpu = asRecord(res.gpu);
    const parts = [
      asString(lims.cpu) ? `${asString(lims.cpu)} CPU` : null,
      asString(lims.memory) || null,
      typeof gpu.count === 'number' && gpu.count > 0 ? `${gpu.count} GPU` : null
    ].filter(Boolean);
    return parts.join(' · ') || '—';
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
    error = null;
    try {
      crds = await ketoApi.adminListCrds('templates');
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
    editorMode = 'form';
    editorOpen = true;
  }

  async function confirmDelete(): Promise<void> {
    if (!deleteTarget || deleteTarget.gitops.managed) return;
    const target = deleteTarget;
    deleting = true;
    error = null;
    try {
      await ketoApi.adminDeleteCrd('templates', target.name);
      deleteTarget = null;
      pushToast({ title: `Deleted ${target.name}`, tone: 'danger' });
      await loadTemplates();
    } catch (err) {
      error = errorMessage(err);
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
        label: 'Storage',
        options: [
          { value: 'Ephemeral', label: 'Ephemeral' },
          { value: 'Persistent', label: 'Persistent' }
        ]
      },
      {
        key: 'management',
        label: 'Management',
        options: [
          { value: 'gitops', label: 'GitOps' },
          { value: 'ui', label: 'UI managed' }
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
    { key: 'name', label: 'Name', mono: true, sortable: true },
    { key: 'displayName', label: 'Display name', text: (r) => tplDisplayName(r) },
    { key: 'category', label: 'Category', muted: true, text: (r) => tplCategory(r) },
    { key: 'resources', label: 'Resources', mono: true, muted: true, text: (r) => tplResourcesSummary(r) },
    { key: 'persistence', label: 'Storage', muted: true, text: (r) => tplPersistence(r) },
    { key: 'gitops', label: 'Management', render: gitopsCell }
  ];

  const headerMeta = $derived.by<MetaItem[]>(() => {
    const gitopsCount = crds.filter((c) => c.gitops.managed).length;
    const items: MetaItem[] = [{ value: crds.length, label: 'templates' }];
    if (gitopsCount > 0) {
      items.push({ value: gitopsCount, label: 'GitOps managed' });
    }
    return items;
  });
</script>

{#snippet gitopsCell(entry: TemplateRow)}
  {#if entry.gitops.managed}
    <Status tone="warning">GitOps ({gitopsManagerLabel(entry.gitops.manager)})</Status>
  {:else}
    <Status tone="info" quiet>UI managed</Status>
  {/if}
{/snippet}

<PageLayout>
  {#snippet header()}
    <PageHeader
      breadcrumbs={[{ label: 'Infrastructure' }, { label: 'Templates' }]}
      title="Templates"
      description="Manage workspace machine templates, container images, and resource profiles."
      meta={canView ? headerMeta : undefined}
    >
      {#snippet actions()}
        {#if canView}
          <Button icon="refresh" {loading} onclick={loadTemplates}>Refresh</Button>
          {#if canManage}
            <Button icon="code" onclick={openCreateYaml}>New YAML</Button>
            <Button variant="primary" icon="plus" shortcut="c" href="/machines/new">
              New machine
            </Button>
          {/if}
        {/if}
      {/snippet}
    </PageHeader>

    {#if loading && crds.length > 0}
      <LoadingBar />
    {/if}
  {/snippet}

  {#if !canView}
    <EmptyState
      title="Access restricted"
      description="Your account needs templates.read or templates.manage permission to inspect workspace templates."
    />
  {:else if error}
    <ErrorState title="Could not load templates" description={error} onretry={loadTemplates} />
  {:else if loading && crds.length === 0}
    <Skeleton lines={5} />
  {:else if crds.length === 0}
    <EmptyState
      title="No templates configured."
      description="Create a machine template with the guided builder or paste Kubernetes YAML."
    >
      {#snippet action()}
        {#if canManage}
          <Button size="sm" variant="primary" icon="plus" href="/machines/new">New machine</Button>
          <Button size="sm" icon="code" onclick={openCreateYaml}>New YAML</Button>
        {/if}
      {/snippet}
    </EmptyState>
  {:else}
    <FilterBar
      fields={filterFields}
      bind:filters
      bind:search
      searchPlaceholder="Filter templates by name, category, or image…"
      summary="{filtered.length} of {crds.length}"
    />

    {#if filtered.length === 0}
      <EmptyState
        title="No templates match your filters."
        description="Clear the search query or active filters to see all templates."
      />
    {:else}
      <Table
        {columns}
        rows={filtered as TemplateRow[]}
        rowKey={(e) => e.name}
        onrowclick={openEdit}
      >
        {#snippet rowActions(entry)}
          <div class="flex items-center gap-1">
            <Button size="sm" variant="ghost" onclick={() => openEdit(entry)}>
              {entry.gitops.managed || !canManage ? 'View YAML' : 'Edit'}
            </Button>
            {#if !entry.gitops.managed && canManage}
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
  {/if}
</PageLayout>

<CrdEditorDrawer
  bind:open={editorOpen}
  kind="templates"
  entry={editorEntry}
  initialMode={editorMode}
  onsaved={loadTemplates}
/>

<ConfirmDialog
  open={deleteTarget !== null}
  title="Delete {deleteTarget?.kind ?? 'WorkspaceTemplate'}"
  description="This permanently removes {deleteTarget?.name ?? ''} from the cluster."
  confirmLabel="Delete template"
  tone="danger"
  loading={deleting}
  onclose={() => (deleteTarget = null)}
  onconfirm={confirmDelete}
/>
