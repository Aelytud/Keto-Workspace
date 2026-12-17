import { ApiError, errorMessage } from '@aelytud/kronos-ui';
import { api } from './client.js';
import { ketoApi } from './keto.js';
import type { WorkspaceDto } from '../types/keto.js';

export interface WorkspaceEventStream {
  readonly workspace: WorkspaceDto | null;
  readonly connected: boolean;
  readonly deleted: boolean;
  readonly error: string | null;
  readonly fatalError: string | null;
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
  let deleted = $state(false);
  let error = $state<string | null>(null);
  let fatalError = $state<string | null>(null);
  let source: EventSource | null = null;
  let generation = 0;
  let probing = false;

  function close(): void {
    generation += 1;
    probing = false;
    if (source) {
      source.close();
      source = null;
    }
    connected = false;
  }

  function openEventSource(id: string, share: string | undefined, gen: number): void {
    if (gen !== generation) return;
    const url = api.url(`/workspaces/${encodeURIComponent(id)}/events`, {
      share: share || undefined
    });

    const es = new EventSource(url, { withCredentials: true });
    source = es;

    let probeId = 0;
    es.onopen = () => {
      if (gen !== generation) return;
      probeId++;
      probing = false;
      connected = true;
      error = null;
    };

    es.addEventListener('workspace', (ev) => {
      if (gen !== generation) return;
      try {
        workspace = JSON.parse((ev as MessageEvent<string>).data) as WorkspaceDto;
        error = null;
        deleted = false;
      } catch {
        error = 'Received malformed workspace update';
      }
    });

    es.addEventListener('deleted', () => {
      if (gen !== generation) return;
      deleted = true;
      fatalError = 'This workspace was deleted.';
      error = null;
      close();
    });

    es.onerror = () => {
      if (gen !== generation) return;
      connected = false;
      if (probing) return;
      probing = true;
      const probe = ++probeId;
      void ketoApi
        .getWorkspace(id, share)
        .then(() => {
          if (gen !== generation || probe !== probeId) return;
          error = 'Reconnecting to workspace event stream…';
        })
        .catch((err) => {
          if (gen !== generation || probe !== probeId) return;
          if (err instanceof ApiError && err.status === 401) {
            close();
            return;
          }
          if (err instanceof ApiError && (err.status === 403 || err.status === 404)) {
            deleted = err.status === 404;
            fatalError = errorMessage(err);
            error = null;
            close();
            return;
          }
          error = 'Reconnecting to workspace event stream…';
        })
        .finally(() => {
          if (gen === generation && probe === probeId) {
            probing = false;
          }
        });
    };
  }

  async function startConnection(id: string, share: string | undefined, gen: number): Promise<void> {
    try {
      const initial = await ketoApi.getWorkspace(id, share);
      if (gen !== generation) return;
      workspace = initial;
      openEventSource(id, share, gen);
    } catch (err) {
      if (gen !== generation) return;
      if (err instanceof ApiError && err.status === 401) {
        return;
      }
      if (err instanceof ApiError && (err.status === 403 || err.status === 404)) {
        deleted = err.status === 404 && workspace !== null;
        fatalError = errorMessage(err);
        error = null;
        return;
      }
      error = errorMessage(err);
      openEventSource(id, share, gen);
    }
  }

  function connect(): void {
    close();
    if (typeof window === 'undefined') return;
    const id = getWorkspaceId();
    if (!id) return;
    const share = getShareToken();
    deleted = false;
    error = null;
    fatalError = null;
    const gen = generation;
    void startConnection(id, share, gen);
  }

  $effect(() => {
    // A different route must never retain the previous desktop while loading.
    workspace = null;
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
    get deleted() {
      return deleted;
    },
    get error() {
      return error;
    },
    get fatalError() {
      return fatalError;
    },
    setWorkspace: (next: WorkspaceDto) => {
      workspace = next;
    },
    reconnect: connect,
    close
  };
}
