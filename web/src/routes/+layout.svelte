<script lang="ts">
  import '../app.css';
  import type { Snippet } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import {
    Callout,
    KronosShell,
    ToastViewport,
    getKronosTheme,
    type CommandGroup,
    type NavGroupDef,
    type StatusLineSegment
  } from '@aelytud/kronos-ui';
  import { getQuota, refreshQuota, session } from '$lib/state/session.svelte.js';

  interface Props {
    children: Snippet;
  }

  let { children }: Props = $props();

  const currentPath = $derived(page.url.pathname);
  const onLogin = $derived(currentPath.startsWith('/login'));

  // Anonymous users are redirected to /login by the API client (401 handler).
  $effect(() => {
    if (onLogin) return;
    void session.load().then((user) => {
      if (user) void refreshQuota();
    });
  });

  const quota = $derived(getQuota());
  const isStreamView = $derived(currentPath.startsWith('/workspace/'));
  const activeTheme = $derived(getKronosTheme());

  const canOpenAdmin = $derived(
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

  const hasNoPermissions = $derived(
    Boolean(
      session.user &&
        !session.isAdmin &&
        (session.user.permissions?.length ?? 0) === 0
    )
  );

  const ketoGroups = $derived(
    (session.user?.groups ?? []).filter((g) => g.startsWith('grp-keto-'))
  );

  const navGroups = $derived.by<NavGroupDef[]>(() => {
    const workspaceItems = [
      { label: 'Catalog', href: '/', active: currentPath === '/', shortcut: 'g c' },
      {
        label: 'My workspaces',
        href: '/workspaces',
        active: currentPath === '/workspaces',
        shortcut: 'g w',
        count: quota?.usage.concurrentWorkspaces
      }
    ];
    if (canOpenAdmin) {
      workspaceItems.push({
        label: 'Admin console',
        href: '/admin',
        active: currentPath === '/admin',
        shortcut: 'g a',
        count: undefined
      });
    }

    return [
      {
        items: [
          {
            label: 'Search',
            shortcut: 'mod+k',
            onClick: () => window.dispatchEvent(new Event('kronos:command'))
          }
        ]
      },
      {
        title: 'Workspaces',
        items: workspaceItems
      }
    ];
  });

  const commandGroups = $derived.by<CommandGroup[]>(() => {
    const nav = [
      { label: 'Catalog', shortcut: 'g c', onRun: () => void goto('/') },
      { label: 'My workspaces', shortcut: 'g w', onRun: () => void goto('/workspaces') }
    ];
    if (canOpenAdmin) {
      nav.push({ label: 'Admin console', shortcut: 'g a', onRun: () => void goto('/admin') });
    }
    if (session.canViewAccess) {
      nav.push({
        label: 'Access & permissions',
        shortcut: 'g p',
        onRun: () => void goto('/admin?tab=access')
      });
    }
    const groups: CommandGroup[] = [{ title: 'Go to', items: nav }];
    if (session.user && session.user.method !== 'dev') {
      groups.push({
        title: 'Session',
        items: [{ label: 'Sign out', onRun: () => void session.logout() }]
      });
    }
    return groups;
  });

  const statusLeft = $derived.by<StatusLineSegment[]>(() => {
    const segs: StatusLineSegment[] = [
      { text: '1:catalog', active: currentPath === '/', href: '/' },
      { text: '2:workspaces', active: currentPath === '/workspaces', href: '/workspaces' }
    ];
    if (canOpenAdmin) {
      segs.push({ text: '3:admin', active: currentPath === '/admin', href: '/admin' });
    }
    return segs;
  });

  const statusRight = $derived.by<StatusLineSegment[]>(() => {
    const segs: StatusLineSegment[] = [];
    if (quota?.effective?.limits.maxConcurrentWorkspaces !== undefined) {
      segs.push({
        text: `sessions ${quota.usage.concurrentWorkspaces}/${quota.effective.limits.maxConcurrentWorkspaces}`
      });
    }
    if (session.user) {
      segs.push({ text: session.user.method });
    }
    segs.push({ text: activeTheme });
    return segs;
  });
</script>

{#if onLogin}
  {@render children()}
{:else if isStreamView}
  <div class="stream-viewport">
    {@render children()}
    <ToastViewport />
  </div>
{:else}
  <KronosShell
    appId="keto"
    appName="keto"
    appSub="workspaces"
    showRail={false}
    {navGroups}
    {commandGroups}
    principal={session.shellPrincipal}
    accessHref={session.canViewAccess ? '/admin?tab=access' : undefined}
    onSignOut={() => void session.logout()}
    {statusLeft}
    {statusRight}
  >
    {#if hasNoPermissions}
      <div class="no-perm-banner">
        <Callout tone="warning" word="No permissions">
          Your account currently has no workspace permissions assigned.
          {#if ketoGroups.length > 0}
            Your Authentik groups (<span class="u-mono">{ketoGroups.join(', ')}</span>) have been discovered — ask an administrator in
            <span class="u-mono">Access & Permissions</span> to grant permissions.
          {:else}
            Ask an administrator to add your user to a <span class="u-mono">grp-keto-*</span> group in Authentik.
          {/if}
        </Callout>
      </div>
    {/if}

    {@render children()}
  </KronosShell>
{/if}

<style>
  .stream-viewport {
    height: 100vh;
    width: 100vw;
    overflow: hidden;
    position: relative;
    background: var(--bg-000);
    color: var(--ink);
  }

  .no-perm-banner {
    padding: var(--space-3) var(--space-6) 0;
  }
</style>
