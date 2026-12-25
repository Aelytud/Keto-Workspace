<script lang="ts">
  import {
    Callout,
    RefreshButton,
    ClusterNodes,
    EmptyState,
    ErrorState,
    PageHeader,
    PageLayout,
    errorMessage,
    type ClusterGpuPool,
    type ClusterNode,
    type ClusterResourceSummary,
    type KeyValueItem, Reveal
  } from '@aelytud/kronos-ui';
  import { ketoApi } from '$lib/api/keto.js';
  import { canAccessNodes } from '$lib/state/admin.js';
  import type { ClusterCapacity } from '$lib/types/keto.js';

  const canView = $derived(canAccessNodes());

  let capacity = $state<ClusterCapacity | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let selectedId = $state<string | null>(null);

  function formatGiB(bytes: number): string {
    return `${Math.round((bytes / 1024 ** 3) * 10) / 10} GiB`;
  }

  function formatCores(milli: number): string {
    return `${Math.round(milli / 100) / 10} cores`;
  }

  async function loadCapacity(): Promise<void> {
    if (!canView) {
      loading = false;
      return;
    }
    try {
      capacity = await ketoApi.adminCapacity();
      error = null;
    } catch (err) {
      error = errorMessage(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    if (!canView) return;
    void loadCapacity();
    const timer = setInterval(() => {
      if (!document.hidden) void loadCapacity();
    }, 20_000);
    return () => clearInterval(timer);
  });

  const resources = $derived.by<ClusterResourceSummary[]>(() => {
    if (!capacity) return [];
    const cpuUsed = capacity.requestedCpuMillicores / 1000;
    const cpuTotal = capacity.totalCpuMillicores / 1000;
    const cpuFree = Math.max(0, cpuTotal - cpuUsed);

    const memUsedGiB = capacity.requestedMemoryBytes / 1024 ** 3;
    const memTotalGiB = capacity.totalMemoryBytes / 1024 ** 3;
    const memFreeBytes = Math.max(0, capacity.totalMemoryBytes - capacity.requestedMemoryBytes);

    const items: ClusterResourceSummary[] = [
      {
        label: 'CPU',
        value: cpuUsed,
        total: Math.max(0.1, cpuTotal),
        caption: `${formatCores(capacity.requestedCpuMillicores)} of ${formatCores(capacity.totalCpuMillicores)} reserved`,
        detail: `${Math.round(cpuFree * 10) / 10} cores free`
      },
      {
        label: 'Memory',
        value: memUsedGiB,
        total: Math.max(0.1, memTotalGiB),
        caption: `${formatGiB(capacity.requestedMemoryBytes)} of ${formatGiB(capacity.totalMemoryBytes)} reserved`,
        detail: `${formatGiB(memFreeBytes)} free`
      }
    ];

    if (capacity.gpus.length > 0) {
      const gpuTotal = capacity.gpus.reduce((sum, g) => sum + g.total, 0);
      const gpuAlloc = capacity.gpus.reduce((sum, g) => sum + g.allocated, 0);
      items.push({
        label: 'GPUs',
        value: gpuAlloc,
        total: Math.max(1, gpuTotal),
        caption: `${gpuAlloc} of ${gpuTotal} in use`,
        detail: `${Math.max(0, gpuTotal - gpuAlloc)} free`
      });
    }

    return items;
  });

  const gpuPools = $derived.by<ClusterGpuPool[]>(() =>
    (capacity?.gpus ?? []).map((g) => ({
      label: g.resourceName === 'nvidia.com/gpu' ? 'NVIDIA GPUs' : g.resourceName,
      value: g.allocated,
      max: Math.max(1, g.total),
      display: `${g.allocated} of ${g.total} in use`,
      warnAt: 0.8,
      dangerAt: 0.95
    }))
  );

  const nodes = $derived.by<ClusterNode[]>(() => {
    if (!capacity) return [];
    return capacity.nodes.map((n) => {
      const cpuFree = Math.max(0, n.cpuAllocatableMillicores - n.cpuRequestedMillicores);
      const memFree = Math.max(0, n.memoryAllocatableBytes - n.memoryRequestedBytes);
      const cpuPct =
        n.cpuAllocatableMillicores > 0
          ? Math.round((n.cpuRequestedMillicores / n.cpuAllocatableMillicores) * 100)
          : 0;
      const memPct =
        n.memoryAllocatableBytes > 0
          ? Math.round((n.memoryRequestedBytes / n.memoryAllocatableBytes) * 100)
          : 0;

      const gpuItems: KeyValueItem[] = Object.entries(n.gpuAllocatable).map(([res, total]) => {
        const allocated = n.gpuAllocated[res] ?? 0;
        return {
          label: res === 'nvidia.com/gpu' ? 'NVIDIA GPUs' : res,
          value: `${allocated} of ${total} in use`
        };
      });

      const roomRows = [
        {
          label: 'CPU',
          reserved: formatCores(n.cpuRequestedMillicores),
          free: formatCores(cpuFree)
        },
        {
          label: 'Memory',
          reserved: formatGiB(n.memoryRequestedBytes),
          free: formatGiB(memFree)
        }
      ];

      return {
        id: n.name,
        name: n.name,
        ready: n.ready,
        subtitle: gpuItems.length > 0 ? 'with GPU' : undefined,
        cpu: {
          total: Math.max(1, n.cpuAllocatableMillicores),
          reserved: n.cpuRequestedMillicores,
          freeText: formatCores(cpuFree),
          totalText: formatCores(n.cpuAllocatableMillicores),
          pct: cpuPct
        },
        memory: {
          total: Math.max(1, n.memoryAllocatableBytes),
          reserved: n.memoryRequestedBytes,
          freeText: formatGiB(memFree),
          totalText: formatGiB(n.memoryAllocatableBytes),
          pct: memPct
        },
        roomRows,
        gpuItems,
        health: [
          {
            label: 'Node',
            ok: n.ready,
            detail: n.ready ? 'Ready' : 'Does not answer, or takes nothing new'
          }
        ],
        offlineMessage: n.ready ? undefined : 'Not ready. Nothing can start here.'
      };
    });
  });
</script>

{#if !canView}
  <PageLayout>
    {#snippet header()}
      <PageHeader
        title="Nodes & GPU"
      />
    {/snippet}
    <EmptyState
      title="Not for you"
      description="Ask an administrator if you should see the nodes."
    />
  </PageLayout>
{:else if error && !capacity}
  <PageLayout>
    {#snippet header()}
      <PageHeader
        title="Nodes & GPU"
      />
    {/snippet}
    <ErrorState title="The nodes could not be loaded" description={error} onretry={loadCapacity} />
  </PageLayout>
{:else}
  <ClusterNodes
    {nodes}
    {resources}
    {gpuPools}
    bind:selectedId
    widthKey="keto-cluster-nodes"
    title="Nodes & GPU"
    description="How much room there is for more sessions."
    loading={loading && !capacity}
    emptyTitle="No nodes to see"
    emptyDescription="Keto needs permission to list the nodes of the cluster."
  >
    {#snippet actions()}
      <RefreshButton onrefresh={async () => { await loadCapacity(); return !error; }}>Refresh</RefreshButton>
    {/snippet}
    {#snippet before()}
      <Reveal when={error}>
        <Callout tone="danger" word="No connection">{error} The figures are the last known ones.</Callout>
      </Reveal>
    {/snippet}
  </ClusterNodes>
{/if}
