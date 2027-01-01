<script lang="ts">
  import {
    Button,
    Callout,
    Combobox,
    ConfirmDialog,
    CopyValue,
    DatePicker,
    Dialog,
    EmptyState,
    Reveal,
    Section,
    Select,
    Skeleton,
    TimePicker,
    errorMessage,
    pushToast
  } from '@aelytud/kronos-ui';
  import { ketoApi } from '../api/keto.js';
  import { clockTime } from '../workspace.js';
  import type { CatalogTemplateDto, InviteDto } from '../types/keto.js';

  interface Props {
    open?: boolean;
    template: CatalogTemplateDto;
    /** The version marked in the list behind the dialog. */
    choice?: string;
  }

  let { open = $bindable(false), template, choice }: Props = $props();

  const HOUR = 3_600_000;
  const MAX_DAYS = 90;
  const ENDS = [
    { value: '3', label: 'In 3 hours' },
    { value: '24', label: 'In 1 day' },
    { value: '168', label: 'In 1 week' },
    { value: '720', label: 'In 30 days' },
    { value: 'own', label: 'Pick a date and time' }
  ];
  const ANY = '';

  let invites = $state<InviteDto[]>([]);
  let loading = $state(false);
  let loaded = $state(false);
  let creating = $state(false);
  let error = $state<string | null>(null);
  let removeTarget = $state<InviteDto | null>(null);
  let removing = $state(false);

  let ends = $state('24');
  let day = $state<Date | null>(null);
  let time = $state('20:00');
  let guests = $state('1');
  let version = $state(ANY);

  const zone = new Intl.DateTimeFormat('en', { timeZoneName: 'short' }).formatToParts(new Date()).find((p) => p.type === 'timeZoneName')?.value ?? '';
  const choices = $derived(template.spec.choices ?? []);
  const versions = $derived([
    { value: ANY, label: 'Everyone picks for themselves' },
    ...choices.map((c) => ({ value: c.id, label: c.name, hint: c.group }))
  ]);
  const mine = $derived(invites.filter((i) => i.templateRef === template.name));

  function versionName(id: string | null): string {
    const c = choices.find((x) => x.id === id);
    return c ? [c.group, c.name].filter(Boolean).join(', ') : '';
  }

  function endDate(): Date | null {
    if (ends !== 'own') return new Date(Date.now() + Number(ends) * HOUR);
    if (!day) return null;
    const [h, m] = time.split(':').map(Number);
    return new Date(day.getFullYear(), day.getMonth(), day.getDate(), h, m);
  }

  const fullUrl = (url: string) => (url.startsWith('/') ? `${window.location.origin}${url}` : url);

  async function load(): Promise<void> {
    loading = true;
    try {
      invites = await ketoApi.listInvites();
      loaded = true;
    } catch (err) {
      error = errorMessage(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    if (!open) return;
    error = null;
    version = choice ?? ANY;
    void load();
  });

  async function create(): Promise<void> {
    error = null;
    const until = endDate();
    if (!until) return void (error = 'Pick the day the link ends.');
    if (until.getTime() <= Date.now()) return void (error = 'This time has passed already.');
    creating = true;
    try {
      const made = await ketoApi.createInvite({
        templateRef: template.name,
        choice: version || undefined,
        maxGuests: Number(guests),
        expiresAt: until.toISOString()
      });
      invites = [made, ...invites];
      loaded = true;
      const copied = await navigator.clipboard.writeText(fullUrl(made.url)).then(() => true, () => false);
      pushToast({ title: copied ? 'Link copied' : 'Link created', description: copied ? 'Send it to your friends.' : 'Copy it from the list below.', tone: 'success' });
    } catch (err) {
      error = errorMessage(err);
    } finally {
      creating = false;
    }
  }

  async function remove(): Promise<void> {
    if (!removeTarget) return;
    const { id } = removeTarget;
    removing = true;
    try {
      await ketoApi.deleteInvite(id);
      invites = invites.filter((i) => i.id !== id);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      removing = false;
      removeTarget = null;
    }
  }
</script>

<Dialog bind:open title="Invite friends to {template.spec.displayName}" description="Whoever opens the link types a name and plays. They need no account and see nothing else of Keto." maxWidth="560px">
  <div class="inv-form">
    <div class="inv-two">
      <Select label="The link ends" value={ends} onchange={(v) => (ends = v)} options={ENDS} />
      <Select
        label="Guests at the same time"
        value={guests}
        onchange={(v) => (guests = v)}
        options={Array.from({ length: 7 }, (_, i) => ({ value: String(i + 1), label: String(i + 1) }))}
      />
    </div>
    <Reveal when={ends === 'own'}>
      <div class="inv-two">
        <DatePicker label="Day" bind:value={day} min={new Date()} max={new Date(Date.now() + (MAX_DAYS - 1) * 24 * HOUR)} />
        <TimePicker label="Time" bind:value={time} {zone} />
      </div>
    </Reveal>
    {#if choices.length > 1}
      <Combobox label="Version" options={versions} bind:value={version} hint="To play together, everyone needs the same version." />
    {/if}
    <Reveal when={error}><Callout tone="danger" word="Did not work">{error}</Callout></Reveal>
    <div><Button variant="primary" loading={creating} icon="link" onclick={create}>Create link</Button></div>
  </div>

  <Section title="Open invitations">
    {#if loading && !loaded}
      <Skeleton lines={2} />
    {:else if !loaded}
      <p class="inv-none">The invitations could not be loaded. <button type="button" class="u-link-btn" onclick={() => void load()}>Try again</button></p>
    {:else if !mine.length}
      <EmptyState title="Nobody invited" description="Links you create are listed here until they end." />
    {:else}
      <ul class="inv-list">
        {#each mine as item (item.id)}
          <li>
            <div class="inv-what">
              <strong>{item.guests.length ? `${item.guests.join(', ')} playing` : 'Nobody playing'}</strong>
              <span>
                {item.maxGuests === 1 ? '1 guest' : `up to ${item.maxGuests} guests`}, until {clockTime(item.expiresAt)}{versionName(item.choice) ? `, ${versionName(item.choice)}` : ''}
              </span>
            </div>
            <Button size="sm" variant="ghost" onclick={() => (removeTarget = item)}>Remove</Button>
            <div class="inv-link"><CopyValue value={fullUrl(item.url)} mono /></div>
          </li>
        {/each}
      </ul>
    {/if}
  </Section>

  {#snippet footer()}
    <Button variant="ghost" onclick={() => (open = false)}>Close</Button>
  {/snippet}
</Dialog>

<ConfirmDialog
  open={removeTarget !== null}
  title="Remove this invitation?"
  description={removeTarget?.guests.length ? `The game closes at once for ${removeTarget.guests.join(', ')}.` : 'The link stops working.'}
  confirmLabel="Remove invitation"
  tone="danger"
  loading={removing}
  onclose={() => (removeTarget = null)}
  onconfirm={remove}
/>

<style>
  .inv-form { display: flex; flex-direction: column; gap: var(--space-4); margin-bottom: var(--space-6); }
  .inv-two { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-3); }
  .inv-none { margin: 0; font-size: 14px; color: var(--ink-muted); }
  .inv-list { list-style: none; margin: 0; padding: 0; }
  .inv-list li { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: var(--space-2) var(--space-3); padding: var(--space-3) 0; }
  .inv-list li + li { box-shadow: inset 0 1px 0 var(--line); }
  .inv-what { display: flex; flex-direction: column; min-width: 0; font-size: 14px; line-height: 20px; }
  .inv-what strong { font-weight: 500; overflow-wrap: anywhere; }
  .inv-what span { font-size: 13px; color: var(--ink-muted); }
  .inv-link { grid-column: 1 / -1; min-width: 0; }
  @media (max-width: 520px) { .inv-two { grid-template-columns: 1fr; } }
</style>
