<script setup lang="ts">
import type {
  ClusterCapacity,
  CrdEntryDto,
  CrdKindParam,
  WorkspaceDto
} from '~/types/keto'
import { extractErrorMessage } from '~/composables/useKetoApi'

const api = useKetoApi()

const activeTab = ref<'sessions' | 'capacity' | 'templates' | 'quotas' | 'network-policies'>('sessions')
const sessions = ref<WorkspaceDto[]>([])
const capacity = ref<ClusterCapacity | null>(null)
const crds = ref<CrdEntryDto[]>([])
const loading = ref(true)
const error = ref<string | null>(null)

const editorOpen = ref(false)
const editorKind = ref<CrdKindParam>('templates')
const editorEntry = ref<CrdEntryDto | null>(null)

async function loadTab() {
  loading.value = true
  error.value = null
  try {
    if (activeTab.value === 'sessions') {
      sessions.value = await api.adminListWorkspaces()
    } else if (activeTab.value === 'capacity') {
      capacity.value = await api.adminCapacity()
    } else {
      crds.value = await api.adminListCrds(activeTab.value)
    }
  } catch (err) {
    error.value = extractErrorMessage(err)
  } finally {
    loading.value = false
  }
}

watch(activeTab, loadTab, { immediate: true })

async function handleForceStop(id: string) {
  error.value = null
  try {
    await api.adminForceStop(id)
    await loadTab()
  } catch (err) {
    error.value = extractErrorMessage(err)
  }
}

function openCreateCrd(kind: CrdKindParam) {
  editorKind.value = kind
  editorEntry.value = null
  editorOpen.value = true
}

function openEditCrd(kind: CrdKindParam, entry: CrdEntryDto) {
  editorKind.value = kind
  editorEntry.value = entry
  editorOpen.value = true
}

async function handleDeleteCrd(kind: CrdKindParam, entry: CrdEntryDto) {
  if (entry.gitops.managed) return
  error.value = null
  try {
    await api.adminDeleteCrd(kind, entry.name)
    await loadTab()
  } catch (err) {
    error.value = extractErrorMessage(err)
  }
}

