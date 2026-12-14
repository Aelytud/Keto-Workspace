<script lang="ts">
  import { LoginPage } from '@aelytud/kronos-ui';
  import { session } from '$lib/state/session.svelte.js';
</script>

<LoginPage {session} appName="Keto Workspace" logo="/logo.svg" art="plasma" tagline="Your desktops and dev boxes, one click away." />