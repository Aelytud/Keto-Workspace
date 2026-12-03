<script setup lang="ts">
import type { CrdEntryDto, CrdKindParam } from '~/types/keto'
import { extractErrorMessage } from '~/composables/useKetoApi'

const props = defineProps<{
  kind: CrdKindParam
  entry: CrdEntryDto | null
}>()

const open = defineModel<boolean>('open', { default: false })
const emit = defineEmits<{ saved: [] }>()

const api = useKetoApi()
const mode = ref<'form' | 'yaml'>('form')
const yamlText = ref('')
const saving = ref(false)
const error = ref<string | null>(null)

const isGitOps = computed(() => props.entry?.gitops.managed ?? false)
const isEditing = computed(() => props.entry !== null)

interface TemplateForm {
  name: string
  displayName: string
  category: string
  description: string
  icon: string
  tagsCsv: string
  image: string
  shmSize: string
  persistenceMode: 'ephemeral' | 'persistent'
  persistenceSize: string
  mountPath: string
  allowUserReset: boolean
  reqCpu: string
  reqMemory: string
  limCpu: string
  limMemory: string
  gpuResourceName: string
  gpuCount: number
  tokenMode: boolean
  webrtcEnabled: boolean
  multiMonitor: boolean
  prepull: boolean
  idleTimeout: string
  maxDuration: string
  allowedGroupsCsv: string
  networkPolicyRef: string
}

interface QuotaForm {
  name: string
  scopeType: 'Default' | 'Group' | 'User'
  subject: string
  maxConcurrentWorkspaces: number
  maxPersistentWorkspaces: number
  maxTotalCpu: string
  maxTotalMemory: string
  maxTotalGpu: number
  maxTotalStorage: string
}

interface NetworkPolicyForm {
  name: string
  mode: 'InternetOnly' | 'CustomEgress' | 'Airgapped'
  allowDns: boolean
  allowInternetInCustomMode: boolean
  blockedCidrsText: string
}

const tplForm = reactive<TemplateForm>({
  name: '',
  displayName: '',
  category: 'Desktop',
  description: '',
  icon: 'mdi:desktop-classic',
  tagsCsv: '',
  image: 'ghcr.io/linuxserver/webtop:debiantrixie',
  shmSize: '1Gi',
  persistenceMode: 'ephemeral',
  persistenceSize: '10Gi',
  mountPath: '/config',
  allowUserReset: false,
  reqCpu: '500m',
  reqMemory: '1Gi',
  limCpu: '2',
  limMemory: '4Gi',
  gpuResourceName: '',
  gpuCount: 1,
  tokenMode: false,
  webrtcEnabled: false,
  multiMonitor: true,
  prepull: false,
  idleTimeout: '30m',
  maxDuration: '12h',
  allowedGroupsCsv: 'workspace-users, admins',
  networkPolicyRef: 'internet-only'
})

const quotaForm = reactive<QuotaForm>({
  name: '',
  scopeType: 'Group',
  subject: 'workspace-users',
  maxConcurrentWorkspaces: 3,
  maxPersistentWorkspaces: 2,
  maxTotalCpu: '8',
  maxTotalMemory: '16Gi',
  maxTotalGpu: 1,
  maxTotalStorage: '60Gi'
})

const netpolForm = reactive<NetworkPolicyForm>({
  name: '',
  mode: 'InternetOnly',
  allowDns: true,
  allowInternetInCustomMode: true,
  blockedCidrsText: '10.0.0.0/8\n172.16.0.0/12\n192.168.0.0/16\n169.254.169.254/32'
})

function asRecord(v: unknown): Record<string, unknown> {
  return v && typeof v === 'object' && !Array.isArray(v)
    ? (v as Record<string, unknown>)
    : {}
}

function asString(v: unknown, fallback = ''): string {
  return typeof v === 'string' ? v : fallback
}

function asBool(v: unknown, fallback = false): boolean {
  return typeof v === 'boolean' ? v : fallback
}

function asNum(v: unknown, fallback: number): number {
  return typeof v === 'number' && Number.isFinite(v) ? v : fallback
}

function asStringList(v: unknown): string[] {
  return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : []
}

