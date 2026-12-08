<script lang="ts">
  // A tool in the console shells (Search, Settings, ...): a coloured icon on a rounded
  // square with its name underneath.
  import type { Tool } from '../../lib/shellData'
  import Icon from './Icon.svelte'

  let { tool, focused = false }: { tool: Tool; focused?: boolean } = $props()
</script>

<div class="tool" class:focused style:--hue={tool.hue}>
  <div class="square"><Icon name={tool.icon} size={44} /></div>
  <div class="label">{tool.label}</div>
</div>

<style>
  .tool {
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
  }
  .square {
    position: relative;
    width: 100%;
    aspect-ratio: 1;
    border-radius: 26px;
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--shell-frame);
    color: hsl(var(--hue) 70% 48%);
    box-shadow: 0 6px 16px rgb(0 0 0 / 0.35);
    transition: transform 160ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }
  .square::after {
    content: '';
    position: absolute;
    inset: -5px;
    border-radius: 30px;
    box-shadow: 0 0 0 4px var(--accent);
    opacity: 0;
    transition: opacity 140ms ease-out;
  }
  .focused .square {
    transform: scale(1.1);
  }
  .focused .square::after {
    opacity: 1;
  }
  .label {
    font-size: 15px;
    font-weight: 700;
    color: var(--text-2);
    white-space: nowrap;
  }
  .focused .label {
    color: var(--text);
  }
</style>
