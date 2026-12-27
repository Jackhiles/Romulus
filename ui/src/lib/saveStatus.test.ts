import { describe, expect, it } from 'vitest'
import type { CloudSave, SaveSyncStatus } from './api'
import { saveBadge } from './saveStatus'

const base: SaveSyncStatus = {
  syncs: true, emulator: 'retroarch-mupen64plus_next', note: null, synced_at: '2026-12-27T00:00:00Z', pending: false, has_save: true,
}
const o = { here: 'PC', ago: () => '5 min ago' }
const cloud = (state: CloudSave['state']): CloudSave => ({ state, server_updated: null })

describe('saveBadge', () => {
  it('follows RomM once it has answered', () => {
    const kinds = (['synced', 'upload', 'download', 'conflict', 'none'] as const).map((s) => saveBadge(base, cloud(s), o).kind)
    expect(kinds).toEqual(['ok', 'up', 'down', 'warn', 'none'])
    expect(saveBadge(base, cloud('synced'), o)).toEqual({ kind: 'ok', label: 'Up to date', detail: 'Last synced 5 min ago' })
  })

  it('never says up to date without asking RomM', () => {
    expect(saveBadge(base, undefined, o).kind).toBe('busy')
    expect(saveBadge(base, 'offline', o).kind).toBe('off')
  })

  it('shows a waiting upload even offline', () => {
    const s = { ...base, pending: true }
    expect(saveBadge(s, undefined, o).kind).toBe('up')
    expect(saveBadge(s, 'offline', o)).toMatchObject({ kind: 'up', label: 'Waiting to upload' })
  })

  it('claims no last sync when there is no save on the device', () => {
    expect(saveBadge({ ...base, has_save: false }, 'offline', o).detail).toBe("RomM can't be reached.")
  })

  it('says why a game does not sync', () => {
    expect(saveBadge({ ...base, syncs: false, note: 'why' }, null, o)).toEqual({ kind: 'off', label: 'Not synced', detail: 'why' })
  })
})
