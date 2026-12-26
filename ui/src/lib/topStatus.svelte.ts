// Time, battery and the running download, for the interfaces' status corners. Create it
// while a component initialises.
import { onDestroy } from 'svelte'
import { api, type SystemStatus } from './api'
import { ANDROID } from './app'
import { clockText, look } from './look.svelte'
import { device, downloadCount } from './play.svelte'

export class TopStatus {
  now = $state(Date.now())
  sys = $state<SystemStatus | null>(null)
  readonly clock = $derived(clockText(this.now, look.clock))

  constructor() {
    const load = () => {
      if (look.status_bar && !ANDROID) api.systemStatus().then((s) => (this.sys = s), () => {})
    }
    load()
    let ticks = 0
    const t = setInterval(() => {
      this.now = Date.now()
      if (++ticks % 4 === 0) load()
    }, 15_000)
    onDestroy(() => clearInterval(t))
  }

  /** Battery percentage, when there is one to show. */
  get battery(): number | null {
    return look.status_bar ? (this.sys?.battery ?? null) : null
  }

  /** "2 · 40%", or empty when nothing downloads. */
  get downloads(): string {
    const n = downloadCount()
    if (!n) return ''
    const active = Object.values(device.downloads).find((d) => !d.queued && d.total)
    return `${n}${active ? ` · ${Math.floor((active.done / active.total) * 100)}%` : ''}`
  }
}
