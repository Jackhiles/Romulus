// Friends: everyone else on the RomM server who is playing right now. The backend looks
// every minute and says when one starts a game (as a toast, see play.svelte.ts).
import { listen } from '@tauri-apps/api/event'
import { social, type Activity } from './api'
import { byFriend } from './friendList'
import { push } from './nav.svelte'
import { toast } from './toast.svelte'

export const friends = $state({ playing: [] as Activity[] })

const take = (list: Activity[]) => (friends.playing = byFriend(list))

/** Follow who is playing (once, at start). */
export function initFriends() {
  listen<Activity[]>('friends', (e) => take(e.payload)).catch(() => {})
  social.friends().then(take, () => {})
}

/** Open the game someone is playing, in this library. */
export function openPlayed(a: Pick<Activity, 'rom_id' | 'rom_name' | 'in_library'>) {
  if (a.in_library) push({ name: 'detail', romId: a.rom_id })
  else toast(`${a.rom_name} isn't in your library.`)
}

export function showFriends() {
  push({ name: 'activity', tab: 'now' })
}
