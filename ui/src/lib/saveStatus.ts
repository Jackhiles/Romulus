// The save indicator on a game's page: one short label, like Steam's cloud status, and a
// sentence that says what happens next.
import type { CloudSave, SaveSyncStatus } from './api'

/** RomM's name for a save slot, for people. */
export function slotName(slot: string | null): string {
  if (!slot) return 'No slot'
  return slot === 'autosave' ? 'Autosave' : slot
}

export type SaveKind = 'ok' | 'up' | 'down' | 'warn' | 'none' | 'off' | 'busy'

export interface SaveBadge {
  kind: SaveKind
  label: string
  detail: string
}

/**
 * `cloud` is the comparison with RomM: undefined while asking, 'offline' when RomM
 * couldn't be reached. Until it is there, the device's own notes decide.
 */
export function saveBadge(
  s: SaveSyncStatus,
  cloud: CloudSave | 'offline' | null | undefined,
  o: { here: string; ago: (iso: string) => string; syncing?: boolean },
): SaveBadge {
  if (o.syncing) return { kind: 'busy', label: 'Syncing', detail: 'Comparing your save with RomM…' }
  if (!s.syncs) return { kind: 'off', label: 'Not synced', detail: s.note ?? '' }

  const offline = cloud === 'offline'
  const local = s.pending ? 'upload' : s.has_save ? 'synced' : 'none'
  const state = cloud && !offline ? (cloud as CloudSave).state : local
  const last = s.synced_at && s.has_save ? `Last synced ${o.ago(s.synced_at)}` : ''

  switch (state) {
    case 'conflict':
      return {
        kind: 'warn',
        label: 'Conflict',
        detail: `This ${o.here} and RomM have different saves. You choose which to keep when you press Play.`,
      }
    case 'download':
      return { kind: 'down', label: 'Newer save on RomM', detail: 'It is restored when you press Play.' }
    case 'upload':
      return {
        kind: 'up',
        label: 'Waiting to upload',
        detail: offline
          ? `RomM can't be reached. Your save is on this ${o.here} and uploads later.`
          : `Your save on this ${o.here} uploads at the next library refresh, or when you play.`,
      }
  }
  // Without RomM's answer these are only what was true last time.
  if (offline) return { kind: 'off', label: "Can't check", detail: [`RomM can't be reached.`, last].filter(Boolean).join(' ') }
  const n = (cloud && !offline && (cloud as CloudSave).elsewhere) || 0
  const more = n ? `RomM has ${n} more save${n === 1 ? '' : 's'} in other slots.` : ''
  if (state === 'none')
    return { kind: 'none', label: 'No save yet', detail: more || 'Your save uploads to RomM after you play.' }
  if (cloud === undefined) return { kind: 'busy', label: 'Checking', detail: last }
  return { kind: 'ok', label: 'Up to date', detail: [last || 'Your save is the same on RomM.', more].filter(Boolean).join(' · ') }
}
