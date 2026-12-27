<script lang="ts">
  /*
   * Keto's control panel for a running stream; Selkies' own sidebar is switched off by the
   * operator. A slim handle on the left edge opens a drawer over the stream. When the stream is
   * served from Keto's own origin (path routing), the drawer drives Selkies directly over
   * postMessage: clipboard, upload, resolution, scaling, sound and microphone, and live fps.
   * On another origin only the session actions are offered.
   */
  import { Button, ConfirmDialog, Icon, Segmented, Slider, Switch, errorMessage, pushToast } from '@aelytud/kronos-ui';
  import { tick } from 'svelte';
  import { fly, fade } from 'svelte/transition';
  import { cubicOut } from 'svelte/easing';
  import TemplateLogo from './TemplateLogo.svelte';
  import { ketoApi } from '$lib/api/keto.js';
  import { shareText, since } from '$lib/workspace.js';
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
    if (workspace.spec.desiredState !== 'Running' || !iso || workspace.status.activeConnections > 0 || !Number.isFinite(Date.parse(iso))) return null;
    return Math.max(0, Math.ceil((new Date(iso).getTime() - nowMs) / 1000));
  });
  const showIdleWarning = $derived(!workspace.shareRole && remainingSeconds !== null && remainingSeconds <= workspace.idleWarningBeforeSecs);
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

  // Each new session starts at the window's own pixels: any other size is stretched and looks soft.
  // Only screens beyond QHD start at Full HD, 4K is much work for a CPU encoder. Scale overrides are kept.
  type Prefs = { res: string; scales?: Record<string, number>; sound: boolean; volume: number; mic: boolean };
  const key = $derived(`keto.stream.${workspace.name}`);
  const startRes = () => (window.innerWidth * window.devicePixelRatio <= 2560 ? 'fit' : '1080');
  const even = (n: number): number => Math.round(n / 2) * 2;
  /**
   * A game picks its size once, when it starts, and never follows the window: its screen is as large as
   * the one of the person and stays so while the session runs. In a window the browser shows it smaller.
   */
  const isGame = $derived(workspace.template?.category.toLowerCase() === 'gaming');
  const gameSize = $derived.by((): [number, number] | null => {
    if (!isGame) return null;
    const run = workspace.status.startedAt ?? '';
    const slot = `keto.game-size.${workspace.name}`;
    try {
      const saved = JSON.parse(localStorage.getItem(slot) ?? 'null') as { run: string; size: [number, number] } | null;
      if (saved?.run === run) return saved.size;
    } catch {
      /* ignore broken entries */
    }
    const width = window.screen.width * window.devicePixelRatio;
    const height = window.screen.height * window.devicePixelRatio;
    const size: [number, number] = width <= 2560 ? [even(width), even(height)] : sizeOf('1080')!;
    try {
      localStorage.setItem(slot, JSON.stringify({ run, size }));
    } catch {
      /* private mode */
    }
    return size;
  });
  const defaults: Prefs = { res: 'fit', sound: true, volume: 100, mic: false };
  let prefs = $state<Prefs>({ ...defaults });
  $effect(() => {
    try {
      const raw = localStorage.getItem(key);
      const saved = raw ? JSON.parse(raw) : {};
      prefs = { ...defaults, ...saved, res: startRes() };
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

  const RES: Record<string, { label: string; size: [number, number] }> = {
    '720': { label: 'HD', size: [1280, 720] },
    '1080': { label: 'Full HD', size: [1920, 1080] },
    '1440': { label: 'QHD', size: [2560, 1440] },
    '2160': { label: '4K', size: [3840, 2160] }
  };
  /** The size in the shape of the screen the window is on: Full HD is 1920×1200 at 16:10 and 2560×1080 at 21:9. */
  function sizeOf(v: string): [number, number] | null {
    const base = RES[v]?.size;
    if (!base) return null;
    const [w, h] = base;
    const shape = window.screen.width / window.screen.height || w / h;
    const side = (n: number) => Math.min(4080, even(n)); // encoders want even sides, Selkies stops at 4080
    return shape < w / h ? [w, side(w / shape)] : [side(h * shape), h];
  }
  const target = (v: string): [number, number] | null => gameSize ?? sizeOf(v);
  let streamed = $state<[number, number] | null>(null);
  /**
   * A fixed resolution is streamed at that size and stretched over the whole window by the
   * browser, like a video player switching quality: Full HD on a 4K screen fills it, it does not sit
   * small in a corner. An exact multiple (Full HD on 4K) is scaled pixel for pixel and stays sharp.
   */
  let nativeHeight = $state(1080);
  let settle: number | undefined;
  const automatic = $derived(Math.min(300, Math.max(100,
    Math.round(((RES[prefs.res]?.size[1] ?? nativeHeight) / 1080) * 4) * 25)));
  const scale = $derived(isGame ? 100 : (prefs.scales?.[prefs.res] ?? automatic));

  function applyScale(pct: number): void {
    if (!viewer) send({ type: 'settings', settings: { scaling_dpi: Math.round(96 * pct / 100) } });
  }
  function setRes(v: string): void {
    if (viewer) return;
    save({ res: v });
    const r = target(v);
    streamed = r;
    if (r) {
      send({ type: 'setScaleLocally', value: true });
      send({ type: 'setManualResolution', width: r[0], height: r[1] });
    } else {
      send({ type: 'setScaleLocally', value: false });
      send({ type: 'resetResolutionToWindow' });
    }
    styleFrame();
    applyScale(scale);
    window.clearTimeout(settle);
    settle = window.setTimeout(() => applyScale(scale), 550);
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
    const r = target(prefs.res);
    const px = (frame?.clientWidth ?? 0) * window.devicePixelRatio;
    const factor = r && px ? px / r[0] : 0;
    const exact = factor >= 2 && Math.abs(factor - Math.round(factor)) < 0.01;
    // Keto draws its own connection note; Selkies' would sit on top of the picture.
    el.textContent = `#dashboard-root,.connection-indicator,#status-display{display:none!important}canvas{image-rendering:${exact ? 'pixelated' : 'auto'}}`;
  }
  function setScale(pct: number): void {
    const scales = { ...prefs.scales };
    if (pct) scales[prefs.res] = pct;
    else delete scales[prefs.res];
    save({ scales });
    applyScale(scale);
  }
  function setSound(on: boolean): void {
    save({ sound: on });
    stats.audio = on;
    send({ type: 'pipelineControl', pipeline: 'audio', enabled: on });
  }
  function setVolume(v: number): void {
    save({ volume: v });
    send({ type: 'setVolume', value: v / 100 });
  }
  function setMic(on: boolean): void {
    save({ mic: on });
    stats.mic = on;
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
  type Client = { connection?: string };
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
        clipSent = false;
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

  // Selkies says "poor" when frames pile up on the way; Keto then shows one line with the numbers.
  let client = $state<Client>({});
  let sample = $state<Sample | null>(null);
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

  const liveFacts = $derived([
    { label: 'Picture', unit: 'fps', value: typeof stats.fps === 'number' ? String(Math.round(stats.fps)) : '–' },
    { label: 'Data rate', unit: 'Mbit/s', value: mbps !== null ? mbps.toFixed(1) : '–' },
    { label: 'Delay', unit: 'ms', value: latency !== null ? String(Math.round(latency)) : '–' }
  ]);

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
    let timer: number | undefined;
    const apply = () => {
      // The proxy already hides Selkies' chrome in the page; this is the fallback, at once.
      styleFrame();
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        setRes(prefs.res);
        if (prefs.volume !== 100) setVolume(prefs.volume);
      }, 1500);
    };
    f.addEventListener('load', apply);
    const observer = new ResizeObserver(() => {
      if (!f.clientHeight) return;
      nativeHeight = f.clientHeight;
      styleFrame();
      if (prefs.res === 'fit') {
        window.clearTimeout(settle);
        settle = window.setTimeout(() => applyScale(scale), 250);
      }
    });
    observer.observe(f);
    if (f.contentDocument?.readyState === 'complete' && f.contentDocument.URL !== 'about:blank') apply();
    return () => {
      observer.disconnect();
      window.clearTimeout(timer);
      window.clearTimeout(settle);
      f.removeEventListener('load', apply);
    };
  });

  // Hidden, the button comes back while the pointer is at the edge next to it. The stream gets every
  // movement all the same: Keto only listens, nothing lies over the picture.
  let hidden = $state(false);
  let savingHidden = $state(false);
  let near = $state(false);
  $effect(() => {
    void ketoApi.getPreferences().then((p) => (hidden = p.hideControls)).catch(() => {});
  });
  async function setHidden(on: boolean): Promise<void> {
    const before = hidden;
    hidden = on;
    savingHidden = true;
    try {
      await ketoApi.savePreferences({ hideControls: on });
    } catch (err) {
      hidden = before;
      pushToast({ title: 'Could not save this', description: errorMessage(err), tone: 'danger' });
    } finally {
      savingHidden = false;
    }
  }
  $effect(() => {
    const f = frame;
    if (!hidden || !direct || !f) return;
    let win: Window | null = null;
    const look = (e: PointerEvent) => {
      const middle = f.clientHeight / 2;
      near = e.clientX <= (near ? 48 : 12) && Math.abs(e.clientY - middle) <= 110;
    };
    const events = ['pointermove', 'pointerdown'] as const;
    const stop = () => {
      try {
        for (const type of events) win?.removeEventListener(type, look, true);
      } catch {
        /* frame navigated away */
      }
    };
    const listen = () => {
      stop();
      win = f.contentWindow;
      for (const type of events) win?.addEventListener(type, look, { capture: true, passive: true });
    };
    f.addEventListener('load', listen);
    listen();
    return () => {
      f.removeEventListener('load', listen);
      stop();
      near = false;
    };
  });
  const away = $derived(hidden && direct && !near);

  let handle = $state<HTMLButtonElement>();
  let closeButton = $state<HTMLButtonElement>();
  let fullscreen = $state(false);
  /** What is used while playing or working is on the first page, the rest one step further. */
  let view = $state<'main' | 'picture' | 'files'>('main');
  let backButton = $state<HTMLButtonElement>();
  const pictureText = $derived(isGame ? '' : prefs.res === 'fit' ? 'Native' : (RES[prefs.res]?.label ?? ''));
  async function show(next: typeof view): Promise<void> {
    view = next;
    await tick();
    (next === 'main' ? closeButton : backButton)?.focus({ preventScroll: true });
  }

  async function togglePanel(next: boolean) {
    open = next;
    view = 'main';
    if (next) fullscreen = Boolean(document.fullscreenElement);
    await tick();
    near = false;
    // Without a button to go back to, the keyboard belongs to the app again.
    if (!next && hidden && direct) frame?.focus();
    else (next ? closeButton : handle)?.focus({ preventScroll: true });
  }

  function panelKeys(event: KeyboardEvent) {
    if (confirmResetOpen || confirmStopOpen) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      if (view === 'main') void togglePanel(false);
      else void show('main');
    }
    if (event.key !== 'Tab') return;
    const controls = (event.currentTarget as HTMLElement).querySelectorAll<HTMLElement>(
      'button:enabled:not([tabindex="-1"]), input:enabled, textarea:enabled, summary'
    );
    const first = controls[0];
    const last = controls[controls.length - 1];
    if (document.activeElement === event.currentTarget || document.activeElement === (event.shiftKey ? first : last)) {
      event.preventDefault();
      (event.shiftKey ? last : first)?.focus();
    }
  }

  let confirmStopOpen = $state(false);
  /** Stopping an app that keeps nothing loses its files: ask first. */
  function stop(): void {
    if (workspace.spec.ephemeral) confirmStopOpen = true;
    else onstop();
  }

  const fmt = (secs: number) => `${Math.floor(secs / 60)}:${(secs % 60).toString().padStart(2, '0')}`;
