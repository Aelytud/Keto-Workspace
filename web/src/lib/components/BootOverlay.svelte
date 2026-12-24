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

  const opened = Date.now();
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

<div class="boot-root">
  <div class="boot-bg" aria-hidden="true"><AsciiLayer variant="hexdump" cell={12} ink={tint} strength={0.32} speed={0.5} /></div>
  <div class="boot-card">
    <StartCard
      title={workspace?.template?.displayName || workspace?.spec.templateRef || 'Starting workspace'}
      sub={[workspace?.name ?? 'initializing', workspace?.status.nodeName].filter(Boolean).join(' · ')}
      {logo}
      {tint}
      since={opened}
      state={isTerminal || isFailed ? 'failed' : isStopped || isStopping ? 'idle' : 'running'}
      word={isTerminal ? (deleted ? 'Deleted' : 'Unavailable') : isStopped ? 'Stopped' : isStopping ? 'Stopping' : undefined}
      steps={isTerminal || isStopped ? [] : stepItems}
      current={currentIndex}
      problem={isTerminal ? fatalError || 'This workspace is no longer available.' : isFailed ? failedMessage : undefined}
      events={eventItems}
      note={isTerminal
        ? 'Return to the launcher to open another session.'
        : sseError
          ? sseError
          : isStopping
            ? 'The workspace is stopping.'
            : isStopped
              ? 'Start it again to reconnect.'
              : isFailed
                ? 'Retry starting or check the events above.'
                : 'This usually takes under a minute.'}
    >
      {#snippet actions()}
        <Button href="/" variant="ghost" size="sm">Back to the launcher</Button>
        {#if (isStopped || isFailed) && onretry}
          <Button variant="primary" size="sm" loading={retrying} onclick={onretry}>{isStopped ? 'Start workspace' : 'Retry'}</Button>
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
</style>
