import { createSession } from '@aelytud/kronos-ui';
import { api } from '../api/client.js';
import { ketoApi } from '../api/keto.js';
import type { QuotaSummary } from '../types/keto.js';

/** The signed-in user (`/api/v1/auth/*`, shared by every Kronos app). */
export const session = createSession(api);

let quotaState = $state<QuotaSummary | null>(null);

/** The current user's effective quota and usage (`GET /api/v1/quota`). */
export function getQuota(): QuotaSummary | null {
  return quotaState;
}

export async function refreshQuota(): Promise<QuotaSummary | null> {
  try {
    quotaState = (await ketoApi.getQuota()).quota;
  } catch {
    // Non-critical: the UI just hides the quota indicators.
  }
  return quotaState;
}
