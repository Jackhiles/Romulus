<script lang="ts">
  // Touch controls for the running game, on the display it doesn't use. Large tiles: they
  // are pressed without looking for long. Closing and loading ask once more, since both
  // lose what wasn't saved.
  import { onDestroy, onMount } from 'svelte'
  import { api, type GameControl } from '../lib/api'
  import { device } from '../lib/play.svelte'

  let { ondim }: { ondim: () => void } = $props()

  type Tile = 'close' | 'pause' | 'dim' | GameControl
  const TEXT: Record<Tile, string> = {
    close: 'Close game',
    pause: 'Pause',
    save_state: 'Save state',
    load_state: 'Load state',
    speed: 'Fast forward',
    menu: 'Emulator menu',
    screenshot: 'Screenshot',
    dim: 'Screen off',
  }
  const DONE: Partial<Record<Tile, string>> = { save_state: 'Saved', load_state: 'Loaded', screenshot: 'Taken' }

  const has = (c: GameControl) => device.panel.controls.includes(c)
  const tiles = $derived.by(() => {
    const out: Tile[] = []
    if (device.panel.pause) out.push('pause')
    for (const c of ['save_state', 'load_state', 'speed', 'menu', 'screenshot'] as const) if (has(c)) out.push(c)
    out.push('dim')
    if (device.canQuit) out.push('close')
    return out
  })

  let paused = $state(false)
  let fast = $state(false)
  /** Tapped once, waiting for the second tap. */
  let sure = $state<Tile | null>(null)
  let busy = $state<Tile | null>(null)
  let done = $state<Tile | null>(null)
  let problem = $state('')
  let volume = $state<number | null>(null)

  const timers: Partial<Record<string, ReturnType<typeof setTimeout>>> = {}
  function later(name: string, ms: number, f: () => void) {
    clearTimeout(timers[name])
    timers[name] = setTimeout(f, ms)
  }
  onDestroy(() => Object.values(timers).forEach(clearTimeout))

  onMount(() => {
    if (device.panel.volume) api.running.volume().then((v) => (volume = v), () => {})
  })

  async function press(t: Tile) {
    if (busy) return
    problem = ''
    if (t === 'dim') return ondim()
    if ((t === 'close' || t === 'load_state') && sure !== t) {
      sure = t
      later('sure', 4000, () => (sure = null))
      return
    }
    sure = null
    busy = t
    try {
      if (t === 'close') {
        await api.running.close()
        paused = false
        // Until the game has gone; then this panel goes too.
        later('close', 14_000, () => (busy = null))
        return
      }
      if (t === 'pause') {
        await api.running.pause(!paused)
        paused = !paused
      } else {
        await api.running.control(t)
        paused = false
        if (t === 'speed') fast = !fast
        done = t
        later('done', 1800, () => (done = null))
      }
    } catch (e) {
      problem = String(e)
      later('problem', 6000, () => (problem = ''))
    }
    busy = null
  }

  function label(t: Tile): string {
    if (sure === t) return t === 'close' ? 'Tap again to close' : 'Tap again to load'
    if (busy === t) return t === 'close' ? 'Closing…' : t === 'save_state' ? 'Saving…' : TEXT[t]
    if (done === t && DONE[t]) return DONE[t]
    if (t === 'pause' && paused) return 'Resume'
    if (t === 'speed' && fast) return 'Normal speed'
    return TEXT[t]
  }

  // Not for every pixel the finger moves.
  function setVolume(v: number) {
    volume = v
    later('volume', 80, () => api.running.volume(v).catch(() => {}))
  }
</script>

