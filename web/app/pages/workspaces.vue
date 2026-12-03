<script setup lang="ts">
import type { MeResponse, WorkspaceDto, WorkspacePhase } from '~/types/keto'
import { extractErrorMessage } from '~/composables/useKetoApi'

const api = useKetoApi()
const router = useRouter()
const me = useState<MeResponse | null>('keto-me', () => null)

const workspaces = ref<WorkspaceDto[]>([])
const loading = ref(true)
const error = ref<string | null>(null)
const busyId = ref<string | null>(null)
const resetTargetId = ref<string | null>(null)

async function loadWorkspaces() {
  loading.value = true
  error.value = null
  try {
    const [wsList, freshMe] = await Promise.all([api.getWorkspaces(), api.getMe()])
    workspaces.value = wsList
    me.value = freshMe
  } catch (err) {
    error.value = extractErrorMessage(err)
  } finally {
    loading.value = false
  }
}

onMounted(loadWorkspaces)

function phaseColor(phase: WorkspacePhase) {
  switch (phase) {
    case 'Ready':
      return 'success' as const
    case 'Failed':
      return 'error' as const
    case 'Stopped':
    case 'Stopping':
      return 'neutral' as const
    default:
      return 'warning' as const
  }
}

async function handleResume(ws: WorkspaceDto) {
  busyId.value = ws.name
  error.value = null
  try {
    const updated = await api.launchWorkspace(ws.spec.templateRef)
    await router.push(`/workspace/${encodeURIComponent(updated.name)}`)
  } catch (err) {
    error.value = extractErrorMessage(err)
  } finally {
    busyId.value = null
  }
}

async function handleStop(id: string) {
  busyId.value = id
  error.value = null
  try {
    await api.stopWorkspace(id)
    await loadWorkspaces()
  } catch (err) {
    error.value = extractErrorMessage(err)
  } finally {
    busyId.value = null
  }
}

async function handleDelete(id: string) {
  busyId.value = id
  error.value = null
  try {
    await api.deleteWorkspace(id)
    await loadWorkspaces()
  } catch (err) {
    error.value = extractErrorMessage(err)
  } finally {
    busyId.value = null
  }
}

async function confirmReset() {
  if (!resetTargetId.value) return
  const id = resetTargetId.value
  resetTargetId.value = null
  busyId.value = id
  error.value = null
  try {
    await api.resetWorkspacePvc(id)
    await loadWorkspaces()
  } catch (err) {
    error.value = extractErrorMessage(err)
  } finally {
    busyId.value = null
  }
}
</script>

<template>
  <div class="space-y-6">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold tracking-tight text-zinc-100">My Workspaces</h1>
        <p class="text-sm text-zinc-400 mt-1">
          Manage active streaming sessions and persistent workspace volumes.
        </p>
      </div>
      <div class="flex gap-2">
        <UButton to="/" color="primary" icon="i-lucide-plus">Launch New</UButton>
        <UButton
          color="neutral"
          variant="soft"
          icon="i-lucide-refresh-cw"
          :loading="loading"
          @click="loadWorkspaces"
        >
          Refresh
        </UButton>
      </div>
    </div>

    <QuotaBar v-if="me?.quota" :quota="me.quota" />

    <UAlert v-if="error" color="error" variant="soft" :description="error" />

    <div
      v-if="!loading && workspaces.length === 0"
      class="text-center py-16 border border-dashed border-zinc-800 rounded-xl space-y-3"
    >
      <p class="text-sm text-zinc-400">You have no running or saved workspaces yet.</p>
      <UButton to="/" color="primary" variant="soft">Browse Catalog</UButton>
    </div>

    <div v-else class="grid grid-cols-1 md:grid-cols-2 gap-4">
      <UCard v-for="ws in workspaces" :key="ws.name" class="space-y-4">
        <div class="flex items-start justify-between gap-3">
          <div>
            <h3 class="font-semibold text-base text-zinc-100">
              {{ ws.template?.displayName || ws.spec.templateRef }}
            </h3>
            <p class="text-xs font-mono text-zinc-400 mt-0.5">{{ ws.name }}</p>
          </div>
          <UBadge :color="phaseColor(ws.status.phase)" variant="soft" size="sm">
            {{ ws.status.phase }}
          </UBadge>
        </div>

        <div class="flex flex-wrap gap-2 text-xs text-zinc-400">
          <UBadge :color="ws.spec.ephemeral ? 'neutral' : 'primary'" variant="subtle" size="xs">
            {{ ws.spec.ephemeral ? 'Ephemeral' : `Persistent (${ws.spec.pvcName || 'PVC'})` }}
          </UBadge>
          <span v-if="ws.status.nodeName" class="px-2 py-0.5 rounded bg-zinc-800/70 font-mono">
            {{ ws.status.nodeName }}
          </span>
          <span class="px-2 py-0.5 rounded bg-zinc-800/70">
            {{ ws.status.activeConnections }} active conn(s)
          </span>
        </div>

        <div class="pt-3 border-t border-zinc-800/80 flex flex-wrap items-center justify-end gap-2">
          <UButton
            v-if="ws.spec.desiredState === 'Running'"
            :to="`/workspace/${encodeURIComponent(ws.name)}`"
            size="sm"
            color="primary"
            icon="i-lucide-external-link"
          >
            Connect
          </UButton>
          <UButton
            v-else
            size="sm"
            color="primary"
            icon="i-lucide-play"
            :loading="busyId === ws.name"
            @click="handleResume(ws)"
          >
            Start
          </UButton>

          <UButton
            v-if="ws.spec.desiredState === 'Running'"
            size="sm"
            color="neutral"
            variant="soft"
            icon="i-lucide-square"
            :loading="busyId === ws.name"
            @click="handleStop(ws.name)"
          >
            Stop
          </UButton>

          <UButton
            v-if="ws.resetAllowed"
            size="sm"
            color="warning"
            variant="ghost"
            icon="i-lucide-rotate-ccw"
            :loading="busyId === ws.name"
            @click="resetTargetId = ws.name"
          >
            Reset PVC
          </UButton>

          <UButton
            size="sm"
            color="error"
            variant="ghost"
            icon="i-lucide-trash-2"
            :loading="busyId === ws.name"
            @click="handleDelete(ws.name)"
          />
        </div>
      </UCard>
    </div>

    <UModal
      :open="resetTargetId !== null"
      title="Reset Persistent PVC?"
      description="This permanently deletes and recreates the PVC volume for this workspace."
      @update:open="(v) => { if (!v) resetTargetId = null }"
    >
      <template #footer>
        <div class="flex justify-end gap-2 w-full">
          <UButton color="neutral" variant="ghost" @click="resetTargetId = null">Cancel</UButton>
          <UButton color="error" @click="confirmReset">Reset PVC</UButton>
        </div>
      </template>
    </UModal>
  </div>
</template>
