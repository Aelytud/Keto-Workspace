<script lang="ts">
  import { onMount } from 'svelte';
  import { page } from '$app/state';
  import { ApiError, AsciiLayer, Button, Input, Skeleton, errorMessage } from '@aelytud/kronos-ui';
  import TemplateLogo from '$lib/components/TemplateLogo.svelte';
  import { ketoApi } from '$lib/api/keto.js';
  import { isGuest, session } from '$lib/state/session.svelte.js';
  import { clockTime } from '$lib/workspace.js';
  import type { InvitationDto } from '$lib/types/keto.js';

  /*
   * Where an invitation link leads: who invites, to what, and one field for a name. Laid out like
   * the sign-in page, as it is the sign-in of somebody without an account.
   */

  const id = $derived(page.params.id ?? '');
  let invitation = $state<InvitationDto | null>(null);
  let over = $state(false);
  let error = $state('');
  let name = $state('');
  let busy = $state(false);

  const member = $derived(Boolean(session.user) && !isGuest());
  /** Came in with this link before; a game that is still open is waiting. */
  const back = $derived(session.user?.subject.startsWith(`guest:${id}:`) ?? false);

  async function load(): Promise<void> {
    error = '';
    try {
      const [what] = await Promise.all([ketoApi.getInvitation(id), session.load().catch(() => null)]);
      invitation = what;
    } catch (err) {
      if (err instanceof ApiError && err.status === 404) over = true;
      else error = errorMessage(err);
    }
  }
  onMount(load);

  // A full page load, so that the app starts with the new session.
  const play = () => window.location.assign(`/?start=${encodeURIComponent(invitation?.templateRef ?? '')}`);

  async function join(): Promise<void> {
    if (!name.trim()) return void (error = 'Type a name first.');
    error = '';
    busy = true;
    try {
      await ketoApi.joinInvite(id, name.trim());
      play();
    } catch (err) {
      busy = false;
      if (err instanceof ApiError && err.status === 404) over = true;
      else error = errorMessage(err);
    }
  }
</script>

<svelte:head><title>{invitation ? `Play ${invitation.app}` : 'Invitation'}</title><meta name="referrer" content="no-referrer" /></svelte:head>

<div class="iv">
  <div class="iv-grain"><AsciiLayer variant="grain" strength={0.22} speed={2} /></div>
  <main>
    {#if over}
      <h1>This invitation has ended</h1>
      <p>Ask whoever sent it for a new link.</p>
    {:else if invitation}
      <TemplateLogo template={{ name: invitation.templateRef, displayName: invitation.app, category: invitation.category, icon: invitation.icon ?? undefined }} size={36} box={64} radius={16} />
      <h1>{invitation.host} invites you to play {invitation.app}</h1>
      <p>{invitation.version ? `${invitation.version}. ` : ''}It runs right here in your browser, until {clockTime(invitation.expiresAt)}. Nothing you save is kept.</p>
      {#if member}
        <p>You are signed in as {session.user?.displayName || session.user?.username}, so you need no invitation.</p>
        <Button variant="primary" block onclick={play}>Continue</Button>
      {:else if back}
        <Button variant="primary" block onclick={play}>Play as {session.user?.displayName}</Button>
      {:else}
        <form novalidate onsubmit={(e) => { e.preventDefault(); void join(); }}>
          <Input label="Your name" maxlength={24} autocomplete="nickname" spellcheck={false} bind:value={name} oninput={() => (error = '')} error={error || undefined} hint="The others see it in the game." />
          <Button type="submit" variant="primary" block loading={busy}>Play</Button>
        </form>
      {/if}
    {:else if error}
      <h1>The invitation could not be opened</h1>
      <p>{error}</p>
      <Button variant="secondary" onclick={() => void load()}>Try again</Button>
    {:else}
      <div class="iv-wait" aria-busy="true"><Skeleton lines={3} /></div>
    {/if}
  </main>
</div>

<style>
  .iv { position: relative; min-height: 100vh; background: var(--bg-000); color: var(--ink); overflow: hidden; isolation: isolate; }
  .iv-grain {
    position: absolute;
    inset: 0;
    -webkit-mask-image: radial-gradient(ellipse 75% 70% at 50% 50%, transparent 30%, black 85%);
    mask-image: radial-gradient(ellipse 75% 70% at 50% 50%, transparent 30%, black 85%);
  }
  main { position: relative; display: flex; flex-direction: column; align-items: center; justify-content: center; width: min(360px, 100% - var(--space-8)); min-height: 100vh; margin: 0 auto; padding: var(--space-12) 0; text-align: center; }
  h1 { margin: var(--space-5) 0 var(--space-2); font-size: 22px; line-height: 28px; font-weight: 600; letter-spacing: -0.015em; text-wrap: balance; overflow-wrap: anywhere; }
  p { margin: 0 0 var(--space-5); font-size: 14px; line-height: 21px; color: var(--ink-muted); text-wrap: pretty; }
  form { display: flex; flex-direction: column; gap: var(--space-4); width: 100%; text-align: left; }
  main :global(.u-btn), main :global(.u-input) { height: 40px; }
  .iv-wait { width: 100%; }
</style>
