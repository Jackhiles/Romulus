<script lang="ts">
  // A system or collection in the console shells: a card in the system's own colour with
  // its short name, a fan of a few covers, its name and game count.
  import type { Platform } from '../../lib/api'
  import { isCollection } from '../../lib/collections'
  import { hueOf } from '../../lib/format'
  import Cover from '../Cover.svelte'

  let { platform, covers = [], focused = false }: { platform: Platform; covers?: string[]; focused?: boolean } =
    $props()
</script>

<div class="tile" class:focused style:--hue={hueOf(platform.slug)}>
  <div class="abbr">{isCollection(platform.id) ? '★' : platform.slug.toUpperCase()}</div>
  <div class="fan">
    {#each covers.slice(0, 3) as c, k (c)}
      <div class="fan-cover" style:transform="translateX({k * -26}px) rotate({(k - 1) * 7}deg)" style:z-index={3 - k}>
        <Cover path={c} title="" />
      </div>
    {/each}
  </div>
  <div class="name">{platform.name}</div>
  <div class="count">{platform.rom_count} {platform.rom_count === 1 ? 'game' : 'games'}</div>
</div>

<style>
  .tile {
    position: relative;
    width: 100%;
    height: 100%;
    padding: 14px 16px;
    border-radius: 18px;
    border: 4px solid var(--shell-frame);
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    gap: 2px;
    overflow: hidden;
    background: linear-gradient(150deg, hsl(var(--hue) 45% 32%), hsl(var(--hue) 35% 15%));
    box-shadow: 0 6px 16px rgb(0 0 0 / 0.35);
    transition: transform 160ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }
  .tile::after {
    content: '';
    position: absolute;
    inset: -4px;
    border-radius: 18px;
    box-shadow: inset 0 0 0 4px var(--accent);
    opacity: 0;
    transition: opacity 140ms ease-out;
    pointer-events: none;
  }
  .tile.focused {
    transform: scale(1.08);
    z-index: 2;
  }
  .tile.focused::after {
    opacity: 1;
  }
  .abbr {
    position: absolute;
    top: 12px;
    left: 16px;
    font-size: 13px;
    font-weight: 800;
    letter-spacing: 0.16em;
    color: hsl(var(--hue) 80% 82%);
  }
  .fan {
    position: absolute;
    top: 14px;
    right: 16px;
    width: 52px;
    height: 70px;
  }
  .fan-cover {
    position: absolute;
    inset: 0;
    transform-origin: bottom center;
    --radius: 6px;
  }
  .name {
    position: relative;
    font-size: 17px;
    font-weight: 800;
    line-height: 1.15;
    color: #fff;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }
  .count {
    position: relative;
    font-size: 13px;
    color: rgb(255 255 255 / 0.7);
  }
</style>
