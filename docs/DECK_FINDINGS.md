# What a real Deck looks like

Gathered over SSH from the developer's Steam Deck on 2026-11-26 (SteamOS 3.9.5, RetroDECK
0.10.10b, RomM 5.4.1). Phase 2 and 3 code is built against this, not against guesses.
The server moved to RomM 5.5.2 on 2026-12-08 (see `ROMM_API.md`, What 5.5 changed).

## Romulus in Gaming Mode

Environment Steam gives the process (started from its non-Steam shortcut):
`SteamDeck=1`, `SteamGamepadUI=1`, `XDG_CURRENT_DESKTOP=gamescope`, `DISPLAY=:1`,
`APPIMAGE=~/Applications/Romulus-x86_64.AppImage`, no `DBUS_SESSION_BUS_ADDRESS` secret
service.

- In Desktop Mode Steam also sets `SteamDeck=1` and `SteamGamepadUI=1` for Romulus; only
  `XDG_CURRENT_DESKTOP` (`KDE` there) tells the two modes apart.
- gilrs sees `Steam Virtual Gamepad (Microsoft X-Box 360 pad 0)` in Gaming Mode and
  `Valve Steam Deck` in Desktop Mode.
- KWallet answers in Desktop Mode but is "not activatable" in Gaming Mode. Credentials
  saved in Desktop Mode were unreadable in Gaming Mode, so 0.1.1 keeps them in
  `~/.config/romulus/credentials.json` (0600) only.
- "Add to Steam" from Desktop Mode worked; Steam starts the AppImage directly.

## RomM server behaviour

- 4,321 ROMs on 23 platforms. A `/api/roms` page of 500 is about 7.6 MB of JSON
  (`ss_metadata` and `igdb_metadata` are most of each item).
- Response time varies a lot under load: the same 100-item page took 3 s, 7 s and more
  than 60 s at different moments. 0.1.0's fixed 60 s read timeout and restart-from-zero
  sync never finished a first sync. 0.1.1: 180 s read timeout, 250-item pages, retries
  with backoff, a checkpoint after each page, and missing ids fetched one by one.

## RetroDECK paths

The source of truth is `~/.var/app/net.retrodeck.retrodeck/config/retrodeck/retrodeck.json`
(not the older `retrodeck.cfg`), object `paths`:

| Key | Value here |
|---|---|
| `rd_home_path` | `/run/media/deck/<card label>/retrodeck` |
| `roms_path` | `<rd_home>/roms` |
| `bios_path` | `<rd_home>/bios` |
| `saves_path` | `<rd_home>/saves` |
| `states_path` | `<rd_home>/states` |
| `sdcard` | `/run/media/deck/<card label>` |

The card label contains a space ("1TB SD"), so paths must never go through a shell
unquoted.

## ROM folders

RetroDECK has 173 system folders under `roms/`. RomM `fs_slug` → folder for this library:

| RomM | ROMs | RetroDECK folder |
|---|---|---|
| gba, gb, gbc, psx, n64, arcade, nes, c64, psp, switch, atari2600, psvita, wii, ps2, nds, wiiu, ps3, xbox | 1166 … 1 | same name |
| dc | 87 | `dreamcast` |
| ngc | 37 | `gc` |
| 3ds | 0 | `n3ds` |
| win | 18 | none (not a RetroDECK system) |
| ps4 | 1 | none |

Multi-disc games are folders named like the playlist: `roms/psx/Parasite eve.m3u/`.

## Saves and states (Phase 3)

RetroDECK keeps per-emulator layouts under `saves/` and `states/`:

- RetroArch cores: `saves/<system>/<game>.srm`; for directory-based games the folder is
  named after the content folder (`saves/Parasite eve.m3u/Parasite eve.srm`).
- DuckStation: `saves/psx/duckstation/memcards/`
- PCSX2: `saves/ps2/pcsx2/memcards/` (folder memory cards)
- Dolphin / PrimeHack: `saves/gc/dolphin/{US,EU,JP}/`, `saves/gc/primehack/…`
- PPSSPP: `saves/PSP/PPSSPP-SA/`
- melonDS: `saves/nds/melonds/`; Azahar (3DS): `saves/n3ds/azahar/{nand,sdmc}`
- RPCS3: `saves/ps3/rpcs3/`; Vita3K: `saves/psvita/vita3k/`

