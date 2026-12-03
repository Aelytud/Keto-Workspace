<script setup lang="ts">
import type { MeResponse } from '~/types/keto'

const api = useKetoApi()
const route = useRoute()

const me = useState<MeResponse | null>('keto-me', () => null)
const authError = useState<boolean>('keto-auth-error', () => false)

async function refreshMe() {
  try {
    me.value = await api.getMe()
    authError.value = false
  } catch {
    authError.value = true
  }
}

onMounted(() => {
  refreshMe()
})

const navItems = computed(() => {
  const items = [
    { label: 'Catalog', to: '/', icon: 'i-lucide-layout-grid' },
    { label: 'My Workspaces', to: '/workspaces', icon: 'i-lucide-monitor' }
  ]
  if (me.value?.principal.isAdmin) {
    items.push({ label: 'Admin Console', to: '/admin', icon: 'i-lucide-shield-check' })
  }
  return items
})

async function handleLogout() {
  try {
    await api.logout()
  } finally {
    window.location.href = '/auth/login'
  }
}
</script>

<template>
  <div class="min-h-screen flex bg-zinc-950 text-zinc-100">
    <!-- Left Platform Sidebar (Kronos style) -->
    <aside class="w-64 shrink-0 border-r border-zinc-800/80 bg-zinc-900/50 flex flex-col">
      <div class="h-16 px-5 flex items-center gap-3 border-b border-zinc-800/80">
        <div class="size-8 rounded-lg bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-400">
          <UIcon name="i-lucide-box" class="size-5" />
        </div>
        <div>
          <div class="font-semibold tracking-tight text-sm text-zinc-100">Keto</div>
          <div class="text-[11px] text-zinc-400">Kubernetes Workspaces</div>
        </div>
      </div>

      <nav class="flex-1 p-3 space-y-1">
        <NuxtLink
          v-for="item in navItems"
          :key="item.to"
          :to="item.to"
          class="flex items-center gap-3 px-3 py-2.5 rounded-lg text-sm font-medium transition-colors"
          :class="
            route.path === item.to
              ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/25'
              : 'text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800/60 border border-transparent'
          "
        >
          <UIcon :name="item.icon" class="size-4 shrink-0" />
          <span>{{ item.label }}</span>
        </NuxtLink>
      </nav>

      <div class="p-4 border-t border-zinc-800/80 space-y-3">
        <div v-if="me" class="space-y-1.5">
          <div class="flex items-center justify-between gap-2">
            <span class="text-sm font-medium text-zinc-200 truncate">
              {{ me.principal.username }}
            </span>
            <UBadge v-if="me.principal.isAdmin" color="primary" variant="soft" size="xs">
              Admin
            </UBadge>
          </div>
          <p v-if="me.principal.email" class="text-xs text-zinc-500 truncate">
            {{ me.principal.email }}
          </p>
          <div
            v-if="me.quota.effective?.limits.maxConcurrentWorkspaces !== undefined"
            class="text-xs text-zinc-400 flex items-center justify-between pt-1"
          >
            <span>Sessions</span>
            <span class="font-mono">
              {{ me.quota.usage.concurrentWorkspaces }} / {{ me.quota.effective.limits.maxConcurrentWorkspaces }}
            </span>
          </div>
        </div>
        <div v-else-if="authError" class="space-y-2">
          <p class="text-xs text-amber-400">Not signed in</p>
          <UButton to="/auth/login" external size="xs" block color="primary" icon="i-lucide-log-in">
            Sign in with OIDC
          </UButton>
        </div>

        <UButton
          v-if="me && me.authMode === 'oidc'"
          size="xs"
          color="neutral"
          variant="ghost"
          block
          icon="i-lucide-log-out"
          @click="handleLogout"
        >
          Sign out
        </UButton>
      </div>
    </aside>

    <!-- Main Workspace Area -->
    <main class="flex-1 min-w-0 overflow-y-auto">
      <div class="max-w-7xl mx-auto px-6 py-8">
        <slot />
      </div>
    </main>
  </div>
</template>