function hydrateForms(entry: CrdEntryDto | null, kind: CrdKindParam) {
  const obj = entry ? asRecord(entry.object) : {}
  const meta = asRecord(obj.metadata)
  const spec = asRecord(obj.spec)

  if (kind === 'templates') {
    const container = asRecord(spec.container)
    const persistence = asRecord(spec.persistence)
    const resources = asRecord(spec.resources)
    const reqs = asRecord(resources.requests)
    const lims = asRecord(resources.limits)
    const gpu = asRecord(resources.gpu)
    const selkies = asRecord(spec.selkies)
    const lifecycle = asRecord(spec.lifecycle)
    const access = asRecord(spec.access)

    Object.assign(tplForm, {
      name: asString(meta.name, entry?.name || 'custom-desktop'),
      displayName: asString(spec.displayName, 'Custom Desktop'),
      category: asString(spec.category, 'Desktop'),
      description: asString(spec.description, ''),
      icon: asString(spec.icon, 'mdi:desktop-classic'),
      tagsCsv: asStringList(spec.tags).join(', '),
      image: asString(container.image, 'ghcr.io/linuxserver/webtop:debiantrixie'),
      shmSize: asString(container.shmSize, '1Gi'),
      persistenceMode:
        asString(persistence.mode, 'ephemeral') === 'persistent' ? 'persistent' : 'ephemeral',
      persistenceSize: asString(persistence.size, '10Gi'),
      mountPath: asString(persistence.mountPath, '/config'),
      allowUserReset: asBool(persistence.allowUserReset, false),
      reqCpu: asString(reqs.cpu, '500m'),
      reqMemory: asString(reqs.memory, '1Gi'),
      limCpu: asString(lims.cpu, '2'),
      limMemory: asString(lims.memory, '4Gi'),
      gpuResourceName: asString(gpu.resourceName, ''),
      gpuCount: asNum(gpu.count, 1),
      tokenMode: asBool(selkies.tokenMode, false),
      webrtcEnabled: asBool(selkies.webrtcEnabled, false),
      multiMonitor: asBool(selkies.multiMonitor, true),
      prepull: asBool(spec.prepull, false),
      idleTimeout: asString(lifecycle.idleTimeout, '30m'),
      maxDuration: asString(lifecycle.maxDuration, '12h'),
      allowedGroupsCsv: entry
        ? asStringList(access.allowedGroups).join(', ')
        : 'workspace-users, admins',
      networkPolicyRef: asString(spec.networkPolicyRef, 'internet-only')
    })
  } else if (kind === 'quotas') {
    const scope = asRecord(spec.scope)
    const limits = asRecord(spec.limits)
    const scopeRaw = asString(scope.type, 'Group')
    const scopeType =
      scopeRaw === 'Default' || scopeRaw === 'User' ? scopeRaw : 'Group'

    Object.assign(quotaForm, {
      name: asString(meta.name, entry?.name || 'custom-quota'),
      scopeType,
      subject: asString(scope.subject, ''),
      maxConcurrentWorkspaces: asNum(limits.maxConcurrentWorkspaces, 3),
      maxPersistentWorkspaces: asNum(limits.maxPersistentWorkspaces, 2),
      maxTotalCpu: asString(limits.maxTotalCpu, '8'),
      maxTotalMemory: asString(limits.maxTotalMemory, '16Gi'),
      maxTotalGpu: asNum(limits.maxTotalGpu, 1),
      maxTotalStorage: asString(limits.maxTotalStorage, '60Gi')
    })
  } else {
    const modeRaw = asString(spec.mode, 'InternetOnly')
    const npMode =
      modeRaw === 'CustomEgress' || modeRaw === 'Airgapped' ? modeRaw : 'InternetOnly'
    const blocked = asStringList(spec.blockedCidrs)

    Object.assign(netpolForm, {
      name: asString(meta.name, entry?.name || 'custom-policy'),
      mode: npMode,
      allowDns: asBool(spec.allowDns, true),
      allowInternetInCustomMode: asBool(spec.allowInternetInCustomMode, true),
      blockedCidrsText: (blocked.length
        ? blocked
        : ['10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16', '169.254.169.254/32']
      ).join('\n')
    })
  }
}

