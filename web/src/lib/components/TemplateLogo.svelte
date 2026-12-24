<script lang="ts" module>
  import type { RailIconName } from '@aelytud/kronos-ui';

  /** A plain line icon for what a template is, for when there is no brand mark. */
  export function kindIcon(category?: string, name?: string): RailIconName {
    const k = `${category ?? ''} ${name ?? ''}`.toLowerCase();
    if (/browser|web|firefox|chrom/.test(k)) return 'globe';
    if (/dev|code|ide|terminal|shell/.test(k)) return 'code';
    if (/gam|steam/.test(k)) return 'gamepad';
    if (/desktop|ubuntu|debian|xfce|kde|gnome|linux/.test(k)) return 'monitor';
    return 'window';
  }
</script>

<script lang="ts">
  import { BrandMark, Icon } from '@aelytud/kronos-ui';
  import { templateLogo } from '$lib/workspace.js';

  /**
   * Logo of a workspace template. Without a known brand mark it shows a plain line icon for what
   * the template is (desktop, browser, development …), never letters standing in for a logo.
   */
  interface Props {
    template: { name: string; displayName: string; category?: string; icon?: string } | undefined;
    size?: number;
    /** Square box around the mark in px; 0 for none. */
    box?: number;
    radius?: number;
  }
  let { template, size = 20, box = 0, radius = 10 }: Props = $props();
  const icon = $derived(templateLogo(template));

</script>

<span class="tlogo" class:boxed={box > 0} style:width={box ? `${box}px` : undefined} style:height={box ? `${box}px` : undefined} style:border-radius="{radius}px">
  {#if icon}<BrandMark {icon} {size} />{:else}<Icon name={kindIcon(template?.category, `${template?.name ?? ''} ${template?.displayName ?? ''}`)} size={Math.round(size * 0.85)} class="tlogo-i" />{/if}
</span>

<style>
  .tlogo { display: inline-grid; place-items: center; flex: none; color: var(--ink); }
  .tlogo.boxed { background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line-strong); }
  .tlogo :global(.tlogo-i) { color: var(--ink-muted); }
</style>
