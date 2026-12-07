<script lang="ts">
  // Full-screen background: a tint for the current system plus, optionally, a dimmed
  // screenshot. Changes crossfade (opacity only; blur is too slow in WebKitGTK), and a
  // gradient keeps text readable on top.
  import { untrack } from 'svelte'
  import { look } from '../lib/look.svelte'

  let { src = null, hue = 220, strength = 0.3 }: { src?: string | null; hue?: number; strength?: number } = $props()

  let layers = $state<{ key: number; src: string | null; hue: number }[]>([])
  let next = 0

  $effect(() => {
    const s = src
    const h = hue
    untrack(() => {
      const top = layers[layers.length - 1]
      if (top && top.src === s && top.hue === h) return
      layers = [...layers.slice(-1), { key: next++, src: s, hue: h }]
    })
  })
</script>

<div class="backdrop" style:--strength={strength}>
  {#each layers as l (l.key)}
    <div class="layer" style:--hue={l.hue}>
      {#if l.src && !look.reduce_motion}<img class="img" src={l.src} alt="" decoding="async" />{/if}
    </div>
  {/each}
  <div class="shade"></div>
</div>

<style>
  .backdrop {
    /* Only the top screen is mounted, so one backdrop covers the whole window. */
    position: fixed;
    inset: 0;
    z-index: 0;
    overflow: hidden;
    background: var(--bg);
  }
  .layer {
    position: absolute;
    inset: 0;
    background: radial-gradient(ellipse 90% 70% at 75% 0%, hsl(var(--hue) 50% var(--glow-1)), transparent 70%),
      radial-gradient(ellipse 70% 60% at 0% 100%, hsl(var(--hue) 40% var(--glow-2)), transparent 70%), var(--bg);
    animation: fade 280ms ease-out;
    /* Own compositing layer: the list scrolling on top never repaints it. */
    will-change: opacity;
  }
  .img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: var(--strength);
  }
  .shade {
    position: absolute;
    inset: 0;
    will-change: transform;
    background:
      linear-gradient(to right, rgb(var(--bg-rgb) / 0.92) 0%, rgb(var(--bg-rgb) / 0.6) 45%, rgb(var(--bg-rgb) / 0.25) 100%),
      linear-gradient(to top, rgb(var(--bg-rgb) / 0.95) 0%, transparent 35%);
  }
  /* Handheld theme: a dotted grid over soft colour, like a console home menu. */
  :global(:root[data-theme='handheld']) .shade {
    background:
      radial-gradient(circle, rgb(255 255 255 / 0.9) 1.6px, transparent 2.2px) 0 0 / 22px 22px,
      linear-gradient(to right, rgb(var(--bg-rgb) / 0.9) 0%, rgb(var(--bg-rgb) / 0.55) 45%, rgb(var(--bg-rgb) / 0.2) 100%),
      linear-gradient(to top, rgb(var(--bg-rgb) / 0.95) 0%, transparent 35%);
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
</style>
