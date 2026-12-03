export default defineNuxtConfig({
  compatibilityDate: '2025-07-15',
  future: {
    compatibilityVersion: 4
  },
  ssr: false,
  modules: ['@nuxt/ui'],
  css: ['~/assets/css/main.css'],
  typescript: {
    strict: true
  },
  colorMode: {
    preference: 'dark',
    fallback: 'dark'
  },
  runtimeConfig: {
    apiProxyTarget: 'http://127.0.0.1:8080',
    public: {
      apiBase: '/api/v1'
    }
  },
  app: {
    head: {
      title: 'Keto Workspaces',
      meta: [
        { name: 'viewport', content: 'width=device-width, initial-scale=1' },
        {
          name: 'description',
          content: 'Kubernetes-native desktop & application streaming powered by Selkies 2.x'
        }
      ]
    }
  },
  devtools: { enabled: false },
  telemetry: false
})
