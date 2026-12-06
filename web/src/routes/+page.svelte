<script lang="ts">
  import { goto } from '$app/navigation';
  import {
    Button,
    Callout,
    EmptyState,
    ErrorState,
    Input,
    Inspector,
    KeyValue,
    LoadingBar,
    PageHeader,
    Section,
    Segmented,
    Skeleton,
    Status,
    Table,
    pushToast,
    type MetaItem,
    type TableColumn,
    type Tone
  } from '@aelytud/kronos-ui';
  import { ketoApi } from '$lib/api/keto.js';
  import { errorMessage } from '@aelytud/kronos-ui';
  import { getQuota, refreshQuota } from '$lib/state/session.svelte.js';
  import type { CatalogTemplateDto, TemplateAvailabilityStatus } from '$lib/types/keto.js';

  const quota = $derived(getQuota());

  let templates = $state<CatalogTemplateDto[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let launchingName = $state<string | null>(null);
  let search = $state('');
  let selectedCategory = $state('All');
  let selectedName = $state<string | null>(null);

  async function loadCatalog(): Promise<void> {
    loading = true;
    error = null;
    try {
      const [list] = await Promise.all([ketoApi.getTemplates(), refreshQuota()]);
      templates = list;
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
    void loadCatalog();
  });

  const categories = $derived.by(() => {
    const set = new Set<string>(['All']);
    for (const t of templates) {
      set.add(t.spec.category);
    }
    return Array.from(set).map((c) => ({ value: c, label: c }));
  });

  const filteredTemplates = $derived.by(() => {
    const q = search.trim().toLowerCase();
    return templates.filter((t) => {
      if (selectedCategory !== 'All' && t.spec.category !== selectedCategory) {
        return false;
      }
      if (!q) return true;
      return (
        t.spec.displayName.toLowerCase().includes(q) ||
        t.name.toLowerCase().includes(q) ||
        (t.spec.description ?? '').toLowerCase().includes(q) ||
        t.spec.tags.some((tag) => tag.toLowerCase().includes(q))
      );
    });
  });

  const selectedTemplate = $derived(
    filteredTemplates.find((t) => t.name === selectedName) ?? filteredTemplates[0] ?? null
  );

  const headerMeta = $derived.by<MetaItem[]>(() => {
    const items: MetaItem[] = [{ value: templates.length, label: 'templates' }];
    const q = quota;
    if (q) {
      const lim = q.effective?.limits;
      items.push({
        value:
          lim?.maxConcurrentWorkspaces !== undefined
            ? `${q.usage.concurrentWorkspaces} / ${lim.maxConcurrentWorkspaces}`
            : q.usage.concurrentWorkspaces,
        label: 'sessions'
      });
      items.push({
        value: `${(q.usage.totalCpuMillicores / 1000).toFixed(1)} vCPU`,
        label: 'used'
      });
      items.push({
        value: `${(q.usage.totalMemoryBytes / (1024 * 1024 * 1024)).toFixed(1)} GiB`,
        label: 'memory'
      });
    }
    return items;
  });

  function availabilityTone(status: TemplateAvailabilityStatus): Tone {
    if (status === 'Available') return 'success';
    if (status === 'Busy') return 'warning';
    return 'danger';
  }

  function availabilityLabel(t: CatalogTemplateDto): string {
    const a = t.availability;
    if (a.status === 'NodeOffline') return 'Node offline';
    if (a.totalGpus !== undefined) {
      return `${a.status} (${a.freeGpus ?? 0}/${a.totalGpus} GPU)`;
    }
    return a.status;
  }

  async function handleLaunch(templateName: string): Promise<void> {
    launchingName = templateName;
    error = null;
    try {
      const ws = await ketoApi.launchWorkspace(templateName);
      pushToast({ title: `Launching ${ws.name}`, tone: 'success' });
      await goto(`/workspace/${encodeURIComponent(ws.name)}`);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      launchingName = null;
    }
  }

  type TemplateRow = CatalogTemplateDto & Record<string, unknown>;

  const columns: TableColumn<TemplateRow>[] = [
    { key: 'name', label: 'Template', sortable: true, sortValue: (r) => r.spec.displayName, render: nameCell },
    { key: 'category', label: 'Category', muted: true, sortable: true, text: (r) => r.spec.category },
    {
      key: 'persistence',
      label: 'Storage',
      muted: true,
      text: (r) =>
        r.spec.persistence.mode === 'persistent'
          ? `Persistent (${r.spec.persistence.size})`
          : 'Ephemeral'
    },
    {
      key: 'resources',
      label: 'Limits',
      mono: true,
      num: true,
      text: (r) => `${r.spec.resources.limits.cpu} CPU · ${r.spec.resources.limits.memory}`
    },
    { key: 'availability', label: 'Status', render: statusCell }
  ];
</script>

{#snippet nameCell(r: TemplateRow)}
  <span class="u-name">{r.spec.displayName}</span>
{/snippet}

{#snippet statusCell(r: TemplateRow)}
  <Status tone={availabilityTone(r.availability.status)}>{availabilityLabel(r)}</Status>
{/snippet}

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'Keto' }, { label: 'Catalog' }]}
    title="Workspace catalog"
    meta={headerMeta}
  >
    {#snippet actions()}
      <Button icon="refresh" loading={loading} onclick={loadCatalog}>Refresh</Button>
      {#if selectedTemplate}
        <Button
          variant="primary"
          shortcut="c"
          loading={launchingName === selectedTemplate.name}
          disabled={selectedTemplate.availability.status === 'NodeOffline'}
          onclick={() => selectedTemplate && handleLaunch(selectedTemplate.name)}
        >
          Launch {selectedTemplate.spec.displayName}
        </Button>
      {/if}
    {/snippet}
  </PageHeader>

  {#if loading && templates.length > 0}
    <LoadingBar />
  {/if}

  <div class="u-main-body">
    {#if error}
      <ErrorState
        title="Failed to load catalog"
        description={error}
        onretry={loadCatalog}
      />
    {/if}

    <div class="u-toolbar">
      <Input icon="search" placeholder="Filter templates or tags" hotkey="/" bind:value={search} />
      {#if categories.length > 1}
        <Segmented
          items={categories}
          value={selectedCategory}
          onchange={(v) => (selectedCategory = v)}
        />
      {/if}
      <span class="u-spacer"></span>
      <span class="u-muted" style:font-size="13px">{filteredTemplates.length} templates</span>
    </div>

    {#if loading && templates.length === 0}
      <Skeleton lines={6} />
    {:else if filteredTemplates.length === 0}
      <EmptyState
        title="No workspace templates match this filter."
        description="Clear the filter or ask an administrator to add a WorkspaceTemplate."
        backdrop="contours"
      >
        {#snippet action()}
          {#if search || selectedCategory !== 'All'}
            <Button
              size="sm"
              onclick={() => {
                search = '';
                selectedCategory = 'All';
              }}
            >
              Reset filter
            </Button>
          {/if}
        {/snippet}
      </EmptyState>
    {:else}
      <Table
        {columns}
        rows={filteredTemplates as TemplateRow[]}
        rowKey={(r) => r.name}
        selected={selectedTemplate?.name ?? null}
        onrowclick={(r) => (selectedName = r.name)}
      >
        {#snippet rowActions(r)}
          <Button
            size="sm"
            variant="ghost"
            icon="external"
            label="Launch"
            loading={launchingName === r.name}
            disabled={r.availability.status === 'NodeOffline'}
            onclick={() => handleLaunch(r.name)}
          />
        {/snippet}
      </Table>
    {/if}
  </div>
</div>

{#if selectedTemplate}
  <Inspector
    title={selectedTemplate.spec.displayName}
    subtitle="{selectedTemplate.name} · {selectedTemplate.spec.category}"
  >
    {#snippet status()}
      <Status tone={availabilityTone(selectedTemplate.availability.status)}>
        {availabilityLabel(selectedTemplate)}
      </Status>
    {/snippet}

    {#snippet actions()}
      <Button
        variant="primary"
        size="sm"
        loading={launchingName === selectedTemplate.name}
        disabled={selectedTemplate.availability.status === 'NodeOffline'}
        onclick={() => handleLaunch(selectedTemplate.name)}
      >
        Launch workspace
      </Button>
    {/snippet}

    {#if selectedTemplate.availability.reason}
      <Callout
        tone={availabilityTone(selectedTemplate.availability.status)}
        word={selectedTemplate.availability.status}
      >
        {selectedTemplate.availability.reason}
      </Callout>
    {/if}

    {#if selectedTemplate.spec.description}
      <p class="u-muted" style:margin="0" style:font-size="13px">
        {selectedTemplate.spec.description}
      </p>
    {/if}

    <Section title="Specification">
      <KeyValue
        items={[
          { label: 'Image', value: selectedTemplate.spec.container.image, mono: true },
          { label: 'CPU limit', value: selectedTemplate.spec.resources.limits.cpu, mono: true },
          { label: 'Memory limit', value: selectedTemplate.spec.resources.limits.memory, mono: true },
          {
            label: 'GPU',
            value: selectedTemplate.spec.resources.gpu
              ? `${selectedTemplate.spec.resources.gpu.count}x ${selectedTemplate.spec.resources.gpu.resourceName}`
              : 'None',
            mono: Boolean(selectedTemplate.spec.resources.gpu)
          },
          { label: 'Persistence', value: selectedTemplate.spec.persistence.mode },
          { label: 'Idle timeout', value: selectedTemplate.spec.lifecycle.idleTimeout, mono: true },
          {
            label: 'Managed by',
            value: selectedTemplate.gitops.managed
              ? `GitOps (${selectedTemplate.gitops.manager ?? 'sync'})`
              : 'UI / Cluster'
          }
        ]}
      />
    </Section>

    {#if selectedTemplate.spec.tags.length > 0}
      <Section title="Tags">
        <span class="u-mono u-muted">
          {selectedTemplate.spec.tags.map((tag) => `#${tag}`).join('  ')}
        </span>
      </Section>
    {/if}
  </Inspector>
{/if}
