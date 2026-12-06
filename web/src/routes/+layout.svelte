<script lang="ts">
  import '../app.css';
  import type { Snippet } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import {
    Button,
    KronosShell,
    Status,
    ToastViewport,
    UserRow,
    getKronosTheme,
    type AelytudAppEntry,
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

  const apps: AelytudAppEntry[] = [
    { id: 'autoland', name: 'Autoland', href: '#autoland', icon: 'home', description: 'Portal' },
    { id: 'keto', name: 'Keto', href: '/', icon: 'terminal', description: 'Workspaces' },
    { id: 'halcyon', name: 'Halcyon', href: '#halcyon', icon: 'server', description: 'Game panel' },
    { id: 'homemanager', name: 'Homemanager', href: '#homemanager', icon: 'activity', description: 'Smart home' }
  ];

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
    if (session.isAdmin) {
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
      },
      {
        title: 'Preferences',
        items: [
          {
            label: 'Appearance',
            href: '/appearance',
            active: currentPath === '/appearance',
            shortcut: 'g t'
          }
        ]
      }
    ];
  });

  const commandGroups = $derived.by<CommandGroup[]>(() => {
    const nav = [
      { label: 'Catalog', shortcut: 'g c', onRun: () => void goto('/') },
      { label: 'My workspaces', shortcut: 'g w', onRun: () => void goto('/workspaces') },
      { label: 'Appearance', shortcut: 'g t', onRun: () => void goto('/appearance') }
    ];
    if (session.isAdmin) {
      nav.push({ label: 'Admin console', shortcut: 'g a', onRun: () => void goto('/admin') });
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
    if (session.isAdmin) {
      segs.push({ text: '3:admin', active: currentPath === '/admin', href: '/admin' });
    }
    segs.push({ text: '4:appearance', active: currentPath === '/appearance', href: '/appearance' });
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
    {apps}
    {navGroups}
    {commandGroups}
    principal={session.shellPrincipal}
    settingsHref="/appearance"
    {statusLeft}
    {statusRight}
  >
    {#snippet sidebarFooter()}
      {#if session.user}
        <div class="user-box">
          <UserRow
            name={session.name}
            email={session.user.email ?? undefined}
            onclick={() => void goto('/appearance')}
          />
          <div class="user-meta">
            {#if session.isAdmin}
              <Status tone="info" quiet>Admin</Status>
            {/if}
            {#if session.user.method !== 'dev'}
              <Button size="sm" variant="ghost" onclick={() => void session.logout()}>Sign out</Button>
            {/if}
          </div>
        </div>
      {/if}
    {/snippet}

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

  .user-box {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .user-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 10px;
  }
</style>
