<script lang="ts">
  /*
   * New machine, laid out like Cloudflare's "create a project": pick what it starts from,
   * set it up on one page (advanced parts folded away), then it is ready. All three places
   * are in the URL so reload and back work:
   *   /machines/new                 – pick a starting point
   *   /machines/new?start=firefox   – name, size, who can use it
   *   /machines/new?created=<name>  – done, with the way to start it
   * The YAML editor in Templates stays for everything this page does not cover.
   */
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import {
    BrandMark,
    Button,
    Callout,
    Checkbox,
    ChoiceGrid,
    Icon,
    Input,
    SectionDisclosure,
    Select,
    Steps,
    TagInput,
    Textarea,
    errorMessage,
    matchBrandIcon,
    type ChoiceItem,
    type RailIconName, Reveal, reveal, PageGround 
  } from '@aelytud/kronos-ui';
  import { DESKTOP_IMAGE, desktopContainer, ketoApi } from '$lib/api/keto.js';
  import { session } from '$lib/state/session.svelte.js';

  interface Start {
    id: string;
    name: string;
    blurb: string;
    category: string;
    image: string;
    /** Brand to match for the logo; none for the generic starts. */
    brand?: string;
    keepFiles: boolean;
  }

  // linuxserver.io images that stream a desktop through Selkies, the way Keto expects.
  const STARTS: Start[] = [
    { id: 'desktop', name: 'Linux desktop', blurb: 'KDE Plasma on Arch with browser, mail, VS Code and office.', category: 'Desktop', image: DESKTOP_IMAGE, brand: 'archlinux', keepFiles: true },
    { id: 'firefox', name: 'Firefox', blurb: 'Just the browser, for sites that should not run on your own computer.', category: 'Browser', image: 'ghcr.io/linuxserver/firefox:latest', brand: 'firefox', keepFiles: false },
    { id: 'helium', name: 'Helium', blurb: 'A lean Chromium browser without Google.', category: 'Browser', image: 'ghcr.io/linuxserver/helium:latest', brand: 'helium', keepFiles: false },
    { id: 'thunderbird', name: 'Thunderbird', blurb: 'Mail, calendar and contacts.', category: 'Office', image: 'ghcr.io/linuxserver/thunderbird:latest', brand: 'thunderbird', keepFiles: true },
    { id: 'onlyoffice', name: 'OnlyOffice', blurb: 'Documents, spreadsheets and slides.', category: 'Office', image: 'ghcr.io/linuxserver/onlyoffice:latest', brand: 'onlyoffice', keepFiles: true },
    { id: 'krita', name: 'Krita', blurb: 'Drawing and painting.', category: 'Creative', image: 'ghcr.io/linuxserver/krita:latest', brand: 'krita', keepFiles: true },
    { id: 'gimp', name: 'GIMP', blurb: 'Photo and image editing.', category: 'Creative', image: 'ghcr.io/linuxserver/gimp:latest', brand: 'gimp', keepFiles: true },
    { id: 'blender', name: 'Blender', blurb: '3D modelling and rendering. Wants a GPU.', category: 'Creative', image: 'ghcr.io/linuxserver/blender:latest', brand: 'blender', keepFiles: true },
    { id: 'custom', name: 'Your own image', blurb: 'Any container image that serves a desktop on port 3000.', category: 'Desktop', image: '', keepFiles: false }
  ];

  const startParam = $derived(page.url.searchParams.get('start'));
  const createdParam = $derived(page.url.searchParams.get('created'));
  const phase = $derived(createdParam ? 'done' : startParam ? 'setup' : 'start');
  const stepIndex = $derived(phase === 'done' ? 2 : phase === 'setup' ? 1 : 0);
  const canCreate = $derived(session.isAdmin || session.can('templates.manage'));

  // --- 1. Start -------------------------------------------------------------------------------
  let chosen = $state('');
  const chosenStart = $derived(STARTS.find((s) => s.id === chosen) ?? null);
  const logoOf = (s: Start) => (s.brand ? matchBrandIcon({ name: s.brand }) : null);

  function startIcon(s: Start): RailIconName {
    const k = `${s.category} ${s.id}`.toLowerCase();
    if (k.includes('browser')) return 'globe';
    if (k.includes('office')) return 'file-text';
    if (k.includes('creative')) return 'image';
    if (s.id === 'custom') return 'box';
    return 'monitor';
  }

  const startChoices = $derived<ChoiceItem[]>(
    STARTS.map((s) => ({
      id: s.id,
      title: s.name,
      description: s.blurb,
      category: s.category,
      icon: startIcon(s),
      brand: logoOf(s),
      badge: s.keepFiles ? 'Keeps files' : undefined
    }))
  );

  function begin(s: Start): void {
    void goto(`/machines/new?start=${encodeURIComponent(s.id)}`);
  }

  // --- 2. Set up ------------------------------------------------------------------------------
  const start = $derived(STARTS.find((s) => s.id === startParam) ?? null);

  const SIZES = {
    light: { label: 'Light: 1 core, 2 GiB', cpu: 1, mem: 2 },
    standard: { label: 'Standard: 2 cores, 4 GiB', cpu: 2, mem: 4 },
    heavy: { label: 'Heavy: 4 cores, 8 GiB', cpu: 4, mem: 8 }
  } as const;
  type SizeKey = keyof typeof SIZES | 'custom';

  let displayName = $state('');
  let nameTouched = $state(false);
  let description = $state('');
  let image = $state('');
  let size = $state<SizeKey>('standard');
  let cpu = $state('2');
  let memory = $state('4');
  let keepFiles = $state(true);
  let diskGi = $state('10');
  let groups = $state<string[]>([]);
  let gpu = $state(false);
  let idleTimeout = $state('30m');
  let maxDuration = $state('12h');
  let advancedOpen = $state(false);
  let submitting = $state(false);
  let submitError = $state<string | null>(null);

  let filledFor = '';
  $effect(() => {
    if (!start || filledFor === start.id) return;
    filledFor = start.id;
    displayName = start.id === 'custom' ? '' : start.name;
    description = start.id === 'custom' ? '' : start.blurb;
    image = start.image;
    keepFiles = start.keepFiles;
    applySize(start.id === 'blender' ? 'heavy' : 'standard');
    gpu = start.id === 'blender';
  });

  function applySize(next: SizeKey): void {
    size = next;
    if (next === 'custom') return;
    cpu = String(SIZES[next].cpu);
    memory = String(SIZES[next].mem);
  }

  /** "Firefox for school" → "firefox-for-school", the name Kubernetes stores it under. */
  const slug = $derived(
    displayName
      .toLowerCase()
      .normalize('NFKD')
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 50)
  );
  const nameProblem = $derived(!displayName.trim() ? 'Give the machine a name people will recognise.' : !slug ? 'Use at least one letter or digit.' : null);
  const imageProblem = $derived(!image.trim() ? 'Enter the container image to run.' : /\s/.test(image.trim()) ? 'An image reference has no spaces.' : null);

  const num = (v: unknown): number => Number(String(v ?? '').trim().replace(',', '.'));
  const cpuProblem = $derived(num(cpu) >= 0.1 ? undefined : 'At least 0.1 cores.');
  const memoryProblem = $derived(num(memory) >= 0.25 ? undefined : 'At least 0.25 GiB.');
  const diskProblem = $derived(!keepFiles || num(diskGi) >= 1 ? undefined : 'At least 1 GiB.');

  const IDLE = [['15m', '15 minutes'], ['30m', '30 minutes'], ['1h', '1 hour'], ['4h', '4 hours'], ['12h', '12 hours']];
  const LONGEST = [['4h', '4 hours'], ['12h', '12 hours'], ['24h', '1 day'], ['168h', '1 week']];
  const choices = (list: string[][]) => list.map(([value, label]) => ({ value: value!, label: label! }));
  const wordOf = (list: string[][], v: string) => list.find(([value]) => value === v)?.[1] ?? v;

  async function create(ev: Event): Promise<void> {
    ev.preventDefault();
    nameTouched = true;
    if (submitting || !start) return;
    if (nameProblem || imageProblem || cpuProblem || memoryProblem || diskProblem) {
      submitError = 'Check the marked fields above.';
      if (imageProblem) advancedOpen = true;
      return;
    }
    submitting = true;
    submitError = null;
    const cores = num(cpu);
    const gib = num(memory);
    const limitCpuM = Math.max(1, Math.round(cores * 1000));
    const reqCpuM = Math.min(limitCpuM, 500);
    const limitMemMi = Math.max(1, Math.round(gib * 1024));
    const reqMemMi = Math.min(limitMemMi, 1024);
    try {
      await ketoApi.adminCreateCrd('templates', {
        object: {
          apiVersion: 'keto.io/v1alpha1',
          kind: 'WorkspaceTemplate',
          metadata: { name: slug, namespace: 'keto-system' },
          spec: {
            displayName: displayName.trim(),
            ...(description.trim() ? { description: description.trim() } : {}),
            category: start.category,
            tags: [],
            prepull: false,
            container: image.trim() === DESKTOP_IMAGE ? await desktopContainer() : { image: image.trim(), shmSize: '1Gi' },
            selkies: { port: 3000, tokenMode: false, webrtcEnabled: false, multiMonitor: true },
            persistence: { mode: keepFiles ? 'persistent' : 'ephemeral', size: `${Math.max(1, Math.round(num(diskGi) || 10))}Gi`, mountPath: '/config', allowUserReset: keepFiles },
            resources: {
              requests: { cpu: `${reqCpuM}m`, memory: `${reqMemMi}Mi` },
              limits: { cpu: `${limitCpuM}m`, memory: `${limitMemMi}Mi` },
              ...(gpu ? { gpu: { resourceName: 'nvidia.com/gpu', count: 1 } } : {})
            },
            lifecycle: { idleTimeout: idleTimeout.trim() || '30m', maxDuration: maxDuration.trim() || '12h' },
            access: { allowedGroups: groups }
          }
        }
      });
      await goto(`/machines/new?created=${encodeURIComponent(slug)}&label=${encodeURIComponent(displayName.trim())}`, { replaceState: true });
    } catch (err) {
      submitError = errorMessage(err);
    } finally {
      submitting = false;
    }
  }

  const createdLabel = $derived(page.url.searchParams.get('label') ?? createdParam ?? '');
