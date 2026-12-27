<script lang="ts">
  // Every save RomM has for a game, also ones in slots Romulus doesn't sync (uploaded in
  // the browser, or by another app). A makes the focused one this device's save; the one
  // that is here is backed up first, and the next sync shares the choice.
  import { onDestroy } from 'svelte'
  import Confirm from '../components/Confirm.svelte'
  import Footer from '../components/Footer.svelte'
  import Header from '../components/Header.svelte'
  import VirtualList from '../components/VirtualList.svelte'
  import { rommSaves, type RommSave } from '../lib/api'
  import { size } from '../lib/format'
  import { onAction, type Action } from '../lib/input'
  import { here } from '../lib/look.svelte'
  import { device } from '../lib/play.svelte'
  import { slotName } from '../lib/saveStatus'
  import { toast } from '../lib/toast.svelte'

  let { romId, title }: { romId: number; title: string } = $props()

  let saves = $state.raw<RommSave[] | null>(null)
  let error = $state('')
  let index = $state(0)
  let rows = $state(1)
  let confirming = $state(false)
  let busy = $state(false)

  async function load() {
    try {
      saves = await rommSaves.list(romId)
      index = Math.min(index, Math.max(saves.length - 1, 0))
    } catch (e) {
      error = String(e)
      saves = []
    }
  }
  load()

  const s = $derived(saves?.[index])
  const when = (x: RommSave) =>
    x.at ? new Date(x.at * 1000).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' }) : 'Unknown time'
  const what = (x: RommSave) =>
    [x.current ? `Same as on this ${here()}` : x.problem ? `Can't be used: ${x.problem}` : '', x.emulator ?? '', size(x.size_bytes)].filter(Boolean).join(' · ')

  function choose() {
    if (!s || busy) return
    if (s.current) toast(`This ${here()} has this save already.`)
    else if (s.problem) toast(`This save can't be used: ${s.problem}.`, 'error')
    else confirming = true
  }

  async function use() {
    confirming = false
    const x = s
    if (!x || busy) return
    busy = true
    try {
      await rommSaves.use(romId, x.id)
      toast('Done. The game uses this save now.', 'info', 5000)
      device.revision++
      await load()
    } catch (e) {
      toast(String(e), 'error', 7000)
    } finally {
      busy = false
    }
  }

  const off = onAction(({ action }) => {
    const last = Math.max((saves?.length ?? 0) - 1, 0)
    const go = (d: number) => (index = Math.min(Math.max(index + d, 0), last))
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

  const hints = $derived<[Action, string][]>(s && !s.current && !s.problem ? [['a', 'Use this one'], ['b', 'Back']] : [['b', 'Back']])
</script>

<Header title="Saves on RomM" subtitle={title} />
<main>
  {#if saves && saves.length === 0}
    <p class="empty">{error || 'RomM has no saves for this game yet.'}</p>
  {:else if saves}
    <VirtualList items={saves} bind:index bind:rows rowHeight={68} onactivate={choose}>
      {#snippet row(x: RommSave, _i: number, focused: boolean)}
        <div class="row" class:focused class:off={!!x.problem}>
          <span class="slot">{slotName(x.slot)}</span>
          <span class="what"><span class="when">{when(x)}</span><span class="where">{what(x)}</span></span>
          {#if x.current}<span class="now">✓ In use</span>{/if}
        </div>
      {/snippet}
    </VirtualList>
  {/if}
</main>
<Footer {hints} />
{#if confirming && s}
  <Confirm
    title="Use this save?"
    message={`${title} goes back to the save from ${when(s)}. The save on this ${here()} is backed up first, so you can switch back.`}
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
    flex-direction: column;
    padding: 0 36px;
    max-width: 960px;
  }
  .empty {
    margin: auto;
    color: var(--muted);
    font-size: 18px;
  }
  .row {
    height: 62px;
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
  .row.off:not(.focused) {
    opacity: 0.55;
  }
  .slot {
    flex: none;
    width: 150px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .what {
    flex: 1;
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
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .now {
    flex: none;
    font-size: 14px;
    font-weight: 600;
  }
</style>
