<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { fade } from 'svelte/transition';
  import { errorMessage, pushToast } from '@aelytud/kronos-ui';
  import { createWorkspaceEvents } from '$lib/api/events.svelte.js';
  import { ketoApi } from '$lib/api/keto.js';
  import { canLaunchWorkspaces } from '$lib/state/session.svelte.js';
  import { secondaryDisplayUrl } from '$lib/workspace.js';
  import BootOverlay from '$lib/components/BootOverlay.svelte';
  import ShareModal from '$lib/components/ShareModal.svelte';
  import StreamHud from '$lib/components/StreamHud.svelte';
  import StreamLost from '$lib/components/StreamLost.svelte';
  import { createStreamLink } from '$lib/state/stream-link.svelte.js';

  const workspaceId = $derived(page.params.id ?? '');
  const shareToken = $derived.by(() => {
    const raw = page.url.searchParams.get('share');
    return raw && raw.length > 0 ? raw : undefined;
  });

  const stream = createWorkspaceEvents(
    () => workspaceId,
    () => shareToken
  );

  let shareOpen = $state(false);
  let extending = $state(false);
  let stopping = $state(false);
  let resetting = $state(false);
  let retrying = $state(false);
  let containerRef = $state<HTMLDivElement | null>(null);
  let frameEl = $state<HTMLIFrameElement | null>(null);

  const isReady = $derived(
    !stream.deleted && !stream.fatalError && stream.workspace?.spec.desiredState === 'Running' && stream.workspace.status.phase === 'Ready'
  );

  const direct = $derived.by(() => {
    try {
      return new URL(stream.workspace?.streamUrl ?? '', window.location.href).origin === window.location.origin;
    } catch {
      return false;
    }
  });
  const connection = createStreamLink(() => frameEl, () => direct);
  const opening = $derived(isReady && connection.link === 'opening');
  const slow = $derived(opening && connection.waited >= 15);

  /** Loads the stream again without leaving the page. */
  let attempt = $state(0);

  // The keyboard belongs to the app as soon as its picture is there.
  $effect(() => {
    if (connection.link === 'live' && !document.querySelector('[role="dialog"]')) frameEl?.focus();
  });

  const canRetryInOverlay = $derived(
    Boolean(
      stream.workspace &&
        !stream.workspace.shareRole &&
        canLaunchWorkspaces() &&
        (stream.workspace.status.phase === 'Failed' || stream.workspace.status.phase === 'Stopped')
    )
  );

  async function handleStartOrRetry(): Promise<void> {
    if (!stream.workspace || retrying) return;
    retrying = true;
    try {
      stream.setWorkspace(await ketoApi.startWorkspace(stream.workspace.name));
    } catch (err) {
      pushToast({ title: 'Could not start it', description: errorMessage(err), tone: 'danger' });
    } finally {
      retrying = false;
    }
  }

  async function handleExtend(): Promise<void> {
    if (!stream.workspace || extending || stopping) return;
    extending = true;
    try {
      const updated = await ketoApi.extendWorkspace(stream.workspace.name);
      // Keep the established stream URL and live phase when an HTTP reply races an SSE update.
      const live = stream.workspace;
      if (live?.name === updated.name && live.status.startedAt === updated.status.startedAt && live.status.phase === 'Ready' && live.spec.desiredState === 'Running') {
        stream.setWorkspace({ ...live, status: { ...live.status, idleShutdownAt: updated.status.idleShutdownAt } });
      }
    } catch (err) {
      pushToast({ title: 'Could not extend it', description: errorMessage(err), tone: 'danger' });
    } finally {
      extending = false;
    }
  }

  async function handleStop(): Promise<void> {
    if (!stream.workspace || stopping) return;
    stopping = true;
    try {
      await ketoApi.stopWorkspace(stream.workspace.name);
      await goto('/');
    } catch (err) {
      pushToast({ title: 'Could not stop it', description: errorMessage(err), tone: 'danger' });
    } finally {
      stopping = false;
    }
  }

  async function handleResetPvc(): Promise<void> {
    if (!stream.workspace) return;
    resetting = true;
    try {
      stream.setWorkspace(await ketoApi.resetWorkspacePvc(stream.workspace.name));
    } catch (err) {
      pushToast({ title: 'Could not empty the files', description: errorMessage(err), tone: 'danger' });
    } finally {
      resetting = false;
    }
  }

  async function handleToggleFullscreen(): Promise<void> {
    try {
      if (!document.fullscreenElement) await (containerRef ?? document.documentElement).requestFullscreen();
      else await document.exitFullscreen();
    } catch {
      pushToast({ title: 'This browser does not allow fullscreen here', tone: 'warning' });
    }
  }

  function handleSecondaryDisplay(): void {
    if (!stream.workspace) return;
    window.open(
      secondaryDisplayUrl(stream.workspace.streamUrl),
      `${stream.workspace.name}-display2`,
      'noopener,noreferrer,width=1280,height=800'
    );
  }
</script>

<div bind:this={containerRef} class="stream-container">
  {#if !isReady || opening}
    <div class="stream-cover" out:fade={{ duration: 250 }}>
    <BootOverlay
      workspace={stream.workspace}
      sseError={stream.error}
      deleted={stream.deleted}
      fatalError={stream.fatalError}
      {retrying}
      {slow}
      onreload={() => attempt++}
      onretry={canRetryInOverlay ? handleStartOrRetry : undefined}
    />
    </div>
  {/if}
  {#if isReady && stream.workspace}
    {#key attempt}
    <iframe
      title={stream.workspace.template?.displayName || stream.workspace.name}
      src={stream.workspace.streamUrl}
      class="stream-frame"
      bind:this={frameEl}
      allow="clipboard-read; clipboard-write; microphone; fullscreen; autoplay"
    ></iframe>
    {/key}

    {#if connection.link === 'lost'}
      <StreamLost waited={connection.waited} onreload={() => attempt++} onleave={() => void goto('/')} />
    {/if}

    <StreamHud
      workspace={stream.workspace}
      frame={frameEl}
      {extending}
      {stopping}
      {resetting}
      onextend={handleExtend}
      onstop={handleStop}
      onresetpvc={handleResetPvc}
      onopenshare={() => (shareOpen = true)}
      ondisconnect={() => void goto('/')}
      ontogglefullscreen={handleToggleFullscreen}
      onopensecondarydisplay={handleSecondaryDisplay}
    />

    <ShareModal
      bind:open={shareOpen}
      workspaceId={stream.workspace.name}
      tokenMode={stream.workspace.template?.tokenMode ?? false}
    />
  {/if}
</div>

<style>
  .stream-container {
    height: 100%;
    width: 100%;
    position: relative;
    background: var(--bg-000);
  }

  .stream-cover {
    position: absolute;
    inset: 0;
    z-index: 45;
  }

  .stream-frame {
    display: block;
    width: 100%;
    height: 100%;
    border: 0;
  }
</style>
