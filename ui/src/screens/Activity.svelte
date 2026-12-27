<script lang="ts">
  // Activity: your play stats (from the play log: this device plus RomM's history), who
  // is playing right now (RomM), and RomM's notifications. LB/RB switch tabs.
  import { onDestroy, untrack } from 'svelte'
  import Cover from '../components/Cover.svelte'
  import Footer from '../components/Footer.svelte'
  import Header from '../components/Header.svelte'
  import VirtualList from '../components/VirtualList.svelte'
  import { social, type FriendGame, type Activity, type PlayStats, type RommNotification, type TopGame } from '../lib/api'
  import { ago, playTime } from '../lib/format'
  import { friendTimes, playedBefore } from '../lib/friendList'
  import { openPlayed } from '../lib/friends.svelte'
  import { onAction, type Action } from '../lib/input'
  import { push, type ActivityTab, type Screen } from '../lib/nav.svelte'
  import { toast } from '../lib/toast.svelte'

  let { entry = $bindable() }: { entry: Screen } = $props()
  const e = $derived(entry as Extract<Screen, { name: 'activity' }>)

  const TABS: { id: ActivityTab; label: string }[] = [
    { id: 'play', label: 'Your play' },
    { id: 'now', label: 'Friends' },
    { id: 'news', label: 'Notifications' },
  ]
  let tab = $state<ActivityTab>(untrack(() => e.tab) ?? 'play')
  let index = $state(0)
  let rows = $state(1)
  $effect(() => {
    e.tab = tab
  })

  let stats = $state<PlayStats | null>(null)
  let now = $state<Activity[] | null>(null)
  let history = $state.raw<FriendGame[]>([])
  let nowError = $state<string | null>(null)
  let news = $state<RommNotification[] | null>(null)

  function load(t: ActivityTab) {
    if (t === 'play')
      social
        .playStats()
        .then((s) => (stats = s))
        .catch((err) => toast(String(err), 'error'))
    if (t === 'now') {
      nowError = null
      social
        .friendHistory()
        .then((h) => (history = h))
        .catch(() => {})
      // For comparing play time.
      if (!stats)
        social
          .playStats()
          .then((s) => (stats = s))
          .catch(() => {})
      social
        .activity()
        .then((a) => (now = a))
        .catch((err) => {
          now = []
          nowError = String(err)
        })
    }
    if (t === 'news')
      social
        .notifications()
        .then((n) => (news = n))
        .catch(() => (news = []))
  }

  $effect(() => {
    const t = tab
    untrack(() => {
      index = 0
      load(t)
    })
  })

  type Seen = { live: Activity } | { live: null; past: FriendGame }
  const people = $derived<Seen[]>([
    ...(now ?? []).map((a) => ({ live: a })),
    ...playedBefore(history, now ?? []).map((past) => ({ live: null, past })),
  ])
  const times = $derived.by(() => {
    const them = friendTimes(history).filter((t) => t.ms >= 60_000)
    if (!them.length || !stats) return []
    const you = { username: 'You', ms: stats.weeks.slice(-4).reduce((a, b) => a + b, 0) }
    return [you, ...them.slice(0, 4)]
  })

  const count = $derived(tab === 'play' ? (stats?.top.length ?? 0) : tab === 'now' ? people.length : (news?.length ?? 0))
  const unread = $derived(news?.filter((n) => !n.read_at).map((n) => n.id) ?? [])

  async function markAllRead() {
    if (!unread.length) return
    try {
      await social.markRead(unread)
      const at = new Date().toISOString()
      news = (news ?? []).map((n) => (n.read_at ? n : { ...n, read_at: at }))
    } catch (err) {
      toast(String(err), 'error', 6000)
    }
  }

  function openFocused() {
    if (tab === 'play') {
      const g = stats?.top[index]
      if (g) push({ name: 'detail', romId: g.id, siblings: stats!.top.map((x) => x.id) })
    } else if (tab === 'now') {
      const p = people[index]
      if (p) openPlayed(p.live ?? p.past)
    }
  }

  const off = onAction(({ action }) => {
    switch (action) {
      case 'lb':
      case 'rb': {
        const i = TABS.findIndex((t) => t.id === tab)
        tab = TABS[(i + (action === 'rb' ? 1 : -1) + TABS.length) % TABS.length].id
        return true
      }
      case 'up':
      case 'down':
        index = Math.min(Math.max(index + (action === 'down' ? 1 : -1), 0), Math.max(count - 1, 0))
        return true
      case 'a':
        openFocused()
        return true
      case 'x':
        if (tab === 'news') markAllRead()
        else load(tab)
        return true
    }
    return false
  })
  onDestroy(off)

  const hints = $derived.by<[Action, string][]>(() => {
    const h: [Action, string][] = [['rb', 'Tab']]
    if (tab !== 'news' && count) h.push(['a', 'Details'])
    if (tab === 'now') h.push(['x', 'Refresh'])
    if (tab === 'news' && unread.length) h.push(['x', 'Mark all read'])
    h.push(['b', 'Back'])
    return h
  })

  const peak = $derived(Math.max(1, ...(stats?.weeks ?? [])))

  function since(iso: string): string {
    const t = Date.parse(iso.endsWith('Z') || iso.includes('+') ? iso : `${iso}Z`)
    return isNaN(t) ? '' : ago(t / 1000)
  }
  const LEVEL: Record<string, string> = { success: 'ok', warning: 'warn', error: 'bad' }
