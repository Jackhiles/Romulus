// Is a controller being used right now? Desktop mode shows its button hints only then.
import { listen } from '@tauri-apps/api/event'

export const pad = $state({ active: false })

listen('pad', () => (pad.active = true)).catch(() => {})
if (typeof window !== 'undefined') window.addEventListener('pointermove', () => (pad.active = false))
