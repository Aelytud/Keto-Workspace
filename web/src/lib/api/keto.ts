import type {
  CatalogTemplateDto,
  ClusterCapacity,
  CrdEntryDto,
  CrdKindParam,
  InvitationDto,
  InviteDto,
  Preferences,
  QuotaResponse,
  ShareDto,
  ShareRole,
  TemplateAccessPolicy,
  TemplateAccessResponse,
  WorkspaceDto
} from '../types/keto.js';

import { api } from './client.js';

export const ketoApi = {
  getPreferences: () => api.get<Preferences>('/preferences'),
  savePreferences: (preferences: Preferences) => api.put<Preferences>('/preferences', preferences),
  getQuota: () => api.get<QuotaResponse>('/quota'),
  getTemplates: () => api.get<CatalogTemplateDto[]>(`/templates`),
  getWorkspaces: () => api.get<WorkspaceDto[]>(`/workspaces`),
  getWorkspace: (id: string, share?: string) =>
    api.get<WorkspaceDto>(`/workspaces/${encodeURIComponent(id)}`, { query: { share } }),
  launchWorkspace: (templateRef: string, choice?: string) =>
    api.post<WorkspaceDto>(`/workspaces`, { templateRef, choice }),
  startWorkspace: (id: string, choice?: string) =>
    api.post<WorkspaceDto>(`/workspaces/${encodeURIComponent(id)}/start`, { choice }),
  stopWorkspace: (id: string) =>
    api.post<WorkspaceDto>(`/workspaces/${encodeURIComponent(id)}/stop`),
  extendWorkspace: (id: string) =>
    api.post<WorkspaceDto>(`/workspaces/${encodeURIComponent(id)}/extend`),
  resetWorkspacePvc: (id: string) =>
    api.post<WorkspaceDto>(`/workspaces/${encodeURIComponent(id)}/reset-pvc`),
  deleteWorkspace: (id: string) =>
    api.delete<void>(`/workspaces/${encodeURIComponent(id)}`),
  listShares: (id: string) =>
    api.get<ShareDto[]>(`/workspaces/${encodeURIComponent(id)}/shares`),
  /** Everyone a share can be limited to; empty when Keto has no directory. */
  sharePeople: (id: string) =>
    api.get<{ username: string; name: string }[]>(`/workspaces/${encodeURIComponent(id)}/shares/people`),
  createShare: (
    id: string,
    payload: { role: ShareRole; expiresInMinutes: number; allowedUsers: string[] }
  ) =>
    api.post<ShareDto>(`/workspaces/${encodeURIComponent(id)}/shares`, payload),
  revokeShare: (id: string, shareId: string) =>
    api.delete<void>(`/workspaces/${encodeURIComponent(id)}/shares/${encodeURIComponent(shareId)}`),
  listInvites: () => api.get<InviteDto[]>('/invites'),
  createInvite: (payload: { templateRef: string; choice?: string; maxGuests: number; expiresAt: string }) =>
    api.post<InviteDto>('/invites', payload),
  deleteInvite: (id: string) => api.delete<void>(`/invites/${encodeURIComponent(id)}`),
  getInvitation: (id: string) => api.get<InvitationDto>(`/invites/${encodeURIComponent(id)}`),
  joinInvite: (id: string, name: string) =>
    api.post<void>(`/invites/${encodeURIComponent(id)}/join`, { name }),
  adminListWorkspaces: () => api.get<WorkspaceDto[]>(`/admin/workspaces`),
  adminForceStop: (id: string) =>
    api.post<WorkspaceDto>(`/admin/workspaces/${encodeURIComponent(id)}/force-stop`),
  adminCapacity: () => api.get<ClusterCapacity>(`/admin/capacity`),
  adminListCrds: (kind: CrdKindParam) =>
    api.get<CrdEntryDto[]>(`/admin/crds/${kind}`),
  adminCreateCrd: (
    kind: CrdKindParam,
    payload: { yaml?: string; object?: Record<string, unknown> }
  ) =>
    api.post<CrdEntryDto>(`/admin/crds/${kind}`, payload),
  adminUpdateCrd: (
    kind: CrdKindParam,
    name: string,
    payload: { yaml?: string; object?: Record<string, unknown> }
  ) =>
    api.put<CrdEntryDto>(`/admin/crds/${kind}/${encodeURIComponent(name)}`, payload),
  adminDeleteCrd: (kind: CrdKindParam, name: string) =>
    api.delete<void>(`/admin/crds/${kind}/${encodeURIComponent(name)}`),
  adminGetTemplateAccess: () =>
    api.get<TemplateAccessResponse>('/admin/template-access'),
  adminSaveTemplateAccess: (policy: TemplateAccessPolicy) =>
    api.put<TemplateAccessPolicy>('/admin/template-access', policy)
};

export const DESKTOP_IMAGE = 'ghcr.io/aelytud/keto-desktop:latest';

// Follow the deployed chart's image tag, registry and pull secrets when creating another desktop.
export async function desktopContainer() {
  const catalog = await ketoApi.getTemplates();
  const base = catalog.find(t => t.name === 'keto-desktop')?.spec.container;
  return {
    image: base?.image ?? DESKTOP_IMAGE,
    imagePullPolicy: base?.imagePullPolicy ?? 'Always',
    imagePullSecrets: base?.imagePullSecrets ?? [],
    shmSize: base?.shmSize ?? '2Gi',
    env: [{ name: 'PUID', value: '1000' }, { name: 'PGID', value: '1000' }, { name: 'TZ', value: 'UTC' }],
    security: {
      preset: 's6-desktop',
      allowPrivilegeEscalation: false,
      addCapabilities: ['CHOWN', 'SETUID', 'SETGID', 'DAC_OVERRIDE', 'FOWNER', 'KILL']
    }
  };
}
