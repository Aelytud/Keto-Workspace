<script lang="ts">
  import { ChoiceGrid, Select } from '@aelytud/kronos-ui';
  import type { TemplateChoice } from '../types/keto.js';

  /** What to start, e.g. which version of a game: first the game when there are several, then its versions. */
  let { choices, value, onpick }: { choices: TemplateChoice[]; value: string; onpick: (id: string) => void } = $props();

  const groupOf = (c: TemplateChoice | undefined) => c?.group ?? '';
  const groups = $derived([...new Set(choices.map(groupOf))]);
  const group = $derived(groupOf(choices.find((c) => c.id === value) ?? choices[0]));
  const shown = $derived(choices.filter((c) => groupOf(c) === group));

  function pickGroup(next: string): void {
    const first = choices.find((c) => groupOf(c) === next);
    if (first) onpick(first.id);
  }
</script>

<div class="ch">
  {#if groups.length > 1}
    <Select label="Game" value={group} options={groups.map((g) => ({ value: g, label: g || 'Other' }))} onchange={pickGroup} />
  {/if}
  <div class="ch-list">
    {#key group}
      <ChoiceGrid
        label="Version"
        columns={1}
        searchable={shown.length > 8}
        searchPlaceholder="Search versions"
        filterByCategory={false}
        items={shown.map((c) => ({ id: c.id, title: c.name, description: c.description }))}
        {value}
        onchange={onpick}
      />
    {/key}
  </div>
</div>

<style>
  .ch { display: flex; flex-direction: column; gap: var(--space-4); }
  .ch-list { max-height: 40vh; overflow-y: auto; }
</style>
