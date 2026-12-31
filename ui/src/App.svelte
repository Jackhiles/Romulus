<script lang="ts">
  import { forgetLists } from './lib/collections'
  import { onMount } from 'svelte'
  import TwoScreens from './components/TwoScreens.svelte'
  import { resumeTwoScreens, twoScreens, twoScreensOver } from './lib/twoScreens.svelte'
  import { checkTopScreen, dual, runTopScreen } from './lib/topScreen.svelte'
  import Playing from './components/Playing.svelte'
  import Toasts from './components/Toasts.svelte'
  import { api, onGame, syncSaves } from './lib/api'
  import { onAction, setWebGamepad } from './lib/input'
  import Shell from './components/desktop/Shell.svelte'
  import { applyLook, look, setPlace } from './lib/look.svelte'
  import { applySounds } from './lib/sounds'
  import { friends, initFriends } from './lib/friends.svelte'
  import { initLibrary, library, refresh } from './lib/library.svelte'
  import { back, current, nav, reset } from './lib/nav.svelte'
  import { answerSpare, device, fixTrouble, initDevice, loadInstalled } from './lib/play.svelte'
  import { size } from './lib/format'
  import { spareQuestion } from './lib/recomp'
  import { toast } from './lib/toast.svelte'
  import Detail from './screens/Detail.svelte'
  import Discover from './screens/Discover.svelte'
  import Manual from './screens/Manual.svelte'
  import Storage from './screens/Storage.svelte'
  import Games from './screens/Games.svelte'
  import { ANDROID, WINDOWS } from './lib/app'
  import Platforms from './screens/Platforms.svelte'
  import Search from './screens/Search.svelte'
  import AchievementsScreen from './screens/Achievements.svelte'
  import Backups from './screens/Backups.svelte'
  import States from './screens/States.svelte'
  import Saves from './screens/Saves.svelte'
  import Confirm from './components/Confirm.svelte'
  import Trouble from './components/Trouble.svelte'
  import Bios from './screens/Bios.svelte'
  import Downloads from './screens/Downloads.svelte'
  import Activity from './screens/Activity.svelte'
  import Settings from './screens/Settings.svelte'
  import DualGames from './screens/DualGames.svelte'
  import DualHome from './screens/DualHome.svelte'
  import Library from './screens/Library.svelte'
  import ShelvesGames from './screens/ShelvesGames.svelte'
  import ShelvesHome from './screens/ShelvesHome.svelte'
  import ShowcaseGames from './screens/ShowcaseGames.svelte'
  import ShowcaseHome from './screens/ShowcaseHome.svelte'
  import DesktopGames from './screens/DesktopGames.svelte'
  import DesktopHome from './screens/DesktopHome.svelte'
  import Setup from './screens/Setup.svelte'

  let ready = $state(false)
  if (!ANDROID && !WINDOWS) runTopScreen()
  let server = $state('')

  // Registered first, so it only sees what the screens leave alone.
  onAction(({ action }) => {
    if (action === 'b') return back()
    return false
  })

  function toSetup() {
    forgetLists()
    friends.playing = []
    reset({ name: 'setup' })
  }

  function signedIn() {
    reset({ name: 'platforms' })
    loadInstalled()
    refresh()
  }

  // Android doesn't say when an emulator is done: coming back to Romulus is the sign.
  if (ANDROID)
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'visible' && current()?.name !== 'setup') syncSaves().catch(() => {})
    })

  onMount(async () => {
    initLibrary(toSetup)
    initDevice()
    initFriends()
    onGame((e) => {
      if (e.stage === 'ended') twoScreensOver()
      else if (e.stage === 'failed') twoScreensOver(e.reasons?.length ? `${e.message}. Play it in Gaming Mode to see how to fix it.` : e.message)
    }).catch(() => {})
    try {
      const s = await api.status()
      server = s.server_url ?? ''
      library.lastSync = s.last_sync_at
      library.refreshing = s.refreshing
      const settings = await api.settings()
      setWebGamepad(settings.web_gamepad)
      setPlace(s)
      applyLook(settings)
      applySounds(settings)
      if (s.server_url && s.signed_in) {
        // Show the cache immediately, then sync in the background.
        reset({ name: 'platforms' })
        loadInstalled()
        // Which interface to draw depends on it; the window opens within moments.
        if (!ANDROID && !WINDOWS) await Promise.race([checkTopScreen(), new Promise((r) => setTimeout(r, 1500))])
        refresh()
        resumeTwoScreens()
      } else {
        toSetup()
      }
      ready = true

      const access = await api.folderAccess().catch(() => null)
      if (access?.read_only.length) {
        const names = access.read_only.map((f) => f.name).join(', ')
        toast(
          `Romulus can't write to ${WINDOWS ? 'its' : "RetroDECK's"} ${names} folder${access.read_only.length === 1 ? '' : 's'}${access.flatpak ? ' (the Flatpak has no access)' : ''}. See Settings → Library & account → Folder access.`,
          'error',
          10000,
        )
      }

      const notes = await api.whatsNew().catch(() => null)
      if (notes !== null) toast(`Updated to ${s.version}.`, 'info', 5000)
      if (settings.check_updates && s.updatable) {
        const r = await api.checkUpdate().catch(() => null)
        if (r) toast(`Version ${r.version} is available. Install it from Settings (☰) → System.`, 'info', 7000)
      }
    } catch (e) {
      ready = true
      toast(String(e), 'error')
      toSetup()
    }
  })

  const top = $derived(current())
