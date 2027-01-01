/*
 * Fake Keto API for UI work without a cluster: `npm run dev:mock`. A catalog, sessions in every
 * state, and start/stop that move through the phases on a timer like the operator would.
 * Situations for the `mock` cookie (see mock-kit): slow, fail, fail:<word>, empty, many, limit,
 * friend (may start apps, sees no admin pages), guest (came with an invitation), anon (not signed in), member (nothing at all).
 */
import { MockError, MockEvents, MockHtml, MockRouter, authRoutes, devUser, iso, mockPlugin, HOUR, MIN } from './mock-kit';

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
  } as any;
}

const templates = [
  template('keto-desktop', 'Linux Desktop', 'Desktop', 'monitor', '4', '8Gi', { persistent: true, description: 'A KDE Plasma desktop with Firefox, VS Code, LibreOffice.', tags: ['xfce', 'office'] }),
  template('steam', 'Steam Gaming', 'Gaming', 'gamepad', '8', '16Gi', { gpu: true, persistent: true, description: 'Steam Big Picture on a GPU node, streamed with low latency.', tags: ['gpu', 'games'] }),
  template('browser', 'Private Browser', 'Tools', 'globe', '2', '3Gi', { description: 'A throw-away Firefox that forgets everything when it stops.', tags: ['ephemeral'] }),
  template('dev', 'Dev Box', 'Development', 'code', '6', '12Gi', { persistent: true, description: 'VS Code, Docker-in-Docker and the usual toolchains.', tags: ['code'] }),
  template('firefox', 'Firefox', 'Browser', 'simple-icons:firefox', '2', '3Gi', { description: 'Just the browser.', tags: ['web'] }),
  template('blender', 'Blender', 'Creative', 'simple-icons:blender', '8', '16Gi', { gpu: true, persistent: true, description: '3D modelling and rendering.', tags: ['gpu', '3d'] }),
  template('onlyoffice', 'OnlyOffice', 'Office', 'simple-icons:onlyoffice', '2', '4Gi', { persistent: true, description: 'Documents, spreadsheets and slides.', tags: ['office'] }),
  template('zed', 'Zed', 'Development', 'simple-icons:zedindustries', '2', '4Gi', { persistent: true, description: 'A fast code editor.', tags: ['code'] }),
  template('long', 'A workstation with a very long name that somebody typed without thinking about lists', 'Desktop', 'monitor', '2', '4Gi', { description: 'To see where long names are cut.', tags: [] })
];
(templates[1].spec as { choices?: unknown }).choices = [
  {"id": "bfme1-2.22", "name": "Patch 2.22", "group": "The Battle for Middle-earth", "description": "Balanced for matches"},
  {"id": "bfme1-edain", "name": "Edain", "group": "The Battle for Middle-earth", "description": "Large mod with new factions and heroes"},
  {"id": "bfme1-legends-of-the-3rd-age", "name": "Legends of the 3rd Age", "group": "The Battle for Middle-earth", "description": "Version 0.5.3"},
  {"id": "bfme1-middle-earth-extended-edition", "name": "Middle Earth Extended Edition", "group": "The Battle for Middle-earth", "description": "Version 1.1.5.1"},
  {"id": "bfme1-patch-1.06", "name": "Patch 1.06", "group": "The Battle for Middle-earth", "description": "Version 1.0.0"},
  {"id": "bfme1-patch-1.06v2", "name": "Patch 1.06v2", "group": "The Battle for Middle-earth", "description": "Version 2.0.0"},
  {"id": "bfme1-patch-1.08-complete-edition", "name": "Patch 1.08 - Complete Edition", "group": "The Battle for Middle-earth", "description": "Version 1.7.1"},
  {"id": "bfme1-patch-1.09", "name": "Patch 1.09", "group": "The Battle for Middle-earth", "description": "Balanced for matches"},
  {"id": "bfme1-reimagined-campaign-evil", "name": "Reimagined Campaign Evil", "group": "The Battle for Middle-earth", "description": "Version 1.0.5"},
  {"id": "bfme1-reimagined-campaign-good", "name": "Reimagined Campaign Good", "group": "The Battle for Middle-earth", "description": "Version 1.0"},
  {"id": "bfme1-schlacht-um-beleriand", "name": "Schlacht um Beleriand", "group": "The Battle for Middle-earth", "description": "Version 1.0.0"},
  {"id": "bfme1-shadow-and-flame", "name": "Shadow and Flame", "group": "The Battle for Middle-earth", "description": "Version 2.1.0.0.0"},
  {"id": "bfme1-bfme2-style-campaign", "name": "BFME2 Style Campaign", "group": "The Battle for Middle-earth", "description": "Version 1.0.0"},
  {"id": "bfme1-battle-for-sanity", "name": "Battle for Sanity", "group": "The Battle for Middle-earth", "description": "Version 1.0.0"},
  {"id": "bfme1-bfme-mini-mod", "name": "Bfme mini mod", "group": "The Battle for Middle-earth", "description": "Version 1.0.1"},
  {"id": "bfme1-the-elven-alliance-community-edition", "name": "The Elven Alliance Community Edition", "group": "The Battle for Middle-earth", "description": "Version 1.3.0"},
  {"id": "bfme1-original", "name": "Original", "group": "The Battle for Middle-earth", "description": "Version 1.03"},
  {"id": "bfme2-patch-1.09", "name": "Patch 1.09", "group": "The Battle for Middle-earth II", "description": "Balanced for matches"},
  {"id": "bfme2-patch-1.06v4", "name": "Patch 1.06v4", "group": "The Battle for Middle-earth II", "description": "Version 4.10.7"},
  {"id": "bfme2-bfme-1.5-mod", "name": "BfME 1.5 Mod", "group": "The Battle for Middle-earth II", "description": "Version 0.93"},
  {"id": "bfme2-original", "name": "Original", "group": "The Battle for Middle-earth II", "description": "Version 1.06"},
  {"id": "rotwk-patch-2.02", "name": "Patch 2.02", "group": "The Rise of the Witch-king", "description": "Balanced for matches"},
  {"id": "rotwk-ages-of-discord", "name": "Ages of Discord", "group": "The Rise of the Witch-king", "description": "Version 1.9.4"},
  {"id": "rotwk-edain", "name": "Edain", "group": "The Rise of the Witch-king", "description": "Large mod with new factions and heroes"},
  {"id": "rotwk-edain-ladder-edition", "name": "Edain Ladder Edition", "group": "The Rise of the Witch-king", "description": "Version 1.0.7"},
  {"id": "rotwk-edain-unchained", "name": "Edain Unchained", "group": "The Rise of the Witch-king", "description": "Edain with even more content"},
  {"id": "rotwk-edain-voelker-sub-mod", "name": "Edain Völker Sub Mod", "group": "The Rise of the Witch-king", "description": "Version 1.7"},
  {"id": "rotwk-ennorath", "name": "Ennorath", "group": "The Rise of the Witch-king", "description": "New factions, close to the books"},
  {"id": "rotwk-thoa-1.3.7.1", "name": "THOA 1.3.7.1", "group": "The Rise of the Witch-king", "description": "Version 1.0.3"},
  {"id": "rotwk-thoa-1.3.7.1-gimlich-version", "name": "THOA 1.3.7.1 Gimlich version", "group": "The Rise of the Witch-king", "description": "Version 1.0.1"},
  {"id": "rotwk-thoa-1.3.7.1-balance-version", "name": "THOA 1.3.7.1 balance version", "group": "The Rise of the Witch-king", "description": "Version 1.0.2a"},
  {"id": "rotwk-arcade-edition", "name": "Arcade Edition", "group": "The Rise of the Witch-king", "description": "Version 1.0.0"},
  {"id": "rotwk-arnor-gondor-rohan", "name": "Arnor Gondor Rohan", "group": "The Rise of the Witch-king", "description": "Version 1.5.22.04.26"},
  {"id": "rotwk-botta", "name": "BOTTA", "group": "The Rise of the Witch-king", "description": "Battles of the Third Age"},
  {"id": "rotwk-battle-for-tamriel", "name": "Battle for Tamriel", "group": "The Rise of the Witch-king", "description": "The Elder Scrolls in the engine of BFME"},
  {"id": "rotwk-rj-rotwk", "name": "RJ-RotWK", "group": "The Rise of the Witch-king", "description": "Version 1.063.3"},
  {"id": "rotwk-rj-rotwk-submod", "name": "RJ-RotWK SubMod", "group": "The Rise of the Witch-king", "description": "Version 1.06.969.6"},
  {"id": "rotwk-war-of-the-ring-extended", "name": "War of the Ring Extended", "group": "The Rise of the Witch-king", "description": "Version 2.1.0"},
  {"id": "rotwk-original", "name": "Original", "group": "The Rise of the Witch-king", "description": "Version 2.01"}
];
templates[1].spec.access = { guestInvites: true };
templates[5].availability = { status: 'NodeOffline', reason: 'No matching Ready cluster node available', freeGpus: 0, totalGpus: 0 };
templates[2].availability = { status: 'Busy', reason: 'Not enough free memory on any node right now' };
templates[6].gitops = { managed: false };
templates[7].gitops = { managed: false };