function buildCrdObject(): Record<string, unknown> {
  const base = props.entry
    ? (JSON.parse(JSON.stringify(props.entry.object)) as Record<string, unknown>)
    : {}
  const baseMeta = asRecord(base.metadata)
  const baseSpec = asRecord(base.spec)

  if (props.kind === 'templates') {
    const tags = tplForm.tagsCsv
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean)
    const allowedGroups = tplForm.allowedGroupsCsv
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean)

    const resources: Record<string, unknown> = {
      ...asRecord(baseSpec.resources),
      requests: { cpu: tplForm.reqCpu.trim(), memory: tplForm.reqMemory.trim() },
      limits: { cpu: tplForm.limCpu.trim(), memory: tplForm.limMemory.trim() }
    }
    if (tplForm.gpuResourceName.trim()) {
      resources.gpu = {
        resourceName: tplForm.gpuResourceName.trim(),
        count: Math.max(1, Number(tplForm.gpuCount) || 1)
      }
    } else {
      delete resources.gpu
    }

    const spec: Record<string, unknown> = {
      ...baseSpec,
      displayName: tplForm.displayName.trim(),
      category: tplForm.category.trim() || 'Desktop',
      tags,
      prepull: tplForm.prepull,
      container: {
        ...asRecord(baseSpec.container),
        image: tplForm.image.trim(),
        shmSize: tplForm.shmSize.trim() || '1Gi'
      },
      selkies: {
        ...asRecord(baseSpec.selkies),
        port: asNum(asRecord(baseSpec.selkies).port, 3000),
        tokenMode: tplForm.tokenMode,
        webrtcEnabled: tplForm.webrtcEnabled,
        multiMonitor: tplForm.multiMonitor
      },
      persistence: {
        ...asRecord(baseSpec.persistence),
        mode: tplForm.persistenceMode,
        size: tplForm.persistenceSize.trim() || '10Gi',
        mountPath: tplForm.mountPath.trim() || '/config',
        allowUserReset: tplForm.allowUserReset
      },
      resources,
      lifecycle: {
        ...asRecord(baseSpec.lifecycle),
        idleTimeout: tplForm.idleTimeout.trim() || '30m',
        maxDuration: tplForm.maxDuration.trim() || '12h'
      },
      access: {
        ...asRecord(baseSpec.access),
        allowedGroups
      }
    }
    if (tplForm.description.trim()) spec.description = tplForm.description.trim()
    else delete spec.description
    if (tplForm.icon.trim()) spec.icon = tplForm.icon.trim()
    else delete spec.icon
    if (tplForm.networkPolicyRef.trim()) spec.networkPolicyRef = tplForm.networkPolicyRef.trim()
    else delete spec.networkPolicyRef

    return {
      apiVersion: 'keto.io/v1alpha1',
      kind: 'WorkspaceTemplate',
      metadata: {
        ...baseMeta,
        name: tplForm.name.trim(),
        namespace: asString(baseMeta.namespace, 'keto-system')
      },
      spec
    }
  }

  if (props.kind === 'quotas') {
    const scope: Record<string, unknown> = { type: quotaForm.scopeType }
    if (quotaForm.scopeType !== 'Default' && quotaForm.subject.trim()) {
      scope.subject = quotaForm.subject.trim()
    }
    return {
      apiVersion: 'keto.io/v1alpha1',
      kind: 'WorkspaceQuota',
      metadata: {
        ...baseMeta,
        name: quotaForm.name.trim(),
        namespace: asString(baseMeta.namespace, 'keto-system')
      },
      spec: {
        scope,
        limits: {
          maxConcurrentWorkspaces: Number(quotaForm.maxConcurrentWorkspaces) || 1,
          maxPersistentWorkspaces: Number(quotaForm.maxPersistentWorkspaces) || 1,
          maxTotalCpu: quotaForm.maxTotalCpu.trim(),
          maxTotalMemory: quotaForm.maxTotalMemory.trim(),
          maxTotalGpu: Math.max(0, Number(quotaForm.maxTotalGpu) || 0),
          maxTotalStorage: quotaForm.maxTotalStorage.trim()
        }
      }
    }
  }

  const blockedCidrs = netpolForm.blockedCidrsText
    .split('\n')
    .map((s) => s.trim())
    .filter(Boolean)

  return {
    apiVersion: 'keto.io/v1alpha1',
    kind: 'WorkspaceNetworkPolicy',
    metadata: {
      ...baseMeta,
      name: netpolForm.name.trim(),
      namespace: asString(baseMeta.namespace, 'keto-system')
    },
    spec: {
      ...baseSpec,
      mode: netpolForm.mode,
      allowDns: netpolForm.allowDns,
      allowInternetInCustomMode: netpolForm.allowInternetInCustomMode,
      blockedCidrs
    }
  }
}

