<script lang="ts">
  // The big display while Romulus is on two: like the upper screen of a handheld console, it
  // presents what is selected on the other one. A game stands there as a box over its own
  // pictures, a system as a row of its covers. Only to look at; the controls are on the
  // other one. It also stays behind a DS game, whose top half covers the middle of it.
  import { onDestroy } from 'svelte'
  import { fade } from 'svelte/transition'
  import { achievements, api, assetUrl, banner, onGame, type Achievements, type RomDetail } from '../lib/api'
  import { unpack, type Unpacked } from '../lib/banner'
  import { screenshots } from '../lib/details.svelte'
  import { hueOf } from '../lib/format'
  import { applyLook, look } from '../lib/look.svelte'
  import { onTopShow, type TopTarget } from '../lib/topScreen.svelte'
  import { TopStatus } from '../lib/topStatus.svelte'
  import Backdrop from './Backdrop.svelte'
  import Banner from './Banner.svelte'
  import Cover from './Cover.svelte'
  import GameInfo from './GameInfo.svelte'
  import Icon from './shell/Icon.svelte'

  /** How long each picture stays (ms). */
  const NEXT_PICTURE = 9000
  /** Its tune plays for a game that is looked at this long (ms). */
  const TUNE = 350
  /** Longer than reading most of them takes (ms). */
  const BOX = 700
  /** A game's own pictures replace the wall of covers after this long (ms). */
  const OWN_ART = 8000
  const COLUMNS = 8
  const TILES = COLUMNS * 4

  let target = $state.raw<TopTarget | null>(null)
  let rom = $state.raw<RomDetail | null>(null)
  let pictures = $state.raw<string[]>([])
  let picture = $state(0)
  let covers = $state.raw<string[]>([])
  /** The game has been selected for a while. */
  let rested = $state(false)
  let progress = $state.raw<Achievements | null>(null)
  let playing = $state<number | null>(null)
  /** The game as on its console's menu; null: its box, undefined: not known yet. */
  let model = $state.raw<Unpacked | null | undefined>(undefined)

  const status = new TopStatus()
  const date = $derived(new Date(status.now).toLocaleDateString([], { weekday: 'short', month: 'short', day: 'numeric' }))

  const romId = $derived(playing ?? (target?.kind === 'game' ? target.romId : null))
  const shown = $derived(playing === null ? target : null)
  // The facts of the game before stay out of the new one's page.
  const detail = $derived(rom?.id === romId ? rom : null)
  const title = $derived(detail ? detail.title : target?.kind === 'game' && target.romId === romId ? target.title : '')
  const platform = $derived(typeof detail?.data?.platform_display_name === 'string' ? detail.data.platform_display_name : '')
  const hue = $derived(shown?.kind === 'tool' ? shown.hue : hueOf(shown?.kind === 'system' ? shown.slug : title || 'romulus'))

  onTopShow((m) => {
    applyLook(m.look)
    target = m.target
    // The same covers in a new list: nothing to draw again.
    if (m.wall.join() !== covers.join()) covers = m.wall
  })
  onGame((e) => {
    if (e.stage === 'started') playing = e.rom_id
    else if (e.stage === 'exited' || e.stage === 'ended' || e.stage === 'failed') playing = null
  }).catch(() => {})

  $effect(() => {
    const id = romId
    let alive = true
    pictures = []
    picture = 0
    progress = null
    rested = false
    if (id === null) return
    const rest = setTimeout(() => (rested = true), OWN_ART)
    api
      .rom(id)
      .then(async (r) => {
        if (!alive) return
        rom = r
        for (const path of screenshots(r).slice(0, 6)) {
          const url = await assetUrl(path, () => alive).catch(() => null)
          if (!alive) return
          if (url) pictures = [...pictures, url]
        }
      })
      .catch(() => {})
    // Asked of RomM: only for a game that is looked at for a moment.
    const later = setTimeout(() => {
      achievements(id)
        .then((a) => alive && (progress = a))
        .catch(() => {})
    }, 700)
    return () => {
      alive = false
      clearTimeout(later)
      clearTimeout(rest)
    }
  })

  $effect(() => {
    const id = playing === null ? romId : null
    model = undefined
    if (id === null) return
    if (!look.banners) {
      model = null
      return
    }
    let alive = true
    let later: ReturnType<typeof setTimeout> | undefined
    // The box meanwhile, if it takes long.
    const box = setTimeout(() => (model = null), BOX)
    let tuned = false
    banner
      .scene(id)
      .then((d) => {
        if (!alive) return
        clearTimeout(box)
        model = unpack(d)
        if (!model) return
        later = setTimeout(() => {
          tuned = true
          banner.tune(id).catch(() => {})
        }, TUNE)
      })
      .catch(() => alive && (model = null))
    return () => {
      alive = false
      clearTimeout(later)
      clearTimeout(box)
      if (tuned) banner.tune(null).catch(() => {})
    }
  })

  const slides = setInterval(() => {
    // Not while a game needs the machine.
    if (playing === null && pictures.length > 1) picture = (picture + 1) % pictures.length
  }, NEXT_PICTURE)
  onDestroy(() => clearInterval(slides))

  /** Enough for the whole wall, starting over when there are few. */
  const tiles = $derived(covers.length ? Array.from({ length: TILES }, (_, i) => covers[i % covers.length]) : [])
  const art = $derived(romId !== null && (rested || playing !== null) ? (pictures[picture] ?? null) : null)

  /** Covers stand in a row, the middle one in front. */
  const place = (i: number, n: number) => {
    const d = i - (n - 1) / 2
    return `translate3d(${d * 25}vh, 0, ${-Math.abs(d) * 9}vh) rotateY(${-Math.sign(d) * Math.min(Math.abs(d) * 16, 42)}deg)`
  }
