export type AuthMode = 'trusted-proxy' | 'oidc' | 'dev';

export interface Principal {
  uid: string;
  username: string;
  email?: string;
  groups: string[];
  isAdmin: boolean;
}

export interface QuotaLimits {
  maxConcurrentWorkspaces?: number;
  maxPersistentWorkspaces?: number;
  maxTotalCpu?: string;
  maxTotalMemory?: string;
  maxTotalGpu?: number;
  maxTotalStorage?: string;
}

export interface ResolvedQuota {
  policyNames: string[];
  scopeType: 'Default' | 'Group' | 'User';
  limits: QuotaLimits;
}

export interface QuotaUsage {
  concurrentWorkspaces: number;
  persistentWorkspaces: number;
  totalCpuMillicores: number;
  totalMemoryBytes: number;
  totalGpu: number;
  totalStorageBytes: number;
}

export interface QuotaSummary {
  effective?: ResolvedQuota;
  usage: QuotaUsage;
}

export interface MeResponse {
  principal: Principal;
  authMode: AuthMode;
  quota: QuotaSummary;
}

export type PersistenceMode = 'ephemeral' | 'persistent';

export interface GpuSpec {
  resourceName: string;
  count: number;
}

export interface WorkspaceTemplateSpec {
  displayName: string;
  description?: string;
  category: string;
  icon?: string;
  tags: string[];
  sortOrder: number;
  container: {
    image: string;
    imagePullPolicy: string;
    shmSize: string;
  };
  selkies: {
    port: number;
    tokenMode: boolean;
    webrtcEnabled: boolean;
    defaultCodec: string;
    multiMonitor: boolean;
  };
  persistence: {
    mode: PersistenceMode;
    storageClassName?: string;
    size: string;
    mountPath: string;
    allowUserReset: boolean;
  };
  resources: {
    requests: { cpu: string; memory: string };
    limits: { cpu: string; memory: string };
    gpu?: GpuSpec;
  };
  prepull: boolean;
  lifecycle: {
    idleTimeout: string;
    idleWarningBefore: string;
    maxDuration: string;
    startupTimeout: string;
    allowMultipleInstances: boolean;
  };
  networkPolicyRef?: string;
}

export type TemplateAvailabilityStatus = 'Available' | 'Busy' | 'NodeOffline';

export interface TemplateAvailability {
  status: TemplateAvailabilityStatus;
  reason?: string;
  freeGpus?: number;
  totalGpus?: number;
}

export interface GitOpsInfo {
  managed: boolean;
  manager?: 'flux' | 'argocd';
  reason?: string;
}

export interface CatalogTemplateDto {
  name: string;
  namespace: string;
  spec: WorkspaceTemplateSpec;
  availability: TemplateAvailability;
  gitops: GitOpsInfo;
}

export type DesiredState = 'Running' | 'Stopped';
export type WorkspacePhase =
  | 'Pending'
  | 'PullingImage'
  | 'Starting'
  | 'Ready'
  | 'Stopping'
  | 'Stopped'
  | 'Failed';

export type ShareRole = 'Viewer' | 'Controller';

export interface ShareGrant {
  id: string;
  role: ShareRole;
  createdBy: string;
  createdAt?: string;
  expiresAt: string;
  allowedUsers: string[];
}

export interface WorkspaceEvent {
  timestamp: string;
  reason: string;
  message: string;
  eventType?: string;
}

export interface WorkspaceCondition {
  type: string;
  status: string;
  reason?: string;
  message?: string;
  lastTransitionTime?: string;
}

export interface WorkspaceDto {
  name: string;
  namespace: string;
  spec: {
    templateRef: string;
    owner: { uid: string; username: string };
    desiredState: DesiredState;
    ephemeral: boolean;
    pvcName?: string;
    shares: ShareGrant[];
  };
  status: {
    phase: WorkspacePhase;
    podName?: string;
    serviceName?: string;
    nodeName?: string;
    activeConnections: number;
    lastActivityAt?: string;
    idleShutdownAt?: string;
    startedAt?: string;
    conditions: WorkspaceCondition[];
    recentEvents: WorkspaceEvent[];
  };
  template?: {
    name: string;
    displayName: string;
    icon?: string;
    category: string;
    multiMonitor: boolean;
    webrtcEnabled: boolean;
    tokenMode: boolean;
  };
  streamUrl: string;
  resetAllowed: boolean;
  idleWarningBeforeSecs: number;
  shareRole?: ShareRole;
}

export interface ShareDto {
  grant: ShareGrant;
  portalUrl: string;
  streamUrl: string;
}

export interface GpuSummary {
  resourceName: string;
  total: number;
  allocated: number;
  available: number;
}

export interface NodeCapacity {
  name: string;
  ready: boolean;
  cpuAllocatableMillicores: number;
  cpuRequestedMillicores: number;
  memoryAllocatableBytes: number;
  memoryRequestedBytes: number;
  gpuAllocatable: Record<string, number>;
  gpuAllocated: Record<string, number>;
}

export interface ClusterCapacity {
  nodes: NodeCapacity[];
  readyNodes: number;
  totalCpuMillicores: number;
  requestedCpuMillicores: number;
  totalMemoryBytes: number;
  requestedMemoryBytes: number;
  gpus: GpuSummary[];
}

export type CrdKindParam = 'templates' | 'quotas' | 'network-policies';

export interface CrdEntryDto {
  kind: string;
  name: string;
  namespace: string;
  gitops: GitOpsInfo;
  rawYaml: string;
  object: Record<string, unknown>;
}
