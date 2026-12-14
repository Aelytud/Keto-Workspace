<script lang="ts">
  import { ApiTokenManager, PageHeader } from '@aelytud/kronos-ui';
  import { api } from '$lib/api/client.js';
  import { session } from '$lib/state/session.svelte.js';
</script>

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'Workspaces' }]}
    title="API tokens"
    description="Create scoped, expiring Bearer tokens for scripts, automation, and AI integrations."
  />

  <div class="tokens-body">
    <ApiTokenManager
      {api}
      userPermissions={session.user?.permissions ?? []}
      isAdmin={session.isAdmin}
      samplePath="/api/v1/workspaces"
    />
  </div>
</div>

<style>
  .tokens-body {
    padding: 0 var(--s-gutter, 32px) var(--space-8);
  }
</style>
