<script lang="ts">
  // Desktop mode's game page: a wide screenshot with the title, a bar with Play and the
  // game's actions, then the description, screenshots and facts. Only the layout is here;
  // screens/Detail.svelte has the logic it shares with the controller page.
  import SaveIcon from '../SaveIcon.svelte'
  import type { SaveBadge } from '../../lib/saveStatus'
  import type { Achievements, InstallStatus, Rom, RomDetail } from '../../lib/api'
  import { fileTags, gameFacts, hueOf, size } from '../../lib/format'
  import { progressText } from '../../lib/play.svelte'
  import { userTags, type RomUser } from '../../lib/playStatus'
  import Badge from '../Badge.svelte'
  import Rating from '../Rating.svelte'
  import Tile from './Tile.svelte'

  interface Props {
    rom: RomDetail
    platform: string
    shots: string[]
    shot: number
    status: InstallStatus | null
    busy: boolean
    progress: { done: number; total: number; queued?: number } | undefined
    playLabel: string
    fav: boolean
    user: RomUser
    saves: SaveBadge | null
    saveWarning: string
    statesLine: string
    friendLine: string
    /** Empty: can't continue from a save state. */
    resumeLabel: string
    onresume: () => void
    /** Play starts the game's recomp (see lib/recomp.ts). */
    recomp: boolean
    recompNote: string
    /** Empty: no recomp to switch to or get. */
    recompLabel: string
    onrecomp: () => void
    ra: Achievements | null
    versions: Rom[]
    version: number
    similar: Rom[]
    manual: boolean
    onplay: () => void
    oncancel: () => void
    onremove: () => void
    onfavourite: () => void
    onmenu: () => void
    onmanual: () => void
    onachievements: () => void
    onversion: (d: 1 | -1) => void
    onsimilar: (i: number) => void
  }
  let {
    rom, platform, shots, shot = $bindable(), status, busy, progress, playLabel, fav, user, saves, saveWarning,
    statesLine, friendLine, resumeLabel, onresume, recomp, recompNote, recompLabel, onrecomp, ra, versions, version, similar, manual, onplay, oncancel, onremove, onfavourite, onmenu, onmanual,
    onachievements, onversion, onsimilar,
  }: Props = $props()

  const facts = $derived(gameFacts(rom.data))
  const summary = $derived(typeof rom.data?.summary === 'string' ? rom.data.summary : '')
  const installed = $derived(status?.state === 'installed')
  const rows = $derived(
    [
      ['System', platform],
      ['Released', facts.year],
      ['Developer', facts.developer],
      ['Genre', facts.genre],
      ['Players', facts.players],
      ['File', rom.fs_name],
      // Multi-disc games report the size of their small playlist file only.
      ['Size', rom.size_bytes >= 1024 ? size(rom.size_bytes) : null],
    ].filter((r): r is [string, string] => !!r[1]),
  )
</script>

