<script lang="ts">
  // A game as its console's own menu shows it: a 3DS game's 3D model, turning a little and
  // moving as it does there (lib/banner.ts), a Wii game's channel or a Wii U game's picture
  // (lib/channel.ts).
  import { onMount } from 'svelte'
  import { BannerView, bannerCanvas, type Scene, type Unpacked } from '../lib/banner'
  import { ChannelView, type Layout } from '../lib/channel'
  import { look } from '../lib/look.svelte'

  let { data, onfail }: { data: Unpacked; onfail: () => void } = $props()

  /** How far it turns to either side (radians), and how long there and back takes (s). */
  const TURN = 0.42
  const ROUND = 14

  let place: HTMLDivElement

  /** Flat pictures: width by height. */
  const flat = $derived('panes' in data.scene ? data.scene.size : null)
  /** Without movement a channel is shown as it is once everything has come in. */
  const still = (l: Layout) => (l.start ? l.start.frames / 60 : 0)

  onMount(() => {
    let view: BannerView | ChannelView
    /** Seconds. */
    let rest = 0
    let canvas: HTMLCanvasElement
    try {
      canvas = bannerCanvas()
      if ('panes' in data.scene) {
        rest = still(data.scene)
        view = new ChannelView({ scene: data.scene, blob: data.blob })
      } else view = new BannerView({ scene: data.scene as Scene, blob: data.blob }, TURN)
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
      const quiet = look.reduce_motion
      view.draw(quiet ? rest : t, quiet ? -0.2 : -TURN * Math.cos((t * 2 * Math.PI) / ROUND))
      if (!quiet) frame = requestAnimationFrame(draw)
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

<div bind:this={place} class:flat style:aspect-ratio={flat ? `${flat[0]} / ${flat[1]}` : null}></div>

<style>
  div {
    width: 100%;
    height: 100%;
    animation: appear 420ms cubic-bezier(0.2, 0.9, 0.3, 1);
  }
  .flat {
    position: absolute;
    inset: 0;
    margin: auto;
    width: 92%;
    height: auto;
    border-radius: 3vh;
    overflow: hidden;
    box-shadow:
      0 0 0 0.5vh rgb(255 255 255 / 0.85),
      0 3vh 7vh rgb(0 0 0 / 0.6);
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
