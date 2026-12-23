import type { NavGroupDef } from '@aelytud/kronos-ui';
import { canReadWorkspaces, session } from './session.svelte.js';

export interface NavEntry {
  id: string;
  label: string;
  href: string;
  icon: NavGroupDef['items'][number]['icon'];
  shortcut?: string;
}

export function canAccessNodes(): boolean {
  return session.isAdmin || session.can('capacity.read');
}

export function canAccessTemplates(): boolean {
  return session.isAdmin || session.canAny('templates.read', 'templates.manage');
}

export function canAccessQuotas(): boolean {
  return session.isAdmin || session.canAny('quotas.read', 'quotas.manage');
}

export function canAccessNetworkPolicies(): boolean {
  return session.isAdmin || session.canAny('network_policies.read', 'network_policies.manage');
}

export function canAccessSettings(): boolean {
  return canAccessQuotas() || canAccessNetworkPolicies();
}

export function canAccessLiveSessions(): boolean {
  return session.isAdmin || session.can('workspaces.manage');
}

export function canAccessTokens(): boolean {
  return session.isAdmin || session.can('tokens.manage');
}

export function canAccessTemplatePolicy(): boolean {
  return session.canViewAccess || session.can('templates.manage');
}

export function defaultAdminHref(): string {
  if (canAccessLiveSessions()) return '/admin';
  if (canAccessNodes()) return '/nodes';
  if (canAccessTemplates()) return '/templates';
  if (canAccessTemplatePolicy()) return '/access';
  if (canAccessSettings()) return '/settings';
  if (canAccessTokens()) return '/tokens';
  return '/workspaces';
}

export function legacyAdminRedirect(tab: string | null): string | null {
  switch (tab) {
    case 'capacity':
      return '/nodes';
    case 'templates':
      return '/templates';
    case 'quotas':
      return '/settings?tab=quotas';
    case 'network':
    case 'network-policies':
      return '/settings?tab=network-policies';
    case 'access':
      return '/access';
    default:
      return null;
  }
}

export function buildNavGroups(currentPath: string): NavGroupDef[] {
  const workspaces: NavGroupDef['items'] = [
    { label: 'Launcher', icon: 'home', href: '/', active: false, shortcut: 'g c' }
  ];
  if (canReadWorkspaces()) {
    workspaces.push({
      label: 'My sessions',
      icon: 'layers',
      href: '/workspaces',
      active: currentPath === '/workspaces',
      shortcut: 'g w'
    });
  }
  if (canAccessLiveSessions()) {
    workspaces.push({
      label: 'Live sessions',
      icon: 'monitor',
      href: '/admin',
      active: currentPath === '/admin',
      shortcut: 'g a'
    });
  }

  const infrastructure: NavGroupDef['items'] = [];
  if (canAccessNodes()) {
    infrastructure.push({
      label: 'Nodes & GPU',
      icon: 'cpu',
      href: '/nodes',
      active: currentPath === '/nodes',
      shortcut: 'g n'
    });
  }
  if (canAccessTemplates()) {
    infrastructure.push({
      label: 'Templates',
      icon: 'box',
      href: '/templates',
      active: currentPath === '/templates',
      shortcut: 'g m'
    });
  }

  const system: NavGroupDef['items'] = [];
  if (canAccessTemplatePolicy()) {
    system.push({
      label: 'Access & groups',
      icon: 'shield',
      href: '/access',
      active: currentPath === '/access',
      shortcut: 'g p'
    });
  }
  if (canAccessTokens()) {
    system.push({
      label: 'API tokens',
      icon: 'key',
      href: '/tokens',
      active: currentPath === '/tokens',
      shortcut: 'g t'
    });
  }
  if (canAccessSettings()) {
    system.push({
      label: 'Settings',
      icon: 'settings',
      href: '/settings',
      active: currentPath === '/settings',
      shortcut: 'g s'
    });
  }

  const groups: NavGroupDef[] = [{ title: 'Workspaces', items: workspaces }];
  if (infrastructure.length > 0) {
    groups.push({ title: 'Infrastructure', items: infrastructure });
  }
  if (system.length > 0) {
    groups.push({ title: 'System', items: system });
  }
  return groups;
}
