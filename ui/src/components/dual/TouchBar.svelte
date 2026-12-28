<script lang="ts">
  // The buttons along the bottom of the two-screen interface: big enough for a thumb, and
  // at the same time the controller hints. The main one (A) is in the middle and says what
  // it acts on.
  import { dispatch, type Action } from '../../lib/input'

  let {
    main,
    title = '',
    left = [],
    right = [],
  }: { main: string; title?: string; left?: [Action, string][]; right?: [Action, string][] } = $props()

  const LABEL: Partial<Record<Action, string>> = {
    a: 'A', b: 'B', x: 'X', y: 'Y', lb: 'LB', rb: 'RB', lt: 'LT', rt: 'RT', start: '☰', select: '⧉',
  }
  const press = (action: Action) => dispatch({ action, repeat: false })
</script>

{#snippet side(list: [Action, string][])}
  <div class="side">
    {#each list as [action, label] (action)}
      <button tabindex="-1" onclick={() => press(action)}><b>{LABEL[action]}</b><span>{label}</span></button>
    {/each}
  </div>
{/snippet}

<footer>
  {@render side(left)}
  <button class="main" tabindex="-1" disabled={!main} onclick={() => press('a')}>
    <b>A</b>
    <span class="text">
      <span class="do">{main}</span>
      {#if title}<span class="what">{title}</span>{/if}
    </span>
  </button>
  {@render side(right)}
</footer>

<style>
  footer {
    flex: none;
    height: 92px;
    display: flex;
    align-items: stretch;
    gap: 12px;
    padding: 0 16px 16px;
  }
  button {
    border: 0;
    font: inherit;
    color: var(--text);
    background: var(--surface-2);
    border-radius: 20px;
    box-shadow:
      inset 0 2px 0 rgb(255 255 255 / 0.1),
      0 4px 0 rgb(0 0 0 / 0.3);
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    cursor: pointer;
  }
  button:active {
    transform: translateY(3px);
  }
  .side {
    flex: 1;
    display: flex;
    gap: 12px;
  }
  .side button {
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: 3px;
    font-size: 15px;
    font-weight: 700;
    color: var(--text-2);
  }
  .side span {
    white-space: nowrap;
  }
  b {
    font-size: 14px;
    font-weight: 800;
    color: var(--muted);
  }
  .main {
    flex: 0 0 38%;
    min-width: 0;
    gap: 18px;
    background: var(--accent);
    color: var(--on-accent);
  }
  .main b {
    flex: none;
    width: 38px;
    height: 38px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    font-size: 19px;
    color: var(--accent);
    background: var(--on-accent);
  }
  .main:disabled {
    opacity: 0.45;
  }
  .text {
    min-width: 0;
    display: flex;
    flex-direction: column;
    text-align: left;
  }
  .do {
    font-size: 23px;
    font-weight: 800;
    line-height: 1.15;
  }
  .what {
    font-size: 15px;
    font-weight: 600;
    opacity: 0.9;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