<div class="tiles">
  {#each tiles as t (t)}
    <button
      tabindex="-1"
      class={t}
      class:sure={sure === t}
      class:on={(t === 'pause' && paused) || (t === 'speed' && fast)}
      class:done={done === t}
      onclick={() => press(t)}
    >
      <svg viewBox="0 0 24 24" aria-hidden="true">
        {#if done === t && DONE[t]}
          <path d="m5 12.5 4.5 4.5L19 7.5" />
        {:else if t === 'close'}
          <path d="M6 6l12 12M18 6 6 18" />
        {:else if t === 'pause'}
          <path d={paused ? 'M8 5.5v13l10.5-6.5z' : 'M8.5 6v12M15.5 6v12'} />
        {:else if t === 'save_state'}
          <path d="M12 4v10m-4-4 4 4 4-4M5 15.5V19h14v-3.5" />
        {:else if t === 'load_state'}
          <path d="M12 14V4m-4 4 4-4 4 4M5 15.5V19h14v-3.5" />
        {:else if t === 'speed'}
          <path d="M4 6.5v11l7.5-5.5zM12.5 6.5v11L20 12z" />
        {:else if t === 'menu'}
          <path d="M5 7h14M5 12h14M5 17h14" />
        {:else if t === 'screenshot'}
          <path d="M4 8.5h3.5L9 6h6l1.5 2.5H20V18H4z" />
          <circle cx="12" cy="13" r="3" />
        {:else}
          <path d="M19 14.5A7.5 7.5 0 0 1 9.5 5 7.5 7.5 0 1 0 19 14.5z" />
        {/if}
      </svg>
      <span>{label(t)}</span>
    </button>
  {/each}
</div>

{#if volume !== null}
  <label class="volume">
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d="M4 9.5v5h3.5L12 18.5v-13L7.5 9.5z" />
      {#if volume > 0}<path d="M15.5 9a4 4 0 0 1 0 6" />{/if}
      {#if volume > 50}<path d="M18 6.5a7.5 7.5 0 0 1 0 11" />{/if}
    </svg>
    <input
      type="range"
      min="0"
      max="100"
      step="2"
      tabindex="-1"
      aria-label="Volume"
      value={volume}
      style:--at="{volume}%"
      oninput={(e) => setVolume(Number(e.currentTarget.value))}
    />
    <span>{volume}%</span>
  </label>
{/if}

<p class="hint" class:problem={!!problem}>
  {#if problem}{problem}{:else if paused}Paused. The game waits until you resume.{:else if device.canQuit}Or hold <b>View</b> + <b>Menu</b> to close the game{/if}
</p>

<style>
  .tiles {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 12px;
  }
  button {
    min-width: 0;
    height: 112px;
    padding: 8px;
    border: 0;
    border-radius: 18px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 9px;
    font: inherit;
    font-size: 15px;
    font-weight: 700;
    line-height: 1.15;
    color: var(--text);
    background: rgb(var(--tint) / 0.12);
  }
  button:active {
    transform: scale(0.96);
  }
  svg {
    flex: none;
    width: 34px;
    height: 34px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  /* Away from the others, always in the corner. */
  .close {
    grid-column-end: -1;
    color: var(--danger);
  }
  .sure {
    color: #fff;
    background: var(--danger);
  }
  .on {
    color: #fff;
    background: var(--accent);
  }
  .done {
    color: var(--ok);
  }
  .volume {
    display: flex;
    align-items: center;
    gap: 14px;
    height: 64px;
    margin-top: 12px;
    padding: 0 18px;
    border-radius: 18px;
    background: rgb(var(--tint) / 0.12);
  }
  .volume svg {
    width: 28px;
    height: 28px;
  }
  .volume span {
    width: 48px;
    text-align: right;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  input {
    flex: 1;
    height: 64px;
    margin: 0;
    padding: 0;
    border: 0;
    appearance: none;
    background: transparent;
  }
  input::-webkit-slider-runnable-track {
    height: 10px;
    border-radius: 5px;
    background: linear-gradient(90deg, var(--accent) var(--at), rgb(var(--tint) / 0.2) var(--at));
  }
  input::-webkit-slider-thumb {
    appearance: none;
    width: 34px;
    height: 34px;
    margin-top: -12px;
    border-radius: 50%;
    background: #fff;
  }
  .hint {
    min-height: 22px;
    margin: 10px 4px 0;
    font-size: 14px;
    color: var(--muted);
  }
  .hint b {
    color: var(--text);
  }
  .problem {
    color: var(--danger);
  }
</style>
