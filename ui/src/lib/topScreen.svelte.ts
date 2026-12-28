// Romulus on two displays: the screen with the controls says what is highlighted, and a
// second window on the big display ("top") shows that game or system large
// (components/TopScreen.svelte; the window itself: src-tauri/src/displays.rs).
import { emit, emitTo, listen } from '@tauri-apps/api/event'
import { untrack } from 'svelte'
import type { IconName } from '../components/shell/Icon.svelte'
import { api, type Rom, type Settings } from './api'
import { current } from './nav.svelte'
import { look } from './look.svelte'

/** Is this the window on the big display? */
export const IS_TOP: boolean =
  (window as any).__TAURI_INTERNALS__?.metadata?.currentWindow?.label === 'top' ||
  (import.meta.env.DEV && new URLSearchParams(location.search).has('top'))

export type TopTarget =
  | { kind: 'game'; romId: number; title: string }
  | { kind: 'system'; name: string; slug: string; count: number | null; covers: string[] }
  | { kind: 'tool'; name: string; note: string; icon: IconName; hue: number }

export interface TopMessage {
  target: TopTarget | null
  /** Covers for the wall behind everything. */
  wall: string[]
  look: Partial<Settings>
}

/** Holding a direction only shows the game it stops at. */
const REST = 140
/** How often to look for displays coming and going (ms). */
const LOOK_AGAIN = 4000

/** `on`: the big display shows the top screen, so this one has the two-screen interface
 *  (screens/DualHome.svelte). */
export const dual = $state({ on: false })

let target: TopTarget | null = null
let behind: string[] = []
let timer: ReturnType<typeof setTimeout> | undefined

function send() {
  if (!dual.on) return
  const { theme, accent, clock, reduce_motion, ui_mode, banners } = look
  const message: TopMessage = { target, wall: behind, look: { theme, accent, clock, reduce_motion, ui_mode, banners } }
  emitTo('top', 'top-show', message).catch(() => {})
}

/** Keep showing `get()` on the big display while the calling component is there. */
export function showOnTop(get: () => TopTarget | null | undefined) {
  $effect(() => {
    const t = get()
    if (!t) return
    untrack(() => {
      target = t
      clearTimeout(timer)
      timer = setTimeout(send, REST)
    })
  })
}

/** Put the covers of `get()` on the wall behind it, until another screen has its own. */
export function wallOnTop(get: () => string[]) {
  $effect(() => {
    const covers = get()
    if (!covers.length) return
    untrack(() => {
      behind = covers
      clearTimeout(timer)
      timer = setTimeout(send, REST)
    })
  })
}

/** A game as a target; nothing while there is none. */
export function game(rom: { id: number; title: string } | null | undefined): TopTarget | null {
  return rom ? { kind: 'game', romId: rom.id, title: rom.title } : null
}

/** Covers that fill the wall (8 columns, 4 rows). */
export const WALL = 32

/** Small covers for the wall. */
export function wall(roms: Rom[]): string[] {
  const out: string[] = []
  for (const r of roms) {
    if (r.cover_small) out.push(r.cover_small)
    if (out.length === WALL) break
  }
  return out
}

/** Open the second window if it can be used now, else close it. */
export async function checkTopScreen() {
  const name = current()?.name
  const want = !look.desktop && name !== undefined && name !== 'setup'
  dual.on = await api.topScreen(want).catch(() => false)
}

/** Keep doing that. For App.svelte. */
export function runTopScreen() {
  $effect(() => {
    void look.desktop
    void (current()?.name === 'setup')
    untrack(checkTopScreen)
    const again = setInterval(checkTopScreen, LOOK_AGAIN)
    // The window has loaded and asks what to show.
    const ready = listen('top-ready', () => {
      dual.on = true
      send()
    })
    return () => {
      clearInterval(again)
      ready.then((off) => off()).catch(() => {})
    }
  })
  // A changed theme or colour.
  $effect(() => {
    void [look.theme, look.accent, look.clock, look.reduce_motion, look.ui_mode, look.banners]
    untrack(send)
  })
}

/** For the second window: hear what to show. */
export function onTopShow(f: (m: TopMessage) => void) {
  listen<TopMessage>('top-show', (e) => f(e.payload))
    .then(() => emit('top-ready'))
    .catch(() => {})
}
