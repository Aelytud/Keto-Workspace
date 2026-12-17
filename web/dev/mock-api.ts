/*
 * Fake Keto API for UI work without a cluster: `npm run dev:mock`. A small catalog and two
 * workspaces; start/stop move through the phases on a timer like the operator would.
 */
import { MockError, MockRouter, authRoutes, iso, mockPlugin, HOUR, MIN } from './mock-kit';

const GiB = 1024 ** 3;

function template(name: string, displayName: string, category: string, icon: string, cpu: string, mem: string, opts: { gpu?: boolean; persistent?: boolean; description: string; tags: string[] }) {
  return {
    name,
    namespace: 'keto-system',
    spec: {
      displayName,
      description: opts.description,
      category,
      icon,
      tags: opts.tags,
      sortOrder: 0,
      container: { image: name === 'keto-desktop' ? 'ghcr.io/aelytud/keto-desktop:latest' : `ghcr.io/aelytud/keto-${name}:latest`, imagePullPolicy: 'IfNotPresent', shmSize: '1Gi' },
      selkies: { port: 8080, tokenMode: true, webrtcEnabled: true, defaultCodec: 'h264', multiMonitor: false },
      persistence: { mode: opts.persistent ? 'persistent' : 'ephemeral', size: '30Gi', mountPath: '/home/user', allowUserReset: true },
      resources: { requests: { cpu: '1', memory: '2Gi' }, limits: { cpu, memory: mem }, ...(opts.gpu ? { gpu: { resourceName: 'nvidia.com/gpu', count: 1 } } : {}) },
      prepull: true,
      lifecycle: { idleTimeout: '30m', idleWarningBefore: '5m', maxDuration: '12h', startupTimeout: '10m', allowMultipleInstances: false }
    },
    availability: opts.gpu ? { status: 'Available', freeGpus: 1, totalGpus: 2 } : { status: 'Available' },
    gitops: { managed: true, manager: 'flux' }
  };
}

const templates = [
  template('keto-desktop', 'Linux Desktop', 'Desktop', 'monitor', '4', '8Gi', { persistent: true, description: 'A Debian XFCE desktop with Firefox, LibreOffice and Geany.', tags: ['xfce', 'office'] }),
  template('steam', 'Steam Gaming', 'Gaming', 'gamepad', '8', '16Gi', { gpu: true, persistent: true, description: 'Steam Big Picture on a GPU node, streamed with low latency.', tags: ['gpu', 'games'] }),
  template('browser', 'Private Browser', 'Tools', 'globe', '2', '3Gi', { description: 'A throw-away Firefox that forgets everything when it stops.', tags: ['ephemeral'] }),
  template('dev', 'Dev Box', 'Development', 'code', '6', '12Gi', { persistent: true, description: 'VS Code, Docker-in-Docker and the usual toolchains.', tags: ['code'] })
];

type Phase = 'Pending' | 'PullingImage' | 'Starting' | 'Ready' | 'Stopping' | 'Stopped' | 'Failed';
interface Ws { name: string; templateRef: string; desired: 'Running' | 'Stopped'; phase: Phase; startedAt?: string }
const workspaces: Ws[] = [
  { name: 'alex-keto-desktop', templateRef: 'keto-desktop', desired: 'Running', phase: 'Ready', startedAt: iso(42 * MIN) },
  { name: 'alex-steam', templateRef: 'steam', desired: 'Stopped', phase: 'Stopped' }
];

function dto(w: Ws) {
  const t = templates.find((x) => x.name === w.templateRef)!;
  const running = w.phase === 'Ready';
  return {
    name: w.name,
    namespace: 'keto-alex',
    spec: { templateRef: w.templateRef, owner: { uid: 'dev-alex', username: 'alex' }, desiredState: w.desired, ephemeral: t.spec.persistence.mode === 'ephemeral', pvcName: `${w.name}-home`, shares: [] },
    status: {
      phase: w.phase,
      podName: running ? `${w.name}-0` : undefined,
      nodeName: running ? 'k8s-gpu-01' : undefined,
      activeConnections: running ? 1 : 0,
      lastActivityAt: running ? iso(2 * MIN) : undefined,
      idleShutdownAt: running ? iso(-28 * MIN) : undefined,
      startedAt: w.startedAt,
      conditions: [],
      recentEvents: [{ timestamp: iso(HOUR), reason: 'Scheduled', message: 'Assigned to k8s-gpu-01' }]
    },
    template: { name: t.name, displayName: t.spec.displayName, icon: t.spec.icon, category: t.spec.category, multiMonitor: false, webrtcEnabled: true, tokenMode: true },
    streamUrl: `/stream/${w.name}/`,
    resetAllowed: true,
    idleWarningBeforeSecs: 300
  };
}

