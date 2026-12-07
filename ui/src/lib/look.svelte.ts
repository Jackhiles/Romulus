// Appearance settings that apply everywhere: theme, highlight colour, clock, status bar
// and reduced effects. Applied as attributes on <html>; app.css does the rest.
import type { Accent, ClockFormat, Settings, Theme } from './api'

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
export const UI_SCALES = [90, 100, 110, 125, 150]

export const look = $state({
  theme: 'default' as Theme,
  accent: 'auto' as Accent,
  clock: 'auto' as ClockFormat,
  status_bar: true,
  reduce_motion: false,
})

export function applyLook(s: Partial<Settings>) {
  if (s.theme) look.theme = s.theme
  if (s.accent) look.accent = s.accent
  if (s.clock) look.clock = s.clock
  if (s.status_bar !== undefined) look.status_bar = s.status_bar
  if (s.reduce_motion !== undefined) look.reduce_motion = s.reduce_motion
  const root = document.documentElement
  root.dataset.theme = look.theme
  root.dataset.accent = look.accent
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
