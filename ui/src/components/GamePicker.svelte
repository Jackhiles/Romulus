<script lang="ts">
  // On a games screen while several games are being picked: A selects the focused one, X
  // downloads them, Select takes all or none, B stops. Moving around stays the screen's.
  // Mount it only while picking, so that it gets the controller before the screen does.
  import { onDestroy } from 'svelte'
  import type { Rom } from '../lib/api'
  import { onAction } from '../lib/input'
  import { look } from '../lib/look.svelte'
  import { current } from '../lib/nav.svelte'
  import { picker } from '../lib/picker.svelte'
  import DownloadSeveral from './DownloadSeveral.svelte'

  let { roms, rom }: { roms: Rom[]; rom: Rom | undefined } = $props()
  let asking = $state<number[] | null>(null)

  const all = () => picker.all(roms.map((r) => r.id))
  const download = () => {
    if (picker.ids.size && !asking) asking = [...picker.ids]
  }

  const off = onAction(({ action, repeat }) => {
    if (asking) return true
    switch (action) {
      case 'a':
        if (rom && !repeat) picker.toggle(rom.id)
        return true
      case 'x':
        download()
        return true
      case 'select':
        all()
        return true
      case 'b':
        picker.stop()
        return true
      case 'y':
      case 'start':
        return true
    }
    return false
  })
  onDestroy(() => {
    off()
    // Switching systems keeps the pick; leaving the lists ends it.
    if (current()?.name !== 'games') picker.stop()
  })
</script>

{#if look.desktop}
  <div class="bar">
    <span>{picker.ids.size} selected</span>
    <span class="space"></span>
    <button onclick={all}>All / none</button>
    <button onclick={() => picker.stop()}>Cancel</button>
    <button class="go" disabled={!picker.ids.size} onclick={download}>Download</button>
  </div>
{/if}
{#if asking}
  <DownloadSeveral
    ids={asking}
    onclose={(queued) => {
      asking = null
      if (queued) picker.stop()
    }}
  />
{/if}

<style>
  .bar {
    flex: none;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 26px;
    background: var(--surface-2);
  }
  .space {
    flex: 1;
  }
  button {
    padding: 8px 16px;
    border: 0;
    border-radius: 6px;
    background: rgb(var(--tint) / 0.1);
    color: var(--text);
    cursor: pointer;
  }
  button.go {
    background: var(--accent);
    color: #fff;
    font-weight: 600;
  }
  button:disabled {
    opacity: 0.4;
    cursor: default;
  }
</style>
