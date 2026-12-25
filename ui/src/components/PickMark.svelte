<script lang="ts">
  // The tick on a game while several are being picked. Its parent is positioned.
  import { picker } from '../lib/picker.svelte'

  let { id, inline = false }: { id: number; inline?: boolean } = $props()
  const on = $derived(picker.ids.has(id))
</script>

{#if picker.on}<span class="mark" class:on class:inline>{on ? '✓' : ''}</span>{/if}

<style>
  .mark {
    position: absolute;
    top: 8px;
    left: 8px;
    z-index: 2;
    flex: none;
    box-sizing: border-box;
    width: 26px;
    height: 26px;
    display: flex;
    align-items: center;
    justify-content: center;
    border: 2px solid #fff;
    border-radius: 50%;
    background: rgb(0 0 0 / 0.55);
    color: #fff;
    font-size: 15px;
    font-weight: 800;
  }
  .mark.on {
    background: var(--accent);
  }
  .mark.inline {
    position: static;
    width: 22px;
    height: 22px;
    font-size: 13px;
  }
</style>
