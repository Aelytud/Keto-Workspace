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

  // Settings this browser chose. The stream resolution is one choice for every workspace (like a
  // video player's quality); the rest is per workspace. Selkies keeps its own copy as well.
  type Prefs = { res: string; scale: number; sound: boolean; volume: number; mic: boolean };
  const key = $derived(`keto.stream.${workspace.name}`);
  const RES_KEY = 'keto.stream.resolution';
  let prefs = $state<Prefs>({ res: 'fit', scale: 100, sound: true, volume: 100, mic: false });
  $effect(() => {
    try {
      const raw = localStorage.getItem(key);
      if (raw) prefs = { ...prefs, ...JSON.parse(raw) };
      const res = localStorage.getItem(RES_KEY);
      if (res) prefs = { ...prefs, res };
    } catch {
      /* ignore broken entries */
    }
  });
  function save(next: Partial<Prefs>): void {
    prefs = { ...prefs, ...next };
    try {
      localStorage.setItem(key, JSON.stringify(prefs));
      if (next.res) localStorage.setItem(RES_KEY, next.res);
    } catch {
      /* private mode */
    }
  }

  const RES: Record<string, [number, number]> = { '720': [1280, 720], '1080': [1920, 1080], '1440': [2560, 1440], '2160': [3840, 2160] };
  /**
   * A fixed resolution is streamed at that size and stretched over the whole window by the
   * browser, like a video player switching quality: 1080p on a 4K screen fills it, it does not sit
   * small in a corner. An exact multiple (1080p on 4K) is scaled pixel for pixel and stays sharp.
   */
  function setRes(v: string): void {
    save({ res: v });
    const r = RES[v];
    if (r) {
      send({ type: 'setScaleLocally', value: true });
      send({ type: 'setManualResolution', width: r[0], height: r[1] });
    } else {
      send({ type: 'resetResolutionToWindow' });
    }
    styleFrame();
  }
  function styleFrame(): void {
    const doc = frame?.contentDocument;
    if (!direct || !doc?.head) return;
    let el = doc.getElementById('keto-stream-style');
    if (!el) {
      el = doc.createElement('style');
      el.id = 'keto-stream-style';
      doc.head.appendChild(el);
    }
    const r = RES[prefs.res];
    const px = (frame?.clientWidth ?? 0) * window.devicePixelRatio;
    const factor = r && px ? px / r[0] : 0;
    const exact = factor >= 2 && Math.abs(factor - Math.round(factor)) < 0.01;
    // Keto draws its own connection note; Selkies' would sit on top of the picture.
    el.textContent = `.connection-indicator{display:none!important}canvas{image-rendering:${exact ? 'pixelated' : 'auto'}}`;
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
  type Client = { transport?: string; codec?: string; resolution?: string; decoder?: string; connection?: string };
  type Sample = Record<string, unknown>;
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

  // The connection: Selkies says "poor" when frames pile up on the way. Keto then shows what it
  // knows (speed, frame rate, how the stream travels) and what helps, instead of a bare warning.
  let client = $state<Client>({});
  let sample = $state<Sample | null>(null);
  let poorSince = $state<number | null>(null);
  let connOpen = $state(false);
  const poor = $derived(client.connection === 'poor');
  $effect(() => {
    if (!direct) return;
    const t = window.setInterval(() => {
      const w = frame?.contentWindow as (Window & { stream_client?: Client; stream_stats?: { latest?: Sample | null }; fps?: number }) | null | undefined;
      try {
        const c = w?.stream_client;
        if (!c) return;
        client = { ...c };
        sample = w?.stream_stats?.latest ?? null;
        if (typeof w?.fps === 'number') stats = { ...stats, fps: w.fps };
      } catch {
        /* the stream is reloading */
      }
    }, 1000);
    return () => window.clearInterval(t);
  });
  $effect(() => {
    if (poor && poorSince === null) poorSince = Date.now();
    if (!poor) {
      poorSince = null;
      connOpen = false;
    }
  });
  // Selkies only measures while someone looks: on while the note or the drawer is open.
  $effect(() => {
    const watch = (poor || open) && direct;
    send({ type: 'statsOpen', open: watch });
  });
  const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);
  const latency = $derived(num(sample?.latency_ms) ?? num(sample?.rtt_ms) ?? num(sample?.latency) ?? num(sample?.rtt));
  const mbps = $derived(num(sample?.mbps));
  const connFacts = $derived(
    [
      typeof stats.fps === 'number' ? `${Math.round(stats.fps)} fps` : null,
      mbps !== null ? `${mbps.toFixed(1)} Mbit/s` : null,
      latency !== null ? `${Math.round(latency)} ms` : null
    ].filter(Boolean) as string[]
  );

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
        styleFrame();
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

