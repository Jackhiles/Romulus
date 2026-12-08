<script lang="ts">
  // The "Showcase" shell's tab bar: coloured icons in a pill, LB and RB tabs on its corners.
  import { dispatch } from '../../lib/input'
  import Icon, { type IconName } from './Icon.svelte'

  let {
    tabs,
    index,
    label = '',
  }: { tabs: { icon: IconName; label: string; hue: number }[]; index: number; label?: string } = $props()
</script>

<div class="wrap">
  <div class="pill">
    <button class="tag lb" tabindex="-1" onclick={() => dispatch({ action: 'lb', repeat: false })}>LB</button>
    {#each tabs as t, i (t.label)}
      <div class="tab" class:on={i === index} style:--hue={t.hue} title={t.label}><Icon name={t.icon} size={30} /></div>
    {/each}
    <button class="tag rb" tabindex="-1" onclick={() => dispatch({ action: 'rb', repeat: false })}>RB</button>
  </div>
  {#if label}<div class="label">{label}</div>{/if}
</div>

<style>
  .wrap {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 20px;
    padding-top: 14px;
  }
  .pill {
    position: relative;
    display: flex;
    gap: 14px;
    padding: 6px 22px;
    border-radius: 999px;
    background: rgb(var(--shell-pill-rgb) / 0.9);
    border: 2px solid rgb(var(--tint) / 0.16);
  }
  .tab {
    width: 64px;
    height: 46px;
    border-radius: 16px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: hsl(var(--hue) 80% 68%);
    transition: transform 160ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }
  .tab.on {
    background: rgb(var(--tint) / 0.14);
    transform: scale(1.12);
  }
  .tag {
    position: absolute;
    top: -11px;
    padding: 1px 7px;
    border: 0;
    border-radius: 6px;
    background: var(--text);
    color: var(--bg);
    font-size: 11px;
    font-weight: 800;
    cursor: pointer;
  }
  .lb {
    left: 16px;
  }
  .rb {
    right: 16px;
  }
  .label {
    position: absolute;
    left: 56px;
    top: 30px;
    font-size: 14px;
    font-weight: 800;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--muted);
  }
  :global(:root[data-theme='handheld']) .tab {
    color: hsl(var(--hue) 70% 48%);
  }
</style>
