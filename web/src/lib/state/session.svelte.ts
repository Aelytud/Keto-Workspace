import { createSession } from '@aelytud/kronos-ui';
import { api } from '../api/client.js';
import { ketoApi } from '../api/keto.js';
import type { QuotaSummary } from '../types/keto.js';

/** The signed-in user (`/api/v1/auth/*`, shared by every Kronos app). */
export const session = createSession(api);

let quotaState = $state<QuotaSummary | null>(null);

export function canOpenAdmin(): boolean {
  return (
    session.isAdmin ||
    session.canAny(
      'workspaces.manage',
      'templates.read',
      'templates.manage',
      'quotas.read',
      'quotas.manage',
      'network_policies.read',
      'network_policies.manage',
      'capacity.read',
      'rbac.read',
      'rbac.manage'
    )
  );
}

export function canReadTemplates(): boolean {
  return session.isAdmin || session.canAny('templates.read', 'templates.manage', 'workspaces.manage');
}

export function canReadWorkspaces(): boolean {
  return session.isAdmin || session.canAny('workspaces.read', 'workspaces.manage');
}

export function canReadQuota(): boolean {
  return session.isAdmin || session.canAny('workspaces.read', 'workspaces.manage', 'quotas.read');
}

export function canLaunchWorkspaces(): boolean {
  return session.isAdmin || session.canAny('workspaces.launch', 'workspaces.manage');
}

/** The current user's effective quota and usage (`GET /api/v1/quota`). */
export function getQuota(): QuotaSummary | null {
  return quotaState;
}

export async function refreshQuota(): Promise<QuotaSummary | null> {
  if (!canReadQuota()) {
    quotaState = null;
    return null;
  }
  try {
    quotaState = (await ketoApi.getQuota()).quota;
  } catch {
    // Non-critical: the UI just hides the quota indicators.
  }
  return quotaState;
}