{#if poor && direct}
  <div class="hud-conn" class:is-open={connOpen} role="status" transition:fly={{ y: -12, duration: 200 }}>
    <button type="button" class="hud-conn-head" aria-expanded={connOpen} onclick={() => (connOpen = !connOpen)}>
      <span class="hud-conn-dot" aria-hidden="true"></span>
      <span><strong>Weak connection</strong>{#if connFacts.length}<span class="u-mono"> · {connFacts.join(' · ')}</span>{/if}</span>
      <Icon name={connOpen ? 'chevron-up' : 'chevron-down'} size={14} />
    </button>
    {#if connOpen}
      <div class="hud-conn-body" transition:fade={{ duration: 120 }}>
        <p>The picture reaches you slower than the workspace draws it, so it may stutter or lag behind your input. Nothing is lost: what you type still arrives.</p>
        <dl>
          {#if client.transport}<dt>Path</dt><dd>{client.transport === 'webrtc' ? 'WebRTC (direct)' : 'WebSocket (through Keto)'}</dd>{/if}
          {#if client.resolution}<dt>Picture</dt><dd class="u-mono">{client.resolution}{client.codec ? ` · ${client.codec}` : ''}</dd>{/if}
          {#if mbps !== null}<dt>Speed</dt><dd class="u-mono">{mbps.toFixed(1)} Mbit/s</dd>{/if}
          {#if latency !== null}<dt>Delay</dt><dd class="u-mono">{Math.round(latency)} ms</dd>{/if}
          {#if typeof stats.fps === 'number'}<dt>Frames</dt><dd class="u-mono">{Math.round(stats.fps)} per second</dd>{/if}
          {#if poorSince}<dt>Since</dt><dd class="u-mono">{new Date(poorSince).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' })}</dd>{/if}
        </dl>
        <p class="hud-conn-tip">What helps: a lower resolution (1080p needs about a quarter of 4K), a wired network instead of Wi-Fi, pausing big downloads.</p>
        {#if !viewer && prefs.res !== '1080' && prefs.res !== '720'}
          <Button size="sm" onclick={() => setRes('1080')}>Switch to 1080p</Button>
        {/if}
      </div>
    {/if}
  </div>
{/if}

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

      <div class="hud-tools" role="toolbar" aria-label="Stream">
        {#each tiles as t (t.label)}
          <button type="button" class="hud-tool" onclick={t.onclick}>
            <Icon name={t.icon} size={15} />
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
            <h3>Clipboard{#if clipFromRemote}<span class="hud-tag">new from the workspace</span>{/if}</h3>
            <textarea
              class="hud-clip u-mono"
              rows="3"
              placeholder="Copy something in the workspace and it shows up here, or paste text to send it over."
              bind:value={clip}
              oninput={() => (clipFromRemote = false)}
            ></textarea>
            <div class="hud-row">
              <span class="hud-note"></span>
              {#if !viewer}
                <Button size="sm" disabled={!clip} onclick={sendClip}>{clipSent ? 'Sent' : 'Send to workspace'}</Button>
              {/if}
            </div>
          </section>

          {#if !viewer}
            <section class="hud-sec">
              <h3>Resolution</h3>
              <Segmented
                block
                value={prefs.res}
                items={[
                  { value: 'fit', label: 'Native' },
                  { value: '720', label: '720p' },
                  { value: '1080', label: '1080p' },
                  { value: '1440', label: '1440p' },
                  { value: '2160', label: '4K' }
                ]}
                onchange={setRes}
              />
              <p class="hud-note">{prefs.res === 'fit' ? 'Streams at the size of this window, pixel for pixel.' : `Streams at ${prefs.res === '2160' ? '4K' : prefs.res + 'p'} and fills the window, like a video player. Used for every workspace.`}</p>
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
        {#if direct && (typeof stats.fps === 'number' || remainingSeconds !== null)}
          <p class="hud-stats">
            <span class="hud-dot" class:is-poor={poor} aria-hidden="true"></span>
            <span>{poor ? 'Weak connection' : 'Connected'}{#if typeof stats.fps === 'number'}<span class="u-mono"> · {Math.round(stats.fps)} fps</span>{/if}{#if mbps !== null}<span class="u-mono"> · {mbps.toFixed(1)} Mbit/s</span>{/if}</span>
            {#if remainingSeconds !== null && !viewer}<span class="hud-idle">stops when idle in {Math.ceil(remainingSeconds / 60)} min</span>{/if}
          </p>
        {/if}
        {#if viewer}
          <Button block onclick={ondisconnect}><Icon name="log-out" size={14} /> Leave</Button>
        {:else}
          <div class="hud-actions">
            <Button onclick={ondisconnect} title="Back to the launcher; the workspace keeps running">Leave</Button>
            <Button variant="danger" loading={stopping} onclick={onstop}>Stop workspace</Button>
          </div>
          <div class="hud-minor">
            {#if remainingSeconds !== null}
              <button type="button" class="hud-link" disabled={extending} onclick={onextend}>Keep running longer</button>
            {/if}
            {#if workspace.resetAllowed}
              <button type="button" class="hud-link is-danger" disabled={resetting} onclick={() => (confirmResetOpen = true)}>Wipe home folder…</button>
            {/if}
          </div>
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

  /* Tools: one quiet row of labelled buttons, not a grid of big tiles. */
  .hud-tools { display: flex; flex-wrap: wrap; gap: 4px; padding: 0 4px 8px; }
  .hud-tool { display: inline-flex; align-items: center; gap: 6px; height: 30px; padding: 0 10px; border: 0; border-radius: 8px; background: none; box-shadow: inset 0 0 0 1px var(--line-strong); color: var(--ink); font: inherit; font-size: 12px; cursor: pointer; transition: background-color 120ms ease, box-shadow 120ms ease; }
  .hud-tool :global(svg) { color: var(--ink-muted); }
  .hud-tool:hover { background: var(--hover); box-shadow: inset 0 0 0 1px var(--ink-subtle); }
  .hud-tool:hover :global(svg) { color: var(--ink); }
  .hud-tool:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
  .hud-tag { margin-left: 8px; font-size: 11px; font-weight: 400; color: var(--success); }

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
  .hud-stats { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 8px; margin: 0 4px 4px; font-size: 12px; color: var(--ink); }
  .hud-stats .u-mono { color: var(--ink-muted); font-size: 11px; }
  .hud-idle { flex-basis: 100%; padding-left: 14px; font-size: 11px; color: var(--ink-muted); }
  .hud-dot.is-poor { background: var(--warning); }
  .hud-actions { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; }
  .hud-minor { display: flex; justify-content: space-between; gap: 8px; min-height: 22px; padding: 0 4px; }
  .hud-link { padding: 2px 0; border: 0; background: none; color: var(--ink-muted); font: inherit; font-size: 12px; cursor: pointer; }
  .hud-link:hover { color: var(--ink); text-decoration: underline; text-underline-offset: 3px; }
  .hud-link.is-danger:hover { color: var(--danger); }
  .hud-link:disabled { opacity: 0.5; cursor: progress; }

  /* Connection note: one quiet line at the top; it opens into the numbers and what helps. */
  .hud-conn { position: absolute; top: var(--space-3); left: 50%; translate: -50% 0; z-index: 45; width: max-content; max-width: min(420px, calc(100% - 32px)); border-radius: 12px; background: color-mix(in srgb, var(--bg-100) 92%, transparent); backdrop-filter: blur(8px); box-shadow: inset 0 0 0 1px var(--line-strong), var(--shadow-pop); font-size: 12px; }
  .hud-conn.is-open { width: 420px; }
  .hud-conn-head { display: flex; align-items: center; gap: 8px; width: 100%; padding: 7px 10px 7px 12px; border: 0; background: none; color: var(--ink); font: inherit; text-align: left; cursor: pointer; }
  .hud-conn-head > span:nth-child(2) { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .hud-conn-head strong { font-weight: 600; }
  .hud-conn-head .u-mono { color: var(--ink-muted); }
  .hud-conn-head :global(svg) { color: var(--ink-muted); flex: none; }
  .hud-conn-dot { flex: none; width: 7px; height: 7px; border-radius: 50%; background: var(--warning); animation: hud-pulse 1.6s ease-in-out infinite; }
  @keyframes hud-pulse { 50% { opacity: 0.35; } }
  .hud-conn-body { display: flex; flex-direction: column; align-items: flex-start; gap: 10px; padding: 2px 12px 12px; color: var(--ink-muted); line-height: 17px; }
  .hud-conn-body p { margin: 0; }
  .hud-conn-body dl { display: grid; grid-template-columns: auto 1fr; gap: 4px 14px; margin: 0; width: 100%; }
  .hud-conn-body dt { color: var(--ink-muted); }
  .hud-conn-body dd { margin: 0; color: var(--ink); }
  .hud-conn-tip { color: var(--ink); }

  @media (prefers-reduced-motion: reduce) { .hud-handle, .hud-tool { transition: none; } .hud-conn-dot { animation: none; } }
</style>
