<script lang="ts">
  // Both the ROM and a recomp of a game are here: which one does Play start? Asked once; the
  // game's menu changes it later. Nothing else gets through while it is open.
  import { onDestroy } from 'svelte'
  import { onAction } from '../lib/input'

  let {
    title,
    name,
    onchoose,
    oncancel,
  }: { title: string; name: string; onchoose: (w: 'recomp' | 'emulator') => void; oncancel: () => void } = $props()

  const off = onAction(({ action }) => {
    if (action === 'a') onchoose('recomp')
    else if (action === 'x') onchoose('emulator')
    else if (action === 'b') oncancel()
    return true
  })
  onDestroy(off)
</script>

<div class="scrim">
  <div class="box" role="alertdialog" aria-labelledby="recomp-title">
    <h2 id="recomp-title">How do you want to play {title}?</h2>
    <p>
      {name} is a native PC version, which often runs better than an emulator. It has its own saves: the ones from the
      emulator don't carry over. Romulus remembers what you pick, and you can change it in the game's menu.
    </p>
    <div class="buttons">
      <button class="main" tabindex="-1" onclick={() => onchoose('recomp')}><span class="btn">A</span>Recomp</button>
      <button tabindex="-1" onclick={() => onchoose('emulator')}><span class="btn">X</span>Emulator</button>
      <button tabindex="-1" onclick={oncancel}><span class="btn">B</span>Cancel</button>
    </div>
  </div>
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 50;
    background: var(--scrim);
    display: flex;
    align-items: center;
    justify-content: center;
    animation: fade 140ms ease-out;
  }
  .box {
    width: min(560px, 90vw);
    padding: 28px 30px 24px;
    border-radius: 18px;
    background: var(--surface-2);
    box-shadow: 0 20px 60px rgb(0 0 0 / 0.6);
  }
  h2 {
    margin: 0 0 10px;
    font-size: 22px;
  }
  p {
    margin: 0 0 22px;
    color: var(--text-2);
    line-height: 1.5;
  }
  .buttons {
    display: flex;
    gap: 14px;
    justify-content: flex-end;
  }
  button {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 18px;
    border: 0;
    border-radius: 10px;
    font: inherit;
    font-weight: 600;
    color: var(--text);
    background: rgb(var(--tint) / 0.08);
    cursor: pointer;
  }
  .main {
    background: var(--accent);
    color: #fff;
  }
  .btn {
    width: 22px;
    height: 22px;
    border-radius: 11px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 11px;
    font-weight: 800;
    background: rgb(0 0 0 / 0.3);
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
</style>