Another sync tool (decky-romm-sync) has already written into these folders:
`romm-save-<id>-<name> [<timestamp>].srm` files and `.romm-backup/` folders, plus the
user's own `.manual-backup/` folders. Phase 3 must leave all of them alone and must not
treat them as saves to upload.

## BIOS

`bios/` holds 7,700+ files already (PS1 and PS2 BIOS sets, Dolphin, PPSSPP, MAME
folders, …). RomM has firmware for psx (17), ps2 (7), switch (5), xbox (3), gba (1). BIOS
placement must check hashes against what is already there and never overwrite without a
backup.

## Launching and performance (0.3.1, 2026-11-27)

- Host programs started from the AppImage must not inherit its environment:
  `LD_LIBRARY_PATH` pointing at the bundled GLib made `flatpak` fail at once
  ("symbol lookup error ... g_once_init_leave_pointer", exit 127). `launcher::env` strips
  every path into an AppImage mount. With that, `flatpak run net.retrodeck.retrodeck
  "<game>.m3u"` starts the game in Gaming Mode and returns when it is quit.
- Play sessions reach RomM (`POST /api/play-sessions`, 201).
- Frame times while scrolling: 18–29 fps with WebKitGTK's compatible renderer, about
  60 fps (p95 under 26 ms) with the DMA-BUF renderer, which is now the default.
- A copy started by the self-updater inherits the previous copy's environment, so
  settings carried in environment variables must be set or cleared explicitly at start.

## Save sync (0.4.0)

- RetroDECK's default emulators: SwanStation (RetroArch) for `psx`, PCSX2 standalone for
  `ps2` (first `<command>` in the bundled `es_systems.xml`; no overrides in this Deck's
  gamelists).
- RetroArch: `savefile_directory` is RetroDECK's `saves`, `sort_savefiles_by_content_enable
  = true`, so a game's battery save is `saves/<game's folder>/<game>.srm` (for a single
  file in `roms/psx/`, `saves/psx/<game>.srm`).
- PCSX2: slot 1 is the folder card `saves/ps2/pcsx2/memcards/Memcard.ps2/`; each game's
  saves are folders named after its serial (`BASLUS-21008Opt`, ...). `_pcsx2_index` files
  are rewritten on access.
- RomM knows `save_target` for 434/436 PS1 games (`SLUS-00404`, `file-prefix`) and 13/15
  PS2 games (`BASLUS-21008`, `folder-prefix`).
- decky-romm-sync's saves on RomM: slot `autosave`, emulator `retroarch-<core>` or `pcsx2`,
  PS2 as a zip of the game's card folders. RomM's `content_hash` of that zip matched one
  recomputed from its entries, which is how Romulus hashes card folders.
- A new PCSX2 folder card has an empty `_pcsx2_superblock` (PCSX2 creates it that way) and
  counts as unformatted: PCSX2 ignores the card's folders, so restored saves don't show,
  and Katamari Damacy only reported "no data" instead of offering to format. Writing the
  superblock a PS2 writes when formatting an 8 MB card (`sync::layout::formatted_superblock`)
  fixed it on the Deck: PCSX2 logged `FolderMcd: Indexing slot 0 with filter "SLUS-21008"`
  and the restored save loaded. Romulus now does this before syncing, only for a missing
  or empty superblock, backing up the old file.

## More emulators (save sync)

- RetroDECK's defaults here: PSP PPSSPP (standalone), GameCube/Wii Dolphin, 3DS Azahar,
  Vita Vita3K, Switch Ryubing, PS3 RPCS3, Xbox xemu; N64, GBA, NDS and Dreamcast use
  RetroArch cores.
- PPSSPP: `config/ppsspp/PSP/SAVEDATA` is a link to `saves/PSP/PPSSPP-SA`; each game's
  saves are folders starting with its ID. RomM has `save_target` (`ULUS10567`,
  `folder-prefix`) for all 84 PSP games, so PSP saves sync like PCSX2's card folders.
- DuckStation: per-title memory cards (`Card1Type = PerGameTitle`,
  `UsePlaylistTitle = true`) in `saves/psx/duckstation/memcards`, named `<title>_1.mcd`
  after the game's `name` in DuckStation's `gamedb.yaml` (inside the flatpak:
  `retrodeck/components/duckstation/bin/resources/gamedb.yaml`), or its `discSet` name
  for multi-disc games. RomM's `save_target` is the PS1 serial (`SLUS-00553`,
  `file-prefix`), which is the database key. The card is the raw 128 KB image, the same
  as SwanStation's `.srm` (131072 bytes), so the two take each other's saves.
