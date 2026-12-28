<script lang="ts">
  // The second display while a game runs on the other one: its art, how long this session
  // is, and the achievements, the ones still to earn first. Only to look at (and scroll by
  // touch): the controller belongs to the game.
  import { onDestroy, onMount } from 'svelte'
  import { achievements, api, type Achievements, type RomDetail } from '../lib/api'
  import { forCompanion, sessionTime } from '../lib/companion'
  import Badge from './Badge.svelte'
  import CloseGame from './CloseGame.svelte'
  import Cover from './Cover.svelte'

  let { romId, title, status, canQuit = false }: { romId: number; title: string; status: string; canQuit?: boolean } = $props()

  const started = Date.now()
  let now = $state(started)
  let rom = $state.raw<RomDetail | null>(null)
  let progress = $state.raw<Achievements | null>(null)
  const list = $derived(progress ? forCompanion(progress.list) : [])

  // Slow on purpose: the game needs the machine.
  const clock = setInterval(() => (now = Date.now()), 15_000)
  onMount(() => {
    api
      .rom(romId)
      .then((r) => (rom = r))
      .catch(() => {})
    achievements(romId)
      .then((a) => (progress = a))
      .catch(() => {})
  })
  onDestroy(() => clearInterval(clock))
</script>

<div class="companion">
  <div class="game">
    <div class="cover"><Cover path={rom?.cover_large ?? null} fallback={rom?.cover_small} {title} /></div>
    <div class="label">{status}</div>
    <h1>{title}</h1>
    <div class="time">{sessionTime(now - started)}</div>
    {#if canQuit}<CloseGame />{/if}
  </div>
  {#if progress && progress.total}
    <div class="achievements">
      <div class="head">
        <h2>Achievements</h2>
        <span>{progress.earned} of {progress.total}</span>
      </div>
      <div class="bar"><div style:transform="scaleX({progress.earned / progress.total})"></div></div>
      <ul>
        {#each list as a (a.title)}
          <li class:earned={a.earned}>
            <Badge path={a.badge} size={52} />
            <div class="text">
              <strong>{a.title}</strong>
              <p>{a.description}</p>
            </div>
            <span>{a.earned ? 'Earned' : `${a.points} pts`}</span>
          </li>
        {/each}
      </ul>
    </div>
  {/if}
</div>

<style>
  .companion {
    position: fixed;
    inset: 0;
    z-index: 60;
    background: var(--bg);
    display: flex;
    gap: 48px;
    align-items: center;
    justify-content: center;
    padding: 40px 48px;
  }
  .game {
    flex: 0 1 360px;
    text-align: center;
  }
  .cover {
    position: relative;
    width: 240px;
    height: 320px;
    margin: 0 auto 24px;
    border-radius: 12px;
    overflow: hidden;
  }
  .label {
    color: var(--accent);
    font-size: 14px;
    font-weight: 700;
  }
  h1 {
    margin: 6px 0;
    font-size: 28px;
    text-wrap: balance;
  }
  .time {
    color: var(--muted);
    font-size: 20px;
    font-variant-numeric: tabular-nums;
  }
  .achievements {
    flex: 1 1 0;
    max-width: 640px;
    height: 100%;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
  }
  .head span,
  li p,
  li span {
    color: var(--muted);
  }
  h2 {
    margin: 0;
    font-size: 22px;
  }
  .bar {
    flex: none;
    height: 6px;
    margin: 12px 0 16px;
    border-radius: 3px;
    background: var(--surface, rgba(128, 128, 128, 0.25));
    overflow: hidden;
  }
  .bar div {
    height: 100%;
    background: var(--accent);
    transform-origin: left;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    min-height: 0;
  }
  li {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px 8px 10px 0;
  }
  li.earned {
    opacity: 0.55;
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  li p {
    margin: 2px 0 0;
  }
</style>
