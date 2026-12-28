<script lang="ts">
  // Shown while a game runs. Swallows every action: the controller belongs to the game.
  import { onDestroy } from 'svelte'
  import { onAction } from '../lib/input'

  import CloseGame from './CloseGame.svelte'
  import Companion from './Companion.svelte'

  let {
    title,
    romId,
    syncing = false,
    preparing = null,
    companion = false,
    canQuit = false,
  }: { title: string; romId: number; syncing?: boolean; preparing?: string | null; companion?: boolean; canQuit?: boolean } = $props()
  const off = onAction(() => true)
  onDestroy(off)
</script>

{#if companion && !preparing}
  <Companion {romId} {title} status={syncing ? 'Syncing your save with RomM…' : 'Now playing'} canQuit={canQuit && !syncing} />
{:else}
  <div class="playing">
    <div class="dot"></div>
    <div class="label">{syncing ? 'Saving' : preparing ? 'Getting ready' : 'Now playing'}</div>
    <h1>{title}</h1>
    <p>{syncing ? 'Syncing your save with RomM…' : preparing ? preparing : 'Romulus will be back when you quit the game.'}</p>
    {#if canQuit && !syncing}<CloseGame />{/if}
  </div>
{/if}

<style>
  .playing {
    position: fixed;
    inset: 0;
    z-index: 60;
    background: var(--bg);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    text-align: center;
    padding: 40px;
  }
  .dot {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: var(--accent);
    animation: pulse 1.6s ease-in-out infinite;
  }
  .label {
    color: var(--accent);
    font-size: 13px;
    font-weight: 800;
    letter-spacing: 0.18em;
    text-transform: uppercase;
  }
  h1 {
    margin: 0;
    font-size: 34px;
  }
  p {
    margin: 0;
    color: var(--muted);
  }
  @keyframes pulse {
    50% {
      opacity: 0.25;
    }
  }
</style>
