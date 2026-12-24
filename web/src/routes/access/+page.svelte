<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import {
    AccessManager,
    RefreshButton,
    EmptyState,
    ErrorState,
    PageHeader,
    PageLayout,
    ResourceAccess,
    createRbacApi,
    errorMessage,
    groupOptions,
    pushToast,
    userOptions,
    type AccessGrantPayload,
    type AccessGrantRow,
    type AccessPrincipalOption,
    type AccessScopeTarget,
    type TabItem
  } from '@aelytud/kronos-ui';
  import { api } from '$lib/api/client.js';
  import { ketoApi } from '$lib/api/keto.js';
  import { canAccessTemplatePolicy } from '$lib/state/admin.js';
  import { session } from '$lib/state/session.svelte.js';
  import type {
    TemplateAccessPolicy,
    TemplateAccessTargetDto
  } from '$lib/types/keto.js';

  type AccessTab = 'groups' | 'templates';

  const canViewGroups = $derived(session.canViewAccess);
  const canViewTemplatePolicy = $derived(canAccessTemplatePolicy());
  const canManageTemplatePolicy = $derived(session.canManageAccess || session.can('templates.manage'));

  const tabItems = $derived.by<TabItem[]>(() => {
    const items: TabItem[] = [];
    if (canViewGroups) items.push({ value: 'groups', label: 'Access groups' });
    if (canViewTemplatePolicy) items.push({ value: 'templates', label: 'Template access' });
    return items;
  });

  const activeTab = $derived.by<AccessTab>(() => {
    const param = page.url.searchParams.get('tab');
    if (param === 'templates' && canViewTemplatePolicy) return 'templates';
    if (param === 'groups' && canViewGroups) return 'groups';
    return (tabItems[0]?.value as AccessTab | undefined) ?? 'groups';
  });

  function selectTab(next: string): void {
    void goto(`/access?tab=${encodeURIComponent(next)}`, {
      replaceState: true,
      keepFocus: true,
      noScroll: true
    });
  }

  let tplPolicy = $state<TemplateAccessPolicy>({ groups: [], users: [] });
  let tplTargets = $state<TemplateAccessTargetDto[]>([]);
  let principals = $state<AccessPrincipalOption[]>([]);
  let tplLoading = $state(false);
  let tplLoaded = $state(false);
  let tplError = $state<string | null>(null);

  async function loadTemplateAccess(): Promise<void> {
    if (!canViewTemplatePolicy) return;
    tplLoading = true;
    tplError = null;
    try {
      const res = await ketoApi.adminGetTemplateAccess();
      tplPolicy = res.policy;
      tplTargets = res.templates;
      tplLoaded = true;
      const dir = await createRbacApi(api).directory().catch(() => null);
      principals = dir?.available
        ? [
            ...userOptions(dir.users, 'Keto').map((o) => ({ id: o.value, label: o.label, kind: 'user' as const, hint: o.hint, email: o.person?.email })),
            ...groupOptions(dir).map((o) => ({ id: o.value, label: o.label, kind: 'group' as const, hint: o.hint }))
          ]
        : [];
    } catch (err) {
      tplError = errorMessage(err);
    } finally {
      tplLoading = false;
    }
  }

  $effect(() => {
    if (activeTab === 'templates' && canViewTemplatePolicy) {
      void loadTemplateAccess();
    }
  });

  const targetLabels = $derived(new Map(tplTargets.map((t) => [t.name, t.displayName])));

  function summarizeAccess(templates: string[], membersCount = 0): string {
    const names = templates.map((t) => targetLabels.get(t) ?? t);
    const tplText =
      names.length === 0
        ? 'No templates'
        : names.length <= 3
          ? names.join(', ')
          : `${names.slice(0, 2).join(', ')} +${names.length - 2} more`;
    return membersCount > 0
      ? `${tplText} · ${membersCount} extra member${membersCount === 1 ? '' : 's'}`
      : tplText;
  }

  const grants = $derived.by<AccessGrantRow[]>(() => [
    ...tplPolicy.groups.map((g) => ({
      id: `group:${g.name}`,
      kind: 'group' as const,
      principalId: g.name,
      label: g.name,
      description: g.description ?? undefined,
      targets: g.templates,
      members: g.members,
      summary: summarizeAccess(g.templates, g.members.length)
    })),
    ...tplPolicy.users.map((u) => ({
      id: `user:${u.username}`,
      kind: 'user' as const,
      principalId: u.username,
      label: u.username,
      targets: u.templates,
      members: [],
      summary: summarizeAccess(u.templates)
    }))
  ]);

  const scopeTargets = $derived<AccessScopeTarget[]>(
    tplTargets.map((t) => ({
      key: t.name,
      label: t.displayName,
      description: t.category
    }))
  );

  async function savePolicy(nextPolicy: TemplateAccessPolicy, toastTitle: string): Promise<void> {
    try {
      tplPolicy = await ketoApi.adminSaveTemplateAccess(nextPolicy);
      pushToast({ title: toastTitle, tone: 'success' });
    } catch (err) {
      pushToast({
        title: 'Could not save access policy',
        description: errorMessage(err),
        tone: 'danger'
      });
      throw err;
    }
  }

  async function handleSaveGrant(payload: AccessGrantPayload): Promise<void> {
    const name = payload.principalId.trim();
    if (!name) return;

    if (payload.kind === 'group') {
      const existingName = payload.id?.startsWith('group:') ? payload.id.slice('group:'.length) : null;
      if (!existingName && tplPolicy.groups.some((g) => g.name.toLowerCase() === name.toLowerCase())) {
        pushToast({ title: `Group "${name}" already exists`, tone: 'warning' });
        throw new Error(`Group "${name}" already exists`);
      }
      const nextGroup = {
        name,
        description: payload.description?.trim() || null,
        members: payload.members,
        templates: payload.targets
      };
      const nextGroups = existingName
        ? tplPolicy.groups.map((g) => (g.name === existingName ? nextGroup : g))
        : [...tplPolicy.groups, nextGroup];
      await savePolicy({ ...tplPolicy, groups: nextGroups }, 'App & desktop access saved');
      return;
    }

    const existingUser = payload.id?.startsWith('user:') ? payload.id.slice('user:'.length) : null;
    if (!existingUser && tplPolicy.users.some((u) => u.username.toLowerCase() === name.toLowerCase())) {
      pushToast({ title: `User "${name}" already exists`, tone: 'warning' });
      throw new Error(`User "${name}" already exists`);
    }
    const nextUser = { username: name, templates: payload.targets };
    const nextUsers = existingUser
      ? tplPolicy.users.map((u) => (u.username === existingUser ? nextUser : u))
      : [...tplPolicy.users, nextUser];
    await savePolicy({ ...tplPolicy, users: nextUsers }, 'App & desktop access saved');
  }

  async function handleRemoveGrant(grant: AccessGrantRow): Promise<void> {
    const nextPolicy: TemplateAccessPolicy =
      grant.kind === 'group'
        ? {
            ...tplPolicy,
            groups: tplPolicy.groups.filter((g) => g.name !== grant.principalId)
          }
        : {
            ...tplPolicy,
            users: tplPolicy.users.filter((u) => u.username !== grant.principalId)
          };
    await savePolicy(nextPolicy, `Removed access for ${grant.label}`);
  }
