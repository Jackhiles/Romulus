<script lang="ts">
  // Top bar: screen title on the left; sync state, battery, network and the time on the
  // right.
  import { onDestroy } from 'svelte'
  import { api, type SystemStatus } from '../lib/api'
  import { ANDROID } from '../lib/app'
  import { ago } from '../lib/format'
  import { library } from '../lib/library.svelte'
  import { clockText, look } from '../lib/look.svelte'
  import { device, downloadCount } from '../lib/play.svelte'

  let { title, subtitle = '' }: { title: string; subtitle?: string } = $props()

  let now = $state(Date.now())
  let sys = $state<SystemStatus | null>(null)
  const loadSys = () => {
    if (look.status_bar && !ANDROID) api.systemStatus().then((s) => (sys = s), () => {})
  }
  loadSys()
  let ticks = 0
  const t = setInterval(() => {
    now = Date.now()
    // Battery and network every minute.
    if (++ticks % 4 === 0) loadSys()
  }, 15_000)
  onDestroy(() => clearInterval(t))
  const clock = $derived(clockText(now, look.clock))
</script>

<header>
  <div class="titles">
    <h1>{title}</h1>
    {#if subtitle}<span class="sub">{subtitle}</span>{/if}
  </div>
  <div class="right">
    <span class="sync" class:busy={library.refreshing}>
      {#if library.refreshing}
        <span class="spinner"></span>{library.progress || 'Syncing…'}
      {:else}
        Synced {ago(library.lastSync, now)}
      {/if}
    </span>
    {#if downloadCount()}
      {@const active = Object.values(device.downloads).find((d) => !d.queued && d.total)}
      <span class="dl">⬇ {downloadCount()}{active ? ` · ${Math.floor((active.done / active.total) * 100)}%` : ''}</span>
    {/if}
    {#if look.status_bar && sys}
      {#if sys.network}
        <span class="icon" title={sys.network === 'wifi' ? 'Wi-Fi' : 'Wired network'}>
          {#if sys.network === 'wifi'}
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M2 9.5a15 15 0 0 1 20 0M5.5 13a10 10 0 0 1 13 0M9 16.5a5 5 0 0 1 6 0" />
              <circle cx="12" cy="19.5" r="1.4" class="fill" />
            </svg>
          {:else}
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M8 4h8v6h3v9H5v-9h3zM9 19v-3M12 19v-3M15 19v-3" />
            </svg>
          {/if}
        </span>
      {/if}
      {#if sys.battery !== null}
        <span class="battery" class:low={sys.battery <= 15 && !sys.charging}>
          <span class="cell"><span class="level" style:transform="scaleX({sys.battery / 100})"></span></span>
          {#if sys.charging}<span class="bolt">⚡</span>{/if}
          {sys.battery}%
        </span>
      {/if}
    {/if}
    {#if clock}<span class="clock">{clock}</span>{/if}
  </div>
</header>

<style>
  header {
    position: relative;
    z-index: 2;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    height: 64px;
    padding: 0 36px;
    flex: none;
  }
  .titles {
    display: flex;
    align-items: baseline;
    gap: 14px;
    min-width: 0;
  }
  h1 {
    margin: 0;
    font-family: var(--font-display);
    font-size: 15px;
    font-weight: 700;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub {
    color: var(--muted);
    font-size: 14px;
    white-space: nowrap;
  }
  .right {
    display: flex;
    align-items: center;
    gap: 22px;
    color: var(--muted);
    font-size: 14px;
    white-space: nowrap;
  }
  .sync {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .dl {
    color: var(--accent);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .icon {
    display: flex;
    color: var(--text-2);
  }
  svg {
    width: 20px;
    height: 20px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  svg .fill {
    fill: currentColor;
    stroke: none;
  }
  .battery {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--text-2);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .cell {
    position: relative;
    width: 24px;
    height: 12px;
    border: 2px solid currentColor;
    border-radius: 3px;
    padding: 1px;
  }
  .cell::after {
    content: '';
    position: absolute;
    right: -5px;
    top: 2px;
    width: 2px;
    height: 4px;
    border-radius: 0 1px 1px 0;
    background: currentColor;
  }
  .level {
    display: block;
    height: 100%;
    background: currentColor;
    border-radius: 1px;
    transform-origin: left;
  }
  .battery.low {
    color: var(--danger);
  }
  .bolt {
    font-size: 12px;
    margin-left: -2px;
  }
  .clock {
    color: var(--text);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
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
  /* Handheld theme: the right side sits in a white pill, like a console's status bar. */
  :global(:root[data-theme='handheld']) .right {
    padding: 7px 16px;
    border-radius: 999px;
    background: rgb(255 255 255 / 0.85);
    box-shadow: 0 2px 8px rgb(30 40 60 / 0.08);
  }
</style>
