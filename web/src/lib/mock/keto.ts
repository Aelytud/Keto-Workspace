/**
 * TEMPORARY mock backend for local UI work (see DataSourceBanner): a workspace catalog,
 * running sessions that boot through the real phases, shares, quota, cluster capacity and
 * admin CRDs. State lives in memory until reload.
 */
import { mockError, mockUtil, type MockHandler } from '@aelytud/kronos-ui';
import type {
  CatalogTemplateDto,
  ClusterCapacity,
  CrdEntryDto,
  QuotaSummary,
  ShareDto,
  WorkspaceDto,
  WorkspacePhase,
  WorkspaceTemplateSpec
} from '../types/keto.js';

const GiB = 1024 ** 3;

function tpl(name: string, displayName: string, category: string, icon: string, description: string, tags: string[], opts: { cpu?: string; mem?: string; gpu?: number; persistent?: boolean; order?: number; busy?: boolean; offline?: boolean } = {}): CatalogTemplateDto {
  const spec: WorkspaceTemplateSpec = {
    displayName,
    description,
    category,
    icon,
    tags,
    sortOrder: opts.order ?? 50,
    container: { image: `ghcr.io/keto/${name}:latest`, imagePullPolicy: 'IfNotPresent', shmSize: '2Gi' },
    selkies: { port: 8080, tokenMode: true, webrtcEnabled: true, defaultCodec: 'h264', multiMonitor: category === 'Desktop' },
    persistence: { mode: opts.persistent ? 'persistent' : 'ephemeral', storageClassName: 'longhorn', size: opts.persistent ? '20Gi' : '0', mountPath: '/home/kasm-user', allowUserReset: Boolean(opts.persistent) },
    resources: {
      requests: { cpu: '500m', memory: '1Gi' },
      limits: { cpu: opts.cpu ?? '2', memory: opts.mem ?? '4Gi' },
      gpu: opts.gpu ? { resourceName: 'nvidia.com/gpu', count: opts.gpu } : undefined
    },
    prepull: true,
    lifecycle: { idleTimeout: '1h', idleWarningBefore: '5m', maxDuration: '8h', startupTimeout: '5m', allowMultipleInstances: false }
  };
  return {
    name,
    namespace: 'keto',
    spec,
    availability: opts.offline ? { status: 'NodeOffline', reason: 'gpu-node-02 is NotReady' } : opts.busy ? { status: 'Busy', reason: 'All GPUs are in use', freeGpus: 0, totalGpus: 2 } : opts.gpu ? { status: 'Available', freeGpus: 1, totalGpus: 2 } : { status: 'Available' },
    gitops: { managed: name === 'steam' || name === 'blender', manager: 'flux', reason: 'Managed by Flux kustomization keto-catalog' }
  };
}

const templates: CatalogTemplateDto[] = [
  tpl('firefox', 'Firefox', 'Browser', 'globe', 'A clean, isolated browser. Nothing is kept after the session.', ['browser', 'privacy'], { order: 1 }),
  tpl('chromium', 'Chromium', 'Browser', 'globe', 'Chromium with DevTools, for testing sites in isolation.', ['browser', 'web dev'], { order: 2 }),
  tpl('tor-browser', 'Tor Browser', 'Browser', 'globe', 'Browse through the Tor network from a disposable container.', ['browser', 'privacy', 'tor'], { order: 3 }),
  tpl('ubuntu-desktop', 'Ubuntu Desktop', 'Desktop', 'monitor', 'Full XFCE desktop with your home folder kept between sessions.', ['desktop', 'linux'], { cpu: '4', mem: '8Gi', persistent: true, order: 10 }),
  tpl('kali', 'Kali Linux', 'Desktop', 'monitor', 'Security toolkit desktop for lab work.', ['desktop', 'security'], { cpu: '4', mem: '8Gi', order: 11 }),
  tpl('vscode', 'VS Code', 'Development', 'code', 'VS Code with Git, Node, Rust and Python. Projects persist.', ['ide', 'code'], { cpu: '4', mem: '8Gi', persistent: true, order: 20 }),
  tpl('jupyter', 'JupyterLab (CUDA)', 'Development', 'code', 'Notebooks with PyTorch and one GPU.', ['python', 'ml', 'gpu'], { cpu: '8', mem: '32Gi', gpu: 1, persistent: true, order: 21 }),
  tpl('terminal', 'Terminal', 'Development', 'terminal', 'A plain shell with common CLI tools.', ['shell', 'cli'], { cpu: '1', mem: '2Gi', order: 22 }),
  tpl('blender', 'Blender', 'Creative', 'box', 'Blender 4 with GPU rendering.', ['3d', 'gpu'], { cpu: '8', mem: '16Gi', gpu: 1, busy: true, order: 30 }),
  tpl('gimp', 'GIMP', 'Creative', 'box', 'Image editing.', ['image', 'photo'], { order: 31 }),
  tpl('libreoffice', 'LibreOffice', 'Office', 'monitor', 'Writer, Calc and Impress.', ['office', 'documents'], { order: 40 }),
  tpl('steam', 'Steam', 'Gaming', 'gamepad', 'Steam with GPU passthrough for game streaming.', ['games', 'gpu'], { cpu: '8', mem: '16Gi', gpu: 1, offline: true, order: 50 })
];

