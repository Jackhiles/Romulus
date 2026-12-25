<script lang="ts">
  // Asks before queueing several games: how many, how big, and whether they fit.
  import { games, type DownloadAllPlan } from '../lib/api'
  import { size } from '../lib/format'
  import { here } from '../lib/look.svelte'
  import { toast } from '../lib/toast.svelte'
  import Confirm from './Confirm.svelte'

  /** `onclose(true)` once they are queued. */
  let { ids, onclose }: { ids: number[]; onclose: (queued: boolean) => void } = $props()
  let plan = $state<DownloadAllPlan | null>(null)

  async function ask() {
    try {
      const p = await games.planDownloadAll(ids)
      if (p.rom_ids.length === 0) toast(`These games are on this ${here()} or downloading already.`)
      else if (!p.fits)
        toast(
          `Not enough room: ${p.rom_ids.length} ${p.rom_ids.length === 1 ? 'game needs' : 'games need'} ${size(p.bytes)}, ${size(p.free_bytes)} is free.`,
          'error',
          8000,
        )
      else {
        plan = p
        return
      }
    } catch (e) {
      toast(String(e), 'error', 6000)
    }
    onclose(false)
  }
  ask()

  async function download(p: DownloadAllPlan) {
    plan = null
    try {
      const n = await games.downloadAll(p.rom_ids)
      toast(`${n} ${n === 1 ? 'game' : 'games'} added to Downloads`)
      onclose(true)
    } catch (e) {
      toast(String(e), 'error', 6000)
      onclose(false)
    }
  }
</script>

{#if plan}
  {@const p = plan}
  <Confirm
    title="Download {p.rom_ids.length} {p.rom_ids.length === 1 ? 'game' : 'games'}?"
    message="About {size(p.bytes)} from RomM; {size(p.free_bytes)} is free. They download one after another, and continue after a restart."
    confirm="Download"
    onconfirm={() => download(p)}
    oncancel={() => onclose(false)}
  />
{/if}
