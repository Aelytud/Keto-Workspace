<script lang="ts">
  import {
    AsciiLayer,
    brandColor,
    BrandMark,
    Button,
    Callout,
    getKronosTheme,
    SectionDisclosure,
    Status,
    Steps,
    Timeline,
    type StepItem,
    type TimelineItem
  } from '@aelytud/kronos-ui';
  import { templateLogo } from '../workspace.js';
  import type { WorkspaceDto, WorkspacePhase } from '../types/keto.js';

  interface Props {
    workspace: WorkspaceDto | null;
    sseError: string | null;
    deleted?: boolean;
    fatalError?: string | null;
    retrying?: boolean;
    onretry?: () => void;
  }

  let {
    workspace,
    sseError,
    deleted = false,
    fatalError = null,
    retrying = false,
    onretry
  }: Props = $props();

  const STAGES: Array<{ key: WorkspacePhase; label: string; hint: string }> = [
    { key: 'Pending', label: 'Finding a place', hint: 'Checking your limits and picking a machine' },
    { key: 'PullingImage', label: 'Getting the image', hint: 'Downloaded once per machine, quick after that' },
    { key: 'Starting', label: 'Starting up', hint: 'The workspace boots and its stream comes up' },
    { key: 'Ready', label: 'Connecting', hint: 'Opening the encrypted stream to this browser' }
  ];

  const currentIndex = $derived.by(() => {
    const phase = workspace?.status.phase ?? 'Pending';
    const idx = STAGES.findIndex((s) => s.key === phase);
    return idx >= 0 ? idx : 0;
  });

  const isTerminal = $derived(deleted || Boolean(fatalError));
  const isStopped = $derived(!isTerminal && workspace?.status.phase === 'Stopped');
  const isStopping = $derived(!isTerminal && workspace?.status.phase === 'Stopping');
  const isFailed = $derived(!isTerminal && workspace?.status.phase === 'Failed');

  let eventsOpen = $state(false);
  $effect(() => {
    if (isFailed) eventsOpen = true;
  });

  const failedMessage = $derived(
    workspace?.status.conditions.find((c) => c.status === 'False')?.message ||
      workspace?.status.conditions?.[0]?.message ||
      'Check recent Kubernetes events below.'
  );

  /** The app being started gives the window its colour: logo, progress and background. */
  const logo = $derived(
    workspace?.template
      ? templateLogo({ name: workspace.spec.templateRef, displayName: workspace.template.displayName ?? '', icon: workspace.template.icon })
      : null
  );
  const tint = $derived((logo && brandColor(logo, getKronosTheme() === 'light' ? 'light' : 'dark')) || 'var(--brand-keto)');

  // A clock for the whole start: waiting feels shorter when you see it move.
  let now = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(t);
  });
  const opened = Date.now();
  const elapsed = $derived.by(() => {
    const t = Math.max(0, Math.round((now - opened) / 1000));
    return `${Math.floor(t / 60)}:${String(t % 60).padStart(2, '0')}`;
  });
  /** The newest event, in plain words, under the step it belongs to. */
  const latestEvent = $derived.by(() => {
    const evs = workspace?.status.recentEvents ?? [];
    const ev = evs[evs.length - 1];
    if (!ev) return '';
    const m = /^Pulling image "([^"]+)"/.exec(ev.message);
    if (m?.[1]) return `Downloading ${m[1].split('/').pop()}`;
    if (/^Successfully pulled image/.test(ev.message)) {
      const took = /in ([\d.]+m?s)/.exec(ev.message)?.[1];
      return took ? `Image ready after ${took}` : 'Image ready';
    }
    return ev.message.length > 90 ? `${ev.message.slice(0, 88)}…` : ev.message;
  });

  const stepItems = $derived<StepItem[]>(
    STAGES.map((stage, idx) => ({
      label: stage.label,
      hint: stage.hint,
      detail:
        idx === currentIndex && !isFailed && !isStopped && !isTerminal
          ? latestEvent || undefined
          : undefined
    }))
  );

  const eventItems = $derived<TimelineItem[]>(
    (workspace?.status.recentEvents ?? []).map((ev) => ({
      time: ev.timestamp
        ? new Date(ev.timestamp).toLocaleTimeString([], {
            hour: '2-digit',
            minute: '2-digit',
            second: '2-digit'
          })
        : '',
      title: ev.reason,
      detail: ev.message,
      tone: ev.eventType === 'Warning' ? 'warning' : 'info'
    }))
  );
</script>

