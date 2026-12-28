<script lang="ts">
  // A system or collection on the tile wall: a folder with a few covers in it.
  import type { Platform } from '../../lib/api'
  import { hueOf } from '../../lib/format'
  import Cover from '../Cover.svelte'

  let { platform, covers }: { platform: Platform; covers: string[] } = $props()
</script>

<div class="folder" style:--h={hueOf(platform.slug)}>
  <div class="in">
    {#each covers.slice(0, 4) as c (c)}<div><Cover path={c} title="" /></div>{/each}
  </div>
  <span>{platform.name}</span>
</div>

<style>
  .folder {
    position: absolute;
    inset: 0;
    padding: 9% 9% 0;
    border-radius: 24px;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    align-items: center;
    background: linear-gradient(170deg, hsl(var(--h) 55% 48%), hsl(var(--h) 55% 32%));
    box-shadow: inset 0 3px 0 rgb(255 255 255 / 0.25);
    --radius: 8px;
  }
  .in {
    flex: 1;
    min-height: 0;
    aspect-ratio: 1;
    display: grid;
    grid-template: 1fr 1fr / 1fr 1fr;
    gap: 5%;
  }
  .in > div {
    min-height: 0;
  }
  .in :global(img) {
    object-position: 50% 30%;
  }
  span {
    flex: none;
    width: 100%;
    padding: 5px 0 9px;
    font-size: 15px;
    font-weight: 800;
    color: #fff;
    text-align: center;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