type Phase = 'Pending' | 'PullingImage' | 'Starting' | 'Ready' | 'Stopping' | 'Stopped' | 'Failed';
interface Ws { name: string; templateRef: string; desired: 'Running' | 'Stopped'; phase: Phase; startedAt?: string; owner?: string; shareRole?: 'Viewer' | 'Controller'; idle?: number; message?: string; nonce?: number; choice?: string }
const workspaces: Ws[] = [
  { name: 'alex-keto-desktop', templateRef: 'keto-desktop', desired: 'Running', phase: 'Ready', startedAt: iso(42 * MIN) },
  { name: 'alex-steam', templateRef: 'steam', desired: 'Stopped', phase: 'Stopped' },
  { name: 'alex-browser', templateRef: 'browser', desired: 'Running', phase: 'PullingImage', startedAt: iso(20_000) },
  { name: 'alex-dev', templateRef: 'dev', desired: 'Running', phase: 'Failed', startedAt: iso(12 * MIN), message: 'Workspace failed to become Ready within startupTimeout (10m) (FailedScheduling: 0/3 nodes are available: 3 Insufficient memory.)' },
  { name: 'alex-onlyoffice', templateRef: 'onlyoffice', desired: 'Running', phase: 'Ready', startedAt: iso(5 * HOUR), idle: 4 * MIN },
  { name: 'sam-firefox', templateRef: 'firefox', desired: 'Running', phase: 'Ready', startedAt: iso(9 * MIN), owner: 'sam', shareRole: 'Viewer' },
  { name: 'kim-keto-desktop', templateRef: 'keto-desktop', desired: 'Running', phase: 'Stopping', owner: 'kim' },
  { name: 'kim-long', templateRef: 'long', desired: 'Running', phase: 'Pending', owner: 'kim' },
  { name: 'pat-gone', templateRef: 'removed-template', desired: 'Stopped', phase: 'Stopped', owner: 'pat' }
];
const crowd: Ws[] = Array.from({ length: 40 }, (_, i) => ({ name: `crowd-${i}`, templateRef: templates[i % templates.length].name, desired: 'Running', phase: (['Ready', 'Ready', 'Starting', 'Failed', 'Stopped'] as const)[i % 5]!, startedAt: iso(i * 17 * MIN), owner: ['sam', 'kim', 'pat', 'robin'][i % 4]! }));
const mineOnly = (w: Ws) => !w.owner || Boolean(w.shareRole);

