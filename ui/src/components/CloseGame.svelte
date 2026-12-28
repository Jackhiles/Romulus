<script lang="ts">
  // How to leave a game in Desktop Mode, where Steam's menu isn't there to do it. The
  // button is for touch, and asks once more: a hand on the display must not end a game.
  import { onDestroy } from 'svelte'
  import { api } from '../lib/api'
  import { toast } from '../lib/toast.svelte'

  let step = $state<'idle' | 'sure' | 'closing'>('idle')
  let timer: ReturnType<typeof setTimeout> | undefined
  onDestroy(() => clearTimeout(timer))

  function press() {
    clearTimeout(timer)
    if (step === 'sure') {
      step = 'closing'
      api.running.close().catch((e) => toast(String(e), 'error'))
      // Still here: it can be tried again.
      timer = setTimeout(() => (step = 'idle'), 12_000)
    } else if (step === 'idle') {
      step = 'sure'
      timer = setTimeout(() => (step = 'idle'), 4000)
    }
  }
</script>

<div class="close">
  <p>Hold <b>View</b> + <b>Menu</b> to close the game</p>
  <button tabindex="-1" class:sure={step === 'sure'} onclick={press}>
    {step === 'idle' ? 'Close game' : step === 'sure' ? 'Tap again to close' : 'Closing…'}
  </button>
</div>

<style>
  .close {
    margin-top: 22px;
  }
  p {
    margin: 0 0 12px;
    font-size: 16px;
    color: var(--muted);
  }
  b {
    color: var(--text);
  }
  button {
    min-width: 220px;
    min-height: 56px;
    border: 0;
    border-radius: 14px;
    font: inherit;
    font-size: 17px;
    font-weight: 700;
    color: var(--text);
    background: rgb(var(--tint) / 0.14);
  }
  .sure {
    color: #fff;
    background: var(--danger);
  }
</style>
