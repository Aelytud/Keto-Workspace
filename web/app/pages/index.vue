<script setup lang="ts">
import type { CatalogTemplateDto, MeResponse } from '~/types/keto'
import { extractErrorMessage } from '~/composables/useKetoApi'

const api = useKetoApi()
const router = useRouter()
const me = useState<MeResponse | null>('keto-me', () => null)

const templates = ref<CatalogTemplateDto[]>([])
const loading = ref(true)
const error = ref<string | null>(null)
const launchingName = ref<string | null>(null)
const search = ref('')
const selectedCategory = ref('All')

async function loadCatalog() {
  loading.value = true
  error.value = null
  try {
    templates.value = await api.getTemplates()
  } catch (err) {
    error.value = extractErrorMessage(err)
  } finally {
    loading.value = false
  }
}

onMounted(loadCatalog)

const categories = computed(() => {
  const set = new Set<string>(['All'])
  for (const t of templates.value) {
    set.add(t.spec.category)
  }
  return Array.from(set)
})

const filteredTemplates = computed(() => {
  const q = search.value.trim().toLowerCase()
  return templates.value.filter((t) => {
    if (selectedCategory.value !== 'All' && t.spec.category !== selectedCategory.value) {
      return false
    }
    if (!q) return true
    return (
      t.spec.displayName.toLowerCase().includes(q) ||
      t.name.toLowerCase().includes(q) ||
      (t.spec.description || '').toLowerCase().includes(q) ||
      t.spec.tags.some((tag) => tag.toLowerCase().includes(q))
    )
  })
})

async function handleLaunch(templateName: string) {
  launchingName.value = templateName
  error.value = null
  try {
    const ws = await api.launchWorkspace(templateName)
    await router.push(`/workspace/${encodeURIComponent(ws.name)}`)
  } catch (err) {
    error.value = extractErrorMessage(err)
  } finally {
    launchingName.value = null
  }
}
</script>

<template>
  <div class="space-y-6">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold tracking-tight text-zinc-100">Workspace Catalog</h1>
        <p class="text-sm text-zinc-400 mt-1">
          Launch containerized Linux desktops, browsers, and GPU environments on Kubernetes.
        </p>
      </div>
      <UButton
        color="neutral"
        variant="soft"
        icon="i-lucide-refresh-cw"
        :loading="loading"
        @click="loadCatalog"
      >
        Refresh
      </UButton>
    </div>

    <QuotaBar v-if="me?.quota" :quota="me.quota" />

    <UAlert v-if="error" color="error" variant="soft" icon="i-lucide-alert-circle" :description="error" />

    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="flex flex-wrap gap-1.5">
        <UButton
          v-for="cat in categories"
          :key="cat"
          size="xs"
          :color="selectedCategory === cat ? 'primary' : 'neutral'"
          :variant="selectedCategory === cat ? 'solid' : 'soft'"
          @click="selectedCategory = cat"
        >
          {{ cat }}
        </UButton>
      </div>
      <UInput
        v-model="search"
        placeholder="Search templates or tags..."
        icon="i-lucide-search"
        class="w-full sm:w-72"
      />
    </div>

    <div v-if="loading" class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
      <UCard v-for="i in 3" :key="i" class="h-48 animate-pulse" />
    </div>

    <div
      v-else-if="filteredTemplates.length === 0"
      class="text-center py-16 border border-dashed border-zinc-800 rounded-xl"
    >
      <p class="text-sm text-zinc-400">No templates match your filter or group permissions.</p>
    </div>

    <div v-else class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
      <TemplateCard
        v-for="tpl in filteredTemplates"
        :key="tpl.name"
        :template="tpl"
        :launching="launchingName === tpl.name"
        @launch="handleLaunch"
      />
    </div>
  </div>
</template>
