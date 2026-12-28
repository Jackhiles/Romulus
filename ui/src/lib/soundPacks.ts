// Choosing a sound pack in Settings.
import type { SoundPacks } from './api'
import { CUES } from './sounds'

/** What the pack in use does, for the line under it. */
export function packNote(p: SoundPacks | null, name: string): string {
  if (!p) return ''
  const pack = p.packs.find((x) => x.name === name)
  if (name && !pack) return 'This pack is gone, so the built-in sounds are used'
  if (!p.packs.length) return 'Put folders with your own sounds in the sound packs folder to choose one'
  if (!pack) return `${p.packs.length} ${p.packs.length === 1 ? 'pack' : 'packs'} to choose from`
  if (p.broken.length) return `Can't play ${p.broken.join(', ')}`
  const all = Object.keys(CUES).length
  const parts = []
  if (pack.sounds) parts.push(pack.sounds === all ? 'all menu sounds' : `${pack.sounds} of ${all} menu sounds`)
  if (pack.music) parts.push('menu music')
  return `Has ${parts.join(' and ')}`
}

/** The pack after (or before) this one; the built-in sounds ('') come first. */
export function nextPack(p: SoundPacks, name: string, d: 1 | -1): string {
  const all = ['', ...p.packs.map((x) => x.name)]
  const i = Math.max(0, all.indexOf(name))
  return all[(i + d + all.length) % all.length]
}