- RetroArch shortens the home folder to `~` in `retroarch.cfg` (`savefile_directory =
  "~/retrodeck/saves"`) when RetroDECK's folder is there; on the Deck it is on the SD
  card, so the path is written in full (2026-12-27).
- Save states: RetroArch `states/<content folder>/<game>.state[N]` (sorted by content,
  like saves); PCSX2 `states/ps2/pcsx2/<serial> (<CRC>).NN.p2s`; PPSSPP
  `PSP/PPSSPP_STATE` → `states/PSP/PPSSPP-SA`, `<ID>_1.00_N.ppst`; DuckStation
  `config/duckstation/savestates` → `states/psx/duckstation`, `<serial>_N.sav`. None on
  the Deck yet (2026-11-27). RomM had 7 states, all from its web player.
- GameCube (Dolphin, 2026-11-28): `Dolphin.ini` has `[Core] SlotA = 8` (GCI folder).
  `data/dolphin-emu/GC/{USA,EUR,JAP}` link to `saves/gc/dolphin/{US,EU,JP}`; a real save
  is `US/Card A/01-GM8E-MetroidPrime A.gci` (`<maker>-<game code>-<name>.gci`). RomM's
  `save_target` is the game code (`GAFE`, `file-prefix`) for ISOs but `CISO` for every
  `.ciso` image, so Romulus reads the code from the disc header instead (Metroid
  Prime.iso starts `GM8E01`).
- Wii (Dolphin): `[General] NANDRootPath = /var/data/dolphin-emu/Wii/` (inside the
  flatpak; `data/dolphin-emu/Wii` links to `saves/wii/dolphin`). A game's save is
  `title/00010000/<code as hex>/data`; RomM's target is that hex (`524d4345` for RMCE,
  `folder-exact`) for all 18 Wii games.
- Wii U (Cemu): `settings.xml` `<mlc_path>` is `bios/cemu`, whose `usr/save` links to
  `saves/wiiu/cemu`; saves are `usr/save/00050000/<title>`, and RomM's target is that
  title (`10102000`, `folder-exact`) for 6 of 7 games (not the `.wux`).
