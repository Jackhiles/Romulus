<script lang="ts">
  // Shown around a game played on two screens: while it gets ready, and after it, with a
  // countdown back to Gaming Mode. A problem leaves more time to read it.
  import { onDestroy } from 'svelte'
  import { api } from '../lib/api'
  import { onAction } from '../lib/input'
  import { toast } from '../lib/toast.svelte'
  import { stayHere, twoScreens } from '../lib/twoScreens.svelte'

  let left = $state(0)
  let returning = $state(false)
  let timer: ReturnType<typeof setInterval> | undefined

  const over = $derived(twoScreens.phase === 'over')
  $effect(() => {
    if (!over) return
    left = twoScreens.problem ? 30 : 6
    timer = setInterval(() => {
      left--
      if (left <= 0) goBack()
    }, 1000)
    return () => clearInterval(timer)
  })

  async function goBack() {
    if (returning || !over) return
    clearInterval(timer)
    returning = true
    try {
      await api.twoScreens.return()
    } catch (e) {
      toast(String(e), 'error', 15000)
      stayHere()
    }
  }

  const off = onAction(({ action }) => {
    if (action === 'a') goBack()
    else if (action === 'b' && over && !returning) stayHere()
    return true
  })
  onDestroy(off)
</script>

<div class="two">
  <h1>{twoScreens.title}</h1>
  {#if !over}
    <p>Getting both screens ready…</p>
    <p class="big">Hold <b>View</b> + <b>Menu</b> to quit the game.</p>
  {:else if returning}
    <p>Going back to Gaming Mode…</p>
  {:else}
    {#if twoScreens.problem}<p class="problem">{twoScreens.problem}</p>{/if}
    <p>Back to Gaming Mode in {left} s</p>
    <div class="buttons">
      <button tabindex="-1" onclick={goBack}><span class="btn a">A</span>Go back now</button>
      <button tabindex="-1" onclick={stayHere}><span class="btn b">B</span>Stay on the desktop</button>
    </div>
  {/if}
</div>

<style>
  .two {
    position: fixed;
    inset: 0;
    z-index: 55;
    background: var(--bg);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    padding: 40px;
    text-align: center;
  }
  h1 {
    margin: 0;
    font-size: 34px;
    text-wrap: balance;
  }
  p {
    margin: 0;
    color: var(--muted);
    font-size: 18px;
  }
  .big,
  .problem {
    color: var(--text);
    font-size: 20px;
    max-width: 620px;
    line-height: 1.5;
  }
  .buttons {
    display: flex;
    gap: 12px;
    margin-top: 12px;
  }
  button {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 20px;
    border: 0;
    border-radius: 12px;
    background: var(--surface-2);
    color: var(--text);
    font: inherit;
    font-size: 17px;
  }
</style>
