// What to do about a game that closed right after it was started (pure, unit tested).
import type { TroubleFix, TroubleReason } from './api'

export const FIX_LABEL: Record<TroubleFix, string> = {
  bios: 'Get the BIOS from RomM',
  folders: 'Show folder access',
  storage: 'Free some space',
  redownload: 'Download it again',
  proton: 'Choose another Proton',
}

/** The surest reason Romulus can do something about. */
export function firstFix(reasons: TroubleReason[]): TroubleReason | undefined {
  return reasons.find((r) => r.fix)
}