<div class="page">
  <div class="hero" style:--hue={hueOf(rom.title)}>
    {#if shots[shot]}<img src={shots[shot]} alt="" />{/if}
    <div class="shade"></div>
    <h1>{rom.title}</h1>
  </div>

  <div class="bar">
    {#if busy}
      <div class="progress">
        <div class="track"><div class="fill" style:transform="scaleX({progress?.total ? progress.done / progress.total : 0})"></div></div>
        <span>{progressText(progress ?? { done: 0, total: 0 })}</span>
      </div>
      <button class="act" onclick={oncancel}>{progress?.queued ? 'Remove from queue' : 'Stop download'}</button>
    {:else}
      <button class="play" class:installed={installed || recomp} disabled={!recomp && (!status || status.state === 'unavailable')} onclick={onplay}>{playLabel}</button>
      {#if resumeLabel}<button class="act" title="Start from the newest save state" onclick={onresume}>{resumeLabel}</button>{/if}
      {#if recompLabel}<button class="act" title={recompNote} onclick={onrecomp}>{recompLabel}</button>{/if}
    {/if}
    {#if status?.state === 'unavailable' && !recomp}<span class="muted">{status.reason}</span>{/if}
    {#if saves && !recomp}
      <span class="stat saves" title={saves.detail}>
        <SaveIcon kind={saves.kind} size={26} />
        <span class="two"><span class="k">Cloud save</span><span>{saves.label}</span></span>
      </span>
    {/if}
    {#if ra}
      <button class="stat" onclick={onachievements}>
        <span class="k">Achievements</span><span>{ra.earned} / {ra.total}</span>
      </button>
    {/if}
    <span class="space"></span>
    {#if versions.length > 1}
      <span class="versions" title={rom.fs_name}>
        <button class="act" title="Previous version" onclick={() => onversion(-1)}>‹</button>
        {fileTags(rom.fs_name) || `Version ${version + 1} of ${versions.length}`}
        <button class="act" title="Next version" onclick={() => onversion(1)}>›</button>
      </span>
    {/if}
    {#if manual}<button class="act" onclick={onmanual}>Manual</button>{/if}
    <button class="act" class:fav title={fav ? 'Remove from Favourites' : 'Add to Favourites'} onclick={onfavourite}>{fav ? '★' : '☆'}</button>
    <button class="act" title="Status, rating and options" onclick={onmenu}>Options…</button>
    {#if installed && !busy}<button class="act danger" onclick={onremove}>Remove</button>{/if}
  </div>

  <div class="columns">
    <div class="left">
      {#if installed && status?.state === 'installed' && status.setup}
        <p class="note">Install runs the installer from the game's discs once, with Proton. After that, Play starts the game.</p>
      {/if}
      {#if recompNote}<p class="note">{recompNote}</p>{/if}
      {#if saves?.detail && !recomp}<p class="note">{saves.detail}</p>{/if}
      {#if saveWarning}<p class="note warn">{saveWarning}</p>{/if}
      {#if statesLine}<p class="note">{statesLine}</p>{/if}
      {#if friendLine}<p class="note">{friendLine}</p>{/if}
      {#if summary}<p class="summary">{summary}</p>{/if}
      {#if shots.length > 1}
        <div class="shots">
          {#each shots as s, i (s)}
            <button class:on={i === shot} title="Show screenshot {i + 1}" onclick={() => (shot = i)}><img src={s} alt="" /></button>
          {/each}
        </div>
      {/if}
      {#if ra}
        <h2>Achievements</h2>
        <div class="badges">
          {#each ra.list.slice(0, 16) as a, i (i)}<Badge path={a.badge} size={40} title={a.title} />{/each}
        </div>
      {/if}
      {#if similar.length}
        <h2>More like this</h2>
        <div class="similar">
          {#each similar as s, i (s.id)}<Tile rom={s} onopen={() => onsimilar(i)} />{/each}
        </div>
      {/if}
    </div>
    <aside>
      {#if facts.rating}<Rating value={facts.rating} />{/if}
      <dl>
        {#each rows as [k, v] (k)}<dt>{k}</dt><dd>{v}</dd>{/each}
      </dl>
      <div class="tags">{#each userTags(user) as t (t)}<span>{t}</span>{/each}</div>
    </aside>
  </div>
</div>

<style>
  .page {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    font-size: 14px;
  }
  .hero {
    position: relative;
    height: 300px;
    overflow: hidden;
    background: linear-gradient(120deg, hsl(var(--hue) 45% 28%), hsl(var(--hue) 40% 10%));
  }
  .hero img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .shade {
    position: absolute;
    inset: 0;
    background: linear-gradient(to top, rgb(0 0 0 / 0.8), transparent 60%);
  }
  h1 {
    position: absolute;
    left: 28px;
    right: 28px;
    bottom: 20px;
    margin: 0;
    color: #fff;
    font-size: 36px;
    font-weight: 800;
    line-height: 1.1;
  }
  button {
    border: 0;
    cursor: pointer;
    color: inherit;
    background: none;
  }
  .bar {
    position: sticky;
    top: 0;
    z-index: 2;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    padding: 14px 28px;
    background: var(--surface);
    border-bottom: 1px solid rgb(var(--tint) / 0.07);
  }
  .play {
    min-width: 170px;
    padding: 11px 26px;
    border-radius: 5px;
    font-size: 17px;
    font-weight: 700;
    color: #fff;
    background: var(--accent);
  }
  .play.installed {
    background: var(--ok);
  }
  .play:hover:not(:disabled) {
    filter: brightness(1.1);
  }
  .play:disabled {
    background: rgb(var(--tint) / 0.12);
    color: var(--muted);
    cursor: default;
  }
  .act {
    padding: 8px 13px;
    border-radius: 5px;
    background: rgb(var(--tint) / 0.08);
    color: var(--text-2);
  }
  .act:hover {
    background: rgb(var(--tint) / 0.16);
    color: var(--text);
  }
  .act.fav {
    color: #f5c451;
  }
  .act.danger:hover {
    background: var(--danger);
    color: #fff;
  }
  .stat {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 2px 12px;
    text-align: left;
  }
  .stat.saves {
    flex-direction: row;
    align-items: center;
    gap: 10px;
    white-space: nowrap;
  }
  .two {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .k {
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .space {
    flex: 1;
  }
  .versions {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--text-2);
  }
  .muted {
    color: var(--muted);
  }
  .progress {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 300px;
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
  }
  .track {
    height: 8px;
    border-radius: 4px;
    overflow: hidden;
    background: rgb(var(--tint) / 0.12);
  }
  .fill {
    height: 100%;
    background: var(--accent);
    transform-origin: left;
    transition: transform 240ms linear;
  }
  .columns {
    display: flex;
    gap: 32px;
    padding: 20px 28px 32px;
  }
  .left {
    flex: 1;
    min-width: 0;
  }
  aside {
    flex: none;
    width: 230px;
  }
  .note {
    margin: 0 0 8px;
    color: var(--muted);
  }
  .note.warn {
    color: var(--danger);
  }
  .summary {
    margin: 4px 0 18px;
    max-width: 75ch;
    line-height: 1.6;
    color: var(--text-2);
    white-space: pre-line;
  }
  .shots {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .shots button {
    width: 150px;
    height: 86px;
    padding: 0;
    border-radius: 5px;
    overflow: hidden;
    opacity: 0.65;
  }
  .shots button:hover,
  .shots .on {
    opacity: 1;
  }
  .shots .on {
    box-shadow: 0 0 0 2px var(--accent);
  }
  .shots img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  h2 {
    margin: 26px 0 12px;
    font-size: 16px;
  }
  .badges {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .similar {
    display: flex;
    gap: 16px;
    overflow-x: auto;
    padding: 4px;
    margin: 0 -4px;
  }
  dl {
    margin: 10px 0;
  }
  dt {
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }
  dd {
    margin: 2px 0 12px;
    overflow-wrap: anywhere;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .tags span {
    padding: 2px 10px;
    border-radius: 999px;
    background: rgb(var(--tint) / 0.1);
    font-size: 13px;
  }
</style>
