# Romulus architecture

Status: **Phase 1 built** (approved 2026-11-26). Phases 2-4 below are still plans.
`docs/DECK_CHECKLIST.md` lists what still needs checking on a real Deck.

## Overview

```
┌──────────────────────────── Tauri window (fullscreen, 1280×800) ───────────────────────────┐
│  ui/  Svelte 5 + TypeScript                                                                │
│   focus manager · virtual grid · screens · footer button hints · toasts                    │
│        ▲ events (gamepad, sync progress, download progress)        │ invoke() commands      │
└────────┼───────────────────────────────────────────────────────────┼───────────────────────┘
         │                                                           ▼
┌─────────────────────────────────── Rust core (src-tauri) ───────────────────────────────────┐
│ commands.rs   thin Tauri command layer: validates input, calls crates, maps errors         │
│                                                                                            │
│ romm-api      typed HTTP client (reqwest), auth/token refresh, paging, downloads          │
│ library-cache SQLite (sqlx), migrations, incremental refresh, FTS search, image cache     │
│ launcher      RetroDECK detection, ROM placement, flatpak launch, process watch, playtime │
│ sync          save/state/BIOS sync, per-system adapters, conflict engine, backups         │
│ updater       GitHub Releases self-update for the AppImage (KlikCore2 pattern)            │
│ input         gilrs gamepad reader, forwards normalized button events to the UI           │
│ platform      paths (XDG), credentials, logging, Steam shortcut (one, for Romulus itself) │
└────────────────────────────────────────────────────────────────────────────────────────────┘
```

A Cargo workspace keeps the modules apart. Each one is its own crate and can be tested
without Tauri:

```
Cargo.toml                 workspace
crates/romm-api/           no Tauri, no SQLite
crates/library-cache/      depends on romm-api types only
crates/updater/
crates/launcher/           (Phase 2)
crates/sync/               (Phase 3) pure conflict engine + IO adapters
src-tauri/                 app shell: commands, input, config, secrets, logging, steam
ui/                        Svelte app (Vite)
tools/mock-romm/           fake RomM server for development and end-to-end tests
docs/
```

## Frontend: Svelte 5

Recommendation: **Svelte 5** rather than React. It compiles to small, direct DOM updates
with no virtual-DOM diffing, which matters on WebKitGTK on the Deck's APU. It also has
fine-grained reactivity (runes), so moving focus across a 2,000-item grid re-renders two
tiles, not the grid.

- Routing: a small in-house screen stack (push/pop with B = back). No URL router.
- Grid: a custom virtualized grid. Only visible rows plus one row of overscan are in the
  DOM. Covers are requested for the visible index range, which the grid already knows, so
  no `IntersectionObserver` is needed.
- Desktop mode (`desktop_mode` in the config, on by default; `look.desktop` in the UI):
  outside Gaming Mode the window is never fullscreen (`Config::wants_fullscreen`) and
  `App.svelte` wraps the screens in `components/desktop/Shell.svelte` (tabs, a searchable
  sidebar of systems and games, a download bar). Home and the game lists have their own
  screens (`DesktopHome`, `DesktopGames`); the game page is `Detail.svelte` with
  `components/desktop/GamePage.svelte` as its layout; the other screens are shared with Big
  Picture. Button hints on the desktop pages show only while a controller is used
  (`lib/pad.svelte.ts`). Gaming Mode and Android always use Big Picture.
- Big Picture's look is `ui_mode` (Settings → Appearance): "library" (default), "classic",
  "shelves" or "showcase". Library is one screen for home and games: `Library.svelte` picks
  the system, `LibraryView.svelte` draws the systems rail (`lib/rail.ts`) and the games as
  covers or a list with details (Select; stored in `games_view` under `*`). The system
  shown is kept on the home entry (`entry.open`). It draws no backdrops, so scrolling stays
  cheap on the Deck. The others push a `games` screen from their home.
- Styling: plain CSS with custom properties. Animations limited to `transform` and
  `opacity`. No `backdrop-filter` or large blurs, which are expensive on WebKitGTK.

## Input

**Early warning (as requested):** the browser Gamepad API in **WebKitGTK** (the webview Tauri
uses on Linux) is the weakest part of this stack. It depends on how WebKitGTK was built
(libmanette), only reports after a user gesture in some versions, and has had bugs on
Linux. Bundling WebKitGTK in an AppImage makes this depend on the build machine.

