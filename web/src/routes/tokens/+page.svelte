<script lang="ts">
  import { ApiTokenManager, PageHeader, PageLayout } from '@aelytud/kronos-ui';
  import { api } from '$lib/api/client.js';
  import { session } from '$lib/state/session.svelte.js';
</script>

<PageLayout>
  {#snippet header()}
    <PageHeader
      title="API tokens"
      description="Keys for scripts and other programs that use Keto."
    />
  {/snippet}

  <ApiTokenManager
    {api}
    userPermissions={session.user?.permissions ?? []}
    isAdmin={session.isAdmin}
    samplePath="/api/v1/workspaces"
  />
</PageLayout>
