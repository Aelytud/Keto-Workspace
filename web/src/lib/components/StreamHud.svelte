<script lang="ts">
  import { Button, ConfirmDialog, Status } from '@aelytud/kronos-ui';
  import type { WorkspaceDto } from '../types/keto.js';

  interface Props {
    workspace: WorkspaceDto;
    extending?: boolean;
    stopping?: boolean;
    resetting?: boolean;
    onextend: () => void;
    onstop: () => void;
    onresetpvc: () => void;
    onopenshare: () => void;
    ondisconnect: () => void;
    ontogglefullscreen: () => void;
    onopensecondarydisplay: () => void;
  }

  let {
    workspace,
    extending = false,
    stopping = false,
    resetting = false,
    onextend,
    onstop,
    onresetpvc,
    onopenshare,
    ondisconnect,
    ontogglefullscreen,
    onopensecondarydisplay
  }: Props = $props();

  let expanded = $state(false);
  let confirmResetOpen = $state(false);
  let nowMs = $state(Date.now());

  $effect(() => {
    if (typeof window === 'undefined') return;
    const timer = window.setInterval(() => {
      nowMs = Date.now();
    }, 1000);
    return () => window.clearInterval(timer);
  });

  const remainingSeconds = $derived.by(() => {
    const iso = workspace.status.idleShutdownAt;
    if (!iso) return null;
    return Math.max(0, Math.floor((new Date(iso).getTime() - nowMs) / 1000));
  });

  const showIdleWarning = $derived(
    remainingSeconds !== null && remainingSeconds <= workspace.idleWarningBeforeSecs
  );

  function formatDuration(secs: number): string {
    const m = Math.floor(secs / 60);
    const s = secs % 60;
    return `${m}:${s.toString().padStart(2, '0')}`;
  }
</script>

{#if showIdleWarning && remainingSeconds !== null}
  <div class="hud-warning" role="alert">
    <Status tone="warning">
      Idle shutdown in <span class="u-mono">{formatDuration(remainingSeconds)}</span>
    </Status>
    <Button size="sm" variant="primary" loading={extending} onclick={onextend}>
      Extend session
    </Button>
  </div>
{/if}

<div class="hud-anchor">
  <div class="hud-bar">
    <button
      type="button"
      class="hud-toggle"
      aria-expanded={expanded}
      onclick={() => (expanded = !expanded)}
    >
      <Status tone="success" quiet>{workspace.template?.displayName || workspace.name}</Status>
      {#if remainingSeconds !== null}
        <span class="hud-timer u-mono">{formatDuration(remainingSeconds)}</span>
      {/if}
    </button>

    {#if expanded}
      <span class="hud-sep" aria-hidden="true"></span>
      <Button size="sm" variant="ghost" icon="external" label="Fullscreen" onclick={ontogglefullscreen} />
      {#if workspace.template?.multiMonitor}
        <Button
          size="sm"
          variant="ghost"
          icon="plus"
          label="Secondary display"
          onclick={onopensecondarydisplay}
        />
      {/if}
      {#if !workspace.shareRole}
        <Button
          size="sm"
          variant="ghost"
          icon="refresh"
          label="Extend idle timer"
          loading={extending}
          onclick={onextend}
        />
        <Button size="sm" variant="ghost" icon="copy" label="Share session" onclick={onopenshare} />
        {#if workspace.resetAllowed}
          <Button
            size="sm"
            variant="ghost"
            icon="trash"
            label="Reset persistent PVC"
            loading={resetting}
            onclick={() => (confirmResetOpen = true)}
          />
        {/if}
        <Button
          size="sm"
          variant="danger"
          icon="power"
          label="Stop workspace"
          loading={stopping}
          onclick={onstop}
        />
      {/if}
      <Button
        size="sm"
        variant="ghost"
        icon="x"
        label="Disconnect (keep running)"
        onclick={ondisconnect}
      />
    {/if}
  </div>
</div>

<ConfirmDialog
  bind:open={confirmResetOpen}
  title="Reset persistent workspace"
  description="This permanently wipes and recreates the workspace PVC. Unsaved files in /config will be lost."
  confirmLabel="Wipe & reset PVC"
  tone="danger"
  loading={resetting}
  onconfirm={() => {
    confirmResetOpen = false;
    onresetpvc();
  }}
/>

<style>
  .hud-warning {
    position: fixed;
    top: var(--space-4);
    left: 50%;
    transform: translateX(-50%);
    z-index: 50;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-2) var(--space-4);
    border-radius: var(--radius-md);
    background: var(--bg-100);
    box-shadow: var(--shadow-pop);
  }

  .hud-anchor {
    position: fixed;
    top: var(--space-3);
    right: var(--space-3);
    z-index: 40;
  }

  .hud-bar {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 4px;
    border-radius: var(--radius-md);
    background: var(--bg-100);
    box-shadow: var(--shadow-pop);
  }

  .hud-toggle {
    font: inherit;
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: var(--control-sm);
    padding: 0 var(--space-2);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--ink);
    cursor: pointer;
  }

  .hud-toggle:hover {
    background: var(--hover);
  }

  .hud-timer {
    font-size: 12px;
    color: var(--ink-muted);
  }

  .hud-sep {
    width: 1px;
    height: 16px;
    background: var(--line-strong);
    margin: 0 2px;
  }
</style>