function streamUrl(_name: string, title: string): string {
  return `/mock-stream.html?title=${encodeURIComponent(title)}`;
}

const PHASES: WorkspacePhase[] = ['Pending', 'PullingImage', 'Starting', 'Ready'];

function makeWs(name: string, t: CatalogTemplateDto, phase: WorkspacePhase, startedAgoMs: number, owner = 'elia'): WorkspaceDto {
  const started = Date.now() - startedAgoMs;
  return {
    name,
    namespace: 'keto-users',
    spec: { templateRef: t.name, owner: { uid: 'u-' + owner, username: owner }, desiredState: phase === 'Stopped' ? 'Stopped' : 'Running', ephemeral: t.spec.persistence.mode === 'ephemeral', pvcName: t.spec.persistence.mode === 'persistent' ? `${name}-home` : undefined, shares: [] },
    status: {
      phase,
      podName: `${name}-0`,
      nodeName: t.spec.resources.gpu ? 'gpu-node-01' : 'k3s-node-02',
      activeConnections: phase === 'Ready' ? 1 : 0,
      lastActivityAt: new Date(Date.now() - 4 * 60_000).toISOString(),
      idleShutdownAt: phase === 'Ready' ? new Date(Date.now() + 52 * 60_000).toISOString() : undefined,
      startedAt: new Date(started).toISOString(),
      conditions: [],
      recentEvents: [
        { timestamp: new Date(started).toISOString(), reason: 'Scheduled', message: `Assigned to ${t.spec.resources.gpu ? 'gpu-node-01' : 'k3s-node-02'}` },
        { timestamp: new Date(started + 2000).toISOString(), reason: 'Pulled', message: `Image ${t.spec.container.image} already present` },
        { timestamp: new Date(started + 5000).toISOString(), reason: 'Started', message: 'Selkies stream is up' }
      ]
    },
    template: { name: t.name, displayName: t.spec.displayName, icon: t.spec.icon, category: t.spec.category, multiMonitor: t.spec.selkies.multiMonitor, webrtcEnabled: true, tokenMode: true },
    streamUrl: streamUrl(name, t.spec.displayName),
    resetAllowed: t.spec.persistence.allowUserReset,
    idleWarningBeforeSecs: 300
  };
}

const byName = (n: string) => templates.find((t) => t.name === n)!;
let workspaces: WorkspaceDto[] = [
  makeWs('elia-vscode-7f2k', byName('vscode'), 'Ready', 2 * 3_600_000 + 14 * 60_000),
  makeWs('elia-firefox-q9x1', byName('firefox'), 'Ready', 25 * 60_000),
  makeWs('elia-ubuntu-desktop-3m8z', byName('ubuntu-desktop'), 'Stopped', 26 * 3_600_000)
];
const others: WorkspaceDto[] = [
  makeWs('mara-jupyter-a81c', byName('jupyter'), 'Ready', 5 * 3_600_000, 'mara'),
  makeWs('jonas-kali-z0p4', byName('kali'), 'Failed', 40 * 60_000, 'jonas')
];
others[1]!.status.recentEvents.push({ timestamp: new Date().toISOString(), reason: 'BackOff', message: 'Back-off restarting failed container', eventType: 'Warning' });

const shares: Record<string, ShareDto[]> = {};

function ws(id: string): WorkspaceDto {
  return workspaces.find((w) => w.name === id) ?? others.find((w) => w.name === id) ?? mockError(404, `Workspace ${id} not found`);
}

