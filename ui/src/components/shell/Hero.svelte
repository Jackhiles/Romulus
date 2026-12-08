<script lang="ts">
  // Top half of the "Showcase" shell: the focused thing's artwork (a screenshot, or its
  // system's colour), the corner pills, whatever the screen puts in `children` at the
  // bottom left, and the button hints in a pill at the bottom right. Artwork changes
  // crossfade (opacity only).
  import { untrack, type Snippet } from 'svelte'
  import type { Action } from '../../lib/input'
  import { look } from '../../lib/look.svelte'
  import Footer from '../Footer.svelte'
  import Bar from './Bar.svelte'

  let {
    src = null,
    hue = 250,
    title,
    subtitle = '',
    leftTag = '',
    rightTag = '',
    hints,
    children,
    aside,
  }: {
    src?: string | null
    hue?: number
    title: string
    subtitle?: string
    leftTag?: string
    rightTag?: string
    hints: [Action, string][]
    children?: Snippet
    aside?: Snippet
  } = $props()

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

<div class="hero">
  {#each layers as l (l.key)}
    <div class="layer" style:--hue={l.hue}>
      {#if l.src && !look.reduce_motion}<img src={l.src} alt="" decoding="async" />{/if}
    </div>
  {/each}
  <div class="shade"></div>
  <Bar {title} {subtitle} {leftTag} {rightTag} />
  <div class="content">{@render children?.()}</div>
  {#if aside}<div class="aside">{@render aside()}</div>{/if}
  <div class="hints"><Footer {hints} /></div>
</div>

<style>
  .hero {
    position: relative;
    flex: none;
    height: 52%;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }
  .layer {
    position: absolute;
    inset: 0;
    background: radial-gradient(ellipse 80% 90% at 70% 10%, hsl(var(--hue) 55% 34%), transparent 75%),
      linear-gradient(160deg, hsl(var(--hue) 40% 20%), hsl(var(--hue) 30% 8%));
    animation: fade 300ms ease-out;
    will-change: opacity;
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0.8;
  }
  .shade {
    position: absolute;
    inset: 0;
    background:
      linear-gradient(to top, rgb(0 0 0 / 0.75) 0%, transparent 55%),
      linear-gradient(to right, rgb(0 0 0 / 0.45) 0%, transparent 60%);
  }
  .content {
    position: relative;
    z-index: 2;
    margin-top: auto;
    padding: 0 56px 26px;
    max-width: 62%;
    color: #fff;
  }
  .aside {
    position: absolute;
    z-index: 2;
    right: 56px;
    top: 96px;
  }
  .hints {
    position: absolute;
    z-index: 3;
    right: 0;
    bottom: 0;
    display: flex;
    flex-direction: column;
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
</style>
