<script lang="ts">
  import {
    Callout,
    PageHeader,
    Section,
    ThemePicker,
    getKronosTheme,
    pushToast
  } from '@aelytud/kronos-ui';

  const active = $derived(getKronosTheme());
</script>

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'Preferences' }, { label: 'Appearance' }]}
    title="Appearance"
    description="Select a Kronos theme shared across Keto, Autoland, Halcyon, and Homemanager."
  />

  <div class="u-main-body">
    <Section title="Theme" aside="Active: {active}">
      <ThemePicker
        onchange={(id) =>
          pushToast({
            title: `Theme switched to ${id}`,
            tone: 'success'
          })}
      />
    </Section>

    <Callout tone="info" word="Cross-app sync">
      Selected themes are stored in <b>aelytud_theme</b> so all Aelytud applications follow your preference automatically.
    </Callout>
  </div>
</div>
