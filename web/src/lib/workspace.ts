import { matchBrandIcon, type BrandIcon, type IconName, type RailIconName } from '@aelytud/kronos-ui';
import type { CatalogTemplateDto, WorkspaceDto, WorkspacePhase } from './types/keto.js';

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

/** Rough boot progress for the card while the pod comes up. */
export function bootProgress(phase: WorkspacePhase): number | undefined {
  return phase === 'Pending' ? 0.15 : phase === 'PullingImage' ? 0.45 : phase === 'Starting' ? 0.8 : undefined;
}

const ICONS = new Set(['terminal', 'globe', 'code', 'monitor', 'container', 'gamepad', 'box', 'image', 'file-text']);

export function templateIcon(icon: string | undefined, category: string): IconName | RailIconName {
  const raw = (icon ?? '').trim().toLowerCase();
  if (ICONS.has(raw)) return raw as IconName;
  const cat = category.toLowerCase();
  if (cat.includes('browser') || cat.includes('web')) return 'globe';
  if (cat.includes('dev') || cat.includes('code')) return 'code';
  if (cat.includes('gam')) return 'gamepad';
  if (cat.includes('desktop') || cat.includes('office')) return 'monitor';
  return 'box';
}

export function resourcesText(t: CatalogTemplateDto): string {
  const r = t.spec.resources;
  return [`${r.limits.cpu} vCPU`, r.limits.memory.replace('Gi', ' GB'), r.gpu ? `${r.gpu.count} GPU` : null].filter(Boolean).join(' · ');
}

/** "52 min left" until the idle shutdown, or null. */
export function idleLeft(ws: WorkspaceDto, now = Date.now()): string | null {
  if (!ws.status.idleShutdownAt) return null;
  const mins = Math.round((Date.parse(ws.status.idleShutdownAt) - now) / 60_000);
  if (!Number.isFinite(mins) || mins <= 0) return null;
  return mins < 60 ? `${mins} min left` : `${Math.floor(mins / 60)} h ${mins % 60} min left`;
}

export function phaseLabel(phase: WorkspacePhase): string {
  return phase === 'PullingImage' ? 'Downloading image' : phase === 'Ready' ? 'Running' : phase;
}

const logoCache = new Map<string, BrandIcon | null>();
/** Brand logo for a template (Firefox, VS Code …) from the kit's icon pack, or null. */
export function templateLogo(t: { name: string; displayName: string } | undefined): BrandIcon | null {
  if (!t) return null;
  if (!logoCache.has(t.name)) logoCache.set(t.name, matchBrandIcon({ name: t.displayName, slug: t.name }));
  return logoCache.get(t.name) ?? null;
}

/** "2 h 14 min" since an ISO time, or ''. */
export function since(iso: string | undefined, now = Date.now()): string {
  if (!iso) return '';
  const m = Math.max(0, Math.round((now - Date.parse(iso)) / 60_000));
  if (!Number.isFinite(m)) return '';
  return m < 60 ? `${m} min` : `${Math.floor(m / 60)} h ${m % 60} min`;
}