function quota(): QuotaSummary {
  const live = workspaces.filter((w) => w.spec.desiredState === 'Running');
  const cpu = live.reduce((s, w) => s + parseInt(byName(w.spec.templateRef).spec.resources.limits.cpu) * 1000, 0);
  const mem = live.reduce((s, w) => s + parseInt(byName(w.spec.templateRef).spec.resources.limits.memory) * GiB, 0);
  return {
    effective: { policyNames: ['default-users'], scopeType: 'Group', limits: { maxConcurrentWorkspaces: 3, maxPersistentWorkspaces: 2, maxTotalCpu: '12', maxTotalMemory: '24Gi', maxTotalGpu: 1, maxTotalStorage: '100Gi' } },
    usage: { concurrentWorkspaces: live.length, persistentWorkspaces: workspaces.filter((w) => !w.spec.ephemeral).length, totalCpuMillicores: cpu, totalMemoryBytes: mem, totalGpu: live.filter((w) => byName(w.spec.templateRef).spec.resources.gpu).length, totalStorageBytes: 40 * GiB }
  };
}

function boot(w: WorkspaceDto): void {
  w.spec.desiredState = 'Running';
  w.status.startedAt = new Date().toISOString();
  w.status.recentEvents = [];
  PHASES.forEach((phase, i) =>
    setTimeout(() => {
      if (w.spec.desiredState !== 'Running') return;
      w.status.phase = phase;
      w.status.recentEvents = [...w.status.recentEvents, { timestamp: new Date().toISOString(), reason: phase === 'PullingImage' ? 'Pulling' : phase, message: phase === 'Pending' ? 'Waiting for a node' : phase === 'PullingImage' ? `Pulling ${byName(w.spec.templateRef).spec.container.image}` : phase === 'Starting' ? 'Container started, waiting for the stream' : 'Stream ready' }];
      if (phase === 'Ready') {
        w.status.activeConnections = 1;
        w.status.idleShutdownAt = new Date(Date.now() + 60 * 60_000).toISOString();
      }
    }, i * 1600)
  );
}

function crd(kind: string, name: string, yaml: string, managed = false): CrdEntryDto {
  return { kind, name, namespace: 'keto', gitops: managed ? { managed: true, manager: 'flux', reason: 'Managed by Flux' } : { managed: false }, rawYaml: yaml, object: { metadata: { name } } };
}

const crds: Record<string, CrdEntryDto[]> = {
  templates: templates.map((t) => crd('WorkspaceTemplate', t.name, `apiVersion: keto.dev/v1alpha1\nkind: WorkspaceTemplate\nmetadata:\n  name: ${t.name}\n  namespace: keto\nspec:\n  displayName: ${t.spec.displayName}\n  category: ${t.spec.category}\n  container:\n    image: ${t.spec.container.image}\n  resources:\n    limits:\n      cpu: "${t.spec.resources.limits.cpu}"\n      memory: ${t.spec.resources.limits.memory}\n`, t.gitops.managed)),
  quotas: [crd('WorkspaceQuota', 'default-users', 'apiVersion: keto.dev/v1alpha1\nkind: WorkspaceQuota\nmetadata:\n  name: default-users\nspec:\n  scope:\n    type: Group\n    name: grp-keto-users\n  limits:\n    maxConcurrentWorkspaces: 3\n    maxTotalCpu: "12"\n    maxTotalMemory: 24Gi\n')],
  'network-policies': [crd('WorkspaceNetworkPolicy', 'internet-only', 'apiVersion: keto.dev/v1alpha1\nkind: WorkspaceNetworkPolicy\nmetadata:\n  name: internet-only\nspec:\n  egress:\n    allowInternet: true\n    denyClusterCidrs: true\n')]
};

const capacity = (): ClusterCapacity => ({
  readyNodes: 3,
  totalCpuMillicores: 48_000,
  requestedCpuMillicores: 21_500,
  totalMemoryBytes: 192 * GiB,
  requestedMemoryBytes: 88 * GiB,
  gpus: [{ resourceName: 'nvidia.com/gpu', total: 2, allocated: 1, available: 1 }],
  nodes: [
    { name: 'k3s-node-01', ready: true, cpuAllocatableMillicores: 16_000, cpuRequestedMillicores: 9_200, memoryAllocatableBytes: 64 * GiB, memoryRequestedBytes: 31 * GiB, gpuAllocatable: {}, gpuAllocated: {} },
    { name: 'k3s-node-02', ready: true, cpuAllocatableMillicores: 16_000, cpuRequestedMillicores: 6_300, memoryAllocatableBytes: 64 * GiB, memoryRequestedBytes: 22 * GiB, gpuAllocatable: {}, gpuAllocated: {} },
    { name: 'gpu-node-01', ready: true, cpuAllocatableMillicores: 16_000, cpuRequestedMillicores: 6_000, memoryAllocatableBytes: 64 * GiB, memoryRequestedBytes: 35 * GiB, gpuAllocatable: { 'nvidia.com/gpu': 2 }, gpuAllocated: { 'nvidia.com/gpu': 1 } }
  ]
});

