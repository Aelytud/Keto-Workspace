import type { NotificationItem } from '@aelytud/kronos-ui';
import { ketoApi } from '../api/keto.js';
import type { WorkspaceDto } from '../types/keto.js';
import { failText, workspaceHref } from '../workspace.js';
import { canReadWorkspaces, getQuota, session } from './session.svelte.js';

let workspacesState = $state<WorkspaceDto[]>([]);
let readIds = $state<Record<string, true>>({});
let dismissedIds = $state<Record<string, true>>({});
const observedAt = new Map<string, number>();

export function setWorkspaces(list: WorkspaceDto[]): void {
  workspacesState = list;
}

export async function refreshWorkspaces(): Promise<WorkspaceDto[]> {
  if (!canReadWorkspaces()) {
    workspacesState = [];
    return [];
  }
  try {
    const list = await ketoApi.getWorkspaces();
    workspacesState = list;
  } catch {
    // Non-critical for shell notifications; page views surface request errors directly.
  }
  return workspacesState;
}

function stableTimestamp(id: string, iso?: string): number {
  if (iso) {
    const parsed = Date.parse(iso);
    if (Number.isFinite(parsed)) {
      observedAt.set(id, parsed);
      return parsed;
    }
  }
  const existing = observedAt.get(id);
  if (existing !== undefined) return existing;
  const now = Date.now();
  observedAt.set(id, now);
  return now;
}

const derivedItems = $derived.by<NotificationItem[]>(() => {
  const items: NotificationItem[] = [];
  const now = Date.now();

  for (const ws of workspacesState) {
    const displayName = ws.template?.displayName || ws.spec.templateRef || ws.name;
    const detailsHref = `/workspaces?ws=${encodeURIComponent(ws.name)}`;

    if (ws.status.phase === 'Failed') {
      const cond =
        ws.status.conditions.find((c) => c.status === 'False') ?? ws.status.conditions[0];
      const id = `ws-failed:${ws.name}:${cond?.lastTransitionTime ?? ''}`;
      items.push({
        id,
        title: `${displayName} did not start`,
        detail: failText(ws),
        time: stableTimestamp(id, cond?.lastTransitionTime),
        tone: 'danger',
        status: 'Failed',
        href: detailsHref,
        read: Boolean(readIds[id])
      });
    }

    if (ws.status.phase === 'Ready' && !ws.status.activeConnections && ws.status.idleShutdownAt) {
      const remSecs = Math.floor((Date.parse(ws.status.idleShutdownAt) - now) / 1000);
      if (Number.isFinite(remSecs) && remSecs > 0 && remSecs <= ws.idleWarningBeforeSecs) {
        const id = `ws-idle:${ws.name}:${ws.status.idleShutdownAt}`;
        const mins = Math.max(1, Math.ceil(remSecs / 60));
        items.push({
          id,
          title: `${displayName} closes soon`,
          detail: `Nobody is connected. It closes in ${mins} min.`,
          time: stableTimestamp(id, ws.status.lastActivityAt),
          tone: 'warning',
          status: 'Idle',
          href: workspaceHref(ws),
          read: Boolean(readIds[id])
        });
      }
    }

    // Reports of the system mean something only to people who manage it.
    const manages = session.isAdmin || session.can('workspaces.manage');
    const warnings = (manages ? ws.status.recentEvents : [])
      .filter((ev) => ev.eventType === 'Warning' && ws.status.phase !== 'Failed')
      .slice(-3);
    const seenKeys = new Set<string>();
    for (const ev of warnings) {
      const id = `ws-warn:${ws.name}:${ev.reason}:${ev.timestamp}`;
      if (seenKeys.has(id)) continue;
      seenKeys.add(id);
      items.push({
        id,
        title: `${displayName}: ${ev.reason}`,
        detail: ev.message,
        time: stableTimestamp(id, ev.timestamp),
        tone: 'warning',
        status: 'Warning',
        href: detailsHref,
        read: Boolean(readIds[id])
      });
    }
  }

  const quota = getQuota();
  const maxConcurrent = quota?.effective?.limits.maxConcurrentWorkspaces;
  if (
    quota &&
    maxConcurrent !== undefined &&
    maxConcurrent > 0 &&
    quota.usage.concurrentWorkspaces >= maxConcurrent
  ) {
    const id = `quota-concurrent:${quota.usage.concurrentWorkspaces}:${maxConcurrent}`;
    items.push({
      id,
      title: 'No more sessions at once',
      detail: `You have ${maxConcurrent} open, the most you may. Stop one to open another.`,
      time: stableTimestamp(id),
      tone: 'warning',
      status: 'Limit',
      href: '/workspaces',
      read: Boolean(readIds[id])
    });
  }

  return items
    .filter((item) => !dismissedIds[item.id])
    .sort((a, b) => b.time - a.time);
});

export const notifications = {
  get items(): NotificationItem[] {
    return derivedItems;
  },
  read(ids: string[]): void {
    const next = { ...readIds };
    for (const id of ids) {
      next[id] = true;
    }
    readIds = next;
  },
  unread(id: string): void {
    const next = { ...readIds };
    delete next[id];
    readIds = next;
  },
  dismiss(ids: string[]): void {
    const next = { ...dismissedIds };
    for (const id of ids) {
      next[id] = true;
    }
    dismissedIds = next;
  }
};
