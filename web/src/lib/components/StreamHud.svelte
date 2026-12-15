<script lang="ts">
  /*
   * Keto's control panel for a running stream; Selkies' own sidebar is switched off by the
   * operator. A slim handle on the left edge opens a drawer over the stream. When the stream is
   * served from Keto's own origin (path routing), the drawer drives Selkies directly over
   * postMessage: clipboard, upload, resolution, scaling, sound and microphone, and live fps.
   * On another origin only the session actions are offered.
   */
  import { Button, ConfirmDialog, Icon, Segmented, Slider, Switch, type IconName } from '@aelytud/kronos-ui';
  import { fly, fade } from 'svelte/transition';
  import { cubicOut } from 'svelte/easing';
  import TemplateLogo from './TemplateLogo.svelte';
  import { since } from '$lib/workspace.js';
  import type { WorkspaceDto } from '../types/keto.js';

  interface Props {
    workspace: WorkspaceDto;
    /** The stream iframe; needed for the controls that talk to Selkies. */
    frame?: HTMLIFrameElement | null;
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
    frame = null,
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

  let open = $state(false);
  let confirmResetOpen = $state(false);
  let nowMs = $state(Date.now());

  $effect(() => {
    const timer = window.setInterval(() => (nowMs = Date.now()), 1000);
    return () => window.clearInterval(timer);
  });

  const remainingSeconds = $derived.by(() => {
    const iso = workspace.status.idleShutdownAt;
    if (!iso) return null;
    return Math.max(0, Math.floor((new Date(iso).getTime() - nowMs) / 1000));
  });
  const showIdleWarning = $derived(remainingSeconds !== null && remainingSeconds <= workspace.idleWarningBeforeSecs);
  const runningFor = $derived(since(workspace.status.startedAt, nowMs));
  const name = $derived(workspace.template?.displayName || workspace.name);
  const viewer = $derived(Boolean(workspace.shareRole));

  // Selkies only accepts messages from its own origin, which is ours with path routing.
  const origin = $derived.by(() => {
    try {
      return new URL(workspace.streamUrl, window.location.href).origin;
    } catch {
      return '';
    }
  });
  const direct = $derived(origin === window.location.origin);
  function send(msg: Record<string, unknown>): void {
    if (!direct) return;
    try {
      frame?.contentWindow?.postMessage(msg, origin);
    } catch {
      /* the stream is reloading */
    }
  }

  // Settings this browser chose for this workspace; Selkies keeps its own copy as well.
  type Prefs = { res: string; scale: number; sound: boolean; volume: number; mic: boolean };
  const key = $derived(`keto.stream.${workspace.name}`);
  let prefs = $state<Prefs>({ res: 'fit', scale: 100, sound: true, volume: 100, mic: false });
  $effect(() => {
    try {
      const raw = localStorage.getItem(key);
      if (raw) prefs = { ...prefs, ...JSON.parse(raw) };
    } catch {
      /* ignore broken entries */
    }
  });
  function save(next: Partial<Prefs>): void {
    prefs = { ...prefs, ...next };
    try {
      localStorage.setItem(key, JSON.stringify(prefs));
    } catch {
      /* private mode */
    }
  }

  const RES: Record<string, [number, number]> = { '1080': [1920, 1080], '1440': [2560, 1440], '2160': [3840, 2160] };
  function setRes(v: string): void {
    save({ res: v });
    const r = RES[v];
    send(r ? { type: 'setManualResolution', width: r[0], height: r[1] } : { type: 'resetResolutionToWindow' });
  }
  function setScale(pct: number): void {
    save({ scale: pct });
    send({ type: 'settings', settings: { scaling_dpi: Math.round((96 * pct) / 100 / 24) * 24 } });
  }
  function setSound(on: boolean): void {
    save({ sound: on });
    send({ type: 'pipelineControl', pipeline: 'audio', enabled: on });
  }
  function setVolume(v: number): void {
    save({ volume: v });
    send({ type: 'setVolume', value: v / 100 });
  }
  function setMic(on: boolean): void {
    save({ mic: on });
    send({ type: 'pipelineControl', pipeline: 'microphone', enabled: on });
  }

  // Clipboard: what the workspace copied shows up here; text typed here can be sent over.
  let clip = $state('');
  let clipFromRemote = $state(false);
  let clipSent = $state(false);
  function sendClip(): void {
    if (!clip) return;
    send({ type: 'clipboardUpdateFromUI', text: clip });
    clipFromRemote = false;
    clipSent = true;
    setTimeout(() => (clipSent = false), 1600);
  }

  // Uploads land in the home folder; Selkies reports progress on its own window.
  let upload = $state<{ name: string; state: 'busy' | 'done' | 'failed'; message?: string } | null>(null);
  function startUpload(): void {
    if (!direct || !frame?.contentWindow) return;
    frame.contentWindow.dispatchEvent(new CustomEvent('requestFileUpload', { detail: {} }));
  }

  type Stats = { fps?: number; audio?: boolean; mic?: boolean };
  let stats = $state<Stats>({});

  $effect(() => {
    const win = frame?.contentWindow;
    if (!direct || !win) return;
    const inner = (e: MessageEvent) => {
      const m = e.data as { type?: string; text?: string; payload?: { status?: string; fileName?: string; message?: string; progress?: number } };
      if (!m || typeof m !== 'object') return;
      if (m.type === 'clipboardContentUpdate' && typeof m.text === 'string' && m.text) {
        clip = m.text;
        clipFromRemote = true;
      } else if (m.type === 'fileUpload' && m.payload && m.payload.fileName !== 'clipboard-image') {
        const p = m.payload;
        const st = p.status === 'error' || p.status === 'warning' ? 'failed' : p.status === 'end' || p.status === 'complete' || p.progress === 100 ? 'done' : 'busy';
        upload = { name: p.fileName ?? 'file', state: st, message: p.message };
        if (st !== 'busy') setTimeout(() => (upload = upload?.state === st ? null : upload), 4000);
      }
    };
    const outer = (e: MessageEvent) => {
      if (e.origin !== origin || e.source !== win) return;
      const m = e.data as { type?: string; data?: { clientFps?: number; isAudioPipelineActive?: boolean; isMicrophoneActive?: boolean } };
      if (m?.type === 'stats' && m.data) stats = { fps: m.data.clientFps, audio: m.data.isAudioPipelineActive, mic: m.data.isMicrophoneActive };
    };
    win.addEventListener('message', inner);
    window.addEventListener('message', outer);
    return () => {
      try {
        win.removeEventListener('message', inner);
      } catch {
        /* frame navigated away */
      }
      window.removeEventListener('message', outer);
    };
  });

  // Live numbers only while the drawer is open.
  $effect(() => {
    if (!open || !direct) return;
    send({ type: 'getStats' });
    const t = window.setInterval(() => send({ type: 'getStats' }), 2000);
    return () => window.clearInterval(t);
  });

  // Reapply this browser's choices whenever the stream (re)loads.
  $effect(() => {
    const f = frame;
    if (!direct || !f) return;
    const apply = () =>
      setTimeout(() => {
        if (prefs.res !== 'fit') setRes(prefs.res);
        if (prefs.scale !== 100) setScale(prefs.scale);
        if (prefs.volume !== 100) setVolume(prefs.volume);
      }, 1500);
    f.addEventListener('load', apply);
    return () => f.removeEventListener('load', apply);
  });

  $effect(() => {
    if (!open) return;
    const esc = (e: KeyboardEvent) => {
      if (e.key === 'Escape') open = false;
    };
    window.addEventListener('keydown', esc);
    return () => window.removeEventListener('keydown', esc);
  });

  interface Tile {
    icon: IconName;
    label: string;
    onclick: () => void;
  }
  const tiles = $derived.by((): Tile[] => {
    const t: Tile[] = [{ icon: 'monitor', label: 'Fullscreen', onclick: () => { open = false; ontogglefullscreen(); } }];
    if (direct && !viewer) t.push({ icon: 'upload', label: 'Upload', onclick: startUpload });
    if (workspace.template?.multiMonitor) t.push({ icon: 'window', label: 'Display 2', onclick: onopensecondarydisplay });
    if (!viewer) t.push({ icon: 'share', label: 'Share', onclick: () => { open = false; onopenshare(); } });
    return t;
  });

  const fmt = (secs: number) => `${Math.floor(secs / 60)}:${(secs % 60).toString().padStart(2, '0')}`;
</script>

{#if showIdleWarning && remainingSeconds !== null}
  <div class="hud-warning" role="alert" transition:fly={{ y: -12, duration: 200 }}>
    <span>Stops in <span class="u-mono">{fmt(remainingSeconds)}</span>, nothing happened for a while</span>
    <Button size="sm" variant="primary" loading={extending} onclick={onextend}>Keep it running</Button>
  </div>
{/if}

<div class="hud" class:is-open={open}>
  {#if !open}
    <button type="button" class="hud-handle" aria-label="Open the {name} panel" title="Workspace panel" onclick={() => (open = true)} transition:fade={{ duration: 120 }}>
      <span class="hud-dot" aria-hidden="true"></span>
      <Icon name="chevron-right" size={14} />
    </button>
  {/if}

  {#if open}
    <button type="button" class="hud-scrim" aria-label="Close the panel" tabindex="-1" onclick={() => (open = false)} transition:fade={{ duration: 160 }}></button>
    <aside class="hud-drawer" aria-label="{name} panel" transition:fly={{ x: -24, duration: 200, easing: cubicOut }}>
      <header class="hud-head">
        <TemplateLogo template={workspace.template} size={18} box={36} radius={9} />
        <span class="hud-title">
          <strong>{name}</strong>
          <span>{viewer ? `Shared with you · ${workspace.shareRole}` : runningFor ? `Running for ${runningFor}` : 'Running'}</span>
        </span>
        <button type="button" class="hud-x" aria-label="Close" onclick={() => (open = false)}><Icon name="x" size={16} /></button>
      </header>

      <div class="hud-tiles" style:--n={tiles.length}>
        {#each tiles as t (t.label)}
          <button type="button" class="hud-tile" onclick={t.onclick}>
            <Icon name={t.icon} size={18} />
            <span>{t.label}</span>
          </button>
        {/each}
      </div>

      {#if upload}
        <p class="hud-upload is-{upload.state}" transition:fade={{ duration: 120 }}>
          {#if upload.state === 'busy'}<Icon name="spinner" size={14} />{:else if upload.state === 'done'}<Icon name="check" size={14} />{:else}<Icon name="alert-circle" size={14} />{/if}
          <span>{upload.state === 'busy' ? 'Uploading' : upload.state === 'done' ? 'Uploaded' : 'Upload failed:'} <strong>{upload.name}</strong>{#if upload.state === 'failed' && upload.message}{' '}{upload.message}{/if}</span>
        </p>
      {/if}

      <div class="hud-body">
        {#if direct}
          <section class="hud-sec">
            <h3>Clipboard</h3>
            <textarea
              class="hud-clip u-mono"
              rows="3"
              placeholder="Copy something in the workspace and it shows up here, or paste text to send it over."
              bind:value={clip}
              oninput={() => (clipFromRemote = false)}
            ></textarea>
            <div class="hud-row">
              <span class="hud-note">{clipFromRemote ? 'From the workspace' : ''}</span>
              {#if !viewer}
                <Button size="sm" disabled={!clip} onclick={sendClip}>{clipSent ? 'Sent' : 'Send to workspace'}</Button>
              {/if}
            </div>
          </section>

          {#if !viewer}
            <section class="hud-sec">
              <h3>Display</h3>
              <Segmented
                block
                value={prefs.res}
                items={[
                  { value: 'fit', label: 'Fit window' },
                  { value: '1080', label: '1080p' },
                  { value: '1440', label: '1440p' },
                  { value: '2160', label: '4K' }
                ]}
                onchange={setRes}
              />
              <Slider label="Scaling" min={100} max={300} step={25} value={prefs.scale} unit="%" onchange={setScale} />
            </section>
          {/if}

          <section class="hud-sec">
            <h3>Sound</h3>
            <Switch label="Speakers" checked={stats.audio ?? prefs.sound} onchange={setSound} />
            <Slider label="Volume" min={0} max={100} step={5} value={prefs.volume} unit="%" onchange={setVolume} />
            {#if !viewer}
              <Switch label="Microphone" checked={stats.mic ?? prefs.mic} onchange={setMic} />
            {/if}
          </section>
        {/if}
      </div>

      <footer class="hud-foot">
        {#if direct && typeof stats.fps === 'number'}
          <p class="hud-stats u-mono"><span class="hud-dot" aria-hidden="true"></span>{Math.round(stats.fps)} fps{#if remainingSeconds !== null && !viewer}{' · '}idle stop in {Math.ceil(remainingSeconds / 60)} min{/if}</p>
        {/if}
        {#if viewer}
          <Button block onclick={ondisconnect}><Icon name="log-out" size={14} /> Leave</Button>
        {:else}
          <div class="hud-actions">
            <Button loading={extending} onclick={onextend}>Keep running</Button>
            <Button onclick={ondisconnect}>Leave</Button>
            <Button variant="danger" loading={stopping} onclick={onstop}>Stop</Button>
          </div>
          {#if workspace.resetAllowed}
            <button type="button" class="hud-wipe" disabled={resetting} onclick={() => (confirmResetOpen = true)}>Wipe home folder</button>
          {/if}
        {/if}
      </footer>
    </aside>
  {/if}
</div>

<ConfirmDialog
  bind:open={confirmResetOpen}
  title="Wipe the home folder"
  description="Everything in the home folder of this workspace is deleted and it starts fresh. This cannot be undone."
  confirmLabel="Wipe home folder"
  tone="danger"
  loading={resetting}
  onconfirm={() => {
    confirmResetOpen = false;
    open = false;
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
    box-shadow: inset 0 0 0 1px var(--line-strong), var(--shadow-pop);
    font-size: 13px;
  }

  /* The handle: a small tab on the left edge, half hidden until the pointer comes near. */
  .hud-handle {
    position: absolute;
    top: 50%;
    left: 0;
    z-index: 40;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    width: 22px;
    height: 64px;
    translate: -8px -50%;
    border: 0;
    border-radius: 0 10px 10px 0;
    background: var(--bg-100);
    box-shadow: inset 0 0 0 1px var(--line-strong), 0 6px 18px rgb(0 0 0 / 0.35);
    color: var(--ink-muted);
    cursor: pointer;
    opacity: 0.6;
    transition: translate 180ms cubic-bezier(0.2, 0.8, 0.2, 1), opacity 160ms ease, color 160ms ease;
  }
  .hud-handle:hover,
  .hud-handle:focus-visible { translate: 0 -50%; opacity: 1; color: var(--ink); }
  .hud-handle:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
  .hud-dot { flex: none; width: 6px; height: 6px; border-radius: 50%; background: var(--success); }

  .hud-scrim { position: absolute; inset: 0; z-index: 41; border: 0; padding: 0; background: rgb(0 0 0 / 0.25); cursor: default; }

  .hud-drawer {
    position: absolute;
    top: 12px;
    bottom: 12px;
    left: 12px;
    z-index: 42;
    display: flex;
    flex-direction: column;
    width: 320px;
    max-width: calc(100% - 24px);
    padding: 8px;
    border-radius: 16px;
    background: var(--bg-100);
    box-shadow: inset 0 0 0 1px var(--line-strong), 0 24px 60px rgb(0 0 0 / 0.5);
  }

  .hud-head { display: flex; align-items: center; gap: 12px; padding: 8px 4px 12px 8px; }
  .hud-title { display: flex; flex-direction: column; flex: 1; min-width: 0; }
  .hud-title strong { font-size: 15px; font-weight: 600; line-height: 20px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hud-title span { font-size: 12px; line-height: 16px; color: var(--ink-muted); }
  .hud-x { display: grid; place-items: center; flex: none; width: 32px; height: 32px; border: 0; border-radius: 8px; background: none; color: var(--ink-muted); cursor: pointer; }
  .hud-x:hover { background: var(--hover); color: var(--ink); }

  .hud-tiles { display: grid; grid-template-columns: repeat(var(--n), 1fr); gap: 6px; }
  .hud-tile {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 64px;
    border: 0;
    border-radius: 8px;
    background: var(--bg-200);
    color: var(--ink);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
    transition: background-color 140ms ease, scale 120ms ease;
  }
  .hud-tile :global(svg) { color: var(--ink-muted); transition: color 140ms ease; }
  .hud-tile:hover { background: var(--hover-strong, var(--bg-300)); }
  .hud-tile:hover :global(svg) { color: var(--ink); }
  .hud-tile:active { scale: 0.97; }
  .hud-tile:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }

  .hud-upload { display: flex; align-items: center; gap: 8px; margin: 8px 0 0; padding: 8px 10px; border-radius: 8px; background: var(--bg-200); font-size: 12px; color: var(--ink-muted); }
  .hud-upload strong { color: var(--ink); font-weight: 500; }
  .hud-upload.is-done :global(svg) { color: var(--success); }
  .hud-upload.is-failed :global(svg) { color: var(--danger); }

  .hud-body { flex: 1; min-height: 0; overflow-y: auto; margin-top: 4px; }
  .hud-sec { display: flex; flex-direction: column; gap: 12px; padding: 16px 8px; border-top: 1px solid var(--line); }
  .hud-sec:first-child { margin-top: 8px; }
  .hud-sec h3 { margin: 0; font-size: 13px; font-weight: 600; }
  .hud-clip {
    width: 100%;
    min-height: 72px;
    padding: 8px 10px;
    border: 0;
    border-radius: 8px;
    background: var(--bg-000);
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--ink);
    font-size: 12px;
    line-height: 18px;
    resize: vertical;
  }
  .hud-clip:focus { outline: none; box-shadow: inset 0 0 0 1px var(--focus); }
  .hud-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .hud-note { font-size: 12px; color: var(--ink-muted); }

  .hud-foot { display: flex; flex-direction: column; gap: 8px; padding: 12px 4px 4px; border-top: 1px solid var(--line); }
  .hud-stats { display: flex; align-items: center; gap: 8px; margin: 0 4px 4px; font-size: 11px; color: var(--ink-muted); }
  .hud-actions { display: grid; grid-template-columns: 1.3fr 1fr 1fr; gap: 6px; }
  .hud-wipe { align-self: center; padding: 4px 8px; border: 0; border-radius: 6px; background: none; color: var(--ink-muted); font: inherit; font-size: 12px; cursor: pointer; }
  .hud-wipe:hover { color: var(--danger); }
  .hud-wipe:disabled { opacity: 0.5; cursor: progress; }

  @media (prefers-reduced-motion: reduce) { .hud-handle, .hud-tile { transition: none; } }
</style>
