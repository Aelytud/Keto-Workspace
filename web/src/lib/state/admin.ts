import type { NavGroupDef } from '@aelytud/kronos-ui';
import { session } from './session.svelte.js';

type AdminTab = 'sessions' | 'capacity' | 'templates' | 'quotas' | 'network-policies' | 'access';

export function adminSections() {
  const items: { value: AdminTab; label: string; icon: NavGroupDef['items'][number]['icon'] }[] = [];
  if (session.isAdmin || session.can('workspaces.manage')) {
    items.push({ icon: 'monitor', value: 'sessions', label: 'Live sessions' });
  }
  if (session.isAdmin || session.can('capacity.read')) {
    items.push({ icon: 'cpu', value: 'capacity', label: 'Nodes & GPU' });
  }
  if (session.isAdmin || session.canAny('templates.read', 'templates.manage')) {
    items.push({ icon: 'box', value: 'templates', label: 'Templates' });
  }
  if (session.isAdmin || session.canAny('quotas.read', 'quotas.manage')) {
    items.push({ icon: 'settings', value: 'quotas', label: 'Quotas' });
  }
  if (session.isAdmin || session.canAny('network_policies.read', 'network_policies.manage')) {
    items.push({ icon: 'server', value: 'network-policies', label: 'Network policies' });
  }
  if (session.canViewAccess) {
    items.push({ icon: 'shield', value: 'access', label: 'Access & Groups' });
  }
  return items;
}
