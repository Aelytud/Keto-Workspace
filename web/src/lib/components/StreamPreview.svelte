<script lang="ts">
  /** The live stream of a session, scaled down into a box; not interactive. */
  interface Props {
    src: string;
    width: number;
    title: string;
  }
  let { src, width, title }: Props = $props();
  const scale = $derived(width / 1280);
</script>

<div class="pv" style:width="{width}px" style:height="{width * 9 / 16}px">
  <iframe {src} {title} tabindex="-1" style:transform="scale({scale})"></iframe>
</div>

<style>
  .pv { position: relative; overflow: hidden; background: var(--bg-200); }
  iframe { position: absolute; top: 0; left: 0; width: 1280px; height: 720px; border: 0; transform-origin: top left; pointer-events: none; }
</style>