Plan: **read the gamepad in Rust with `gilrs`** (evdev). In Gaming Mode, Steam Input exposes
the Deck as a virtual Xbox-style pad, which gilrs reads reliably. The Rust side sends
normalized events (`nav_up/down/left/right`, `a`, `b`, `x`, `y`, `lb`, `rb`, `lt`, `rt`,
`start`, `select`) with key repeat (300 ms delay, 80 ms rate) to the UI. The web Gamepad API
stays as a fallback behind a setting, and the keyboard maps to the same actions for
development.

Phase 1, task 1 is a spike that proves this on real Deck hardware before anything else
depends on it. If WebKitGTK rendering also turns out to be poor (scroll jank at 60 fps with
virtualization), I'll stop and report it, with alternatives (for example a native Rust UI).

Focus model: one `FocusManager` holds a tree of focus zones (header, grid, detail actions,
footer). Arrow moves inside a zone go by grid geometry. Moves across zones use explicit
neighbours, not DOM spatial guessing. The focused element scrolls into view with a short
eased animation.

## Data and cache (`library-cache`)

SQLite via `rusqlite` (bundled, with FTS5) at `~/.local/share/romulus/library-<hash of server
URL>.db`, WAL mode. One database per server. rusqlite was picked over sqlx: queries are
small and synchronous, run on `spawn_blocking`, and there is no async driver to set up.

Tables (first cut):
- `servers(id, url, user, romm_version, last_sync_at)`
- `platforms(id, server_id, slug, fs_slug, name, rom_count, logo_path, updated_at, json)`
- `roms(id, server_id, platform_id, name, sort_key, fs_name, size, cover_small, cover_large,
  updated_at, ra_id, json)` plus an FTS5 table on `name`, `alternative_names`
- `rom_files(rom_id, file_id, name, size, sha1)`
- `local_installs(rom_id, path, installed_at, size)` (Phase 2)
- `play_sessions(rom_id, start, end, duration_ms, uploaded)` (Phase 2)
- `sync_records(rom_id, kind, slot, file_name, local_hash, server_hash, server_id,
  synced_at)` (Phase 3)
- `play_log(rom_id, started, duration_ms, device_id)`: every play session, from this device
  and (through RomM's history) others, for play stats
- `meta(key, value)` for schema version and cursors

The full server JSON is kept in `json` so new fields do not need migrations until we filter
or sort on them. The games screens' filters (genre, region, players, rating) read it with
`json_extract` (library-cache `filter.rs`), so they work offline.

**Refresh** (background task, also on demand with a button):
1. `GET /api/platforms?updated_after=T`, then upsert.
2. `GET /api/roms?updated_after=T&limit=500` paged, then upsert in one transaction per page.
3. `GET /api/roms/identifiers` and `/api/platforms/identifiers`, then delete rows the server
   no longer lists.
4. Save the new cursor `T`: the newest `updated_at` the server returned, minus 10 minutes
   of overlap. Using the server's own timestamps means the Deck's clock doesn't matter;
   the overlap only causes a few rows to be written twice. The UI shows "Last synced 3 min
   ago".

The first sync of a big library pages 500 ROMs at a time and the UI fills in live. Later
refreshes usually move only a few rows.

**Images**: `~/.cache/romulus/covers/<hash of server path>.<ext>`. RomM's cover paths carry
`?ts=<updated_at>`, so a changed cover gets a new file. The Rust side fetches with the auth
header; the UI shows the file through Tauri's asset protocol. At most 8 requests run at
once, newest first, and requests for tiles that scrolled away are dropped. Rust retries a
network error, a 5xx or a server that hasn't started answering in 20 s (twice, with
backoff); a tile whose load still fails, or whose file was pruned, tries again a little
later. An LRU limit (default 4 GB; reading a cached file marks it used) prunes after each
sync. Then the small covers that aren't cached yet are downloaded in the background, three
at a time, up to 80% of the limit, pausing while a game runs or a ROM downloads, so the
grids find them on disk. RomM's `small` covers (about 130 KB, 0.5 to 8 s each from the
Deck) are already thumbnail size, so nothing is resized.

## RomM client (`romm-api`)

- `reqwest` with rustls, one shared client, gzip, 15 s connect timeout.
- Endpoints and types come from `docs/reference/romm-openapi-*.json` and are written by hand
  for only what we use (see `docs/ROMM_API.md`). A test checks that every path we call
  exists in the snapshot.
- Auth: device pairing first (`/api/auth/device/init` → QR + code on screen → poll
  `/api/auth/device/token`), password grant (`/api/token`) as fallback. 401 → one refresh
  attempt → re-login screen.
