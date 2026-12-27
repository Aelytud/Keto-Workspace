import adapter from '@sveltejs/adapter-static';
import { kronosCsp } from '@aelytud/kronos-ui/csp';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

/** @type {import('@sveltejs/kit').Config} */
const config = {
  preprocess: vitePreprocess(),
  kit: {
    // An open tab notices a release within a minute, see the root layout.
    version: { pollInterval: 60_000 },
    adapter: adapter({ fallback: 'index.html' }),
    // Hashes SvelteKit's inline bootstrap into a <meta> CSP; nginx adds frame-ancestors etc.
    csp: kronosCsp({
      // Streams: /s/<id>/ or http(s)://<id>.<streams.base_domain>.
      'frame-src': ['self', 'https:', 'http:']
    })
  }
};

export default config;
