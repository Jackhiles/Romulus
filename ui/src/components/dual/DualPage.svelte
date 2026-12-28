<script lang="ts" module>
  export interface PageAction {
    label: string
    note?: string
    run: () => void
    on?: boolean
    danger?: boolean
  }
</script>

<script lang="ts">
  // A game's page on the display with the controls, while the big one shows its art and
  // facts: Start, everything else as big tiles, and more games like it. Detail.svelte has
  // the logic; what isn't handled here (LB/RB, X, menus) stays its job.
  import { onDestroy, type Snippet } from 'svelte'
  import type { Rom } from '../../lib/api'
  import { onAction, type Action } from '../../lib/input'
  import { game, showOnTop } from '../../lib/topScreen.svelte'
  import Cover from '../Cover.svelte'
  import TouchBar from './TouchBar.svelte'

  let {
    title,
    platform,
    primary,
    note,
    ready,
    progress = null,
    actions,
    similar,
    savesLine,
    more,
    onprimary,
    onsimilar,
  }: {
    title: string
    platform: string
    primary: string
    note: string
    ready: boolean
    progress?: { share: number; text: string } | null
    actions: PageAction[]
    similar: Rom[]
    savesLine: Snippet
    /** Controller hints beside the main button. */
    more: [Action, string][]
    onprimary: () => void
    onsimilar: (i: number) => void
  } = $props()

  const COLS = 4
  // Row 0: Start. Then the tiles, then the similar games.
  let row = $state(0)
  let col = $state(0)
  const tileRows = $derived(Math.ceil(actions.length / COLS))
  const rows = $derived(1 + tileRows + (similar.length ? 1 : 0))
  const r = $derived(Math.min(row, rows - 1))
  const lengthOf = (y: number) => (y === 0 ? 1 : y <= tileRows ? Math.min(COLS, actions.length - (y - 1) * COLS) : similar.length)
  const c = $derived(Math.min(col, lengthOf(r) - 1))
  const action = $derived(r > 0 && r <= tileRows ? actions[(r - 1) * COLS + c] : undefined)
  const other = $derived(r > tileRows ? similar[c] : undefined)

  showOnTop(() => game(other))

  const off = onAction(({ action: a }) => {
    switch (a) {
      case 'up':
      case 'down': {
        const next = Math.min(Math.max(r + (a === 'down' ? 1 : -1), 0), rows - 1)
        // Along the similar games the place says nothing about the tiles above.
        if (next !== r) col = r > tileRows || next > tileRows ? 0 : c
        row = next
        return true
      }
      case 'left':
      case 'right':
        col = Math.min(Math.max(c + (a === 'right' ? 1 : -1), 0), lengthOf(r) - 1)
        return true
      case 'a':
        if (other) onsimilar(c)
        else if (action) action.run()
        else onprimary()
        return true
    }
    return false
  })
  onDestroy(off)

  function tapAction(k: number) {
    row = 1 + Math.floor(k / COLS)
    col = k % COLS
    actions[k].run()
  }
</script>

<div class="page">
  <header>
    <h1>{title}</h1>
    <span>{platform}</span>
  </header>
  <main>
    <button class="start" class:focused={r === 0} class:off={!ready} tabindex="-1" onclick={onprimary}>
      {#if progress}
        <span class="fill" style:transform="scaleX({progress.share})"></span>
        <span class="do">{progress.text}</span>
      {:else}
        <span class="do">{primary}</span>
      {/if}
      {#if note}<span class="note">{note}</span>{/if}
    </button>
    {@render savesLine()}
    <div class="tiles">
      {#each actions as a, k (a.label)}
        <button
          tabindex="-1"
          class:focused={action === a}
          class:on={a.on}
          class:danger={a.danger}
          onclick={() => tapAction(k)}><span class="label">{a.label}</span>{#if a.note}<span class="small">{a.note}</span>{/if}</button
        >
      {/each}
    </div>
    {#if similar.length}
      <div class="similar">
        <h2>{other ? other.title : 'More like this'}</h2>
        <div class="row">
          <div class="strip" style:transform="translate3d({-Math.max(0, (other ? c : 0) - 6) * 136}px, 0, 0)">
            {#each similar as s, k (s.id)}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <div class="game" class:focused={other === s} role="button" tabindex="-1" onclick={() => onsimilar(k)}>
                <Cover path={s.cover_small} title={s.title} />
              </div>
            {/each}
          </div>
        </div>
      </div>
    {/if}
  </main>
  <TouchBar main={other ? 'Open' : (action?.label ?? primary)} title={other?.title ?? title} left={[['b', 'Back'], ['rb', 'Next game']]} right={more} />
</div>

<style>
  .page {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: radial-gradient(rgb(var(--tint) / 0.06) 1.5px, transparent 1.6px) 0 0 / 22px 22px;
  }
  header {
    flex: none;
    height: 72px;
    padding: 0 28px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
  }
  h1 {
    margin: 0;
    font-size: 24px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  header span {
    flex: none;
    font-size: 15px;
    font-weight: 700;
    color: var(--muted);
  }
  main {
    flex: 1;
    min-height: 0;
    padding: 8px 28px 0;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  button {
    font: inherit;
    border: 0;
    cursor: pointer;
  }
  .start {
    position: relative;
    flex: none;
    height: 116px;
    border-radius: 28px;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 4px;
    color: var(--on-accent);
    background: var(--accent);
    box-shadow:
      inset 0 3px 0 rgb(255 255 255 / 0.28),
      inset 0 -6px 0 rgb(0 0 0 / 0.18);
  }
  .start.off {
    background: var(--surface-2);
    color: var(--text-2);
  }
  .focused {
    outline: 5px solid var(--text);
    outline-offset: 4px;
  }
  .do {
    position: relative;
    font-size: 34px;
    font-weight: 800;
  }
  .note {
    position: relative;
    font-size: 15px;
    font-weight: 600;
    opacity: 0.85;
  }
  .fill {
    position: absolute;
    inset: 0;
    background: var(--accent);
    transform-origin: left;
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 16px;
  }
  .tiles button {
    min-width: 0;
    height: 84px;
    padding: 0 14px;
    border-radius: 22px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 3px;
    color: var(--text);
    background: var(--surface-2);
    box-shadow: inset 0 2px 0 rgb(255 255 255 / 0.08);
  }
  .tiles button.on {
    background: rgb(var(--accent-rgb) / 0.32);
  }
  .tiles .danger .label {
    color: var(--danger);
  }
  .label {
    font-size: 18px;
    font-weight: 700;
  }
  .small {
    max-width: 100%;
    font-size: 14px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .similar {
    margin-top: auto;
    padding-bottom: 16px;
  }
  h2 {
    margin: 0 0 8px;
    font-size: 15px;
    font-weight: 700;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .row {
    overflow: hidden;
    margin: 0 -10px;
    padding: 9px 10px;
  }
  .strip {
    display: flex;
    gap: 16px;
    transition: transform 180ms ease-out;
  }
  .game {
    flex: none;
    width: 120px;
    height: 120px;
    border-radius: 18px;
    --radius: 18px;
    cursor: pointer;
  }
  .game :global(img) {
    object-position: 50% 30%;
  }
</style>
