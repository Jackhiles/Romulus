// Recomps: native PC versions of games that RecompLauncher installs (Linux). A game can have
// one beside its ROM; this decides which of the two Play starts.
import type { InstallStatus, RecompStatus } from './api'

/** What Play does: start the recomp, use the emulator (or download for it), or ask which. */
export function playTarget(status: InstallStatus | null, recomp: RecompStatus | null | undefined): 'recomp' | 'emulator' | 'ask' {
  if (!recomp?.installed) return 'emulator'
  if (recomp.play_with) return recomp.play_with
  // They have separate saves, so with both here the player says which.
  return status?.state === 'installed' ? 'ask' : 'recomp'
}

/** The question whether a game file its recomp no longer needs can go. */
export function spareQuestion(title: string, name: string): string {
  return `${name} has kept what it needs from ${title}, so it runs and updates without the game file. Playing with the emulator needs the file, and you can download it from RomM again. Your saves stay.`
}

/** A sentence about the recomp for the game's page; empty when there is nothing to say. */
export function recompLine(recomp: RecompStatus | null | undefined, target: 'recomp' | 'emulator' | 'ask'): string {
  if (recomp?.installed) {
    return target === 'recomp'
      ? `${recomp.installed.name}, a native PC version. Its saves stay in RecompLauncher, apart from the emulator's.`
      : `Also here as a native PC version: ${recomp.installed.name}.`
  }
  if (recomp?.available) {
    const deck = recomp.available.on_deck ? ' Players run it on the Steam Deck.' : ''
    return `RecompLauncher has a native PC version: ${recomp.available.name}.${deck}`
  }
  return ''
}