</script>

<Header title="Activity" subtitle={TABS.find((t) => t.id === tab)?.label ?? ''} />
<nav class="tabs">
  <span class="bumper">LB</span>
  {#each TABS as t (t.id)}
    <span class="tab" class:on={t.id === tab}>
      {t.label}{#if t.id === 'news' && unread.length}<span class="count">{unread.length}</span>{/if}
    </span>
  {/each}
  <span class="bumper">RB</span>
</nav>

<main>
  {#if tab === 'play'}
    {#if stats}
      <div class="play">
        <section class="summary">
          <div class="stat"><b>{playTime(stats.total_ms, true)}</b><span>played in all</span></div>
          <div class="stat"><b>{playTime(stats.week_ms, true)}</b><span>last 7 days</span></div>
          <div class="stat"><b>{stats.games}</b><span>{stats.games === 1 ? 'game' : 'games'}</span></div>
          <div class="stat"><b>{stats.streak_days}</b><span>{stats.streak_days === 1 ? 'day' : 'days'} in a row</span></div>
          <div class="chart" aria-label="Play per week, last 12 weeks">
            {#each stats.weeks as w, i (i)}
              <div class="bar-slot" title={playTime(w)}>
                <div class="bar" class:current={i === stats.weeks.length - 1} style:transform="scaleY({w / peak})"></div>
              </div>
            {/each}
          </div>
          <div class="chart-label">12 weeks</div>
          {#if stats.systems.length}
            <div class="systems">
              {#each stats.systems as [name, ms] (name)}
                <div class="system"><span class="name">{name}</span><span>{playTime(ms)}</span></div>
              {/each}
            </div>
          {/if}
        </section>
        <section class="top">
          <h3>Most played</h3>
          {#if stats.top.length}
            <VirtualList items={stats.top} bind:index bind:rows rowHeight={72}>
              {#snippet row(g: TopGame, i: number, focused: boolean)}
                <div class="item" class:focused>
                  <span class="rank">{i + 1}</span>
                  <div class="thumb"><Cover path={g.cover_small} title={g.title} /></div>
                  <div class="text">
                    <div class="t">{g.title}</div>
                    <div class="d">{g.sessions} {g.sessions === 1 ? 'session' : 'sessions'} · last {ago(g.last_played)}</div>
                  </div>
                  <div class="side">{playTime(g.ms)}</div>
                </div>
              {/snippet}
            </VirtualList>
          {:else}
            <p class="empty">Play something: games you play here and on your other devices show up after a sync.</p>
          {/if}
        </section>
      </div>
    {/if}
  {:else if tab === 'now'}
    {#if times.length}
      <div class="times" title="Friends' time is what this device saw while Romulus was open">
        <span class="k">Last 4 weeks</span>
        {#each times as t (t.username)}<span><b>{t.username}</b> {playTime(t.ms, true)}</span>{/each}
        <span class="k">friends: as seen from here</span>
      </div>
    {/if}
    {#if now && people.length}
      <VirtualList items={people} bind:index bind:rows rowHeight={76}>
        {#snippet row(p: Seen, _i: number, focused: boolean)}
          {#if p.live}
          {@const a = p.live}
          <div class="item" class:focused>
            <div class="thumb"><Cover path={a.cover} title={a.rom_name} /></div>
            <div class="text">
              <div class="t">{a.rom_name}</div>
              <div class="d">
                {a.username}{a.here ? ' · this device' : a.device_type ? ` · ${a.device_type}` : ''} · {a.platform_name}
              </div>
            </div>
            <div class="side live">● {since(a.started_at).replace(' ago', '')}</div>
          </div>
          {:else}
            {@const g = p.past}
            <div class="item" class:focused>
              <div class="thumb"><Cover path={g.cover} title={g.rom_name} /></div>
              <div class="text">
                <div class="t">{g.rom_name}</div>
                <div class="d">{g.username} · {g.platform}{g.last_seen - g.started >= 60 ? ` · for ${playTime((g.last_seen - g.started) * 1000)}` : ''}</div>
              </div>
              <div class="side">{ago(g.last_seen)}</div>
            </div>
          {/if}
        {/snippet}
      </VirtualList>
    {:else if now}
      <p class="empty">{nowError ?? 'Nobody is playing right now.'}</p>
    {/if}
  {:else if news && news.length}
    <VirtualList items={news} bind:index bind:rows rowHeight={76}>
      {#snippet row(n: RommNotification, _i: number, focused: boolean)}
        <div class="item" class:focused class:read={!!n.read_at}>
          <span class="dot {LEVEL[n.level] ?? ''}"></span>
          <div class="text">
            <div class="t">{n.title ?? n.kind.replaceAll('_', ' ')}</div>
            {#if n.body}<div class="d">{n.body}</div>{/if}
          </div>
          <div class="side">{since(n.created_at)}</div>
        </div>
      {/snippet}
    </VirtualList>
  {:else if news}
    <p class="empty">No notifications from RomM.</p>
  {/if}
</main>
<Footer {hints} />

<style>
  .tabs {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 32px 12px;
  }
  .tab {
    padding: 6px 16px;
    border-radius: 999px;
    color: var(--muted);
    font-weight: 600;
  }
  .tab.on {
    background: var(--accent);
    color: #fff;
  }
  .bumper {
    font-size: 11px;
    font-weight: 800;
    padding: 2px 8px;
    border-radius: 6px;
    background: rgb(var(--tint) / 0.1);
    color: var(--muted);
  }
  .count {
    margin-left: 8px;
    padding: 0 7px;
    border-radius: 999px;
    background: var(--danger);
    color: #fff;
    font-size: 12px;
  }
  main {
    flex: 1;
    min-height: 0;
    padding: 0 24px;
    display: flex;
    flex-direction: column;
  }
  .times {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 6px 22px;
    padding: 0 24px 12px;
    font-size: 15px;
    color: var(--text-2);
  }
  .times .k {
    font-size: 13px;
    color: var(--muted);
  }
  .play {
    flex: 1;
    min-height: 0;
    display: flex;
    gap: 32px;
  }
  .summary {
    flex: none;
    width: 360px;
    display: grid;
    grid-template-columns: 1fr 1fr;
    align-content: start;
    gap: 14px;
    padding: 8px;
  }
  .stat {
    display: flex;
    flex-direction: column;
    padding: 14px 16px;
    border-radius: 14px;
    background: var(--surface-2);
  }
  .stat b {
    font-size: 24px;
  }
  .stat span {
    color: var(--muted);
    font-size: 13px;
  }
  .chart {
    grid-column: 1 / -1;
    height: 96px;
    display: flex;
    align-items: flex-end;
    gap: 6px;
    padding: 10px 12px 0;
  }
  .bar-slot {
    flex: 1;
    height: 100%;
    display: flex;
    align-items: flex-end;
  }
  .bar {
    width: 100%;
    height: 100%;
    border-radius: 4px 4px 0 0;
    background: rgb(var(--tint) / 0.25);
    transform-origin: bottom;
    transition: transform 300ms ease-out;
  }
  .bar.current {
    background: var(--accent);
  }
  .chart-label {
    grid-column: 1 / -1;
    margin-top: -8px;
    padding: 0 12px;
    color: var(--muted);
    font-size: 12px;
  }
  .systems {
    grid-column: 1 / -1;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 0 12px;
  }
  .system {
    display: flex;
    gap: 12px;
    justify-content: space-between;
    color: var(--text-2);
    font-size: 14px;
  }
  .system .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .system span:last-child {
    flex: none;
  }
  .top {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  h3 {
    margin: 8px 16px 0;
    font-size: 13px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .item {
    height: 100%;
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 0 16px;
    margin: 0 8px;
    border-radius: 10px;
  }
  .item.focused {
    background: var(--surface-2);
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  .item.read {
    opacity: 0.6;
  }
  .rank {
    width: 22px;
    text-align: right;
    color: var(--muted);
    font-weight: 700;
  }
  .thumb {
    flex: none;
    width: 44px;
    height: 58px;
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  .t {
    font-size: 17px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .d {
    color: var(--muted);
    font-size: 14px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .side {
    flex: none;
    color: var(--text-2);
    font-weight: 600;
    font-size: 14px;
  }
  .live {
    color: #4cc38a;
  }
  .dot {
    flex: none;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--accent);
  }
  .dot.ok {
    background: #4cc38a;
  }
  .dot.warn {
    background: #f5c451;
  }
  .dot.bad {
    background: var(--danger);
  }
  .empty {
    margin: 40px auto;
    max-width: 560px;
    text-align: center;
    color: var(--muted);
    line-height: 1.5;
  }
</style>
