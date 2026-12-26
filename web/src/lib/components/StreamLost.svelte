<script lang="ts">
  /* The connection to a running session broke: the last picture stays, dimmed, until the stream is back. */
  import { Button } from '@aelytud/kronos-ui';
  import { fade } from 'svelte/transition';

  interface Props {
    /** Seconds without a connection. */
    waited: number;
    onreload: () => void;
    onleave: () => void;
  }
  let { waited, onreload, onleave }: Props = $props();
  const long = $derived(waited >= 10);
</script>

<div class="lost" role="status" in:fade={{ duration: 200, delay: 400 }} out:fade={{ duration: 200 }}>
  <div class="card">
    <strong>Connecting again{#if long}<span class="u-mono waited">{waited} s</span>{/if}</strong>
    <div class="bar" aria-hidden="true"></div>
    <p>{long ? 'Your session still runs, only the way to it is broken. Mostly the network is the reason.' : 'Your session still runs, nothing is lost.'}</p>
    {#if long}
      <div class="actions">
        <Button size="sm" variant="ghost" onclick={onleave}>Back to the start page</Button>
        <Button size="sm" variant="primary" onclick={onreload}>Connect again</Button>
      </div>
    {/if}
  </div>
</div>

<style>
  .lost { position: absolute; inset: 0; z-index: 39; display: grid; place-items: center; padding: var(--space-6); background: rgb(0 0 0 / 55%); }
  .card { width: 100%; max-width: 380px; display: grid; gap: var(--space-3); padding: var(--space-4) var(--space-6); background: var(--bg-100); color: var(--ink); border: 1px solid var(--line-strong); border-radius: 12px; font-size: 14px; }
  strong { display: flex; justify-content: space-between; font-weight: 600; }
  .waited { font-weight: 400; color: var(--ink-muted); }
  p { margin: 0; color: var(--ink-muted); }
  .bar { position: relative; height: 2px; overflow: hidden; background: var(--line-strong); border-radius: 1px; }
  .bar::after { content: ''; position: absolute; inset: 0 65% 0 0; background: var(--ink); animation: slide 1.4s ease-in-out infinite alternate; }
  .actions { display: flex; justify-content: flex-end; gap: var(--space-2); }
  @keyframes slide { to { transform: translateX(186%); } }
  @media (prefers-reduced-motion: reduce) { .bar::after { animation: none; inset: 0; } }
</style>
