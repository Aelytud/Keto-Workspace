<script lang="ts">
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import {
    ApiError,
    AsciiLayer,
    Button,
    Callout,
    Dropdown,
    Icon,
    KeyValue,
    SessionRow,
    errorMessage,
    getKronosTheme,
    pushToast,
    registerHotkey,
    toggleLightDark,
    type MenuItem
  } from '@aelytud/kronos-ui';
  import ShareModal from '$lib/components/ShareModal.svelte';
  import TemplateLogo, { kindIcon } from '$lib/components/TemplateLogo.svelte';
  import { ketoApi } from '$lib/api/keto.js';
  import { setWorkspaces } from '$lib/state/notifications.svelte.js';
  import {
    canLaunchWorkspaces,
    canOpenAdmin as canOpenAdminSession,
    canReadQuota,
    canReadTemplates,
    canReadWorkspaces,
    getQuota,
    refreshQuota,
    session
  } from '$lib/state/session.svelte.js';
  import type { CatalogTemplateDto, WorkspaceDto } from '$lib/types/keto.js';
  import {
    formatByteSize,
    formatCpuCores,
    formatStorageQuantity,
    idleLeft,
    parseBytes,
    parseCpuMillicores,
    phaseLabel,
    resourcesText,
    sessionState,
    since,
    templateLogo,
    workspaceHref
  } from '$lib/workspace.js';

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
  // ?q= prefills the field, e.g. after adding a machine.
  let q = $state(page.url.searchParams.get('q') ?? '');
  let cursor = $state(0);
  let input = $state<HTMLInputElement | null>(null);
  let listEl = $state<HTMLElement | null>(null);

  const quota = $derived(getQuota());
  const limits = $derived(quota?.effective?.limits);
  const atLimit = $derived(
    Boolean(
      limits?.maxConcurrentWorkspaces &&
        quota &&
        quota.usage.concurrentWorkspaces >= limits.maxConcurrentWorkspaces
    )
  );
  const canLaunch = $derived(canLaunchWorkspaces());
  const canOpenAdmin = $derived(canOpenAdminSession());
  const noPermissions = $derived(
    Boolean(session.user && !session.isAdmin && (session.user.permissions?.length ?? 0) === 0)
  );

  let loadId = 0;

  async function load(): Promise<boolean> {
    const id = ++loadId;
    if (!canReadTemplates() && !canReadWorkspaces()) {
      if (canReadQuota()) void refreshQuota();
      templates = [];
      workspaces = [];
      setWorkspaces([]);
      loadError = null;
      loaded = true;
      now = Date.now();
      return false;
    }

    try {
      const [t, w] = await Promise.all([
        canReadTemplates() ? ketoApi.getTemplates() : Promise.resolve<CatalogTemplateDto[]>([]),
        canReadWorkspaces() ? ketoApi.getWorkspaces() : Promise.resolve<WorkspaceDto[]>([]),
        canReadQuota() ? refreshQuota() : Promise.resolve(null)
      ]);
      // A stop or extend action can trigger a newer load during a poll.
      if (id !== loadId) return true;
      templates = t.slice().sort((a, b) => a.spec.sortOrder - b.spec.sortOrder);
      workspaces = w;
      setWorkspaces(w);
      loadError = null;
      return true;
    } catch (err) {
      if (id !== loadId) return true;
      loadError = errorMessage(err);
      if (err instanceof ApiError && (err.status === 401 || err.status === 403)) {
        return false;
      }
      return true;
    } finally {
      if (id === loadId) {
        loaded = true;
        now = Date.now();
      }
    }
  }

  $effect(() => {
    if (!session.user) return;
    let alive = true;
    let polling = false;
    let timer: ReturnType<typeof setTimeout> | undefined;

    async function poll(): Promise<void> {
      clearTimeout(timer);
      if (!alive || document.hidden || polling) return;
      polling = true;
      const retry = await load();
      polling = false;
      if (!alive || !retry || document.hidden) return;
      const changing = workspaces.some(
        (w) => !['Ready', 'Stopped', 'Failed'].includes(w.status.phase)
      );
      timer = setTimeout(poll, changing ? 1500 : 10_000);
    }

    void poll();
    document.addEventListener('visibilitychange', poll);
    return () => {
      alive = false;
      loadId++;
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', poll);
    };
  });

  // --- Results ---------------------------------------------------------------------------------
  const live = $derived(
    workspaces.filter(
      (w) =>
        w.spec.desiredState === 'Running' ||
        w.status.phase === 'Stopping' ||
        w.status.phase === 'Failed'
    )
  );
  const liveOf = (t: CatalogTemplateDto) =>
    live.find((w) => !w.shareRole && w.spec.templateRef === t.name);
  const kept = (t: CatalogTemplateDto) =>
    workspaces.find(
      (w) =>
        !w.shareRole &&
        w.spec.templateRef === t.name &&
        w.status.phase === 'Stopped' &&
        !w.spec.ephemeral
    );

  const rows = $derived.by<Row[]>(() => {
    const s = q.trim().toLowerCase();
    const hit = (...xs: (string | undefined)[]) =>
      !s || xs.some((x) => x?.toLowerCase().includes(s));
    const sessions: Row[] = live
      .filter((w) => hit(w.template?.displayName, w.name, w.spec.templateRef))
      .map((ws) => ({ kind: 'session', ws }));
    const starts: Row[] = templates
      .filter(
        (t) =>
          !liveOf(t) &&
          hit(t.spec.displayName, t.name, t.spec.category, t.spec.description, ...t.spec.tags)
      )
      .sort((a, b) =>
        s
          ? Number(!a.spec.displayName.toLowerCase().startsWith(s)) -
            Number(!b.spec.displayName.toLowerCase().startsWith(s))
          : 0
      )
      .map((t) => ({ kind: 'template', t }));
    return [...sessions, ...starts];
  });
  const current = $derived(rows[Math.min(cursor, rows.length - 1)]);

  $effect(() => {
    void q;
    cursor = 0;
  });
  $effect(() => {
    void cursor;
    listEl?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: 'nearest' });
  });

  // --- Actions ---------------------------------------------------------------------------------
  async function start(t: CatalogTemplateDto): Promise<void> {
    const running = liveOf(t);
    if (running) return void goto(workspaceHref(running));
    const stopped = kept(t);
    busy = t.name;
    try {
      const ws = stopped
        ? await ketoApi.startWorkspace(stopped.name)
        : await ketoApi.launchWorkspace(t.name);
      await goto(workspaceHref(ws));
    } catch (err) {
      pushToast({
        title: `Could not start ${t.spec.displayName}`,
        description: errorMessage(err),
        tone: 'danger'
      });
    } finally {
      busy = null;
    }
  }

  async function retry(ws: WorkspaceDto): Promise<void> {
    busy = ws.name;
    try {
      const updated = await ketoApi.startWorkspace(ws.name);
      await goto(workspaceHref(updated));
    } catch (err) {
      pushToast({
        title: `Could not restart ${ws.template?.displayName ?? ws.name}`,
        description: errorMessage(err),
        tone: 'danger'
      });
    } finally {
      busy = null;
    }
  }

  async function stop(ws: WorkspaceDto): Promise<void> {
    busy = ws.name;
    try {
      await ketoApi.stopWorkspace(ws.name);
      pushToast({
        title: `Stopping ${ws.template?.displayName ?? ws.name}`,
        description: ws.spec.ephemeral ? 'Nothing from this session is kept.' : 'Your files are kept.',
        tone: 'info'
      });
      await load();
    } catch (err) {
      pushToast({ title: 'Could not stop it', description: errorMessage(err), tone: 'danger' });
    } finally {
      busy = null;
    }
  }

  async function extend(ws: WorkspaceDto): Promise<void> {
    busy = `${ws.name}:extend`;
    try {
      const updated = await ketoApi.extendWorkspace(ws.name);
      const left = idleLeft(updated);
      pushToast({
        title: 'Idle timer extended',
        description: left
          ? `${ws.template?.displayName ?? ws.name} · ${left}`
          : ws.template?.displayName,
        tone: 'success'
      });
      await load();
    } catch (err) {
      pushToast({ title: 'Could not extend', description: errorMessage(err), tone: 'danger' });
    } finally {
      busy = null;
    }
  }

  function run(r: Row | undefined, alt = false): void {
    if (!r) return;
    if (r.kind === 'session') {
      if (alt) {
        if (!r.ws.shareRole && canLaunch) void stop(r.ws);
      } else {
        void goto(workspaceHref(r.ws));
      }
    } else if (canLaunch && r.t.availability.status !== 'NodeOffline') {
      void start(r.t);
    }
  }

  function key(e: KeyboardEvent): void {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      cursor = Math.max(0, Math.min(rows.length - 1, cursor + 1));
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
  let shareFor = $state<WorkspaceDto | null>(null);
  let shareOpen = $state(false);
  const accountMenu = $derived<MenuItem[]>([
    { heading: session.user?.displayName ?? session.user?.username ?? 'Signed in' },
    ...(session.user && session.user.method !== 'dev'
      ? [{ label: 'Sign out', onSelect: () => void session.logout() }]
      : [])
  ]);
  const initials = $derived(
    (session.user?.displayName ?? session.user?.username ?? '?')
      .split(/\s+/)
      .map((w) => w[0])
      .join('')
      .slice(0, 2)
      .toUpperCase()
  );

  const usage = $derived.by(() => {
    if (!quota) return [];
    const cpuLimitMillis = limits?.maxTotalCpu ? parseCpuMillicores(limits.maxTotalCpu) : null;
    const cpuLimitLabel =
      cpuLimitMillis !== null ? formatCpuCores(cpuLimitMillis) : limits?.maxTotalCpu;
    const memLimitBytes = limits?.maxTotalMemory ? parseBytes(limits.maxTotalMemory) : null;
    const memLimitLabel =
      memLimitBytes !== null ? formatByteSize(memLimitBytes) : limits?.maxTotalMemory;

    return [
      `${quota.usage.concurrentWorkspaces} of ${limits?.maxConcurrentWorkspaces ?? '∞'} open`,
      limits?.maxTotalCpu
        ? `${formatCpuCores(quota.usage.totalCpuMillicores)} of ${cpuLimitLabel} vCPU`
        : null,
      limits?.maxTotalMemory
        ? `${formatByteSize(quota.usage.totalMemoryBytes)} of ${memLimitLabel}`
        : null
    ].filter(Boolean);
  });

  function fileText(t: CatalogTemplateDto): string {
    return t.spec.persistence.mode === 'persistent'
      ? `Kept between sessions, ${formatStorageQuantity(t.spec.persistence.size)}`
      : 'Thrown away when it stops';
  }

  function sessionRowMeta(ws: WorkspaceDto): string {
    const st = sessionState(ws.status.phase);
    const statusText =
      st === 'running'
        ? (idleLeft(ws, now) ?? (ws.status.activeConnections > 0 ? 'in use' : 'running'))
        : st === 'error'
          ? 'failed'
          : `${phaseLabel(ws.status.phase)}…`;
    return ws.shareRole ? `Shared (${ws.shareRole}) · ${statusText}` : statusText;
  }
</script>

<svelte:head><title>Keto Workspace</title></svelte:head>

<div class="kx">
  <div class="kx-sheet">
    <div class="kx-ground" aria-hidden="true"><AsciiLayer variant="contours" strength={0.16} speed={0.4} /></div>
    <header class="kx-top">
      <a class="kx-brand" href="/"><img src="/logo.svg" alt="" width="32" height="32" /><span>Keto Workspace</span></a>
      <div class="kx-top-right">
        {#if usage.length > 1}<span class="kx-usage" title="Your current usage">{usage.slice(1).join(' · ')}</span>{/if}
        {#if canCreateMachine}
          <a class="kx-btn is-solid" href="/machines/new"><Icon name="plus" size={14} />New machine</a>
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
            aria-keyshortcuts="F" onkeydown={key}
          />

          {#if loadError && !templates.length && !workspaces.length}
            <p class="kx-empty">Could not load workspaces: {loadError} <button type="button" class="u-link-btn" onclick={() => void load()}>Try again</button></p>
          {:else if !loaded}
            <p class="kx-empty">Loading…</p>
          {:else if noPermissions}
            <p class="kx-empty">No workspace permissions assigned yet.</p>
          {:else}
            <ul class="kx-list" data-nav-main id="kx-results" aria-label="Results" onfocusin={(event) => {
              const row = (event.target as HTMLElement).closest<HTMLElement>('[data-index]');
              if (row) cursor = Number(row.dataset.index);
            }} bind:this={listEl}>
              {#each rows as r, i (r.kind === 'session' ? r.ws.name : r.t.name)}
                {#if i === 0 || rows[i - 1]?.kind !== r.kind}
                  <li class="kx-sec" role="presentation">{r.kind === 'session' ? 'Open now' : q ? 'Start' : 'Start something'}</li>
                {/if}
                <li data-index={i} aria-current={i === cursor}>
                  {#if r.kind === 'session'}
                    {@const st = sessionState(r.ws.status.phase)}
                    <SessionRow
                      title={r.ws.template?.displayName ?? r.ws.name}
                      icon={templateLogo(r.ws.template)}
                      fallbackIcon={kindIcon(r.ws.template?.category, r.ws.name)}
                      meta={sessionRowMeta(r.ws)}
                      busy={st !== 'running' && st !== 'error'}
                      bad={st === 'error'}
                      action={st === 'error' ? 'Details →' : 'Switch to ↵'}
                      current={i === cursor}
                      tabindex={i === cursor ? 0 : -1}
                      onpointermove={() => { if (!listEl?.contains(document.activeElement)) cursor = i; }}
                      onclick={() => run(r)}
                    />
                  {:else}
                    {@const off = r.t.availability.status === 'NodeOffline'}
                    <SessionRow
                      title={r.t.spec.displayName}
                      icon={templateLogo({ name: r.t.name, displayName: r.t.spec.displayName })}
                      fallbackIcon={kindIcon(r.t.spec.category, r.t.name)}
                      meta={off ? 'unavailable' : kept(r.t) ? 'your files are waiting' : r.t.spec.category}
                      {off}
                      action={busy === r.t.name ? 'Starting…' : off ? undefined : kept(r.t) ? 'Resume ↵' : 'Start ↵'}
                      current={i === cursor}
                      tabindex={i === cursor ? 0 : -1}
                      onpointermove={() => { if (!listEl?.contains(document.activeElement)) cursor = i; }}
                      onclick={() => run(r)}
                    />
                  {/if}
                </li>
              {:else}
                <li class="kx-empty">{q ? `Nothing called “${q}”.` : 'No templates available.'}</li>
              {/each}
            </ul>
          {/if}
        </div>

        <aside class="kx-detail" aria-live="polite">
          {#if current?.kind === 'session'}
            {@const ws = current.ws}
            {@const st = sessionState(ws.status.phase)}
            <div class="kx-preview">
              <div class="kx-preview-boot" data-state={st}>
                {#key st}
                  <span class="kx-preview-bg" aria-hidden="true">
                    <AsciiLayer variant={st === 'running' ? 'wind' : st === 'error' ? 'grain' : 'hexdump'} cell={11} strength={st === 'running' ? 0.34 : 0.3} speed={st === 'running' ? 0.6 : 0.8} />
                  </span>
                {/key}
                <TemplateLogo template={ws.template} size={28} />
                <span>
                  {#if st === 'running'}
                    {ws.shareRole ? `Shared · ${ws.shareRole}` : 'Session ready'}
                  {:else if st === 'error'}
                    Did not start
                  {:else}
                    {phaseLabel(ws.status.phase)}…
                  {/if}
                </span>
              </div>
            </div>
            <h2>{ws.template?.displayName ?? ws.name}</h2>
            {#if st === 'error'}
              <p class="kx-bad">{ws.status.conditions.find((c) => c.status === 'False')?.message ?? 'The session failed. Retry or stop it.'}</p>
            {/if}
            <KeyValue
              items={[
                ...(ws.shareRole
                  ? [
                      { label: 'Shared by', value: ws.spec.owner.username },
                      { label: 'Access', value: ws.shareRole }
                    ]
                  : []),
                { label: 'Open for', value: since(ws.status.startedAt, now) || 'Not started' },
                {
                  label: 'Closes when idle',
                  value: idleLeft(ws, now) ?? (ws.status.activeConnections > 0 ? 'Active' : 'Running')
                },
                { label: 'Files', value: ws.spec.ephemeral ? 'Thrown away when it stops' : 'Kept' },
                { label: 'Watching', value: ws.status.activeConnections === 1 ? '1 viewer' : `${ws.status.activeConnections} viewers` },
                { label: 'Node', value: ws.status.nodeName ?? 'Not placed yet', mono: true }
              ]}
            />
            <div class="kx-actions">
              <Button variant="primary" size="sm" href={workspaceHref(ws)} disabled={st !== 'running'}>
                {ws.shareRole ? 'Open shared' : 'Open'}
              </Button>
              {#if !ws.shareRole && canLaunch}
                {#if st === 'error'}
                  <Button variant="primary" size="sm" loading={busy === ws.name} aria-keyshortcuts="R" onclick={() => void retry(ws)}>
                    Retry
                  </Button>
                {:else}
                  <Button
                    size="sm"
                    disabled={st !== 'running'}
                    loading={busy === `${ws.name}:extend`}
                    aria-keyshortcuts="Y" title="Extend (Y)" onclick={() => void extend(ws)}
                  >
                    Extend
                  </Button>
                {/if}
                <Button size="sm" variant="ghost" loading={busy === ws.name} onclick={() => void stop(ws)}>
                  Stop
                </Button>
              {/if}
            </div>
            <div class="kx-links">
              {#if !ws.shareRole && canLaunch}
                <button type="button" class="kx-more" onclick={() => { shareFor = ws; shareOpen = true; }}>Share…</button>
              {/if}
              <a class="kx-more" href="/workspaces?ws={encodeURIComponent(ws.name)}">Files and details →</a>
            </div>
          {:else if current?.kind === 'template'}
            {@const t = current.t}
            <div class="kx-hero"><TemplateLogo template={{ name: t.name, displayName: t.spec.displayName, category: t.spec.category }} size={36} box={64} radius={16} /></div>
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
  </div>
</div>

{#if shareFor}
  <ShareModal
    bind:open={shareOpen}
    workspaceId={shareFor.name}
    tokenMode={shareFor.template?.tokenMode ?? false}
  />
{/if}

<style>
  .kx { position: fixed; inset: 0; padding: 6px; background: color-mix(in srgb, var(--bg-000) 72%, black); }
  :global([data-theme='light']) .kx { background: color-mix(in srgb, var(--bg-000) 94%, var(--ink)); }
  .kx-sheet { position: relative; isolation: isolate; display: flex; flex-direction: column; height: 100%; border-radius: 12px; background: var(--bg-000); box-shadow: 0 0 0 1px var(--line-strong); overflow: hidden; }
  .kx-top { position: relative; display: flex; align-items: center; justify-content: space-between; height: 52px; flex: none; padding: 0 14px 0 18px; }
  .kx-brand { display: inline-flex; align-items: center; gap: 12px; color: var(--ink); font-size: 15px; line-height: 20px; font-weight: 600; text-decoration: none; }
  .kx-brand img { border-radius: 6px; }
  .kx-top-right { display: flex; align-items: center; gap: 6px; }
  .kx-btn { display: inline-flex; align-items: center; gap: 4px; height: 34px; padding: 0 8px 0 10px; border: 0; border-radius: var(--radius-md); background: none; color: var(--ink); font: inherit; font-size: 14px; cursor: pointer; }
  .kx-btn { text-decoration: none; gap: 6px; padding: 0 10px; }
  .kx-btn.is-solid { background: var(--ink); color: var(--bg-000); }
  .kx-btn.is-solid:hover { background: color-mix(in srgb, var(--ink) 85%, var(--bg-000)); }
  .kx-btn:hover, .kx-icon:hover { background: var(--bg-100); }
  .kx-links { display: flex; flex-wrap: wrap; gap: 4px 16px; }
  .kx-icon { display: grid; place-items: center; width: 34px; height: 34px; border: 0; border-radius: var(--radius-md); background: none; color: var(--ink-muted); cursor: pointer; }
  .kx-avatar { display: grid; place-items: center; width: 34px; height: 34px; border: 0; border-radius: 50%; background: var(--bg-200); box-shadow: inset 0 0 0 1px var(--line-strong); color: var(--ink); font: inherit; font-size: 12px; font-weight: 600; cursor: pointer; }
  .kx-btn:focus-visible, .kx-icon:focus-visible, .kx-avatar:focus-visible, .kx-brand:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }

  .kx-main { position: relative; flex: 1; min-height: 0; overflow: auto; padding: 9vh 24px 24px; }
  .kx-note { max-width: 980px; margin: 0 auto 24px; }
  .kx-box { display: grid; grid-template-columns: minmax(0, 1fr) 340px; gap: 48px; max-width: 980px; margin: 0 auto; }

  .kx-input { width: 100%; height: 56px; padding: 0 4px; border: 0; border-bottom: 1px solid var(--line-strong); background: none; color: var(--ink); font: inherit; font-size: 24px; letter-spacing: -0.01em; }
  .kx-input:focus { outline: none; border-bottom-color: var(--ink); }
  .kx-input::placeholder { color: var(--ink-subtle); }
  .kx-list { list-style: none; margin: 12px 0 0; padding: 0; }
  .kx-sec { padding: 14px 8px 6px; font-size: 14px; color: var(--ink-muted); }
  @keyframes kxspin { to { transform: rotate(360deg); } }
  .kx-empty { padding: 24px 8px; color: var(--ink-muted); font-size: 14px; }

  .kx-detail { position: sticky; top: 0; align-self: start; display: flex; flex-direction: column; gap: 14px; padding-top: 72px; }
  .kx-detail h2 { margin: 0; font-size: 18px; font-weight: 600; letter-spacing: -0.01em; }
  .kx-preview-boot { position: relative; isolation: isolate; overflow: hidden; border-radius: 8px; box-shadow: 0 0 0 1px var(--line-strong); }
  .kx-preview-bg { position: absolute; inset: 0; z-index: -1; -webkit-mask-image: radial-gradient(ellipse 70% 80% at 50% 50%, transparent 20%, black 90%); mask-image: radial-gradient(ellipse 70% 80% at 50% 50%, transparent 20%, black 90%); }
  .kx-preview-boot[data-state='error'] .kx-preview-bg { --ascii-ink: var(--danger); }
  .kx-ground { position: absolute; inset: auto 0 0; height: 46%; pointer-events: none; -webkit-mask-image: linear-gradient(to top, black, transparent); mask-image: linear-gradient(to top, black, transparent); }
  .kx-preview-boot { display: grid; place-items: center; align-content: center; gap: 10px; width: 340px; height: 191px; background: var(--bg-100); color: var(--ink-muted); font-size: 13px; }
  .kx-hero { display: flex; }
  .kx-desc { margin: -6px 0 0; color: var(--ink-muted); font-size: 14px; }
  .kx-bad { margin: 0; color: var(--danger); font-size: 14px; }
  .kx-hint { margin: 0; color: var(--ink-muted); font-size: 13px; }
  .kx-actions { display: flex; gap: 6px; }
  .kx-more { padding: 0; border: 0; background: none; font: inherit; font-size: 14px; color: var(--ink-muted); text-decoration: none; cursor: pointer; }
  .kx-more:hover { color: var(--ink); text-decoration: underline; }

  .kx-usage { margin-right: 10px; font-size: 13px; color: var(--ink-muted); font-variant-numeric: tabular-nums; white-space: nowrap; }

  @media (max-width: 900px) {
    .kx-box { grid-template-columns: 1fr; }
    .kx-detail { position: static; padding-top: 0; }
  }
</style>
