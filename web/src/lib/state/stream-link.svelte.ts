/*
 * Whether the picture of a stream is there. Selkies tells it in its own page: `#status-display` is visible
 * while it has no connection, and `videoChunksReceived` counts what has arrived. Both can only be read when
 * the stream is served from Keto's own origin (path routing); elsewhere the loaded page has to be enough.
 */
export type StreamLink = 'opening' | 'live' | 'lost';

type StreamWindow = Window & { videoChunksReceived?: number };

/** What the page of the stream shows right now; null when it is not Selkies (yet). */
export function readLink(frame: HTMLIFrameElement): 'live' | 'down' | null {
  const status = frame.contentDocument?.getElementById('status-display');
  if (!status) return null;
  const arrived = ((frame.contentWindow as StreamWindow | null)?.videoChunksReceived ?? 0) > 0;
  return arrived && status.classList.contains('hidden') ? 'live' : 'down';
}

export function createStreamLink(frame: () => HTMLIFrameElement | null, direct: () => boolean) {
  let link = $state<StreamLink>('opening');
  /** Seconds without a picture. */
  let waited = $state(0);

  $effect(() => {
    const f = frame();
    link = 'opening';
    waited = 0;
    if (!f) return;
    if (!direct()) {
      const loaded = () => (link = 'live');
      f.addEventListener('load', loaded);
      return () => f.removeEventListener('load', loaded);
    }
    let since = Date.now();
    const timer = window.setInterval(() => {
      let now: ReturnType<typeof readLink> = null;
      try {
        now = readLink(f);
      } catch {
        /* the page is being replaced, or an error page of another origin */
      }
      if (now === 'live') {
        link = 'live';
        since = Date.now();
      } else if (link === 'live') {
        link = 'lost';
        since = Date.now();
      }
      waited = Math.floor((Date.now() - since) / 1000);
    }, 200);
    return () => window.clearInterval(timer);
  });

  return {
    get link() {
      return link;
    },
    get waited() {
      return waited;
    }
  };
}
