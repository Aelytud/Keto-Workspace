import { brandIcon, matchBrandIcon, type BrandIcon } from '@aelytud/kronos-ui';
import type { CatalogTemplateDto, GitOpsManager, ShareRole, WorkspaceDto, WorkspacePhase } from './types/keto.js';

export type SessionState = 'starting' | 'running' | 'paused' | 'stopping' | 'stopped' | 'error';

export function sessionState(phase: WorkspacePhase): SessionState {
  switch (phase) {
    case 'Ready':
      return 'running';
    case 'Stopping':
      return 'stopping';
    case 'Stopped':
      return 'stopped';
    case 'Failed':
      return 'error';
    default:
      return 'starting';
  }
}

export function workspaceHref(ws: Pick<WorkspaceDto, 'name' | 'shareId'>): string {
  const base = `/workspace/${encodeURIComponent(ws.name)}`;
  return ws.shareId ? `${base}?share=${encodeURIComponent(ws.shareId)}` : base;
}

export function secondaryDisplayUrl(streamUrl: string): string {
  const hashIdx = streamUrl.indexOf('#');
  if (hashIdx === -1) {
    return `${streamUrl}#display2-right`;
  }
  const base = streamUrl.slice(0, hashIdx);
  const frag = streamUrl.slice(hashIdx + 1);
  if (!frag) {
    return `${base}#display2-right`;
  }
  const parts = frag.split('&').filter(Boolean);
  if (parts.includes('display2-right')) {
    return streamUrl;
  }
  return `${base}#${frag}&display2-right`;
}

export function gitopsManagerLabel(manager?: GitOpsManager): string {
  if (manager === 'flux') return 'Flux';
  if (manager === 'argoCd') return 'Argo CD';
  return 'Git';
}

export function parseCpuMillicores(input: string): number | null {
  const s = input.trim();
  if (!s || s.startsWith('-')) return null;
  if (s.endsWith('m')) {
    const milliStr = s.slice(0, -1);
    if (!milliStr || milliStr.includes('.') || !/^\d+$/.test(milliStr)) return null;
    const val = Number(milliStr);
    return Number.isSafeInteger(val) && val >= 0 ? val : null;
  }
  if (!/^\d+(?:\.\d+)?$/.test(s)) return null;
  const val = Number(s);
  if (!Number.isFinite(val) || val < 0) return null;
  return Math.round(val * 1000);
}

export function formatCpuCores(millicores: number): string {
  const cores = millicores / 1000;
  if (Number.isInteger(cores)) return String(cores);
  return cores.toFixed(2).replace(/\.?0+$/, '');
}

export function formatCpuQuantity(raw: string): string {
  const millis = parseCpuMillicores(raw);
  return millis !== null ? `${formatCpuCores(millis)} cores` : `${raw} cores`;
}

const BYTE_SUFFIXES: Record<string, number> = {
  '': 1,
  Ki: 1024,
  Mi: 1024 ** 2,
  Gi: 1024 ** 3,
  Ti: 1024 ** 4,
  Pi: 1024 ** 5,
  Ei: 1024 ** 6,
  k: 1000,
  K: 1000,
  M: 1000 ** 2,
  G: 1000 ** 3,
  T: 1000 ** 4,
  P: 1000 ** 5,
  E: 1000 ** 6
};

export function parseBytes(input: string): number | null {
  const s = input.trim();
  if (!s || s.startsWith('-')) return null;
  const match = /^(\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)([a-zA-Z]*)$/.exec(s);
  if (!match) return null;
  const numPart = match[1];
  const suffix = match[2] ?? '';
  const multiplier = BYTE_SUFFIXES[suffix];
  if (!numPart || multiplier === undefined) return null;
  const base = Number(numPart);
  if (!Number.isFinite(base) || base < 0) return null;
  const bytes = Math.round(base * multiplier);
  return Number.isFinite(bytes) ? bytes : null;
}

export function formatByteSize(bytes: number): string {
  const units = [
    { label: 'TiB', size: 1024 ** 4 },
    { label: 'GiB', size: 1024 ** 3 },
    { label: 'MiB', size: 1024 ** 2 },
    { label: 'KiB', size: 1024 }
  ];
  for (const unit of units) {
    if (bytes >= unit.size) {
      const val = bytes / unit.size;
      const formatted = Number.isInteger(val) ? String(val) : val.toFixed(1).replace(/\.0$/, '');
      return `${formatted} ${unit.label}`;
    }
  }
  return `${bytes} B`;
}

