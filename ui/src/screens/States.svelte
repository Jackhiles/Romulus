<script lang="ts">
  // A game's save states: on this device, on RomM and in Romulus' backups, by slot. A puts
  // the focused one into its slot (the one there is backed up first); the player then
  // loads that slot in the emulator.
  import { onDestroy } from 'svelte'
  import Confirm from '../components/Confirm.svelte'
  import Footer from '../components/Footer.svelte'
  import Header from '../components/Header.svelte'
  import VirtualList from '../components/VirtualList.svelte'
  import { assetUrl, saveStates, type StateVersion } from '../lib/api'
  import { size } from '../lib/format'
  import { onAction, type Action } from '../lib/input'
  import { here } from '../lib/look.svelte'
  import { device } from '../lib/play.svelte'
  import { toast } from '../lib/toast.svelte'

  let { romId, title }: { romId: number; title: string } = $props()

  let versions = $state.raw<StateVersion[] | null>(null)
  let offline = $state(false)
  let index = $state(0)
  let rows = $state(1)
  let confirming = $state(false)
  let busy = $state(false)
  let shot = $state<string | null>(null)

  async function load() {
    try {
      const r = await saveStates.list(romId)
      versions = r.versions
      offline = r.offline
      index = Math.min(index, Math.max(r.versions.length - 1, 0))
    } catch (e) {
      toast(String(e), 'error', 6000)
      versions = []
    }
  }
  load()

  const v = $derived(versions?.[index])
  const when = (x: StateVersion) =>
    x.at ? new Date(x.at * 1000).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' }) : 'Unknown time'
  const where = (x: StateVersion) =>
    x.source.kind === 'device' ? (x.synced ? `In the slot now · on RomM too` : 'In the slot now') : x.source.kind === 'romm' ? 'On RomM' : 'Backup, replaced at this time'

  $effect(() => {
    const path = v?.screenshot ?? null
    shot = null
    if (!path) return
    let stale = false
    assetUrl(path, () => !stale)
      .then((u) => {
        if (!stale) shot = u
      })
      .catch(() => {})
    return () => {
      stale = true
    }
  })

  function choose() {
    if (!v || busy) return
    if (v.source.kind === 'device') toast(`This one is in the slot already. Start the game and load ${v.slot}.`)
    else confirming = true
  }

  async function use() {
    confirming = false
    const x = v
    if (!x || busy) return
    busy = true
    try {
      await saveStates.use(romId, x)
      toast(`Ready. Start the game and load ${x.slot} in the emulator.`, 'info', 6000)
      device.revision++
      index = 0
      await load()
    } catch (e) {
      toast(String(e), 'error', 7000)
    } finally {
      busy = false
    }
  }

  const off = onAction(({ action }) => {
    const n = versions?.length ?? 0
    const go = (d: number) => (index = Math.min(Math.max(index + d, 0), Math.max(n - 1, 0)))
    switch (action) {
      case 'up':
      case 'down':
        go(action === 'down' ? 1 : -1)
        return true
      case 'lb':
      case 'rb':
        go(action === 'rb' ? rows : -rows)
        return true
      case 'a':
        choose()
        return true
    }
    return false
  })
  onDestroy(off)

  const hints = $derived<[Action, string][]>(v && v.source.kind !== 'device' ? [['a', 'Use this one'], ['b', 'Back']] : [['b', 'Back']])
</script>

<Header title="Save states" subtitle={offline ? `${title} · RomM can't be reached, so only this ${here()}'s are shown` : title} />
<main>
  {#if versions && versions.length === 0}
    <p class="empty">No save states yet. Make one in the emulator while you play.</p>
  {:else if versions}
    <div class="list">
      <VirtualList items={versions} bind:index bind:rows rowHeight={64} onactivate={choose}>
        {#snippet row(x: StateVersion, _i: number, focused: boolean)}
          <div class="row" class:focused>
            <span class="slot">{x.slot}</span>
            <span class="what"><span class="when">{when(x)}</span><span class="where">{where(x)}</span></span>
          </div>
        {/snippet}
      </VirtualList>
    </div>
    {#if v}
      <div class="panel">
        <div class="shot">{#if shot}<img src={shot} alt="" />{:else}<span>No picture</span>{/if}</div>
        <div class="when">{v.slot} · {when(v)}</div>
        <div class="where">{where(v)} · {size(v.size_bytes)}</div>
        {#if v.source.kind !== 'device'}
          <button tabindex="-1" disabled={busy} onclick={choose}>Use this one</button>
        {/if}
      </div>
    {/if}
  {/if}
</main>
<Footer {hints} />
{#if confirming && v}
  <Confirm
    title="Use this save state?"
    message={`${v.slot} goes back to ${when(v)}. The state it has now is backed up first, so you can switch back.`}
    confirm="Use it"
    onconfirm={use}
    oncancel={() => (confirming = false)}
  />
{/if}

<style>
  main {
    flex: 1;
    min-height: 0;
    display: flex;
    gap: 32px;
    padding: 0 36px;
  }
  .empty {
    margin: auto;
    color: var(--muted);
    font-size: 18px;
  }
  .list {
    flex: 1;
    min-width: 0;
    max-width: 640px;
  }
  .row {
    height: 58px;
    display: flex;
    align-items: center;
    gap: 18px;
    padding: 0 16px;
    border-radius: 8px;
    color: var(--text-2);
  }
  .row.focused {
    background: var(--accent);
    color: #fff;
  }
  .slot {
    flex: none;
    width: 92px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .what {
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .when {
    font-weight: 600;
  }
  .where {
    font-size: 14px;
    opacity: 0.75;
  }
  .panel {
    flex: 1;
    min-width: 0;
    max-width: 460px;
    padding-top: 30px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .shot {
    aspect-ratio: 4 / 3;
    border-radius: 12px;
    overflow: hidden;
    display: flex;
    align-items: center;
    justify-content: center;
    background: rgb(var(--tint) / 0.05);
    color: var(--muted);
  }
  .shot img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  button {
    align-self: flex-start;
    margin-top: 8px;
    padding: 9px 18px;
    border: 0;
    border-radius: 8px;
    background: var(--accent);
    color: #fff;
    font-weight: 600;
    cursor: pointer;
  }
</style>
