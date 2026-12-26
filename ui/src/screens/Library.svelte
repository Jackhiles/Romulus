<script lang="ts">
  // The "Library" interface: home and games in one screen. This part picks the system to
  // show (the one last shown, else the first); LibraryView draws it.
  import LibraryView from '../components/LibraryView.svelte'
  import { music, type Platform } from '../lib/api'
  import { lastSystems, systemsWithCollections } from '../lib/collections'
  import { library } from '../lib/library.svelte'
  import type { Screen } from '../lib/nav.svelte'
  import { device } from '../lib/play.svelte'

  let { entry = $bindable() }: { entry: Screen } = $props()

  let systems = $state.raw<Platform[]>(lastSystems(0)?.list ?? [])
  $effect(() => {
    void library.revision
    void device.revision
    let stale = false
    systemsWithCollections(0).then((s) => {
      if (!stale) systems = s.list
    })
    return () => {
      stale = true
    }
  })

  const home = $derived(entry.name === 'platforms')
  const g = $derived(entry.name === 'games' ? entry : entry.name === 'platforms' ? entry.open : undefined)
  $effect(() => {
    const p = systems[0]
    if (entry.name === 'platforms' && !entry.open && p)
      entry.open = { name: 'games', platformId: p.id, platformName: p.name, platformSlug: p.slug, rail: true }
  })

  music.stop().catch(() => {})
</script>

{#if g}
  <LibraryView {g} {systems} {home} />
{:else}
  <div class="empty">
    {#if library.refreshing}{library.progress || 'Loading your library…'}{:else}No games yet. Add some in RomM; they show up here by themselves.{/if}
  </div>
{/if}

<style>
  .empty {
    margin: auto;
    padding: 40px;
    font-size: 20px;
    color: var(--muted);
  }
</style>