- NDS: RetroArch's DeSmuME core (RetroDECK's default) keeps `<game>.dsv`, not `.srm`; RomM
  has one (`retroarch-desmume`, 8314 bytes: 8 KB plus DeSmuME's 122-byte footer).
- Dreamcast: RetroArch's Flycast has no per-game VMU option set, so every game shares
  `bios/dc/vmu_save_A1.bin`; it can't sync per game. RomM's DC targets are serials
  (`MK-51035`, `file-prefix`).
- Vita (Vita3K): RomM has no `save_target` for Vita games. Saves are
  `ux0/user/00/savedata/<TITLE_ID>/`, so Romulus syncs that folder (as a zip, emulator
  `vita3k`) using the title ID from the game's `.psvita` file or its archive's
  `param.sfo`. See PS Vita below.

## PS Vita (Vita3K, checked 2026-12-07 on a desktop RetroDECK install)

- ES-DE's `psvita` system only takes `.psvita` files: `Vita3K -r %INJECT%=%BASENAME%.psvita`.
  RetroDECK's `libexec/run_game.sh` replaces `%INJECT%` with the contents of
  `<rom folder>/<basename>.psvita`, so the file holds the title ID (`PCSE00082`) of a
  game already installed in Vita3K.
- Vita3K's `config.yml` is `~/.var/app/net.retrodeck.retrodeck/config/Vita3K/config.yml`;
  RetroDECK sets `pref-path: <storage_path>/psvita/Vita3K/`, so installed games are
  `<storage>/psvita/Vita3K/ux0/app/<TITLE_ID>/` and `ux0/user/00/savedata` links to
  `saves/psvita/vita3k`.
- Vita3K (v0.2.1) is not on RetroDECK's `PATH`; its start script is
  `/app/retrodeck/components/vita3k/component_launcher.sh` (prints `log: command not
  found` when run outside RetroDECK, harmlessly). `Vita3K -- <archive>` installs a
  `.vpk`/`.zip` (or folder) and runs it.
- The `--` is needed (checked 2026-12-08 on the Deck, Vita3K 0.2.1 4103-e6ac4272): its CLI11
  parser allows Windows-style options and extras, so an absolute path (`/run/media/...`)
  is read as an unknown `/run...` option and dropped. Vita3K then opens its game list and
  installs nothing (its log, `~/.var/app/net.retrodeck.retrodeck/cache/Vita3K/vita3k.log`,
  has no `input-content-path` line). `flatpak run` passes the `--` through.
- That build installs the archive before its window opens, logs `Content installed, will
  auto-boot: <TITLE_ID>`, then stays on its home screen: `main.cpp` sets the title to boot
  on its own `cfg`, which `app::init` has already moved into `emuenv.cfg`. Adding
  `-r <TITLE_ID>` only works for games that are installed already; for new ones Vita3K
  refuses to start (`--installed-path: PCSA00147 not in {}`, exit code 4; seen on the Deck
  2026-12-26 for every game but Downwell). An archive may hold several items, each with
  its own `installed successfully!` line before the final one. Installing again over an
  existing or half-copied game replaces its files.
- Romulus: a `.vpk`/`.zip` in `roms/psvita` is installed into Vita3K on its first play
  (Vita3K started with the archive under `--die-with-parent`, closed at that log line), then
  `<game>.psvita` is written next to it and plays go through RetroDECK. Removing the game removes the archive and the `.psvita`
  file; the game stays installed in Vita3K. `.pkg` + zRIF is not handled.
- Saves: Vita3K has no save states. Its `ux0/user/00/savedata` is RetroDECK's link to
  `saves/psvita/vita3k`; Romulus follows `pref-path` and falls back to that folder.
- BIOS: RomM's 23 PS1/PS2 files are all in `bios/` and match RomM's md5; GBA's
  `gba_bios.bin` is missing; Switch and Xbox firmware need their own layouts.

## PS3 (RPCS3, checked 2026-12-07 on a desktop RetroDECK install)

- ES-DE's `ps3` system takes `.desktop .iso .ps3 .ps3dir`. Its first (default) command is
  "RPCS3 Shortcut" (`%EMULATOR_OS-SHELL% %ROM%`), which only runs `.desktop` files; the
  others are "RPCS3 Game Serial" (`--no-gui %RPCS3_GAMEID%:<serial from .ps3 file>`),
  "RPCS3 Directory" and "RPCS3 ISO" (`--no-gui %ROM%`).
- RetroDECK's entry point only starts a game when the argument is a file (`-f`), and
  `run_game.sh` treats a folder as "directory as a file" (`<dir>/<dir name>`), so a disc
  dump folder can't be started through `flatpak run net.retrodeck.retrodeck <folder>`.
- RPCS3's start script is `/app/retrodeck/components/rpcs3/component_launcher.sh`;
  `--no-gui <path>` boots a game, `--installpkg` and `--installfw` install PSN packages
  and firmware.
- `config/rpcs3/vfs.yml`: `$(EmulatorDir): <storage_path>/rpcs3/`,
  `/dev_hdd0/: $(EmulatorDir)dev_hdd0/`, `/games/: <roms>/ps3/`. RetroDECK links
  `dev_hdd0/home/00000001/savedata` to `saves/ps3/rpcs3` and `config/rpcs3/savestates`
  to `states/ps3/rpcs3`. Save folders start with the disc serial (`BLUS30443-...`).
- Romulus: a disc dump (folder with `PS3_GAME/USRDIR/EBOOT.BIN`) is recorded with its
  EBOOT.BIN as the launch file and booted as a folder; `.iso` images are booted as they
  are; both with `rpcs3 --no-gui` through the start script. Saves sync like PPSSPP's:
  the savedata folders starting with the serial from `PS3_GAME/PARAM.SFO` (else RomM's
  `save_target`), as a zip, emulator `rpcs3`. Not yet: `.pkg` + `.rap` PSN games, the
  serial of an ISO, firmware, save states.
- Archives (Deck, 2026-12-26): RPCS3 can't read them, and RetroDECK runs a `.7z` in the
  `ps3` folder as a shell script (its default command) and exits with 0 at once. Romulus
  unpacks `.7z`/`.zip`/`.rar` with RetroDECK's `/app/bin/7z` (p7zip 17.04) after the
  download, or on Play for ones already there, and removes the archive afterwards.

## Archive hashes (RomM 5.4.1, checked 2026-12-08)

- RomM's `crc_hash`/`md5_hash`/`sha1_hash` for an archive ROM file (`.zip`, `.7z`, `.tar`,
  ...) are not the archive's: for a single archive it hashes the members (ASCII path
  order, minus its excluded files) and lists them in `archive_members` (`name`, `size`,
  `crc_hash`, ...); inside a multi-file ROM it hashes the zip's contents. Downwell.zip
  (PS Vita) downloads at the right size but its SHA-1 is not RomM's, which is why Vita
  `.zip` downloads failed as "damaged". Romulus checks archives by size, and zips also by
  their central directory against `archive_members` (all 64 of Downwell's matched; RomM
  lists no folders). Chaos;Child's zip has no members listed: size only.

