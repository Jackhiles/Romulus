// "Play on two screens": Romulus was started in Desktop Mode only to play one game, and
// goes back to Gaming Mode afterwards (src-tauri/src/two_screens.rs).
import { api, games } from './api'
import { device } from './play.svelte'

export const twoScreens = $state({
  /** The game; null when Romulus was started normally. */
  romId: null as number | null,
  title: '',
  /** starting: waiting for the displays and starting the game. over: going back. */
  phase: 'starting' as 'starting' | 'over',
  /** Why the game didn't start or stopped. */
  problem: '',
})

/** Play the game Romulus was started for, if there is one. */
export async function resumeTwoScreens() {
  const romId = await api.twoScreens.pending().catch(() => null)
  if (romId === null) return
  twoScreens.title = (await api.rom(romId).catch(() => null))?.title ?? 'The game'
  twoScreens.phase = 'starting'
  twoScreens.problem = ''
  twoScreens.romId = romId
  try {
    await api.twoScreens.check()
    device.playingTitle = twoScreens.title
    const r = await games.play(romId)
    if (r.state === 'conflict') twoScreensOver('Its save here and the one on RomM both changed. Press Play in Gaming Mode once and choose which to keep.')
  } catch (e) {
    twoScreensOver(String(e))
  }
}

/** The game ended, or didn't start: show the way back. */
export function twoScreensOver(problem = '') {
  if (twoScreens.romId === null) return
  twoScreens.problem = problem
  twoScreens.phase = 'over'
}

/** Stay in Desktop Mode. */
export function stayHere() {
  twoScreens.romId = null
  api.twoScreens.stay().catch(() => {})
}
