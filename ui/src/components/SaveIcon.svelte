<script lang="ts">
  // The cloud beside a game's save status; its mark and colour follow the state.
  import type { SaveKind } from '../lib/saveStatus'

  let { kind, size = 24 }: { kind: SaveKind; size?: number } = $props()
  const marks: Record<SaveKind, string> = {
    ok: 'M8.7 13.4l2.3 2.3 4.4-4.6',
    up: 'M12 16.6v-6M9.4 12.8L12 10.2l2.6 2.6',
    down: 'M12 10v6M9.4 13.8L12 16.4l2.6-2.6',
    warn: 'M12 9.6v3.8M12 16.2v.1',
    none: 'M9.6 13.6h4.8',
    off: 'M4.5 4l15 16.5',
    busy: 'M8.8 13.6v.1M12 13.6v.1M15.2 13.6v.1',
  }
</script>

<svg class={kind} width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
  <path d="M7 19.2a4.7 4.7 0 0 1-.6-9.4 6 6 0 0 1 11.5 1.5A4 4 0 0 1 17.4 19.2z" />
  <path class="mark" d={marks[kind]} />
</svg>

<style>
  svg {
    flex: none;
    fill: none;
    stroke: var(--muted);
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .ok {
    stroke: var(--ok);
  }
  .up,
  .down {
    stroke: var(--accent);
  }
  .warn {
    stroke: var(--danger);
  }
  .busy .mark {
    animation: wait 1.2s ease-in-out infinite;
  }
  @keyframes wait {
    50% {
      opacity: 0.25;
    }
  }
</style>
