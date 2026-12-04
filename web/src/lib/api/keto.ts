import type {
  CatalogTemplateDto,
  ClusterCapacity,
  CrdEntryDto,
  CrdKindParam,
  MeResponse,
  ShareDto,
  ShareRole,
  WorkspaceDto
} from '../types/keto.js';

const API_BASE = '/api/v1';

export class KetoApiError extends Error {
  readonly status: number;
  readonly code?: string;

  constructor(status: number, message: string, code?: string) {
    super(message);
    this.name = 'KetoApiError';
    this.status = status;
    this.code = code;
  }
}

export function extractErrorMessage(err: unknown): string {
  if (err instanceof KetoApiError) {
    return err.message;
  }
  if (err instanceof Error && err.message) {
    return err.message;
  }
  if (err && typeof err === 'object') {
    const rec = err as Record<string, unknown>;
    if (typeof rec.message === 'string') return rec.message;
  }
  return 'An unexpected error occurred';
}

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers);
  if (init.body !== undefined && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }

  const response = await fetch(path, {
    credentials: 'same-origin',
    ...init,
    headers
  });

  if (!response.ok) {
    let message = `${response.status} ${response.statusText}`.trim();
    let code: string | undefined;
    try {
      const payload = (await response.json()) as { message?: string; error?: string };
      if (typeof payload.message === 'string' && payload.message.length > 0) {
        message = payload.message;
      }
      if (typeof payload.error === 'string') {
        code = payload.error;
      }
    } catch {
      // keep HTTP status text
    }
    throw new KetoApiError(response.status, message, code);
  }

  if (response.status === 204) {
    return undefined as T;
  }

  const text = await response.text();
  if (!text) {
    return undefined as T;
  }
  return JSON.parse(text) as T;
}

export const ketoApi = {
  getMe: () => request<MeResponse>(`${API_BASE}/me`),
  getTemplates: () => request<CatalogTemplateDto[]>(`${API_BASE}/templates`),
  getWorkspaces: () => request<WorkspaceDto[]>(`${API_BASE}/workspaces`),
  getWorkspace: (id: string, share?: string) => {
    const qs = share ? `?share=${encodeURIComponent(share)}` : '';
    return request<WorkspaceDto>(`${API_BASE}/workspaces/${encodeURIComponent(id)}${qs}`);
  },
  launchWorkspace: (templateRef: string) =>
    request<WorkspaceDto>(`${API_BASE}/workspaces`, {
      method: 'POST',
      body: JSON.stringify({ templateRef })
    }),
  stopWorkspace: (id: string) =>
    request<WorkspaceDto>(`${API_BASE}/workspaces/${encodeURIComponent(id)}/stop`, {
      method: 'POST'
    }),
  extendWorkspace: (id: string) =>
    request<WorkspaceDto>(`${API_BASE}/workspaces/${encodeURIComponent(id)}/extend`, {
      method: 'POST'
    }),
  resetWorkspacePvc: (id: string) =>
    request<WorkspaceDto>(`${API_BASE}/workspaces/${encodeURIComponent(id)}/reset-pvc`, {
      method: 'POST'
    }),
  deleteWorkspace: (id: string) =>
    request<void>(`${API_BASE}/workspaces/${encodeURIComponent(id)}`, {
      method: 'DELETE'
    }),
  listShares: (id: string) =>
    request<ShareDto[]>(`${API_BASE}/workspaces/${encodeURIComponent(id)}/shares`),
  createShare: (
    id: string,
    payload: { role: ShareRole; expiresInMinutes: number; allowedUsers: string[] }
  ) =>
    request<ShareDto>(`${API_BASE}/workspaces/${encodeURIComponent(id)}/shares`, {
      method: 'POST',
      body: JSON.stringify(payload)
    }),
  revokeShare: (id: string, shareId: string) =>
    request<void>(
      `${API_BASE}/workspaces/${encodeURIComponent(id)}/shares/${encodeURIComponent(shareId)}`,
      { method: 'DELETE' }
    ),
  adminListWorkspaces: () => request<WorkspaceDto[]>(`${API_BASE}/admin/workspaces`),
  adminForceStop: (id: string) =>
    request<WorkspaceDto>(`${API_BASE}/admin/workspaces/${encodeURIComponent(id)}/force-stop`, {
      method: 'POST'
    }),
  adminCapacity: () => request<ClusterCapacity>(`${API_BASE}/admin/capacity`),
  adminListCrds: (kind: CrdKindParam) =>
    request<CrdEntryDto[]>(`${API_BASE}/admin/crds/${kind}`),
  adminCreateCrd: (
    kind: CrdKindParam,
    payload: { yaml?: string; object?: Record<string, unknown> }
  ) =>
    request<CrdEntryDto>(`${API_BASE}/admin/crds/${kind}`, {
      method: 'POST',
      body: JSON.stringify(payload)
    }),
  adminUpdateCrd: (
    kind: CrdKindParam,
    name: string,
    payload: { yaml?: string; object?: Record<string, unknown> }
  ) =>
    request<CrdEntryDto>(`${API_BASE}/admin/crds/${kind}/${encodeURIComponent(name)}`, {
      method: 'PUT',
      body: JSON.stringify(payload)
    }),
  adminDeleteCrd: (kind: CrdKindParam, name: string) =>
    request<void>(`${API_BASE}/admin/crds/${kind}/${encodeURIComponent(name)}`, {
      method: 'DELETE'
    }),
  logout: () => request<void>('/auth/logout', { method: 'POST' })
};