export function formatStorageQuantity(raw: string): string {
  const bytes = parseBytes(raw);
  return bytes !== null ? formatByteSize(bytes) : raw;
}

export function resourcesText(t: CatalogTemplateDto): string {
  const r = t.spec.resources;
  return [
    formatCpuQuantity(r.limits.cpu),
    formatStorageQuantity(r.limits.memory),
    r.gpu ? `${r.gpu.count} GPU` : null
  ]
    .filter(Boolean)
    .join(', ');
}

/** "52 min left" until the idle shutdown, or null. */
export function idleLeft(ws: WorkspaceDto, now = Date.now()): string | null {
  if (ws.spec.desiredState !== 'Running' || ws.status.activeConnections || ws.status.phase !== 'Ready' || !ws.status.idleShutdownAt) return null;
  const mins = Math.ceil((Date.parse(ws.status.idleShutdownAt) - now) / 60_000);
  if (!Number.isFinite(mins) || mins <= 0) return null;
  return mins < 60 ? `${mins} min left` : `${Math.floor(mins / 60)} h ${mins % 60} min left`;
}

const PHASE: Record<WorkspacePhase, string> = {
  Pending: 'Getting ready',
  PullingImage: 'Getting ready',
  Starting: 'Starting up',
  Ready: 'Running',
  Stopping: 'Stopping',
  Stopped: 'Stopped',
  Failed: 'Failed'
};
export function phaseLabel(phase: WorkspacePhase): string {
  return PHASE[phase] ?? phase;
}

/** What a share allows, in words. */
export function shareText(role: ShareRole): string {
  return role === 'Viewer' ? 'Watch' : 'Watch and control';
}

const logoCache = new Map<string, BrandIcon | null>();
/** Brand logo for a template from the kit's icon pack: its own `simple-icons:` icon, else by name, or null. */
export function templateLogo(t: { name: string; displayName: string; icon?: string } | undefined): BrandIcon | null {
  if (!t) return null;
  const key = `${t.name} ${t.icon ?? ''}`;
  if (!logoCache.has(key)) {
    const own = t.icon?.startsWith('simple-icons:') ? brandIcon(t.icon.slice('simple-icons:'.length)) : null;
    logoCache.set(key, own ?? matchBrandIcon({ name: t.displayName, slug: t.name }));
  }
  return logoCache.get(key) ?? null;
}

/** "2 h 14 min" since an ISO time, or ''. */
export function since(iso: string | undefined, now = Date.now()): string {
  if (!iso) return '';
  const m = Math.max(0, Math.round((now - Date.parse(iso)) / 60_000));
  if (!Number.isFinite(m)) return '';
  return m < 60 ? `${m} min` : `${Math.floor(m / 60)} h ${m % 60} min`;
}

/**
 * Why a session did not start, for the person who wants to use it: what they can do, nothing about the
 * machinery. Whoever runs the server finds the raw reason in `failDetail`.
 */
export function failText(ws: WorkspaceDto): string {
  const c = failure(ws);
  const raw = `${c?.reason} ${c?.message}`;
  if (/Insufficient|FailedScheduling|Unschedulable/i.test(raw)) return 'There was no room for it. Try again in a few minutes, or close something you no longer need.';
  if (c?.reason === 'StartupTimeout') return 'It took too long to start. Try again.';
  return 'It could not start. Try again, or tell whoever runs this server.';
}

/** The reason in the words of the system, for people who manage sessions. */
export function failDetail(ws: WorkspaceDto): string {
  return failure(ws)?.message ?? '';
}

function failure(ws: WorkspaceDto) {
  return ws.status.conditions.find((x) => x.status === 'False');
}

/** The step a failed start got stuck in: 0 getting ready, 1 starting up. */
export function failedStep(ws: WorkspaceDto): number {
  const c = failure(ws);
  return /FailedScheduling|Insufficient|Unschedulable|ErrImagePull|ImagePullBackOff|InvalidImageName/i.test(`${c?.reason} ${c?.message}`) ? 0 : 1;
}

/** "21:40", with the day when it is not today. */
export function clockTime(iso: string): string {
  const d = new Date(iso);
  const today = d.toDateString() === new Date().toDateString();
  return d.toLocaleString('en', { ...(today ? {} : { weekday: 'short', day: 'numeric', month: 'short' }), hour: '2-digit', minute: '2-digit', hour12: false });
}
