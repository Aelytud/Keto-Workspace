<script lang="ts">
  import { ChoiceGrid } from '@aelytud/kronos-ui';
  import type { TemplateChoice } from '../types/keto.js';

  /** What to start, e.g. which version of a game, one list per group. */
  let { choices, value, onpick }: { choices: TemplateChoice[]; value: string; onpick: (id: string) => void } = $props();

  const groups = $derived([...new Set(choices.map((c) => c.group ?? ''))]);
</script>

<div class="ch">
  {#each groups as group (group)}
    <ChoiceGrid
      label={groups.length > 1 && group ? group : 'Version'}
      columns={1}
      searchable={false}
      filterByCategory={false}
      items={choices.filter((c) => (c.group ?? '') === group).map((c) => ({ id: c.id, title: c.name, description: c.description }))}
      {value}
      onchange={onpick}
    />
  {/each}
</div>

<style>
  .ch { display: flex; flex-direction: column; gap: var(--space-4); max-height: 46vh; overflow-y: auto; }
</style>
