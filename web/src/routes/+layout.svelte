<script lang="ts">
  import { installKeyNav } from '@aelytud/kronos-ui';
  import '../app.css';
  import type { Snippet } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import {
    Callout,
    KronosShell,
    ToastViewport,
    DataSourceBanner,
    getKronosTheme,
    type CommandGroup,
    type NavGroupDef,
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
  // The start page brings its own slim frame; the shell is for the technical views.
  const isLauncher = $derived(currentPath === '/');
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
    const groups: NavGroupDef[] = [
      {
        items: [
          { label: 'Back to launcher', icon: 'arrow-left', href: '/', active: false, shortcut: 'g c' }
        ]
      }
    ];
    if (canOpenAdmin) {
      groups.push({
        title: 'Admin',
        items: [{ label: 'Admin', icon: 'settings', href: '/admin', active: currentPath === '/admin', shortcut: 'g a' }]
      });
    }
    return groups;
  });

  const commandGroups = $derived.by<CommandGroup[]>(() => {
    const nav = [
      { label: 'Launcher', shortcut: 'g c', onRun: () => void goto('/') }
    ];
    if (canOpenAdmin) {
      nav.push({ label: 'Admin', shortcut: 'g a', onRun: () => void goto('/admin') });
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



  // Arrows or WASD move, E or Enter presses, Q closes or goes back.
  $effect(() => installKeyNav({ onQuit: () => { if (location.pathname !== '/') void goto('/'); } }));
</script>

<DataSourceBanner />

{#if onLogin}
  {@render children()}
{:else if isLauncher}
  {@render children()}
  <ToastViewport />
{:else if isStreamView}
  <div class="stream-viewport">
    {@render children()}
    <ToastViewport />
  </div>
{:else}
  <KronosShell
    appId="keto"
    appName="Keto"
    appSub="Workspaces"
    showRail={false}
    {navGroups}
    {commandGroups}
    principal={session.shellPrincipal}
    accessHref={session.canViewAccess ? '/admin?tab=access' : undefined}
    onSignOut={() => void session.logout()}
  >
    {#snippet logo()}<img src="/logo.svg" alt="" width="24" height="24" />{/snippet}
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
