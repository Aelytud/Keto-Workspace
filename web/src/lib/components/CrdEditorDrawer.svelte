<script lang="ts">
  import {
    Button,
    Callout,
    Checkbox,
    CodeEditor,
    Drawer,
    Input,
    NumberInput,
    Segmented,
    Select,
    Textarea,
    errorMessage
  } from '@aelytud/kronos-ui';
  import { DESKTOP_IMAGE, desktopContainer, ketoApi } from '../api/keto.js';
  import type { CrdEntryDto, CrdKindParam } from '../types/keto.js';

  interface Props {
    open?: boolean;
    kind: CrdKindParam;
    entry: CrdEntryDto | null;
    initialMode?: 'form' | 'yaml';
    onsaved?: () => void;
  }

  let {
    open = $bindable(false),
    kind,
    entry,
    initialMode = 'form',
    onsaved
  }: Props = $props();

  let mode = $state<'form' | 'yaml'>('form');
  let yamlText = $state('');
  let saving = $state(false);
  let error = $state<string | null>(null);

  const isGitOps = $derived(entry?.gitops.managed ?? false);
  const isEditing = $derived(entry !== null);

  let tpl = $state({
    name: '',
    displayName: '',
    category: 'Desktop',
    description: '',
    icon: 'mdi:desktop-classic',
    tagsCsv: '',
    image: DESKTOP_IMAGE,
    shmSize: '2Gi',
    persistenceMode: 'ephemeral' as 'ephemeral' | 'persistent',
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
    allowedGroupsCsv: '',
    networkPolicyRef: ''
  });

  let quota = $state({
    name: '',
    scopeType: 'Group' as 'Default' | 'Group' | 'User',
    subject: 'workspace-users',
    maxConcurrentWorkspaces: 3,
    maxPersistentWorkspaces: 2,
    maxTotalCpu: '8',
    maxTotalMemory: '16Gi',
    maxTotalGpu: 1,
    maxTotalStorage: '60Gi'
  });

  let netpol = $state({
    name: '',
    mode: 'InternetOnly' as 'InternetOnly' | 'CustomEgress' | 'Airgapped',
    allowDns: true,
    allowInternetInCustomMode: true,
    blockedCidrsText: '10.0.0.0/8\n172.16.0.0/12\n192.168.0.0/16\n169.254.169.254/32'
  });

  function asRecord(v: unknown): Record<string, unknown> {
    return v && typeof v === 'object' && !Array.isArray(v)
      ? (v as Record<string, unknown>)
      : {};
  }

  function asString(v: unknown, fallback = ''): string {
    return typeof v === 'string' ? v : fallback;
  }

  function asBool(v: unknown, fallback = false): boolean {
    return typeof v === 'boolean' ? v : fallback;
  }

  function asNum(v: unknown, fallback: number): number {
    return typeof v === 'number' && Number.isFinite(v) ? v : fallback;
  }

  function asStringList(v: unknown): string[] {
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
  }

  function hydrateForms(currentEntry: CrdEntryDto | null, currentKind: CrdKindParam): void {
    const obj = currentEntry ? asRecord(currentEntry.object) : {};
    const meta = asRecord(obj.metadata);
    const spec = asRecord(obj.spec);

    if (currentKind === 'templates') {
      const container = asRecord(spec.container);
      const persistence = asRecord(spec.persistence);
      const resources = asRecord(spec.resources);
      const reqs = asRecord(resources.requests);
      const lims = asRecord(resources.limits);
      const gpu = asRecord(resources.gpu);
      const selkies = asRecord(spec.selkies);
      const lifecycle = asRecord(spec.lifecycle);
      const access = asRecord(spec.access);

      tpl = {
        name: asString(meta.name, currentEntry?.name || 'custom-desktop'),
        displayName: asString(spec.displayName, 'Custom Desktop'),
        category: asString(spec.category, 'Desktop'),
        description: asString(spec.description, ''),
        icon: currentEntry ? asString(spec.icon, '') : 'mdi:desktop-classic',
        tagsCsv: asStringList(spec.tags).join(', '),
        image: asString(container.image, DESKTOP_IMAGE),
        shmSize: asString(container.shmSize, '2Gi'),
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
        allowedGroupsCsv: currentEntry
          ? asStringList(access.allowedGroups).join(', ')
          : 'workspace-users, admins',
        networkPolicyRef: currentEntry ? asString(spec.networkPolicyRef, '') : 'internet-only'
      };
    } else if (currentKind === 'quotas') {
      const scope = asRecord(spec.scope);
      const limits = asRecord(spec.limits);
      const scopeRaw = asString(scope.type, 'Group');
      const scopeType = scopeRaw === 'Default' || scopeRaw === 'User' ? scopeRaw : 'Group';

      quota = {
        name: asString(meta.name, currentEntry?.name || 'custom-quota'),
        scopeType,
        subject: asString(scope.subject, ''),
        maxConcurrentWorkspaces: asNum(limits.maxConcurrentWorkspaces, 3),
        maxPersistentWorkspaces: asNum(limits.maxPersistentWorkspaces, 2),
        maxTotalCpu: currentEntry ? asString(limits.maxTotalCpu, '') : '8',
        maxTotalMemory: currentEntry ? asString(limits.maxTotalMemory, '') : '16Gi',
        maxTotalGpu: asNum(limits.maxTotalGpu, 1),
        maxTotalStorage: currentEntry ? asString(limits.maxTotalStorage, '') : '60Gi'
      };
    } else {
      const modeRaw = asString(spec.mode, 'InternetOnly');
      const npMode =
        modeRaw === 'CustomEgress' || modeRaw === 'Airgapped' ? modeRaw : 'InternetOnly';
      const blocked = asStringList(spec.blockedCidrs);

      netpol = {
        name: asString(meta.name, currentEntry?.name || 'custom-policy'),
        mode: npMode,
        allowDns: asBool(spec.allowDns, true),
        allowInternetInCustomMode: asBool(spec.allowInternetInCustomMode, true),
        blockedCidrsText: (blocked.length
          ? blocked
          : ['10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16', '169.254.169.254/32']
        ).join('\n')
      };
    }
  }

  function buildCrdObject(
    desktop?: Awaited<ReturnType<typeof desktopContainer>>
  ): Record<string, unknown> {
    const base = entry
      ? (JSON.parse(JSON.stringify(entry.object)) as Record<string, unknown>)
      : {};
    const baseMeta = asRecord(base.metadata);
    const baseSpec = asRecord(base.spec);

    if (kind === 'templates') {
      const tags = tpl.tagsCsv
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      const allowedGroups = tpl.allowedGroupsCsv
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);

      const resources: Record<string, unknown> = {
        ...asRecord(baseSpec.resources),
        requests: { cpu: tpl.reqCpu.trim(), memory: tpl.reqMemory.trim() },
        limits: { cpu: tpl.limCpu.trim(), memory: tpl.limMemory.trim() }
      };
      if (tpl.gpuResourceName.trim()) {
        resources.gpu = {
          resourceName: tpl.gpuResourceName.trim(),
          count: Math.max(1, Number(tpl.gpuCount) || 1)
        };
      } else {
        delete resources.gpu;
      }

      const spec: Record<string, unknown> = {
        ...baseSpec,
        displayName: tpl.displayName.trim(),
        category: tpl.category.trim() || 'Desktop',
        tags,
        prepull: tpl.prepull,
        container: (() => {
          const baseContainer = asRecord(baseSpec.container);
          const container: Record<string, unknown> = {
            ...baseContainer,
            image: tpl.image.trim(),
            shmSize: tpl.shmSize.trim() || '1Gi'
          };
          if (
            !entry &&
            (tpl.image.trim().includes('linuxserver/') || tpl.image.trim() === DESKTOP_IMAGE)
          ) {
            if (!baseContainer.security) {
              container.security = {
                preset: 's6-desktop',
                allowPrivilegeEscalation: false,
                addCapabilities: ['CHOWN', 'SETUID', 'SETGID', 'DAC_OVERRIDE', 'FOWNER', 'KILL']
              };
            }
            if (!baseContainer.env) {
              container.env = [
                { name: 'PUID', value: '1000' },
                { name: 'PGID', value: '1000' },
                { name: 'TZ', value: 'UTC' }
              ];
            }
          }
          return desktop ? { ...desktop, shmSize: container.shmSize } : container;
        })(),
        selkies: {
          ...asRecord(baseSpec.selkies),
          port: asNum(asRecord(baseSpec.selkies).port, 3000),
          tokenMode: tpl.tokenMode,
          webrtcEnabled: tpl.webrtcEnabled,
          multiMonitor: tpl.multiMonitor
        },
        persistence: {
          ...asRecord(baseSpec.persistence),
          mode: tpl.persistenceMode,
          size: tpl.persistenceSize.trim() || '10Gi',
          mountPath: tpl.mountPath.trim() || '/config',
          allowUserReset: tpl.allowUserReset
        },
        resources,
        lifecycle: {
          ...asRecord(baseSpec.lifecycle),
          idleTimeout: tpl.idleTimeout.trim() || '30m',
          maxDuration: tpl.maxDuration.trim() || '12h'
        },
        access: {
          ...asRecord(baseSpec.access),
          allowedGroups
        }
      };
      if (tpl.description.trim()) spec.description = tpl.description.trim();
      else delete spec.description;
      if (tpl.icon.trim()) spec.icon = tpl.icon.trim();
      else delete spec.icon;
      if (tpl.networkPolicyRef.trim()) spec.networkPolicyRef = tpl.networkPolicyRef.trim();
      else delete spec.networkPolicyRef;

      return {
        apiVersion: 'keto.io/v1alpha1',
        kind: 'WorkspaceTemplate',
        metadata: {
          ...baseMeta,
          name: tpl.name.trim(),
          namespace: asString(baseMeta.namespace, 'keto-system')
        },
        spec
      };
    }

    if (kind === 'quotas') {
      const scope: Record<string, unknown> = { type: quota.scopeType };
      if (quota.scopeType !== 'Default' && quota.subject.trim()) {
        scope.subject = quota.subject.trim();
      }
      const limits: Record<string, unknown> = {
        maxConcurrentWorkspaces: Math.max(1, Math.trunc(Number(quota.maxConcurrentWorkspaces) || 1)),
        maxPersistentWorkspaces: Math.max(0, Math.trunc(Number(quota.maxPersistentWorkspaces) || 0)),
        maxTotalGpu: Math.max(0, Math.trunc(Number(quota.maxTotalGpu) || 0))
      };
      if (quota.maxTotalCpu.trim()) limits.maxTotalCpu = quota.maxTotalCpu.trim();
      if (quota.maxTotalMemory.trim()) limits.maxTotalMemory = quota.maxTotalMemory.trim();
      if (quota.maxTotalStorage.trim()) limits.maxTotalStorage = quota.maxTotalStorage.trim();

      return {
        apiVersion: 'keto.io/v1alpha1',
        kind: 'WorkspaceQuota',
        metadata: {
          ...baseMeta,
          name: quota.name.trim(),
          namespace: asString(baseMeta.namespace, 'keto-system')
        },
        spec: {
          scope,
          limits
        }
      };
    }

    const blockedCidrs = netpol.blockedCidrsText
      .split('\n')
      .map((s) => s.trim())
      .filter(Boolean);

    return {
      apiVersion: 'keto.io/v1alpha1',
      kind: 'WorkspaceNetworkPolicy',
      metadata: {
        ...baseMeta,
        name: netpol.name.trim(),
        namespace: asString(baseMeta.namespace, 'keto-system')
      },
      spec: {
        ...baseSpec,
        mode: netpol.mode,
        allowDns: netpol.allowDns,
        allowInternetInCustomMode: netpol.allowInternetInCustomMode,
        blockedCidrs
      }
    };
  }

  function serializeYamlValue(val: unknown, indent = 0): string {
    const pad = ' '.repeat(indent);
    if (val === null || val === undefined) return 'null';
    if (typeof val === 'boolean' || typeof val === 'number') return String(val);
    if (typeof val === 'string') return JSON.stringify(val);
    if (Array.isArray(val)) {
      if (val.length === 0) return '[]';
      return val
        .map((item) => {
          if (item && typeof item === 'object' && !Array.isArray(item)) {
            const lines = serializeYamlValue(item, indent + 2).split('\n');
            return `${pad}- ${lines[0]?.trimStart() ?? ''}${lines.length > 1 ? `\n${lines.slice(1).join('\n')}` : ''}`;
          }
          return `${pad}- ${serializeYamlValue(item, 0)}`;
        })
        .join('\n');
    }
    const entries = Object.entries(asRecord(val)).filter(([, v]) => v !== undefined);
    if (entries.length === 0) return '{}';
    return entries
      .map(([k, v]) => {
        if (v && typeof v === 'object') {
          const isEmptyArr = Array.isArray(v) && v.length === 0;
          const isEmptyObj = !Array.isArray(v) && Object.keys(asRecord(v)).length === 0;
          if (isEmptyArr || isEmptyObj) {
            return `${pad}${k}: ${isEmptyArr ? '[]' : '{}'}`;
          }
          return `${pad}${k}:\n${serializeYamlValue(v, indent + 2)}`;
        }
        return `${pad}${k}: ${serializeYamlValue(v, 0)}`;
      })
      .join('\n');
  }

  function switchMode(next: string): void {
    const target = next === 'yaml' ? 'yaml' : 'form';
    if (target === mode) return;
    if (target === 'yaml') {
      yamlText = `${serializeYamlValue(buildCrdObject())}\n`;
    }
    mode = target;
  }

  $effect(() => {
    if (!open) return;
    error = null;
    mode = initialMode;
    hydrateForms(entry, kind);
    yamlText = entry ? entry.rawYaml : `${serializeYamlValue(buildCrdObject())}\n`;
  });

  async function handleSave(): Promise<void> {
    if (isGitOps || saving) return;
    saving = true;
    error = null;
    try {
      const desktop =
        !entry && mode !== 'yaml' && kind === 'templates' && tpl.image.trim() === DESKTOP_IMAGE
          ? await desktopContainer()
          : undefined;
      const payload = mode === 'yaml' ? { yaml: yamlText } : { object: buildCrdObject(desktop) };
      if (entry) {
        await ketoApi.adminUpdateCrd(kind, entry.name, payload);
      } else {
        await ketoApi.adminCreateCrd(kind, payload);
      }
      open = false;
      onsaved?.();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      saving = false;
    }
  }