function formatGiB(bytes: number): string {
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GiB`
}

const tabs: { key: typeof activeTab.value; label: string; icon: string }[] = [
  { key: 'sessions', label: 'Live Sessions', icon: 'i-lucide-activity' },
  { key: 'capacity', label: 'Cluster & GPU', icon: 'i-lucide-cpu' },
  { key: 'templates', label: 'Templates', icon: 'i-lucide-layers' },
  { key: 'quotas', label: 'Quotas', icon: 'i-lucide-gauge' },
  { key: 'network-policies', label: 'Network Policies', icon: 'i-lucide-network' }
]
</script>

<template>
  <div class="space-y-6">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold tracking-tight text-zinc-100">Admin Console</h1>
        <p class="text-sm text-zinc-400 mt-1">
          Cluster utilization, active sessions across all users, and GitOps-aware CRD management.
        </p>
      </div>
      <UButton color="neutral" variant="soft" icon="i-lucide-refresh-cw" :loading="loading" @click="loadTab">
        Refresh
      </UButton>
    </div>

    <div class="flex flex-wrap gap-2 border-b border-zinc-800 pb-3">
      <UButton
        v-for="tab in tabs"
        :key="tab.key"
        size="sm"
        :color="activeTab === tab.key ? 'primary' : 'neutral'"
        :variant="activeTab === tab.key ? 'solid' : 'ghost'"
        :icon="tab.icon"
        @click="activeTab = tab.key"
      >
        {{ tab.label }}
      </UButton>
    </div>

    <UAlert v-if="error" color="error" variant="soft" :description="error" />

    <!-- Live Sessions -->
    <div v-if="activeTab === 'sessions'" class="space-y-3">
      <UCard v-for="ws in sessions" :key="ws.name">
        <div class="flex flex-wrap items-center justify-between gap-4">
          <div class="space-y-1">
            <div class="flex items-center gap-2">
              <span class="font-mono text-sm font-semibold text-zinc-100">{{ ws.name }}</span>
              <UBadge :color="ws.status.phase === 'Ready' ? 'success' : 'neutral'" size="xs">
                {{ ws.status.phase }}
              </UBadge>
            </div>
            <div class="text-xs text-zinc-400">
              Owner: <span class="text-zinc-200">{{ ws.spec.owner.username }}</span> ·
              Template: <span class="text-zinc-200">{{ ws.spec.templateRef }}</span> ·
              Connections: {{ ws.status.activeConnections }}
              <span v-if="ws.status.nodeName"> · Node: {{ ws.status.nodeName }}</span>
            </div>
          </div>

          <UButton
            v-if="ws.spec.desiredState === 'Running'"
            size="xs"
            color="error"
            variant="soft"
            icon="i-lucide-octagon-x"
            @click="handleForceStop(ws.name)"
          >
            Force Stop
          </UButton>
        </div>
      </UCard>
      <p v-if="!loading && !sessions.length" class="text-sm text-zinc-400">No workspaces found.</p>
    </div>

    <!-- Cluster & GPU Capacity -->
    <div v-else-if="activeTab === 'capacity' && capacity" class="space-y-4">
      <div class="grid grid-cols-1 md:grid-cols-3 gap-4">
        <UCard>
          <div class="text-xs text-zinc-400">Ready Nodes</div>
          <div class="text-2xl font-bold mt-1">{{ capacity.readyNodes }} / {{ capacity.nodes.length }}</div>
        </UCard>
        <UCard>
          <div class="text-xs text-zinc-400">CPU Requested / Allocatable</div>
          <div class="text-2xl font-bold mt-1 font-mono">
            {{ (capacity.requestedCpuMillicores / 1000).toFixed(1) }} / {{ (capacity.totalCpuMillicores / 1000).toFixed(1) }} vCPU
          </div>
        </UCard>
        <UCard>
          <div class="text-xs text-zinc-400">Memory Requested / Allocatable</div>
          <div class="text-2xl font-bold mt-1 font-mono">
            {{ formatGiB(capacity.requestedMemoryBytes) }} / {{ formatGiB(capacity.totalMemoryBytes) }}
          </div>
        </UCard>
      </div>

      <UCard v-if="capacity.gpus.length">
        <template #header>
          <div class="text-sm font-semibold">Cluster GPU Pools</div>
        </template>
        <div class="grid grid-cols-1 sm:grid-cols-3 gap-4">
          <div
            v-for="gpu in capacity.gpus"
            :key="gpu.resourceName"
            class="p-3 rounded-lg bg-zinc-950 border border-zinc-800"
          >
            <div class="text-xs font-mono text-zinc-400">{{ gpu.resourceName }}</div>
            <div class="text-lg font-bold text-emerald-400 mt-1">
              {{ gpu.available }} free <span class="text-zinc-500 text-xs">/ {{ gpu.total }} total</span>
            </div>
          </div>
        </div>
      </UCard>

      <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
        <UCard v-for="node in capacity.nodes" :key="node.name">
          <div class="flex items-center justify-between mb-2">
            <span class="font-mono text-sm font-semibold">{{ node.name }}</span>
            <UBadge :color="node.ready ? 'success' : 'error'" size="xs">
              {{ node.ready ? 'Ready' : 'NotReady' }}
            </UBadge>
          </div>
          <div class="text-xs text-zinc-400 space-y-1 font-mono">
            <div>CPU: {{ (node.cpuRequestedMillicores / 1000).toFixed(1) }} / {{ (node.cpuAllocatableMillicores / 1000).toFixed(1) }}</div>
            <div>Mem: {{ formatGiB(node.memoryRequestedBytes) }} / {{ formatGiB(node.memoryAllocatableBytes) }}</div>
          </div>
        </UCard>
      </div>
    </div>

    <!-- CRD Lists (Templates / Quotas / NetworkPolicies) -->
    <div
      v-else-if="
        activeTab === 'templates' ||
        activeTab === 'quotas' ||
        activeTab === 'network-policies'
      "
      class="space-y-4"
    >
      <div class="flex justify-end">
        <UButton
          size="sm"
          color="primary"
          icon="i-lucide-plus"
          @click="openCreateCrd(activeTab)"
        >
          New {{ activeTab }}
        </UButton>
      </div>

      <UCard v-for="entry in crds" :key="entry.name">
        <div class="flex flex-wrap items-center justify-between gap-4">
          <div class="space-y-1">
            <div class="flex items-center gap-2">
              <span class="font-mono text-sm font-semibold text-zinc-100">{{ entry.name }}</span>
              <UBadge
                v-if="entry.gitops.managed"
                color="warning"
                variant="soft"
                size="xs"
                icon="i-lucide-git-branch"
              >
                GitOps ({{ entry.gitops.manager }})
              </UBadge>
              <UBadge v-else color="neutral" variant="subtle" size="xs">UI Managed</UBadge>
            </div>
            <p class="text-xs text-zinc-400">
              {{ entry.kind }} · namespace: {{ entry.namespace }}
            </p>
          </div>

          <div class="flex items-center gap-2">
            <UButton
              size="xs"
              color="neutral"
              variant="soft"
              :icon="entry.gitops.managed ? 'i-lucide-eye' : 'i-lucide-pencil'"
              @click="openEditCrd(activeTab, entry)"
            >
              {{ entry.gitops.managed ? 'View YAML' : 'Edit' }}
            </UButton>
            <UButton
              v-if="!entry.gitops.managed"
              size="xs"
              color="error"
              variant="ghost"
              icon="i-lucide-trash-2"
              @click="handleDeleteCrd(activeTab, entry)"
            />
          </div>
        </div>
      </UCard>
    </div>

    <CrdEditorModal
      v-model:open="editorOpen"
      :kind="editorKind"
      :entry="editorEntry"
      @saved="loadTab"
    />
  </div>
</template>
