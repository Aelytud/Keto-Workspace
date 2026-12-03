<script setup lang="ts">
import type { WorkspaceDto, WorkspacePhase } from '~/types/keto'

const props = defineProps<{
  workspace: WorkspaceDto | null
  sseConnected: boolean
  sseError: string | null
}>()

const stages: { key: WorkspacePhase; label: string; desc: string }[] = [
  { key: 'Pending', label: 'Scheduling', desc: 'Validating quotas & scheduling workspace Pod' },
  { key: 'PullingImage', label: 'Pulling Image', desc: 'Ensuring container image is present on node' },
  { key: 'Starting', label: 'Starting Selkies', desc: 'Initializing desktop environment & port 3000' },
  { key: 'Ready', label: 'Ready', desc: 'Connecting encrypted Selkies stream' }
]

const currentIndex = computed(() => {
  const phase = props.workspace?.status.phase || 'Pending'
  const idx = stages.findIndex((s) => s.key === phase)
  return idx >= 0 ? idx : 0
})

const isFailed = computed(() => props.workspace?.status.phase === 'Failed')
</script>

<template>
  <div class="h-full w-full flex items-center justify-center bg-zinc-950 p-6">
    <div class="max-w-xl w-full space-y-6 bg-zinc-900/90 border border-zinc-800 rounded-2xl p-6 shadow-2xl">
      <div class="flex items-center justify-between gap-4">
        <div>
          <h2 class="text-lg font-semibold text-zinc-100">
            {{ workspace?.template?.displayName || workspace?.spec.templateRef || 'Starting Workspace' }}
          </h2>
          <p class="text-xs text-zinc-400 font-mono mt-0.5">
            {{ workspace?.name }}
            <span v-if="workspace?.status.nodeName"> · {{ workspace.status.nodeName }}</span>
          </p>
        </div>
        <UBadge :color="sseConnected ? 'success' : 'warning'" variant="soft" size="xs">
          {{ sseConnected ? 'Live SSE' : 'Connecting' }}
        </UBadge>
      </div>

      <UAlert
        v-if="isFailed"
        color="error"
        variant="soft"
        icon="i-lucide-alert-triangle"
        title="Workspace failed to start"
        :description="workspace?.status.conditions?.[0]?.message || 'Check recent Kubernetes events below.'"
      />

      <!-- 4-step Cold-Start Timeline -->
      <div class="space-y-3">
        <div
          v-for="(stage, idx) in stages"
          :key="stage.key"
          class="flex items-start gap-3 p-3 rounded-xl border transition-colors"
          :class="
            idx < currentIndex
              ? 'border-emerald-500/30 bg-emerald-500/5'
              : idx === currentIndex && !isFailed
                ? 'border-emerald-400/50 bg-emerald-500/10'
                : 'border-zinc-800 bg-zinc-950/40 opacity-60'
          "
        >
          <div class="mt-0.5">
            <UIcon
              v-if="idx < currentIndex"
              name="i-lucide-check-circle-2"
              class="size-5 text-emerald-400"
            />
            <UIcon
              v-else-if="idx === currentIndex && !isFailed"
              name="i-lucide-loader-2"
              class="size-5 text-emerald-400 animate-spin"
            />
            <UIcon v-else name="i-lucide-circle" class="size-5 text-zinc-600" />
          </div>
          <div>
            <div class="text-sm font-medium text-zinc-100">{{ stage.label }}</div>
            <div class="text-xs text-zinc-400">{{ stage.desc }}</div>
          </div>
        </div>
      </div>

      <!-- Forwarded Kubernetes Pod Events -->
      <div v-if="workspace?.status.recentEvents?.length" class="space-y-2">
        <div class="text-xs font-medium uppercase tracking-wider text-zinc-400">
          Kubernetes Events
        </div>
        <div class="max-h-40 overflow-y-auto rounded-lg bg-zinc-950 border border-zinc-800 p-3 space-y-1.5 font-mono text-xs">
          <div
            v-for="(ev, i) in workspace.status.recentEvents"
            :key="i"
            class="flex gap-2 text-zinc-300"
          >
            <span class="text-emerald-400 shrink-0">[{{ ev.reason }}]</span>
            <span class="break-words text-zinc-400">{{ ev.message }}</span>
          </div>
        </div>
      </div>

      <div class="flex items-center justify-between pt-2">
        <span v-if="sseError" class="text-xs text-amber-400">{{ sseError }}</span>
        <span v-else class="text-xs text-zinc-500">Waiting for Selkies stream readiness...</span>
        <UButton to="/workspaces" color="neutral" variant="ghost" size="sm" icon="i-lucide-arrow-left">
          Back to Workspaces
        </UButton>
      </div>
    </div>
  </div>
</template>
