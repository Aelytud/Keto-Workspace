<script lang="ts">
  /*
   * Every session in one list: your own, what others share with you, and, with the right to manage
   * sessions, everybody's. The launcher is for opening things; this page is for looking after them:
   * what runs where, whose it is, what happened to it, and the files it keeps.
   */
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import {
    applyFilters,
    Button,
    Callout,
    ConfirmDialog,
    EmptyState,
    ErrorState,
    FilterBar,
    Inspector,
    KeyValue,
    PageHeader,
    PageLayout,
    RefreshButton,
    Section,
    Status,
    Table,
    Timeline,
    errorMessage,
    pushToast,
    type ActiveFilter,
    type TableColumn,
    type TimelineItem,
    type Tone
  } from '@aelytud/kronos-ui';
  import ShareModal from '$lib/components/ShareModal.svelte';
  import TemplateLogo from '$lib/components/TemplateLogo.svelte';
  import { ketoApi } from '$lib/api/keto.js';
  import { canAccessLiveSessions } from '$lib/state/admin.js';
  import { setWorkspaces } from '$lib/state/notifications.svelte.js';
  import { canLaunchWorkspaces, canReadWorkspaces, isGuest, session } from '$lib/state/session.svelte.js';
  import type { WorkspaceDto } from '$lib/types/keto.js';
  import { failDetail, failText, idleLeft, sessionState, shareText, since, workspaceHref } from '$lib/workspace.js';

  const canLaunch = $derived(canLaunchWorkspaces());
  const manages = $derived(canAccessLiveSessions());

  let own = $state<WorkspaceDto[]>([]);
  let all = $state<WorkspaceDto[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let busy = $state<string | null>(null);
  let now = $state(Date.now());
  let selected = $state<string | null>(page.url.searchParams.get('ws'));
  let query = $state('');
  let filters = $state<ActiveFilter[]>(
    page.url.searchParams.get('owner') === 'me' ? [{ field: 'whose', op: 'is', value: 'mine' }] : []
  );
  let confirm = $state<{ kind: 'stop' | 'reset' | 'delete'; ws: WorkspaceDto } | null>(null);
  let shareFor = $state<WorkspaceDto | null>(null);
  let shareOpen = $state(false);

  // Own and shared sessions come with their rights; the full list adds everybody else's.
  const mine = $derived(new Set(own.filter((w) => !w.shareRole).map((w) => w.name)));
  const sessions = $derived([...own, ...all.filter((w) => !own.some((o) => o.name === w.name))]);
  const controls = (w: WorkspaceDto) => mine.has(w.name) && canLaunch;
  const title = (w: WorkspaceDto) => w.template?.displayName || w.spec.templateRef;

  async function load(): Promise<boolean> {
    try {
      const [a, b] = await Promise.all([
        canReadWorkspaces() ? ketoApi.getWorkspaces() : Promise.resolve([]),
        manages ? ketoApi.adminListWorkspaces() : Promise.resolve([])
      ]);
      own = a;
      all = b;
      setWorkspaces(a);
      error = null;
      return true;
    } catch (err) {
      error = errorMessage(err);
      return false;
    } finally {
      loaded = true;
      now = Date.now();
    }
  }
  $effect(() => {
    if (!session.user) return;
    void load();
    const t = setInterval(() => {
      if (!document.hidden && !busy) void load();
    }, 10_000);
    return () => clearInterval(t);
  });

  const WORD = { starting: 'Starting', running: 'Running', stopping: 'Stopping', stopped: 'Stopped', error: 'Failed' } as const;
  const TONE: Record<keyof typeof WORD, Tone | undefined> = { starting: 'warning', running: 'success', stopping: 'warning', stopped: undefined, error: 'danger' };
  const stateOf = (w: WorkspaceDto) => sessionState(w.status.phase) as keyof typeof WORD;
  const whose = (w: WorkspaceDto) => (mine.has(w.name) ? 'mine' : w.shareRole ? 'shared' : 'others');
  const files = (w: WorkspaceDto) => (w.spec.ephemeral ? 'Thrown away when it stops' : 'Kept');
  const activity = (w: WorkspaceDto) =>
    stateOf(w) !== 'running' ? '' : w.status.activeConnections ? 'In use' : (idleLeft(w, now) ?? 'Nobody connected');

  const options = (list: string[]) => [...new Set(list)].filter(Boolean).sort().map((v) => ({ value: v, label: v }));
  const fields = $derived([
    { key: 'whose', label: 'Whose', options: [{ value: 'mine', label: 'Mine' }, { value: 'shared', label: 'Shared with me' }, ...(manages ? [{ value: 'others', label: 'Other people' }] : [])] },
    { key: 'state', label: 'Status', options: Object.entries(WORD).map(([value, label]) => ({ value, label })) },
    { key: 'app', label: 'App', options: options(sessions.map(title)) },
    ...(manages
      ? [
          { key: 'owner', label: 'Person', options: options(sessions.map((w) => w.spec.owner.username)) },
          { key: 'node', label: 'Node', options: options(sessions.map((w) => w.status.nodeName ?? '')) }
        ]
      : [])
  ]);
  function value(w: WorkspaceDto, key: string): unknown {
    if (key === 'whose') return whose(w);
    if (key === 'state') return stateOf(w);
    if (key === 'app') return title(w);
    if (key === 'owner') return w.spec.owner.username;
    if (key === 'node') return w.status.nodeName ?? '';
    return w.name;
  }
  const rows = $derived(applyFilters(sessions, filters, value, query, ['app', 'owner', 'node', 'name']));
  const running = $derived(sessions.filter((w) => stateOf(w) === 'running').length);
  const current = $derived(sessions.find((w) => w.name === selected) ?? null);

  const columns = $derived<TableColumn<WorkspaceDto>[]>([
    { key: 'app', label: 'App', sortable: true, sortValue: title, render: appCell },
    ...(manages || sessions.some((w) => w.shareRole)
      ? [{ key: 'owner', label: 'Person', sortable: true, sortValue: (w: WorkspaceDto) => w.spec.owner.username, text: (w: WorkspaceDto) => (mine.has(w.name) ? 'You' : w.spec.owner.username) }]
      : []),
    { key: 'state', label: 'Status', sortable: true, sortValue: stateOf, render: stateCell },
    { key: 'activity', label: 'Activity', text: activity },
    { key: 'since', label: 'Open for', sortable: true, sortValue: (w) => (w.status.startedAt ? -Date.parse(w.status.startedAt) : 0), text: (w) => (stateOf(w) === 'stopped' ? '' : since(w.status.startedAt, now)) },
    { key: 'files', label: 'Files', optional: true, text: (w) => (w.spec.ephemeral ? 'Not kept' : 'Kept') },
    ...(manages ? [{ key: 'node', label: 'Node', optional: true, sortable: true, sortValue: (w: WorkspaceDto) => w.status.nodeName ?? '', text: (w: WorkspaceDto) => w.status.nodeName ?? '' }] : [])
  ]);

  async function act(ws: WorkspaceDto, run: () => Promise<unknown>, done: string): Promise<void> {
    busy = ws.name;
    try {
      await run();
      pushToast({ title: done, tone: 'success' });
      await load();
    } catch (err) {
      pushToast({ title: `That did not work for ${title(ws)}`, description: errorMessage(err), tone: 'danger' });
    } finally {
      busy = null;
    }
  }
  async function start(ws: WorkspaceDto): Promise<void> {
    busy = ws.name;
    try {
      await goto(workspaceHref(await ketoApi.startWorkspace(ws.name)));
    } catch (err) {
      pushToast({ title: `Could not start ${title(ws)}`, description: errorMessage(err), tone: 'danger' });
    } finally {
      busy = null;
    }
  }
  function stop(ws: WorkspaceDto): void {
    // Somebody else's session, or files that are lost: ask first.
    if (!mine.has(ws.name) || ws.spec.ephemeral) confirm = { kind: 'stop', ws };
    else void act(ws, () => ketoApi.stopWorkspace(ws.name), `Stopping ${title(ws)}, your files are kept`);
  }
  const ASK = {
    stop: (w: WorkspaceDto) => ({ title: `Stop ${title(w)}?`, text: `${mine.has(w.name) ? 'This' : `The session of ${w.spec.owner.username}`} ends at once.${w.spec.ephemeral ? ' Its files are thrown away.' : ' Saved files are kept, unsaved work is lost.'}`, button: 'Stop' }),
    reset: (w: WorkspaceDto) => ({ title: `Empty the files of ${title(w)}?`, text: 'Everything saved in it is deleted for good. The next start begins fresh.', button: 'Delete the files' }),
    delete: (w: WorkspaceDto) => ({ title: `Delete ${title(w)}?`, text: 'The session and everything saved in it are deleted for good.', button: 'Delete' })
  };
  const ask = $derived(confirm ? ASK[confirm.kind](confirm.ws) : null);
  async function confirmed(): Promise<void> {
    if (!confirm) return;
    const { kind, ws } = confirm;
    confirm = null;
    if (kind === 'stop') await act(ws, () => (mine.has(ws.name) ? ketoApi.stopWorkspace(ws.name) : ketoApi.adminForceStop(ws.name)), `Stopping ${title(ws)}`);
    else if (kind === 'reset') await act(ws, () => ketoApi.resetWorkspacePvc(ws.name), `The files of ${title(ws)} are deleted`);
    else {
      selected = null;
      await act(ws, () => ketoApi.deleteWorkspace(ws.name), `${title(ws)} is deleted`);
    }
  }

  const events = $derived<TimelineItem[]>(
    (current?.status.recentEvents ?? []).map((ev) => ({
      time: ev.timestamp ? new Date(ev.timestamp).toLocaleTimeString('en', { hour: '2-digit', minute: '2-digit', hour12: false }) : '',
      title: ev.reason,
      detail: ev.message,
      tone: ev.eventType === 'Warning' ? 'warning' : 'info'
    }))
  );
  const open = (w: WorkspaceDto) => (mine.has(w.name) || Boolean(w.shareRole)) && !['stopped', 'error'].includes(stateOf(w));
  const stoppable = (w: WorkspaceDto) => (controls(w) || (!mine.has(w.name) && manages)) && ['starting', 'running'].includes(stateOf(w));
</script>

{#snippet appCell(w: WorkspaceDto)}
  <button type="button" class="ss-app" onclick={() => (selected = w.name)}>
    <TemplateLogo template={w.template} size={20} />
    <span>{title(w)}</span>
  </button>
{/snippet}
{#snippet stateCell(w: WorkspaceDto)}
  <Status tone={TONE[stateOf(w)]}>{WORD[stateOf(w)]}</Status>
{/snippet}

{#snippet details()}
  {#if current}
    {@const w = current}
    <Inspector title={title(w)} subtitle={mine.has(w.name) ? 'Your session' : w.shareRole ? `Shared by ${w.spec.owner.username}` : `Session of ${w.spec.owner.username}`} key={w.name} onclose={() => (selected = null)}>
      {#snippet status()}<Status tone={TONE[stateOf(w)]}>{WORD[stateOf(w)]}</Status>{/snippet}
      <div class="ss-acts">
        {#if open(w)}<Button size="sm" variant="primary" href={workspaceHref(w)}>Open</Button>{/if}
        {#if controls(w) && ['stopped', 'error'].includes(stateOf(w))}<Button size="sm" variant="primary" loading={busy === w.name} onclick={() => void start(w)}>{stateOf(w) === 'error' ? 'Try again' : 'Start'}</Button>{/if}
        {#if controls(w) && stateOf(w) === 'running'}
          {#if !isGuest()}<Button size="sm" onclick={() => { shareFor = w; shareOpen = true; }}>Share</Button>{/if}
          <Button size="sm" loading={busy === w.name} title="Starts the idle timer again" onclick={() => void act(w, () => ketoApi.extendWorkspace(w.name), 'The idle timer starts again')}>Extend</Button>
        {/if}
        {#if stoppable(w)}<Button size="sm" variant="ghost" loading={busy === w.name} onclick={() => stop(w)}>Stop</Button>{/if}
      </div>
      {#if stateOf(w) === 'error'}<p class="ss-bad">{failText(w)}</p>{#if manages && failDetail(w)}<p class="ss-raw">{failDetail(w)}</p>{/if}{/if}
      <KeyValue
        items={[
          ...(stateOf(w) === 'stopped' ? [] : [{ label: 'Open for', value: since(w.status.startedAt, now) || 'Not started' }]),
          ...(stateOf(w) === 'running' ? [{ label: 'Activity', value: activity(w) }, { label: 'Viewers', value: w.status.activeConnections }] : []),
          { label: 'Files', value: files(w) },
          ...(w.shareRole ? [{ label: 'You may', value: shareText(w.shareRole) }] : []),
          ...(manages ? [{ label: 'Node', value: w.status.nodeName || 'None yet' }, { label: 'Name', value: w.name, mono: true, copy: true }] : [])
        ]}
      />
      {#if manages && events.length}<Section title="What happened"><Timeline dense items={events} /></Section>{/if}
      {#if controls(w)}
        <div class="ss-acts ss-end">
          {#if w.resetAllowed}<Button size="sm" variant="ghost" onclick={() => (confirm = { kind: 'reset', ws: w })}>Empty files</Button>{/if}
          <Button size="sm" variant="ghost" onclick={() => (confirm = { kind: 'delete', ws: w })}>Delete</Button>
        </div>
      {/if}
    </Inspector>
  {/if}
{/snippet}

<PageLayout variant="split" inspector={current ? details : undefined}>
  {#snippet header()}
    <PageHeader title="Sessions" meta={loaded && !error ? [{ value: running, label: 'running' }] : []} loading={!loaded}>
      {#snippet actions()}
        <RefreshButton onrefresh={load}>Refresh</RefreshButton>
        <Button href="/" variant="primary" icon="plus" shortcut="c">Open something</Button>
      {/snippet}
    </PageHeader>
  {/snippet}

  {#if error && sessions.length}
    <Callout tone="danger" word="No connection">{error} This is the last known state; Keto keeps trying.</Callout>
  {:else if error}
    <ErrorState title="The sessions could not be loaded" description={error} onretry={load} />
  {/if}
  {#if !loaded}
    <Table {columns} rows={[]} loading skeletonRows={5} />
  {:else if sessions.length}
    <FilterBar {fields} bind:filters bind:search={query} searchPlaceholder={manages ? 'Search app, person or node' : 'Search'} summary={rows.length === sessions.length ? `${sessions.length} ${sessions.length === 1 ? 'session' : 'sessions'}` : `${rows.length} of ${sessions.length}`} />
    <Table {columns} {rows} rowKey={(w) => w.name} selected={selected} onrowclick={(w) => (selected = w.name)}>
      {#snippet empty()}
        <EmptyState title="No session matches" description="Change the search or remove a filter.">
          {#snippet action()}<Button size="sm" onclick={() => ((query = ''), (filters = []))}>Show all sessions</Button>{/snippet}
        </EmptyState>
      {/snippet}
    </Table>
  {:else if !error}
    <EmptyState title="No sessions yet" description="What you open shows up here, with its files and history.">
      {#snippet action()}<Button href="/" variant="primary" size="sm">Open something</Button>{/snippet}
    </EmptyState>
  {/if}
</PageLayout>

<ConfirmDialog open={confirm !== null} title={ask?.title ?? ''} description={ask?.text ?? ''} confirmLabel={ask?.button ?? ''} tone="danger" onclose={() => (confirm = null)} onconfirm={confirmed} />
{#if shareFor}<ShareModal bind:open={shareOpen} workspaceId={shareFor.name} tokenMode={shareFor.template?.tokenMode ?? false} />{/if}

<style>
  .ss-app span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 340px; }
  .ss-app { display: inline-flex; align-items: center; gap: var(--space-3); padding: 0; border: 0; background: none; color: var(--ink); font: inherit; font-weight: 500; cursor: pointer; }
  .ss-app:hover span { text-decoration: underline; text-underline-offset: 3px; }
  .ss-acts { display: flex; flex-wrap: wrap; gap: var(--space-2); }
  .ss-end { margin: var(--space-4) 0 0; padding-top: var(--space-4); box-shadow: inset 0 1px 0 var(--line); }
  .ss-raw { margin: 0; font-size: 13px; line-height: 18px; color: var(--ink-muted); overflow-wrap: anywhere; }
  .ss-bad { margin: 0; font-size: 14px; line-height: 20px; color: var(--danger); }
</style>
