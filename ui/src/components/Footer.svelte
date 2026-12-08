<script lang="ts">
  // Button hints for the current screen. Labels follow the Deck's Xbox-style layout.
  import type { Action } from '../lib/input'
  import { dispatch } from '../lib/input'

  let { hints }: { hints: [Action, string][] } = $props()

  const LABEL: Record<Action, string> = {
    a: 'A', b: 'B', x: 'X', y: 'Y', lb: 'LB', rb: 'RB', lt: 'LT', rt: 'RT',
    start: '☰', select: '⧉', up: '↑', down: '↓', left: '←', right: '→',
  }
</script>

<footer>
  {#each hints as [action, label] (action)}
    <button class="hint" tabindex="-1" onclick={() => dispatch({ action, repeat: false })}>
      <span class="btn btn-{action}">{LABEL[action]}</span>
      <span>{label}</span>
    </button>
  {/each}
</footer>

<style>
  footer {
    position: relative;
    z-index: 2;
    flex: none;
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 24px;
    height: 52px;
    padding: 0 32px;
    font-size: 14px;
    color: var(--muted);
  }
  .hint {
    display: flex;
    align-items: center;
    gap: 8px;
    background: none;
    border: 0;
    color: inherit;
    font: inherit;
    padding: 0;
    cursor: pointer;
  }
  .btn {
    min-width: 26px;
    height: 26px;
    padding: 0 6px;
    border-radius: 13px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 12px;
    font-weight: 700;
    background: #3a3f4b;
    color: #fff;
  }
  .btn-a { background: #3d8b40; }
  .btn-b { background: #c0392b; }
  .btn-x { background: #2e6fb7; }
  .btn-y { background: #c19a1c; }
  .btn-lb, .btn-rb, .btn-lt, .btn-rt { border-radius: 6px; }

  /* Console shells: the hints sit in a pill tucked into the bottom-right corner. */
  :global(:root[data-shell]) footer {
    align-self: flex-end;
    height: 46px;
    margin: 0 0 14px;
    padding: 0 32px 0 26px;
    gap: 20px;
    border-radius: 999px 0 0 999px;
    background: rgb(var(--shell-pill-rgb) / 0.82);
    border: 2px solid rgb(var(--tint) / 0.16);
    border-right: 0;
    color: var(--text);
    font-size: 15px;
    font-weight: 700;
  }
</style>
