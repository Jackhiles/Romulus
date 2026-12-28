<script lang="ts" module>
  export type IconName =
    | 'home'
    | 'systems'
    | 'star'
    | 'deck'
    | 'tools'
    | 'search'
    | 'discover'
    | 'surprise'
    | 'downloads'
    | 'friends'
    | 'activity'
    | 'sync'
    | 'settings'
</script>

<script lang="ts">
  // Line icons for the console shells, drawn on a 24 px grid in the current colour.
  let { name, size = 24 }: { name: IconName; size?: number } = $props()
</script>

<svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true">
  {#if name === 'home'}
    <path d="M3.5 11 12 4l8.5 7M6 9.5V20h4.5v-5h3v5H18V9.5" />
  {:else if name === 'systems'}
    <path d="M7 8h10a4 4 0 0 1 4 4v1.5a3.5 3.5 0 0 1-6.2 2.2L14 15h-4l-.8.7A3.5 3.5 0 0 1 3 13.5V12a4 4 0 0 1 4-4z" />
    <path d="M7.5 10.5v3M6 12h3" />
    <circle cx="16" cy="11" r="0.9" class="fill" />
    <circle cx="18" cy="13" r="0.9" class="fill" />
  {:else if name === 'star'}
    <path d="m12 3.5 2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8L3.5 9.7l5.9-.9z" />
  {:else if name === 'deck'}
    <rect x="2.5" y="6.5" width="19" height="11" rx="3" />
    <rect x="7.5" y="9" width="9" height="6" rx="1" />
    <circle cx="5" cy="12" r="0.9" class="fill" />
    <circle cx="19" cy="12" r="0.9" class="fill" />
  {:else if name === 'tools'}
    <rect x="4" y="4" width="6.5" height="6.5" rx="1.8" />
    <rect x="13.5" y="4" width="6.5" height="6.5" rx="1.8" />
    <rect x="4" y="13.5" width="6.5" height="6.5" rx="1.8" />
    <rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.8" />
  {:else if name === 'search'}
    <circle cx="10.5" cy="10.5" r="6" />
    <path d="m15 15 5 5" />
  {:else if name === 'discover'}
    <circle cx="12" cy="12" r="8.5" />
    <path d="m15.5 8.5-2 5-5 2 2-5z" />
  {:else if name === 'surprise'}
    <rect x="4" y="4" width="16" height="16" rx="3.5" />
    <circle cx="8.5" cy="8.5" r="1.1" class="fill" />
    <circle cx="15.5" cy="8.5" r="1.1" class="fill" />
    <circle cx="12" cy="12" r="1.1" class="fill" />
    <circle cx="8.5" cy="15.5" r="1.1" class="fill" />
    <circle cx="15.5" cy="15.5" r="1.1" class="fill" />
  {:else if name === 'downloads'}
    <path d="M12 4v11m-4.5-4.5L12 15l4.5-4.5M5 19.5h14" />
  {:else if name === 'friends'}
    <circle cx="9" cy="8.5" r="3.5" />
    <path d="M2.5 19.5c0-3.6 2.9-6 6.5-6s6.5 2.4 6.5 6M15.5 5.3a3.5 3.5 0 0 1 0 6.4M18 14.2c2.1.9 3.5 2.8 3.5 5.3" />
  {:else if name === 'activity'}
    <path d="M5 19.5V13M10 19.5V8M15 19.5v-9M20 19.5V4.5" />
  {:else if name === 'sync'}
    <path d="M19.5 11A7.5 7.5 0 0 0 6 7.2M4.5 13A7.5 7.5 0 0 0 18 16.8" />
    <path d="M5.5 3.5v4h4M18.5 20.5v-4h-4" />
  {:else if name === 'settings'}
    <circle cx="12" cy="12" r="2.8" />
    <path
      d="M10.2 5.3L10.5 2.8L13.5 2.8L13.8 5.3L15.5 6.0L17.4 4.4L19.6 6.6L18.0 8.6L18.7 10.2L21.2 10.5L21.2 13.5L18.7 13.8L18.0 15.4L19.6 17.4L17.4 19.6L15.5 18.0L13.8 18.7L13.5 21.2L10.5 21.2L10.2 18.7L8.6 18.0L6.6 19.6L4.4 17.4L6.0 15.4L5.3 13.8L2.8 13.5L2.8 10.5L5.3 10.2L6.0 8.5L4.4 6.6L6.6 4.4L8.5 6.0z"
    />
  {/if}
</svg>

<style>
  svg {
    display: block;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .fill {
    fill: currentColor;
    stroke: none;
  }
</style>
