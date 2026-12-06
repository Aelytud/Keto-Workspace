import adapter from '@sveltejs/adapter-static';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

// `npm run dev` embeds streams from the local proxy (examples/keto.dev.yaml).
const dev = process.env.npm_lifecycle_event === 'dev';

/** @type {import('@sveltejs/kit').Config} */
const config = {
  preprocess: vitePreprocess(),
  kit: {
    adapter: adapter({ fallback: 'index.html' }),
    // Hashes SvelteKit's inline bootstrap into a <meta> CSP; nginx adds frame-ancestors etc.
    csp: {
      mode: 'hash',
      directives: {
        'default-src': ['self'],
        'script-src': ['self'],
        'style-src': ['self', 'unsafe-inline'],
        'img-src': ['self', 'data:', 'blob:'],
        'font-src': ['self', 'data:'],
        'connect-src': ['self'],
        // Streams: /s/<id>/ (path routing) or https://<id>.<streams.base_domain> (subdomain).
        'frame-src': dev ? ['self', 'https:', 'http://localhost:8081'] : ['self', 'https:'],
        'object-src': ['none'],
        'base-uri': ['self'],
        'form-action': ['self']
      }
    }
  }
};

export default config;
