import { beforeEach, describe, expect, it, vi } from 'vitest'

// Each `asset` call (a download) waits until the test answers it, so requests queue up
// behind the eight that may run at once. `asset_cached` finds only paths starting with
// "disk".
const pending = new Map<string, () => void>()
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args: { path: string }) =>
    cmd === 'asset_cached'
      ? Promise.resolve(args.path.startsWith('disk') ? `/cache/${args.path}` : null)
      : new Promise<string>((resolve) => pending.set(args.path, () => resolve(`/cache/${args.path}`))),
  convertFileSrc: (f: string) => `asset://${f}`,
}))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }))

async function fresh() {
  vi.resetModules()
  pending.clear()
  return import('./api')
}

const tick = () => new Promise((r) => setTimeout(r, 0))

/** Start eight slow downloads, so the next ones wait in the queue. */
async function fill(assetUrl: (p: string) => Promise<string>) {
  for (let i = 0; i < 8; i++) assetUrl(`busy${i}`)
  await tick()
}

async function answer(path: string) {
  await tick()
  pending.get(path)!()
  await tick()
}

describe('assetUrl', () => {
  beforeEach(() => pending.clear())

  it('keeps a request that a new tile wants after the first one scrolled away', async () => {
    const { assetUrl } = await fresh()
    await fill(assetUrl)
    let first = true
    const a = assetUrl('cover.png', () => first)
    // The tile scrolls away, and a new one for the same game comes back.
    first = false
    const b = assetUrl('cover.png', () => true)
    await answer('busy0')
    await answer('cover.png')
    await expect(b).resolves.toBe('asset:///cache/cover.png')
    await expect(a).resolves.toBe('asset:///cache/cover.png')
  })

  it('drops a request nobody wants any more', async () => {
    const { assetUrl } = await fresh()
    await fill(assetUrl)
    let alive = true
    const a = assetUrl('gone.png', () => alive).catch((e: Error) => e.message)
    alive = false
    await answer('busy0')
    await expect(a).resolves.toBe('cancelled')
    expect(pending.has('gone.png')).toBe(false)
  })

  it('moves a cover asked for again to the front of the queue', async () => {
    const { assetUrl } = await fresh()
    await fill(assetUrl)
    assetUrl('old.png')
    assetUrl('new.png')
    assetUrl('old.png')
    await answer('busy0')
    expect(pending.has('old.png')).toBe(true)
    expect(pending.has('new.png')).toBe(false)
  })

  it('answers a cover on disk at once, even with the queue full of downloads', async () => {
    const { assetUrl, assetUrlCached } = await fresh()
    await fill(assetUrl)
    await expect(assetUrl('disk/small.png')).resolves.toBe('asset:///cache/disk/small.png')
    expect(assetUrlCached('disk/small.png')).toBe('asset:///cache/disk/small.png')
    expect(pending.has('disk/small.png')).toBe(false)
  })
})
