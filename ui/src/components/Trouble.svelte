<script lang="ts">
  // A game closed right after it was started: what probably went wrong, and the way to
  // fix it. A does the fix (or closes), B closes; nothing else gets through.
  import { onDestroy } from 'svelte'
  import type { TroubleReason } from '../lib/api'
  import { onAction } from '../lib/input'
  import { FIX_LABEL, firstFix } from '../lib/trouble'

  let {
    title,
    reasons,
    message = '',
    onfix,
    onclose,
  }: {
    title: string
    reasons: TroubleReason[]
    /** What the emulator said, for reports. */
    message?: string
    onfix: (r: TroubleReason) => void
    onclose: () => void
  } = $props()

  const fix = $derived(firstFix(reasons))
  const off = onAction(({ action }) => {
    if (action === 'a') {
      if (fix) onfix(fix)
      else onclose()
    } else if (action === 'b') onclose()
    return true
  })
  onDestroy(off)
</script>

<div class="scrim">
  <div class="box" role="alertdialog" aria-labelledby="trouble-title">
    <h2 id="trouble-title">{title} closed right away</h2>
    {#each reasons as r (r.text)}<p>{r.text}</p>{/each}
    {#if message}<p class="small">{message}</p>{/if}
    <div class="buttons">
      {#if fix?.fix}
        <button class="yes" tabindex="-1" onclick={() => onfix(fix)}><span class="btn a">A</span>{FIX_LABEL[fix.fix]}</button>
      {/if}
      <button tabindex="-1" onclick={onclose}><span class="btn b">B</span>Close</button>
    </div>
  </div>
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 55;
    background: var(--scrim);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .box {
    width: min(600px, 90vw);
    padding: 28px 30px 24px;
    border-radius: 18px;
    background: var(--surface-2);
    box-shadow: 0 20px 60px rgb(0 0 0 / 0.6);
  }
  h2 {
    margin: 0 0 12px;
    font-size: 22px;
  }
  p {
    margin: 0 0 12px;
    font-size: 17px;
    line-height: 1.45;
    color: var(--text-2);
  }
  .small {
    font-size: 13px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .buttons {
    display: flex;
    gap: 12px;
    margin-top: 20px;
  }
  button {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 11px 18px;
    border: 0;
    border-radius: 10px;
    background: rgb(var(--tint) / 0.1);
    color: var(--text);
    font-size: 16px;
    font-weight: 600;
    cursor: pointer;
  }
  .yes {
    background: var(--accent);
    color: #fff;
  }
</style>
