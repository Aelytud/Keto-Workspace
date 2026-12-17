<script lang="ts">
  import {
    Button,
    ClusterNodes,
    EmptyState,
    ErrorState,
    PageHeader,
    PageLayout,
    errorMessage,
    type ClusterGpuPool,
    type ClusterNode,
    type ClusterResourceSummary,
    type KeyValueItem,
    type MetaItem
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
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GiB`;
  }

  function formatCores(milli: number): string {
    return `${(milli / 1000).toFixed(2)} vCPU`;
  }

  async function loadCapacity(): Promise<void> {
    if (!canView) {
      loading = false;
      return;
    }
    loading = true;
    error = null;
    try {
      capacity = await ketoApi.adminCapacity();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    void canView;
    void loadCapacity();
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
        caption: `${cpuUsed.toFixed(1)} / ${cpuTotal.toFixed(1)} vCPU`,
        detail: `${cpuFree.toFixed(1)} vCPU free`
      },
      {
        label: 'Memory',
        value: memUsedGiB,
        total: Math.max(0.1, memTotalGiB),
        caption: `${formatGiB(capacity.requestedMemoryBytes)} / ${formatGiB(capacity.totalMemoryBytes)}`,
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
        caption: `${gpuAlloc} / ${gpuTotal} allocated`,
        detail: `${Math.max(0, gpuTotal - gpuAlloc)} free`
      });
    }

    return items;
  });

  const gpuPools = $derived.by<ClusterGpuPool[]>(() =>
    (capacity?.gpus ?? []).map((g) => ({
      label: g.resourceName,
      value: g.allocated,
      max: Math.max(1, g.total),
      display: `${g.allocated} used · ${g.available} free / ${g.total}`,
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
          label: res,
          value: `${allocated} allocated · ${Math.max(0, total - allocated)} free / ${total}`,
          mono: true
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
        subtitle: gpuItems.length > 0 ? `${gpuItems.length} GPU pool${gpuItems.length === 1 ? '' : 's'}` : undefined,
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
            label: 'Kubelet ready',
            ok: n.ready,
            detail: n.ready ? 'Accepting workloads' : 'Node unreachable'
          }
        ],
        offlineMessage: n.ready ? undefined : 'Node not ready'
      };
    });
  });

  const headerMeta = $derived.by<MetaItem[]>(() => {
    if (!capacity) return [];
    const items: MetaItem[] = [
      {
        value: `${capacity.readyNodes} / ${capacity.nodes.length}`,
        label: 'nodes ready',
        tone: capacity.readyNodes === capacity.nodes.length ? 'success' : 'warning'
      },
      {
        value: `${(capacity.totalCpuMillicores / 1000).toFixed(1)}`,
        label: 'vCPU total'
      },
      {
        value: formatGiB(capacity.totalMemoryBytes),
        label: 'memory'
      }
    ];
    if (capacity.gpus.length > 0) {
      const totalGpu = capacity.gpus.reduce((sum, g) => sum + g.total, 0);
      items.push({ value: totalGpu, label: 'GPUs' });
    }
    return items;
  });
</script>

{#if !canView}
  <PageLayout>
    {#snippet header()}
      <PageHeader
        breadcrumbs={[{ label: 'Infrastructure' }, { label: 'Nodes & GPU' }]}
        title="Nodes & GPU"
      />
    {/snippet}
    <EmptyState
      title="Access restricted"
      description="Your account needs the capacity.read permission to inspect cluster nodes."
    />
  </PageLayout>
{:else if error && !capacity}
  <PageLayout>
    {#snippet header()}
      <PageHeader
        breadcrumbs={[{ label: 'Infrastructure' }, { label: 'Nodes & GPU' }]}
        title="Nodes & GPU"
      />
    {/snippet}
    <ErrorState title="Could not load cluster capacity" description={error} onretry={loadCapacity} />
  </PageLayout>
{:else}
  <ClusterNodes
    {nodes}
    {resources}
    {gpuPools}
    bind:selectedId
    widthKey="keto-cluster-nodes"
    breadcrumbs={[{ label: 'Infrastructure' }, { label: 'Nodes & GPU' }]}
    title="Nodes & GPU"
    description="Cluster compute, memory, and GPU accelerator capacity across Kubernetes nodes."
    meta={headerMeta}
    loading={loading && !capacity}
    emptyTitle="No cluster nodes visible"
    emptyDescription="Waiting for Kubernetes node capacity metrics."
  >
    {#snippet actions()}
      <Button icon="refresh" {loading} onclick={loadCapacity}>Refresh</Button>
    {/snippet}
    {#snippet before()}
      {#if error}
        <ErrorState title="Refresh failed" description={error} onretry={loadCapacity} />
      {/if}
    {/snippet}
  </ClusterNodes>
{/if}