</script>

<PageLayout>
  {#snippet header()}
    <PageHeader
      title="Access & groups"
      description="Manage RBAC permission groups and default-deny app & desktop template access."
      tabs={tabItems.length > 0 ? tabItems : undefined}
      {activeTab}
      ontabchange={selectTab}
    >
      {#snippet actions()}
        {#if activeTab === 'templates' && canViewTemplatePolicy}
          <RefreshButton onrefresh={async () => { await loadTemplateAccess(); return !tplError; }}>Refresh</RefreshButton>
        {/if}
      {/snippet}
    </PageHeader>
  {/snippet}

  {#if tabItems.length === 0}
    <EmptyState
      title="Access restricted"
      description="Your account does not hold permissions to view RBAC groups or template access policies."
    />
  {:else if activeTab === 'groups'}
    <AccessManager {api} canManage={session.canManageAccess} />
  {:else if tplError}
    <ErrorState
      title="Could not load template access policy"
      description={tplError}
      onretry={loadTemplateAccess}
    />
  {:else}
    <ResourceAccess
      {grants}
      {principals}
      allowFreePrincipal={principals.length === 0}
      allowedKinds={['group', 'user']}
      targets={scopeTargets}
      targetsLabel="Allowed apps & desktops"
      allowMembers
      allowDescription
      canManage={canManageTemplatePolicy}
      loading={tplLoading && !tplLoaded}
      title="Apps & desktops access"
      description="Which groups and people may start which apps and desktops."
      callout="Without a rule a person sees no apps or desktops. Someone in several groups gets everything those groups allow."
      calloutWord="Default deny"
      addLabel="Add access rule"
      drawerTitle="Template access rule"
      drawerDescription="Choose a group or user and select the apps and desktops they may launch."
      principalPlaceholder="e.g. grp-friends or alice"
      emptyTitle="No template access rules configured"
      emptyDescription="Add a group or user override to allow launching workspace templates."
      onsave={handleSaveGrant}
      onremove={handleRemoveGrant}
    />
  {/if}
</PageLayout>