- Version gate: `/api/heartbeat` on connect. Below the minimum supported version, show a
  clear message instead of failing in odd ways.
- Tests run against a `wiremock` mock server with fixtures recorded from the OpenAPI
  schema.

## Launcher (Phase 2)

Built in `crates/launcher` (see its module docs); still to be checked on a real Deck.


- RetroDECK detection: read `paths` from
  `~/.var/app/net.retrodeck.retrodeck/config/retrodeck/retrodeck.json` (`roms_path`,
  `bios_path`, `saves_path`, `states_path`; checked on a Deck, see `docs/DECK_FINDINGS.md`).
  Fall back to `~/retrodeck`, then SD-card mounts under `/run/media/`. The user can
  override this in settings. Card labels contain spaces.
- Folder per platform: RomM `fs_slug` → RetroDECK system folder. Most names match; the
  mapping table covers the rest (`dc`→`dreamcast`, `ngc`→`gc`, `3ds`→`n3ds`), and platforms
  with no folder (`ps4`) can be browsed but not played. Windows (`win`) is Romulus' own:
  see Windows games below.
- Download to `<roms>/<system>/<file>.part`, resumable with HTTP Range if the server
  supports it, renamed on success, hash-checked against `rom_files.sha1` when present.
  `statvfs` checks free space first.
- Launch: `flatpak run net.retrodeck.retrodeck "<path>"` through `tokio::process`. Track
  the pid tree (the flatpak wrapper exits early, so watch `flatpak ps` / the
  `bwrap` child) and record a play session on exit.

### Windows games (`launcher::proton`)

- Platform slugs `win`/`windows` go in `<roms>/windows` (made if missing; RetroDECK has no
  emulator for it). After the download, zips are unpacked (paths outside the folder are
  skipped) and removed, and `choose_exe` picks the program: not an installer, runtime or
  tool (`unins*`, `setup`, `_CommonRedist/`, crash handlers, ...), named like the game if
  one is, the least deep, then the largest. The install record lists the unpacked files,
  so removing the game removes exactly those; files the game wrote stay.
- Proton builds: `steamapps/common/*/proton` in every Steam library
  (`libraryfolders.vdf`) and `compatibilitytools.d/*/proton`. Preferred: community builds
  (GE-Proton), then official numbered releases, then Experimental, newest first; the
  setting `proton` names another. A build whose `toolmanifest.vdf` has
  `require_tool_appid` runs inside that Steam Linux Runtime (found through its
  `appmanifest_<id>.acf`), as Steam does:
  `<runtime>/_v2-entry-point --verb=waitforexitandrun -- <proton> waitforexitandrun <exe>`;
  builds whose runtime isn't installed are skipped.
- Environment: `STEAM_COMPAT_DATA_PATH` = `<data>/proton/<rom id>` (one prefix per game,
  never deleted: Windows games keep their saves there), `STEAM_COMPAT_CLIENT_INSTALL_PATH`
  = Steam's folder, `STEAM_COMPAT_INSTALL_PATH` and the working folder = the exe's folder.
  From the Flatpak these go through `flatpak-spawn --env=... --directory=...`.
- Installer discs (`launcher::disc`): `.iso` and raw `.bin` (Mode 1/2, through a
  `.cue`) are read as ISO 9660 with Joliet names and unpacked into `<game>/<image name>/`;
  the images are removed. A `.windows-label` file gives the folder the disc's volume name
  in Wine. The install record lists the discs, and `launch` is the first disc's installer
  (`autorun.inf`'s `open=`, else `setup`/`install`/`autorun.exe`).
- Installing (Play while the prefix has no installed game; the game page says Install):
  `cmd /c reg add HKLM\Software\Wine\Drives /v d: /d cdrom` (which also makes the prefix),
  then `pfx/dosdevices/d:`, `e:`, ... link to the discs, then `D:\SETUP.EXE` runs, then
  `cmd /c exit` (Proton's `waitforexitandrun` waits for every program still running in
  the prefix first, so installers that hand over to another program are waited for).
  Start Menu folder windows the installer opens are closed all along: Proton would wait for them too.
  Programs new in `drive_c` (outside `windows`) go through `choose_exe`; the pick is
  stored in `<prefix>/romulus.json`. Later Plays run it, with the drive links refreshed.
  If the installer exits with 0 and adds nothing, `choose_on_disc` looks for a game that
  runs from the disc itself; after a failed installer the game stays uninstalled.
- Wine gives free letters to the PC's own drives (a USB stick or SD card becomes `d::` ->
  `/dev/sdd`) and deletes the `d:` link of such a letter on its next start if the drive
  isn't mounted. `link_drives` therefore removes the `d::` link too; Wine then moves the
  drive to another letter.
