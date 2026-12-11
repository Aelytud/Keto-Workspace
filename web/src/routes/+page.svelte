<script lang="ts">
  import { goto } from '$app/navigation';
  import {
    Badge,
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
    SessionDock,
    Skeleton,
    Status,
    WorkspaceTile,
    errorMessage,
    pushToast,
    type MetaItem,
    type RailIconName,
    type SessionDockItem,
    type Tone
  } from '@aelytud/kronos-ui';
  import { ketoApi } from '$lib/api/keto.js';
  import { getQuota, refreshQuota, session } from '$lib/state/session.svelte.js';
  import type {
    CatalogTemplateDto,
    TemplateAvailabilityStatus,
    WorkspaceDto,
    WorkspacePhase
  } from '$lib/types/keto.js';

  const quota = $derived(getQuota());
  const canLaunch = $derived(session.isAdmin || session.can('workspaces.launch'));

  let templates = $state<CatalogTemplateDto[]>([]);
  let workspaces = $state<WorkspaceDto[]>([]);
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
      const [tplList, wsList] = await Promise.all([
        ketoApi.getTemplates(),
        ketoApi.getWorkspaces(),
        refreshQuota()
      ]);
      templates = tplList;
      workspaces = wsList;
      if (!selectedName && tplList[0]) {
        selectedName = tplList[0].name;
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

  function phaseTone(phase: WorkspacePhase): Tone | undefined {
    if (phase === 'Ready') return 'success';
    if (phase === 'Failed') return 'danger';
    if (phase === 'Stopped' || phase === 'Stopping') return undefined;
    return 'warning';
  }

  function formatIdleRemaining(ws: WorkspaceDto): string | undefined {
    if (!ws.status.idleShutdownAt) return undefined;
    const ms = new Date(ws.status.idleShutdownAt).getTime() - Date.now();
    if (Number.isNaN(ms) || ms <= 0) return undefined;
    const mins = Math.round(ms / 60_000);
    if (mins < 60) return `idle shutdown in ${mins}m`;
    const hrs = Math.floor(mins / 60);
    const rem = mins % 60;
    return `idle shutdown in ${hrs}h ${rem}m`;
  }

  const activeDockItems = $derived.by<SessionDockItem[]>(() =>
    workspaces
      .filter((w) => w.spec.desiredState === 'Running')
      .map((w) => ({
        id: w.name,
        name: w.name,
        templateName: w.template?.displayName || w.spec.templateRef,
        phase: w.status.phase,
        tone: phaseTone(w.status.phase),
        idleText: formatIdleRemaining(w),
        canOpen: w.status.phase === 'Ready',
        canExtend: w.status.phase === 'Ready',
        canStop: w.status.phase !== 'Stopping' && w.status.phase !== 'Stopped'
      }))
  );

  const headerMeta = $derived.by<MetaItem[]>(() => {
    const items: MetaItem[] = [
      { value: activeDockItems.length, label: 'active', tone: activeDockItems.length > 0 ? 'success' : undefined },
      { value: templates.length, label: 'templates' }
    ];
    const q = quota;
    if (q) {
      const lim = q.effective?.limits;
      if (lim?.maxConcurrentWorkspaces !== undefined) {
        const ratio = lim.maxConcurrentWorkspaces > 0 ? q.usage.concurrentWorkspaces / lim.maxConcurrentWorkspaces : 0;
        items.push({
          value: `${q.usage.concurrentWorkspaces} / ${lim.maxConcurrentWorkspaces}`,
          label: 'quota',
          tone: ratio >= 1 ? 'danger' : ratio >= 0.8 ? 'warning' : 'info'
        });
      }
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

  function tileIcon(t: CatalogTemplateDto): RailIconName {
    const raw = (t.spec.icon ?? '').trim().toLowerCase();
    const cat = t.spec.category.toLowerCase();
    if (raw === 'terminal' || raw === 'globe' || raw === 'code' || raw === 'monitor' || raw === 'container' || raw === 'gamepad' || raw === 'box') {
      return raw;
    }
    if (cat.includes('browser') || cat.includes('web')) return 'globe';
    if (cat.includes('dev') || cat.includes('code') || cat.includes('ide')) return 'code';
    if (cat.includes('game')) return 'gamepad';
    if (cat.includes('desktop')) return 'monitor';
    return 'terminal';
  }

  function tileResources(t: CatalogTemplateDto): string {
    const base = `${t.spec.resources.limits.cpu} CPU · ${t.spec.resources.limits.memory}`;
    if (t.spec.resources.gpu) {
      return `${base} · ${t.spec.resources.gpu.count}x GPU`;
    }
    return base;
  }

  async function handleLaunch(templateName: string): Promise<void> {
    if (!canLaunch) return;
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

  async function handleDockOpen(id: string): Promise<void> {
    await goto(`/workspace/${encodeURIComponent(id)}`);
  }

  async function handleDockExtend(id: string): Promise<void> {
    try {
      await ketoApi.extendWorkspace(id);
      pushToast({ title: `Extended ${id}`, tone: 'success' });
      workspaces = await ketoApi.getWorkspaces();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  async function handleDockStop(id: string): Promise<void> {
    try {
      await ketoApi.stopWorkspace(id);
      pushToast({ title: `Stopping ${id}`, tone: 'info' });
      await loadCatalog();
    } catch (err) {
      error = errorMessage(err);
    }
  }
</script>

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'Keto' }, { label: 'Catalog' }]}
    title="Workspace catalog"
    description="Launch ephemeral browsers, cloud desktops, and GPU developer environments."
    meta={headerMeta}
  >
    {#snippet actions()}
      <Button icon="refresh" loading={loading} onclick={loadCatalog}>Refresh</Button>
      <Button href="/workspaces" icon="layers" variant="secondary">My workspaces</Button>
      {#if selectedTemplate}
        <Button
          variant="success"
          shortcut="c"
          loading={launchingName === selectedTemplate.name}
          disabled={!canLaunch || selectedTemplate.availability.status === 'NodeOffline'}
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

    {#if activeDockItems.length > 0}
      <SessionDock
        items={activeDockItems}
        onopen={handleDockOpen}
        onextend={handleDockExtend}
        onstop={handleDockStop}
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
      <div class="keto-catalog-grid">
        {#each filteredTemplates as tpl (tpl.name)}
          <WorkspaceTile
            name={tpl.spec.displayName}
            description={tpl.spec.description || tpl.spec.container.image}
            category={tpl.spec.category}
            icon={tileIcon(tpl)}
            persistence={tpl.spec.persistence.mode}
            resources={tileResources(tpl)}
            statusLabel={availabilityLabel(tpl)}
            statusTone={availabilityTone(tpl.availability.status)}
            selected={selectedTemplate?.name === tpl.name}
            launching={launchingName === tpl.name}
            disabled={!canLaunch || tpl.availability.status === 'NodeOffline'}
            onselect={() => (selectedName = tpl.name)}
            onlaunch={() => handleLaunch(tpl.name)}
          />
        {/each}
      </div>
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
        variant="success"
        size="sm"
        loading={launchingName === selectedTemplate.name}
        disabled={!canLaunch || selectedTemplate.availability.status === 'NodeOffline'}
        onclick={() => handleLaunch(selectedTemplate.name)}
      >
        Launch workspace
      </Button>
    {/snippet}

    {#if selectedTemplate.spec.resources.gpu}
      <div style="display: flex; flex-wrap: wrap; gap: 6px">
        <Badge tone="violet" dot>
          {selectedTemplate.spec.resources.gpu.count}x {selectedTemplate.spec.resources.gpu.resourceName}
        </Badge>
        <Badge tone="sky">{selectedTemplate.spec.persistence.mode}</Badge>
      </div>
    {/if}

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
            label: 'Network policy',
            value: selectedTemplate.spec.networkPolicyRef || 'internet-only (default)',
            mono: true
          },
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

<style>
  .keto-catalog-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
    gap: var(--space-3);
  }
</style>
