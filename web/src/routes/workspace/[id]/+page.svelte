<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { Callout } from '@aelytud/kronos-ui';
  import { createWorkspaceEvents } from '$lib/api/events.svelte.js';
  import { ketoApi } from '$lib/api/keto.js';
  import { errorMessage } from '@aelytud/kronos-ui';
  import BootOverlay from '$lib/components/BootOverlay.svelte';
  import ShareModal from '$lib/components/ShareModal.svelte';
  import StreamHud from '$lib/components/StreamHud.svelte';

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
  let actionError = $state<string | null>(null);
  let containerRef = $state<HTMLDivElement | null>(null);

  const isReady = $derived(stream.workspace?.status.phase === 'Ready');

  async function handleExtend(): Promise<void> {
    if (!stream.workspace) return;
    extending = true;
    actionError = null;
    try {
      stream.setWorkspace(await ketoApi.extendWorkspace(stream.workspace.name));
    } catch (err) {
      actionError = errorMessage(err);
    } finally {
      extending = false;
    }
  }

  async function handleStop(): Promise<void> {
    if (!stream.workspace) return;
    stopping = true;
    actionError = null;
    try {
      await ketoApi.stopWorkspace(stream.workspace.name);
      await goto('/workspaces');
    } catch (err) {
      actionError = errorMessage(err);
    } finally {
      stopping = false;
    }
  }

  async function handleResetPvc(): Promise<void> {
    if (!stream.workspace) return;
    resetting = true;
    actionError = null;
    try {
      stream.setWorkspace(await ketoApi.resetWorkspacePvc(stream.workspace.name));
    } catch (err) {
      actionError = errorMessage(err);
    } finally {
      resetting = false;
    }
  }

  async function handleToggleFullscreen(): Promise<void> {
    if (!document.fullscreenElement) {
      await (containerRef ?? document.documentElement).requestFullscreen();
    } else {
      await document.exitFullscreen();
    }
  }

  function handleSecondaryDisplay(): void {
    if (!stream.workspace) return;
    const baseUrl = stream.workspace.streamUrl.split('#')[0];
    window.open(
      `${baseUrl}#display2-right`,
      `${stream.workspace.name}-display2`,
      'noopener,noreferrer,width=1280,height=800'
    );
  }
</script>

<div bind:this={containerRef} class="stream-container">
  {#if actionError}
    <div class="stream-error">
      <Callout tone="danger" word="Error">{actionError}</Callout>
    </div>
  {/if}

  {#if !isReady}
    <BootOverlay
      workspace={stream.workspace}
      sseConnected={stream.connected}
      sseError={stream.error}
    />
  {:else if stream.workspace}
    <iframe
      title={stream.workspace.template?.displayName || stream.workspace.name}
      src={stream.workspace.streamUrl}
      class="stream-frame"
      allow="clipboard-read; clipboard-write; microphone; fullscreen; autoplay"
    ></iframe>

    <StreamHud
      workspace={stream.workspace}
      {extending}
      {stopping}
      {resetting}
      onextend={handleExtend}
      onstop={handleStop}
      onresetpvc={handleResetPvc}
      onopenshare={() => (shareOpen = true)}
      ondisconnect={() => void goto('/workspaces')}
      ontogglefullscreen={handleToggleFullscreen}
      onopensecondarydisplay={handleSecondaryDisplay}
    />

    <ShareModal bind:open={shareOpen} workspaceId={stream.workspace.name} />
  {/if}
</div>

<style>
  .stream-container {
    height: 100%;
    width: 100%;
    position: relative;
    background: var(--bg-000);
  }

  .stream-frame {
    display: block;
    width: 100%;
    height: 100%;
    border: 0;
  }

  .stream-error {
    position: fixed;
    right: var(--space-4);
    bottom: var(--space-4);
    z-index: 50;
    max-width: 380px;
  }
</style>
