<script lang="ts">
  // A game as its console's own menu shows it: the 3D model, turning a little and moving as
  // it does there (lib/banner.ts).
  import { onMount } from 'svelte'
  import { BannerView, bannerCanvas, type Scene } from '../lib/banner'
  import { look } from '../lib/look.svelte'

  let { data, onfail }: { data: { scene: Scene; blob: ArrayBuffer }; onfail: () => void } = $props()

  /** How far it turns to either side (radians), and how long there and back takes (s). */
  const TURN = 0.42
  const ROUND = 14

  let place: HTMLDivElement

  onMount(() => {
    let view: BannerView
    let canvas: HTMLCanvasElement
    try {
      canvas = bannerCanvas()
      view = new BannerView(data, TURN)
    } catch (e) {
      console.warn('banner:', e)
      onfail()
      return
    }
    // The next game's banner takes it from here while this one fades out.
    place.append(canvas)
    const mine = () => canvas.parentNode === place
    const size = () => {
      canvas.width = Math.round(place.clientWidth * devicePixelRatio)
      canvas.height = Math.round(place.clientHeight * devicePixelRatio)
    }
    size()
    let frame = 0
    const start = performance.now()
    const draw = (now: number) => {
      if (!mine()) return
      const t = Math.max(now - start, 0) / 1000
      const still = look.reduce_motion
      view.draw(still ? 0 : t, still ? -0.2 : -TURN * Math.cos((t * 2 * Math.PI) / ROUND))
      if (!still) frame = requestAnimationFrame(draw)
    }
    draw(start)
    const resized = () => {
      if (!mine()) return
      size()
      if (look.reduce_motion) draw(start)
    }
    addEventListener('resize', resized)
    return () => {
      cancelAnimationFrame(frame)
      removeEventListener('resize', resized)
      view.end()
      if (mine()) canvas.remove()
    }
  })
</script>

<div bind:this={place}></div>

<style>
  div {
    width: 100%;
    height: 100%;
    animation: appear 420ms cubic-bezier(0.2, 0.9, 0.3, 1);
  }
  div :global(canvas) {
    display: block;
    width: 100%;
    height: 100%;
  }
  @keyframes appear {
    from {
      opacity: 0;
      transform: translateY(4vh) scale(0.86);
    }
  }
</style>
