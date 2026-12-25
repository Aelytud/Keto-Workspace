<script lang="ts">
  import {
    Button,
    Callout,
    ConfirmDialog,
    CopyValue,
    EmptyState,
    Skeleton,
    Dialog,
    PeoplePicker,
    Section,
    Select,
    errorMessage,
    pushToast,
    type ComboOption, Reveal
  } from '@aelytud/kronos-ui';
  import { ketoApi } from '../api/keto.js';
  import { shareText } from '../workspace.js';
  import type { ShareDto, ShareRole } from '../types/keto.js';

  interface Props {
    open?: boolean;
    workspaceId: string;
    tokenMode?: boolean;
  }

  let { open = $bindable(false), workspaceId, tokenMode = false }: Props = $props();

  let shares = $state<ShareDto[]>([]);
  let loading = $state(false);
  let creating = $state(false);
  let revoking = $state(false);
  let revokeTarget = $state<ShareDto | null>(null);
  let error = $state<string | null>(null);

  let role = $state<ShareRole>('Controller');
  const LASTS = [
    { value: '30', label: '30 minutes' },
    { value: '120', label: '2 hours' },
    { value: '480', label: '8 hours' },
    { value: '1440', label: '1 day' },
    { value: '10080', label: '1 week' }
  ];
  let expiresInMinutes = $state('120');
  let loaded = $state(false);

  /** "until 21:40", with the day when it is not today. */
  function until(iso: string): string {
    const d = new Date(iso);
    if (d.getTime() <= Date.now()) return 'expired';
    const today = d.toDateString() === new Date().toDateString();
    return `until ${d.toLocaleString('en', { ...(today ? {} : { weekday: 'short', day: 'numeric', month: 'short' }), hour: '2-digit', minute: '2-digit', hour12: false })}`;
  }
  let allowedUsers = $state<string[]>([]);
  let people = $state<ComboOption[]>([]);

  function resolvePortalUrl(url: string): string {
    if (url.startsWith('/') && typeof window !== 'undefined') {
      return `${window.location.origin}${url}`;
    }
    return url;
  }

  async function loadShares(): Promise<void> {
    if (!workspaceId) return;
    loading = true;
    error = null;
    try {
      shares = await ketoApi.listShares(workspaceId);
      loaded = true;
    } catch (err) {
      error = errorMessage(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    if (open) {
      error = null;
      role = tokenMode ? 'Viewer' : 'Controller';
      void loadShares();
      void ketoApi
        .sharePeople(workspaceId)
        .then((list) => (people = list.map((p) => ({ value: p.username, label: p.name || p.username, hint: p.username, person: { kind: 'user' } }))))
        .catch(() => (people = []));
    }
  });

  async function handleCreate(): Promise<void> {
    creating = true;
    error = null;
    try {
      const effectiveRole: ShareRole = !tokenMode && role === 'Viewer' ? 'Controller' : role;
      const made = await ketoApi.createShare(workspaceId, {
        role: effectiveRole,
        expiresInMinutes: Number(expiresInMinutes) || 120,
        allowedUsers
      });
      allowedUsers = [];
      shares = [made, ...shares];
      loaded = true;
      const url = resolvePortalUrl(made.portalUrl);
      const copied = await navigator.clipboard.writeText(url).then(() => true, () => false);
      pushToast({ title: copied ? 'Link copied' : 'Link created', description: copied ? 'Send it to whoever should join.' : 'Copy it from the list below.', tone: 'success' });
    } catch (err) {
      error = errorMessage(err);
    } finally {
      creating = false;
    }
  }

  async function confirmRevoke(): Promise<void> {
    if (!revokeTarget) return;
    const targetId = revokeTarget.grant.id;
    revoking = true;
    error = null;
    try {
      await ketoApi.revokeShare(workspaceId, targetId);
      revokeTarget = null;
      await loadShares();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      revoking = false;
    }
  }
</script>

<Dialog bind:open title="Share this session" description="Whoever opens the link joins what you see right now. They have to sign in to Keto." maxWidth="520px">
  <div class="share-form">
    <div class="share-two">
      <Select
        label="They may"
        value={role}
        hint={tokenMode ? undefined : 'This app cannot be shared for watching only.'}
        onchange={(v) => (role = v as ShareRole)}
        options={[
          { value: 'Viewer', label: shareText('Viewer'), disabled: !tokenMode },
          { value: 'Controller', label: shareText('Controller') }
        ]}
      />
      <Select label="The link works for" value={expiresInMinutes} onchange={(v) => (expiresInMinutes = v)} options={LASTS} />
    </div>
    <PeoplePicker
      label="Only for"
      options={people}
      bind:value={allowedUsers}
      allowCustom={people.length === 0}
      hint="Empty means everyone who has the link and can sign in."
    />
    <Reveal when={error}><Callout tone="danger" word="Did not work">{error}</Callout></Reveal>
    <div><Button variant="primary" loading={creating} icon="link" onclick={handleCreate}>Create link</Button></div>
  </div>

  <Section title="Links">
    {#if loading && !loaded}
      <Skeleton lines={2} />
    {:else if !loaded}
      <p class="share-none">The links could not be loaded. <button type="button" class="u-link-btn" onclick={() => void loadShares()}>Try again</button></p>
    {:else if !shares.length}
      <EmptyState title="Not shared" description="Links you create are listed here until they expire." />
    {:else}
      <ul class="share-list">
        {#each shares as item (item.grant.id)}
          <li>
            <div class="share-what">
              <strong>{shareText(item.grant.role)}</strong>
              <span>{item.grant.allowedUsers.length ? `for ${item.grant.allowedUsers.join(', ')}` : 'for everyone with the link'}, {until(item.grant.expiresAt)}</span>
            </div>
            <Button size="sm" variant="ghost" onclick={() => (revokeTarget = item)}>Remove</Button>
            <div class="share-link"><CopyValue value={resolvePortalUrl(item.portalUrl)} mono /></div>
          </li>
        {/each}
      </ul>
    {/if}
  </Section>

  {#snippet footer()}
    <Button variant="ghost" onclick={() => (open = false)}>Close</Button>
  {/snippet}
</Dialog>

<ConfirmDialog
  open={revokeTarget !== null}
  title="Remove this link?"
  description="Whoever joined with it is disconnected at once."
  confirmLabel="Remove link"
  tone="danger"
  loading={revoking}
  onclose={() => (revokeTarget = null)}
  onconfirm={confirmRevoke}
/>

<style>
  .share-form { display: flex; flex-direction: column; gap: var(--space-4); margin-bottom: var(--space-6); }
  .share-two { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-3); }
  .share-none { margin: 0; font-size: 14px; color: var(--ink-muted); }
  .share-list { list-style: none; margin: 0; padding: 0; }
  .share-list li { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: var(--space-2) var(--space-3); padding: var(--space-3) 0; }
  .share-list li + li { box-shadow: inset 0 1px 0 var(--line); }
  .share-what { display: flex; flex-direction: column; min-width: 0; font-size: 14px; line-height: 20px; }
  .share-what strong { font-weight: 500; }
  .share-what span { font-size: 13px; color: var(--ink-muted); }
  .share-link { grid-column: 1 / -1; min-width: 0; }
  @media (max-width: 520px) { .share-two { grid-template-columns: 1fr; } }
</style>