</script>

{#snippet screens()}
  {#if top}
    <!-- The console shells (Settings → Appearance → Interface) replace the systems and
         games screens; everything else is shared. -->
    {#key nav.stack.length + ':' + top.name + (top.name === 'detail' ? top.romId : look.desktop && top.name === 'games' ? top.platformId : '') + ':' + look.ui_mode + ':' + look.desktop + ':' + dual.on}
      {#if top.name === 'setup'}
        <Setup initialServer={library.needsSignIn ? server : ''} ondone={signedIn} />
      {:else if top.name === 'platforms'}
        {#if look.desktop}
          <DesktopHome bind:entry={nav.stack[nav.stack.length - 1]} />
        {:else if dual.on}
          <DualHome bind:entry={nav.stack[nav.stack.length - 1]} />
        {:else if look.ui_mode === 'library'}
          <Library bind:entry={nav.stack[nav.stack.length - 1]} />
        {:else if look.ui_mode === 'shelves'}
          <ShelvesHome bind:entry={nav.stack[nav.stack.length - 1]} />
        {:else if look.ui_mode === 'showcase'}
          <ShowcaseHome bind:entry={nav.stack[nav.stack.length - 1]} />
        {:else}
          <Platforms bind:entry={nav.stack[nav.stack.length - 1]} />
        {/if}
      {:else if top.name === 'games'}
        {#if look.desktop}
          <DesktopGames bind:entry={nav.stack[nav.stack.length - 1]} />
        {:else if dual.on}
          <DualGames bind:entry={nav.stack[nav.stack.length - 1]} />
        {:else if look.ui_mode === 'library'}
          <Library bind:entry={nav.stack[nav.stack.length - 1]} />
        {:else if look.ui_mode === 'shelves'}
          <ShelvesGames bind:entry={nav.stack[nav.stack.length - 1]} />
        {:else if look.ui_mode === 'showcase'}
          <ShowcaseGames bind:entry={nav.stack[nav.stack.length - 1]} />
        {:else}
          <Games bind:entry={nav.stack[nav.stack.length - 1]} />
        {/if}
      {:else if top.name === 'detail'}
        <Detail romId={top.romId} siblings={top.siblings} surprise={top.surprise} start={top.start} />
      {:else if top.name === 'manual'}
        <Manual title={top.title} path={top.path} />
      {:else if top.name === 'storage'}
        <Storage />
      {:else if top.name === 'discover'}
        <Discover bind:entry={nav.stack[nav.stack.length - 1]} />
      {:else if top.name === 'search'}
        <Search bind:entry={nav.stack[nav.stack.length - 1]} />
      {:else if top.name === 'achievements'}
        <AchievementsScreen romId={top.romId} title={top.title} />
      {:else if top.name === 'backups'}
        <Backups />
      {:else if top.name === 'states'}
        <States romId={top.romId} title={top.title} />
      {:else if top.name === 'saves'}
        <Saves romId={top.romId} title={top.title} />
      {:else if top.name === 'activity'}
        <Activity bind:entry={nav.stack[nav.stack.length - 1]} />
      {:else if top.name === 'downloads'}
        <Downloads />
      {:else if top.name === 'bios'}
        <Bios />
      {:else if top.name === 'settings'}
        <Settings bind:entry={nav.stack[nav.stack.length - 1]} onsignout={toSetup} />
      {/if}
    {/key}
  {/if}
{/snippet}

<div class="app">
  {#if ready && top}
    {#if look.desktop && top.name !== 'setup'}
      <Shell>{@render screens()}</Shell>
    {:else}
      {@render screens()}
    {/if}
  {/if}
</div>
{#if device.playing !== null}<Playing title={device.playingTitle} syncing={device.syncing} preparing={device.preparing} romId={device.playing} companion={device.companion} canQuit={device.canQuit} />{/if}
{#if twoScreens.romId !== null && device.playing === null}<TwoScreens />{/if}
{#if device.trouble && device.playing === null && twoScreens.romId === null}
  <Trouble
    title={device.trouble.title}
    reasons={device.trouble.reasons}
    message={device.trouble.message}
    onfix={fixTrouble}
    onclose={() => (device.trouble = null)}
  />
{/if}
{#if device.spare && !device.trouble && device.playing === null && twoScreens.romId === null}
  <Confirm
    title="Remove the game file to free {size(device.spare.bytes)}?"
    message={spareQuestion(device.spare.title, device.spare.name)}
    confirm="Remove"
    cancel="Keep"
    unasked
    onconfirm={() => answerSpare(true)}
    oncancel={() => answerSpare(false)}
  />
{/if}
<Toasts />
