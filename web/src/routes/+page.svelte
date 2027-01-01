<script lang="ts">
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import {
    ApiError,
    AsciiLayer,
    Button,
    Callout,
    ConfirmDialog,
    EmptyState,
    ErrorState,
    LauncherFrame,
    KeyValue,
    SessionRow,
    Skeleton,
    errorMessage,
    pushToast,
    registerHotkey,
    type MenuItem
  } from '@aelytud/kronos-ui';
  import ChoiceList from '$lib/components/ChoiceList.svelte';
  import InviteModal from '$lib/components/InviteModal.svelte';
  import ShareModal from '$lib/components/ShareModal.svelte';
  import TemplateLogo, { kindIcon } from '$lib/components/TemplateLogo.svelte';
  import { ketoApi } from '$lib/api/keto.js';
  import { setWorkspaces } from '$lib/state/notifications.svelte.js';
  import { defaultAdminHref } from '$lib/state/admin.js';
  import {
    canLaunchWorkspaces,
    canOpenAdmin as canOpenAdminSession,
    canReadTemplates,
    getQuota,
    isGuest,
    refreshQuota,
    session
  } from '$lib/state/session.svelte.js';
  import type { CatalogTemplateDto, WorkspaceDto } from '$lib/types/keto.js';
  import {
    failText,
    formatByteSize,
    formatCpuCores,
    idleLeft,
    parseBytes,
    parseCpuMillicores,
    phaseLabel,
    sessionState,
    since,
    templateLogo,
    shareText,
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
  const limitText = $derived(`You have ${limits?.maxConcurrentWorkspaces ?? 0} open, the most you may.`);
  const canLaunch = $derived(canLaunchWorkspaces() || templates.length > 0);
  const canOpenAdmin = $derived(canOpenAdminSession());
  let deniedAccess = $state(false);
  const noPermissions = $derived(
    deniedAccess ||
      Boolean(
        loaded &&
          !loadError &&
          session.user &&
          !session.isAdmin &&
          templates.length === 0 &&
          workspaces.length === 0 &&
          (session.user.permissions?.length ?? 0) === 0
      )
  );

  let loadId = 0;

  async function load(): Promise<boolean> {
    const id = ++loadId;
    deniedAccess = false;

    try {
      const [t, w] = await Promise.all([
        ketoApi.getTemplates(),
        ketoApi.getWorkspaces()
      ]);
      // A stop or extend action can trigger a newer load during a poll.
      if (id !== loadId) return true;
      templates = t.slice().sort((a, b) => a.spec.sortOrder - b.spec.sortOrder);
      workspaces = w;
      setWorkspaces(w);
      void refreshQuota();
      loadError = null;
      return true;
    } catch (err) {
      if (id !== loadId) return true;
      if (err instanceof ApiError && err.status === 403) {
        templates = [];
        workspaces = [];
        setWorkspaces([]);
        deniedAccess = true;
        loadError = null;
        return false;
      }
      loadError = errorMessage(err);
      if (err instanceof ApiError && err.status === 401) {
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

  /** What was picked before the start. Without a pick: what ran last, or the first one. */
  let picked = $state<Record<string, string>>({});
  function choiceOf(t: CatalogTemplateDto): string | undefined {
    const ids = (t.spec.choices ?? []).map((c) => c.id);
    return [picked[t.name], kept(t)?.spec.choice].find((id) => id && ids.includes(id)) ?? ids[0];
  }
  const choiceName = (ws: WorkspaceDto): string =>
    templates.find((t) => t.name === ws.spec.templateRef)?.spec.choices?.find((c) => c.id === ws.spec.choice)?.name ?? '';

  // --- Actions ---------------------------------------------------------------------------------
  async function start(t: CatalogTemplateDto): Promise<void> {
    if (busy) return;
    const running = liveOf(t);
    if (running) return void goto(workspaceHref(running));
    const stopped = kept(t);
    busy = t.name;
    try {
      const ws = stopped
        ? await ketoApi.startWorkspace(stopped.name, choiceOf(t))
        : await ketoApi.launchWorkspace(t.name, choiceOf(t));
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

  // ?start=firefox starts it right away, for links on other pages such as the start page of the house.
  // What has a choice of versions is only shown, so the choice is not made for somebody.
  let asked = page.url.searchParams.get('start');
  $effect(() => {
    if (!loaded || loadError || !asked) return;
    const t = templates.find((x) => x.name === asked);
    asked = null;
    // Going back must not start it again
    void goto('/', { replaceState: true }).then(() => {
      if (t && (t.spec.choices?.length ?? 0) > 1 && !liveOf(t)) return void (q = t.spec.displayName);
      if (t) return start(t);
      pushToast({ title: 'This is not available to you', tone: 'danger' });
    });
  });

  async function retry(ws: WorkspaceDto): Promise<void> {
    if (busy) return;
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

  /** Stopping something that keeps nothing loses its files: ask first. */
  let stopAsk = $state<WorkspaceDto | null>(null);
  function askStop(ws: WorkspaceDto): void {
    if (ws.spec.ephemeral && sessionState(ws.status.phase) !== 'error') stopAsk = ws;
    else void stop(ws);
  }

  /** A closed session whose files are no longer wanted. */
  let wipeAsk = $state<WorkspaceDto | null>(null);
  async function wipe(ws: WorkspaceDto): Promise<void> {
    try {
      await ketoApi.deleteWorkspace(ws.name);
      await load();
    } catch (err) {
      pushToast({ title: 'Could not delete the files', description: errorMessage(err), tone: 'danger' });
    }
  }

  async function stop(ws: WorkspaceDto): Promise<void> {
    if (busy) return;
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
      pushToast({ title: `Could not stop ${ws.template?.displayName ?? ws.name}`, description: errorMessage(err), tone: 'danger' });
    } finally {
      busy = null;
    }
  }

  async function extend(ws: WorkspaceDto): Promise<void> {
    if (busy) return;
    busy = `${ws.name}:extend`;
    try {
      const updated = await ketoApi.extendWorkspace(ws.name);
      const left = idleLeft(updated);
      pushToast({
        title: 'The idle timer starts again',
        description: left ? `${ws.template?.displayName ?? ws.name}: ${left}` : ws.template?.displayName,
        tone: 'success'
      });
      await load();
    } catch (err) {
      pushToast({ title: `Could not extend ${ws.template?.displayName ?? ws.name}`, description: errorMessage(err), tone: 'danger' });
    } finally {
      busy = null;
    }
  }

  function run(r: Row | undefined, alt = false): void {
    if (!r) return;
    if (r.kind === 'session') {
      if (alt) {
        if (!r.ws.shareRole && canLaunch) askStop(r.ws);
      } else {
        void goto(workspaceHref(r.ws));
      }
    } else if (canLaunch && r.t.availability.status !== 'NodeOffline') {
      if (atLimit) pushToast({ title: 'Stop something first', description: limitText, tone: 'warning' });
      else void start(r.t);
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
  let inviteFor = $state<CatalogTemplateDto | null>(null);
  let inviteChoice = $state<string | undefined>();
  let inviteOpen = $state(false);
  const invitable = (name: string) => templates.find((t) => t.name === name && t.spec.access?.guestInvites);
  function invite(t: CatalogTemplateDto, choice: string | undefined): void {
    inviteFor = t;
    inviteChoice = choice;
    inviteOpen = true;
  }
  const adminHref = $derived(defaultAdminHref());
  const accountMenu = $derived<MenuItem[]>([
    ...(session.canViewAccess ? [{ label: 'Access & groups', onSelect: () => void goto('/access') }] : []),
    ...(session.user && session.user.method !== 'dev'
      ? [{ label: 'Sign out', onSelect: () => void session.logout() }]
      : [])
  ]);
  const usage = $derived.by(() => {
    if (!quota) return [];
    const cpuLimitMillis = limits?.maxTotalCpu ? parseCpuMillicores(limits.maxTotalCpu) : null;
    const cpuLimitLabel =
      cpuLimitMillis !== null ? formatCpuCores(cpuLimitMillis) : limits?.maxTotalCpu;
    const memLimitBytes = limits?.maxTotalMemory ? parseBytes(limits.maxTotalMemory) : null;
    const memLimitLabel =
      memLimitBytes !== null ? formatByteSize(memLimitBytes) : limits?.maxTotalMemory;

    return [
      `${quota.usage.concurrentWorkspaces} of ${limits?.maxConcurrentWorkspaces ?? 'any number'} open`,
      limits?.maxTotalCpu
        ? `${formatCpuCores(quota.usage.totalCpuMillicores)} of ${cpuLimitLabel} cores`
        : null,
      limits?.maxTotalMemory
        ? `${formatByteSize(quota.usage.totalMemoryBytes)} of ${memLimitLabel} memory`
        : null
    ].filter(Boolean);
  });

  function fileText(t: CatalogTemplateDto): string {
    return t.spec.persistence.mode === 'persistent'
      ? 'Kept for next time'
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
    return ws.shareRole ? `shared by ${ws.spec.owner.username}, ${statusText}` : statusText;
  }
</script>

<svelte:head><title>Keto Workspace</title></svelte:head>

<LauncherFrame name="Keto Workspace" principal={session.user} accountItems={accountMenu} groundHeight="68%">
  {#snippet ground()}<div class="kx-ground"><AsciiLayer variant="contours" strength={0.26} drift /></div>{/snippet}
  {#snippet actions()}
    {#if showAdmin && usage.length > 1}<span class="kx-usage" title="What your open sessions use">{usage.slice(1).join(', ')}</span>{/if}
    {#if canCreateMachine}<Button variant="primary" icon="plus" href="/machines/new">New machine</Button>{/if}
    {#if showAdmin}<Button variant="ghost" icon="settings" href={adminHref}>Admin</Button>{/if}
  {/snippet}
    <div class="kx-main">
      {#if loadError && (templates.length || workspaces.length)}
        <div class="kx-note"><Callout tone="danger" word="No connection">{loadError} This is the last known state; Keto keeps trying.</Callout></div>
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
            <ErrorState title="Your apps could not be loaded" description={loadError} onretry={() => void load()} />
          {:else if !loaded}
            <div class="kx-wait" aria-busy="true">{#each Array(6) as _, i (i)}<Skeleton shape="block" height={44} />{/each}</div>
          {:else if noPermissions}
            <EmptyState title={isGuest() ? 'This invitation has ended' : 'Nothing to open yet'} description={isGuest() ? 'Ask whoever sent it for a new link.' : 'Ask an administrator to allow you or your group some apps or desktops.'} />
          {:else}
            <ul class="kx-list" data-nav-main id="kx-results" aria-label="Results" onfocusin={(event) => {
              const row = (event.target as HTMLElement).closest<HTMLElement>('[data-index]');
              if (row) cursor = Number(row.dataset.index);
            }} bind:this={listEl}>
              {#each rows as r, i (r.kind === 'session' ? r.ws.name : r.t.name)}
                {#if i === 0 || rows[i - 1]?.kind !== r.kind}
                  <li class="kx-sec" role="presentation">{r.kind === 'session' ? 'Open now' : q ? 'Start' : 'Start something'}</li>
                {/if}
                <li class="kx-row" data-index={i} aria-current={i === cursor}>
                  {#if r.kind === 'session'}
                    {@const st = sessionState(r.ws.status.phase)}
                    <SessionRow
                      title={r.ws.template?.displayName ?? r.ws.name}
                      icon={templateLogo(r.ws.template)}
                      fallbackIcon={kindIcon(r.ws.template?.category, r.ws.name)}
                      meta={sessionRowMeta(r.ws)}
                      busy={st !== 'running' && st !== 'error'}
                      bad={st === 'error'}
                      action={st === 'error' ? 'Details ↵' : st === 'stopping' ? undefined : 'Open ↵'}
                      current={i === cursor}
                      tabindex={i === cursor ? 0 : -1}
                      onpointermove={() => { if (!listEl?.contains(document.activeElement)) cursor = i; }}
                      onclick={() => run(r)}
                    />
                    {#if !r.ws.shareRole && canLaunch && st !== 'stopping'}
                      <Button variant="ghost" icon={st === 'error' ? 'x' : 'power'} label="{st === 'error' ? 'Dismiss' : 'Stop'} {r.ws.template?.displayName ?? r.ws.name}" tooltip={st === 'error' ? 'Dismiss' : 'Stop'} loading={busy === r.ws.name} onclick={() => (st === 'error' ? askStop(r.ws) : (stopAsk = r.ws))} />
                    {/if}
                  {:else}
                    {@const off = r.t.availability.status === 'NodeOffline'}
                    <SessionRow
                      title={r.t.spec.displayName}
                      icon={templateLogo({ name: r.t.name, displayName: r.t.spec.displayName, icon: r.t.spec.icon })}
                      fallbackIcon={kindIcon(r.t.spec.category, r.t.name)}
                      meta={off ? 'not available right now' : r.t.availability.status === 'Busy' ? 'no room right now' : kept(r.t) ? 'closed, files kept' : r.t.spec.category}
                      {off}
                      action={busy === r.t.name ? 'Starting…' : off ? undefined : 'Start ↵'}
                      current={i === cursor}
                      tabindex={i === cursor ? 0 : -1}
                      onpointermove={() => { if (!listEl?.contains(document.activeElement)) cursor = i; }}
                      onclick={() => run(r)}
                    />
                  {/if}
                </li>
              {:else}
                <li class="kx-empty">{q ? `Nothing found for “${q}”.` : 'There is nothing to start yet.'}</li>
              {/each}
            </ul>
          {/if}
        </div>

        <aside class="kx-detail">
          {#if current?.kind === 'session'}
            {@const ws = current.ws}
            {@const st = sessionState(ws.status.phase)}
            <div class="kx-preview">
              <div class="kx-preview-boot" data-state={st}>
                {#key st}
                  <span class="kx-preview-bg" aria-hidden="true">
                    <AsciiLayer variant={st === 'running' ? 'wind' : st === 'error' ? 'grain' : 'hexdump'} cell={11} strength={st === 'running' ? 0.4 : 0.35} speed={st === 'running' ? 0.8 : 1} />
                  </span>
                {/key}
                <TemplateLogo template={ws.template} size={28} />
                <span>
                  {#if st === 'running'}
                    {ws.shareRole ? `Shared by ${ws.spec.owner.username}` : 'Session ready'}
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
              <p class="kx-bad">{failText(ws)}</p>
            {/if}
            <div class="kx-actions">
              {#if st === 'running' || st === 'starting'}
                <Button variant="primary" size="sm" href={workspaceHref(ws)}>{st === 'starting' ? 'Watch it start' : 'Open'}</Button>
              {/if}
              {#if !ws.shareRole && canLaunch}
                {#if st === 'error'}
                  <Button variant="primary" size="sm" loading={busy === ws.name} aria-keyshortcuts="R" onclick={() => void retry(ws)}>
                    Retry
                  </Button>
                {:else if st === 'running'}
                  <Button
                    size="sm"
                    loading={busy === `${ws.name}:extend`}
                    aria-keyshortcuts="Y" title="Extend (Y)" onclick={() => void extend(ws)}
                  >
                    Extend
                  </Button>
                {/if}
                {#if st !== 'stopping'}
                  <Button size="sm" variant="ghost" loading={busy === ws.name} onclick={() => askStop(ws)}>{st === 'error' ? 'Dismiss' : 'Stop'}</Button>
                {/if}
              {/if}
            </div>
            <KeyValue
              items={[
                ...(ws.shareRole
                  ? [
                      { label: 'Shared by', value: ws.spec.owner.username },
                      { label: 'You may', value: shareText(ws.shareRole) }
                    ]
                  : []),
                ...(choiceName(ws) ? [{ label: 'Version', value: choiceName(ws) }] : []),
                ...(st === 'running'
                  ? [
                      { label: 'Open for', value: since(ws.status.startedAt, now) || 'Just opened' },
                      { label: 'Closes when idle', value: idleLeft(ws, now) ?? (ws.status.activeConnections > 0 ? 'Not while in use' : 'Not yet') },
                      { label: 'Connected', value: ws.status.activeConnections === 1 ? '1 person' : `${ws.status.activeConnections} people` }
                    ]
                  : []),
                { label: 'Files', value: ws.spec.ephemeral ? 'Thrown away when it stops' : 'Kept' }
              ]}
            />
            <div class="kx-links">
              {#if !ws.shareRole && canLaunch && st === 'running' && !isGuest()}
                <button type="button" class="kx-more" onclick={() => { shareFor = ws; shareOpen = true; }}>Share…</button>
              {/if}
              {#if !ws.shareRole && invitable(ws.spec.templateRef)}
                <button type="button" class="kx-more" onclick={() => invite(invitable(ws.spec.templateRef)!, ws.spec.choice)}>Invite friends…</button>
              {/if}
              <a class="kx-more" href="/workspaces?ws={encodeURIComponent(ws.name)}">Files and details</a>
            </div>
          {:else if current?.kind === 'template'}
            {@const t = current.t}
            {@const saved = kept(t)}
            <div class="kx-hero"><TemplateLogo template={{ name: t.name, displayName: t.spec.displayName, category: t.spec.category, icon: t.spec.icon }} size={36} box={64} radius={16} /></div>
            <h2>{t.spec.displayName}</h2>
            {#if t.spec.description}<p class="kx-desc">{t.spec.description}</p>{/if}
            {#if t.availability.status !== 'Available'}
              <p class="kx-bad">{t.availability.status === 'NodeOffline' ? 'It cannot be started right now. Try again later.' : 'Everything is in use right now. It starts as soon as there is room.'}</p>
            {/if}
            <div class="kx-actions">
              <Button variant="primary" size="sm" loading={busy === t.name} disabled={!canLaunch || atLimit || t.availability.status === 'NodeOffline'} onclick={() => void start(t)}>Start</Button>
              {#if t.spec.access?.guestInvites}<Button size="sm" variant="ghost" icon="link" onclick={() => invite(t, choiceOf(t))}>Invite friends</Button>{/if}
            </div>
            {#if atLimit}<p class="kx-hint">{limitText} Stop one first.</p>{/if}
            {#if t.spec.choices?.length}
              <ChoiceList choices={t.spec.choices} value={choiceOf(t) ?? ''} onpick={(id) => (picked[t.name] = id)} />
            {:else}
              <KeyValue
                items={[
                  { label: 'Files', value: fileText(t) },
                  { label: 'Kind', value: t.spec.category }
                ]}
              />
            {/if}
            {#if saved}
              <div class="kx-links">
                <a class="kx-more" href="/workspaces?ws={encodeURIComponent(saved.name)}">Files and details</a>
                {#if canLaunch && saved.resetAllowed}<button type="button" class="kx-more" onclick={() => (wipeAsk = saved)}>Delete files…</button>{/if}
              </div>
            {/if}
          {/if}
        </aside>
      </div>
    </div>
</LauncherFrame>

{#if inviteFor}<InviteModal bind:open={inviteOpen} template={inviteFor} choice={inviteChoice} />{/if}

<ConfirmDialog
  open={stopAsk !== null}
  title={`Stop ${stopAsk?.template?.displayName ?? stopAsk?.name ?? ''}?`}
  description={stopAsk?.spec.ephemeral ? 'It keeps nothing: everything saved inside is thrown away.' : 'What is open inside closes. Your files stay.'}
  confirmLabel="Stop"
  tone={stopAsk?.spec.ephemeral ? 'danger' : 'neutral'}
  onclose={() => (stopAsk = null)}
  onconfirm={() => { const ws = stopAsk; stopAsk = null; if (ws) void stop(ws); }}
/>

<ConfirmDialog
  open={wipeAsk !== null}
  title={`Delete the files of ${wipeAsk?.template?.displayName ?? wipeAsk?.name ?? ''}?`}
  description="It is closed already. This deletes everything saved in it for good; the next start begins fresh."
  confirmLabel="Delete files"
  tone="danger"
  onclose={() => (wipeAsk = null)}
  onconfirm={() => { const ws = wipeAsk; wipeAsk = null; if (ws) void wipe(ws); }}
/>

{#if shareFor}
  <ShareModal
    bind:open={shareOpen}
    workspaceId={shareFor.name}
    tokenMode={shareFor.template?.tokenMode ?? false}
  />
{/if}

<style>
  .kx-links { display: flex; flex-wrap: wrap; gap: var(--space-1) var(--space-4); }

  @media (max-width: 960px) { .kx-usage { display: none; } }
  .kx-main { padding: 9vh var(--space-6) var(--space-6); }
  .kx-note { max-width: 980px; margin: 0 auto var(--space-6); }
  .kx-box { display: grid; grid-template-columns: minmax(0, 1fr) 340px; gap: var(--space-12); max-width: 980px; margin: 0 auto; }

  .kx-input { width: 100%; height: 56px; padding: 0 var(--space-2); border: 0; border-bottom: 1px solid var(--line-strong); background: none; color: var(--ink); font: inherit; font-size: 24px; letter-spacing: -0.01em; }
  .kx-input:focus { outline: none; border-bottom-color: var(--ink); }
  .kx-input::placeholder { color: var(--ink-subtle); }
  /* The drawing grows faint towards the text in the middle, without an edge. */
  .kx-ground { position: absolute; inset: 0; --kx-calm: linear-gradient(90deg, black, rgb(0 0 0 / 0.22) calc(50% - 440px), rgb(0 0 0 / 0.22) calc(50% + 440px), black); -webkit-mask-image: var(--kx-calm); mask-image: var(--kx-calm); }
  .kx-list { list-style: none; margin: var(--space-3) 0 0; padding: 0; }
  .kx-sec { padding: var(--space-3) var(--space-2) var(--space-2); font-size: 14px; color: var(--ink-muted); }
  .kx-row { display: flex; align-items: center; gap: var(--space-1); }
  .kx-row > :global(:first-child) { flex: 1; min-width: 0; }
  .kx-wait { display: flex; flex-direction: column; gap: var(--space-1); padding-top: var(--space-6); }
  .kx-empty { padding: var(--space-6) var(--space-2); color: var(--ink-muted); font-size: 14px; }

  .kx-detail { position: sticky; top: 0; align-self: start; display: flex; flex-direction: column; gap: var(--space-3); padding-top: calc(var(--space-12) + var(--space-6)); }
  .kx-detail h2 { margin: 0; font-size: 18px; font-weight: 600; letter-spacing: -0.01em; }
  .kx-preview-boot { position: relative; isolation: isolate; overflow: hidden; border-radius: 8px; box-shadow: inset 0 0 0 1px var(--line-strong); }
  .kx-preview-bg { position: absolute; inset: 0; z-index: -1; -webkit-mask-image: radial-gradient(ellipse 70% 80% at 50% 50%, transparent 20%, black 90%); mask-image: radial-gradient(ellipse 70% 80% at 50% 50%, transparent 20%, black 90%); }
  .kx-preview-boot[data-state='error'] .kx-preview-bg { --ascii-ink: var(--danger); }
  .kx-preview-boot { display: grid; place-items: center; align-content: center; gap: var(--space-3); width: 340px; height: 191px; background: var(--bg-100); color: var(--ink-muted); font-size: 13px; }
  .kx-hero { display: flex; }
  .kx-desc { margin: calc(var(--space-1) * -1) 0 0; color: var(--ink-muted); font-size: 14px; }
  .kx-bad { margin: 0; color: var(--danger); font-size: 14px; }
  .kx-hint { margin: 0; color: var(--ink-muted); font-size: 13px; }
  .kx-actions { display: flex; gap: var(--space-2); }
  .kx-more { padding: 0; border: 0; background: none; font: inherit; font-size: 14px; color: var(--ink-muted); text-decoration: none; cursor: pointer; }
  .kx-more:hover { color: var(--ink); text-decoration: underline; }

  .kx-usage { margin-right: var(--space-3); font-size: 13px; color: var(--ink-muted); font-variant-numeric: tabular-nums; white-space: nowrap; }

  @media (max-width: 900px) {
    .kx-box { grid-template-columns: minmax(0, 1fr); }
    .kx-main { padding-top: var(--space-6); }
    .kx-detail { position: static; padding-top: 0; }
    .kx-preview-boot { width: 100%; }
  }
</style>
