<script lang="ts">
  import {
    Callout,
    KronosShell,
    ToastViewport,
    initKronosTheme,
    keyboardActions, installKeyNav,
    kronosApps,
    pageTransition,
    type CommandGroup,
    type NavGroupDef
  } from '@aelytud/kronos-ui';
  import { env as publicEnv } from '$env/dynamic/public';
  import '../app.css';
  import { untrack, type Snippet } from 'svelte';
  import { goto, onNavigate } from '$app/navigation';
  import { page } from '$app/state';
  import { notifications, refreshWorkspaces } from '$lib/state/notifications.svelte.js';
  import {
    canOpenAdmin as canOpenAdminSession,
    canReadQuota,
    canReadWorkspaces,
    refreshQuota,
    session
  } from '$lib/state/session.svelte.js';

  const kronosAppList = kronosApps(publicEnv.PUBLIC_KRONOS_APPS);

  interface Props {
    children: Snippet;
  }

  let { children }: Props = $props();

  const currentPath = $derived(page.url.pathname);
  const onLogin = $derived(currentPath.startsWith('/login'));

  $effect(() => {
    initKronosTheme();
  });

  // Anonymous users are redirected to /login by the API client (401 handler).
  $effect(() => {
    if (onLogin) return;
    // +layout.ts normally resolves the session before this component mounts.
    const user = untrack(() => session.user);
    void (user ? Promise.resolve(user) : session.load()).then((user) => {
      if (!user) return;
      // The launcher already loads quota and workspaces together.
      if (!isLauncher && canReadQuota()) {
        void refreshQuota();
      }
      if (canReadWorkspaces() && !isLauncher) {
        void refreshWorkspaces();
      }
    });
  });

  const isStreamView = $derived(currentPath.startsWith('/workspace/'));
  // The start page brings its own slim frame; the shell is for the technical views.
  const isLauncher = $derived(currentPath === '/');

  const canOpenAdmin = $derived(canOpenAdminSession());
  const canManageTokens = $derived(session.isAdmin || session.can('tokens.manage'));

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
    if (canManageTokens) {
      groups.push({
        title: 'Automation',
        items: [{ label: 'API tokens', icon: 'key', href: '/tokens', active: currentPath === '/tokens', shortcut: 'g t' }]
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
    if (canManageTokens) {
      nav.push({ label: 'API tokens', shortcut: 'g t', onRun: () => void goto('/tokens') });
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

  // Arrows or W A S D move, E or Enter presses, Q closes or goes back.
  $effect(() => keyboardActions([
    ['C', 'Session controls'],
    ['F', 'Find workspace / fullscreen in session controls'],
    ['Y', 'Extend session'],
    ['R', 'Retry failed workspace']
  ]));
  $effect(() => installKeyNav({ wasd: true, when: () => !document.activeElement?.closest('iframe, [data-nav=off], .xterm, .cm-editor'), onQuit: () => { if (location.pathname !== '/') void goto('/'); } }));

  // Pages rise in softly instead of popping (kit motion helper).
  onNavigate(pageTransition);
</script>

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
    apps={kronosAppList}
    notifications={notifications.items}
    onNotificationsRead={(ids) => notifications.read(ids)}
    onNotificationsUnread={(id) => notifications.unread(id)}
    onNotificationsDismiss={(ids) => notifications.dismiss(ids)}
    appName="Keto Workspace"
    brandLinks={[
      { label: 'My workspaces', icon: 'monitor', href: '/workspaces' },
      { label: 'Add a machine', icon: 'plus', href: '/machines/new' },
      { label: 'API tokens', icon: 'key', href: '/tokens' }
    ]}
    showRail={false}
    {navGroups}
    {commandGroups}
    principal={session.shellPrincipal}
    accessHref={session.canViewAccess ? '/admin?tab=access' : undefined}
    onSignOut={() => void session.logout()}
  >
    {#snippet logo()}<img src="/logo.svg" alt="" width="32" height="32" />{/snippet}
    {#if hasNoPermissions}
      <div class="no-perm-banner">
        <Callout tone="warning" word="No permissions">
          Your account currently has no workspace permissions assigned.
          {#if ketoGroups.length > 0}
            Your Authentik groups (<span class="u-mono">{ketoGroups.join(', ')}</span>) have been discovered. Ask an administrator in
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
