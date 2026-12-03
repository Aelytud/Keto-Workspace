<script setup lang="ts">
import type { ShareDto, ShareRole } from '~/types/keto'
import { extractErrorMessage } from '~/composables/useKetoApi'

const props = defineProps<{
  workspaceId: string
}>()

const open = defineModel<boolean>('open', { default: false })

const api = useKetoApi()
const shares = ref<ShareDto[]>([])
const loading = ref(false)
const creating = ref(false)
const error = ref<string | null>(null)
const copiedId = ref<string | null>(null)

const role = ref<ShareRole>('Viewer')
const expiresInMinutes = ref(120)
const allowedUsersText = ref('')

const roleItems = ['Viewer', 'Controller']

async function loadShares() {
  if (!props.workspaceId) return
  loading.value = true
  error.value = null
  try {
    shares.value = await api.listShares(props.workspaceId)
  } catch (err) {
    error.value = extractErrorMessage(err)
  } finally {
    loading.value = false
  }
}

watch(open, (isOpen) => {
  if (isOpen) loadShares()
})

async function handleCreate() {
  creating.value = true
  error.value = null
  try {
    const allowedUsers = allowedUsersText.value
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean)
    await api.createShare(props.workspaceId, {
      role: role.value,
      expiresInMinutes: Number(expiresInMinutes.value) || 120,
      allowedUsers
    })
    allowedUsersText.value = ''
    await loadShares()
  } catch (err) {
    error.value = extractErrorMessage(err)
  } finally {
    creating.value = false
  }
}

async function handleRevoke(shareId: string) {
  error.value = null
  try {
    await api.revokeShare(props.workspaceId, shareId)
    await loadShares()
  } catch (err) {
    error.value = extractErrorMessage(err)
  }
}

async function copyUrl(id: string, url: string) {
  await navigator.clipboard.writeText(url)
  copiedId.value = id
  setTimeout(() => {
    if (copiedId.value === id) copiedId.value = null
  }, 2000)
}
</script>

<template>
  <UModal
    v-model:open="open"
    title="Share Workspace Session"
    description="Create time-limited Viewer (read-only) or Controller invite links."
  >
    <template #body>
      <div class="space-y-5">
        <UAlert v-if="error" color="error" variant="soft" :description="error" />

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label class="block text-xs font-medium text-zinc-400 mb-1">Role</label>
            <USelect v-model="role" :items="roleItems" class="w-full" />
          </div>
          <div>
            <label class="block text-xs font-medium text-zinc-400 mb-1">Expires (minutes)</label>
            <UInput v-model.number="expiresInMinutes" type="number" min="1" max="10080" />
          </div>
        </div>

        <div>
          <label class="block text-xs font-medium text-zinc-400 mb-1">
            Allowed Users (optional, comma-separated; blank = any signed-in user with link)
          </label>
          <UInput v-model="allowedUsersText" placeholder="alice, bob" />
        </div>

        <UButton color="primary" block :loading="creating" icon="i-lucide-link" @click="handleCreate">
          Generate Share Link
        </UButton>

        <div class="space-y-2 pt-2 border-t border-zinc-800">
          <div class="text-xs font-semibold uppercase tracking-wider text-zinc-400">
            Active Shares ({{ shares.length }})
          </div>
          <div v-if="loading" class="text-xs text-zinc-500">Loading shares...</div>
          <div v-else-if="!shares.length" class="text-xs text-zinc-500">
            No active share links.
          </div>
          <div
            v-for="item in shares"
            :key="item.grant.id"
            class="p-3 rounded-lg bg-zinc-950 border border-zinc-800 space-y-2"
          >
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <UBadge :color="item.grant.role === 'Controller' ? 'primary' : 'neutral'" size="xs">
                  {{ item.grant.role }}
                </UBadge>
                <span class="font-mono text-xs text-zinc-300">{{ item.grant.id }}</span>
              </div>
              <div class="flex items-center gap-1">
                <UButton
                  size="xs"
                  color="neutral"
                  variant="soft"
                  :icon="copiedId === item.grant.id ? 'i-lucide-check' : 'i-lucide-copy'"
                  @click="copyUrl(item.grant.id, item.portalUrl)"
                >
                  {{ copiedId === item.grant.id ? 'Copied' : 'Copy' }}
                </UButton>
                <UButton
                  size="xs"
                  color="error"
                  variant="ghost"
                  icon="i-lucide-trash-2"
                  @click="handleRevoke(item.grant.id)"
                />
              </div>
            </div>
            <div class="text-[11px] text-zinc-500 truncate font-mono">
              {{ item.portalUrl }}
            </div>
          </div>
        </div>
      </div>
    </template>
  </UModal>
</template>
