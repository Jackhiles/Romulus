// Appearance settings that apply everywhere: interface (classic or console shell), theme,
// highlight colour, clock, status bar and reduced effects. Applied as attributes on
// <html>; app.css does the rest.
import { DEVICE } from './app'
import { api, type Accent, type ClockFormat, type Settings, type Status, type Theme, type UiMode } from './api'

export const THEMES: { id: Theme; label: string }[] = [
  { id: 'default', label: 'Dark' },
  { id: 'handheld', label: 'Handheld (light)' },
]
export const ACCENTS: { id: Accent; label: string }[] = [
  { id: 'auto', label: 'Theme' },
  { id: 'orange', label: 'Orange' },
  { id: 'blue', label: 'Blue' },
  { id: 'green', label: 'Green' },
  { id: 'purple', label: 'Purple' },
  { id: 'red', label: 'Red' },
  { id: 'pink', label: 'Pink' },
]
export const CLOCKS: { id: ClockFormat; label: string }[] = [
  { id: 'auto', label: 'System' },
  { id: '12h', label: '12-hour' },
  { id: '24h', label: '24-hour' },
  { id: 'off', label: 'Hidden' },
]
export const UI_MODES: { id: UiMode; label: string }[] = [
  { id: 'library', label: 'Library' },
  { id: 'classic', label: 'Classic' },
  { id: 'shelves', label: 'Shelves' },
  { id: 'showcase', label: 'Showcase' },
]
export const UI_SCALES = [90, 100, 110, 125, 150]

export const look = $state({
  theme: 'default' as Theme,
  accent: 'auto' as Accent,
  clock: 'auto' as ClockFormat,
  status_bar: true,
  reduce_motion: false,
  /** Games as on their console's menu, on the big display. */
  banners: true,
  ui_mode: 'library' as UiMode,
  /** Desktop mode can be used here: not in Gaming Mode or on Android. */
  can_desktop: false,
  desktop_mode: true,
  /** Desktop mode is on (a window with a launcher layout); otherwise Big Picture. */
  desktop: false,
})

/** Where Romulus runs, known before the first [`applyLook`]. */
export function setPlace(s: Pick<Status, 'gaming_mode' | 'platform'>) {
  look.can_desktop = !s.gaming_mode && s.platform !== 'android'
}

/** What messages call this device: "Deck", "device" (Android) or, in desktop mode, "computer". */
export function here(): string {
  return look.desktop ? 'computer' : DEVICE
}

/** Switch to Big Picture, the full-screen interface for controllers. */
export async function leaveDesktop() {
  await api.updateSettings({ desktop_mode: false })
  applyLook({ desktop_mode: false })
}

/** One of the console shells (with pills in the corners). */
export function isShell(mode: UiMode): boolean {
  return mode === 'shelves' || mode === 'showcase'
}

export function applyLook(s: Partial<Settings>) {
  if (s.theme) look.theme = s.theme
  if (s.accent) look.accent = s.accent
  if (s.clock) look.clock = s.clock
  if (s.status_bar !== undefined) look.status_bar = s.status_bar
  if (s.reduce_motion !== undefined) look.reduce_motion = s.reduce_motion
  if (s.banners !== undefined) look.banners = s.banners
  if (s.ui_mode) look.ui_mode = s.ui_mode
  if (s.desktop_mode !== undefined) look.desktop_mode = s.desktop_mode
  look.desktop = look.can_desktop && look.desktop_mode
  const root = document.documentElement
  root.dataset.theme = look.theme
  root.dataset.accent = look.accent
  root.dataset.ui = look.ui_mode
  root.toggleAttribute('data-shell', !look.desktop && isShell(look.ui_mode))
  root.toggleAttribute('data-desktop', look.desktop)
  root.toggleAttribute('data-reduce-motion', look.reduce_motion)
}

/** The top bar's clock text, or '' when hidden. */
export function clockText(t: number, format: ClockFormat): string {
  if (format === 'off') return ''
  const opts: Intl.DateTimeFormatOptions = { hour: 'numeric', minute: '2-digit' }
  if (format === '12h') opts.hour12 = true
  if (format === '24h') opts.hourCycle = 'h23'
  return new Date(t).toLocaleTimeString([], opts)
}

/** Next item of `list` after (d = 1) or before (d = -1) `id`, wrapping. */
export function cycle<T>(list: { id: T }[], id: T, d: 1 | -1): T {
  const i = list.findIndex((x) => x.id === id)
  return list[(i + d + list.length) % list.length].id
}
