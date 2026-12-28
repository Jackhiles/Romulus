<script lang="ts" generics="T">
  // A wall of square tiles that scrolls sideways (see lib/dual.ts), for the controller and
  // for touch: drag or flick to scroll, tap to select, tap again to open. A frame glides to
  // the selected tile; free places are drawn as empty slots. Only columns in view exist.
  import { onDestroy, untrack, type Snippet } from 'svelte'
  import { follow } from '../../lib/ease'
  import { scrollFor } from '../../lib/grid'
  import { emptySlots, restAfterFlick, tileSize } from '../../lib/dual'

  interface Props {
    items: T[]
    index: number
    rows: number
    tile: Snippet<[T, boolean]>
    onactivate: (i: number) => void
    /** Columns that fit, for jumping by pages. */
    cols?: number
  }
  let { items, index = $bindable(0), rows, tile, onactivate, cols = $bindable(1) }: Props = $props()

  const GAP = 18
  /** Moving further than this is a drag, not a tap (px). */
  const SLOP = 10

  let width = $state(0)
  let height = $state(0)
  let offset = $state(0)
  let target = $state(0)
  let raf = 0
  let placed = $state(false)
  let track = $state<HTMLDivElement>()

  const size = $derived(tileSize(height, rows, GAP))
  const pitch = $derived(size + GAP)
  const inView = $derived(Math.max(1, Math.ceil(width / pitch)))
  $effect(() => {
    cols = Math.max(1, Math.floor(width / pitch))
  })
  const empty = $derived(height ? emptySlots(items.length, rows, inView) : 0)
  const total = $derived(Math.ceil(items.length / rows) * pitch + GAP)
  const max = $derived(Math.max(total - width, 0))
  const ready = $derived(!!(width && height && items.length))
  const left = (i: number) => GAP + Math.floor(i / rows) * pitch
  const top = (i: number) => GAP + (i % rows) * pitch

  $effect(() => {
    if (!ready) return
    const next = scrollFor(Math.floor(index / rows), pitch, width, untrack(() => target), total)
    untrack(() => {
      target = next
      if (placed) animate()
      else {
        offset = next
        requestAnimationFrame(() => (placed = true))
      }
    })
  })

  function animate() {
    if (raf) return
    let last = performance.now()
    const tick = (now: number) => {
      offset = follow(offset, target, now - last, 70)
      last = now
      raf = offset === target ? 0 : requestAnimationFrame(tick)
    }
    raf = requestAnimationFrame(tick)
  }
  function stop() {
    cancelAnimationFrame(raf)
    raf = 0
    target = offset
  }
  onDestroy(() => cancelAnimationFrame(raf))

  const visible = $derived.by(() => {
    const from = Math.max(0, Math.floor(offset / pitch) - 1) * rows
    const to = Math.min(items.length + empty, (Math.ceil((offset + width) / pitch) + 1) * rows)
    return Array.from({ length: Math.max(to - from, 0) }, (_, k) => from + k)
  })

  // ---- touch ----

  let drag: { x: number; from: number; last: number; at: number; speed: number; moved: boolean } | null = null
  let dragged = false
  function down(e: TouchEvent) {
    stop()
    const x = e.touches[0].clientX
    drag = { x, from: offset, last: x, at: e.timeStamp, speed: 0, moved: false }
    dragged = false
  }
  function move(e: TouchEvent) {
    if (!drag) return
    const x = e.touches[0].clientX
    if (!drag.moved && Math.abs(x - drag.x) < SLOP) return
    drag.moved = dragged = true
    const dt = Math.max(e.timeStamp - drag.at, 1)
    drag.speed = drag.speed * 0.6 + ((drag.last - x) / dt) * 0.4
    drag.last = x
    drag.at = e.timeStamp
    offset = target = Math.min(Math.max(drag.from + drag.x - x, 0), max)
  }
  function up(e: TouchEvent) {
    if (drag?.moved) {
      // A finger that rests before it is lifted doesn't flick.
      const speed = e.timeStamp - drag.at > 90 ? 0 : drag.speed
      target = restAfterFlick(offset, speed, pitch, max)
      animate()
    }
    drag = null
  }
  function tap(i: number) {
    if (dragged) return
    if (i === index) onactivate(i)
    else index = i
  }
  function wheel(e: WheelEvent) {
    e.preventDefault()
    target = Math.min(Math.max(target + e.deltaY + e.deltaX, 0), max)
    animate()
  }

  // ---- the bar below, for long walls ----

  const share = $derived(total > 0 ? Math.min(width / total, 1) : 1)
  const thumb = $derived(Math.max(share * width, 90))
  function scrub(e: PointerEvent) {
    if (!track || (e.type === 'pointermove' && !track.hasPointerCapture(e.pointerId))) return
    if (e.type === 'pointerdown') track.setPointerCapture(e.pointerId)
    const box = track.getBoundingClientRect()
    const at = (e.clientX - box.left - thumb / 2) / Math.max(box.width - thumb, 1)
    target = Math.min(Math.max(at, 0), 1) * max
    animate()
  }
