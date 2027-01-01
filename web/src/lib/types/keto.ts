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
  effective: ResolvedQuota | null;
  usage: QuotaUsage;
}

/** `GET /api/v1/quota`. The user itself comes from the Kronos session (`/api/v1/auth/me`). */
export interface QuotaResponse {
  quota: QuotaSummary;
}

export type PersistenceMode = 'ephemeral' | 'persistent';

export interface GpuSpec {
  resourceName: string;
  count: number;
}

/** What a person chose for themselves, on every device. */
export interface Preferences {
  /** The button of a session stays away until the pointer is at the edge. */
  hideControls: boolean;
  showStats: boolean;
}

export interface TemplateChoice {
  id: string;
  name: string;
  group?: string;
  description?: string;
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
    imagePullSecrets?: string[];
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
  /** Picked from before the start, e.g. the version of a game. */
  choices?: TemplateChoice[];
  lifecycle: {
    idleTimeout: string;
    idleWarningBefore: string;
    maxDuration: string;
    startupTimeout: string;
    allowMultipleInstances: boolean;
  };
  networkPolicyRef?: string;
  access?: { guestInvites?: boolean };
}

export type TemplateAvailabilityStatus = 'Available' | 'Busy' | 'NodeOffline';

export interface TemplateAvailability {
  status: TemplateAvailabilityStatus;
  reason?: string;
  freeGpus?: number;
  totalGpus?: number;
}

export type GitOpsManager = 'flux' | 'argoCd';

export interface GitOpsInfo {
  managed: boolean;
  manager?: GitOpsManager;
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
    /** What was picked from the template's choices for this start. */
    choice?: string;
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
  shareId?: string;
  shareRole?: ShareRole;
}

export interface ShareDto {
  grant: ShareGrant;
  portalUrl: string;
  streamUrl: string;
}

/** A link that lets people without an account play. */
export interface InviteDto {
  id: string;
  url: string;
  templateRef: string;
  choice: string | null;
  maxGuests: number;
  createdAt: string;
  expiresAt: string;
  /** Who of them has it open now. */
  guests: string[];
}

/** What somebody who opens an invitation link gets to know. */
export interface InvitationDto {
  host: string;
  templateRef: string;
  app: string;
  icon: string | null;
  category: string;
  version: string | null;
  expiresAt: string;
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

export interface TemplateAccessGroup {
  name: string;
  description?: string | null;
  members: string[];
  templates: string[];
}

export interface UserTemplateAccess {
  username: string;
  templates: string[];
}

export interface TemplateAccessPolicy {
  groups: TemplateAccessGroup[];
  users: UserTemplateAccess[];
}

export interface TemplateAccessTargetDto {
  name: string;
  displayName: string;
  category: string;
}

export interface TemplateAccessResponse {
  policy: TemplateAccessPolicy;
  templates: TemplateAccessTargetDto[];
  rbacGroups: string[];
}
