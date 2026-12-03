<script setup lang="ts">
import type { CatalogTemplateDto } from '~/types/keto'

const props = defineProps<{
  template: CatalogTemplateDto
  launching?: boolean
}>()

const emit = defineEmits<{
  launch: [templateName: string]
}>()

const availabilityBadge = computed(() => {
  const avail = props.template.availability
  switch (avail.status) {
    case 'Available':
      return {
        color: 'success' as const,
        label:
          avail.totalGpus !== undefined
            ? `Available (${avail.freeGpus}/${avail.totalGpus} GPU)`
            : 'Available'
      }
    case 'Busy':
      return {
        color: 'warning' as const,
        label:
          avail.totalGpus !== undefined
            ? `Busy (${avail.freeGpus}/${avail.totalGpus} GPU)`
            : 'Busy'
      }
    case 'NodeOffline':
      return {
        color: 'error' as const,
        label: 'Node Offline'
      }
  }
})

const iconName = computed(() => {
  const raw = props.template.spec.icon || ''
  if (raw.startsWith('mdi:')) return `i-mdi-${raw.slice(4)}`
  if (raw.startsWith('lucide:')) return `i-lucide-${raw.slice(7)}`
  return 'i-lucide-monitor'
})
</script>

<template>
  <UCard class="flex flex-col justify-between h-full transition-colors hover:border-emerald-500/40">
    <div class="space-y-4">
      <div class="flex items-start justify-between gap-3">
        <div class="flex items-center gap-3 min-w-0">
          <div class="size-10 rounded-lg bg-zinc-800 border border-zinc-700/70 flex items-center justify-center text-emerald-400 shrink-0">
            <UIcon :name="iconName" class="size-5" />
          </div>
          <div class="min-w-0">
            <h3 class="font-semibold text-sm text-zinc-100 truncate">
              {{ template.spec.displayName }}
            </h3>
            <p class="text-xs text-zinc-400">{{ template.spec.category }}</p>
          </div>
        </div>
        <UBadge :color="availabilityBadge.color" variant="soft" size="xs">
          {{ availabilityBadge.label }}
        </UBadge>
      </div>

      <p class="text-xs text-zinc-400 line-clamp-2 min-h-[2rem]">
        {{ template.spec.description || 'Containerized Selkies 2.x workspace' }}
      </p>

      <div class="flex flex-wrap gap-1.5">
        <UBadge
          :color="template.spec.persistence.mode === 'persistent' ? 'primary' : 'neutral'"
          variant="subtle"
          size="xs"
        >
          {{
            template.spec.persistence.mode === 'persistent'
              ? `Persistent · ${template.spec.persistence.size}`
              : 'Ephemeral'
          }}
        </UBadge>
        <UBadge color="neutral" variant="subtle" size="xs">
          {{ template.spec.resources.limits.cpu }} CPU · {{ template.spec.resources.limits.memory }} RAM
        </UBadge>
        <UBadge v-if="template.spec.resources.gpu" color="primary" variant="soft" size="xs">
          {{ template.spec.resources.gpu.count }}x {{ template.spec.resources.gpu.resourceName }}
        </UBadge>
      </div>
    </div>

    <div class="pt-5 mt-5 border-t border-zinc-800/80 flex items-center justify-between gap-2">
      <div class="flex flex-wrap gap-1">
        <span
          v-for="tag in template.spec.tags.slice(0, 3)"
          :key="tag"
          class="text-[11px] px-1.5 py-0.5 rounded bg-zinc-800/80 text-zinc-400"
        >
          #{{ tag }}
        </span>
      </div>

      <UButton
        size="sm"
        color="primary"
        icon="i-lucide-play"
        :loading="launching"
        :disabled="template.availability.status === 'NodeOffline'"
        @click="emit('launch', template.name)"
      >
        Launch
      </UButton>
    </div>
  </UCard>
</template>
