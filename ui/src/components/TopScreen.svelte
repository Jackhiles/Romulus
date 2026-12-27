<script lang="ts">
  // What the big display shows while Romulus is on two: the highlighted game's pictures
  // and facts, or the system's covers. Only to look at; the controls are on the other one.
  // It also stays behind a DS game, whose top half covers the middle of it.
  import { onDestroy } from 'svelte'
  import { achievements, api, assetUrl, onGame, type Achievements, type RomDetail } from '../lib/api'
  import { screenshots } from '../lib/details.svelte'
  import { hueOf } from '../lib/format'
  import { applyLook, clockText, look } from '../lib/look.svelte'
  import { onTopShow, type TopTarget } from '../lib/topScreen.svelte'
  import Backdrop from './Backdrop.svelte'
  import Cover from './Cover.svelte'
  import GameInfo from './GameInfo.svelte'

  /** How long each picture stays (ms). */
  const NEXT_PICTURE = 9000

  let target = $state.raw<TopTarget | null>(null)
  let rom = $state.raw<RomDetail | null>(null)
  let pictures = $state.raw<string[]>([])
  let picture = $state(0)
  let progress = $state.raw<Achievements | null>(null)
  let playing = $state<number | null>(null)
  let now = $state(Date.now())

  const romId = $derived(playing ?? (target?.kind === 'game' ? target.romId : null))
  const system = $derived(playing === null && target?.kind === 'system' ? target : null)
  const title = $derived(rom?.id === romId && rom ? rom.title : target?.kind === 'game' && target.romId === romId ? target.title : '')
  const hue = $derived(hueOf(system ? system.slug : title || 'romulus'))

  onTopShow((m) => {
    applyLook(m.look)
    target = m.target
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
    if (id === null) {
      rom = null
      return
    }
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
    }
  })

  const slides = setInterval(() => {
    // Not while a game needs the machine.
    if (playing === null && pictures.length > 1) picture = (picture + 1) % pictures.length
  }, NEXT_PICTURE)
  const clock = setInterval(() => (now = Date.now()), 15_000)
  onDestroy(() => {
    clearInterval(slides)
    clearInterval(clock)
  })
</script>

<div class="top">
  <Backdrop src={romId !== null ? (pictures[picture] ?? null) : null} {hue} strength={playing !== null ? 0.45 : 0.85} />
  <div class="shade"></div>
  <div class="clock">{clockText(now, look.clock)}</div>

  {#if playing !== null}
    <div class="now">
      <span>Now playing</span>
      <h1>{title}</h1>
    </div>
  {:else if romId !== null}
    <div class="game">
      <div class="cover"><Cover path={rom?.id === romId ? (rom.cover_large ?? rom.cover_small) : null} fallback={rom?.id === romId ? rom.cover_small : null} {title} /></div>
      <div class="about">
        <GameInfo {title} detail={rom?.id === romId ? rom : null} lines={4} size="lg" />
        {#if progress?.total}
          <div class="progress">
            <span>{progress.earned} of {progress.total} achievements</span>
            <div class="bar"><div style:transform="scaleX({progress.earned / progress.total})"></div></div>
          </div>
        {/if}
      </div>
    </div>
  {:else if system}
    <div class="wall">
      {#each system.covers as c (c)}<div class="tile"><Cover path={c} title="" /></div>{/each}
    </div>
    <div class="system">
      <h1>{system.name}</h1>
      {#if system.count !== null}<p>{system.count} {system.count === 1 ? 'game' : 'games'}</p>{/if}
    </div>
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
  .shade {
    position: absolute;
    inset: 35% 0 0;
    background: linear-gradient(transparent, var(--bg));
    opacity: 0.8;
  }
  .clock {
    position: absolute;
    top: 4vh;
    right: 5vh;
    font-size: 2.8vh;
    font-weight: 700;
    padding: 0.6vh 1.4vh;
    border-radius: 1.2vh;
    background: color-mix(in srgb, var(--bg) 55%, transparent);
    color: var(--text-2);
  }
  .game {
    position: absolute;
    left: 7vh;
    right: 7vh;
    bottom: 8vh;
    display: flex;
    align-items: flex-end;
    gap: 5vh;
  }
  .cover {
    flex: none;
    width: 33vh;
    height: 44vh;
  }
  .about {
    flex: 0 1 100vh;
    min-width: 0;
  }
  .about :global(h2) {
    font-size: 6vh;
    text-wrap: balance;
  }
  .about :global(.info) {
    gap: 1.8vh;
  }
  .about :global(.facts) {
    font-size: 2.5vh;
    color: var(--text-2);
  }
  .about :global(.pill) {
    font-size: 2.1vh;
  }
  .about :global(p) {
    font-size: 2.4vh;
    line-height: 1.5;
  }
  .progress {
    margin-top: 2.6vh;
    max-width: 52vh;
    font-size: 2.2vh;
    color: var(--text-2);
  }
  .bar {
    height: 0.8vh;
    margin-top: 1vh;
    border-radius: 0.4vh;
    background: rgb(var(--tint) / 0.18);
    overflow: hidden;
  }
  .bar div {
    height: 100%;
    background: var(--accent);
    transform-origin: left;
  }
  .wall {
    position: absolute;
    inset: -4vh -4vh auto;
    display: grid;
    grid-template-columns: repeat(9, 1fr);
    gap: 2vh;
    opacity: 0.55;
  }
  .tile {
    aspect-ratio: 3 / 4;
  }
  .system {
    position: absolute;
    left: 7vh;
    bottom: 8vh;
  }
  h1 {
    margin: 0;
    font-size: 9vh;
    line-height: 1.05;
    letter-spacing: -0.02em;
  }
  .system p {
    margin: 1vh 0 0;
    font-size: 3.2vh;
    color: var(--muted);
  }
  /* Above a DS game's top half. */
  .now {
    position: absolute;
    top: 5vh;
    left: 7vh;
    right: 30vh;
  }
  .now span {
    font-size: 2.4vh;
    font-weight: 700;
    color: var(--accent);
  }
  .now h1 {
    font-size: 5.5vh;
    margin-top: 0.5vh;
    line-height: 1.3;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
