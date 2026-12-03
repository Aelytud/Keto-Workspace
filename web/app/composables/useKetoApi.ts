import type {
  CatalogTemplateDto,
  ClusterCapacity,
  CrdEntryDto,
  CrdKindParam,
  MeResponse,
  ShareDto,
  ShareRole,
  WorkspaceDto
} from '~/types/keto'

export function extractErrorMessage(err: unknown): string {
  if (err && typeof err === 'object') {
    const rec = err as Record<string, unknown>
    const data = rec.data as Record<string, unknown> | undefined
    if (data && typeof data.message === 'string') {
      return data.message
    }
    if (typeof rec.message === 'string') {
      return rec.message
    }
  }
  return 'An unexpected error occurred'
}

export function useKetoApi() {
  const config = useRuntimeConfig()
  const base = config.public.apiBase

  return {
    getMe: () => $fetch<MeResponse>(`${base}/me`),
    getTemplates: () => $fetch<CatalogTemplateDto[]>(`${base}/templates`),
    getWorkspaces: () => $fetch<WorkspaceDto[]>(`${base}/workspaces`),
    getWorkspace: (id: string, share?: string) =>
      $fetch<WorkspaceDto>(`${base}/workspaces/${encodeURIComponent(id)}`, {
        query: share ? { share } : undefined
      }),
    launchWorkspace: (templateRef: string) =>
      $fetch<WorkspaceDto>(`${base}/workspaces`, {
        method: 'POST',
        body: { templateRef }
      }),
    stopWorkspace: (id: string) =>
      $fetch<WorkspaceDto>(`${base}/workspaces/${encodeURIComponent(id)}/stop`, {
        method: 'POST'
      }),
    extendWorkspace: (id: string) =>
      $fetch<WorkspaceDto>(`${base}/workspaces/${encodeURIComponent(id)}/extend`, {
        method: 'POST'
      }),
    resetWorkspacePvc: (id: string) =>
      $fetch<WorkspaceDto>(`${base}/workspaces/${encodeURIComponent(id)}/reset-pvc`, {
        method: 'POST'
      }),
    deleteWorkspace: (id: string) =>
      $fetch<void>(`${base}/workspaces/${encodeURIComponent(id)}`, {
        method: 'DELETE'
      }),
    listShares: (id: string) =>
      $fetch<ShareDto[]>(`${base}/workspaces/${encodeURIComponent(id)}/shares`),
    createShare: (
      id: string,
      payload: { role: ShareRole; expiresInMinutes: number; allowedUsers: string[] }
    ) =>
      $fetch<ShareDto>(`${base}/workspaces/${encodeURIComponent(id)}/shares`, {
        method: 'POST',
        body: payload
      }),
    revokeShare: (id: string, shareId: string) =>
      $fetch<void>(
        `${base}/workspaces/${encodeURIComponent(id)}/shares/${encodeURIComponent(shareId)}`,
        { method: 'DELETE' }
      ),
    adminListWorkspaces: () => $fetch<WorkspaceDto[]>(`${base}/admin/workspaces`),
    adminForceStop: (id: string) =>
      $fetch<WorkspaceDto>(`${base}/admin/workspaces/${encodeURIComponent(id)}/force-stop`, {
        method: 'POST'
      }),
    adminCapacity: () => $fetch<ClusterCapacity>(`${base}/admin/capacity`),
    adminListCrds: (kind: CrdKindParam) =>
      $fetch<CrdEntryDto[]>(`${base}/admin/crds/${kind}`),
    adminCreateCrd: (
      kind: CrdKindParam,
      payload: { yaml?: string; object?: Record<string, unknown> }
    ) =>
      $fetch<CrdEntryDto>(`${base}/admin/crds/${kind}`, {
        method: 'POST',
        body: payload
      }),
    adminUpdateCrd: (
      kind: CrdKindParam,
      name: string,
      payload: { yaml?: string; object?: Record<string, unknown> }
    ) =>
      $fetch<CrdEntryDto>(
        `${base}/admin/crds/${kind}/${encodeURIComponent(name)}`,
        {
          method: 'PUT',
          body: payload
        }
      ),
    adminDeleteCrd: (kind: CrdKindParam, name: string) =>
      $fetch<void>(`${base}/admin/crds/${kind}/${encodeURIComponent(name)}`, {
        method: 'DELETE'
      }),
    logout: () => $fetch('/auth/logout', { method: 'POST' })
  }
}