<div class="boot-root" style:--boot={tint}>
  <div class="boot-bg" aria-hidden="true"><AsciiLayer variant="hexdump" cell={12} ink={tint} strength={0.32} speed={0.5} /></div>

  <div class="boot-card">
    <div class="boot-head">
      {#if logo}<BrandMark icon={logo} size={36} />{/if}
      <div class="boot-name">
        <h1 class="boot-title">
          {workspace?.template?.displayName || workspace?.spec.templateRef || 'Starting workspace'}
        </h1>
        <p class="boot-sub">
          {workspace?.name ?? 'initializing'}
          {#if workspace?.status.nodeName}
            {' · '}<span>{workspace.status.nodeName}</span>
          {/if}
        </p>
      </div>
      {#if isTerminal}
        <Status tone="danger">{deleted ? 'Deleted' : 'Unavailable'}</Status>
      {:else if isStopped}
        <Status>Stopped</Status>
      {:else if isFailed}
        <Status tone="danger">Failed</Status>
      {:else}
        <span class="boot-time" title="Time since you opened this page">{elapsed}</span>
      {/if}
    </div>

    {#if isTerminal}
      <Callout tone="danger" word={deleted ? 'Deleted' : 'Error'}>
        {fatalError || 'This workspace is no longer available.'}
      </Callout>
    {:else if isStopped}
      <Callout tone="info" word="Stopped">
        This workspace is stopped.
      </Callout>
    {:else}
      {#if isFailed}
        <Callout tone="danger" word="Failed">
          {failedMessage}
        </Callout>
      {/if}

      <div class="boot-steps">
        <Steps
          items={stepItems}
          current={currentIndex}
          running={!isFailed && !isStopping}
          failed={isFailed}
          vertical
        />
      </div>
    {/if}

    {#if eventItems.length > 0}
      <SectionDisclosure
        title="What the cluster reports"
        summary={[`${eventItems.length} event${eventItems.length === 1 ? '' : 's'}`]}
        bind:open={eventsOpen}
      >
        <div class="boot-events">
          <Timeline dense items={eventItems} />
        </div>
      </SectionDisclosure>
    {/if}

    <div class="boot-foot">
      {#if isTerminal}
        <span class="u-type-small u-muted">Return to the launcher to open another session.</span>
      {:else if sseError}
        <Status tone="warning">{sseError}</Status>
      {:else if isStopping}
        <span class="u-type-small u-muted">Stopping workspace…</span>
      {:else if isStopped}
        <span class="u-type-small u-muted">Start it again to reconnect.</span>
      {:else if isFailed}
        <span class="u-type-small u-muted">Retry starting or check the events above.</span>
      {:else}
        <span class="u-type-small u-muted">This usually takes under a minute.</span>
      {/if}
      <div class="boot-foot-actions">
        {#if (isStopped || isFailed) && onretry}
          <Button variant="primary" size="sm" loading={retrying} onclick={onretry}>
            {isStopped ? 'Start workspace' : 'Retry'}
          </Button>
        {/if}
        <Button href="/" variant="ghost" size="sm">Back to the launcher</Button>
      </div>
    </div>
  </div>
</div>

<style>
  /* A machine is starting: a memory dump scrolls by behind the card, gone around it. */
  .boot-bg { position: absolute; inset: 0; mask-image: radial-gradient(ellipse 55% 60% at 50% 50%, transparent 25%, black 80%); }
  .boot-root {
    position: relative;
    isolation: isolate;
    height: 100%;
    width: 100%;
    display: grid;
    place-items: center;
    padding: var(--space-6);
    background: var(--bg-000);
  }

  .boot-card {
    position: relative;
    z-index: 1;
    width: 100%;
    max-width: 580px;
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    padding: var(--space-6);
    border-radius: var(--radius-lg);
    background: var(--bg-100);
    box-shadow: var(--shadow-pop);
  }

  .boot-head {
    display: flex;
    align-items: center;
    gap: var(--space-4);
  }

  .boot-name { flex: 1; min-width: 0; }
  /* The progress rail in the app's colour; the labels keep the text colour. */
  .boot-steps :global(.u-step-bar) { --ink: var(--boot); }

  .boot-title {
    margin: 0;
    font-size: 18px;
    line-height: 24px;
    font-weight: 600;
    color: var(--ink);
  }

  .boot-sub {
    margin: var(--space-1) 0 0;
    font-family: var(--font-mono);
    font-size: 13px;
    color: var(--ink-muted);
  }

  .boot-time { flex: none; font-family: var(--font-mono); font-size: 14px; line-height: 20px; color: var(--ink-muted); font-variant-numeric: tabular-nums; }
  .boot-events {
    max-height: 180px;
    overflow: auto;
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background: var(--bg-200);
  }

  .boot-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding-top: var(--space-3);
    border-top: 1px solid var(--line);
  }

  .boot-foot-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }
</style>
