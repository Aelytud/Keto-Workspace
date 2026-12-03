<script setup lang="ts">
import type { WorkspaceDto } from '~/types/keto'

const props = defineProps<{
  workspace: WorkspaceDto
  extending?: boolean
  stopping?: boolean
  resetting?: boolean
}>()

const emit = defineEmits<{
  extend: []
  stop: []
  resetPvc: []
  openShare: []
  disconnect: []
  toggleFullscreen: []
  openSecondaryDisplay: []
}>()

const expanded = ref(false)
const confirmResetOpen = ref(false)
const nowMs = ref(Date.now())

let timer: ReturnType<typeof setInterval> | null = null
onMounted(() => {
  timer = setInterval(() => {
    nowMs.value = Date.now()
  }, 1000)
})
onBeforeUnmount(() => {
  if (timer) clearInterval(timer)
})

const remainingSeconds = computed(() => {
  const iso = props.workspace.status.idleShutdownAt
  if (!iso) return null
  const diff = Math.floor((new Date(iso).getTime() - nowMs.value) / 1000)
  return Math.max(0, diff)
})

const showIdleWarning = computed(() => {
  if (remainingSeconds.value === null) return false
  return remainingSeconds.value <= props.workspace.idleWarningBeforeSecs
})

function formatDuration(secs: number): string {
  const m = Math.floor(secs / 60)
  const s = secs % 60
  return `${m}:${s.toString().padStart(2, '0')}`
}

function confirmReset() {
  confirmResetOpen.value = false
  emit('resetPvc')
}
</script>

<template>
  <!-- Idle Expiration Warning Banner -->
  <div
    v-if="showIdleWarning && remainingSeconds !== null"
    class="fixed top-4 left-1/2 -translate-x-1/2 z-50 flex items-center gap-4 px-4 py-2.5 rounded-xl bg-amber-500/15 border border-amber-400/50 backdrop-blur-md shadow-xl"
  >
    <UIcon name="i-lucide-clock-alert" class="size-5 text-amber-300 shrink-0" />
    <div class="text-xs text-amber-100">
      Workspace idle shutdown in <span class="font-mono font-bold">{{ formatDuration(remainingSeconds) }}</span>
    </div>
    <UButton
      size="xs"
      color="warning"
      variant="solid"
      :loading="extending"
      @click="emit('extend')"
    >
      Extend Session
    </UButton>
  </div>

  <!-- Collapsible Keto Stream HUD Pill -->
  <div class="fixed top-3 right-3 z-40 flex items-center gap-1.5">
    <div
      class="flex items-center gap-1.5 px-2.5 py-1.5 rounded-full bg-zinc-900/90 border border-zinc-700/80 backdrop-blur-md shadow-2xl"
    >
      <button
        type="button"
        class="flex items-center gap-2 px-1.5 text-xs font-medium text-zinc-200 hover:text-white cursor-pointer"
        @click="expanded = !expanded"
      >
        <span class="size-2 rounded-full bg-emerald-400 animate-pulse" />
        <span class="max-w-36 truncate">
          {{ workspace.template?.displayName || workspace.name }}
        </span>
        <span v-if="remainingSeconds !== null" class="font-mono text-[11px] text-zinc-400">
          {{ formatDuration(remainingSeconds) }}
        </span>
        <UIcon
          :name="expanded ? 'i-lucide-chevron-right' : 'i-lucide-sliders-horizontal'"
          class="size-3.5 text-zinc-400"
        />
      </button>

      <template v-if="expanded">
        <div class="h-4 w-px bg-zinc-700 mx-0.5" />

        <UButton
          size="xs"
          color="neutral"
          variant="ghost"
          icon="i-lucide-maximize-2"
          title="Toggle Fullscreen"
          @click="emit('toggleFullscreen')"
        />

        <UButton
          v-if="workspace.template?.multiMonitor"
          size="xs"
          color="neutral"
          variant="ghost"
          icon="i-lucide-monitor-plus"
          title="Open Secondary Display (#display2-right)"
          @click="emit('openSecondaryDisplay')"
        />

        <UButton
          v-if="!workspace.shareRole"
          size="xs"
          color="neutral"
          variant="ghost"
          icon="i-lucide-clock-plus"
          title="Extend Idle Timer"
          :loading="extending"
          @click="emit('extend')"
        />

        <UButton
          v-if="!workspace.shareRole"
          size="xs"
          color="neutral"
          variant="ghost"
          icon="i-lucide-share-2"
          title="Share Session"
          @click="emit('openShare')"
        />

        <UButton
          v-if="workspace.resetAllowed && !workspace.shareRole"
          size="xs"
          color="warning"
          variant="ghost"
          icon="i-lucide-rotate-ccw"
          title="Reset Persistent PVC"
          :loading="resetting"
          @click="confirmResetOpen = true"
        />

        <UButton
          v-if="!workspace.shareRole"
          size="xs"
          color="error"
          variant="ghost"
          icon="i-lucide-square"
          title="Stop Workspace"
          :loading="stopping"
          @click="emit('stop')"
        />

        <UButton
          size="xs"
          color="neutral"
          variant="ghost"
          icon="i-lucide-log-out"
          title="Disconnect (keep running)"
          @click="emit('disconnect')"
        />
      </template>
    </div>
  </div>

  <!-- Explicit PVC Reset Confirmation Modal -->
  <UModal
    v-model:open="confirmResetOpen"
    title="Reset Persistent Workspace?"
    description="This permanently wipes and recreates the workspace PVC. Unsaved files in /config will be lost."
  >
    <template #footer>
      <div class="flex justify-end gap-2 w-full">
        <UButton color="neutral" variant="ghost" @click="confirmResetOpen = false">
          Cancel
        </UButton>
        <UButton color="error" :loading="resetting" @click="confirmReset">
          Wipe & Reset PVC
        </UButton>
      </div>
    </template>
  </UModal>
</template>
