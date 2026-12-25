// Picking several games in a list, to download them together ("Select several" in the
// Sort & filter menu). One pick at a time, kept while switching between systems.
import { SvelteSet } from 'svelte/reactivity'
import type { Action } from './input'

class Picker {
  on = $state(false)
  readonly ids = new SvelteSet<number>()

  start() {
    this.ids.clear()
    this.on = true
  }

  stop() {
    this.on = false
    this.ids.clear()
  }

  toggle(id: number) {
    if (!this.ids.delete(id)) this.ids.add(id)
  }

  /** Every one of `ids`, or none of them when all were picked already. */
  all(ids: number[]) {
    if (ids.every((i) => this.ids.has(i))) for (const i of ids) this.ids.delete(i)
    else for (const i of ids) this.ids.add(i)
  }

  get hints(): [Action, string][] {
    return [
      ['a', 'Select'],
      ...(this.ids.size ? ([['x', `Download ${this.ids.size}`]] as [Action, string][]) : []),
      ['select', 'All / none'],
      ['b', 'Cancel'],
    ]
  }
}

export const picker = new Picker()
