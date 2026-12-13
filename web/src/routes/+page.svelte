<script lang="ts">
  import { goto } from '$app/navigation';
  import {
    Button,
    Callout,
    Dropdown,
    Icon,
    KeyValue,
    errorMessage,
    getKronosTheme,
    pushToast,
    registerHotkey,
    toggleLightDark,
    type MenuItem
  } from '@aelytud/kronos-ui';
  import CrdEditorDialog from '$lib/components/CrdEditorDialog.svelte';
  import ShareModal from '$lib/components/ShareModal.svelte';
  import StreamPreview from '$lib/components/StreamPreview.svelte';
  import TemplateLogo from '$lib/components/TemplateLogo.svelte';
  import { ketoApi } from '$lib/api/keto.js';
  import { getQuota, refreshQuota, session } from '$lib/state/session.svelte.js';
  import type { CatalogTemplateDto, WorkspaceDto } from '$lib/types/keto.js';
  import { idleLeft, phaseLabel, resourcesText, sessionState, since } from '$lib/workspace.js';

  /*
   * Keto's start page is one field. Type a name, press Enter, you are in. What is open comes
   * first; the column on the right tells you everything about the highlighted row. The technical
   * side (every session, templates, quotas, capacity, access) is one place: Admin. Who may add
   * templates gets "New machine" right here.
   */

  type Row = { kind: 'session'; ws: WorkspaceDto } | { kind: 'template'; t: CatalogTemplateDto };

  let templates = $state<CatalogTemplateDto[]>([]);
  let workspaces = $state<WorkspaceDto[]>([]);
  let loaded = $state(false);
  let loadError = $state<string | null>(null);
  let busy = $state<string | null>(null);
  let now = $state(Date.now());
  let q = $state('');
  let cursor = $state(0);
  let input = $state<HTMLInputElement | null>(null);
  let listEl = $state<HTMLElement | null>(null);

  const quota = $derived(getQuota());
  const limits = $derived(quota?.effective?.limits);
  const atLimit = $derived(Boolean(limits?.maxConcurrentWorkspaces && quota && quota.usage.concurrentWorkspaces >= limits.maxConcurrentWorkspaces));
  const canLaunch = $derived(session.isAdmin || session.can('workspaces.launch'));
  const canOpenAdmin = $derived(session.isAdmin || session.canAny('workspaces.manage', 'templates.read', 'templates.manage', 'quotas.read', 'quotas.manage', 'capacity.read', 'rbac.read', 'rbac.manage'));
  const noPermissions = $derived(Boolean(session.user && !session.isAdmin && (session.user.permissions?.length ?? 0) === 0));

  async function load(): Promise<void> {
    try {
      const [t, w] = await Promise.all([ketoApi.getTemplates(), ketoApi.getWorkspaces(), refreshQuota()]);
      templates = t.slice().sort((a, b) => a.spec.sortOrder - b.spec.sortOrder);
      workspaces = w;
      loadError = null;
    } catch (err) {
      loadError = errorMessage(err);
    } finally {
      loaded = true;
      now = Date.now();
    }
  }

  $effect(() => {
    void load();
    let t: ReturnType<typeof setTimeout>;
    const tick = () => {
      const changing = workspaces.some((w) => !['Ready', 'Stopped', 'Failed'].includes(w.status.phase));
      t = setTimeout(() => void load().then(tick), changing ? 1500 : 10_000);
    };
    tick();
    return () => clearTimeout(t);
  });

  // --- Results ---------------------------------------------------------------------------------
  const live = $derived(workspaces.filter((w) => w.spec.desiredState === 'Running' || w.status.phase === 'Stopping' || w.status.phase === 'Failed'));
  const liveOf = (t: CatalogTemplateDto) => live.find((w) => w.spec.templateRef === t.name);
  const kept = (t: CatalogTemplateDto) => workspaces.find((w) => w.spec.templateRef === t.name && w.status.phase === 'Stopped' && !w.spec.ephemeral);

  const rows = $derived.by<Row[]>(() => {
    const s = q.trim().toLowerCase();
    const hit = (...xs: (string | undefined)[]) => !s || xs.some((x) => x?.toLowerCase().includes(s));
    const sessions: Row[] = live.filter((w) => hit(w.template?.displayName, w.name, w.spec.templateRef)).map((ws) => ({ kind: 'session', ws }));
    const starts: Row[] = templates
      .filter((t) => !liveOf(t) && hit(t.spec.displayName, t.name, t.spec.category, t.spec.description, ...t.spec.tags))
      .sort((a, b) => (s ? Number(!a.spec.displayName.toLowerCase().startsWith(s)) - Number(!b.spec.displayName.toLowerCase().startsWith(s)) : 0))
      .map((t) => ({ kind: 'template', t }));
    return [...sessions, ...starts];
  });
  const current = $derived(rows[Math.min(cursor, rows.length - 1)]);

  $effect(() => {
    void q;
    cursor = 0;
  });
  $effect(() => {
    const el = input;
    const t = setTimeout(() => el?.focus(), 30);
    return () => clearTimeout(t);
  });
  $effect(() => {
    void cursor;
    listEl?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
  });

  // --- Actions ---------------------------------------------------------------------------------
  async function start(t: CatalogTemplateDto): Promise<void> {
    const running = liveOf(t);
    if (running) return void goto(`/workspace/${encodeURIComponent(running.name)}`);
    busy = t.name;
    try {
      const ws = await ketoApi.launchWorkspace(t.name);
      await goto(`/workspace/${encodeURIComponent(ws.name)}`);
    } catch (err) {
      pushToast({ title: `Could not start ${t.spec.displayName}`, description: errorMessage(err), tone: 'danger' });
    } finally {
      busy = null;
    }
  }

  async function stop(ws: WorkspaceDto): Promise<void> {
    busy = ws.name;
    try {
      await ketoApi.stopWorkspace(ws.name);
      pushToast({ title: `Stopping ${ws.template?.displayName ?? ws.name}`, description: ws.spec.ephemeral ? 'Nothing from this session is kept.' : 'Your files are kept.', tone: 'info' });
      await load();
    } catch (err) {
      pushToast({ title: 'Could not stop it', description: errorMessage(err), tone: 'danger' });
    } finally {
      busy = null;
    }
  }

  async function extend(ws: WorkspaceDto): Promise<void> {
    try {
      await ketoApi.extendWorkspace(ws.name);
      pushToast({ title: 'One more hour', description: ws.template?.displayName, tone: 'success' });
      await load();
    } catch (err) {
      pushToast({ title: 'Could not extend', description: errorMessage(err), tone: 'danger' });
    }
  }

  function run(r: Row | undefined, alt = false): void {
    if (!r) return;
    if (r.kind === 'session') {
      if (alt) void stop(r.ws);
      else if (sessionState(r.ws.status.phase) !== 'error') void goto(`/workspace/${encodeURIComponent(r.ws.name)}`);
    } else if (canLaunch && r.t.availability.status !== 'NodeOffline') void start(r.t);
  }

  function key(e: KeyboardEvent): void {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      cursor = Math.min(rows.length - 1, cursor + 1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      cursor = Math.max(0, cursor - 1);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      run(current, e.shiftKey);
    } else if (e.key === 'Escape') {
      q = '';
    }
  }

  $effect(() => {
    const offs = [registerHotkey('/', () => input?.focus(), { label: 'Search', group: 'Navigation' })];
    return () => offs.forEach((off) => off());
  });

  // --- Header ----------------------------------------------------------------------------------
  const canCreateMachine = $derived(session.isAdmin || session.can('templates.manage'));
  const showAdmin = $derived(canOpenAdmin || session.canViewAccess);
  let createOpen = $state(false);
  let shareFor = $state<string | null>(null);
  let shareOpen = $state(false);
  const accountMenu = $derived<MenuItem[]>([
    { heading: session.user?.displayName ?? session.user?.username ?? 'Signed in' },
    ...(session.user && session.user.method !== 'dev' ? [{ label: 'Sign out', onSelect: () => void session.logout() }] : [])
  ]);
  const initials = $derived((session.user?.displayName ?? session.user?.username ?? '?').split(/\s+/).map((w) => w[0]).join('').slice(0, 2).toUpperCase());

  const usage = $derived(
    quota
      ? [
          `${quota.usage.concurrentWorkspaces} of ${limits?.maxConcurrentWorkspaces ?? '∞'} open`,
          limits?.maxTotalCpu ? `${(quota.usage.totalCpuMillicores / 1000).toFixed(0)} of ${limits.maxTotalCpu} vCPU` : null,
          limits?.maxTotalMemory ? `${(quota.usage.totalMemoryBytes / 1024 ** 3).toFixed(0)} of ${limits.maxTotalMemory.replace('Gi', '')} GB` : null
        ].filter(Boolean)
      : []
  );

  /** Near or at the session limit: the usage line turns amber, then red. */
  const usageTone = $derived.by(() => {
    const max = limits?.maxConcurrentWorkspaces;
    if (!quota || !max) return '';
    const r = quota.usage.concurrentWorkspaces / max;
    return r >= 1 ? 'is-full' : r >= 0.8 ? 'is-near' : '';
  });

  function fileText(t: CatalogTemplateDto): string {
    return t.spec.persistence.mode === 'persistent' ? `Kept between sessions, ${t.spec.persistence.size.replace('Gi', ' GB')}` : 'Thrown away when it stops';
  }