export const ketoMock: Record<string, MockHandler> = {
  'GET /quota': () => ({ quota: quota() }),
  'GET /templates': () => templates,
  'GET /workspaces': () => workspaces,
  'POST /workspaces': ({ body }) => {
    const ref = (body as { templateRef: string }).templateRef;
    const t = templates.find((x) => x.name === ref) ?? mockError(404, `Template ${ref} not found`);
    if (t.availability.status === 'NodeOffline') mockError(409, `${t.spec.displayName} cannot start: ${t.availability.reason}`);
    const q = quota();
    if (q.usage.concurrentWorkspaces >= (q.effective?.limits.maxConcurrentWorkspaces ?? 99)) mockError(429, 'You already run the maximum of 3 workspaces. Stop one first.');
    const existing = workspaces.find((w) => w.spec.templateRef === ref && !w.spec.ephemeral);
    if (existing) {
      boot(existing);
      return existing;
    }
    const w = makeWs(`elia-${ref}-${mockUtil.id().slice(0, 4)}`, t, 'Pending', 0);
    w.status.idleShutdownAt = undefined;
    workspaces = [w, ...workspaces];
    boot(w);
    return w;
  },
  'GET /workspaces/:id': ({ params }) => ws(params.id!),
  'POST /workspaces/:id/stop': ({ params }) => {
    const w = ws(params.id!);
    w.spec.desiredState = 'Stopped';
    w.status.phase = 'Stopping';
    w.status.activeConnections = 0;
    setTimeout(() => {
      w.status.phase = 'Stopped';
      w.status.idleShutdownAt = undefined;
      if (w.spec.ephemeral) workspaces = workspaces.filter((x) => x !== w);
    }, 1800);
    return w;
  },
  'POST /workspaces/:id/extend': ({ params }) => {
    const w = ws(params.id!);
    w.status.idleShutdownAt = new Date(Date.now() + 60 * 60_000).toISOString();
    return w;
  },
  'POST /workspaces/:id/reset-pvc': ({ params }) => ws(params.id!),
  'DELETE /workspaces/:id': ({ params }) => {
    workspaces = workspaces.filter((w) => w.name !== params.id);
  },
  'GET /workspaces/:id/shares': ({ params }) => shares[params.id!] ?? [],
  'POST /workspaces/:id/shares': ({ params, body }) => {
    const b = body as { role: 'Viewer' | 'Controller'; expiresInMinutes: number; allowedUsers: string[] };
    const id = mockUtil.id('sh-');
    const dto: ShareDto = {
      grant: { id, role: b.role, createdBy: 'elia', createdAt: new Date().toISOString(), expiresAt: new Date(Date.now() + b.expiresInMinutes * 60_000).toISOString(), allowedUsers: b.allowedUsers },
      portalUrl: `${location.origin}/workspace/${params.id}?share=${id}`,
      streamUrl: ws(params.id!).streamUrl
    };
    (shares[params.id!] ??= []).push(dto);
    return dto;
  },
  'DELETE /workspaces/:id/shares/:share': ({ params }) => {
    shares[params.id!] = (shares[params.id!] ?? []).filter((s) => s.grant.id !== params.share);
  },
  'GET /admin/workspaces': () => [...workspaces, ...others],
  'POST /admin/workspaces/:id/force-stop': ({ params }) => {
    const w = ws(params.id!);
    w.spec.desiredState = 'Stopped';
    w.status.phase = 'Stopped';
    return w;
  },
  'GET /admin/capacity': () => capacity(),
  'GET /admin/crds/:kind': ({ params }) => crds[params.kind!] ?? [],
  'POST /admin/crds/:kind': ({ params, body }) => {
    const yaml = (body as { yaml?: string }).yaml ?? '';
    const name = /name:\s*(\S+)/.exec(yaml)?.[1] ?? mockError(422, 'metadata.name is required');
    const e = crd(params.kind!, name, yaml);
    (crds[params.kind!] ??= []).push(e);
    return e;
  },
  'PUT /admin/crds/:kind/:name': ({ params, body }) => {
    const e = (crds[params.kind!] ?? []).find((x) => x.name === params.name) ?? mockError(404, 'Not found');
    if (e.gitops.managed) mockError(409, `${e.name} is managed by Flux; change it in Git.`);
    e.rawYaml = (body as { yaml?: string }).yaml ?? e.rawYaml;
    return e;
  },
  'DELETE /admin/crds/:kind/:name': ({ params }) => {
    crds[params.kind!] = (crds[params.kind!] ?? []).filter((x) => x.name !== params.name);
  }
};