</script>

<div
  class="wall"
  role="grid"
  tabindex="-1"
  bind:clientWidth={width}
  bind:clientHeight={height}
  onwheel={wheel}
  ontouchstart={down}
  ontouchmove={move}
  ontouchend={up}
  ontouchcancel={up}
>
  <div class="inner" style:transform="translate3d({-offset}px, 0, 0)">
    {#each visible as i (i)}
      {#if i < items.length}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="cell"
          role="button"
          tabindex="-1"
          style:width="{size}px"
          style:height="{size}px"
          style:transform="translate3d({left(i)}px, {top(i)}px, 0)"
          onclick={() => tap(i)}
        >
          {@render tile(items[i], i === index)}
        </div>
      {:else}
        <div class="cell empty" style:width="{size}px" style:height="{size}px" style:transform="translate3d({left(i)}px, {top(i)}px, 0)"></div>
      {/if}
    {/each}
    {#if items.length}
      <div class="cursor" class:placed style:width="{size}px" style:height="{size}px" style:transform="translate3d({left(index)}px, {top(index)}px, 0)">
        <div></div>
      </div>
    {/if}
  </div>
</div>
<div class="track" bind:this={track} role="presentation" class:needed={max > 0} onpointerdown={scrub} onpointermove={scrub}>
  <div class="thumb" style:width="{thumb}px" style:transform="translate3d({max ? (offset / max) * (width - thumb) : 0}px, 0, 0)"></div>
</div>

<style>
  .wall {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
    touch-action: none;
  }
  .inner {
    position: absolute;
    inset: 0;
    will-change: transform;
  }
  .cell,
  .cursor {
    position: absolute;
    top: 0;
    left: 0;
  }
  .empty {
    border-radius: 24px;
    box-shadow: inset 0 0 0 2px rgb(var(--tint) / 0.07);
    background: rgb(var(--tint) / 0.02);
  }
  .cursor {
    pointer-events: none;
  }
  .cursor.placed {
    transition: transform 130ms cubic-bezier(0.2, 0.8, 0.3, 1);
  }
  .cursor div {
    position: absolute;
    inset: -8px;
    border-radius: 31px;
    border: 5px solid var(--accent);
    animation: breathe 1.6s ease-in-out infinite alternate;
  }
  @keyframes breathe {
    from {
      opacity: 1;
    }
    to {
      opacity: 0.55;
    }
  }
  .track {
    flex: none;
    height: 34px;
    display: flex;
    align-items: center;
    opacity: 0;
    touch-action: none;
  }
  .track.needed {
    opacity: 1;
  }
  .thumb {
    height: 10px;
    border-radius: 5px;
    background: rgb(var(--tint) / 0.24);
  }
</style>
