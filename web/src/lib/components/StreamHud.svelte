<script lang="ts">
  /*
   * Keto's control panel for a running stream; Selkies' own sidebar is switched off by the
   * operator. A slim handle on the left edge opens a drawer over the stream. When the stream is
   * served from Keto's own origin (path routing), the drawer drives Selkies directly over
   * postMessage: clipboard, upload, resolution, scaling, sound and microphone, and live fps.
   * On another origin only the session actions are offered.
   */
  import { isGuest } from '$lib/state/session.svelte.js';
  import { Button, ConfirmDialog, Icon, Segmented, Slider, Switch, errorMessage, pushToast } from '@aelytud/kronos-ui';
  import { tick } from 'svelte';
  import { fly, fade } from 'svelte/transition';
  import { cubicOut } from 'svelte/easing';
  import TemplateLogo from './TemplateLogo.svelte';
  import { ketoApi } from '$lib/api/keto.js';
  import { shareText, since } from '$lib/workspace.js';
  import type { Preferences, WorkspaceDto } from '../types/keto.js';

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
  type Prefs = { res: string; scales?: Record<string, number>; sound: boolean; volume: number; mic: boolean; hold?: boolean };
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
  type Client = { connection?: string; resolution?: string };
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
  // Selkies only measures while someone looks: on while the note, the numbers or the drawer are open.
  $effect(() => {
    const watch = (poor || open || showStats) && direct;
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

  const details = $derived.by(() => {
    const ms = (key: string): string => (num(sample?.[key]) === null ? '–' : `${num(sample?.[key])!.toFixed(1)} ms`);
    const percent = (key: string): string => (num(sample?.[key]) === null ? '–' : `${Math.round(num(sample?.[key])!)} %`);
    return [
      ...liveFacts.map((f) => [f.label, `${f.value} ${f.unit}`]),
      ['Size', String(client.resolution ?? '–').replace('x', ' × ')],
      ['Encode', ms('encode_ms')],
      ['Decode', ms('decode_ms')],
      ['Lost frames', String(num(sample?.lost_frames) ?? '–')],
      ['Sound buffer', ms('audio_buffer_ms')],
      ['Processor', percent('cpu_percent')],
      ['Graphics', percent('gpu_percent')]
    ];
  });

  // Live numbers only while somebody looks at them.
  $effect(() => {
    if (!(open || showStats) || !direct) return;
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
  let showStats = $state(false);
  let savingOwn = $state(false);
  let near = $state(false);
  /** Where the picture begins: a game keeps its shape, so a window of another shape has black bars. */
  let edge = $state(0);
  const beside = (x: number, y: number): boolean => x <= edge + (near ? 48 : 12) && Math.abs(y - (frame?.clientHeight ?? 0) / 2) <= 110;
  $effect(() => {
    const f = frame;
    const size = gameSize;
    if (!f || !size) return void (edge = 0);
    const measure = new ResizeObserver(() => (edge = Math.max(0, Math.round((f.clientWidth - f.clientHeight * (size[0] / size[1])) / 2))));
    measure.observe(f);
    return () => measure.disconnect();
  });
  $effect(() => {
    void ketoApi.getPreferences().then((p) => ({ hideControls: hidden, showStats } = p)).catch(() => {});
  });
  async function saveOwn(next: Preferences): Promise<void> {
    const before = { hideControls: hidden, showStats };
    ({ hideControls: hidden, showStats } = next);
    savingOwn = true;
    try {
      await ketoApi.savePreferences(next);
    } catch (err) {
      ({ hideControls: hidden, showStats } = before);
      pushToast({ title: 'Could not save this', description: errorMessage(err), tone: 'danger' });
    } finally {
      savingOwn = false;
    }
  }
  $effect(() => {
    const f = frame;
    if (!hidden || !direct || !f) return;
    let win: Window | null = null;
    const look = (e: PointerEvent) => {
      if (f.contentDocument?.pointerLockElement) return;
      near = beside(e.clientX, e.clientY);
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

  /**
   * In a game the mouse belongs to the picture from the first click on: it cannot slip out at the edge, and games
   * that hide the pointer to aim only see movements this way. Alt+Tab or Esc let it out, in fullscreen Esc is a key
   * of the game and has to be held for that.
   */
  const holds = $derived(isGame && !viewer && direct && prefs.hold !== false);
  /** The game's own pointer is on the button. It is drawn in the picture, so the browser cannot tell. */
  let over = $state(false);
  $effect(() => {
    const f = frame;
    if (!holds || !f) return;
    let win: Window | null = null;
    let at = { x: 0, y: 0 };
    const isLocked = () => Boolean(f.contentDocument?.pointerLockElement);
    const move = (e: PointerEvent) => {
      if (!isLocked()) return;
      const [w, h] = gameSize ?? [f.clientWidth, f.clientHeight];
      const width = f.clientWidth - 2 * edge;
      const top = Math.max(0, (f.clientHeight - width * (h / w)) / 2);
      // The game stops its pointer at the edges of the picture: there both are at the same place again
      at = {
        x: Math.min(edge + width, Math.max(edge, at.x + e.movementX)),
        y: Math.min(f.clientHeight - top, Math.max(top, at.y + e.movementY))
      };
      near = beside(at.x, at.y);
      over = at.x <= edge + 28 && Math.abs(at.y - f.clientHeight / 2) <= 30;
    };
    const press = (e: MouseEvent) => {
      if (isLocked()) {
        if (!over || e.button !== 0) return;
        // This click is for the button, the game must not see it
        e.preventDefault();
        e.stopImmediatePropagation();
        if (e.type === 'mousedown') togglePanel(true);
        return;
      }
      const field = f.contentDocument?.getElementById('overlayInput');
      if (e.type !== 'mousedown' || open || !field || e.target !== field) return;
      at = { x: e.clientX, y: e.clientY };
      // Refused for a second after Esc: the next click takes it
      void Promise.resolve(field.requestPointerLock()).catch(() => {});
    };
    const free = () => {
      if (!isLocked()) near = over = false;
    };
    const stop = () => {
      try {
        win?.removeEventListener('pointermove', move, true);
        win?.removeEventListener('pointerdown', press, true);
        win?.removeEventListener('mousedown', press, true);
        win?.document.removeEventListener('pointerlockchange', free);
      } catch {
        /* frame navigated away */
      }
    };
    const listen = () => {
      stop();
      win = f.contentWindow;
      win?.addEventListener('pointermove', move, true);
      win?.addEventListener('pointerdown', press, true);
      win?.addEventListener('mousedown', press, true);
      win?.document.addEventListener('pointerlockchange', free);
    };
    f.addEventListener('load', listen);
    listen();
    return () => {
      f.removeEventListener('load', listen);
      stop();
      near = over = false;
      f.contentDocument?.exitPointerLock();
    };
  });
  $effect(() => {
    if (open && direct) frame?.contentDocument?.exitPointerLock();
  });
  $effect(() => {
    if (!holds || !fullscreen) return;
    const keyboard = (navigator as Navigator & { keyboard?: { lock?: (keys: string[]) => Promise<void>; unlock?: () => void } }).keyboard;
    void keyboard?.lock?.(['Escape']).catch(() => {});
    return () => keyboard?.unlock?.();
  });

  let handle = $state<HTMLButtonElement>();
  let closeButton = $state<HTMLButtonElement>();
  let fullscreen = $state(false);
  let homeOpen = $state(false);
  let clipboardOpen = $state(false);

  async function togglePanel(next: boolean) {
    open = next;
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
      void togglePanel(false);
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

{#if showStats && direct}
  <dl class="numbers" aria-label="Live numbers">
    {#each details as [name, value] (name)}<div><dt>{name}</dt><dd>{value}</dd></div>{/each}
  </dl>
{/if}

<svelte:document onfullscreenchange={() => (fullscreen = Boolean(document.fullscreenElement))} />

{#if !open}
  <button bind:this={handle} type="button" class={['handle', { 'is-away': away, 'is-over': over }]} style:left="{edge}px" aria-keyshortcuts="C" aria-label="Open the {name} panel"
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
      <TemplateLogo template={workspace.template} size={19} box={34} radius={8} />
      <div class="title">
        <strong>{name}</strong>
        <div class="status">
          {viewer ? `Shared by ${workspace.spec.owner.username}, you may ${shareText(workspace.shareRole!).toLowerCase()}` : runningFor ? `Running for ${runningFor}` : 'Running'}
        </div>
      </div>
      <button bind:this={closeButton} type="button" class="close" aria-label="Close session controls"
        onclick={() => togglePanel(false)}><Icon name="x" size={17} /></button>
    </header>

    <div class="body">
      {#if direct}
        <!-- Always there, also before the first numbers: nothing below may move. -->
        <dl class="facts">
          {#each liveFacts as f (f.unit)}<div><dt>{f.label}</dt><dd>{f.value}<span>{f.unit}</span></dd></div>{/each}
        </dl>
      {/if}
      <div class="commands">
        <button aria-keyshortcuts="F" type="button" onclick={() => { open = false; ontogglefullscreen(); }}>
          <Icon name="monitor" size={16} />{fullscreen ? 'Exit fullscreen' : 'Fullscreen'}
        </button>
        {#if workspace.template?.multiMonitor}
          <button type="button" onclick={onopensecondarydisplay}><Icon name="window" size={16} />Display 2</button>
        {/if}
        {#if !viewer}
          {#if !isGuest()}
            <button type="button" onclick={() => { open = false; onopenshare(); }}><Icon name="share" size={16} />Share</button>
          {/if}
        {/if}
      </div>

      {#if direct}
        {#if !viewer && !isGame}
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
        <section aria-label="Audio">
          <Switch label="Speakers" checked={stats.audio ?? prefs.sound} onchange={setSound} />
          <Slider label="Volume" min={0} max={100} step={5} value={prefs.volume} unit="%" onchange={setVolume} />
          {#if !viewer}
            <Switch label="Microphone" checked={stats.mic ?? prefs.mic} onchange={setMic} />
          {/if}
        </section>
        <section aria-label="Display">
          {#if isGame && !viewer}
            <Switch label="Keep the mouse in the game" description="Alt+Tab lets it out" checked={prefs.hold !== false} onchange={(on) => save({ hold: on })} />
          {/if}
          <Switch label="Show live numbers" checked={showStats} disabled={savingOwn} onchange={(on) => void saveOwn({ hideControls: hidden, showStats: on })} />
          <Switch label="Hide the menu button" description="Comes back at the left edge" checked={hidden} disabled={savingOwn} onchange={(on) => void saveOwn({ hideControls: on, showStats })} />
        </section>
        <section class="transfer" aria-label="Transfer">
          <button type="button" class="row" aria-expanded={clipboardOpen} onclick={() => (clipboardOpen = !clipboardOpen)}>
            <Icon name="copy" size={16} />Clipboard
            {#if clipFromRemote && !clipboardOpen}<span class="dot"></span>{/if}
            <span class="end"><Icon name={clipboardOpen ? 'chevron-up' : 'chevron-down'} size={14} /></span>
          </button>
          {#if clipboardOpen}
            <textarea aria-label="Clipboard inside the session" rows="3" readonly={viewer}
              placeholder={viewer ? 'Nothing copied inside yet' : 'Text to paste inside'}
              bind:value={clip} oninput={() => { clipFromRemote = false; clipSent = false; }}></textarea>
            <div class="clip-actions">
              <span>{clipFromRemote ? 'Copied inside' : ''}</span>
              {#if !viewer}
                <Button size="sm" disabled={!clip} onclick={sendClip}>{clipSent ? 'Sent' : 'Send'}</Button>
              {/if}
            </div>
          {/if}
          {#if !viewer}
            <button type="button" class="row" onclick={startUpload}>
              <Icon name="upload" size={16} />Upload file
              <span class="end">To home folder</span>
            </button>
          {/if}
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
        </section>
      {/if}
      {#if !viewer && workspace.resetAllowed}
        <div class="home-section">
          <button type="button" class="row" aria-expanded={homeOpen} onclick={() => (homeOpen = !homeOpen)}>
            <Icon name="hard-drive" size={16} />Home folder
            <span class="end"><Icon name={homeOpen ? 'chevron-up' : 'chevron-down'} size={14} /></span>
          </button>
          {#if homeOpen}
            <button type="button" class="row wipe" disabled={resetting} onclick={() => (confirmResetOpen = true)}>
              <Icon name="trash" size={16} />Empty home folder
            </button>
          {/if}
        </div>
      {/if}
    </div>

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
  .handle:hover, .handle:focus-visible, .handle.is-over { color: var(--ink); background: var(--bg-200); }
  .handle.is-away:not(:focus-visible) { translate: -100% -50%; opacity: 0; pointer-events: none; }
  @media (prefers-reduced-motion: reduce) {
    .handle { transition: none; }
  }
  .numbers {
    position: absolute;
    top: var(--space-2);
    right: var(--space-2);
    z-index: 30;
    margin: 0;
    padding: var(--space-2) var(--space-3);
    background: color-mix(in srgb, var(--bg-100) 80%, transparent);
    border-radius: 6px;
    color: var(--ink);
    font-size: 12px;
    line-height: 18px;
    font-variant-numeric: tabular-nums;
    pointer-events: none;
  }
  .numbers div { display: flex; justify-content: space-between; gap: var(--space-4); }
  .numbers dt { opacity: 0.7; }
  .numbers dd { margin: 0; }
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
  header, .status, .commands, .commands button, .row, .clip-actions, .idle, .hud-upload {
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
  .commands { padding: 0 var(--space-4) var(--space-3); gap: var(--space-2); flex-wrap: wrap; }
  .commands button { justify-content: center; gap: var(--space-1); flex: auto; min-height: 32px; padding: 0 var(--space-2); border-radius: 6px; font-size: 12px; border: 1px solid var(--line-strong); }
  .panel button:hover { background: var(--hover); color: var(--ink); }
  button:focus-visible, textarea:focus-visible { outline: 2px solid var(--focus); outline-offset: -2px; }
  section, .home-section, footer { border-top: 1px solid var(--line); }
  section { display: grid; grid-template-columns: minmax(0, 1fr); gap: var(--space-4); padding: var(--space-4); }
  h3 { font-weight: 500; font-size: 13px; margin: 0 0 calc(var(--space-1) * -1); }
  .transfer, .home-section { padding: var(--space-1) var(--space-2); gap: 0; }
  .transfer:has(+ .home-section) { padding-bottom: 0; }
  .transfer + .home-section { border-top: 0; padding-top: 0; }
  section :global(.u-slider) { --inverse: var(--accent); }
  section :global(.u-slider-value) { font-size: 13px; }
  section :global(.u-field-label) { font-weight: 400; }
  .panel .row { width: 100%; padding: var(--space-2); border-radius: 6px; text-align: left; }
  .row :global(svg), .commands :global(svg) { color: var(--ink-muted); }
  .end { margin-left: auto; }
  .panel .wipe, .panel .wipe:hover { color: var(--danger); }
  textarea {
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
    .panel .row, .commands button { min-height: 42px; }
  }
  .hud-link { align-self: flex-start; padding: 2px var(--space-1); border: 0; background: none; color: var(--ink-muted); font: inherit; font-size: 12px; cursor: pointer; }
  .hud-link:hover { color: var(--ink); text-decoration: underline; text-underline-offset: 3px; }
  /* Connection note: one quiet line at the top. */
  .hud-conn { position: absolute; top: var(--space-3); left: 50%; translate: -50% 0; z-index: 45; display: flex; align-items: center; gap: var(--space-2); max-width: calc(100% - 32px); padding: var(--space-2) var(--space-3); border-radius: 10px; background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line-strong); font-size: 12px; flex-wrap: wrap; }
  .hud-conn-facts { color: var(--ink-muted); }
  .size { margin: 0; color: var(--ink-muted); font-size: var(--text-xs, 12px); font-variant-numeric: tabular-nums; }
</style>
