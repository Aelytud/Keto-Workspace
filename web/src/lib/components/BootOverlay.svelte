<script lang="ts">
  import {
    AsciiLayer,
    Button,
    StartCard,
    brandColor,
    getKronosTheme,
    type StepItem,
    type TimelineItem
  } from '@aelytud/kronos-ui';
  import { untrack } from 'svelte';
  import { failText, failedStep, templateLogo } from '../workspace.js';
  import type { WorkspaceDto, WorkspacePhase } from '../types/keto.js';

  interface Props {
    workspace: WorkspaceDto | null;
    sseError: string | null;
    deleted?: boolean;
    fatalError?: string | null;
    retrying?: boolean;
    onretry?: () => void;
    /** The session runs, but no picture has come for a while. */
    slow?: boolean;
    onreload?: () => void;
  }

  let {
    workspace,
    sseError,
    deleted = false,
    fatalError = null,
    retrying = false,
    onretry,
    slow = false,
    onreload
  }: Props = $props();

  const STAGES: Array<{ key: WorkspacePhase; label: string; hint: string }> = [
    { key: 'Pending', label: 'Finding a place', hint: 'Picking a node with room' },
    { key: 'PullingImage', label: 'Getting the image', hint: 'Downloaded once per node, quick after that' },
    { key: 'Starting', label: 'Starting up', hint: 'The app boots and its picture comes up' },
    { key: 'Ready', label: 'Connecting', hint: 'Opening the encrypted stream to this browser' }
  ];

  const currentIndex = $derived.by(() => {
    const phase = workspace?.status.phase ?? 'Pending';
    if (workspace && phase === 'Failed') return failedStep(workspace);
    const idx = STAGES.findIndex((s) => s.key === phase);
    return idx >= 0 ? idx : 0;
  });

  const isTerminal = $derived(deleted || Boolean(fatalError));
  const isStopped = $derived(!isTerminal && workspace?.status.phase === 'Stopped');
  const isStopping = $derived(!isTerminal && workspace?.status.phase === 'Stopping');
  const isFailed = $derived(!isTerminal && workspace?.status.phase === 'Failed');

  const failedMessage = $derived(workspace ? failText(workspace) : '');

  /** The app being started gives the window its colour: logo, progress and background. */
  const logo = $derived(
    workspace?.template
      ? templateLogo({ name: workspace.spec.templateRef, displayName: workspace.template.displayName ?? '', icon: workspace.template.icon })
      : null
  );
  const tint = $derived((logo && brandColor(logo, getKronosTheme() === 'light' ? 'light' : 'dark')) || 'var(--brand-keto)');

  const opened = Date.now();
  /** Opening a session that already runs takes a moment only: the card comes when it takes longer. */
  const running = untrack(() => workspace?.status.phase === 'Ready');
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
        idx === currentIndex && stage.key !== 'Ready' && !isFailed && !isStopped && !isTerminal
          ? latestEvent || undefined
          : undefined
    }))
  );

  const eventItems = $derived<TimelineItem[]>(
    (workspace?.status.recentEvents ?? []).map((ev) => ({
      time: ev.timestamp
        ? new Date(ev.timestamp).toLocaleTimeString('en', {
            hour12: false,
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

<div class="boot-root">
  <div class="boot-bg" aria-hidden="true"><AsciiLayer variant="hexdump" cell={12} ink={tint} strength={0.32} speed={0.5} /></div>
  <div class="boot-card" class:running>
    <StartCard
      title={workspace?.template?.displayName || workspace?.spec.templateRef || (isTerminal ? 'Not available' : 'Opening')}
      sub={workspace?.status.nodeName ? `on ${workspace.status.nodeName}` : undefined}
      {logo}
      {tint}
      since={opened}
      state={isTerminal || isFailed ? 'failed' : isStopped || isStopping ? 'idle' : 'running'}
      word={isTerminal ? (deleted ? 'Deleted' : 'Unavailable') : isStopped ? 'Stopped' : isStopping ? 'Stopping' : undefined}
      steps={isTerminal || isStopped || isStopping ? [] : stepItems}
      current={currentIndex}
      problem={isTerminal ? fatalError || 'This session is gone.' : isFailed ? failedMessage : undefined}
      events={eventItems}
      note={isTerminal
        ? deleted ? 'It was deleted. Open something else from the start page.' : 'Open something else from the start page.'
        : sseError
          ? 'No connection to Keto. Trying again.'
          : isStopping
            ? 'It closes by itself, nothing to do.'
            : isStopped
              ? workspace?.spec.ephemeral ? 'It kept no files. Starting it begins clean.' : 'Your files are kept. Start it to go on.'
              : isFailed
                ? 'Try again, or ask an administrator if it keeps failing.'
                : slow
                  ? 'It runs, but its picture does not reach this browser. Mostly the network is the reason: try another one, or switch off a VPN.'
                  : 'This usually takes under a minute.'}
    >
      {#snippet actions()}
        <Button href="/" variant="ghost" size="sm">Back to the start page</Button>
        {#if slow && onreload}
          <Button variant="primary" size="sm" onclick={onreload}>Connect again</Button>
        {/if}
        {#if (isStopped || isFailed) && onretry}
          <Button variant="primary" size="sm" loading={retrying} onclick={onretry}>{isStopped ? 'Start' : 'Try again'}</Button>
        {/if}
      {/snippet}
    </StartCard>
  </div>
</div>

<style>
  /* A machine is starting: a memory dump scrolls by behind the card, gone around it. */
  .boot-bg { position: absolute; inset: 0; mask-image: radial-gradient(ellipse 55% 60% at 50% 50%, transparent 25%, black 80%); }
  .boot-root { position: relative; isolation: isolate; height: 100%; width: 100%; display: grid; place-items: center; padding: var(--space-6); overflow: auto; background: var(--bg-000); }
  .boot-card { position: relative; z-index: 1; width: 100%; max-width: 580px; }
  .running { animation: appear 200ms 700ms both; }
  @keyframes appear { from { opacity: 0; } }
</style>