</script>

<Drawer
  bind:open
  size="lg"
  title={entry
    ? `${isGitOps ? 'View' : 'Edit'} ${entry.kind}: ${entry.name}`
    : kind === 'templates'
      ? 'New template'
      : kind === 'quotas'
        ? 'New quota'
        : 'New network policy'}
  description="Configure the resource visually or switch to raw Kubernetes YAML."
>
  <div class="crd-drawer-stack">
    <div class="crd-mode-row">
      <Segmented
        value={mode}
        onchange={switchMode}
        items={[
          { value: 'form', label: 'Visual form' },
          { value: 'yaml', label: 'YAML' }
        ]}
      />
    </div>

    {#if isGitOps}
      <Callout tone="warning" word="GitOps">
        {entry?.gitops.reason || 'Managed by Flux/ArgoCD. Edit via your GitOps repository.'}
      </Callout>
    {/if}

    {#if error}
      <Callout tone="danger" word="Error">{error}</Callout>
    {/if}

    {#if mode === 'yaml'}
      <CodeEditor
        bind:value={yamlText}
        language="yaml"
        label="Kubernetes resource YAML"
        readonly={isGitOps}
        height="520px"
        onsave={() => void handleSave()}
      />
    {:else if kind === 'templates'}
      <div class="space-y-4">
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <Input label="Metadata name" bind:value={tpl.name} mono disabled={isGitOps || isEditing} />
          <Input label="Display name" bind:value={tpl.displayName} disabled={isGitOps} />
          <Input label="Category" bind:value={tpl.category} disabled={isGitOps} />
          <Input label="Icon" bind:value={tpl.icon} mono disabled={isGitOps} />
        </div>

        <Input label="Description" bind:value={tpl.description} disabled={isGitOps} />

        <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div class="sm:col-span-2">
            <Input label="Container image" bind:value={tpl.image} mono disabled={isGitOps} />
          </div>
          <Input label="/dev/shm size" bind:value={tpl.shmSize} mono disabled={isGitOps} />
        </div>

        <div class="grid grid-cols-2 sm:grid-cols-4 gap-3">
          <Input label="CPU req" bind:value={tpl.reqCpu} mono disabled={isGitOps} />
          <Input label="RAM req" bind:value={tpl.reqMemory} mono disabled={isGitOps} />
          <Input label="CPU limit" bind:value={tpl.limCpu} mono disabled={isGitOps} />
          <Input label="RAM limit" bind:value={tpl.limMemory} mono disabled={isGitOps} />
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <Select
            label="Persistence"
            value={tpl.persistenceMode}
            disabled={isGitOps}
            onchange={(v) => (tpl.persistenceMode = v === 'persistent' ? 'persistent' : 'ephemeral')}
            options={[
              { value: 'ephemeral', label: 'Ephemeral' },
              { value: 'persistent', label: 'Persistent' }
            ]}
          />
          <Input label="PVC size" bind:value={tpl.persistenceSize} mono disabled={isGitOps} />
          <Input label="Network policy ref" bind:value={tpl.networkPolicyRef} mono disabled={isGitOps} />
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div class="sm:col-span-2">
            <Input
              label="GPU resource"
              optional
              placeholder="nvidia.com/gpu"
              bind:value={tpl.gpuResourceName}
              mono
              disabled={isGitOps}
            />
          </div>
          <NumberInput label="GPU count" bind:value={tpl.gpuCount} min={1} disabled={isGitOps} />
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <Input label="Allowed groups" bind:value={tpl.allowedGroupsCsv} disabled={isGitOps} />
          <Input label="Tags" bind:value={tpl.tagsCsv} disabled={isGitOps} />
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <Checkbox label="Prepull image" bind:checked={tpl.prepull} disabled={isGitOps} />
          <Checkbox label="Allow PVC reset" bind:checked={tpl.allowUserReset} disabled={isGitOps} />
          <Checkbox label="Selkies token mode" bind:checked={tpl.tokenMode} disabled={isGitOps} />
          <Checkbox label="WebRTC opt-in" bind:checked={tpl.webrtcEnabled} disabled={isGitOps} />
        </div>
      </div>
    {:else if kind === 'quotas'}
      <div class="space-y-4">
        <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <Input label="Metadata name" bind:value={quota.name} mono disabled={isGitOps || isEditing} />
          <Select
            label="Scope type"
            value={quota.scopeType}
            disabled={isGitOps}
            onchange={(v) =>
              (quota.scopeType = v === 'Default' || v === 'User' ? v : 'Group')}
            options={[
              { value: 'Default', label: 'Default' },
              { value: 'Group', label: 'Group' },
              { value: 'User', label: 'User' }
            ]}
          />
          <Input
            label="Subject"
            bind:value={quota.subject}
            disabled={isGitOps || quota.scopeType === 'Default'}
          />
        </div>
        <div class="grid grid-cols-2 sm:grid-cols-3 gap-3">
          <NumberInput
            label="Max concurrent"
            bind:value={quota.maxConcurrentWorkspaces}
            min={1}
            disabled={isGitOps}
          />
          <NumberInput
            label="Max persistent"
            bind:value={quota.maxPersistentWorkspaces}
            min={0}
            disabled={isGitOps}
          />
          <NumberInput label="Max GPUs" bind:value={quota.maxTotalGpu} min={0} disabled={isGitOps} />
          <Input label="Max CPU" bind:value={quota.maxTotalCpu} mono disabled={isGitOps} />
          <Input label="Max memory" bind:value={quota.maxTotalMemory} mono disabled={isGitOps} />
          <Input label="Max storage" bind:value={quota.maxTotalStorage} mono disabled={isGitOps} />
        </div>
      </div>
    {:else}
      <div class="space-y-4">
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <Input label="Metadata name" bind:value={netpol.name} mono disabled={isGitOps || isEditing} />
          <Select
            label="Isolation mode"
            value={netpol.mode}
            disabled={isGitOps}
            onchange={(v) =>
              (netpol.mode =
                v === 'CustomEgress' || v === 'Airgapped' ? v : 'InternetOnly')}
            options={[
              { value: 'InternetOnly', label: 'InternetOnly' },
              { value: 'CustomEgress', label: 'CustomEgress' },
              { value: 'Airgapped', label: 'Airgapped' }
            ]}
          />
        </div>
        <div class="flex flex-wrap gap-4">
          <Checkbox
            label="Allow cluster DNS (UDP/TCP 53)"
            bind:checked={netpol.allowDns}
            disabled={isGitOps}
          />
          {#if netpol.mode === 'CustomEgress'}
            <Checkbox
              label="Allow internet egress"
              bind:checked={netpol.allowInternetInCustomMode}
              disabled={isGitOps}
            />
          {/if}
        </div>
        {#if netpol.mode !== 'Airgapped'}
          <Textarea
            label="Blocked CIDRs (one per line)"
            bind:value={netpol.blockedCidrsText}
            rows={5}
            mono
            readonly={isGitOps}
          />
        {/if}
      </div>
    {/if}
  </div>

  {#snippet footer()}
    <Button variant="ghost" onclick={() => (open = false)}>Close</Button>
    {#if !isGitOps}
      <Button variant="primary" shortcut="mod+s" loading={saving} onclick={handleSave}>
        {entry ? 'Save' : 'Create'}
      </Button>
    {/if}
  {/snippet}
</Drawer>

<style>
  .crd-drawer-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .crd-mode-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }
</style>
