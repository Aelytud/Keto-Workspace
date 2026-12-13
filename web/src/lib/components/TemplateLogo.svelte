<script lang="ts">
  import { BrandMark } from '@aelytud/kronos-ui';
  import { templateLogo } from '$lib/workspace.js';

  /** Logo of a workspace template, or its first two letters. */
  interface Props {
    template: { name: string; displayName: string } | undefined;
    size?: number;
    /** Square box around the mark in px; 0 for none. */
    box?: number;
    radius?: number;
  }
  let { template, size = 20, box = 0, radius = 10 }: Props = $props();
  const icon = $derived(templateLogo(template));
</script>

<span class="tlogo" class:boxed={box > 0} style:width={box ? `${box}px` : undefined} style:height={box ? `${box}px` : undefined} style:border-radius="{radius}px">
  {#if icon}<BrandMark {icon} {size} />{:else}<span class="tlogo-l" style:font-size="{Math.round(size * 0.62)}px">{(template?.displayName ?? '?').slice(0, 2)}</span>{/if}
</span>

<style>
  .tlogo { display: inline-grid; place-items: center; flex: none; color: var(--ink); }
  .tlogo.boxed { background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line-strong); }
  .tlogo-l { font-weight: 600; color: var(--ink-muted); line-height: 1; }
</style>
