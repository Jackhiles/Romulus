// Menu sounds, synthesized (no audio files): a tick when the
// cursor moves, a rising blip to choose, a falling one to go back, a swish for tabs, a
// low buzz for errors and a chime when a game starts. Played from input.ts's dispatch,
// so every controller and keyboard action sounds the same on every screen.
// A sound pack (Settings → Sound) has files instead for some or all of them, by these names.
// Rust plays them: the AppImage's web view has no sound. The Web Audio API is used where
// Rust has no audio device (Android, plain browser).
import { invoke } from '@tauri-apps/api/core'
import type { Action } from './input'

export type Cue = 'move' | 'select' | 'back' | 'tab' | 'error' | 'launch'

export interface Note {
  /** Start, seconds after the cue begins. */
  at: number
  /** Length in seconds. */
  len: number
  /** Frequency in Hz, gliding to `to` when given. */
  freq: number
  to?: number
  wave: OscillatorType
  /** Peak level, 0-1, before the volume setting. */
  peak: number
}

/** The notes of each cue. Short and quiet: they play on every press. */
export const CUES: Record<Cue, Note[]> = {
  move: [{ at: 0, len: 0.035, freq: 1320, to: 1180, wave: 'sine', peak: 0.22 }],
  select: [
    { at: 0, len: 0.05, freq: 660, wave: 'triangle', peak: 0.3 },
    { at: 0.045, len: 0.08, freq: 990, wave: 'triangle', peak: 0.3 },
  ],
  back: [
    { at: 0, len: 0.05, freq: 740, wave: 'triangle', peak: 0.26 },
    { at: 0.045, len: 0.08, freq: 494, wave: 'triangle', peak: 0.26 },
  ],
  tab: [{ at: 0, len: 0.07, freq: 520, to: 880, wave: 'sine', peak: 0.24 }],
  error: [
    { at: 0, len: 0.09, freq: 196, wave: 'triangle', peak: 0.34 },
    { at: 0.1, len: 0.14, freq: 147, wave: 'triangle', peak: 0.34 },
  ],
  launch: [
    { at: 0, len: 0.12, freq: 523.25, wave: 'sine', peak: 0.26 },
    { at: 0.07, len: 0.12, freq: 659.25, wave: 'sine', peak: 0.26 },
    { at: 0.14, len: 0.12, freq: 783.99, wave: 'sine', peak: 0.26 },
    { at: 0.21, len: 0.3, freq: 1046.5, wave: 'sine', peak: 0.26 },
  ],
}

/** The cue for a controller action, or null for none. */
export function cueFor(action: Action): Cue | null {
  switch (action) {
    case 'up':
    case 'down':
    case 'left':
    case 'right':
      return 'move'
    case 'a':
    case 'x':
    case 'y':
    case 'start':
      return 'select'
    case 'b':
      return 'back'
    case 'lb':
    case 'rb':
    case 'lt':
    case 'rt':
      return 'tab'
    default:
      return null
  }
}

/** Held d-pad repeats fire every ~70 ms; tick at most this often (ms). */
export const REPEAT_GAP = 60
/** Repeats are quieter than single presses. */
export const REPEAT_LEVEL = 0.55

/** Decides whether a cue sounds now, and how loud (0 = not at all). */
export class Gate {
  private last = new Map<Cue, number>()

  level(cue: Cue, repeat: boolean, now: number): number {
    const prev = this.last.get(cue)
    if (repeat && prev !== undefined && now - prev < REPEAT_GAP) return 0
    this.last.set(cue, now)
    return repeat ? REPEAT_LEVEL : 1
  }
}

const settings = { on: true, volume: 50 }
const gate = new Gate()
let ctx: AudioContext | null = null
let master: GainNode | null = null

/** Apply the Sound settings (`menu_sounds`, `menu_sounds_volume` 0-100). */
export function applySounds(s: { menu_sounds?: boolean; menu_sounds_volume?: number }) {
  if (s.menu_sounds !== undefined) settings.on = s.menu_sounds
  if (s.menu_sounds_volume !== undefined) settings.volume = Math.min(100, Math.max(0, s.menu_sounds_volume))
}

/** Gain for a volume setting: perceived loudness is roughly logarithmic. */
export function volumeGain(volume: number): number {
  const v = Math.min(100, Math.max(0, volume)) / 100
  return v * v
}

function audio(): { ctx: AudioContext; out: GainNode } | null {
  if (!ctx) {
    const AC = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext
    if (!AC) return null
    try {
      ctx = new AC({ latencyHint: 'interactive' })
    } catch {
      return null
    }
    master = ctx.createGain()
    master.connect(ctx.destination)
  }
  // Web views may start the context suspended until input; ask again on every cue.
  if (ctx.state === 'suspended') ctx.resume().catch(() => {})
  return master ? { ctx, out: master } : null
}

/** Play a cue (unless menu sounds are off). `repeat` for held-button repeats. */
export function play(cue: Cue, repeat = false) {
  if (!settings.on || settings.volume === 0) return
  const level = gate.level(cue, repeat, performance.now())
  if (level === 0) return
  const gain = volumeGain(settings.volume) * level
  if (!native) {
    playWeb(cue, gain)
    return
  }
  const failed = () => {
    native = false
    playWeb(cue, gain)
  }
  invoke<boolean>('play_sound', { cue, notes: CUES[cue], gain }).then((ok) => ok || failed(), failed)
}

/** Rust plays the sounds, until it says it can't. */
let native = true

function playWeb(cue: Cue, gain: number) {
  const a = audio()
  if (!a) return
  const { ctx, out } = a
  out.gain.value = gain
  const t0 = ctx.currentTime + 0.005
  for (const n of CUES[cue]) {
    const osc = ctx.createOscillator()
    const env = ctx.createGain()
    const start = t0 + n.at
    const end = start + n.len
    osc.type = n.wave
    osc.frequency.setValueAtTime(n.freq, start)
    if (n.to) osc.frequency.exponentialRampToValueAtTime(n.to, end)
    // Quick attack, exponential fade: no clicks at either end.
    env.gain.setValueAtTime(0.0001, start)
    env.gain.exponentialRampToValueAtTime(n.peak, start + 0.004)
    env.gain.exponentialRampToValueAtTime(0.0001, end)
    osc.connect(env).connect(out)
    osc.start(start)
    osc.stop(end + 0.02)
  }
}
