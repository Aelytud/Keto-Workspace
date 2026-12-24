<script lang="ts">
  // Old address of the admin area: its parts are pages of their own now.
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { legacyAdminRedirect } from '$lib/state/admin.js';

  $effect(() => {
    void goto(legacyAdminRedirect(page.url.searchParams.get('tab')) ?? '/workspaces', { replaceState: true });
  });
</script>