## Switch (Eden, checked 2026-12-07 from RetroDECK 0.10.10b and Eden's source)

- RetroDECK no longer bundles a Switch emulator: Ryubing and Eden moved to
  `archive_old` in RetroDECK's `components` repository in February 2026 (Eden's "verdict":
  the emulator was removed). ES-DE's `switch` system still lists "Ryubing (Standalone)"
  first and "Eden (Standalone)" second (`.nca .nro .nso .nsp .xci`).
- `es_find_rules.xml` finds them as `/app/retrodeck/components/<name>/component_launcher.sh`
  or `/var/data/retrodeck/external_components/<name>/component_launcher.sh`, i.e.
  `~/.var/app/net.retrodeck.retrodeck/data/retrodeck/external_components/<name>/` on the
  host. The developer's Deck uses Eden.
- Run by RetroDECK, Eden lives in RetroDECK's sandbox: `config/eden/qt-config.ini` and
  `data/eden/` (`keys/`, `nand/`, `sdmc/`). `[Data%20Storage]` `nand_directory` and
  `save_directory` move the NAND and saves (empty means the default); `[System]
  current_user` is the profile slot. Firmware is `nand/system/Contents/registered/*.nca`.
- Saves (Eden `savedata_factory.cpp`): `<save root>/user/save/0000000000000000/<user>/<TITLE
  ID>/`, where `<user>` is the profile UUID as two little-endian u64s, high half first
  (`{:016X}{:016X}`); a newer `user/save/account/<uuid>/<title & ~0xFF>/0` is used when it
  exists. Users are in `nand/system/save/8000000000000010/su/avators/profiles.dat` (0x10
  header, then 0xC8-byte entries starting with the UUID).
- RomM 5.4.1 has a `title_id` on ROMs ("Platform-native identity, e.g. 0100ABCD12340000").
- Romulus: RomM's Switch firmware files go to Eden (`*.keys` to `keys/`, `.nca` files and
  the NCAs of a firmware `.zip` to `registered/`, the zip only when no firmware is
  installed); saves sync as a zip of the title's folder (emulator `eden`); a Switch game
  isn't started when the emulator RetroDECK would use isn't installed, with a message
  saying what to do. Not checked on the Deck yet.
