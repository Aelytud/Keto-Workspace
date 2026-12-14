<script lang="ts">
  import { Button, ConfirmDialog, Icon, Status, type IconName } from '@aelytud/kronos-ui';
  import { fly } from 'svelte/transition';
  import TemplateLogo from './TemplateLogo.svelte';
  import { since } from '$lib/workspace.js';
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

  const runningFor = $derived(since(workspace.status.startedAt, nowMs));

  let rootEl = $state<HTMLElement>();
  $effect(() => {
    if (!expanded) return;
    const away = (e: PointerEvent) => {
      if (rootEl && !rootEl.contains(e.target as Node)) expanded = false;
    };
    const esc = (e: KeyboardEvent) => {
      if (e.key === 'Escape') expanded = false;
    };
    window.addEventListener('pointerdown', away, true);
    window.addEventListener('keydown', esc);
    // The stream iframe swallows clicks; losing focus to it also closes the menu.
    window.addEventListener('blur', close);
    return () => {
      window.removeEventListener('pointerdown', away, true);
      window.removeEventListener('keydown', esc);
      window.removeEventListener('blur', close);
    };
  });
  function close(): void {
    expanded = false;
  }
  function run(fn: () => void): () => void {
    return () => {
      expanded = false;
      fn();
    };
  }

  interface Item {
    icon: IconName;
    label: string;
    hint?: string;
    onclick: () => void;
    tone?: 'danger';
    busy?: boolean;
  }
  const items = $derived.by((): Item[][] => {
    const view: Item[] = [{ icon: 'external', label: 'Fullscreen', hint: 'F11 also works', onclick: run(ontogglefullscreen) }];
    if (workspace.template?.multiMonitor) view.push({ icon: 'plus', label: 'Second display', hint: 'Opens in a new window', onclick: run(onopensecondarydisplay) });
    if (workspace.shareRole) return [view, [{ icon: 'arrow-left', label: 'Leave', onclick: run(ondisconnect) }]];
    const session: Item[] = [
      { icon: 'refresh', label: 'Keep it running', hint: 'Resets the idle timer', onclick: run(onextend), busy: extending },
      { icon: 'copy', label: 'Share', hint: 'Let someone watch or help', onclick: run(onopenshare) }
    ];
    const end: Item[] = [{ icon: 'arrow-left', label: 'Leave', hint: 'Keeps running in the background', onclick: run(ondisconnect) }];
    if (workspace.resetAllowed) end.push({ icon: 'trash', label: 'Wipe home folder', onclick: run(() => (confirmResetOpen = true)), busy: resetting });
    end.push({ icon: 'power', label: 'Stop', onclick: run(onstop), tone: 'danger', busy: stopping });
    return [view, session, end];
  });

  function formatDuration(secs: number): string {
    const m = Math.floor(secs / 60);
    const s = secs % 60;
    return `${m}:${s.toString().padStart(2, '0')}`;
  }
</script>