</script>

<div class="top">
  <Backdrop src={art} {hue} strength={playing !== null ? 0.45 : 0.85} />
  {#if playing === null}
    <div class="plaza" class:dim={romId !== null} class:away={!!art}>
      <div class="drift">
        {#each tiles as c, i (i)}<div><Cover path={c} title="" /></div>{/each}
      </div>
    </div>
  {/if}
  <div class="shade"></div>

  <div class="status">
    <span class="date">{date}</span>
    {#if status.clock}<span class="clock">{status.clock}</span>{/if}
    {#if status.battery !== null}
      <span class="battery" class:low={status.battery <= 15 && !status.sys?.charging}>
        <span class="cell"><span style:transform="scaleX({status.battery / 100})"></span></span>
        {status.battery}%{status.sys?.charging ? ' ⚡' : ''}
      </span>
    {/if}
  </div>

  {#if playing !== null}
    <div class="now">
      <span>Now playing</span>
      <h1>{title}</h1>
    </div>
  {:else if romId !== null}
    {#key romId}
      <div class="game" out:fade={{ duration: 120 }}>
        {#if model}
          <div class="stage model"><Banner data={model} onfail={() => (model = null)} /></div>
        {:else}
          <div class="stage">
            {#if model === null}
              <div class="turn">
                <div class="box">
                  <div class="front"><Cover path={detail?.cover_large ?? detail?.cover_small ?? null} fallback={detail?.cover_small ?? null} {title} /></div>
                  <div class="spine" style:--h={hue}><span>{platform}</span></div>
                  <div class="spine right" style:--h={hue}></div>
                </div>
              </div>
              <div class="floor"></div>
            {/if}
          </div>
        {/if}
        <div class="about">
          {#if platform}<div class="platform">{platform}</div>{/if}
          <GameInfo {title} {detail} lines={4} size="lg" />
          {#if progress?.total}
            <div class="progress">
              <span>{progress.earned} of {progress.total} achievements</span>
              <div class="bar"><div style:transform="scaleX({progress.earned / progress.total})"></div></div>
            </div>
          {/if}
        </div>
      </div>
    {/key}
  {:else if shown?.kind === 'system'}
    {#key shown.name}
      <div class="system" out:fade={{ duration: 120 }}>
        <div class="row">
          {#each shown.covers.slice(0, 7) as c, i (c)}
            <div class="stand" style:transform={place(i, Math.min(shown.covers.length, 7))}><Cover path={c} title="" /></div>
          {/each}
        </div>
        <h1>{shown.name}</h1>
        {#if shown.count !== null}<p>{shown.count} {shown.count === 1 ? 'game' : 'games'}</p>{/if}
      </div>
    {/key}
  {:else if shown?.kind === 'tool'}
    {#key shown.name}
      <div class="system" out:fade={{ duration: 120 }}>
        <div class="tool" style:--h={shown.hue}><Icon name={shown.icon} size={24} /></div>
        <h1>{shown.name}</h1>
        <p>{shown.note}</p>
      </div>
    {/key}
  {/if}
</div>

<style>
  /* Seen from the sofa: everything is sized by the display's height. */
  .top {
    position: fixed;
    inset: 0;
    overflow: hidden;
    cursor: none;
  }
  .plaza {
    position: absolute;
    inset: 0;
    opacity: 0.5;
    transition: opacity 900ms ease-out;
  }
  /* Text is read over it. */
  .plaza.dim {
    opacity: 0.26;
  }
  .plaza.away {
    opacity: 0;
  }
  .drift {
    position: absolute;
    left: -3vw;
    top: -3vh;
    width: 106vw;
    display: grid;
    grid-template-columns: repeat(8, 1fr);
    gap: 1.6vh;
    --radius: 1.4vh;
    animation: drift 50s ease-in-out infinite alternate;
  }
  .drift > div {
    aspect-ratio: 3 / 4;
  }
  @keyframes drift {
    to {
      transform: translate3d(-3vw, -26vh, 0);
    }
  }
  .shade {
    position: absolute;
    inset: 0;
    background: linear-gradient(rgb(var(--bg-rgb) / 0.35), rgb(var(--bg-rgb) / 0.3) 35%, rgb(var(--bg-rgb) / 0.88));
  }
  .status {
    position: absolute;
    top: 3.5vh;
    right: 4vh;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 2.4vh;
    padding: 1.1vh 2.6vh;
    border-radius: 4vh;
    font-size: 2.4vh;
    font-weight: 700;
    background: rgb(var(--bg-rgb) / 0.6);
  }
  .date {
    color: var(--text-2);
  }
  .battery {
    display: flex;
    align-items: center;
    gap: 1vh;
    color: var(--text-2);
  }
  .battery .cell {
    width: 4.2vh;
    height: 2vh;
    padding: 0.3vh;
    border: 0.25vh solid currentColor;
    border-radius: 0.6vh;
  }
  .battery .cell span {
    display: block;
    height: 100%;
    border-radius: 0.2vh;
    background: var(--ok);
    transform-origin: left;
  }
  .battery.low .cell span {
    background: var(--danger);
  }

  .game {
    position: absolute;
    inset: 12vh 8vh 8vh;
    display: flex;
    align-items: center;
    gap: 10vh;
  }
  .stage {
    position: relative;
    flex: none;
    width: 52vh;
    height: 70vh;
    margin-left: 4vh;
    perspective: 190vh;
  }
  .stage.model {
    width: 96vh;
    height: 72vh;
    margin: 0 -4vh 0 -6vh;
    perspective: none;
  }
  .turn {
    width: 48vh;
    height: 64vh;
    transform-style: preserve-3d;
    animation: arrive 420ms cubic-bezier(0.2, 0.9, 0.3, 1.1);
  }
  .box {
    position: relative;
    width: 100%;
    height: 100%;
    transform-style: preserve-3d;
    animation: sway 9s ease-in-out infinite alternate;
    --radius: 0.6vh;
  }
  .front {
    position: absolute;
    inset: 0;
    transform: translateZ(3vh);
  }
  .spine {
    position: absolute;
    left: -3vh;
    top: 0;
    width: 6vh;
    height: 100%;
    transform: rotateY(-90deg);
    background: linear-gradient(90deg, hsl(var(--h) 40% 22%), hsl(var(--h) 45% 36%));
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 0.4vh;
  }
  .spine.right {
    left: auto;
    right: -3vh;
    transform: rotateY(90deg);
  }
  .spine span {
    writing-mode: vertical-rl;
    transform: rotate(180deg);
    font-size: 2.4vh;
    font-weight: 800;
    color: rgb(255 255 255 / 0.85);
    white-space: nowrap;
  }
  .floor {
    position: absolute;
    left: 0;
    bottom: 1vh;
    width: 48vh;
    height: 6vh;
    border-radius: 50%;
    background: radial-gradient(closest-side, rgb(0 0 0 / 0.6), transparent);
  }
  @keyframes arrive {
    from {
      opacity: 0;
      transform: translate3d(0, 5vh, -30vh) rotateY(70deg);
    }
  }
  @keyframes sway {
    from {
      transform: rotateY(30deg);
    }
    to {
      transform: rotateY(-26deg);
    }
  }

  .about {
    flex: 0 1 90vh;
    min-width: 0;
    animation: slide 320ms ease-out;
  }
  @keyframes slide {
    from {
      opacity: 0;
      transform: translateX(4vh);
    }
  }
  .platform {
    margin-bottom: 1.4vh;
    font-size: 2.6vh;
    font-weight: 800;
    color: var(--accent);
  }
  .about :global(h2) {
    font-size: 6.4vh;
    line-height: 1.08;
    text-wrap: balance;
  }
  .about :global(.info) {
    gap: 1.8vh;
  }
  .about :global(.facts) {
    font-size: 2.6vh;
    color: var(--text-2);
  }
  .about :global(.pill) {
    font-size: 2.1vh;
  }
  .about :global(p) {
    font-size: 2.6vh;
    line-height: 1.5;
  }
  .progress {
    margin-top: 2.6vh;
    max-width: 52vh;
    font-size: 2.3vh;
    color: var(--text-2);
  }
  .bar {
    height: 0.9vh;
    margin-top: 1vh;
    border-radius: 0.45vh;
    background: rgb(var(--tint) / 0.18);
    overflow: hidden;
  }
  .bar div {
    height: 100%;
    background: var(--accent);
    transform-origin: left;
  }

  .system {
    position: absolute;
    inset: 12vh 0 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    animation: rise 320ms cubic-bezier(0.2, 0.9, 0.3, 1);
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(5vh) scale(0.96);
    }
  }
  .row {
    position: relative;
    width: 34vh;
    height: 45.3vh;
    margin-bottom: 6vh;
    perspective: 150vh;
    transform-style: preserve-3d;
  }
  .stand {
    position: absolute;
    inset: 0;
    --radius: 1.2vh;
  }
  .tool {
    width: 30vh;
    height: 30vh;
    margin-bottom: 5vh;
    border-radius: 6vh;
    display: grid;
    place-items: center;
    background: var(--shell-frame);
    color: hsl(var(--h) 65% 42%);
  }
  .tool :global(svg) {
    width: 16vh;
    height: 16vh;
  }
  h1 {
    margin: 0;
    font-size: 8vh;
    line-height: 1.1;
    text-align: center;
  }
  .system p {
    margin: 1vh 0 0;
    font-size: 3.2vh;
    color: var(--text-2);
  }

  /* Above a DS game's top half. */
  .now {
    position: absolute;
    top: 4vh;
    left: 7vh;
    right: 60vh;
  }
  .now span {
    font-size: 2.4vh;
    font-weight: 700;
    color: var(--accent);
  }
  .now h1 {
    font-size: 5.5vh;
    line-height: 1.3;
    text-align: left;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
