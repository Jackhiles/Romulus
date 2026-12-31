# Romulus

A fast, controller-first [RomM](https://github.com/rommapp/romm) client for the Steam Deck.
Browse your self-hosted RomM library from a fullscreen "big picture" app that is added to
Steam once, and (in later phases) download games on demand, launch them through RetroDECK,
and keep saves, states and BIOS in sync.

Status: **browsing, downloading, playing through RetroDECK and save sync work on a Deck.**
Saves sync for RetroArch systems (PS1 with SwanStation, N64, GBA, NDS, ...), PS1 with
DuckStation (interchangeable with SwanStation's), PS2 (PCSX2), PSP (PPSSPP), GameCube
and Wii (Dolphin) and Wii U (Cemu); save
states sync too, between devices using the same emulator. Your RomM collections and
Favourites show on the systems screen. BIOS files come from RomM; RetroAchievements
progress shows per game; games play their soundtrack (from RomM or your own music
folder). With RomM 5.5 or newer, games you send to the Deck from RomM's web interface
download by themselves (sign in with a pairing code for this; Romulus checks every minute). RomM's recommendations show as "Picked for you", and each game page
lists more games like it. Game lists filter by genre, players, region, rating and what is
on the Deck or not played yet (X). Activity (in Settings, or Tools in the console
layouts) has your play stats from every device, who is playing right now and RomM's
notifications; while you play, RomM shows the game as being played. Friends with an
account on your RomM server show on the home screen while they play, with a pop-up when
one starts a game; Settings → Library & account turns the pop-ups off, or hides what you
are playing. The same page has **Show games in Discord** (off at first): your Discord status
then shows the running game. Activity → **Friends** also lists what they played in the last four weeks and
compares play time, as far as this device saw it (RomM only shares who is playing right
now). **Continue** (Select on a game's page) starts a game from its newest save state, also
one made on another device; it works with RetroArch, PCSX2, DuckStation, PPSSPP and Dolphin.
**Keep ready** (Settings → Library & account) downloads the games in lists you choose (Now
playing, Backlog, Favourites, a RomM collection) by itself while they fit, and Storage can
remove the ones you marked finished. When a game closes right after it was started, Romulus
says what probably went wrong and offers the fix. With
[RecompLauncher](https://recomplauncher.com) installed (Linux and Steam Deck), a game's page also
shows its **recomp**, a native PC version that often runs better than an emulator: Play asks which
of the two to start and remembers it (Start → **Play with** changes it), and Start → **Native PC
version** opens RecompLauncher to install one. A recomp has its own saves, which stay in
RecompLauncher. When a recomp no longer needs the game file it was set up from, Romulus asks
whether to remove it (Start → **Free up space** does it later). Switch 2 games run in
Lichii, an experimental emulator that Settings → Saves, BIOS & emulators → **Switch 2
emulator** installs; it uses the same keys and firmware as the Switch. Windows games (RomM's
"PC (Microsoft Windows)" platform) download into a `windows` folder beside RetroDECK's
systems, zips are unpacked, and they run with Steam's Proton (GE-Proton if you have it,
else the newest Proton; pick one in Settings → Saves, BIOS & emulators). Install
"Proton Experimental" from Steam's library if you have none. Installer discs (`.iso`, or
`.bin`/`.cue`) are unpacked too; the game page then has an Install button that runs the
disc's installer once (the discs are CD drives D:, E:, ... for it), and Play starts what
it installed. An old game that shows as a small picture in a black screen can be enlarged:
on its page press Start and set **Screen size** to what it was made for, usually 640 × 480
(needs `gamescope`, which the Deck has). On a desktop (outside
Gaming Mode) Romulus opens in a window with a launcher layout for mouse and keyboard, with
**Settings** at the top right (or Ctrl+,); the
**Big Picture** button at the top switches to the controller interface, and Settings →
Appearance → **Desktop mode** switches back. Big Picture shows your systems on the left and
their games on the right, as covers or as a list with details (Select switches); other
looks are in Settings → Appearance. See
[docs/SPEC.md](docs/SPEC.md) for the plan and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
for how it works.

## Install on the Steam Deck

1. In Desktop Mode, download `Romulus-x86_64.AppImage` from the
   [latest release](https://github.com/Jackhiles/Romulus/releases/latest) into
   `~/Applications`, and make it executable (right-click → Properties → Permissions →
   "Is executable").
2. Start it, enter your RomM server address and approve the pairing code on your phone
   (or sign in with your username and password).
3. Settings (☰) → System → **Add to Steam**. This closes Steam, adds one shortcut (with its library
   artwork: capsule, banner, hero, logo and icon) and starts Steam again. Artwork you set
   yourself in Steam is kept; a shortcut added by an older version gets the missing
   images the next time Romulus starts.
4. Back in Gaming Mode, start Romulus from Non-Steam in your library. Use the default
   gamepad layout (or "Gamepad" in Steam Input); Romulus reads the controller directly.

Romulus updates itself: when a new release is out it shows a message on start, and you
install it from Settings.

## Other Linux desktops (CachyOS, Arch, Fedora, ...)

The AppImage and the Flatpak both work; RetroDECK must be installed as a Flatpak.

- **AppImage** (no sandbox, simplest): make it executable and run it. On Arch-based
  systems install `fuse2` first if it doesn't start.
- **Flatpak**: it can write to your home folder, `/mnt`, `/media` and `/run/media`. If
  RetroDECK's folders are somewhere else (another drive mounted elsewhere, or a symlink
  out of your home), Romulus warns on start that it can't write to them, and
  Settings → Library & account → **Folder access** copies the command that grants access, e.g.
  `flatpak override --user --filesystem="/data/retrodeck" io.github.jackhiles.romulus`.
  Run it, then restart Romulus.

## Windows

Download `Romulus-x86_64-setup.exe` from the releases and run it. It isn't signed, so Windows
may show "Windows protected your PC": **More info → Run anyway**. Romulus updates itself from
Settings.

There is no RetroDECK on Windows; Romulus uses the emulators you have. It finds RetroArch,
PCSX2, DuckStation, PPSSPP, Dolphin, Cemu, RPCS3 and Eden where their installers, Steam or
EmuDeck put them; ones without an installer can go in an `Emulators` folder beside the games
(`%USERPROFILE%\Romulus` unless you pick another drive). Settings → Saves, BIOS & emulators
lists what was found, and Play says what to install when something is missing. Windows games
run directly. Not on Windows yet: games on installer discs, PS Vita, Switch 2 and packed PS3
games.

## Two screens (Steam Deck with a TV or monitor)

In the Deck's **Desktop Mode** with a display connected, turn on Settings → Appearance →
**Second display**. Big Picture then becomes a two-screen home menu, like a dual-screen
handheld's. The Deck shows your games as large tiles that you flick through by touch or with the
controller: tap one to select it, and again (or **A**) to start it. Systems, collections and
tools have their own tabs, and **View** changes the tile size. The big display shows the
selected game's box, facts and achievements in front of a wall of your covers. 3DS, Wii
and Wii U games on this device show what their console's own menu does instead of the box, and
play its short tune: the moving 3D model of a 3DS game, the channel of a Wii game, the starting
picture of a Wii U game. Settings → Appearance → **Console menu banners** and Sound → **Console menu tunes** turn
that off. They are read from the game's file: a decrypted `.3ds`, `.cci`, `.cxi` or `.app`, any
Wii disc image RetroDECK's Dolphin opens, or a `.wua` or unpacked Wii U game (`.wux` and `.wud`
are encrypted). Games open on the big display. Wii U games show the GamePad on the Deck's
own screen and 3DS games the touch screen, so you can use them by touch. DS games are split,
the upper screen on the big display and the touch screen on the Deck, when the big display is
arranged directly above the Deck's in the desktop's display settings. For every other
game the Deck becomes a touch panel: pause, save and load a state, fast forward, the emulator's
menu, a screenshot, the volume, turning the Deck's screen dark and closing the game, next to how
long you have played and the achievements still to earn. It shows what the game's emulator can
do: pause, volume, dark screen and close work everywhere, save states in RetroArch, Dolphin,
PCSX2, DuckStation and PPSSPP. Whatever saving or loading a state could replace is copied to
Romulus' backups first.
*On, swapped* turns it around. This needs KDE Plasma 6, and Cemu or Azahar as the
emulator (RetroDECK's default for both).

To close a game in Desktop Mode, hold **View + Menu** for a second and a half, or tap **Close
game** on the Deck when Romulus is showing there.

From **Gaming Mode**, which can only use one display, the game's menu offers **Play on two
screens** for Wii U, 3DS and DS games when a display is connected. The Deck switches to Desktop Mode, plays the game over both displays and comes back
when you quit. Hold **View + Menu** to quit the game. Romulus has to be in your Steam library,
since Steam only passes the controller to what it starts there.

## Android (handhelds like the Retroid Pocket, AYN Odin, Anbernic)

1. Download `Romulus-android.apk` from the
   [latest release](https://github.com/Jackhiles/Romulus/releases/latest) and install it
   (Android asks you to allow installing apps from your browser or file manager).
2. Sign in as on the Deck. Settings → Library & account → **Storage access** → allow "All files access", so
   games can go in the shared `ROMs` folder (`ROMs/<system>`, the same layout ES-DE uses,
   so ES-DE and emulators find them). Settings → Library & account → **ROMs folder** switches to an SD card.
3. **Play** opens the game in the emulator you pick (Android's "open with").

Saves sync with RomM for **RetroArch** (its default `RetroArch/saves` folder) and **PPSSPP**
(with its memory stick in a folder named `PSP` at the top of the storage): when you press
Play, and when you come back to Romulus. Close the game in the emulator first, so that it
writes its save. A system starts syncing once RetroArch has saved one of its games on the
device. Other emulators keep saves where Android lets no other app read them.

Not on Android (yet): save state sync, BIOS downloads, game music, and play time tracking. The app is landscape and
controller-first; the Android back gesture works like B. Updates install from Settings
through Android's installer. Versions up to 0.10.8 can't be updated ("App not installed"):
uninstall Romulus once and install the new APK. Downloaded games stay; sign in again.

## Controls

| Button | Action |
|---|---|
| D-pad / left stick | Move. In a system's game list, left / right switch to the previous / next system (up / down in the carousel) |
| A | Open / select |
| B | Back |
| X | Sync library (systems screen), newest first / A–Z (games) |
| Y | Search |
| ⧉ (Select) | Change layout: carousel / list / grid (systems), list / grid / big covers / carousel (games, remembered per system) |
| LB / RB | Page up / down; previous / next game on the detail page |
| LT / RT | Jump to previous / next letter; on a game's page, switch between its versions |
| RT (systems screen) | Surprise me: a random game (Select on its page picks another) |
| LT (systems screen) | Discover: flick through random games. A opens one, Y keeps it (adds it to Favourites), X skips, Select picks from the whole library, this Deck or games never played here |
| Y (game page) | RetroAchievements list (and a note if RetroDECK's emulators aren't signed in to RetroAchievements, or are signed in as a different account than RomM's) |
| ⧉ (Select, game page) | Continue from the newest save state (your save is backed up first) |
| ⧉ (Select, Storage) | Remove the games you marked finished in RomM (their saves stay) |
| ☰ (Start, game page) | Game menu: Continue, save states (pick one from this device, RomM or a backup to put in its slot), saves on RomM (use one from any slot), separate PS2 saves (when PCSX2 keeps all games on one memory card file), Favourite, Now playing, Backlog, status (finished, completed 100%, ...), your rating and the manual, all saved on RomM |
| X → Select several games (game lists) | Tick games with A (⧉ for all or none), also across systems, then X downloads them together |
| ☰ (Start, in a collection) | Download every game in it (after checking they fit) |
| ☰ (Start) | Settings |

## Looks

Settings → Appearance has two themes: **Dark** (the default) and **Handheld**, a bright,
rounded look in the spirit of handheld console home menus. It also sets the highlight
colour, the UI size, the clock format, battery and network in the top bar, and **Reduce
effects** (no screenshot backdrops or animations, for older hardware).

## Sound packs

Replace the menu sounds, add music to the menus, or both. In Settings → Sound, **Sound packs
folder** opens the folder; make a folder in it for each pack, with sound files named after
what they are for:

| File | When it plays |
|---|---|
| `move` | The cursor moves |
| `select` | Something is chosen |
| `back` | Going back |
| `tab` | Switching tabs or pages |
| `error` | Something went wrong |
| `launch` | A game starts |
| `music` | Over and over in the menus |

They can be `.wav`, `.ogg`, `.mp3` or `.flac` (`move.wav`, `music.mp3`), and what is missing
keeps the built-in sound. Then choose it under **Sound pack**. The menu music makes way for
running games, their own music and tunes, and other windows. Not on Android.

## Where files go

| What | Where |
|---|---|
| Settings | `~/.config/romulus/config.toml` |
| Library cache | `~/.local/share/romulus/library-*.db` |
| Covers | `~/.cache/romulus/covers/` (pruned at 1 GB) |
| Logs | `~/.local/state/romulus/logs/` |
| Save backups | `~/.local/share/romulus/backups/<game id>/` (every save Romulus replaces, and Windows games' saves each time you play; restore from Settings → Saves & BIOS → Save backups); replaced save states in `backups/states/<game id>/` |
| Your own game music | `~/.local/share/romulus/music/` (a file named like the game, e.g. `Katamari Damacy.mp3`) |
| Sound packs | `~/.local/share/romulus/sound-packs/` (a folder for each, see [Sound packs](#sound-packs)) |
| Lichii, when installed from Settings | `~/.local/share/romulus/emulators/lichii/`; its keys, firmware and saves are in its own folder, `~/.local/share/lichii/` |
| Windows games' Wine prefixes (their saves) | `~/.local/share/romulus/proton/<game id>/` (kept when a game is removed) |
| Credentials | `~/.config/romulus/credentials.json` (readable only by you) |

## Development

Requirements: Rust (stable), Node 22, and the Tauri Linux libraries
(`libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libudev-dev libdbus-1-dev`).

```sh
npm --prefix ui ci
# A fake RomM server with 1500 games (any password works, pairing auto-approves):
python3 tools/mock-romm/server.py --port 8099 &
ui/node_modules/.bin/tauri dev           # then use http://localhost:8099 as the server
cargo test --workspace && npm --prefix ui test
ui/node_modules/.bin/tauri build --bundles appimage
```

Keyboard works for development: arrows, Enter (A), Esc (B), `x`, `y`, `q`/`e` (LB/RB),
`[`/`]` (LT/RT), Tab (⧉), F1 (☰).

The UI can also run in a plain browser without the Rust side, against a fixture folder
(`library.json`, `assets.json`, `assets/`; see `ui/src/dev/mockTauri.ts`) served with CORS:
`VITE_MOCK=http://127.0.0.1:1421 npm --prefix ui run dev`. The mock is dev-only and never
part of a build.

Releasing: bump `version` in the root `Cargo.toml`, commit, and push a tag `vX.Y.Z`, or
start Actions → Release → Run workflow with the tag name (it creates the tag). The release
workflow builds the AppImage and publishes it with a checksum. Tags with a dash
(`v0.2.0-test1`) become pre-releases, which the updater ignores.