</script>

<svelte:head><title>Keto</title></svelte:head>

<div class="kx">
  <div class="kx-sheet">
    <header class="kx-top">
      <a class="kx-brand" href="/"><img src="/logo.svg" alt="" width="22" height="22" />Keto</a>
      <div class="kx-top-right">
        {#if usage.length}<span class="kx-usage {usageTone}">{usage[0]}</span>{/if}
        {#if canCreateMachine}
          <button type="button" class="kx-btn is-solid" onclick={() => (createOpen = true)}><Icon name="plus" size={14} />New machine</button>
        {/if}
        {#if showAdmin}
          <a class="kx-btn" href={canOpenAdmin ? '/admin' : '/admin?tab=access'}><Icon name="settings" size={14} />Admin</a>
        {/if}
        <button type="button" class="kx-icon" aria-label="Switch theme" onclick={() => toggleLightDark()}><Icon name={getKronosTheme() === 'light' ? 'moon' : 'sun'} size={16} /></button>
        <Dropdown items={accountMenu} align="end">
          {#snippet trigger({ toggle, open })}
            <button type="button" class="kx-avatar" aria-label="Account" aria-expanded={open} onclick={toggle}>{initials}</button>
          {/snippet}
        </Dropdown>
      </div>
    </header>

    <main class="kx-main">
      {#if noPermissions}
        <div class="kx-note"><Callout tone="warning" word="No access yet">Ask an administrator to add you to a <span class="u-mono">grp-keto-*</span> group.</Callout></div>
      {/if}

      <div class="kx-box">
        <div class="kx-left">
          <input
            bind:this={input}
            bind:value={q}
            class="kx-input"
            placeholder="Open something…"
            aria-label="Open a workspace"
            aria-controls="kx-results"
            autocomplete="off"
            spellcheck="false"
            onkeydown={key}
          />

          {#if loadError && !templates.length}
            <p class="kx-empty">Could not load workspaces: {loadError} <button type="button" class="u-link-btn" onclick={() => void load()}>Try again</button></p>
          {:else if !loaded}
            <p class="kx-empty">Loading…</p>
          {:else}
            <ul class="kx-list" id="kx-results" role="listbox" aria-label="Results" bind:this={listEl}>
              {#each rows as r, i (r.kind === 'session' ? r.ws.name : r.t.name)}
                {#if i === 0 || rows[i - 1]?.kind !== r.kind}
                  <li class="kx-sec" role="presentation">{r.kind === 'session' ? 'Open now' : q ? 'Start' : 'Start something'}</li>
                {/if}
                <li role="option" aria-selected={i === cursor}>
                  <button type="button" class="kx-row" class:is-on={i === cursor} tabindex="-1" onmousemove={() => (cursor = i)} onclick={() => run(r)}>
                    {#if r.kind === 'session'}
                      {@const st = sessionState(r.ws.status.phase)}
                      <TemplateLogo template={r.ws.template} size={18} box={32} radius={8} />
                      <span class="kx-name">{r.ws.template?.displayName ?? r.ws.name}</span>
                      <span class="kx-meta" class:is-bad={st === 'error'}>
                        {#if st === 'running'}{idleLeft(r.ws, now) ?? 'running'}{:else if st === 'error'}failed{:else}<span class="kx-spin" aria-hidden="true"></span>{phaseLabel(r.ws.status.phase)}…{/if}
                      </span>
                      <span class="kx-act">{st === 'error' ? 'Details →' : 'Switch to ↵'}</span>
                    {:else}
                      {@const off = r.t.availability.status === 'NodeOffline'}
                      <TemplateLogo template={{ name: r.t.name, displayName: r.t.spec.displayName }} size={18} box={32} radius={8} />
                      <span class="kx-name" class:is-off={off}>{r.t.spec.displayName}</span>
                      <span class="kx-meta">{off ? 'unavailable' : kept(r.t) ? 'your files are waiting' : r.t.spec.category}</span>
                      <span class="kx-act">{busy === r.t.name ? 'Starting…' : off ? '' : kept(r.t) ? 'Resume ↵' : 'Start ↵'}</span>
                    {/if}
                  </button>
                </li>
              {:else}
                <li class="kx-empty">Nothing called “{q}”.</li>
              {/each}
            </ul>
          {/if}
        </div>

        <aside class="kx-detail" aria-live="polite">
          {#if current?.kind === 'session'}
            {@const ws = current.ws}
            {@const st = sessionState(ws.status.phase)}
            <div class="kx-preview">
              {#if st === 'running'}
                <StreamPreview src={ws.streamUrl} width={340} title={ws.template?.displayName ?? ws.name} />
              {:else}
                <div class="kx-preview-boot"><TemplateLogo template={ws.template} size={28} /><span>{st === 'error' ? 'Did not start' : `${phaseLabel(ws.status.phase)}…`}</span></div>
              {/if}
            </div>
            <h2>{ws.template?.displayName ?? ws.name}</h2>
            {#if st === 'error'}
              <p class="kx-bad">{ws.status.conditions.find((c) => c.status === 'False')?.message ?? 'The session failed. Stop it and start again.'}</p>
            {/if}
            <KeyValue
              items={[
                { label: 'Open for', value: since(ws.status.startedAt, now) || '—' },
                { label: 'Closes when idle', value: idleLeft(ws, now) ?? '—' },
                { label: 'Files', value: ws.spec.ephemeral ? 'Thrown away when it stops' : 'Kept' },
                { label: 'Watching', value: ws.status.activeConnections === 1 ? '1 viewer' : `${ws.status.activeConnections} viewers` },
                { label: 'Node', value: ws.status.nodeName ?? '—', mono: true }
              ]}
            />
            <div class="kx-actions">
              <Button variant="primary" size="sm" href="/workspace/{encodeURIComponent(ws.name)}" disabled={st !== 'running'}>Open</Button>
              <Button size="sm" disabled={st !== 'running'} onclick={() => void extend(ws)}>+1 hour</Button>
              <Button size="sm" variant="ghost" loading={busy === ws.name} onclick={() => void stop(ws)}>Stop</Button>
            </div>
            <div class="kx-links">
              <button type="button" class="kx-more" onclick={() => { shareFor = ws.name; shareOpen = true; }}>Share…</button>
              <a class="kx-more" href="/workspaces?ws={encodeURIComponent(ws.name)}">Files and details →</a>
            </div>
          {:else if current?.kind === 'template'}
            {@const t = current.t}
            <div class="kx-hero"><TemplateLogo template={{ name: t.name, displayName: t.spec.displayName }} size={36} box={64} radius={16} /></div>
            <h2>{t.spec.displayName}</h2>
            {#if t.spec.description}<p class="kx-desc">{t.spec.description}</p>{/if}
            {#if t.availability.status !== 'Available'}
              <p class="kx-bad">{t.availability.reason ?? t.availability.status}</p>
            {/if}
            <KeyValue
              items={[
                { label: 'Size', value: resourcesText(t) },
                { label: 'Files', value: fileText(t) },
                ...(t.spec.resources.gpu ? [{ label: 'Graphics', value: `${t.spec.resources.gpu.count}× ${t.spec.resources.gpu.resourceName.split('/').pop()}` }] : []),
                { label: 'Kind', value: t.spec.category },
                { label: 'Image', value: t.spec.container.image.split('/').pop() ?? t.spec.container.image, mono: true }
              ]}
            />
            <div class="kx-actions">
              <Button variant="primary" size="sm" loading={busy === t.name} disabled={!canLaunch || atLimit || t.availability.status === 'NodeOffline'} onclick={() => void start(t)}>{kept(t) ? 'Resume' : 'Start'}</Button>
            </div>
            {#if atLimit}<p class="kx-hint">You have {limits?.maxConcurrentWorkspaces} open, the most you may. Stop one first.</p>{/if}
          {/if}
        </aside>
      </div>
    </main>

    <footer class="kx-foot">
      <span><kbd>↑</kbd><kbd>↓</kbd> choose <kbd>↵</kbd> open <kbd>⇧</kbd><kbd>↵</kbd> stop <kbd>esc</kbd> clear</span>
      {#if usage.length > 1}<span class="kx-foot-q">{usage.slice(1).join(' · ')}</span>{/if}
    </footer>
  </div>
</div>

{#if canCreateMachine}
  <CrdEditorDialog bind:open={createOpen} kind="templates" entry={null} onsaved={() => void load()} />
{/if}
{#if shareFor}<ShareModal bind:open={shareOpen} workspaceId={shareFor} />{/if}

<style>
  .kx { position: fixed; inset: 0; padding: 6px; background: color-mix(in srgb, var(--bg-000) 72%, black); }
  :global([data-theme='light']) .kx { background: color-mix(in srgb, var(--bg-000) 94%, var(--ink)); }
  .kx-sheet { display: flex; flex-direction: column; height: 100%; border-radius: 12px; background: var(--bg-000); box-shadow: 0 0 0 1px var(--line-strong); overflow: hidden; }
  .kx-top { display: flex; align-items: center; justify-content: space-between; height: 52px; flex: none; padding: 0 14px 0 18px; }
  .kx-brand { display: inline-flex; align-items: center; gap: 10px; color: var(--ink); font-size: 14px; font-weight: 600; text-decoration: none; }
  .kx-brand img { border-radius: 6px; }
  .kx-top-right { display: flex; align-items: center; gap: 6px; }
  .kx-usage { margin-right: 6px; font-size: 12px; color: var(--ink-muted); font-variant-numeric: tabular-nums; }
  .kx-usage.is-near { color: var(--warning); }
  .kx-usage.is-full { color: var(--danger); }
  .kx-btn { display: inline-flex; align-items: center; gap: 4px; height: 30px; padding: 0 8px 0 10px; border: 0; border-radius: var(--radius-md); background: none; color: var(--ink); font: inherit; font-size: 13px; cursor: pointer; }
  .kx-btn { text-decoration: none; gap: 6px; padding: 0 10px; }
  .kx-btn.is-solid { background: var(--ink); color: var(--bg-000); }
  .kx-btn.is-solid:hover { background: color-mix(in srgb, var(--ink) 85%, var(--bg-000)); }
  .kx-btn:hover, .kx-icon:hover { background: var(--bg-100); }
  .kx-links { display: flex; flex-wrap: wrap; gap: 4px 16px; }
  .kx-icon { display: grid; place-items: center; width: 30px; height: 30px; border: 0; border-radius: var(--radius-md); background: none; color: var(--ink-muted); cursor: pointer; }
  .kx-avatar { display: grid; place-items: center; width: 30px; height: 30px; border: 0; border-radius: 50%; background: var(--bg-200); box-shadow: inset 0 0 0 1px var(--line-strong); color: var(--ink); font: inherit; font-size: 12px; font-weight: 600; cursor: pointer; }
  .kx-btn:focus-visible, .kx-icon:focus-visible, .kx-avatar:focus-visible, .kx-brand:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }

  .kx-main { flex: 1; min-height: 0; overflow: auto; padding: 9vh 24px 24px; }
  .kx-note { max-width: 980px; margin: 0 auto 24px; }
  .kx-box { display: grid; grid-template-columns: minmax(0, 1fr) 340px; gap: 48px; max-width: 980px; margin: 0 auto; }

  .kx-input { width: 100%; height: 56px; padding: 0 4px; border: 0; border-bottom: 1px solid var(--line-strong); background: none; color: var(--ink); font: inherit; font-size: 24px; letter-spacing: -0.01em; }
  .kx-input:focus { outline: none; border-bottom-color: var(--ink); }
  .kx-input::placeholder { color: var(--ink-subtle); }
  .kx-list { list-style: none; margin: 12px 0 0; padding: 0; }
  .kx-sec { padding: 14px 8px 6px; font-size: 12px; color: var(--ink-muted); }
  .kx-row { display: flex; align-items: center; gap: 12px; width: 100%; height: 46px; padding: 0 10px 0 7px; border: 0; border-radius: 10px; background: none; color: var(--ink); font: inherit; text-align: left; cursor: pointer; }
  .kx-row.is-on { background: var(--bg-100); }
  .kx-name { font-size: 15px; font-weight: 500; white-space: nowrap; }
  .kx-name.is-off { color: var(--ink-muted); }
  .kx-meta { display: inline-flex; align-items: center; gap: 6px; flex: 1; min-width: 0; color: var(--ink-muted); font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .kx-meta.is-bad { color: var(--danger); }
  .kx-act { font-size: 12px; color: var(--ink-muted); white-space: nowrap; visibility: hidden; }
  .kx-row.is-on .kx-act { visibility: visible; }
  .kx-spin { width: 10px; height: 10px; border-radius: 50%; border: 1.5px solid var(--line-strong); border-top-color: var(--ink); animation: kxspin 800ms linear infinite; }
  @keyframes kxspin { to { transform: rotate(360deg); } }
  .kx-empty { padding: 24px 8px; color: var(--ink-muted); font-size: 14px; }

  .kx-detail { position: sticky; top: 0; align-self: start; display: flex; flex-direction: column; gap: 14px; padding-top: 72px; }
  .kx-detail h2 { margin: 0; font-size: 18px; font-weight: 600; letter-spacing: -0.01em; }
  .kx-preview :global(.pv), .kx-preview-boot { border-radius: 8px; box-shadow: 0 0 0 1px var(--line-strong); }
  .kx-preview-boot { display: grid; place-items: center; align-content: center; gap: 10px; width: 340px; height: 191px; background: var(--bg-100); color: var(--ink-muted); font-size: 13px; }
  .kx-hero { display: flex; }
  .kx-desc { margin: -6px 0 0; color: var(--ink-muted); font-size: 14px; }
  .kx-bad { margin: 0; color: var(--danger); font-size: 13px; }
  .kx-hint { margin: 0; color: var(--ink-muted); font-size: 12px; }
  .kx-actions { display: flex; gap: 6px; }
  .kx-more { padding: 0; border: 0; background: none; font: inherit; font-size: 12px; color: var(--ink-muted); text-decoration: none; cursor: pointer; }
  .kx-more:hover { color: var(--ink); }
  .kx-more:hover { color: var(--ink); text-decoration: underline; }

  .kx-foot { display: flex; justify-content: space-between; gap: 16px; padding: 10px 18px; font-size: 12px; color: var(--ink-subtle); }
  .kx-foot kbd { min-width: 18px; margin-right: 2px; padding: 1px 5px; border-radius: 4px; background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line-strong); font: inherit; font-size: 11px; text-align: center; }
  .kx-foot-q { font-variant-numeric: tabular-nums; }

  @media (max-width: 900px) {
    .kx-box { grid-template-columns: 1fr; }
    .kx-detail { position: static; padding-top: 0; }
  }
</style>
