<script lang="ts">
  // Top bar of the console shells: two pills tucked into the top corners. Left: the
  // screen's title and sync state. Right: downloads, time, date and battery. Each pill can
  // carry a small tab naming the trigger that does something from here (LT/RT).
  import { ago } from '../../lib/format'
  import { library } from '../../lib/library.svelte'
  import { TopStatus } from '../../lib/topStatus.svelte'

  let {
    title,
    subtitle = '',
    leftTag = '',
    rightTag = '',
  }: { title: string; subtitle?: string; leftTag?: string; rightTag?: string } = $props()

  const status = new TopStatus()
  const date = $derived(new Date(status.now).toLocaleDateString([], { month: '2-digit', day: '2-digit' }))
</script>

<div class="bar">
  <div class="pill left">
    {#if leftTag}<span class="tag">{leftTag}</span>{/if}
    <span class="title">{title}</span>
    <span class="sub">
      {#if library.refreshing}<span class="spinner"></span>{library.progress || 'Syncing…'}
      {:else if subtitle}{subtitle}
      {:else}Synced {ago(library.lastSync, status.now)}{/if}
    </span>
  </div>
  <div class="pill right">
    {#if rightTag}<span class="tag">{rightTag}</span>{/if}
    {#if status.downloads}
      <span class="dl">⬇ {status.downloads}</span>
      <span class="sep"></span>
    {/if}
    {#if status.clock}<span>{status.clock}</span><span class="sep"></span>{/if}
    <span class="muted">{date}</span>
    {#if status.battery !== null}
      <span class="sep"></span>
      <span class="battery" class:low={status.battery <= 15 && !status.sys?.charging}>
        {status.battery}%
        <span class="cell"><span class="level" style:transform="scaleX({status.battery / 100})"></span></span>
        {#if status.sys?.charging}<span class="bolt">⚡</span>{/if}
      </span>
    {/if}
  </div>
</div>

<style>
  .bar {
    position: relative;
    z-index: 3;
    flex: none;
    height: 72px;
    display: flex;
    justify-content: space-between;
    align-items: center;
    pointer-events: none;
  }
  .pill {
    position: relative;
    display: flex;
    align-items: center;
    gap: 14px;
    height: 46px;
    padding: 0 26px;
    background: rgb(var(--shell-pill-rgb) / 0.82);
    border: 2px solid rgb(var(--tint) / 0.16);
    font-size: 17px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    color: var(--text);
  }
  .left {
    border-left: 0;
    border-radius: 0 999px 999px 0;
    padding-left: 32px;
    max-width: 55%;
  }
  .right {
    border-right: 0;
    border-radius: 999px 0 0 999px;
    padding-right: 32px;
  }
  .tag {
    position: absolute;
    top: -12px;
    padding: 1px 7px;
    border-radius: 6px;
    background: var(--text);
    color: var(--bg);
    font-size: 11px;
    font-weight: 800;
  }
  .left .tag {
    right: 22px;
  }
  .right .tag {
    left: 22px;
  }
  .title {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--muted);
    font-size: 14px;
    font-weight: 500;
  }
  .muted {
    color: var(--muted);
  }
  .sep {
    width: 2px;
    height: 18px;
    background: rgb(var(--tint) / 0.25);
  }
  .dl {
    color: var(--accent);
  }
  .battery {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .battery.low {
    color: var(--danger);
  }
  .cell {
    position: relative;
    width: 24px;
    height: 13px;
    border: 2px solid currentColor;
    border-radius: 3px;
    padding: 1px;
  }
  .level {
    display: block;
    height: 100%;
    background: currentColor;
    border-radius: 1px;
    transform-origin: left;
  }
  .bolt {
    font-size: 12px;
    margin-left: -4px;
  }
  .spinner {
    width: 11px;
    height: 11px;
    border-radius: 50%;
    border: 2px solid var(--muted);
    border-top-color: var(--accent);
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
