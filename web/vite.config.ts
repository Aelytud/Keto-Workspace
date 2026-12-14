import { sveltekit } from '@sveltejs/kit/vite';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';

const apiTarget = process.env.KETO_API_TARGET ?? 'http://127.0.0.1:8080';
const proxyTarget = process.env.KETO_PROXY_TARGET ?? 'http://127.0.0.1:8081';

export default defineConfig({
  plugins: [tailwindcss(), sveltekit()],
  server: {
    proxy: {
      '/api': { target: apiTarget, changeOrigin: true },
      '/s': { target: proxyTarget, changeOrigin: true, ws: true }
    }
  }
});
