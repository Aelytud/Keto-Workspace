<script lang="ts">
  /*
   * New machine, laid out like Cloudflare's "create a project": pick what it starts from,
   * set it up on one page (advanced parts folded away), then it is ready. All three places
   * are in the URL so reload and back work:
   *   /machines/new                 – pick a starting point
   *   /machines/new?start=firefox   – name, size, who can use it
   *   /machines/new?created=<name>  – done, with the way to start it
   * The YAML editor in Admin stays for everything this page does not cover.
   */
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import {
    BrandMark,
    Button,
    Callout,
    Checkbox,
    Icon,
    Input,
    Select,
    Steps,
    TagInput,
    Textarea,
    errorMessage,
    matchBrandIcon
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
    { id: 'desktop', name: 'Linux desktop', blurb: 'Debian with browsers, LibreOffice, Geany and media tools.', category: 'Desktop', image: DESKTOP_IMAGE, brand: 'debian', keepFiles: true },
    { id: 'firefox', name: 'Firefox', blurb: 'Just the browser, for sites that should not run on your own computer.', category: 'Browser', image: 'ghcr.io/linuxserver/firefox:latest', brand: 'firefox', keepFiles: false },
    { id: 'chromium', name: 'Chromium', blurb: 'The open-source Chrome, clean each time.', category: 'Browser', image: 'ghcr.io/linuxserver/chromium:latest', brand: 'chromium', keepFiles: false },
    { id: 'libreoffice', name: 'LibreOffice', blurb: 'Documents, spreadsheets and slides.', category: 'Office', image: 'ghcr.io/linuxserver/libreoffice:latest', brand: 'libreoffice', keepFiles: true },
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
  let chosen = $state<string | null>(null);
  const chosenStart = $derived(STARTS.find((s) => s.id === chosen) ?? null);
  const logoOf = (s: Start) => (s.brand ? matchBrandIcon({ name: s.brand }) : null);

  function begin(s: Start): void {
    void goto(`/machines/new?start=${encodeURIComponent(s.id)}`);
  }

  // --- 2. Set up ------------------------------------------------------------------------------
  const start = $derived(STARTS.find((s) => s.id === startParam) ?? null);

  const SIZES = {
    light: { label: 'Light · 1 core, 2 GiB', cpu: 1, mem: 2 },
    standard: { label: 'Standard · 2 cores, 4 GiB', cpu: 2, mem: 4 },
    heavy: { label: 'Heavy · 4 cores, 8 GiB', cpu: 4, mem: 8 }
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

  function num(v: string, fallback: number): number {
    const n = parseFloat(v.replace(',', '.'));
    return Number.isFinite(n) && n > 0 ? n : fallback;
  }

  async function create(ev: Event): Promise<void> {
    ev.preventDefault();
    nameTouched = true;
    if (nameProblem || imageProblem || !start) return;
    submitting = true;
    submitError = null;
    const cores = num(cpu, 2);
    const gib = num(memory, 4);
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
            persistence: { mode: keepFiles ? 'persistent' : 'ephemeral', size: `${Math.max(1, Math.round(num(diskGi, 10)))}Gi`, mountPath: '/config', allowUserReset: keepFiles },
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

{#snippet mark(s: Start, box = 40)}
  {@const logo = logoOf(s)}
  <span class="nm-mark" style:width="{box}px" style:height="{box}px" aria-hidden="true">
    {#if logo}<BrandMark icon={logo} size={Math.round(box * 0.55)} />{:else}<Icon name={s.id === 'custom' ? 'box' : 'monitor'} size={Math.round(box * 0.45)} />{/if}
  </span>
{/snippet}

<div class="u-main-col">
  <div class="u-flow">
    <a class="u-flow-back" href="/"><Icon name="arrow-left" size={14} /> Keto</a>
    <Steps numbered items={[{ label: 'Choose a start' }, { label: 'Set up' }, { label: 'Ready' }]} current={stepIndex} onselect={(i) => { if (i === 0 && phase === 'setup') void goto('/machines/new'); }} />

    {#if !canCreate}
      <section class="u-flow-card">
        <Callout tone="warning" word="No access">Adding machines needs the “templates.manage” permission. Ask an administrator for it.</Callout>
        <footer class="u-flow-foot"><a class="u-flow-link" href="/"><Icon name="chevron-left" size={14} />Back to Keto</a></footer>
      </section>
    {:else if phase === 'start'}
      <section class="u-flow-card" aria-labelledby="nm-title">
        <header class="u-flow-head">
          <h1 id="nm-title" class="u-flow-title">Add a machine</h1>
          <p class="u-flow-lede">A machine is something people can start from Keto and use in their browser. Pick what it runs; you choose name, size and who may use it next.</p>
        </header>
        <div class="nm-grid" role="group" aria-label="Start from">
          {#each STARTS as s (s.id)}
            <button type="button" aria-pressed={chosen === s.id} class="nm-opt" class:is-on={chosen === s.id} onclick={() => (chosen = s.id)} ondblclick={() => begin(s)}>
              {@render mark(s)}
              <span class="nm-opt-text"><strong>{s.name}</strong><span>{s.blurb}</span></span>
              <span class="nm-radio" aria-hidden="true"></span>
            </button>
          {/each}
        </div>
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
            <p class="u-flow-lede">Everything here can be changed later in Admin.</p>
          </header>

          <div class="nm-picked">{@render mark(start, 48)}<div><strong>{start.name}</strong><span>{start.blurb}</span></div></div>

          <section class="nm-sec">
            <Input bind:value={displayName} label="Name" placeholder="Firefox for school" oninput={() => (nameTouched = true)} error={(nameTouched && nameProblem) || undefined} />
            <p class="nm-preview">People find it as <strong>{displayName.trim() || '…'}</strong>; Kubernetes stores it as <strong class="u-mono">{slug || '…'}</strong>.</p>
            <Textarea bind:value={description} label="What it is for" rows={2} placeholder="One sentence people see before they start it" />
            {#if start.id === 'custom'}
              <Input bind:value={image} label="Container image" mono placeholder={DESKTOP_IMAGE} error={(nameTouched && imageProblem) || undefined} hint="It must serve a Selkies desktop on port 3000, like the linuxserver.io images." />
            {/if}
          </section>

          <section class="nm-sec">
            <h2>Size</h2>
            <Select value={size} label="Preset" options={[...Object.entries(SIZES).map(([value, s]) => ({ value, label: s.label })), { value: 'custom', label: 'Custom' }]} onchange={(v) => applySize(v as SizeKey)} />
            <div class="nm-2">
              <Input bind:value={cpu} label="CPU (cores)" mono inputmode="decimal" oninput={() => (size = 'custom')} />
              <Input bind:value={memory} label="Memory (GiB)" mono inputmode="decimal" oninput={() => (size = 'custom')} />
            </div>
          </section>

          <section class="nm-sec">
            <h2>Files</h2>
            <Checkbox bind:checked={keepFiles} label="Keep files between sessions" />
            <p class="nm-note">{keepFiles ? 'Each person gets their own storage; it survives when the machine stops, and they can reset it.' : 'Every start begins clean. Anything saved inside is gone when the machine stops.'}</p>
            {#if keepFiles}<div class="nm-2"><Input bind:value={diskGi} label="Storage per person (GiB)" type="number" mono /></div>{/if}
          </section>

          <section class="nm-sec">
            <h2>Who can start it</h2>
            <TagInput bind:value={groups} label="Groups" placeholder="Add an Authentik group…" hint={groups.length ? 'Only members of these groups see it.' : 'Leave empty and everyone who may start machines sees it.'} />
          </section>

          <details class="nm-more">
            <summary><Icon name="chevron-right" size={14} /> Limits and hardware <span class="u-muted">(advanced)</span></summary>
            <div class="nm-more-body">
              {#if start.id !== 'custom'}<Input bind:value={image} label="Container image" mono error={(nameTouched && imageProblem) || undefined} />{/if}
              <Checkbox bind:checked={gpu} label="Give it a GPU" description="Needs an NVIDIA node in the cluster." />
              <div class="nm-2">
                <Input bind:value={idleTimeout} label="Stops after idle for" mono hint="e.g. 30m" />
                <Input bind:value={maxDuration} label="Longest session" mono hint="e.g. 12h" />
              </div>
            </div>
          </details>

          {#if submitError}<Callout tone="danger" word="Not added">{submitError}</Callout>{/if}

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
          <p class="u-flow-lede">It shows up on the Keto start page for everyone allowed to use it. The first start can take a minute while the node pulls the image.</p>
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

<style>
  .nm-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-2); }
  .nm-opt { display: flex; align-items: center; gap: var(--space-3); min-width: 0; padding: 10px 12px; border: 0; border-radius: var(--radius-md); background: var(--bg-000); box-shadow: inset 0 0 0 1px var(--line-strong); color: var(--ink); font: inherit; text-align: left; cursor: pointer; transition: box-shadow 120ms ease, background-color 120ms ease; }
  .nm-opt:hover { background: var(--bg-200); }
  .nm-opt.is-on { box-shadow: inset 0 0 0 2px var(--ink); }
  .nm-opt:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
  .nm-opt-text { display: flex; flex-direction: column; gap: 1px; flex: 1; min-width: 0; }
  .nm-opt-text strong { font-weight: 500; }
  .nm-opt-text span { font-size: 12px; line-height: 16px; color: var(--ink-muted); }
  .nm-radio { width: 16px; height: 16px; flex: none; border-radius: 50%; box-shadow: inset 0 0 0 1px var(--line-strong); }
  .nm-opt.is-on .nm-radio { box-shadow: inset 0 0 0 5px var(--ink); }
  .nm-mark { display: grid; place-items: center; flex: none; border-radius: 10px; background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line); color: var(--ink-muted); }

  .nm-picked { display: flex; align-items: center; gap: var(--space-3); }
  .nm-picked div { display: flex; flex-direction: column; min-width: 0; }
  .nm-picked span { font-size: 13px; color: var(--ink-muted); }
  .nm-sec { display: flex; flex-direction: column; gap: var(--space-3); }
  .nm-sec h2 { margin: 0; font-size: 15px; font-weight: 600; }
  .nm-preview, .nm-note { margin: -4px 0 0; font-size: 13px; color: var(--ink-muted); }
  .nm-preview strong { font-weight: 500; color: var(--ink); }
  .nm-2 { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-3); }
  .nm-more { border-top: 1px solid var(--line); padding-top: var(--space-3); }
  .nm-more summary { display: flex; align-items: center; gap: 8px; width: fit-content; font-size: 14px; font-weight: 500; cursor: pointer; list-style: none; border-radius: var(--radius-sm); }
  .nm-more summary::-webkit-details-marker { display: none; }
  .nm-more summary:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
  .nm-more summary :global(.u-icon) { transition: transform 150ms ease; color: var(--ink-muted); }
  .nm-more[open] summary :global(.u-icon) { transform: rotate(90deg); }
  .nm-more summary span { font-weight: 400; font-size: 13px; }
  .nm-more-body { display: flex; flex-direction: column; gap: var(--space-3); padding-top: var(--space-4); }

  @media (max-width: 720px) { .nm-grid, .nm-2 { grid-template-columns: 1fr; } }
</style>