function dto(w: Ws) {
  const t = templates.find((x) => x.name === w.templateRef);
  const running = w.phase === 'Ready';
  const owner = w.owner ?? 'alex';
  return {
    name: w.name,
    namespace: 'keto-system',
    spec: { templateRef: w.templateRef, owner: { uid: `dev-${owner}`, username: owner }, desiredState: w.desired, ephemeral: t?.spec.persistence.mode === 'ephemeral', pvcName: `${w.name}-home`, shares: [], choice: w.choice },
    status: {
      phase: w.phase,
      podName: running ? `${w.name}-0` : undefined,
      nodeName: running ? 'k8s-gpu-01' : undefined,
      activeConnections: running && !w.idle ? 1 : 0,
      lastActivityAt: running ? iso(2 * MIN) : undefined,
      idleShutdownAt: running ? iso(-(w.idle ?? 28 * MIN)) : undefined,
      startedAt: w.startedAt,
      conditions: w.phase === 'Failed' ? [{ type: 'Ready', status: 'False', reason: 'StartupTimeout', message: w.message ?? 'Back-off restarting failed container', lastTransitionTime: iso(3 * MIN) }] : [],
      recentEvents:
        w.phase === 'Stopped'
          ? []
          : [
              { timestamp: w.startedAt ?? iso(HOUR), reason: 'Scheduled', message: 'Assigned to k8s-gpu-01', eventType: 'Normal' },
              { timestamp: iso(4000), reason: 'Pulling', message: `Pulling image "${t?.spec.container.image}"`, eventType: 'Normal' },
              ...(w.phase === 'Failed' ? [{ timestamp: iso(3 * MIN), reason: 'FailedScheduling', message: '0/3 nodes are available: 3 Insufficient memory.', eventType: 'Warning' }] : [])
            ]
    },
    template: t && { name: t.name, displayName: t.spec.displayName, icon: t.spec.icon, category: t.spec.category, multiMonitor: t.name === 'keto-desktop', webrtcEnabled: true, tokenMode: t.name !== 'onlyoffice' },
    streamUrl: `/api/mock-stream/${w.name}`,
    resetAllowed: t?.spec.persistence.mode === 'persistent',
    idleWarningBeforeSecs: 300,
    ...(w.shareRole ? { shareId: 'sh-1', shareRole: w.shareRole } : {})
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
r.get('/api/v1/auth/me', ({ modes }) =>
  modes.has('guest')
    ? devUser({ subject: 'guest:inv-00000000000000000000000000000001:abc', username: 'Mia (guest)', displayName: 'Mia', email: undefined, groups: [], roles: [], permissions: ['workspaces.read', 'workspaces.launch'] })
    : modes.has('anon')
      ? (() => { throw new MockError(401, 'unauthorized', 'Sign in first.'); })()
      : modes.has('friend')
    ? devUser({ groups: ['friends'], roles: [], permissions: ['workspaces.read', 'workspaces.launch'] })
    : modes.has('member')
      ? devUser({ username: 'sam', displayName: 'Sam', groups: ['grp-keto-friends'], roles: [], permissions: [] })
      : devUser());
authRoutes(r);
let preferences = { hideControls: false, showStats: false };
r.get('/api/v1/preferences', () => preferences);
r.put('/api/v1/preferences', ({ body }) => (preferences = { ...preferences, ...body }));
r.get('/api/v1/quota', ({ modes }) => ({
  quota: {
    effective: { policyNames: ['default'], scopeType: 'Default', limits: { maxConcurrentWorkspaces: 4, maxPersistentWorkspaces: 3, maxTotalCpu: '12', maxTotalMemory: '24Gi', maxTotalGpu: 1 } },
    usage: { concurrentWorkspaces: modes.has('limit') ? 4 : 2, persistentWorkspaces: 2, totalCpuMillicores: 4000, totalMemoryBytes: 8 * GiB, totalGpu: 0, totalStorageBytes: 60 * GiB }
  }
}));
const denied = (modes: Set<string>) => {
  if (modes.has('member')) throw new MockError(403, 'forbidden', 'Missing required permission: templates.read or app/desktop access grant');
};
r.get('/api/v1/templates', ({ modes }) => (denied(modes), modes.has('empty') ? [] : templates));
r.get('/api/v1/workspaces', ({ modes }) => (denied(modes), modes.has('empty') ? [] : workspaces.filter(mineOnly).map(dto)));
r.get('/api/mock-stream/:id', () => new MockHtml(`<!doctype html><html><head></head><body style="margin:0;height:100vh;background:linear-gradient(#2b4a6b,#142434);color:#dfe8f2;font:14px sans-serif"><p style="padding:24px 64px">Pretend desktop</p><div id="status-display"></div><script>
// __link(false) breaks the pretended connection, __link(true) brings it back
window.__link=up=>{document.getElementById('status-display').className=up?'hidden':'';if(up)window.videoChunksReceived=1};setTimeout(__link,location.search.includes('stuck')?1e9:1200,true);
window.fps=60;window.stream_client={connection:location.search.includes('poor')?'poor':'good'};window.stream_stats={latest:{mbps:18.4,latency_ms:23}};
addEventListener('message',e=>{if(e.data&&e.data.type==='getStats')parent.postMessage({type:'stats',data:{clientFps:60,isAudioPipelineActive:true,isMicrophoneActive:false}},location.origin)});
</script></body></html>`));
r.get('/api/v1/workspaces/:id/events', ({ params }) => {
  const w = find(params.id!);
  return new MockEvents((send) => {
    let last = '';
    const tick = () => {
      const now = `${w.phase} ${w.desired} ${w.nonce ?? 0}`;
      if (!workspaces.includes(w)) send('deleted', { name: w.name });
      else if (now !== last) send('workspace', dto(w));
      last = now;
    };
    tick();
    const t = setInterval(tick, 300);
    return () => clearInterval(t);
  });
});
r.get('/api/v1/workspaces/:id', ({ params }) => dto(find(params.id!)));
r.post('/api/v1/workspaces', ({ body }) => {
  const ref = String(body?.templateRef ?? 'browser');
  const w: Ws = { name: `alex-${ref}-${Math.random().toString(36).slice(2, 6)}`, templateRef: ref, desired: 'Running', phase: 'Pending', choice: body?.choice as string | undefined };
  workspaces.push(w);
  move(w, ['PullingImage', 'Starting', 'Ready']);
  return dto(w);
});
r.post('/api/v1/workspaces/:id/start', ({ params, body }) => {
  const w = find(params.id!);
  w.choice = (body?.choice as string | undefined) ?? w.choice;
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
r.post('/api/v1/workspaces/:id/extend', ({ params }) => { const w = find(params.id!); w.idle = 30 * MIN; w.nonce = (w.nonce ?? 0) + 1; return dto(w); });
r.post('/api/v1/workspaces/:id/reset-pvc', ({ params }) => dto(find(params.id!)));
r.delete('/api/v1/workspaces/:id', ({ params }) => {
  workspaces.splice(workspaces.indexOf(find(params.id!)), 1);
});
let invites: any[] = [{ id: 'inv-00000000000000000000000000000001', url: '/invite/inv-00000000000000000000000000000001', templateRef: 'steam', choice: null, maxGuests: 2, createdAt: iso(HOUR), expiresAt: iso(-20 * HOUR), guests: ['Kim'] }];
r.get('/api/v1/invites', ({ modes }) => (modes.has('empty') ? [] : invites));
r.post('/api/v1/invites', ({ body }) => {
  const id = `inv-${Math.random().toString(16).slice(2).padEnd(32, '0')}`;
  const made = { id, url: `/invite/${id}`, choice: null, createdAt: iso(), guests: [], ...body };
  invites = [made, ...invites];
  return made;
});
r.delete('/api/v1/invites/:id', ({ params }) => { invites = invites.filter((i) => i.id !== params.id); });
r.get('/api/v1/invites/:id', ({ params }) => {
  const i = invites.find((x) => x.id === params.id);
  if (!i) throw new MockError(404, 'not_found', 'This invitation has ended. Ask for a new link.');
  const t = templates.find((x) => x.name === i.templateRef)!;
  return { host: 'Alex', templateRef: t.name, app: t.spec.displayName, icon: t.spec.icon, category: t.spec.category, version: t.spec.choices?.find((c: any) => c.id === i.choice)?.name ?? null, expiresAt: i.expiresAt };
});
r.post('/api/v1/invites/:id/join', () => undefined);
let shares: any[] = [{ id: 'sh-7f3a9c21', role: 'Viewer', createdBy: 'alex', createdAt: iso(HOUR), expiresAt: iso(-45 * MIN), allowedUsers: ['sam'] }];
const share = (id: string, grant: any) => ({ grant, portalUrl: `/workspace/${id}?share=${grant.id}`, streamUrl: '' });
r.get('/api/v1/workspaces/:id/shares', ({ params, modes }) => (modes.has('empty') ? [] : shares.map((g) => share(params.id!, g))));
r.get('/api/v1/workspaces/:id/shares/people', ({ modes }) => (modes.has('empty') ? [] : [{ username: 'sam', name: 'Sam' }, { username: 'kim', name: 'Kim Example' }]));
r.post('/api/v1/workspaces/:id/shares', ({ params, body }) => {
  const g = { id: `sh-${Math.random().toString(16).slice(2, 10)}`, role: body.role, createdBy: 'alex', createdAt: iso(), expiresAt: iso(-body.expiresInMinutes * MIN), allowedUsers: body.allowedUsers };
  shares = [...shares, g];
  return share(params.id!, g);
});
r.delete('/api/v1/workspaces/:id/shares/:s', ({ params }) => { shares = shares.filter((g) => g.id !== params.s); });
r.get('/api/v1/admin/workspaces', ({ modes }) => (modes.has('empty') ? [] : [...workspaces.filter((w) => !w.shareRole), ...(modes.has('many') ? crowd : [])].map(dto)));
r.post('/api/v1/admin/workspaces/:id/force-stop', ({ params }) => { const w = find(params.id!); w.phase = 'Stopping'; w.desired = 'Stopped'; move(w, ['Stopped']); return dto(w); });
const node = (name: string, ready: boolean, cpu: number, cpuUsed: number, mem: number, memUsed: number, gpu = 0, gpuUsed = 0) => ({
  name, ready, cpuAllocatableMillicores: cpu, cpuRequestedMillicores: cpuUsed, memoryAllocatableBytes: mem * GiB, memoryRequestedBytes: memUsed * GiB,
  gpuAllocatable: gpu ? { 'nvidia.com/gpu': gpu } : {}, gpuAllocated: gpu ? { 'nvidia.com/gpu': gpuUsed } : {}
});
r.get('/api/v1/admin/capacity', ({ modes }) => {
  const nodes = modes.has('empty') ? [] : [node('k8s-gpu-01', true, 16000, 6000, 64, 20, 2, 1), node('k8s-main-01', true, 8000, 7600, 32, 27), node('k8s-spare-with-a-long-name-01', false, 8000, 0, 32, 0)];
  const up = nodes.filter((n) => n.ready);
  const sum = (f: (n: (typeof nodes)[number]) => number) => up.reduce((a, n) => a + f(n), 0);
  return {
    nodes,
    readyNodes: up.length,
    totalCpuMillicores: sum((n) => n.cpuAllocatableMillicores),
    requestedCpuMillicores: sum((n) => n.cpuRequestedMillicores),
    totalMemoryBytes: sum((n) => n.memoryAllocatableBytes),
    requestedMemoryBytes: sum((n) => n.memoryRequestedBytes),
    gpus: up.length ? [{ resourceName: 'nvidia.com/gpu', total: 2, allocated: 1, available: 1 }] : []
  };
});

const entry = (kind: string, name: string, spec: any, gitops: any = { managed: false }) => {
  const object = { apiVersion: 'keto.io/v1alpha1', kind, metadata: { name, namespace: 'keto-system' }, spec };
  return { kind, name, namespace: 'keto-system', gitops, rawYaml: JSON.stringify(object, null, 2), object };
};
const FLUX = { managed: true, manager: 'flux', reason: 'Managed by Flux. Change it in the Git repository.' };
const crds: Record<string, any[]> = {
  templates: templates.map((t) => entry('WorkspaceTemplate', t.name, { ...t.spec, access: { allowedGroups: ['friends'] } }, t.gitops.managed ? FLUX : { managed: false })),
  quotas: [
    entry('WorkspaceQuota', 'default', { scope: { type: 'Default' }, limits: { maxConcurrentWorkspaces: 2, maxTotalCpu: '8', maxTotalMemory: '16Gi' } }, FLUX),
    entry('WorkspaceQuota', 'friends', { scope: { type: 'Group', subject: 'friends' }, limits: { maxTotalMemory: '24Gi' } }),
    entry('WorkspaceQuota', 'kim', { scope: { type: 'User', subject: 'kim' }, limits: { maxConcurrentWorkspaces: 6, maxPersistentWorkspaces: 4, maxTotalGpu: 0, maxTotalStorage: '200Gi' } })
  ],
  'network-policies': [
    entry('WorkspaceNetworkPolicy', 'internet-only', { mode: 'InternetOnly', allowDns: true, blockedCidrs: ['10.0.0.0/8'] }, FLUX),
    entry('WorkspaceNetworkPolicy', 'offline', { mode: 'Airgapped', allowDns: false, blockedCidrs: [] })
  ]
};
r.get('/api/v1/admin/crds/:kind', ({ params, modes }) => (modes.has('empty') ? [] : (crds[params.kind!] ?? [])));
r.post('/api/v1/admin/crds/:kind', ({ params, body }) => {
  const o = body?.object ?? {};
  const name = o.metadata?.name;
  if (!name) throw new MockError(400, 'bad_request', 'metadata.name is required');
  if (crds[params.kind!]!.some((e) => e.name === name)) throw new MockError(409, 'conflict', `'${name}' already exists`);
  const e = entry(o.kind, name, o.spec);
  crds[params.kind!]!.push(e);
  return e;
});
r.put('/api/v1/admin/crds/:kind/:name', ({ params, body }) => {
  const e = crds[params.kind!]!.find((x) => x.name === params.name);
  if (!e) throw new MockError(404, 'not_found', 'not found');
  if (body?.object) Object.assign(e, entry(e.kind, e.name, body.object.spec));
  return e;
});
r.delete('/api/v1/admin/crds/:kind/:name', ({ params }) => { crds[params.kind!] = crds[params.kind!]!.filter((x) => x.name !== params.name); });

let access: any = { groups: [{ name: 'friends', description: 'Friends and family', members: ['robin'], templates: ['keto-desktop', 'browser', 'firefox', 'onlyoffice'] }], users: [{ username: 'kim', templates: ['steam'] }] };
r.get('/api/v1/admin/template-access', ({ modes }) => ({ policy: modes.has('empty') ? { groups: [], users: [] } : access, templates: templates.map((t) => ({ name: t.name, displayName: t.spec.displayName, category: t.spec.category })), rbacGroups: ['friends'] }));
r.put('/api/v1/admin/template-access', ({ body }) => (access = body));
r.get('/api/v1/rbac/directory', () => ({ available: true, users: [{ username: 'sam', name: 'Sam' }, { username: 'kim', name: 'Kim Example' }], groups: ['friends', 'admins'] }));

export function mockApi() {
  return mockPlugin('keto-mock', r);
}
