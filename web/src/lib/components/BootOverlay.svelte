<script lang="ts">
  import {
    AsciiLayer,
    Button,
    Callout,
    Section,
    Status,
    Steps,
    Timeline,
    type StepItem,
    type TimelineItem
  } from '@aelytud/kronos-ui';
  import type { WorkspaceDto, WorkspacePhase } from '../types/keto.js';

  interface Props {
    workspace: WorkspaceDto | null;
    sseConnected: boolean;
    sseError: string | null;
    deleted?: boolean;
    fatalError?: string | null;
    retrying?: boolean;
    onretry?: () => void;
  }

  let {
    workspace,
    sseConnected,
    sseError,
    deleted = false,
    fatalError = null,
    retrying = false,
    onretry
  }: Props = $props();

  const STAGES: Array<{ key: WorkspacePhase; label: string; hint: string }> = [
    { key: 'Pending', label: 'Scheduling', hint: 'Validating quotas and scheduling pod' },
    { key: 'PullingImage', label: 'Pulling image', hint: 'Ensuring container image is on node' },
    { key: 'Starting', label: 'Starting Selkies', hint: 'Initializing desktop stream on port 3000' },
    { key: 'Ready', label: 'Ready', hint: 'Connecting encrypted Selkies stream' }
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

  const stepItems = $derived<StepItem[]>(
    STAGES.map((stage) => ({
      label: stage.label,
      hint: stage.hint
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
  <div class="boot-bg" aria-hidden="true"><AsciiLayer variant="hexdump" cell={12} strength={0.18} speed={0.5} /></div>

  <div class="boot-card">
    <div class="boot-head">
      <div>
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
        <Status tone={sseConnected ? 'success' : 'warning'}>
          {sseConnected ? 'Live SSE' : 'Connecting'}
        </Status>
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

      <Steps
        items={stepItems}
        current={currentIndex}
        running={!isFailed && !isStopping}
        failed={isFailed}
        vertical
      />
    {/if}

    {#if eventItems.length > 0}
      <Section title="Kubernetes events">
        <div class="boot-events">
          <Timeline dense items={eventItems} />
        </div>
      </Section>
    {/if}

    <div class="boot-foot">
      {#if isTerminal}
        <span class="u-muted" style:font-size="13px">Return to the launcher to open another session.</span>
      {:else if sseError}
        <Status tone="warning">{sseError}</Status>
      {:else if isStopping}
        <span class="u-muted" style:font-size="13px">Stopping workspace…</span>
      {:else if isStopped}
        <span class="u-muted" style:font-size="13px">Start it again to reconnect.</span>
      {:else if isFailed}
        <span class="u-muted" style:font-size="13px">Retry starting or check the events above.</span>
      {:else}
        <span class="u-muted" style:font-size="13px">Waiting for Selkies stream readiness…</span>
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
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
  }

  .boot-title {
    margin: 0;
    font-size: 18px;
    line-height: 24px;
    font-weight: 600;
    color: var(--ink);
  }

  .boot-sub {
    margin: 4px 0 0;
    font-family: var(--font-mono);
    font-size: 13px;
    color: var(--ink-muted);
  }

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