</script>

{#snippet mark(s: Start)}
  {@const logo = logoOf(s)}
  <span class="nm-mark" aria-hidden="true">
    {#if logo}<BrandMark icon={logo} size={26} />{:else}<Icon name={s.id === 'custom' ? 'box' : 'monitor'} size={22} />{/if}
  </span>
{/snippet}

<PageGround variant="contours" calm>
<div class="u-main-col">
  <div class="u-flow">
    <a class="u-flow-back" href="/"><Icon name="arrow-left" size={14} /> Keto</a>
    <Steps numbered items={[{ label: 'Choose a start' }, { label: 'Set up' }, { label: 'Ready' }]} current={stepIndex} onselect={(i) => { if (i === 0 && phase === 'setup') void goto('/machines/new'); }} />

    {#if !canCreate}
      <section class="u-flow-card">
        <Callout tone="warning" word="No access">Only people who manage templates can add machines. Ask an administrator.</Callout>
        <footer class="u-flow-foot"><a class="u-flow-link" href="/"><Icon name="chevron-left" size={14} />Back to Keto</a></footer>
      </section>
    {:else if phase === 'start'}
      <section class="u-flow-card" aria-labelledby="nm-title">
        <header class="u-flow-head">
          <h1 id="nm-title" class="u-flow-title">Add a machine</h1>
          <p class="u-flow-lede">Pick what it runs. Name, size and who may use it come next.</p>
        </header>
        <ChoiceGrid items={startChoices} bind:value={chosen} columns={2} />
        <footer class="u-flow-foot">
          <a class="u-flow-link" href="/">Cancel</a>
          <span class="u-flow-foot-spacer"></span>
          <Button variant="primary" disabled={!chosenStart} onclick={() => chosenStart && begin(chosenStart)}>{chosenStart ? `Set up ${chosenStart.name}` : 'Choose a start'}</Button>
        </footer>
      </section>
    {:else if phase === 'setup'}
      {#if !start}
        <section class="u-flow-card">
          <Callout tone="danger" word="Missing">There is no start called “{startParam}”.</Callout>
          <footer class="u-flow-foot"><a class="u-flow-link" href="/machines/new"><Icon name="chevron-left" size={14} />Choose a start</a></footer>
        </section>
      {:else}
        <form class="u-flow-card" onsubmit={create} novalidate aria-labelledby="nm-title">
          <header class="u-flow-head">
            <h1 id="nm-title" class="u-flow-title">Set up the machine</h1>
            <p class="u-flow-lede">Everything here can be changed later in Templates.</p>
          </header>

          <div class="nm-picked">{@render mark(start)}<div><strong>{start.name}</strong><span>{start.blurb}</span></div></div>

          <section class="nm-sec">
            <Input bind:value={displayName} label="Name" placeholder="Firefox for school" oninput={() => (nameTouched = true)} error={(nameTouched && nameProblem) || undefined} />
            <p class="nm-preview">{#if displayName.trim() && slug}People find it as <strong>{displayName.trim()}</strong>. Its ID is <strong class="u-mono">{slug}</strong>.{:else}People find it under this name.{/if}</p>
            <Textarea bind:value={description} label="What it is for" rows={2} placeholder="One sentence people see before they start it" />
            {#if start.id === 'custom'}
              <Input bind:value={image} label="Container image" mono placeholder={DESKTOP_IMAGE} error={(nameTouched && imageProblem) || undefined} hint="It must serve a Selkies desktop on port 3000, like the linuxserver.io images." />
            {/if}
          </section>

          <section class="nm-sec">
            <h2>Size</h2>
            <Select value={size} label="Preset" options={[...Object.entries(SIZES).map(([value, s]) => ({ value, label: s.label })), { value: 'custom', label: 'Custom' }]} onchange={(v) => applySize(v as SizeKey)} />
            <div class="nm-2">
              <Input bind:value={cpu} label="CPU (cores)" mono inputmode="decimal" oninput={() => (size = 'custom')} error={cpuProblem} />
              <Input bind:value={memory} label="Memory (GiB)" mono inputmode="decimal" oninput={() => (size = 'custom')} error={memoryProblem} />
            </div>
          </section>

          <section class="nm-sec">
            <h2>Files</h2>
            <Checkbox bind:checked={keepFiles} label="Keep files between sessions" />
            <p class="nm-note">{keepFiles ? 'Each person gets their own storage; it survives when the machine stops, and they can reset it.' : 'Every start begins clean. Anything saved inside is gone when the machine stops.'}</p>
            {#if keepFiles}<div class="nm-2" transition:reveal><Input bind:value={diskGi} label="Storage per person (GiB)" inputmode="numeric" mono error={diskProblem} /></div>{/if}
          </section>

          <section class="nm-sec">
            <h2>Who can start it</h2>
            <TagInput bind:value={groups} label="Groups" placeholder="Add a group" hint={groups.length ? 'Only members of these groups see it.' : 'Leave empty and everyone who may start machines sees it.'} />
          </section>

          <SectionDisclosure
            title="Limits and hardware"
            description="Image, graphics card and when a session ends."
            summary={[gpu ? 'With GPU' : 'No GPU', `at most ${wordOf(LONGEST, maxDuration)}`]}
            bind:open={advancedOpen}
          >
            <div class="nm-more-body">
              {#if start.id !== 'custom'}<Input bind:value={image} label="Container image" mono error={(nameTouched && imageProblem) || undefined} />{/if}
              <Checkbox bind:checked={gpu} label="Give it a GPU" description="Needs a node with an NVIDIA card." />
              <div class="nm-2">
                <Select value={idleTimeout} label="Closes when nobody is connected for" options={choices(IDLE)} onchange={(v) => (idleTimeout = v)} />
                <Select value={maxDuration} label="Longest session" options={choices(LONGEST)} onchange={(v) => (maxDuration = v)} />
              </div>
            </div>
          </SectionDisclosure>

          <Reveal when={submitError}><Callout tone="danger" word="Not added">{submitError}</Callout></Reveal>

          <footer class="u-flow-foot">
            <a class="u-flow-link" href="/machines/new"><Icon name="chevron-left" size={14} />Choose another start</a>
            <span class="u-flow-foot-spacer"></span>
            <Button type="submit" variant="primary" loading={submitting}>Add machine</Button>
          </footer>
        </form>
      {/if}
    {:else}
      <section class="u-flow-card" aria-live="polite">
        <header class="u-flow-head">
          <h1 class="u-flow-title">{createdLabel} is ready</h1>
          <p class="u-flow-lede">Everyone allowed to use it finds it on the start page. The first start takes a minute longer, because the image is downloaded.</p>
        </header>
        <footer class="u-flow-foot">
          <a class="u-flow-link" href="/machines/new"><Icon name="plus" size={14} />Add another</a>
          <span class="u-flow-foot-spacer"></span>
          <Button variant="primary" href={`/?q=${encodeURIComponent(createdLabel)}`}>Open on the start page</Button>
        </footer>
      </section>
    {/if}
  </div>
</div>
</PageGround>

<style>
  .nm-mark { display: grid; place-items: center; flex: none; width: 48px; height: 48px; border-radius: 10px; background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line); color: var(--ink-muted); }
  .nm-picked { display: flex; align-items: center; gap: var(--space-3); }
  .nm-picked div { display: flex; flex-direction: column; min-width: 0; }
  .nm-picked span { font-size: 13px; color: var(--ink-muted); }
  .nm-sec { display: flex; flex-direction: column; gap: var(--space-3); }
  .nm-sec h2 { margin: 0; font-size: 15px; font-weight: 600; }
  .nm-preview, .nm-note { margin: calc(var(--space-1) * -1) 0 0; font-size: 13px; color: var(--ink-muted); }
  .nm-preview strong { font-weight: 500; color: var(--ink); }
  .nm-2 { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-3); }
  .nm-more-body { display: flex; flex-direction: column; gap: var(--space-3); }

  @media (max-width: 720px) { .nm-2 { grid-template-columns: 1fr; } }
</style>
