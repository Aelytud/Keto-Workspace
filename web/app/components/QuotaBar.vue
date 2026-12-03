<script setup lang="ts">
import type { QuotaSummary } from '~/types/keto'

const props = defineProps<{
  quota: QuotaSummary
}>()

function formatGiB(bytes: number): string {
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GiB`
}

const limits = computed(() => props.quota.effective?.limits)
</script>

<template>
  <UCard>
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div class="space-y-0.5">
        <div class="text-sm font-semibold text-zinc-100">Quota Usage</div>
        <div class="text-xs text-zinc-400">
          <template v-if="quota.effective">
            Scope: <span class="text-emerald-400 font-medium">{{ quota.effective.scopeType }}</span>
            ({{ quota.effective.policyNames.join(', ') }})
          </template>
          <template v-else>
            No explicit quota policy assigned (unlimited)
          </template>
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-6 text-xs">
        <div>
          <div class="text-zinc-400">Active Sessions</div>
          <div class="font-mono text-sm font-semibold text-zinc-100">
            {{ quota.usage.concurrentWorkspaces }}
            <span v-if="limits?.maxConcurrentWorkspaces !== undefined" class="text-zinc-500">
              / {{ limits.maxConcurrentWorkspaces }}
            </span>
          </div>
        </div>
        <div>
          <div class="text-zinc-400">Persistent PVCs</div>
          <div class="font-mono text-sm font-semibold text-zinc-100">
            {{ quota.usage.persistentWorkspaces }}
            <span v-if="limits?.maxPersistentWorkspaces !== undefined" class="text-zinc-500">
              / {{ limits.maxPersistentWorkspaces }}
            </span>
          </div>
        </div>
        <div>
          <div class="text-zinc-400">CPU / RAM</div>
          <div class="font-mono text-sm font-semibold text-zinc-100">
            {{ (quota.usage.totalCpuMillicores / 1000).toFixed(1) }} vCPU · {{ formatGiB(quota.usage.totalMemoryBytes) }}
          </div>
        </div>
        <div v-if="limits?.maxTotalGpu !== undefined || quota.usage.totalGpu > 0">
          <div class="text-zinc-400">GPUs</div>
          <div class="font-mono text-sm font-semibold text-zinc-100">
            {{ quota.usage.totalGpu }}
            <span v-if="limits?.maxTotalGpu !== undefined" class="text-zinc-500">
              / {{ limits.maxTotalGpu }}
            </span>
          </div>
        </div>
      </div>
    </div>
  </UCard>
</template>
