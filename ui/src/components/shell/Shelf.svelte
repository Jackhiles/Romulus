<script lang="ts" generics="T">
  // One row of tiles for the console shell. The row slides (transform only) so the focused
  // tile stays near the left edge; only tiles near the viewport are mounted. Input is the
  // screen's job: this only draws `index`.
  import type { Snippet } from 'svelte'
  import { shelfScroll, visibleRange } from '../../lib/shell'

  let {
    items,
    index,
    pitch,
    height,
    active = true,
    key,
    tile,
    onpick,
  }: {
    items: T[]
    index: number
    /** Tile width plus the gap after it, in px. */
    pitch: number
    height: number
    /** The shelf the cursor is on (others show no focus). */
    active?: boolean
    key: (item: T) => string | number
    tile: Snippet<[T, number, boolean]>
    /** Pointer: a tap on tile i. */
    onpick?: (i: number) => void
  } = $props()

  let width = $state(0)
  const scroll = $derived(shelfScroll(index, items.length, pitch, width))
  const range = $derived(visibleRange(scroll, pitch, width, items.length))
  const shown = $derived(items.slice(range[0], range[1] + 1).map((item, k) => ({ item, i: range[0] + k })))
</script>

<div class="shelf" bind:clientWidth={width} style:height="{height}px">
  <div class="track" style:transform="translate3d({-scroll}px, 0, 0)">
    {#each shown as { item, i } (key(item))}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div class="slot" role="button" tabindex="-1" style:transform="translate3d({i * pitch}px, 0, 0)" onclick={() => onpick?.(i)}>
        {@render tile(item, i, active && i === index)}
      </div>
    {/each}
  </div>
</div>

<style>
  .shelf {
    position: relative;
    overflow: visible;
  }
  .track {
    position: absolute;
    inset: 0;
    transition: transform 260ms cubic-bezier(0.2, 0.8, 0.2, 1);
    will-change: transform;
  }
  .slot {
    position: absolute;
    left: 0;
    top: 0;
    height: 100%;
  }
</style>