function serializeYamlValue(val: unknown, indent = 0): string {
  const pad = ' '.repeat(indent)
  if (val === null || val === undefined) return 'null'
  if (typeof val === 'boolean' || typeof val === 'number') return String(val)
  if (typeof val === 'string') return JSON.stringify(val)
  if (Array.isArray(val)) {
    if (val.length === 0) return '[]'
    return val
      .map((item) => {
        if (item && typeof item === 'object' && !Array.isArray(item)) {
          const lines = serializeYamlValue(item, indent + 2).split('\n')
          return `${pad}- ${lines[0]?.trimStart() || ''}${lines.length > 1 ? `\n${lines.slice(1).join('\n')}` : ''}`
        }
        return `${pad}- ${serializeYamlValue(item, 0)}`
      })
      .join('\n')
  }
  const entries = Object.entries(asRecord(val)).filter(([, v]) => v !== undefined)
  if (entries.length === 0) return '{}'
  return entries
    .map(([k, v]) => {
      if (v && typeof v === 'object') {
        const isEmptyArr = Array.isArray(v) && v.length === 0
        const isEmptyObj = !Array.isArray(v) && Object.keys(asRecord(v)).length === 0
        if (isEmptyArr || isEmptyObj) {
          return `${pad}${k}: ${isEmptyArr ? '[]' : '{}'}`
        }
        return `${pad}${k}:\n${serializeYamlValue(v, indent + 2)}`
      }
      return `${pad}${k}: ${serializeYamlValue(v, 0)}`
    })
    .join('\n')
}

function switchMode(next: 'form' | 'yaml') {
  if (next === mode.value) return
  if (next === 'yaml') {
    yamlText.value = `${serializeYamlValue(buildCrdObject())}\n`
  }
  mode.value = next
}

watch(
  [open, () => props.entry, () => props.kind],
  ([isOpen, entry, kind]) => {
    if (!isOpen) return
    error.value = null
    mode.value = 'form'
    hydrateForms(entry, kind)
    yamlText.value = entry ? entry.rawYaml : `${serializeYamlValue(buildCrdObject())}\n`
  },
  { immediate: true }
)