- Screen size (the game's menu; `screen` in `<prefix>/romulus.json`): old games that draw a
  fixed 640x480 picture run inside `gamescope -w 640 -h 480 -f -- <the command above>`,
  which enlarges it to the display. Per game, as modern games want the display's own size.
  Installers aren't scaled; without gamescope the game starts unscaled.
- Saves (`crates/launcher/src/winsaves.rs`): no sync, as RomM's saves are per emulator and a
  Wine prefix is not one. Instead they are backed up before and after playing (when they
  changed) and before the game is removed, to `backups/<game id>/<time>-<reason>/`. The
  save is the Windows user's folders and `ProgramData` (without caches), files elsewhere on
  `C:` and in the game's folder that changed since it was installed, and `user.reg`. Once a
  file counted it always does (`<prefix>/romulus-saves.json`). Unchanged files are hard
  links to the last backup. Restoring leaves files that the backup doesn't have alone.

## Two displays (`launcher::displays`, `src-tauri/src/displays.rs`)

Off by default (`second_display`). Only on the KDE desktop, where a client can't place its own
windows on Wayland: a script (`displays.kwin.js`) is loaded into KWin over D-Bus (`busctl`)
for as long as the game runs. It puts the game's window on one display and the emulator's
second window, or Romulus, on the other, and puts Romulus back when the game's windows close.
The device's own panel (`eDP`, `LVDS`, `DSI`) is the second display, else the one that isn't
the main one. Whenever Romulus comes to the front meanwhile (a touch does that), the script gives
the focus back to the game: Dolphin ignores the controller without it.

While browsing in Big Picture the UI asks `top_screen` every few seconds; with a second display
it opens a second window, `top` (same bundle; `main.ts` mounts `TopScreen.svelte` there). A
second copy of the script puts it on the big display and Romulus on the device's own. Screens
say what is highlighted with `showOnTop` (`ui/src/lib/topScreen.svelte.ts`), sent as the event
`top-show`, together with the covers for the wall behind it (`wallOnTop`). While that window is
open (`dual.on`) `App.svelte` mounts other screens on the device's own display: `DualHome` and
`DualGames` (a `TileWall` that scrolls sideways) and, inside `Detail`, `DualPage`. To see both in
a browser, run the mock and open `/?top` and `/?dual` in two windows.
The window takes no input. Closing the main window ends the app.

**Banners.** `crates/banner` reads what a 3DS shows for a game on its menu from the game's file
(ExeFS `banner`): the CGFX model with its textures and movement, and the CWAV tune as WAV. The
common part and one language's are put together. `game_banner` sends it as one binary message
(`Banner::picture`), empty when there is none (then the box is shown). `ui/src/lib/banner.ts` draws it
with WebGL: each material's six texture combiners become a fragment shader. Lighting is only
approximate, and all banners share one canvas. A Wii game's `opening.bnr` is taken out of
the disc by RetroDECK's `dolphin-tool` (`launcher::wii`, a quarter of a second) and kept in the
cache folder `banners`; its layout (BRLYT, BRLAN, TPL) becomes a `Layout`, drawn by
`ui/src/lib/channel.ts`, without texts and distortions and without the quarter that the Wii
Menu's buttons cover. A Wii U game's `bootTvTex.tga` is a `Layout` of one picture, read from the
ZArchive. `banner_tune` plays the tune once, never over a
game's own music. `BANNER_GAMES=/folder BANNER_OUT=/folder cargo test -p banner -- --ignored`
reads real games and keeps the results; `/?top&banner=<address of a .scene file>` shows one with
the mock.

**Sound packs.** `crates/music/src/pack.rs` lists the folders in `sound-packs` and decodes the
chosen one's files; they are only read as sound. The UI names the cue with its synthesized
notes (`play_sound`), and `music::Player` plays the pack's file when there is one. Menu music is
a layer of its own under a game's music and tunes: the music thread pauses it while something
else plays, a game runs (`AppState::playing`) or another program has the focus
(`AppState::away`; in Gaming Mode `front.rs` asks gamescope which window is shown), and goes on where it was.

DS games (RetroArch with DeSmuME or melonDS) have both screens in one window. When the big
display is directly above the device's own, that window is stretched over the border of the two,
so each has one screen; otherwise it is played like any other game. KWin keeps full screen
windows above it, so Romulus is minimised and the top screen is a plain window meanwhile.

**In front.** The controller is read from evdev, so it is heard whichever window is used.
While another program is in front (`AppState::away`) presses are dropped, and a button still held
on coming back does nothing until it is let go.

**Controller.** In Desktop Mode Steam gives the gamepad only to windows it recognises as its
game, which excludes Wayland windows and Flatpak emulators; everything else gets the Desktop
layout (keyboard and mouse). `steam_input` runs `steam://forceinputappid/<SteamAppId>` while a
game runs or Big Picture has the focus, and gives the choice back afterwards.

Cemu (`open_pad`) and Azahar (`layout_option=4`) open the second window by a setting (and Cemu
fills the screen by `fullscreen`; done by KWin alone its menu bar stays). It is switched on
before the game; the old values are kept in `second-screen.json` and put back
after it, or at the next start after a crash. Both run as X11 programs then: Azahar crashes
with two windows on Wayland, and there every RetroDECK emulator has the same window class.
Tested in a virtual KWin (`kwin_wayland --virtual --output-count 2`) with both emulators.

KWin numbers its scripts by how many are loaded, so after one was unloaded a new one can get
another's number and D-Bus path. Scripts are therefore started with `start` on `/Scripting`, not
`run` on `/Scripting/Script<n>`; the latter left every second game on the wrong display.

`GameEvent::Started.companion` makes the UI show `Companion.svelte` instead of "Now playing",
with `GamePanel.svelte`. `Started.panel` says what the panel offers (`src-tauri/src/panel.rs`,
`launcher::controls`):

- Save states, menu, speed and screenshot are the keyboard shortcuts RetroDECK gives its
  emulators, pressed on a `/dev/uinput` keyboard once the game has the focus again. Not offered
  for emulators without them, nor when what they replace (states, or the save when loading) can't
  be located: it is copied to the backups first. A saved state is only reported once its file is there.
- Pause stops the game's processes (SIGSTOP), so it works for every emulator. They continue
  before any other control, before closing, and when Romulus ends.
- The volume is the system's, through `wpctl`.

### From Gaming Mode (`launcher::two_screens`, `src-tauri/src/two_screens.rs`)

gamescope drives one display. "Play on two screens" writes the game's id to
`two-screens.json`, a one-time autostart entry and its script, then runs
`steamosctl switch-to-desktop-mode` (`steamos-session-select plasma` on older SteamOS; on
newer ones that starts the X11 desktop). In Desktop Mode the
script starts Romulus through its Steam shortcut (`steam://rungameid`, from `SteamGameId`),
because Steam Input only serves what Steam started; after 90 s it starts Romulus directly.
Romulus takes the job (older than 10 minutes: ignored), waits for two displays and a
controller, and only then plays: without a controller the game could not be left. View + Menu
held for 1.5 s, or `close_game` from the UI, closes the game's windows through KWin, then
`flatpak kill` after 10 s. That works for every game started in Desktop Mode, where Steam's
menu is missing.
Afterwards `steamosctl switch-to-game-mode`, or logging out of Plasma if that did nothing.

Checked on a Deck (2026-12-27): about 25 s to the game, 10 s back.

## Windows (`sync::windows`, `src-tauri/src/pc.rs`)

Windows has no RetroDECK. `sync::windows` finds the installed emulators, picks one per system
(the first of its table that is installed; a RetroArch core counts when its DLL is there) and
fills the same `Dirs` as on the Deck, so save sync, states, BIOS and Continue are shared code.
Its commands use ES-DE's form (`%EMULATOR_PCSX2% -batch %ROM%`); `argv` turns one into
arguments without a shell. Games are in `Emulation\roms` when EmuDeck made it, else
`%USERPROFILE%\Romulus\roms`, with ES-DE's folder names; system folders are made on the first
download. Windows games run directly. The updater downloads the NSIS installer, checks its
SHA-256 and runs it on restart (a running program can't be replaced). CI builds and tests it on
`windows-latest`.

## Switch 2 (Lichii)

RetroDECK has no Switch 2 system, so like Windows games these run outside it.
`crates/launcher/src/lichii.rs` installs Lichii (stable GitHub release, SHA-256 checked) in
`<data>/emulators/lichii`, and Romulus starts it directly. Games go in `roms/switch-2/`,
which Romulus makes. Lichii comes from Eden, so `launcher::switch` (keys, firmware),
`eden::set_controls` (Deck controls) and `sync::eden` (saves) serve both. The keys and
firmware are the Switch's: `bios::ensure_switch_2` takes RomM's `switch-2` files, else copies
Eden's, else takes RomM's `switch` files, and never replaces any. Saves sync under the
emulator name `lichii`. On Android the player's own emulator app runs the games.

## Sync (Phase 3)

Built in `crates/sync` for RetroArch battery saves and PCSX2 folder memory cards (see the
crate docs and `docs/DECK_FINDINGS.md`). Slot `autosave`, the same naming as
decky-romm-sync. Save states, BIOS and other standalone emulators came later.

- `sync::pick`: saves in RomM's other slots. Using one backs up the device's save, puts it in
  place and leaves the record without a local fingerprint, so the next sync uploads it into
  `autosave` instead of reporting a conflict.
- `sync::ps2card`: reads a PCSX2 memory card file and copies its saves to a new folder card
  (`Romulus.ps2`), which syncs per game. The old card is only read; it and `PCSX2.ini` are
  copied to `backups/pcsx2-card/` first.
- `sync::resume`: Continue. RetroDECK takes an ES-DE command with `-e`, so it gets the game's
  own command plus the emulator's option for loading a state. RetroArch only loads states
  named `<game>.state<N>.entry` at start, so it gets a copy with N = 9901, removed after the
  game. A state that comes from RomM keeps its time, so that the newest can be told. The save
  is copied to `backups/<rom>/<stamp>-before-continue` first.

## Discord status

`crates/discord` talks to the Discord app on the same device over its local socket (a pipe on
Windows): a handshake with `DISCORD_APP_ID` (`src-tauri/src/app.rs`), then `SET_ACTIVITY` with
the game, system and start time. A thread connects only while a game runs and the setting
`discord` is on, sends the status again every 30 seconds (Discord may start or restart
meanwhile), and clears it and disconnects when the game ends. No sign-in is involved.
Discord loads cover art itself, so only covers from public sites are sent (`COVER_HOSTS`),
never an address of the user's RomM server or one with a query (ScreenScraper's can hold a
login). Without an app ID the setting is hidden. Android has no such socket.

## Recomps

`launcher::recomp` works with RecompLauncher, which installs native PC versions of console games
(Linux). Romulus only reads its `library.json` (what is installed) and `cache/pc-catalog.json` (what
there is, 20 MB, parsed once per version of the file). A catalog entry has the game's IGDB number and
console, as RomM does; without a number the titles decide. `CONSOLES` maps the consoles: a recomp of
the same game for another console is not offered.

`play_recomp` runs `RecompLauncher --play <id>`, the command of its own Steam shortcuts. RecompLauncher
touches `playing/<id>` while the game runs, which is how the play time leaves out its cloud sync and
set-up. Its processes outlive the game, so nothing may hold a pipe to them. In Gaming Mode Romulus isn't
told that another window is in front: it stays paused until RecompLauncher is gone.

What Play starts is kept per game (`meta`, `play_with:<rom>`), asked the first time when both the
ROM and a recomp are here (`ui/src/lib/recomp.ts`). A recomp's saves are RecompLauncher's; Romulus
doesn't sync or touch them.

`recomp::copy_use` tells whether a recomp still needs the game file it was set up from. Only
`prepare.keeps_copy` in its `recomplauncher.json`, with a finished build for the installed release, says
that it doesn't (the rule of RecompLauncher's own Free Up Space); anything unclear counts as needed.
Then Romulus asks after a session of a minute or more whether the file can go (event `spare`; "Keep" is
remembered in `meta`, `keep_rom:<rom>`), and the game's menu has "Free up space". It never removes one
unasked, and `remove_spare_rom` checks the rule again. Only files Romulus downloaded are removed.

