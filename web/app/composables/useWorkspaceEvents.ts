import type { WorkspaceDto } from '~/types/keto'

export function useWorkspaceEvents(workspaceId: Ref<string>, shareToken: Ref<string | undefined>) {
  const config = useRuntimeConfig()
  const workspace = ref<WorkspaceDto | null>(null)
  const connected = ref(false)
  const error = ref<string | null>(null)

  let source: EventSource | null = null

  function close() {
    if (source) {
      source.close()
      source = null
    }
    connected.value = false
  }

  function connect() {
    close()
    if (!import.meta.client || !workspaceId.value) return

    const params = new URLSearchParams()
    if (shareToken.value) {
      params.set('share', shareToken.value)
    }
    const qs = params.toString() ? `?${params.toString()}` : ''
    const url = `${config.public.apiBase}/workspaces/${encodeURIComponent(workspaceId.value)}/events${qs}`

    const es = new EventSource(url, { withCredentials: true })
    source = es

    es.onopen = () => {
      connected.value = true
      error.value = null
    }

    es.addEventListener('workspace', (ev) => {
      try {
        workspace.value = JSON.parse((ev as MessageEvent<string>).data) as WorkspaceDto
        error.value = null
      } catch {
        error.value = 'Received malformed workspace update'
      }
    })

    es.onerror = () => {
      connected.value = false
      error.value = 'Reconnecting to workspace event stream...'
    }
  }

  watch([workspaceId, shareToken], () => connect(), { immediate: true })
  onBeforeUnmount(() => close())

  return {
    workspace,
    connected,
    error,
    reconnect: connect,
    close
  }
}
