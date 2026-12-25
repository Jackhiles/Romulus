<script lang="ts">
  // A game in the console shells: its cover in a thick rounded frame. The focused one
  // grows and gets a ring in the highlight colour. A dot marks games on this device; a bar
  // shows a download in progress. Fills the box its parent gives it.
  import type { Rom } from '../../lib/api'
  import { device } from '../../lib/play.svelte'
  import Cover from '../Cover.svelte'
  import PickMark from '../PickMark.svelte'

  let { rom, focused = false, origin = 'center' }: { rom: Rom; focused?: boolean; origin?: string } = $props()

  const dl = $derived(device.downloads[rom.id])
  const installed = $derived(device.installed.has(rom.id))
</script>

<div class="tile" class:focused style:transform-origin={origin}>
  <div class="art"><Cover path={rom.cover_small} title={rom.title} /></div>
  <PickMark id={rom.id} />
  {#if installed}<span class="dot" title="On this device"></span>{/if}
  {#if dl}
    <div class="bar"><div class="fill" style:transform="scaleX({dl.total ? dl.done / dl.total : 0})"></div></div>
  {/if}
</div>

<style>
  .tile {
    position: relative;
    width: 100%;
    height: 100%;
    padding: 5px;
    border-radius: 16px;
    background: var(--shell-frame);
    box-shadow: 0 6px 16px rgb(0 0 0 / 0.35);
    transition: transform 160ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }
  .tile::after {
    content: '';
    position: absolute;
    inset: -5px;
    border-radius: 20px;
    box-shadow: 0 0 0 4px var(--accent);
    opacity: 0;
    transition: opacity 140ms ease-out;
    pointer-events: none;
  }
  .tile.focused {
    transform: scale(1.1);
    z-index: 2;
  }
  .tile.focused::after {
    opacity: 1;
  }
  .art {
    width: 100%;
    height: 100%;
    --radius: 11px;
  }
  .dot {
    position: absolute;
    top: 12px;
    left: 12px;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: var(--ok);
    box-shadow: 0 0 0 2px var(--shell-frame);
  }
  .bar {
    position: absolute;
    left: 12px;
    right: 12px;
    bottom: 12px;
    height: 7px;
    border-radius: 4px;
    background: rgb(0 0 0 / 0.55);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    background: var(--accent);
    transform-origin: left;
    transition: transform 240ms linear;
  }
</style>