- Eden's releases (Forgejo, checked 2026-12-07): `https://git.eden-emu.dev/api/v1/repos/
  eden-emu/eden/releases` lists stable v0.2.1 with assets on `stable.eden-emu.dev`:
  `Eden-Linux-v<ver>-<variant>-clang-pgo.AppImage` (variants `amd64`, `steamdeck`,
  `rog-ally`, plus gcc builds) and `Eden-Linux-<variant>-clang-pgo.AppImage.zsync`. The API
  gives these assets size 0 and there are no checksum files; the `.zsync` header's
  `Filename`, `Length` and `SHA-1` are the only way to check a download.
- The v0.2.1 AppImage unpacks with `--appimage-extract` (no FUSE needed) to `AppDir/`, with
  `squashfs-root` a symlink to it; its `AppRun` (sharun) starts inside RetroDECK's sandbox
  (`flatpak run --command=<AppRun> net.retrodeck.retrodeck`) without missing libraries.
- Romulus' installer (Settings → Saves & BIOS → Switch emulator) downloads the Steam Deck
  (DMI `Valve` `Jupiter`/`Galileo`) or amd64 build, checks it against the `.zsync`, unpacks
  it to `external_components/eden/app/`, writes `component_launcher.sh` (`exec app/AppRun`)
  and `romulus.json`, and sets `<alternativeEmulator><label>Eden (Standalone)</label>` in
  `ES-DE/gamelists/switch/gamelist.xml` (backed up first). An `eden` folder Romulus didn't
  make is kept as `eden.backup-<time>`. Installed this way on the Deck (2026-12-08): the
  install and the ES-DE choice worked, and 238 firmware NCAs went in from RomM.
- **RetroDECK 0.10.10b can't start Eden** (checked on the Deck 2026-12-08): its
  `es_find_rules.xml` has two `<emulator name="EDEN">` sections (ES-DE's AppImage/Flatpak
  one and RetroDECK's component one). `run_game.sh`'s `find_emulator` takes
  `xmllint --xpath "//emulator[@name='EDEN']"`, gets both, and the second xmllint call
  fails to parse them ("Extra content at the end of the document"), so it logs "no valid
  path found for emulator: EDEN" and runs the ROM path as a command: `flatpak run` exits
  0 after a second with nothing started. `run_game.sh` only reads the bundled
  `es_systems.xml`, so a custom system can't work around it. Romulus starts Switch games
  itself: `flatpak run --command=/var/data/retrodeck/external_components/eden/
  component_launcher.sh net.retrodeck.retrodeck <rom>` (inside the sandbox
  `XDG_CONFIG_HOME`/`XDG_DATA_HOME` are RetroDECK's `config`/`data`, as Eden's paths above).
- RomM sent 13 Sentinels as `<game>/<game>.nsp` (no ID in the name, no `title_id`) plus
  `update/... [01003FC01670C800][v65536][UPD].nsp`; Romulus takes the title ID from any
  file of the install (update `...800` and DLC `<game + 0x1000> + n` give the game's ID).
- Eden won't run games without `prod.keys` in `data/eden/keys/`; RomM's Switch firmware
  on the developer's server has the firmware zip but no keys. Romulus says so before
  starting a Switch game.

## Switch 2 (Lichii, checked 2026-12-26 from Lichii's and RomM's sources, not run yet)

- RomM's slug is `switch-2` (`utils/platform_slugs.py`). ES-DE and RetroDECK have no Switch 2
  system, so Romulus makes `roms/switch-2/` and starts the games itself.
- The emulators are forks of Eglantine, which came from Eden. Lichii
  (`github.com/zortos293/Lichii`) is the one with stable releases (`build-N`; nightlies are
  pre-releases) and GitHub SHA-256 digests; Eglantine only has daily builds. Its README warns
  that sites like lichii.org are fakes: only use the GitHub releases.
- Romulus installs `lichii-linux-x86_64-pgo.AppImage`, unpacked, to
  `~/.local/share/romulus/emulators/lichii/app/` and runs `AppRun -f -g <rom>` on the host.
- Eden's layout under its own name: `~/.config/lichii/qt-config.ini`, `~/.local/share/lichii/`
  (`keys/`, `nand/system/Contents/registered`, `nand/user/save/...`, `profiles.dat`).
- It uses the Switch's `prod.keys` and firmware. Romulus takes RomM's `switch-2` firmware
  files, else copies Eden's, else takes RomM's `switch` ones.
- Title IDs start with `04` (Switch: `01`). A Switch 2 Edition's save may be under the
  Switch ID, which is used when only that folder exists.
- On its first start Lichii asks whether to import data when the host has a
  `~/.local/share/{eden,citron,sudachi,suyu,yuzu}` folder (RetroDECK's Eden isn't there).

## Sound in the AppImage (checked 2026-12-26 on the Deck, Romulus 0.10.13)

- The AppImage bundles WebKitGTK and the GStreamer libraries it links, but no GStreamer
  plugins (`bundleMediaFramework: false`), so nothing in the web view can make a sound:
  the Web Audio API runs silently, without an error. Menu sounds and music are played
  from Rust (`crates/music`), through ALSA to PipeWire.

## Controller in Desktop Mode (checked 2026-12-27 on the Deck)

- Steam started Romulus, but stays on its Desktop layout (app 413080) while Romulus or a
  RetroDECK emulator has the focus: the virtual pad (`28de:11ff`) sends nothing.
  `steam steam://forceinputappid/<SteamAppId>` fixes it. Undo with `413080`, then `0` (`0`
  alone waits for the next change of focus).
- RetroDECK's Cemu profile goes by position: the Deck's B is the Wii U's A.
- `steamosctl switch-to-desktop-mode` / `switch-to-game-mode` switch without changing the
  default login mode; `steamos-session-select plasma` starts the X11 desktop.
- RPCS3 picks its controller by name. RetroDECK's profile wants "Steam Deck Controller 1", but
  Steam's `config/virtualgamepadinfo.txt` (env `SteamVirtualGamepadInfo`, read by SDL) now says
  `#SettingsController_SteamController`, so PS3 games had no controller, in both modes.
  `launcher::ps3_pad` starts RPCS3 with a copy of that file that has the profile's names.
