import type { WorkspaceDto } from '../types/keto.js';

export interface WorkspaceEventStream {
  readonly workspace: WorkspaceDto | null;
  readonly connected: boolean;
  readonly error: string | null;
  setWorkspace: (next: WorkspaceDto) => void;
  reconnect: () => void;
  close: () => void;
}

export function createWorkspaceEvents(
  getWorkspaceId: () => string,
  getShareToken: () => string | undefined
): WorkspaceEventStream {
  let workspace = $state<WorkspaceDto | null>(null);
  let connected = $state(false);
  let error = $state<string | null>(null);
  let source: EventSource | null = null;

  function close(): void {
    if (source) {
      source.close();
      source = null;
    }
    connected = false;
  }

  function connect(): void {
    close();
    if (typeof window === 'undefined') return;
    const id = getWorkspaceId();
    if (!id) return;

    const params = new URLSearchParams();
    const share = getShareToken();
    if (share) {
      params.set('share', share);
    }
    const qs = params.toString() ? `?${params.toString()}` : '';
    const url = `/api/v1/workspaces/${encodeURIComponent(id)}/events${qs}`;

    const es = new EventSource(url, { withCredentials: true });
    source = es;

    es.onopen = () => {
      connected = true;
      error = null;
    };

    es.addEventListener('workspace', (ev) => {
      try {
        workspace = JSON.parse((ev as MessageEvent<string>).data) as WorkspaceDto;
        error = null;
      } catch {
        error = 'Received malformed workspace update';
      }
    });

    es.onerror = () => {
      connected = false;
      error = 'Reconnecting to workspace event stream…';
    };
  }

  $effect(() => {
    const id = getWorkspaceId();
    const share = getShareToken();
    if (!id && !share) {
      close();
      return;
    }
    connect();
    return () => close();
  });

  return {
    get workspace() {
      return workspace;
    },
    get connected() {
      return connected;
    },
    get error() {
      return error;
    },
    setWorkspace: (next: WorkspaceDto) => {
      workspace = next;
    },
    reconnect: connect,
    close
  };
}
