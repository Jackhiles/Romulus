<script lang="ts">
  // A game's cover with its title, for desktop mode's home and library grid.
  import type { Rom } from '../../lib/api'
  import { device } from '../../lib/play.svelte'
  import Cover from '../Cover.svelte'
  import PickMark from '../PickMark.svelte'

  let { rom, focused = false, onopen }: { rom: Rom; focused?: boolean; onopen: () => void } = $props()
  const dl = $derived(device.downloads[rom.id])
</script>

<button class="tile" class:focused title={rom.title} tabindex="-1" onclick={onopen}>
  <span class="art"><Cover path={rom.cover_large ?? rom.cover_small} fallback={rom.cover_small} title={rom.title} /><PickMark id={rom.id} /></span>
  <span class="title">{rom.title}</span>
  <span class="sub" class:ok={!dl && device.installed.has(rom.id)}>
    {dl ? 'Downloading' : device.installed.has(rom.id) ? 'Installed' : ''}
  </span>
</button>

<style>
  .tile {
    display: flex;
    flex-direction: column;
    width: 150px;
    height: 244px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text);
    text-align: left;
    cursor: pointer;
    outline: none;
  }
  .art {
    position: relative;
    flex: none;
    width: 150px;
    height: 200px;
    border-radius: var(--radius);
    transition: transform 120ms ease-out;
  }
  .tile:hover .art {
    transform: scale(1.03);
  }
  .focused .art {
    box-shadow: 0 0 0 3px var(--accent);
  }
  .title {
    margin-top: 7px;
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub {
    font-size: 12px;
    color: var(--accent);
  }
  .sub.ok {
    color: var(--ok);
  }
</style>