async function handleSave() {
  if (isGitOps.value) return
  saving.value = true
  error.value = null
  try {
    const payload =
      mode.value === 'yaml'
        ? { yaml: yamlText.value }
        : { object: buildCrdObject() }

    if (props.entry) {
      await api.adminUpdateCrd(props.kind, props.entry.name, payload)
    } else {
      await api.adminCreateCrd(props.kind, payload)
    }
    open.value = false
    emit('saved')
  } catch (err) {
    error.value = extractErrorMessage(err)
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <UModal
    v-model:open="open"
    :title="entry ? `${isGitOps ? 'View' : 'Edit'} ${entry.kind}: ${entry.name}` : `Create ${kind}`"
    description="Configure the resource visually or switch to raw Kubernetes YAML."
  >
    <template #body>
      <div class="space-y-4">
        <div class="flex items-center justify-between gap-2">
          <div class="inline-flex rounded-lg bg-zinc-950 p-1 border border-zinc-800">
            <UButton
              size="xs"
              :color="mode === 'form' ? 'primary' : 'neutral'"
              :variant="mode === 'form' ? 'solid' : 'ghost'"
              icon="i-lucide-sliders-horizontal"
              @click="switchMode('form')"
            >
              Visual Form
            </UButton>
            <UButton
              size="xs"
              :color="mode === 'yaml' ? 'primary' : 'neutral'"
              :variant="mode === 'yaml' ? 'solid' : 'ghost'"
              icon="i-lucide-file-code"
              @click="switchMode('yaml')"
            >
              YAML
            </UButton>
          </div>
        </div>

        <UAlert
          v-if="isGitOps"
          color="warning"
          variant="soft"
          icon="i-lucide-git-branch"
          title="GitOps-Managed Resource (Read-Only)"
          :description="entry?.gitops.reason || 'Managed by Flux/ArgoCD. Edit via your GitOps repository.'"
        />
        <UAlert v-if="error" color="error" variant="soft" :description="error" />

        <div v-if="mode === 'yaml'">
          <UTextarea
            v-model="yamlText"
            :rows="18"
            :readonly="isGitOps"
            class="font-mono text-xs w-full"
          />
        </div>

        <!-- WorkspaceTemplate Form -->
        <div v-else-if="kind === 'templates'" class="space-y-3 text-xs">
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label class="block text-zinc-400 mb-1">Metadata Name</label>
              <UInput v-model="tplForm.name" :disabled="isGitOps || isEditing" />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">Display Name</label>
              <UInput v-model="tplForm.displayName" :disabled="isGitOps" />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">Category</label>
              <UInput v-model="tplForm.category" :disabled="isGitOps" />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">Icon</label>
              <UInput v-model="tplForm.icon" :disabled="isGitOps" />
            </div>
          </div>

          <div>
            <label class="block text-zinc-400 mb-1">Description</label>
            <UInput v-model="tplForm.description" :disabled="isGitOps" />
          </div>

          <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div class="sm:col-span-2">
              <label class="block text-zinc-400 mb-1">Container Image</label>
              <UInput v-model="tplForm.image" :disabled="isGitOps" class="font-mono" />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">/dev/shm Size</label>
              <UInput v-model="tplForm.shmSize" :disabled="isGitOps" />
            </div>
          </div>

          <div class="grid grid-cols-2 sm:grid-cols-4 gap-3">
            <div>
              <label class="block text-zinc-400 mb-1">CPU Req</label>
              <UInput v-model="tplForm.reqCpu" :disabled="isGitOps" />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">RAM Req</label>
              <UInput v-model="tplForm.reqMemory" :disabled="isGitOps" />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">CPU Limit</label>
              <UInput v-model="tplForm.limCpu" :disabled="isGitOps" />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">RAM Limit</label>
              <UInput v-model="tplForm.limMemory" :disabled="isGitOps" />
            </div>
          </div>

          <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div>
              <label class="block text-zinc-400 mb-1">Persistence</label>
              <USelect
                v-model="tplForm.persistenceMode"
                :items="['ephemeral', 'persistent']"
                :disabled="isGitOps"
                class="w-full"
              />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">PVC Size</label>
              <UInput v-model="tplForm.persistenceSize" :disabled="isGitOps" />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">Network Policy Ref</label>
              <UInput v-model="tplForm.networkPolicyRef" :disabled="isGitOps" />
            </div>
          </div>

          <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div class="sm:col-span-2">
              <label class="block text-zinc-400 mb-1">GPU Resource (optional)</label>
              <UInput
                v-model="tplForm.gpuResourceName"
                placeholder="nvidia.com/gpu"
                :disabled="isGitOps"
              />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">GPU Count</label>
              <UInput v-model.number="tplForm.gpuCount" type="number" min="1" :disabled="isGitOps" />
            </div>
          </div>

          <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label class="block text-zinc-400 mb-1">Allowed Groups (comma-separated)</label>
              <UInput v-model="tplForm.allowedGroupsCsv" :disabled="isGitOps" />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">Tags (comma-separated)</label>
              <UInput v-model="tplForm.tagsCsv" :disabled="isGitOps" />
            </div>
          </div>

          <div class="grid grid-cols-2 sm:grid-cols-4 gap-2 pt-2">
            <label class="flex items-center gap-2 text-zinc-300">
              <input v-model="tplForm.prepull" type="checkbox" :disabled="isGitOps">
              Prepull Image
            </label>
            <label class="flex items-center gap-2 text-zinc-300">
              <input v-model="tplForm.allowUserReset" type="checkbox" :disabled="isGitOps">
              Allow PVC Reset
            </label>
            <label class="flex items-center gap-2 text-zinc-300">
              <input v-model="tplForm.tokenMode" type="checkbox" :disabled="isGitOps">
              Selkies Token Mode
            </label>
            <label class="flex items-center gap-2 text-zinc-300">
              <input v-model="tplForm.webrtcEnabled" type="checkbox" :disabled="isGitOps">
              WebRTC Opt-In
            </label>
          </div>
        </div>

        <!-- WorkspaceQuota Form -->
        <div v-else-if="kind === 'quotas'" class="space-y-3 text-xs">
          <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div>
              <label class="block text-zinc-400 mb-1">Metadata Name</label>
              <UInput v-model="quotaForm.name" :disabled="isGitOps || isEditing" />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">Scope Type</label>
              <USelect
                v-model="quotaForm.scopeType"
                :items="['Default', 'Group', 'User']"
                :disabled="isGitOps"
                class="w-full"
              />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">Subject</label>
              <UInput
                v-model="quotaForm.subject"
                :disabled="isGitOps || quotaForm.scopeType === 'Default'"
              />
            </div>
          </div>
          <div class="grid grid-cols-2 sm:grid-cols-3 gap-3">
            <div>
              <label class="block text-zinc-400 mb-1">Max Concurrent</label>
              <UInput
                v-model.number="quotaForm.maxConcurrentWorkspaces"
                type="number"
                min="1"
                :disabled="isGitOps"
              />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">Max Persistent</label>
              <UInput
                v-model.number="quotaForm.maxPersistentWorkspaces"
                type="number"
                min="0"
                :disabled="isGitOps"
              />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">Max GPUs</label>
              <UInput
                v-model.number="quotaForm.maxTotalGpu"
                type="number"
                min="0"
                :disabled="isGitOps"
              />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">Max CPU</label>
              <UInput v-model="quotaForm.maxTotalCpu" :disabled="isGitOps" />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">Max Memory</label>
              <UInput v-model="quotaForm.maxTotalMemory" :disabled="isGitOps" />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">Max Storage</label>
              <UInput v-model="quotaForm.maxTotalStorage" :disabled="isGitOps" />
            </div>
          </div>
        </div>

        <!-- WorkspaceNetworkPolicy Form -->
        <div v-else class="space-y-3 text-xs">
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label class="block text-zinc-400 mb-1">Metadata Name</label>
              <UInput v-model="netpolForm.name" :disabled="isGitOps || isEditing" />
            </div>
            <div>
              <label class="block text-zinc-400 mb-1">Isolation Mode</label>
              <USelect
                v-model="netpolForm.mode"
                :items="['InternetOnly', 'CustomEgress', 'Airgapped']"
                :disabled="isGitOps"
                class="w-full"
              />
            </div>
          </div>
          <div class="flex flex-wrap gap-4 pt-1">
            <label class="flex items-center gap-2 text-zinc-300">
              <input v-model="netpolForm.allowDns" type="checkbox" :disabled="isGitOps">
              Allow Cluster DNS (UDP/TCP 53)
            </label>
            <label
              v-if="netpolForm.mode === 'CustomEgress'"
              class="flex items-center gap-2 text-zinc-300"
            >
              <input
                v-model="netpolForm.allowInternetInCustomMode"
                type="checkbox"
                :disabled="isGitOps"
              >
              Allow Internet Egress
            </label>
          </div>
          <div v-if="netpolForm.mode !== 'Airgapped'">
            <label class="block text-zinc-400 mb-1">Blocked CIDRs (one per line)</label>
            <UTextarea
              v-model="netpolForm.blockedCidrsText"
              :rows="5"
              :readonly="isGitOps"
              class="font-mono text-xs w-full"
            />
          </div>
        </div>
      </div>
    </template>

    <template #footer>
      <div class="flex justify-end gap-2 w-full">
        <UButton color="neutral" variant="ghost" @click="open = false">Close</UButton>
        <UButton
          v-if="!isGitOps"
          color="primary"
          :loading="saving"
          icon="i-lucide-save"
          @click="handleSave"
        >
          Apply CRD
        </UButton>
      </div>
    </template>
  </UModal>
</template>
