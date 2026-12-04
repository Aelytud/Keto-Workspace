import { ketoApi } from '../api/keto.js';
import type { MeResponse } from '../types/keto.js';

let meState = $state<MeResponse | null>(null);
let authErrorState = $state(false);

export function getMeState(): MeResponse | null {
  return meState;
}

export function setMeState(next: MeResponse | null): void {
  meState = next;
  if (next) authErrorState = false;
}

export function getAuthError(): boolean {
  return authErrorState;
}

export async function refreshMe(): Promise<MeResponse | null> {
  try {
    const fresh = await ketoApi.getMe();
    meState = fresh;
    authErrorState = false;
    return fresh;
  } catch {
    authErrorState = true;
    return null;
  }
}
