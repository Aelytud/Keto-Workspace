<script lang="ts">
  import {
    AsciiField,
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
  }

  let { workspace, sseConnected, sseError }: Props = $props();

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

  const isFailed = $derived(workspace?.status.phase === 'Failed');

  const stepItems = $derived<StepItem[]>(
    STAGES.map((stage) => ({
      label: stage.label,
      hint: stage.hint
    }))
  );

  const eventItems = $derived<TimelineItem[]>(
    (workspace?.status.recentEvents ?? []).map((ev) => ({
      time: ev.timestamp ? new Date(ev.timestamp).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' }) : '–',
      title: ev.reason,
      detail: ev.message,
      tone: ev.eventType === 'Warning' ? 'warning' : 'info'
    }))
  );
</script>

<div class="boot-root">
  <AsciiField pattern="flow" fade="edges" animate />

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
      <Status tone={sseConnected ? 'success' : 'warning'}>
        {sseConnected ? 'Live SSE' : 'Connecting'}
      </Status>
    </div>

    {#if isFailed}
      <Callout tone="danger" word="Failed">
        {workspace?.status.conditions?.[0]?.message || 'Check recent Kubernetes events below.'}
      </Callout>
    {/if}

    <Steps
      items={stepItems}
      current={currentIndex}
      running={!isFailed}
      failed={isFailed}
      vertical
    />

    {#if eventItems.length > 0}
      <Section title="Kubernetes events">
        <div class="boot-events">
          <Timeline dense items={eventItems} />
        </div>
      </Section>
    {/if}

    <div class="boot-foot">
      {#if sseError}
        <Status tone="warning">{sseError}</Status>
      {:else}
        <span class="u-muted" style:font-size="13px">Waiting for Selkies stream readiness…</span>
      {/if}
      <Button href="/workspaces" variant="ghost" size="sm">Back to workspaces</Button>
    </div>
  </div>
</div>

<style>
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
</style>
