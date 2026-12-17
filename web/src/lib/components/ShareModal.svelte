<script lang="ts">
  import {
    Button,
    Callout,
    ConfirmDialog,
    CopyValue,
    Dialog,
    Input,
    NumberInput,
    Section,
    Select,
    Status,
    errorMessage
  } from '@aelytud/kronos-ui';
  import { ketoApi } from '../api/keto.js';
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
  let expiresInMinutes = $state(120);
  let allowedUsersText = $state('');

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
    } catch (err) {
      error = errorMessage(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    if (open) {
      role = tokenMode ? 'Viewer' : 'Controller';
      void loadShares();
    }
  });

  async function handleCreate(): Promise<void> {
    creating = true;
    error = null;
    try {
      const allowedUsers = allowedUsersText
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      const effectiveRole: ShareRole = !tokenMode && role === 'Viewer' ? 'Controller' : role;
      await ketoApi.createShare(workspaceId, {
        role: effectiveRole,
        expiresInMinutes: Number(expiresInMinutes) || 120,
        allowedUsers
      });
      allowedUsersText = '';
      await loadShares();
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

<Dialog
  bind:open
  title="Share workspace session"
  description="Create time-limited Viewer (read-only) or Controller invite links."
  maxWidth="520px"
>
  {#if error}
    <Callout tone="danger" word="Error">{error}</Callout>
  {/if}

  <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
    <Select
      label="Role"
      value={role}
      hint={!tokenMode ? 'Read-only Viewer links require Selkies token mode on this template.' : undefined}
      onchange={(v) => (role = v as ShareRole)}
      options={[
        { value: 'Controller', label: 'Controller (interactive)' },
        {
          value: 'Viewer',
          label: tokenMode ? 'Viewer (read-only)' : 'Viewer (read-only, needs token mode)',
          disabled: !tokenMode
        }
      ]}
    />
    <NumberInput
      label="Expires"
      bind:value={expiresInMinutes}
      min={1}
      max={10080}
      step={15}
      unit="min"
    />
  </div>

  <Input
    label="Allowed users"
    optional
    bind:value={allowedUsersText}
    placeholder="alice, bob"
    hint="Comma-separated usernames; leave blank for any signed-in user with link."
  />

  <Button variant="primary" block loading={creating} icon="plus" onclick={handleCreate}>
    Generate share link
  </Button>

  <Section title="Active shares ({shares.length})">
    {#if loading}
      <p class="u-type-small u-muted">Loading shares…</p>
    {:else if shares.length === 0}
      <p class="u-type-small u-muted">No active share links.</p>
    {:else}
      <div class="share-list">
        {#each shares as item (item.grant.id)}
          <div class="share-row">
            <div class="share-row-head">
              <div class="flex items-center gap-2">
                <Status tone={item.grant.role === 'Controller' ? 'info' : undefined}>
                  {item.grant.role}
                </Status>
                <span class="u-mono">{item.grant.id}</span>
              </div>
              <Button
                size="sm"
                variant="danger"
                icon="trash"
                label="Revoke share"
                onclick={() => (revokeTarget = item)}
              />
            </div>
            <CopyValue value={resolvePortalUrl(item.portalUrl)} mono />
          </div>
        {/each}
      </div>
    {/if}
  </Section>

  {#snippet footer()}
    <Button variant="ghost" onclick={() => (open = false)}>Close</Button>
  {/snippet}
</Dialog>

<ConfirmDialog
  open={revokeTarget !== null}
  title="Revoke share link"
  description="Anyone using share link {revokeTarget?.grant.id ?? ''} will immediately lose access to this session."
  confirmLabel="Revoke link"
  tone="danger"
  loading={revoking}
  onclose={() => (revokeTarget = null)}
  onconfirm={confirmRevoke}
/>

<style>
  .share-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .share-row {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background: var(--bg-200);
  }

  .share-row-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }
</style>