</script>

{#if poor && direct && !showIdleWarning && !open}
  <div class="hud-conn" role="status" transition:fly={{ y: -12, duration: 200 }}>
    <span>Weak connection{#if connFacts.length}<span class="hud-conn-facts"> {connFacts.join(', ')}</span>{/if}</span>
    {#if !viewer && !isGame && prefs.res !== '1080' && prefs.res !== '720'}
      <button type="button" class="hud-link" onclick={() => setRes('1080')}>Use Full HD</button>
    {/if}
  </div>
{/if}

{#if showIdleWarning && !open && remainingSeconds !== null}
  <div class="hud-warning" role="alert" transition:fly={{ y: -12, duration: 200 }}>
    <span>Closes when idle in <span class="u-mono">{fmt(remainingSeconds)}</span></span>
    <Button size="sm" variant="primary" aria-keyshortcuts="Y" loading={extending} onclick={onextend}>Keep running</Button>
  </div>
{/if}

<svelte:document onfullscreenchange={() => (fullscreen = Boolean(document.fullscreenElement))} />

{#if !open}
  <button bind:this={handle} type="button" class={['handle', { 'is-away': away }]} aria-keyshortcuts="C" aria-label="Open the {name} panel"
    title="Session controls" onpointerleave={() => (near = false)} onclick={() => togglePanel(true)}>
    <Icon name="sliders" size={16} />
  </button>
{:else}
  <button type="button" class="scrim" aria-label="Close the panel" tabindex="-1"
    onclick={() => togglePanel(false)} transition:fade={{ duration: 100 }}></button>
  <!-- Lies over the stream, not over the page. kronos-lint-disable-next-line -->
  <div class="panel" role="dialog" aria-modal="true" aria-label="{name} panel" tabindex="-1"
    onkeydown={panelKeys} transition:fly={{ x: -12, duration: 150, easing: cubicOut }}>
    <header>
      {#if view === 'main'}
        <TemplateLogo template={workspace.template} size={19} box={34} radius={8} />
        <div class="title">
          <strong>{name}</strong>
          <div class="status">
            {viewer ? `Shared by ${workspace.spec.owner.username}, you may ${shareText(workspace.shareRole!).toLowerCase()}` : runningFor ? `Running for ${runningFor}` : 'Running'}
          </div>
        </div>
      {:else}
        <button bind:this={backButton} type="button" class="close" aria-label="Back" onclick={() => void show('main')}><Icon name="chevron-left" size={17} /></button>
        <div class="title"><strong>{view === 'picture' ? 'Picture' : 'Clipboard and files'}</strong></div>
      {/if}
      <button bind:this={closeButton} type="button" class="close" aria-label="Close session controls"
        onclick={() => togglePanel(false)}><Icon name="x" size={17} /></button>
    </header>

    <div class="body">
      {#if view === 'main'}
        <div class="commands">
          <Button block variant="primary" icon="monitor" aria-keyshortcuts="F" onclick={() => { open = false; ontogglefullscreen(); }}>{fullscreen ? 'Exit fullscreen' : 'Fullscreen'}</Button>
        </div>
        {#if direct}
          <section aria-label="Sound">
            <Switch label="Sound" checked={stats.audio ?? prefs.sound} onchange={setSound} />
            {#if stats.audio ?? prefs.sound}
              <Slider label="Volume" min={0} max={100} step={5} value={prefs.volume} unit="%" onchange={setVolume} />
            {/if}
            {#if !viewer}
              <Switch label="Microphone" checked={stats.mic ?? prefs.mic} onchange={setMic} />
            {/if}
          </section>
        {/if}
        <div class="rows">
          {#if direct}
            <button type="button" class="row" onclick={() => void show('picture')}>
              <Icon name="eye" size={16} />Picture
              <span class="end">{pictureText}<Icon name="chevron-right" size={14} /></span>
            </button>
            <button type="button" class="row" onclick={() => void show('files')}>
              <Icon name="copy" size={16} />Clipboard and files
              <span class="end">{#if clipFromRemote}<span class="dot"></span>{/if}<Icon name="chevron-right" size={14} /></span>
            </button>
          {/if}
          {#if !viewer}
            <button type="button" class="row" onclick={() => { open = false; onopenshare(); }}><Icon name="share" size={16} />Share</button>
          {/if}
          {#if workspace.template?.multiMonitor}
            <button type="button" class="row" onclick={onopensecondarydisplay}><Icon name="window" size={16} />Second display</button>
          {/if}
        </div>
        {#if direct}
          <section aria-label="This menu">
            <Switch label="Hide the menu button" description="Move the pointer to the left edge to get it back" checked={hidden} disabled={savingHidden} onchange={(on) => void setHidden(on)} />
          </section>
        {/if}
      {:else if view === 'picture'}
        <!-- Always there, also before the first numbers: nothing below may move. -->
        <dl class="facts">
          {#each liveFacts as f (f.unit)}<div><dt>{f.label}</dt><dd>{f.value}<span>{f.unit}</span></dd></div>{/each}
        </dl>
        {#if isGame && streamed}
          <section><p class="size">{streamed[0]} × {streamed[1]}, the size of your screen. It stays so while the game runs.</p></section>
        {:else if !viewer}
          <section>
            <h3>Resolution</h3>
            <Segmented block value={prefs.res} items={[
              { value: 'fit', label: 'Native' },
              ...Object.entries(RES).map(([value, r]) => ({ value, label: r.label }))
            ]} onchange={setRes} />
            <p class="size">{streamed ? `${streamed[0]} × ${streamed[1]}` : 'As large as the window, the sharpest picture'}</p>
            <Slider label="Scale" min={100} max={300} step={25} value={scale} unit="%" onchange={setScale} />
            <button class="auto" disabled={!prefs.scales?.[prefs.res]} onclick={() => setScale(0)}>Auto scale ({automatic}%)</button>
          </section>
        {/if}
      {:else}
        <div class="rows">
          <h3>Clipboard</h3>
          <textarea aria-label="Clipboard inside the session" rows="3" readonly={viewer}
            placeholder={viewer ? 'Nothing copied inside yet' : 'Text to paste inside'}
            bind:value={clip} oninput={() => { clipFromRemote = false; clipSent = false; }}></textarea>
          <div class="clip-actions">
            <span>{clipFromRemote ? 'Copied inside' : ''}</span>
            {#if !viewer}
              <Button size="sm" disabled={!clip} onclick={sendClip}>{clipSent ? 'Sent' : 'Send'}</Button>
            {/if}
          </div>
        </div>
        {#if !viewer}
          <div class="rows">
            <button type="button" class="row" onclick={startUpload}>
              <Icon name="upload" size={16} />Upload file
              <span class="end">To home folder</span>
            </button>
            {#if upload}
              <p role="status" class="hud-upload is-{upload.state}" transition:fade={{ duration: 120 }}>
                <Icon name={upload.state === 'busy' ? 'spinner' : upload.state === 'done' ? 'check' : 'alert-circle'} size={14} />
                <span>
                  {upload.state === 'busy' ? 'Uploading' : upload.state === 'done' ? 'Uploaded' : 'Upload failed'}
                  <strong>{upload.name}</strong>
                  {#if upload.state === 'failed' && upload.message}{upload.message}{/if}
                </span>
              </p>
            {/if}
            {#if workspace.resetAllowed}
              <button type="button" class="row wipe" disabled={resetting} onclick={() => (confirmResetOpen = true)}>
                <Icon name="trash" size={16} />Empty home folder
              </button>
            {/if}
          </div>
        {/if}
      {/if}
    </div>

    {#if view === 'main'}
      <footer>
        {#if viewer}
          <Button block onclick={ondisconnect} icon="log-out">Leave session</Button>
        {:else}
          <div class="idle">
            <span>{remainingSeconds === null ? 'Stays open while you are connected' : `Closes when idle in ${Math.ceil(remainingSeconds / 60)} min`}</span>
            <Button size="sm" variant="ghost" aria-keyshortcuts="Y" loading={extending} onclick={onextend}>Keep running</Button>
          </div>
          <div class="actions">
            <Button icon="log-out" onclick={ondisconnect}>Leave session</Button>
            <Button icon="power" variant="danger" loading={stopping} onclick={stop}>Stop</Button>
          </div>
        {/if}
      </footer>
    {/if}
  </div>
{/if}

<ConfirmDialog
  bind:open={confirmStopOpen}
  title={`Stop ${name}?`}
  description="It keeps nothing: everything saved inside is thrown away."
  confirmLabel="Stop"
  tone="danger"
  loading={stopping}
  onconfirm={onstop}
/>
<ConfirmDialog
  bind:open={confirmResetOpen}
  title="Empty the home folder?"
  description="Everything saved in it is deleted for good and the session starts again from the beginning."
  confirmLabel="Delete the files"
  tone="danger"
  loading={resetting}
  onconfirm={() => {
    confirmResetOpen = false;
    open = false;
    onresetpvc();
  }}
/>

<style>
  .handle, .scrim, .panel, .hud-warning { position: absolute; }
  .handle, .scrim, .panel button {
    border: 0;
    background: none;
    color: inherit;
    cursor: pointer;
    font: inherit;
  }
  .handle {
    left: 0;
    top: 50%;
    z-index: 40;
    translate: 0 -50%;
    width: 28px;
    height: 52px;
    display: grid;
    place-items: center;
    padding: 0;
    background: var(--bg-100);
    border: 1px solid var(--line-strong);
    border-left: 0;
    border-radius: 0 8px 8px 0;
    color: var(--ink-muted);
    box-shadow: var(--shadow-pop);
  }
  .handle { transition: translate 150ms ease-out, opacity 150ms ease-out; }
  .handle:hover, .handle:focus-visible { color: var(--ink); }
  .handle.is-away:not(:focus-visible) { translate: -100% -50%; opacity: 0; pointer-events: none; }
  @media (prefers-reduced-motion: reduce) {
    .handle { transition: none; }
  }
  .scrim { inset: 0; z-index: 41; background: rgb(0 0 0 / 12%); cursor: default; }
  .panel, .hud-warning {
    background: var(--bg-100);
    color: var(--ink);
    border: 1px solid var(--line-strong);
    border-radius: 12px;
    box-shadow: 0 12px 40px rgb(0 0 0 / 24%);
    font-size: 13px;
    line-height: 18px;
    font-variant-numeric: tabular-nums;
  }
  .panel {
    z-index: 42;
    left: 10px;
    top: max(10px, 50% - 330px);
    width: min(390px, 100% - 20px);
    max-height: min(100% - 20px, 50% + 320px);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .hud-warning {
    top: 12px;
    left: 50%;
    translate: -50%;
    z-index: 41;
    width: max-content;
    max-width: calc(100% - 24px);
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-2) var(--space-2) var(--space-3);
  }
  .panel .auto { justify-self: end; background: none; border: none; color: var(--ink-muted); font-size: 12px; cursor: pointer; }
  .panel .auto:disabled { cursor: default; }
  .facts { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: var(--space-2); margin: 0 var(--space-4) var(--space-3); }
  .facts dt { font-size: 12px; line-height: 16px; color: var(--ink-muted); }
  .facts dd { margin: 0; font-size: 14px; line-height: 20px; font-weight: 500; white-space: nowrap; }
  .facts dd span { margin-left: var(--space-1); font-size: 12px; font-weight: 400; color: var(--ink-muted); }
  .body { min-height: 0; overflow-y: auto; overscroll-behavior: contain; }
  header, .status, .row, .clip-actions, .idle, .hud-upload {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  header { padding: var(--space-4) var(--space-3) var(--space-3) var(--space-4); gap: var(--space-3); }
  .title { min-width: 0; flex: 1; }
  .title strong { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 15px; font-weight: 600; line-height: 22px; }
  .status, .end, .idle, .clip-actions, .hud-upload { color: var(--ink-muted); font-size: 12px; }
  .dot { width: 6px; height: 6px; background: var(--success); border-radius: 50%; flex: none; }
  .close, .end { display: grid; place-items: center; }
  .panel .close { width: 32px; height: 32px; color: var(--ink-muted); border-radius: 6px; }
  .commands { padding: 0 var(--space-4) var(--space-4); }
  .panel button:hover { background: var(--hover); color: var(--ink); }
  button:focus-visible, textarea:focus-visible { outline: 2px solid var(--focus); outline-offset: -2px; }
  section, .rows, footer { border-top: 1px solid var(--line); }
  section { display: grid; grid-template-columns: minmax(0, 1fr); gap: var(--space-4); padding: var(--space-4); }
  h3 { font-weight: 500; font-size: 13px; margin: 0 0 calc(var(--space-1) * -1); }
  .rows { padding: var(--space-2); }
  .rows h3 { margin: var(--space-2) var(--space-2) var(--space-1); }
  section :global(.u-slider) { --inverse: var(--accent); }
  section :global(.u-slider-value) { font-size: 13px; }
  section :global(.u-field-label) { font-weight: 400; }
  .panel .row { width: 100%; padding: var(--space-2); border-radius: 6px; text-align: left; }
  .row :global(svg) { color: var(--ink-muted); }
  .end { margin-left: auto; grid-auto-flow: column; gap: var(--space-2); }
  .panel .wipe, .panel .wipe:hover { color: var(--danger); }
  textarea {
    display: block;
    width: calc(100% - 2 * var(--space-2));
    margin: var(--space-1) var(--space-2);
    padding: var(--space-2) var(--space-3);
    background: var(--bg-000);
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    color: var(--ink);
    resize: vertical;
    font: inherit;
    min-width: 0;
  }
  .clip-actions, .idle { justify-content: space-between; }
  .clip-actions { margin: var(--space-1) var(--space-2); }
  .hud-upload { margin: var(--space-1) var(--space-2); overflow-wrap: anywhere; }
  .is-failed { color: var(--danger); }
  footer { padding: var(--space-3) var(--space-4) var(--space-4); background: var(--bg-100); }
  .idle { flex-wrap: wrap; margin-bottom: var(--space-3); }
  .actions { display: grid; grid-template-columns: 1fr auto; gap: var(--space-2); }
  @media (max-width: 390px), (max-height: 550px) {
    .panel { overflow-y: auto; }
    .body, header, footer { flex: none; }
    .body { overflow: visible; }
    .actions { grid-template-columns: 1fr; }
    section { padding: var(--space-3); overflow-x: auto; }
  }
  @media (pointer: coarse) {
    .handle { width: 40px; }
    .panel .row { min-height: 42px; }
  }
  .hud-link { align-self: flex-start; padding: 2px var(--space-1); border: 0; background: none; color: var(--ink-muted); font: inherit; font-size: 12px; cursor: pointer; }
  .hud-link:hover { color: var(--ink); text-decoration: underline; text-underline-offset: 3px; }
  /* Connection note: one quiet line at the top. */
  .hud-conn { position: absolute; top: var(--space-3); left: 50%; translate: -50% 0; z-index: 45; display: flex; align-items: center; gap: var(--space-2); max-width: calc(100% - 32px); padding: var(--space-2) var(--space-3); border-radius: 10px; background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line-strong); font-size: 12px; flex-wrap: wrap; }
  .hud-conn-facts { color: var(--ink-muted); }
  .size { margin: 0; color: var(--ink-muted); font-size: var(--text-xs, 12px); font-variant-numeric: tabular-nums; }
</style>