function find(id: string): Ws {
  const w = workspaces.find((x) => x.name === id);
  if (!w) throw new MockError(404, 'not_found', 'workspace not found');
  return w;
}

function move(w: Ws, steps: Phase[]): void {
  steps.forEach((p, i) => setTimeout(() => {
    w.phase = p;
    if (p === 'Ready') w.startedAt = iso();
  }, (i + 1) * 1800));
}

const r = new MockRouter();
authRoutes(r);
r.get('/api/v1/quota', () => ({
  quota: {
    effective: { policyNames: ['default'], scopeType: 'Default', limits: { maxConcurrentWorkspaces: 2, maxPersistentWorkspaces: 3, maxTotalCpu: '12', maxTotalMemory: '24Gi', maxTotalGpu: 1 } },
    usage: { concurrentWorkspaces: workspaces.filter((w) => w.phase === 'Ready').length, persistentWorkspaces: 2, totalCpuMillicores: 4000, totalMemoryBytes: 8 * GiB, totalGpu: 0, totalStorageBytes: 60 * GiB }
  }
}));
r.get('/api/v1/templates', () => templates);
r.get('/api/v1/workspaces', () => workspaces.map(dto));
r.get('/api/v1/workspaces/:id', ({ params }) => dto(find(params.id!)));
r.post('/api/v1/workspaces', ({ body }) => {
  const ref = String(body?.templateRef ?? 'browser');
  const w: Ws = { name: `alex-${ref}-${Math.random().toString(36).slice(2, 6)}`, templateRef: ref, desired: 'Running', phase: 'Pending' };
  workspaces.push(w);
  move(w, ['PullingImage', 'Starting', 'Ready']);
  return dto(w);
});
r.post('/api/v1/workspaces/:id/start', ({ params }) => {
  const w = find(params.id!);
  w.desired = 'Running';
  w.phase = 'Pending';
  move(w, ['Starting', 'Ready']);
  return dto(w);
});
r.post('/api/v1/workspaces/:id/stop', ({ params }) => {
  const w = find(params.id!);
  w.desired = 'Stopped';
  w.phase = 'Stopping';
  move(w, ['Stopped']);
  return dto(w);
});
r.post('/api/v1/workspaces/:id/extend', ({ params }) => dto(find(params.id!)));
r.post('/api/v1/workspaces/:id/reset-pvc', ({ params }) => dto(find(params.id!)));
r.delete('/api/v1/workspaces/:id', ({ params }) => {
  workspaces.splice(workspaces.indexOf(find(params.id!)), 1);
});
r.get('/api/v1/workspaces/:id/shares', () => []);
r.get('/api/v1/admin/workspaces', () => workspaces.map(dto));
r.get('/api/v1/admin/capacity', () => ({
  nodes: [
    { name: 'k8s-gpu-01', ready: true, cpuAllocatableMillicores: 16000, cpuRequestedMillicores: 6000, memoryAllocatableBytes: 64 * GiB, memoryRequestedBytes: 20 * GiB, gpuAllocatable: { 'nvidia.com/gpu': 2 }, gpuAllocated: { 'nvidia.com/gpu': 1 } }
  ],
  readyNodes: 1,
  totalCpuMillicores: 16000,
  requestedCpuMillicores: 6000,
  totalMemoryBytes: 64 * GiB,
  requestedMemoryBytes: 20 * GiB,
  gpus: [{ resourceName: 'nvidia.com/gpu', total: 2, allocated: 1, available: 1 }]
}));
r.get('/api/v1/admin/crds/:kind', () => []);

export function mockApi() {
  return mockPlugin('keto-mock', r);
}