{#if showIdleWarning && remainingSeconds !== null}
  <div class="hud-warning" role="alert" transition:fly={{ y: -12, duration: 200 }}>
    <Status tone="warning">
      Stops in <span class="u-mono">{formatDuration(remainingSeconds)}</span> because nothing happened
    </Status>
    <Button size="sm" variant="primary" loading={extending} onclick={onextend}>Keep it running</Button>
  </div>
{/if}

<div class="hud" class:is-open={expanded} bind:this={rootEl}>
  <button
    type="button"
    class="hud-tab"
    aria-expanded={expanded}
    aria-label="Workspace menu"
    title="Workspace menu"
    onclick={() => (expanded = !expanded)}
  >
    <span class="hud-grip" aria-hidden="true"></span>
    <span class="hud-tab-name">{workspace.template?.displayName || workspace.name}</span>
    <Icon name="chevron-down" size={12} class="hud-caret" />
  </button>

  {#if expanded}
    <div class="hud-panel" role="menu" transition:fly={{ y: -8, duration: 160 }}>
      <div class="hud-head">
        <TemplateLogo template={workspace.template} size={18} box={34} radius={8} />
        <span class="hud-head-text">
          <strong>{workspace.template?.displayName || workspace.name}</strong>
          <span>{runningFor ? `Running for ${runningFor}` : 'Running'}{remainingSeconds !== null ? ` · stops after ${Math.ceil(remainingSeconds / 60)} min idle` : ''}</span>
        </span>
      </div>
      {#each items as group, gi (gi)}
        <div class="hud-group">
          {#each group as it (it.label)}
            <button type="button" role="menuitem" class="hud-item" class:is-danger={it.tone === 'danger'} disabled={it.busy} onclick={it.onclick}>
              <Icon name={it.icon} size={15} />
              <span class="hud-item-label">{it.label}</span>
              {#if it.hint}<span class="hud-item-hint">{it.hint}</span>{/if}
            </button>
          {/each}
        </div>
      {/each}
    </div>
  {/if}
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
    position: absolute;
    top: var(--space-4);
    left: 50%;
    translate: -50% 0;
    z-index: 50;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: 6px 6px 6px var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--bg-100);
    box-shadow: var(--shadow-pop);
  }

  /* A slim tab hanging from the top edge, out of the way of the desktop's own panels. */
  .hud {
    position: absolute;
    top: 0;
    left: 50%;
    translate: -50% 0;
    z-index: 40;
    display: flex;
    flex-direction: column;
    align-items: center;
  }
  .hud-tab {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 22px;
    padding: 0 12px;
    border: 0;
    border-radius: 0 0 10px 10px;
    background: color-mix(in srgb, var(--bg-100) 88%, transparent);
    box-shadow: inset 0 -1px 0 var(--line-strong), inset 1px 0 0 var(--line), inset -1px 0 0 var(--line);
    color: var(--ink-muted);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
    opacity: 0.55;
    transform: translateY(-8px);
    transition: transform 180ms cubic-bezier(0.2, 0.8, 0.2, 1), opacity 160ms ease, color 160ms ease;
  }
  .hud-tab:hover,
  .hud-tab:focus-visible,
  .hud.is-open .hud-tab {
    opacity: 1;
    transform: none;
    color: var(--ink);
  }
  .hud-tab:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
  .hud-grip { width: 6px; height: 6px; border-radius: 50%; background: var(--success); }
  .hud-tab-name { max-width: 220px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hud :global(.hud-caret) { transition: rotate 160ms ease; }
  .hud.is-open :global(.hud-caret) { rotate: 180deg; }

  .hud-panel {
    margin-top: 8px;
    width: 300px;
    padding: 6px;
    border-radius: 14px;
    background: var(--bg-100);
    box-shadow: inset 0 0 0 1px var(--line-strong), var(--shadow-pop);
  }
  .hud-head { display: flex; align-items: center; gap: 10px; padding: 8px 8px 10px; }
  .hud-head-text { display: flex; flex-direction: column; min-width: 0; }
  .hud-head-text strong { font-size: 14px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hud-head-text span { font-size: 12px; color: var(--ink-muted); }
  .hud-group { padding: 4px 0; border-top: 1px solid var(--line); }
  .hud-item {
    display: grid;
    grid-template-columns: 16px 1fr;
    align-items: center;
    column-gap: 10px;
    width: 100%;
    padding: 7px 8px;
    border: 0;
    border-radius: 8px;
    background: none;
    color: var(--ink);
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  .hud-item:hover { background: var(--hover); }
  .hud-item:focus-visible { outline: 2px solid var(--focus); outline-offset: -2px; }
  .hud-item:disabled { opacity: 0.5; cursor: progress; }
  .hud-item :global(svg) { color: var(--ink-muted); }
  .hud-item-hint { grid-column: 2; font-size: 12px; color: var(--ink-subtle); }
  .hud-item.is-danger, .hud-item.is-danger :global(svg) { color: var(--danger); }
  @media (prefers-reduced-motion: reduce) { .hud-tab { transition: none; } }
</style>
