<script setup lang="ts">
import { extractErrorMessage } from '~/composables/useKetoApi'

definePageMeta({
  layout: 'stream'
})

const route = useRoute()
const router = useRouter()
const api = useKetoApi()

const workspaceId = computed(() => String(route.params.id || ''))
const shareToken = computed(() =>
  typeof route.query.share === 'string' && route.query.share.length > 0
    ? route.query.share
    : undefined
)

const { workspace, connected, error: sseError } = useWorkspaceEvents(workspaceId, shareToken)

const shareOpen = ref(false)
const extending = ref(false)
const stopping = ref(false)
const resetting = ref(false)
const actionError = ref<string | null>(null)
const containerRef = ref<HTMLElement | null>(null)

const isReady = computed(() => workspace.value?.status.phase === 'Ready')

async function handleExtend() {
  if (!workspace.value) return
  extending.value = true
  actionError.value = null
  try {
    workspace.value = await api.extendWorkspace(workspace.value.name)
  } catch (err) {
    actionError.value = extractErrorMessage(err)
  } finally {
    extending.value = false
  }
}

async function handleStop() {
  if (!workspace.value) return
  stopping.value = true
  actionError.value = null
  try {
    await api.stopWorkspace(workspace.value.name)
    await router.push('/workspaces')
  } catch (err) {
    actionError.value = extractErrorMessage(err)
  } finally {
    stopping.value = false
  }
}

async function handleResetPvc() {
  if (!workspace.value) return
  resetting.value = true
  actionError.value = null
  try {
    workspace.value = await api.resetWorkspacePvc(workspace.value.name)
  } catch (err) {
    actionError.value = extractErrorMessage(err)
  } finally {
    resetting.value = false
  }
}

async function handleToggleFullscreen() {
  if (!document.fullscreenElement) {
    await (containerRef.value || document.documentElement).requestFullscreen()
  } else {
    await document.exitFullscreen()
  }
}

function handleSecondaryDisplay() {
  if (!workspace.value) return
  const baseUrl = workspace.value.streamUrl.split('#')[0]
  window.open(
    `${baseUrl}#display2-right`,
    `${workspace.value.name}-display2`,
    'noopener,noreferrer,width=1280,height=800'
  )
}
</script>

<template>
  <div ref="containerRef" class="h-full w-full relative bg-black">
    <div
      v-if="actionError"
      class="fixed bottom-4 right-4 z-50 max-w-sm"
    >
      <UAlert color="error" variant="solid" :description="actionError" />
    </div>

    <BootOverlay
      v-if="!isReady"
      :workspace="workspace"
      :sse-connected="connected"
      :sse-error="sseError"
    />

    <template v-else-if="workspace">
      <iframe
        :src="workspace.streamUrl"
        class="w-full h-full border-0 block"
        allow="clipboard-read; clipboard-write; microphone; fullscreen; autoplay"
      />

      <StreamHud
        :workspace="workspace"
        :extending="extending"
        :stopping="stopping"
        :resetting="resetting"
        @extend="handleExtend"
        @stop="handleStop"
        @reset-pvc="handleResetPvc"
        @open-share="shareOpen = true"
        @disconnect="router.push('/workspaces')"
        @toggle-fullscreen="handleToggleFullscreen"
        @open-secondary-display="handleSecondaryDisplay"
      />

      <ShareModal v-model:open="shareOpen" :workspace-id="workspace.name" />
    </template>
  </div>
</template>
