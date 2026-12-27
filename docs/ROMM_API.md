# RomM API: what Romulus uses

Source of truth: `docs/reference/romm-openapi-5.5.2.json`, the `/openapi.json` of the
developer's server after it moved to RomM **5.5.2** (2026-12-08). The older
`romm-openapi-5.4.1.json` (generated from the 5.4.1 tag) stays: Romulus must work with
both, and the `paths_exist_in_openapi_snapshots` test checks every path against each.

### What 5.5 changed for Romulus

- **Saves move to channels and snapshots.** Existing slot saves are migrated into a
  channel per slot. `POST /api/saves` with `slot` still works: each upload becomes the
  next snapshot of the channel named after the slot, the stored name keeps its time tag,
  and the device 409 check now compares the snapshot this device last held with the
  channel's head (a download with `device_id` records the hold). Romulus keeps using the
  slot routes; the new `/api/channels` and `/api/snapshots` routes are unused for now.
- A save or state that a snapshot holds is never rewritten in place: the legacy
  `PUT /api/saves/{id}` returns 409. Romulus never calls it.
- Page `limit` tops out at 1,000 (422 above); Romulus asks for 250.
- `GET /api/roms` no longer takes `with_filter_values` (unused). The new
  `with_provider_metadata=false` would shrink pages a lot, but it also drops
  `merged_ra_metadata`, which the achievement list reads from the cached pages.
- `/api/roms/{id}/files/content/{file_name}` is now spelled `{file_id}`: the same route.
- Name lists (`genres`, `companies`, ...) are plain strings; `revision` and `version` are
  `null` instead of `""`.
- Arcade games can sit in per-family platforms (`mame`, `fbneo`, `fba`, `naomi`,
  `atomiswave`, ...). Their slugs match ES-DE folder names, except `mame-advmame` → `mame`.
- A device-bound token gets 404 when it names any other device.

All paths are under `/api`. Auth is `Authorization: Bearer <token>` (OAuth2 scopes) or HTTP
Basic.

## Auth

| Purpose | Endpoint | Notes |
|---|---|---|
| Server version and features | `GET /heartbeat` | No auth. `SYSTEM`, `FILESYSTEM`, `EMULATION`, ... |
| **Device pairing (preferred)** | `POST /auth/device/init` | Body `{client_device_identifier, name, client, platform, client_version, requested_scopes[]}` returns `{device_code, user_code, verification_path, verification_path_complete, expires_in, interval}` |
| | `POST /auth/device/token` | Body `{device_code}`, polled every `interval` s; returns `{access_token, device_id, scopes, expires_at}` once the user approves it in the RomM web UI |
| Pair code from web UI | `POST /client-tokens/exchange` | Body `{code}` returns a client token |
| Username + password | `POST /token` | OAuth2 password grant (form-encoded), returns access + refresh tokens; `grant_type=refresh_token` refreshes |

Device pairing means nobody types a password with the Deck's on-screen keyboard: Romulus
shows a code and a QR code, the user approves on their phone, and we get a scoped token plus
a `device_id`. Username/password stays as a fallback.

Scopes Romulus asks for: `me.read roms.read platforms.read assets.read assets.write
firmware.read roms.user.read roms.user.write collections.read devices.read devices.write`.

## Library (Phase 1)

| Purpose | Endpoint | Notes |
|---|---|---|
| Platforms | `GET /platforms?updated_after=` | `PlatformSchema` includes `rom_count`, `fs_slug`, `firmware[]`, `updated_at` |
| ROM list | `GET /roms?platform_ids=&updated_after=&limit=&offset=&order_by=&with_total=` | Paged (`limit` up to 10000). Returns `{items: SimpleRomSchema[], total, limit, offset}` |
| All visible ROM ids | `GET /roms/identifiers` | `int[]`, used to detect deletions |
| Platform ids | `GET /platforms/identifiers` | same, for platforms |
| ROM detail | `GET /roms/{id}` | Full `DetailedRomSchema` |
| Search | `GET /roms?search_term=` | Local FTS covers most of it; server search is the fallback |
| Covers | `path_cover_small` / `path_cover_large` on the ROM | Paths served by the RomM web server; fetched with auth headers |
| Collections | `GET /collections`, `/collections/smart`, `/collections/virtual` | `updated_after` supported |

**Incremental refresh**: (1) `GET /platforms?updated_after=T`, (2) `GET /roms?updated_after=T`
paged, upsert, (3) `GET /roms/identifiers`, delete local rows not in the set, (4) set
`T = server time at step 1`. Step 3 is a single integer array, cheap even for large
libraries.

## Play (Phase 2)

| Purpose | Endpoint | Notes |
|---|---|---|
| ROM files | `GET /roms/{id}/files` | `RomFileSchema[]` with sizes and hashes |
| Download | `GET /roms/{id}/content/{file_name}?file_ids=` | Single file, or zip + .m3u for multi-file ROMs; `HEAD` gives the size for the disk check; Range support to be tested for resume |
| Last played | `PUT /roms/{id}/props?update_last_played=true` | |
| Play status | `PUT /roms/{id}/props` with `RomUserData` (`now_playing`, `backlogged`, `status`, `rating` 0-10) | Returns `RomUserSchema`; the list schema already carries it as `rom_user`. Needs `roms.user.write` |
| Manuals | `GET /assets/romm/resources/<path_manual>` | `has_manual`/`path_manual` are in the list schema (`roms/2/1/manual/1.pdf`); 5,340 of 6,600 games had one (2026-11-28) |
| Playtime | `POST /play-sessions` | `{device_id, sessions:[{rom_id, start_time, end_time, duration_ms}]}` |
| Register this Deck | `POST /devices` | Returns `device_id` (device pairing already returns one) |

