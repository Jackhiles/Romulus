<script lang="ts">
  // The second display while a game runs on the other one: what the game is, touch controls
  // for it, and the achievements, the ones still to earn first. The controller belongs to
  // the game.
  import { onDestroy, onMount } from 'svelte'
  import { achievements, api, type Achievements, type RomDetail } from '../lib/api'
  import { forCompanion, sessionTime } from '../lib/companion'
  import Badge from './Badge.svelte'
  import Cover from './Cover.svelte'
  import GamePanel from './GamePanel.svelte'
  import { TopStatus } from '../lib/topStatus.svelte'

  let { romId, title, status, syncing = false }: { romId: number; title: string; status: string; syncing?: boolean } = $props()

  const top = new TopStatus()
  /** Black, to watch the big display only. */
  let dim = $state(false)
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
  <aside>
    <div class="cover"><Cover path={rom?.cover_large ?? null} fallback={rom?.cover_small} {title} /></div>
    <div class="label">{status}</div>
    <h1>{title}</h1>
    <div class="time">{sessionTime(now - started)}</div>
    <div class="clock">
      {#if top.clock}<span>{top.clock}</span>{/if}
      {#if top.battery !== null}<span>{top.battery}%{top.sys?.charging ? ' ⚡' : ''}</span>{/if}
    </div>
  </aside>
  <main>
    {#if !syncing}<GamePanel ondim={() => (dim = true)} />{/if}
    {#if progress && progress.total}
      <div class="head">
        <h2>Achievements</h2>
        <span>{progress.earned} of {progress.total}</span>
      </div>
      <div class="bar"><div style:transform="scaleX({progress.earned / progress.total})"></div></div>
      <ul>
        {#each list as a (a.title)}
          <li class:earned={a.earned}>
            <Badge path={a.badge} size={48} />
            <div class="text">
              <strong>{a.title}</strong>
              <p>{a.description}</p>
            </div>
            <span>{a.earned ? 'Earned' : `${a.points} pts`}</span>
          </li>
        {/each}
      </ul>
    {/if}
  </main>
</div>
{#if dim}
  <button class="dark" tabindex="-1" aria-label="Turn the screen on again" onclick={() => (dim = false)}></button>
{/if}

<style>
  .companion {
    position: fixed;
    inset: 0;
    z-index: 60;
    background: var(--bg);
    display: flex;
    gap: 32px;
    padding: 28px 32px;
  }
  .dark {
    position: fixed;
    inset: 0;
    z-index: 61;
    border: 0;
    background: #000;
    cursor: none;
  }
  aside {
    flex: none;
    width: 250px;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
  }
  .cover {
    position: relative;
    flex: none;
    width: 230px;
    height: 306px;
    margin-bottom: 20px;
    border-radius: 14px;
    overflow: hidden;
  }
  .label {
    color: var(--accent);
    font-size: 14px;
    font-weight: 700;
  }
  h1 {
    margin: 6px 0;
    font-size: 24px;
    line-height: 1.2;
    text-wrap: balance;
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .time {
    color: var(--muted);
    font-size: 18px;
    font-variant-numeric: tabular-nums;
  }
  .clock {
    margin-top: auto;
    display: flex;
    gap: 16px;
    font-size: 18px;
    font-weight: 700;
    color: var(--text-2);
  }
  main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    margin-top: 18px;
  }
  .head span,
  li p,
  li span {
    color: var(--muted);
  }
  h2 {
    margin: 0;
    font-size: 20px;
  }
  .bar {
    flex: none;
    height: 6px;
    margin: 10px 0 8px;
    border-radius: 3px;
    background: rgb(var(--tint) / 0.18);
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
    padding: 9px 8px 9px 0;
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
