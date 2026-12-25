<script lang="ts">
  import { untrack } from 'svelte';
  import {
    Button,
    Callout,
    Checkbox,
    CodeEditor,
    ConfirmDialog,
    Drawer,
    Input,
    NumberInput,
    Segmented,
    Select,
    Textarea,
    errorMessage,
    pushToast, Reveal, Swap
  } from '@aelytud/kronos-ui';
  import { DESKTOP_IMAGE, desktopContainer, ketoApi } from '../api/keto.js';
  import { parseBytes, parseCpuMillicores } from '../workspace.js';
  import type { CrdEntryDto, CrdKindParam } from '../types/keto.js';

  interface Props {
    open?: boolean;
    kind: CrdKindParam;
    entry: CrdEntryDto | null;
    initialMode?: 'form' | 'yaml';
    onsaved?: () => void;
    /** May look, not change. */
    readonly?: boolean;
  }

  let {
    open = $bindable(false),
    kind,
    entry,
    initialMode = 'form',
    onsaved,
    readonly = false
  }: Props = $props();

  let mode = $state<'form' | 'yaml'>('form');
  let yamlText = $state('');
  let saving = $state(false);
  let error = $state<string | null>(null);

  const managed = $derived(entry?.gitops.managed ?? false);
  /** No field may be changed: it belongs to a Git repository, or the person may only look. */
  const isGitOps = $derived(managed || readonly);
  const isEditing = $derived(entry !== null);

  let tpl = $state({
    name: '',
    displayName: '',
    category: 'Desktop',
    description: '',
    icon: '',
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
    maxConcurrentWorkspaces: '3',
    maxPersistentWorkspaces: '2',
    maxTotalCpu: '8',
    maxTotalMemory: '16Gi',
    maxTotalGpu: '1',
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

  /** A limit that is not set stays empty: showing a number would add it on the next save. */
  function asCount(v: unknown, fresh: string): string {
    return typeof v === 'number' ? String(v) : entry ? '' : fresh;
  }
  const count = (text: string): number | null => (/^\d+$/.test(text.trim()) ? Number(text.trim()) : null);
  const countProblem = (text: string): string | undefined => (!text.trim() || count(text) !== null ? undefined : 'Enter a whole number, or leave it empty.');
  const cpuProblem = (text: string): string | undefined => (!text.trim() || parseCpuMillicores(text) !== null ? undefined : 'Like 2, 0.5 or 500m.');
  const bytesProblem = (text: string): string | undefined => (!text.trim() || parseBytes(text) !== null ? undefined : 'Like 512Mi or 8Gi.');
  const durationProblem = (text: string): string | undefined => (!text.trim() || /^(\d+(s|m|h|d))+$/.test(text.trim()) ? undefined : 'Like 30m, 12h or 1d.');
  const nameProblem = (text: string): string | undefined => (/^[a-z0-9]([-a-z0-9]*[a-z0-9])?$/.test(text.trim()) ? undefined : 'Lower-case letters, digits and hyphens.');

  const problem = $derived.by(() => {
    if (mode === 'yaml') return false;
    if (kind === 'templates') return Boolean(nameProblem(tpl.name) || !tpl.displayName.trim() || !tpl.image.trim() || [tpl.reqCpu, tpl.limCpu].some(cpuProblem) || [tpl.reqMemory, tpl.limMemory, tpl.shmSize, tpl.persistenceSize].some(bytesProblem) || [tpl.idleTimeout, tpl.maxDuration].some(durationProblem));
    if (kind === 'quotas') return Boolean(nameProblem(quota.name) || (quota.scopeType !== 'Default' && !quota.subject.trim()) || [quota.maxConcurrentWorkspaces, quota.maxPersistentWorkspaces, quota.maxTotalGpu].some(countProblem) || cpuProblem(quota.maxTotalCpu) || [quota.maxTotalMemory, quota.maxTotalStorage].some(bytesProblem));
    return Boolean(nameProblem(netpol.name));
  });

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
        name: asString(meta.name, currentEntry?.name || ''),
        displayName: asString(spec.displayName, ''),
        category: asString(spec.category, 'Desktop'),
        description: asString(spec.description, ''),
        icon: currentEntry ? asString(spec.icon, '') : '',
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
          : '',
        networkPolicyRef: currentEntry ? asString(spec.networkPolicyRef, '') : 'internet-only'
      };
    } else if (currentKind === 'quotas') {
      const scope = asRecord(spec.scope);
      const limits = asRecord(spec.limits);
      const scopeRaw = asString(scope.type, 'Group');
      const scopeType = scopeRaw === 'Default' || scopeRaw === 'User' ? scopeRaw : 'Group';

      quota = {
        name: asString(meta.name, currentEntry?.name || ''),
        scopeType,
        subject: asString(scope.subject, ''),
        maxConcurrentWorkspaces: asCount(limits.maxConcurrentWorkspaces, '3'),
        maxPersistentWorkspaces: asCount(limits.maxPersistentWorkspaces, '2'),
        maxTotalCpu: currentEntry ? asString(limits.maxTotalCpu, '') : '8',
        maxTotalMemory: currentEntry ? asString(limits.maxTotalMemory, '') : '16Gi',
        maxTotalGpu: asCount(limits.maxTotalGpu, '1'),
        maxTotalStorage: currentEntry ? asString(limits.maxTotalStorage, '') : '60Gi'
      };
    } else {
      const modeRaw = asString(spec.mode, 'InternetOnly');
      const npMode =
        modeRaw === 'CustomEgress' || modeRaw === 'Airgapped' ? modeRaw : 'InternetOnly';
      const blocked = asStringList(spec.blockedCidrs);

      netpol = {
        name: asString(meta.name, currentEntry?.name || ''),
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
      const limits: Record<string, unknown> = {};
      for (const key of ['maxConcurrentWorkspaces', 'maxPersistentWorkspaces', 'maxTotalGpu'] as const) {
        const n = count(quota[key]);
        if (n !== null) limits[key] = n;
      }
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
      // Untouched resources keep their own text, with order and comments.
      const same = entry && JSON.stringify([tpl, quota, netpol]) === formStart;
      yamlText = same ? entry!.rawYaml : `${serializeYamlValue(buildCrdObject())}\n`;
      yamlStart = yamlText;
    } else if (yamlText !== yamlStart) {
      // The form cannot read hand-written YAML back.
      ask = 'form';
      return;
    }
    mode = target;
  }

  $effect(() => {
    if (!open) return;
    void entry;
    void kind;
    // Only opening fills the form. Tracking the fields here would undo every key press.
    untrack(() => {
      error = null;
      mode = initialMode;
      hydrateForms(entry, kind);
      yamlText = entry ? entry.rawYaml : `${serializeYamlValue(buildCrdObject())}\n`;
      yamlStart = yamlText;
      formStart = JSON.stringify([tpl, quota, netpol]);
    });
  });

  let yamlStart = $state('');
  let formStart = $state('');
  const dirty = $derived(!isGitOps && (yamlText !== yamlStart || JSON.stringify([tpl, quota, netpol]) !== formStart));
  let ask = $state<'close' | 'form' | null>(null);

  /** The form steps aside for the question and comes back as it was when the answer is no. */
  function close(): void {
    if (dirty) ask = 'close';
    else open = false;
  }
  function discard(): void {
    if (ask === 'form') {
      yamlText = yamlStart;
      mode = 'form';
    } else open = false;
    ask = null;
  }

  async function handleSave(): Promise<void> {
    if (isGitOps || saving || problem) return;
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
      pushToast({ title: entry ? `${entry.name} saved` : 'Created', tone: 'success' });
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
  bind:open={() => open && ask !== 'close', (next) => { if (!next) close(); }}
  size="lg"
  title={entry ? entry.name : kind === 'templates' ? 'New template' : kind === 'quotas' ? 'New quota' : 'New network policy'}
  description={entry ? { templates: 'Template', quotas: 'Quota', 'network-policies': 'Network policy' }[kind] : undefined}
>
  <div class="crd-drawer-stack">
    <div>
      <Segmented
        value={mode}
        onchange={switchMode}
        items={[
          { value: 'form', label: 'Form' },
          { value: 'yaml', label: 'YAML' }
        ]}
      />
    </div>

    <Reveal when={managed}>
      <Callout tone="info" word="Read only">
        {entry?.gitops.reason || 'This comes from a Git repository. Change it there.'}
      </Callout>
    </Reveal>

    <Swap key={mode}>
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
      <section class="crd-sec">
        <div class="crd-2">
          <Input label="Name" placeholder="Firefox for school" bind:value={tpl.displayName} disabled={isGitOps} />
          <Input label="ID" placeholder="firefox-school" bind:value={tpl.name} mono disabled={isGitOps || isEditing} error={tpl.name ? nameProblem(tpl.name) : undefined} />
        </div>
        <Input label="Description" optional bind:value={tpl.description} disabled={isGitOps} />
        <div class="crd-3">
          <Input label="Category" bind:value={tpl.category} disabled={isGitOps} />
          <Input label="Icon" optional placeholder="simple-icons:firefox" bind:value={tpl.icon} mono disabled={isGitOps} />
          <Input label="Tags" optional placeholder="web, office" bind:value={tpl.tagsCsv} disabled={isGitOps} />
        </div>
        <Input label="Allowed groups" bind:value={tpl.allowedGroupsCsv} disabled={isGitOps} hint="Separated by commas. Empty means everyone who may start apps." />
      </section>

      <section class="crd-sec">
        <h3>Image</h3>
        <Input label="Container image" bind:value={tpl.image} mono disabled={isGitOps} />
        <Checkbox label="Download it to every node in advance" bind:checked={tpl.prepull} disabled={isGitOps} />
      </section>

      <section class="crd-sec">
        <h3>Size</h3>
        <div class="crd-4">
          <Input label="CPU, at most" bind:value={tpl.limCpu} mono disabled={isGitOps} error={cpuProblem(tpl.limCpu)} />
          <Input label="Memory, at most" bind:value={tpl.limMemory} mono disabled={isGitOps} error={bytesProblem(tpl.limMemory)} />
          <Input label="CPU reserved" bind:value={tpl.reqCpu} mono disabled={isGitOps} error={cpuProblem(tpl.reqCpu)} />
          <Input label="Memory reserved" bind:value={tpl.reqMemory} mono disabled={isGitOps} error={bytesProblem(tpl.reqMemory)} />
        </div>
        <div class="crd-3">
          <Input label="Shared memory" bind:value={tpl.shmSize} mono disabled={isGitOps} error={bytesProblem(tpl.shmSize)} />
          <Input label="GPU resource" optional placeholder="nvidia.com/gpu" bind:value={tpl.gpuResourceName} mono disabled={isGitOps} />
          <NumberInput label="GPUs" bind:value={tpl.gpuCount} min={1} disabled={isGitOps || !tpl.gpuResourceName.trim()} />
        </div>
      </section>

      <section class="crd-sec">
        <h3>Files</h3>
        <div class="crd-3">
          <Select
            label="After it stops"
            value={tpl.persistenceMode}
            disabled={isGitOps}
            onchange={(v) => (tpl.persistenceMode = v === 'persistent' ? 'persistent' : 'ephemeral')}
            options={[
              { value: 'persistent', label: 'Keep the files' },
              { value: 'ephemeral', label: 'Throw them away' }
            ]}
          />
          <Input label="Storage per person" bind:value={tpl.persistenceSize} mono disabled={isGitOps || tpl.persistenceMode === 'ephemeral'} error={bytesProblem(tpl.persistenceSize)} />
          <Input label="Folder" bind:value={tpl.mountPath} mono disabled={isGitOps || tpl.persistenceMode === 'ephemeral'} />
        </div>
        <Checkbox label="People may empty their own files" bind:checked={tpl.allowUserReset} disabled={isGitOps || tpl.persistenceMode === 'ephemeral'} />
      </section>

      <section class="crd-sec">
        <h3>Session</h3>
        <div class="crd-3">
          <Input label="Closes when idle for" bind:value={tpl.idleTimeout} mono disabled={isGitOps} error={durationProblem(tpl.idleTimeout)} />
          <Input label="Longest session" bind:value={tpl.maxDuration} mono disabled={isGitOps} error={durationProblem(tpl.maxDuration)} />
          <Input label="Network policy" optional bind:value={tpl.networkPolicyRef} mono disabled={isGitOps} />
        </div>
        <Checkbox label="Links for watching only" description="Needs an image with Selkies token mode." bind:checked={tpl.tokenMode} disabled={isGitOps} />
        <Checkbox label="A second display" bind:checked={tpl.multiMonitor} disabled={isGitOps} />
        <Checkbox label="WebRTC" description="Less delay, needs a TURN server." bind:checked={tpl.webrtcEnabled} disabled={isGitOps} />
      </section>
    {:else if kind === 'quotas'}
      <section class="crd-sec">
        <Input label="Name" placeholder="friends" bind:value={quota.name} mono disabled={isGitOps || isEditing} error={quota.name ? nameProblem(quota.name) : undefined} />
        <div class="crd-2">
          <Select
            label="Applies to"
            value={quota.scopeType}
            disabled={isGitOps}
            onchange={(v) => (quota.scopeType = v === 'Default' || v === 'User' ? v : 'Group')}
            options={[
              { value: 'Default', label: 'Everyone without their own' },
              { value: 'Group', label: 'A group' },
              { value: 'User', label: 'A person' }
            ]}
          />
          {#if quota.scopeType !== 'Default'}
            <Input label={quota.scopeType === 'User' ? 'Username' : 'Group'} bind:value={quota.subject} disabled={isGitOps} />
          {/if}
        </div>
      </section>
      <section class="crd-sec">
        <h3>Limits for each person</h3>
        <p class="crd-note">An empty field means no limit.</p>
        <div class="crd-3">
          <Input label="Open at once" placeholder="No limit" inputmode="numeric" bind:value={quota.maxConcurrentWorkspaces} disabled={isGitOps} error={countProblem(quota.maxConcurrentWorkspaces)} />
          <Input label="Apps with kept files" placeholder="No limit" inputmode="numeric" bind:value={quota.maxPersistentWorkspaces} disabled={isGitOps} error={countProblem(quota.maxPersistentWorkspaces)} />
          <Input label="GPUs" placeholder="No limit" inputmode="numeric" bind:value={quota.maxTotalGpu} disabled={isGitOps} error={countProblem(quota.maxTotalGpu)} />
          <Input label="CPU cores" placeholder="No limit" bind:value={quota.maxTotalCpu} disabled={isGitOps} error={cpuProblem(quota.maxTotalCpu)} />
          <Input label="Memory" placeholder="No limit" bind:value={quota.maxTotalMemory} disabled={isGitOps} error={bytesProblem(quota.maxTotalMemory)} />
          <Input label="Storage" placeholder="No limit" bind:value={quota.maxTotalStorage} disabled={isGitOps} error={bytesProblem(quota.maxTotalStorage)} />
        </div>
      </section>
    {:else}
      <section class="crd-sec">
        <Input label="Name" placeholder="internet-only" bind:value={netpol.name} mono disabled={isGitOps || isEditing} error={netpol.name ? nameProblem(netpol.name) : undefined} />
        <Select
          label="Sessions can reach"
          value={netpol.mode}
          disabled={isGitOps}
          onchange={(v) => (netpol.mode = v === 'CustomEgress' || v === 'Airgapped' ? v : 'InternetOnly')}
          options={[
            { value: 'InternetOnly', label: 'The internet, not the home network' },
            { value: 'CustomEgress', label: 'Only what the rules allow' },
            { value: 'Airgapped', label: 'Nothing' }
          ]}
        />
        <Checkbox label="Look up names (DNS)" bind:checked={netpol.allowDns} disabled={isGitOps} />
        <Reveal when={netpol.mode === 'CustomEgress'}>
          <Checkbox label="Also the internet" description="The rules themselves are edited as YAML." bind:checked={netpol.allowInternetInCustomMode} disabled={isGitOps} />
        </Reveal>
        <Reveal when={netpol.mode !== 'Airgapped'}>
          <Textarea label="Blocked networks" hint="One per line, like 192.168.0.0/16." bind:value={netpol.blockedCidrsText} rows={5} mono readonly={isGitOps} />
        </Reveal>
      </section>
    {/if}
    </Swap>

    <Reveal when={error}>
      <Callout tone="danger" word="Not saved">{error}</Callout>
    </Reveal>
  </div>

  {#snippet footer()}
    <Button variant="ghost" onclick={close}>{isGitOps ? 'Close' : 'Cancel'}</Button>
    {#if !isGitOps}
      <Button variant="primary" shortcut="mod+s" loading={saving} disabled={problem || (isEditing && !dirty)} onclick={handleSave}>
        {entry ? 'Save' : 'Create'}
      </Button>
    {/if}
  {/snippet}
</Drawer>

<ConfirmDialog
  open={ask !== null}
  title="Discard your changes?"
  description={ask === 'form' ? 'The form cannot take over what you changed in the YAML. Save it here first, or go on without it.' : 'What you changed is not saved yet.'}
  confirmLabel="Discard"
  cancelLabel="Keep editing"
  tone="danger"
  onclose={() => (ask = null)}
  onconfirm={discard}
/>

<style>
  .crd-drawer-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .crd-sec { display: flex; flex-direction: column; gap: var(--space-4); }
  .crd-sec + .crd-sec { padding-top: var(--space-5); box-shadow: inset 0 1px 0 var(--line); }
  .crd-sec h3 { margin: 0; font-size: 15px; line-height: 20px; font-weight: 600; }
  .crd-note { margin: calc(-1 * var(--space-3)) 0 0; font-size: 13px; line-height: 18px; color: var(--ink-muted); }
  .crd-2 { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-4) var(--space-3); }
  .crd-3 { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: var(--space-4) var(--space-3); }
  .crd-4 { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: var(--space-4) var(--space-3); }
  @media (max-width: 640px) {
    .crd-2, .crd-3 { grid-template-columns: minmax(0, 1fr); }
    .crd-4 { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  }
</style>
