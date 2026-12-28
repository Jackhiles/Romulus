<script lang="ts">
  // A game on the tile wall: its cover as a square icon in a frame.
  import type { Rom } from '../../lib/api'
  import { DEVICE } from '../../lib/app'
  import { device } from '../../lib/play.svelte'
  import Cover from '../Cover.svelte'

  let { rom, mark = true }: { rom: Rom; mark?: boolean } = $props()
  const load = $derived(device.downloads[rom.id])
</script>

<div class="square">
  <Cover path={rom.cover_small} title={rom.title} />
  {#if load}
    <div class="load"><div style:transform="scaleX({load.total ? load.done / load.total : 0})"></div></div>
  {:else if mark && device.installed.has(rom.id)}
    <span class="here" title="On this {DEVICE}"></span>
  {/if}
</div>

<style>
  .square {
    position: absolute;
    inset: 0;
    padding: 5px;
    border-radius: 24px;
    background: var(--shell-frame);
    --radius: 19px;
  }
  .square :global(img) {
    object-position: 50% 30%;
  }
  .square :global(.cover) {
    box-shadow: none;
  }
  .here {
    position: absolute;
    right: 13px;
    top: 13px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--ok);
    border: 3px solid var(--shell-frame);
  }
  .load {
    position: absolute;
    left: 16px;
    right: 16px;
    bottom: 16px;
    height: 12px;
    border-radius: 6px;
    overflow: hidden;
    background: rgb(0 0 0 / 0.6);
  }
  .load div {
    height: 100%;
    background: var(--accent);
    transform-origin: left;
  }
</style>