## Keep ready, friends' history and failed starts

- `src-tauri/src/ready.rs` queues missing games of the chosen lists after each library sync.
  It leaves 5 GB free, skips finished games and games the player removed (cache meta
  `keep_ready_removed`, cleared by downloading the game again), and never removes anything.
- `friend_log` (cache table) holds what friends were seen playing: RomM has no endpoint for
  other users' history, only `GET /activity`. Checked every minute, every five during a game.
- `launcher::trouble` has the rules for why a game closed right away; `src-tauri/src/trouble.rs`
  collects the clues (the emulator's output, missing BIOS or game files). A run under 12
  seconds that ended normally is only reported when a rule matches.


- Pure, fully tested conflict engine:
  `decide(local: Option<FileState>, server: Option<FileState>, last_synced: Option<SyncRecord>) -> Action`
  where `Action ∈ {NoOp, Upload, Download, Conflict{..}}`. Rule: only one side changed
  since `last_synced` → that side wins; both changed → `Conflict` → ask the user. Before any
  overwrite, the losing copy goes to
  `~/.local/share/romulus/backups/<rom>/<timestamp>-<file>`. Nothing is ever deleted
  without a backup.
- RomM's `/api/sync/negotiate` is called and its operations are compared with our engine.
  Where they disagree, we take the safer action (back up and ask).
- `SaveAdapter` trait per system/emulator: where saves and states live, how they are named,
  which files belong to one game. First adapters: RetroArch cores (`saves/<system>/` and
  `states/<system>/` in RetroDECK), then PCSX2, Dolphin, PPSSPP, DuckStation, as needed.
- BIOS: `GET /api/firmware?platform_id=` → download → check md5/sha1 → copy into the bios
  folder (backing up any file it would replace) → per-platform ready/missing status.

## RetroAchievements sign-in

`sync::cheevos` reads (never writes) whether RetroArch (`retroarch.cfg`: `cheevos_enable`,
`cheevos_username` with a token or password), PCSX2 (`[Achievements]`) and DuckStation
(`[Cheevos]`) are signed in. The achievements page compares that with the RetroAchievements
account linked in RomM (cached as `ra_username` at each library sync) and says what to fix:
sign in with RetroDECK's Configurator, which logs in every emulator at once.

## Updater

Mirrors KlikCore2's `launcher/update.rs`:
- On start (and from settings), `GET https://api.github.com/repos/<owner>/Romulus/releases/latest`.
  If `tag_name` is newer than `CARGO_PKG_VERSION` (numeric major.minor.patch, leading `v`
  ignored) and the release has `Romulus-x86_64.AppImage`, show "Update available" with the
  release notes.
- Tags with a `-` (`v0.3.0-test1`) are published as pre-releases, which `releases/latest`
  never returns, so test builds do not reach users.
- Install: download to `<$APPIMAGE>.download`, reject a suspiciously small file, `chmod 755`,
  rename the running AppImage to `Romulus.old.AppImage`, rename the new file into place
  (rolling back if that fails), then restart. The `.old` copy is deleted on the next start.
  Also, unlike KlikCore2: the release workflow publishes a `.sha256` and the updater checks
  it.
- Only when `$APPIMAGE` is set. Dev builds (running from `target/`) never update.
- Uses the app's existing `reqwest` client instead of shelling out to `curl`.
- "What's new" after updating: fetch `releases/tags/v<version>` notes on first start of a
  new version.
- The release workflow is the same shape as KlikCore2's `release.yml`: on a `v*` tag, build on
  `ubuntu-22.04` (old glibc for SteamOS compatibility), test, `tauri build --bundles appimage`,
  rename to the asset name the updater expects, upload with `softprops/action-gh-release`.

(Tauri's own `tauri-plugin-updater` also supports AppImage, but it needs a signing key pair
and a `latest.json` manifest. The KlikCore2 approach is simpler and already proven on your
Deck, so it's the default. We can switch later if signed updates become important.)

## Android

The same app, built as an APK by `tools/android/build.sh` (CI job `android`; the release
workflow publishes `Romulus-android.apk` and its `.sha256`). `src-tauri/gen/android` is
generated on every build and not committed; what Romulus adds to Android is in
`src-tauri/plugins/android-host` (a Tauri plugin with a Kotlin half):

- **Storage**: `MANAGE_EXTERNAL_STORAGE` ("All files access"; `WRITE_EXTERNAL_STORAGE` on
  Android 10 and older). Games go in `<storage>/ROMs/<ES-DE system folder>`
  (`src-tauri/src/mobile.rs`); the system folder is made on the first download, as the
  ROMs folder starts empty. `config.retrodeck_roms` holds a non-default ROMs folder (an
  SD card).
- **Playing**: an `ACTION_VIEW` chooser with a `FileProvider` content URI. Romulus can't
  tell when the emulator exits, so there is no play time on Android.
- **Saves** (`crates/sync/src/android.rs`): RetroArch and PPSSPP only, as Android lets no
  app read another's `Android/data` folder. Synced on Play and when Romulus is shown again
  (`sync_saves`). RetroArch's settings can't be read, so its folder layout is read off
  `RetroArch/saves`; nothing is written until RetroArch has saved a game of that system.
  Save states don't sync on Android.
- **Updates**: the updater crate downloads `Romulus-android.apk` (checked against its
  `.sha256`) into the cache folder and the plugin hands it to the package installer
  (`REQUEST_INSTALL_PACKAGES`). Android only installs it over the old version when both
  are signed with the same key: the `ANDROID_KEYSTORE` (base64 .jks),
  `ANDROID_KEYSTORE_PASS` and `ANDROID_KEY_ALIAS` repository secrets, made
  once with `tools/android/make-key.sh`. Without them CI signs with a throwaway key and
  the release workflow's APK job fails.
- **Input**: the web view's Gamepad API (no gilrs on Android) and the keyboard; the
  plugin turns Android's back into the UI's B. The plugin keeps the activity landscape
  and hides the system bars.
- **Paths**: Tauri's path API (the app's private folders), so on Android the app state is
  created in `setup` instead of before the builder.
- Desktop-only code is behind `cfg(target_os = "android")`: gilrs, the keyring migration,
  rodio (music), Steam, the WebKitGTK renderer switch and RetroDECK detection.

## Steam integration

One shortcut for Romulus itself, added from settings ("Add Romulus to Steam"), using the
same binary `shortcuts.vdf` approach as KlikCore2's `steam_shortcuts.rs`: Steam must be
closed, artwork goes in `grid/`, and the shortcut points at `$APPIMAGE`. Per-game shortcuts
are a non-goal.

## Cross-cutting

- **Config**: `~/.config/romulus/config.toml` (server URL, RetroDECK path override, audio,
  update channel). `APP_NAME` / `APP_ID` constants in one place (`src-tauri/src/app.rs` and
  `ui/src/lib/app.ts`, generated from one source).
- **Secrets**: a token file with mode `0600` in the config dir. Checked on a Deck: KWallet
  only runs in Desktop Mode, so credentials stored there looked signed out in Gaming Mode.
  The `keyring` crate is kept only to move 0.1.0's keyring entries into the file.
- **Logging**: `tracing` + `tracing-appender`, daily rolling file in
  `~/.local/state/romulus/logs/`, level set in settings. "Copy debug info" copies version,
  SteamOS version, RomM version, RetroDECK paths and the last 200 log lines (tokens redacted)
  to the clipboard.
- **Errors**: `thiserror` in crates, mapped to user-facing messages at the command layer.

## Phase 1 task breakdown

Each task is one or more small commits. All done except the on-Deck spike (task 2), which
needs hardware: see `docs/DECK_CHECKLIST.md`.

1. **Scaffold**: Cargo workspace, Tauri 2 app, Svelte 5 + Vite + TS, lint/format (clippy,
   rustfmt, eslint, prettier), CI on push (test + build AppImage), `APP_NAME` constant.
2. **Deck spike (go/no-go)**: fullscreen window, gilrs input → UI events, a 2,000-tile
   virtual grid with dummy covers. Build an AppImage and run it in Gaming Mode. Check:
   controller works with Steam Input, 60 fps scrolling, startup time. *Report the result
   to you before going on.*
3. **Logging + config + paths** (XDG dirs, file logging, config load/save).
4. **romm-api crate**: heartbeat, device-pairing auth, password auth, token refresh, platforms,
   roms (paged, `updated_after`), identifiers, rom detail, cover fetch. Mock-server tests.
   Test that every path we call exists in the OpenAPI snapshot.
5. **Credential storage** (0600 file; see Secrets).
6. **library-cache crate**: schema + migrations, upserts, deletion by identifiers, cursor,
   FTS5 search, cover cache with LRU. Tests with an in-memory DB and the mock server.
7. **UI shell**: screen stack, FocusManager, footer button hints, toasts, theme.
8. **Screens**: Login (QR/code pairing + password fallback), Settings, Platform grid, Game
   grid (sort A–Z / recent), Game detail (cover, summary, metadata, screenshots), Search
   (on-screen-keyboard friendly: Steam's keyboard via Steam+X, plus letter-jump with the
   triggers using `char_index`).
9. **Background refresh** with "last synced" indicator and manual refresh (Y on platform
   screen).
10. **Updater** (KlikCore2 pattern) + release workflow publishing `Romulus-x86_64.AppImage`
    and its `.sha256`.
11. **Copy debug info** in settings.
12. **"Add Romulus to Steam"** (single shortcut).

Phase 1 is done when: a fresh Deck can install the AppImage, pair with RomM, browse and
search the whole library with the controller only, reopen to an instant cached view, and
update itself from a GitHub release.