## Sync (Phase 3)

| Purpose | Endpoint | Notes |
|---|---|---|
| **Negotiate** | `POST /sync/negotiate` | We send `{device_id, saves:[{rom_id, file_name, slot, emulator, content_hash, updated_at, file_size_bytes}], rom_ids}`. The server answers `operations[]` with `action` (upload/download/conflict/no_op/delete), `reason`, `server_content_hash`, `server_updated_at` |
| Finish | `POST /sync/sessions/{id}/complete` | |
| Saves | `GET /saves?rom_id=&device_id=`, `POST /saves?rom_id=&emulator=&slot=&device_id=&content_hash=` (multipart), `GET /saves/{id}/content`, `POST /saves/{id}/downloaded` | |
| States | `GET /states?rom_id=`, `POST /states?rom_id=&emulator=` (multipart `stateFile`), `GET /states/{id}/content` | No hash/device fields in 5.4.1, so Romulus tracks them itself (md5 on the Deck, `id@updated_at` on RomM). Every upload is a new state named `Game [2026-01-15 23-09-20-955].state`; older ones stay. Romulus only uses states whose `emulator` is its own (the web player writes e.g. `pcsx_rearmed`) |
| Collections | `GET /collections`, `GET /collections/smart`, `POST /collections?is_favorite=true` (multipart `name`), `POST`/`DELETE /collections/{id}/roms` `{rom_ids}` | Favourites is the collection with `is_favorite`. Changing one needs the `collections.write` scope, which pairings before 0.6 didn't ask for |
| Firmware | `GET /firmware?platform_id=`, `GET /firmware/{id}/content/{file_name}` | `FirmwareSchema` has `md5/sha1/crc` and `is_verified` |
| Save layout hint | `save_target`, `save_target_layout` on the ROM | To look into: may tell us where the server expects saves to live |

The server's negotiation is advice. Romulus still runs its own conflict check (`sync`
module), backs up before every overwrite, and never acts on a server `delete` for local
saves without a backup.

## RetroAchievements (Phase 4)

`merged_ra_metadata` and `ra_id` on the ROM, `has_ra` filter on `/roms`. Per-user progress
is to be checked on a live server. Fallback: RA web API.

## Focus audio (Phase 4)

`youtube_video_id`, `path_video` and `has_soundtrack` on the ROM;
`GET /roms/{id}/soundtracks/metadata`.

## Games sent from RomM (5.5+)

RomM keeps a queue of install requests per device; its web interface adds to it.

| What | Endpoint | Notes |
|---|---|---|
| Claim | `POST /devices/{device_id}/installs/claim` | Takes every `pending` request and returns all the device holds as `taken`, oldest first (so ones claimed before a restart come back) |
| Finish | `PUT /devices/{device_id}/installs/{request_id}` `{status, reason}` | `done`, `already_installed`, `failed` (reason ≤ 500 characters, shown in RomM) or `cancelled` |

Romulus claims once a minute while signed in with a pairing code (only that gives it a
`device_id`) and no game is running, queues each game as a normal download and reports
how it ended. Servers before 5.5 answer 404, and Romulus stops asking.

## Recommendations (5.4+)

| What | Endpoint | Notes |
|---|---|---|
| Picks | `GET /recommendations?limit=40` | `[{rom: SimpleRomSchema, score, reasons, seed_rom_id, seed_rom_name}]`, best first |

Romulus fetches the picks at each library sync and stores their ids in the cache, so the
"Picked for you" collection opens offline; games not in the cache are skipped. Servers
without the endpoint answer 404 and the collection stays hidden.

## Similar games (5.4+)

| What | Endpoint | Notes |
|---|---|---|
| Like this one | `GET /roms/{id}/similar?limit=12` | `[{rom: SimpleRomSchema, score, reasons}]`, most alike first |

Asked when a game page opens (8 s at most); the ids are cached per game (`similar:{id}` in
meta), so the "More like this" row shows offline once seen.

## Activity, play history and notifications (5.4+)

| What | Endpoint | Notes |
|---|---|---|
| Play history | `GET /play-sessions?start_after=` | Every session since then, from every device (with a time, `limit` is ignored). Pulled at each library sync into the `play_log` table |
| Playing now | `GET /activity` | Active sessions of every user: `{user_id, username, rom_id, rom_name, platform_name, device_id, device_type, started_at}` |
| Who am I | `GET /users/me` | `id`, to tell friends (everyone else on the server) from the user's own devices; asked once per sign-in |
| Heartbeat | `POST /activity/heartbeat` `{rom_id, device_id}` | Every 30 s while a game runs (needs a pairing-code `device_id`), unless "Show what I'm playing" is off |
| Game ended | `DELETE /activity/heartbeat?device_id=` | |
| Notifications | `GET /notifications` | Newest first: `{id, kind, level, title, body, read_at, created_at}` |
| Mark read | `POST /notifications/read` `{ids}` | `ids: null` marks all |

Friends who are playing are checked every minute (every five while a game runs here, only to
note it in `friend_log`: `GET /play-sessions` has just the caller's own history); one who
starts a game shows as a toast (Settings → Library & account → Friend pop-ups). Those
already playing when Romulus opens only show in the list.

New notifications (ids above the last one seen) show as toasts; the check runs every two
minutes while no game is running. The first check after installing only notes where
things stand, so old notifications don't pop up.
