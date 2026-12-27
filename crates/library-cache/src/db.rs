use crate::Result;
use romm_api::{Collection, Platform, Rom};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Schema migrations, applied in order. `PRAGMA user_version` holds how many have run.
const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);

CREATE TABLE platforms (
    id          INTEGER PRIMARY KEY,
    slug        TEXT NOT NULL,
    fs_slug     TEXT NOT NULL,
    name        TEXT NOT NULL,
    rom_count   INTEGER NOT NULL DEFAULT 0,
    logo        TEXT,
    updated_at  TEXT,
    json        TEXT NOT NULL
);

CREATE TABLE roms (
    id           INTEGER PRIMARY KEY,
    platform_id  INTEGER NOT NULL,
    title        TEXT NOT NULL,
    sort_key     TEXT NOT NULL,
    fs_name      TEXT NOT NULL,
    size_bytes   INTEGER NOT NULL DEFAULT 0,
    cover_small  TEXT,
    cover_large  TEXT,
    ra_id        INTEGER,
    updated_at   TEXT,
    json         TEXT NOT NULL
);
CREATE INDEX roms_platform_sort ON roms (platform_id, sort_key);

CREATE VIRTUAL TABLE roms_fts USING fts5 (title, alt_names, fs_name, content='', tokenize='unicode61 remove_diacritics 2');
"#,
    r#"
-- Games downloaded onto this device. `data` is the launcher's install record (JSON).
CREATE TABLE installs (
    rom_id       INTEGER PRIMARY KEY,
    data         TEXT NOT NULL,
    size_bytes   INTEGER NOT NULL,
    installed_at INTEGER NOT NULL
);

-- Finished play sessions not yet accepted by RomM.
CREATE TABLE play_sessions (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    rom_id      INTEGER NOT NULL,
    start_time  TEXT NOT NULL,
    end_time    TEXT NOT NULL,
    duration_ms INTEGER NOT NULL
);
"#,
    r#"
-- Each game's save as it was when last in sync with RomM (the sync crate's Record, JSON).
CREATE TABLE save_sync (
    rom_id INTEGER PRIMARY KEY,
    data   TEXT NOT NULL
);
"#,
    r#"
-- When each game was last started on this device (unix seconds).
CREATE TABLE played (
    rom_id      INTEGER PRIMARY KEY,
    last_played INTEGER NOT NULL
);
"#,
    r#"
-- Downloads waiting or running, so they continue after a restart.
CREATE TABLE download_queue (
    rom_id INTEGER PRIMARY KEY,
    seq    INTEGER NOT NULL
);
"#,
    r#"
-- RomM collections (smart = rule-based) with their ROM ids (JSON array).
CREATE TABLE collections (
    smart       INTEGER NOT NULL,
    id          INTEGER NOT NULL,
    name        TEXT NOT NULL,
    is_favorite INTEGER NOT NULL,
    rom_ids     TEXT NOT NULL,
    PRIMARY KEY (smart, id)
);
-- Each save state file as it was when last in sync with RomM (JSON).
CREATE TABLE state_sync (
    rom_id INTEGER NOT NULL,
    name   TEXT NOT NULL,
    data   TEXT NOT NULL,
    PRIMARY KEY (rom_id, name)
);
"#,
    r#"
-- Every play session, from this device and (through RomM) others, for play stats.
CREATE TABLE play_log (
    rom_id      INTEGER NOT NULL,
    started     INTEGER NOT NULL,  -- unix seconds
    duration_ms INTEGER NOT NULL,
    device_id   TEXT,
    PRIMARY KEY (rom_id, started)
);
"#,
    r#"
-- The home and systems screens read these on every visit. Without the indexes each one
-- parses the JSON of every game (0.4 s each for 8,600 games on a Deck). A query uses one
-- only if it has the same expression, character for character.
CREATE INDEX roms_now_playing ON roms (sort_key, id) WHERE json_extract(json, '$.rom_user.now_playing') = 1;
CREATE INDEX roms_backlogged ON roms (sort_key, id) WHERE json_extract(json, '$.rom_user.backlogged') = 1;
CREATE INDEX roms_last_played ON roms (id) WHERE json_extract(json, '$.rom_user.last_played') IS NOT NULL;
CREATE INDEX roms_covers ON roms (platform_id, updated_at DESC, id DESC, cover_small) WHERE cover_small IS NOT NULL;
CREATE INDEX roms_groups ON roms (platform_id, id, fs_name, json_extract(json, '$.sibling_roms'), json_extract(json, '$.rom_user.is_main_sibling'));
"#,
    r#"
-- What friends were seen playing. RomM only tells who is playing right now.
CREATE TABLE friend_log (
    user_id   INTEGER NOT NULL,
    rom_id    INTEGER NOT NULL,
    started   INTEGER NOT NULL,  -- unix seconds
    last_seen INTEGER NOT NULL,
    username  TEXT NOT NULL,
    rom_name  TEXT NOT NULL,
    platform  TEXT NOT NULL,
    PRIMARY KEY (user_id, rom_id, started)
);
CREATE INDEX friend_log_seen ON friend_log (last_seen DESC);
"#,
];

/// What [`crate::group`] needs of a platform's games.
const GROUPS_SQL: &str = "SELECT id, fs_name, json_extract(json, '$.sibling_roms'), json_extract(json, '$.rom_user.is_main_sibling')
     FROM roms WHERE platform_id = ?1";

/// The first few covers of every platform, most recently updated games first.
const COVERS_SQL: &str = "SELECT platform_id, cover_small FROM (
       SELECT platform_id, cover_small,
              ROW_NUMBER() OVER (PARTITION BY platform_id ORDER BY updated_at DESC, id DESC) AS rn
       FROM roms WHERE cover_small IS NOT NULL)
     WHERE rn <= ?1";

/// A RomM collection as cached.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CollectionRow {
    pub id: i64,
    pub smart: bool,
    pub name: String,
    pub is_favorite: bool,
    pub rom_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PlatformRow {
    pub id: i64,
    pub slug: String,
    pub fs_slug: String,
    pub name: String,
    /// ROMs in the local cache for this platform.
    pub rom_count: i64,
    pub logo: Option<String>,
}

/// RomM's recommendations for the user, as a JSON list of ROM ids.
const META_RECOMMENDED: &str = "recommended";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RomRow {
    pub id: i64,
    pub platform_id: i64,
    pub title: String,
    pub fs_name: String,
    pub size_bytes: i64,
    pub cover_small: Option<String>,
    pub cover_large: Option<String>,
    pub updated_at: Option<String>,
    /// Other versions of this game (grouped lists only).
    pub versions: u32,
}

/// A downloaded game, for the storage screen.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct InstalledGame {
    #[serde(flatten)]
    pub rom: RomRow,
    pub platform: String,
    /// Bytes on the device.
    pub disk_bytes: u64,
    /// Unix seconds.
    pub installed_at: i64,
    /// Last started on this device or (per RomM) anywhere, unix seconds.
    pub last_played: Option<i64>,
    /// The player marked it finished, completed or given up in RomM.
    pub finished: bool,
}

/// A game a friend was seen playing.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FriendPlay {
    pub user_id: i64,
    pub username: String,
    pub rom_id: i64,
    pub rom_name: String,
    pub platform: String,
    /// Unix seconds.
    pub started: i64,
    pub last_seen: i64,
}

/// `rom_user.status` of a game the player is done with.
pub const DONE: &str = "'finished', 'completed_100', 'retired', 'never_playing'";

/// Lists of the user's RomM play status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserList {
    /// Marked "now playing".
    Playing,
    /// In the backlog.
    Backlog,
}

/// A play session waiting to be reported to RomM (times are RFC 3339).
#[derive(Debug, Clone, PartialEq)]
pub struct QueuedSession {
    pub rom_id: i64,
    pub start_time: String,
    pub end_time: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    #[default]
    Title,
    Newest,
}

/// Which games discovery mode draws from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoverPool {
    #[default]
    All,
    /// Downloaded onto this device.
    Installed,
    /// Never started on this device.
    Unplayed,
}

pub struct Cache {
    conn: Connection,
    /// Each platform's version/disc groups, worked out from every game's JSON: costly
    /// for a big platform, so kept until a write changes the platform's games.
    groups: std::cell::RefCell<HashMap<i64, std::sync::Arc<GroupIndex>>>,
}

/// A platform's groups, and which group each of its ROMs is in.
struct GroupIndex {
    groups: Vec<crate::group::Group>,
    of: HashMap<i64, usize>,
}

impl GroupIndex {
    fn new(groups: Vec<crate::group::Group>) -> Self {
        let mut of = HashMap::new();
        for (i, g) in groups.iter().enumerate() {
            for id in std::iter::once(g.rep)
                .chain(g.versions.iter().copied())
                .chain(g.parts.iter().copied())
            {
                of.insert(id, i);
            }
        }
        Self { groups, of }
    }

    fn get(&self, rom_id: i64) -> Option<&crate::group::Group> {
        self.of.get(&rom_id).map(|&i| &self.groups[i])
    }
}

/// "The Legend of Zelda" sorts under L, like RomM's own sort key.
fn sort_key(rom: &Rom) -> String {
    if let Some(k) = rom.name_sort_key.as_deref().filter(|k| !k.is_empty()) {
        return k.to_lowercase();
    }
    let t = rom.title().to_lowercase();
    for article in ["the ", "a ", "an "] {
        if let Some(rest) = t.strip_prefix(article) {
            return rest.to_string();
        }
    }
    t
}

impl Cache {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        let version: usize = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let tx = conn.transaction()?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", i + 1)?;
        }
        tx.commit()?;
        Ok(Self {
            conn,
            groups: Default::default(),
        })
    }

    // ---- meta --------------------------------------------------------------------------

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn delete_meta(&self, key: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM meta WHERE key = ?1", [key])?;
        Ok(())
    }

    /// Ids of all cached ROMs.
    pub fn rom_ids(&self) -> Result<Vec<i64>> {
        self.ids("SELECT id FROM roms")
    }

    // ---- writes ------------------------------------------------------------------------

    pub fn upsert_platforms(&mut self, platforms: &[Platform]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut st = tx.prepare_cached(
                "INSERT INTO platforms (id, slug, fs_slug, name, rom_count, logo, updated_at, json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET slug = excluded.slug, fs_slug = excluded.fs_slug,
                   name = excluded.name, rom_count = excluded.rom_count, logo = excluded.logo,
                   updated_at = excluded.updated_at, json = excluded.json",
            )?;
            for p in platforms {
                st.execute(params![
                    p.id,
                    p.slug,
                    p.fs_slug,
                    p.label(),
                    p.rom_count,
                    p.url_logo,
                    p.updated_at,
                    serde_json::to_string(p)?
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn upsert_roms(&mut self, roms: &[Rom]) -> Result<()> {
        self.groups_changed();
        let tx = self.conn.transaction()?;
        {
            // Contentless FTS rows are replaced by deleting with the old values.
            let mut old = tx.prepare_cached("SELECT title, json FROM roms WHERE id = ?1")?;
            let mut fts_del = tx.prepare_cached(
                "INSERT INTO roms_fts (roms_fts, rowid, title, alt_names, fs_name) VALUES ('delete', ?1, ?2, ?3, ?4)",
            )?;
            let mut fts_add = tx.prepare_cached(
                "INSERT INTO roms_fts (rowid, title, alt_names, fs_name) VALUES (?1, ?2, ?3, ?4)",
            )?;
            let mut st = tx.prepare_cached(
                "INSERT INTO roms (id, platform_id, title, sort_key, fs_name, size_bytes, cover_small, cover_large, ra_id, updated_at, json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET platform_id = excluded.platform_id, title = excluded.title,
                   sort_key = excluded.sort_key, fs_name = excluded.fs_name, size_bytes = excluded.size_bytes,
                   cover_small = excluded.cover_small, cover_large = excluded.cover_large, ra_id = excluded.ra_id,
                   updated_at = excluded.updated_at, json = excluded.json",
            )?;
            for r in roms {
                let previous: Option<(String, String)> = old
                    .query_row([r.id], |row| Ok((row.get(0)?, row.get(1)?)))
                    .optional()?;
                if let Some((title, json)) = previous {
                    let prev: Rom = serde_json::from_str(&json)?;
                    fts_del.execute(params![
                        r.id,
                        title,
                        prev.alternative_names.join(" "),
                        prev.fs_name
                    ])?;
                }
                st.execute(params![
                    r.id,
                    r.platform_id,
                    r.title(),
                    sort_key(r),
                    r.fs_name,
                    r.fs_size_bytes,
                    r.path_cover_small.as_deref().filter(|s| !s.is_empty()),
                    r.path_cover_large.as_deref().filter(|s| !s.is_empty()),
                    r.ra_id,
                    r.updated_at,
                    serde_json::to_string(r)?
                ])?;
                fts_add.execute(params![
                    r.id,
                    r.title(),
                    r.alternative_names.join(" "),
                    r.fs_name
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Remove platforms (and their ROMs) the server no longer lists. Returns how many
    /// were removed.
    pub fn retain_platforms(&mut self, keep: &[i64]) -> Result<usize> {
        self.groups_changed();
        let keep: HashSet<i64> = keep.iter().copied().collect();
        let gone: Vec<i64> = self
            .ids("SELECT id FROM platforms")?
            .into_iter()
            .filter(|id| !keep.contains(id))
            .collect();
        if gone.is_empty() {
            return Ok(0);
        }
        let rom_ids: Vec<i64> = {
            let mut st = self
                .conn
                .prepare("SELECT id FROM roms WHERE platform_id = ?1")?;
            let mut out = Vec::new();
            for p in &gone {
                out.extend(
                    st.query_map([p], |r| r.get::<_, i64>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?,
                );
            }
            out
        };
        self.delete_roms(&rom_ids)?;
        let tx = self.conn.transaction()?;
        for p in &gone {
            tx.execute("DELETE FROM platforms WHERE id = ?1", [p])?;
        }
        tx.commit()?;
        Ok(gone.len())
    }

    /// Remove ROMs the server no longer lists. Returns how many were removed.
    pub fn retain_roms(&mut self, keep: &[i64]) -> Result<usize> {
        let keep: HashSet<i64> = keep.iter().copied().collect();
        let gone: Vec<i64> = self
            .ids("SELECT id FROM roms")?
            .into_iter()
            .filter(|id| !keep.contains(id))
            .collect();
        self.delete_roms(&gone)?;
        Ok(gone.len())
    }

    fn delete_roms(&mut self, ids: &[i64]) -> Result<()> {
        self.groups_changed();
        let tx = self.conn.transaction()?;
        {
            let mut old = tx.prepare_cached("SELECT title, json FROM roms WHERE id = ?1")?;
            let mut fts_del = tx.prepare_cached(
                "INSERT INTO roms_fts (roms_fts, rowid, title, alt_names, fs_name) VALUES ('delete', ?1, ?2, ?3, ?4)",
            )?;
            let mut del = tx.prepare_cached("DELETE FROM roms WHERE id = ?1")?;
            for id in ids {
                if let Some((title, json)) = old
                    .query_row([id], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                    })
                    .optional()?
                {
                    let prev: Rom = serde_json::from_str(&json)?;
                    fts_del.execute(params![
                        id,
                        title,
                        prev.alternative_names.join(" "),
                        prev.fs_name
                    ])?;
                }
                del.execute([id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    fn ids(&self, sql: &str) -> Result<Vec<i64>> {
        let mut st = self.conn.prepare(sql)?;
        let ids = st
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        Ok(ids)
    }

    // ---- reads -------------------------------------------------------------------------

    /// Platforms that have at least one cached ROM, by name.
    pub fn platforms(&self) -> Result<Vec<PlatformRow>> {
        let mut st = self.conn.prepare_cached(
            "SELECT p.id, p.slug, p.fs_slug, p.name, COUNT(r.id), p.logo
             FROM platforms p JOIN roms r ON r.platform_id = p.id
             GROUP BY p.id ORDER BY p.name COLLATE NOCASE",
        )?;
        let rows = st
            .query_map([], |r| {
                Ok(PlatformRow {
                    id: r.get(0)?,
                    slug: r.get(1)?,
                    fs_slug: r.get(2)?,
                    name: r.get(3)?,
                    rom_count: r.get(4)?,
                    logo: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Every cached platform, including ones without cached ROMs.
    pub fn platforms_all(&self) -> Result<Vec<PlatformRow>> {
        let mut st = self.conn.prepare_cached(
            "SELECT p.id, p.slug, p.fs_slug, p.name, (SELECT COUNT(*) FROM roms r WHERE r.platform_id = p.id), p.logo
             FROM platforms p ORDER BY p.name COLLATE NOCASE",
        )?;
        let rows = st
            .query_map([], |r| {
                Ok(PlatformRow {
                    id: r.get(0)?,
                    slug: r.get(1)?,
                    fs_slug: r.get(2)?,
                    name: r.get(3)?,
                    rom_count: r.get(4)?,
                    logo: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// A platform's entries grouped into games (see [`crate::group`]).
    pub fn platform_groups(&self, platform_id: i64) -> Result<Vec<crate::group::Group>> {
        Ok(self.group_index(platform_id)?.groups.clone())
    }

    /// Forget cached groups after games changed.
    fn groups_changed(&self) {
        self.groups.borrow_mut().clear();
    }

    fn group_index(&self, platform_id: i64) -> Result<std::sync::Arc<GroupIndex>> {
        if let Some(g) = self.groups.borrow().get(&platform_id) {
            return Ok(g.clone());
        }
        let g = std::sync::Arc::new(GroupIndex::new(self.compute_groups(platform_id)?));
        self.groups.borrow_mut().insert(platform_id, g.clone());
        Ok(g)
    }

    fn compute_groups(&self, platform_id: i64) -> Result<Vec<crate::group::Group>> {
        let mut st = self.conn.prepare_cached(GROUPS_SQL)?;
        let members = st
            .query_map([platform_id], |r| {
                let sib: Option<String> = r.get(2)?;
                let siblings = sib
                    .and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(&s).ok())
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|v| v["id"].as_i64())
                    .collect();
                Ok(crate::group::Member {
                    id: r.get(0)?,
                    fs_name: r.get(1)?,
                    siblings,
                    main: r.get::<_, Option<i64>>(3)?.unwrap_or(0) == 1,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(crate::group::group(&members))
    }

    /// The group a ROM belongs to.
    pub fn group_of(&self, rom_id: i64) -> Result<Option<crate::group::Group>> {
        let Some((row, _)) = self.rom(rom_id)? else {
            return Ok(None);
        };
        Ok(self.group_index(row.platform_id)?.get(rom_id).cloned())
    }

    /// A game's versions (itself included) as list rows, best first.
    pub fn versions_of(&self, rom_id: i64) -> Result<Vec<RomRow>> {
        let Some(g) = self.group_of(rom_id)? else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for id in std::iter::once(g.rep).chain(g.versions) {
            if let Some((r, _)) = self.rom(id)? {
                out.push(r);
            }
        }
        Ok(out)
    }

    /// Keep one row per game: representatives get their version count; versions and
    /// disc parts are replaced by (or merged into) their representative.
    fn collapse(&self, rows: Vec<RomRow>) -> Result<Vec<RomRow>> {
        let mut groups: HashMap<i64, std::sync::Arc<GroupIndex>> = HashMap::new();
        let mut seen = HashSet::new();
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let gs = match groups.get(&row.platform_id) {
                Some(g) => g.clone(),
                None => {
                    let g = self.group_index(row.platform_id)?;
                    groups.insert(row.platform_id, g.clone());
                    g
                }
            };
            let g = gs.get(row.id);
            let (rep, versions) = g.map_or((row.id, 0), |g| (g.rep, g.versions.len() as u32));
            if !seen.insert(rep) {
                continue;
            }
            let mut r = if rep == row.id {
                row
            } else {
                self.rom(rep)?.map(|(r, _)| r).unwrap_or(row)
            };
            r.versions = versions;
            out.push(r);
        }
        Ok(out)
    }

    pub fn roms(&self, platform_id: i64, order: SortOrder) -> Result<Vec<RomRow>> {
        let sql = match order {
            SortOrder::Title => {
                format!("{ROM_SELECT} WHERE platform_id = ?1 ORDER BY sort_key, id")
            }
            SortOrder::Newest => format!("{ROM_SELECT} WHERE platform_id = ?1 ORDER BY id DESC"),
        };
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st
            .query_map([platform_id], rom_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        self.collapse(rows)
    }

    pub fn rom(&self, id: i64) -> Result<Option<(RomRow, serde_json::Value)>> {
        let mut st = self.conn.prepare_cached(
            "SELECT roms.id, platform_id, title, fs_name, size_bytes, cover_small, cover_large, updated_at, json
             FROM roms WHERE id = ?1",
        )?;
        let row = st
            .query_row([id], |r| Ok((rom_row(r)?, r.get::<_, String>(8)?)))
            .optional()?;
        match row {
            Some((row, json)) => Ok(Some((row, serde_json::from_str(&json)?))),
            None => Ok(None),
        }
    }

    /// Full-text search over titles, alternative names and file names. Each word matches
    /// as a prefix ("zel oca" finds "The Legend of Zelda: Ocarina of Time").
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<RomRow>> {
        let terms: Vec<String> = query
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| format!("\"{w}\"*"))
            .collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "{ROM_SELECT} JOIN roms_fts ON roms_fts.rowid = roms.id WHERE roms_fts MATCH ?1 ORDER BY roms_fts.rank LIMIT ?2"
        );
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st
            .query_map(params![terms.join(" "), limit as i64], rom_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        self.collapse(rows)
    }

    /// Every small cover path, for warming the cover cache: installed games first, then
    /// each platform in the grid's title order.
    pub fn cover_paths(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare_cached(
            "SELECT cover_small FROM roms WHERE cover_small IS NOT NULL
             ORDER BY id NOT IN (SELECT rom_id FROM installs), platform_id, sort_key",
        )?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Up to `n` small cover paths per platform (most recently updated games first).
    pub fn platform_covers(&self, n: usize) -> Result<HashMap<i64, Vec<String>>> {
        let mut st = self.conn.prepare_cached(COVERS_SQL)?;
        let mut out: HashMap<i64, Vec<String>> = HashMap::new();
        let rows = st.query_map([n as i64], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (p, c) = row?;
            out.entry(p).or_default().push(c);
        }
        Ok(out)
    }

    // ---- installs and play sessions (device state) --------------------------------------

    pub fn set_install(&self, rom_id: i64, data: &str, size_bytes: u64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO installs (rom_id, data, size_bytes, installed_at) VALUES (?1, ?2, ?3, unixepoch())
             ON CONFLICT(rom_id) DO UPDATE SET data = excluded.data, size_bytes = excluded.size_bytes,
               installed_at = excluded.installed_at",
            params![rom_id, data, size_bytes as i64],
        )?;
        Ok(())
    }

    pub fn install(&self, rom_id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT data FROM installs WHERE rom_id = ?1",
                [rom_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn installed_ids(&self) -> Result<Vec<i64>> {
        self.ids("SELECT rom_id FROM installs")
    }

    pub fn remove_install(&self, rom_id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM installs WHERE rom_id = ?1", [rom_id])?;
        Ok(())
    }

    pub fn save_record(&self, rom_id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT data FROM save_sync WHERE rom_id = ?1",
                [rom_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_save_record(&self, rom_id: i64, data: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO save_sync (rom_id, data) VALUES (?1, ?2) ON CONFLICT(rom_id) DO UPDATE SET data = excluded.data",
            params![rom_id, data],
        )?;
        Ok(())
    }

    pub fn queue_play_session(&self, s: &QueuedSession) -> Result<()> {
        self.conn.execute(
            "INSERT INTO play_sessions (rom_id, start_time, end_time, duration_ms) VALUES (?1, ?2, ?3, ?4)",
            params![s.rom_id, s.start_time, s.end_time, s.duration_ms as i64],
        )?;
        Ok(())
    }

    /// Queued sessions, oldest first, with their queue ids.
    pub fn queued_play_sessions(&self) -> Result<Vec<(i64, QueuedSession)>> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, rom_id, start_time, end_time, duration_ms FROM play_sessions ORDER BY id",
        )?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    QueuedSession {
                        rom_id: r.get(1)?,
                        start_time: r.get(2)?,
                        end_time: r.get(3)?,
                        duration_ms: r.get::<_, i64>(4)? as u64,
                    },
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn delete_play_sessions(&self, ids: &[i64]) -> Result<()> {
        let mut st = self
            .conn
            .prepare_cached("DELETE FROM play_sessions WHERE id = ?1")?;
        for id in ids {
            st.execute([id])?;
        }
        Ok(())
    }

    /// Add a session to the play log (once: the same game and start time is kept).
    pub fn log_play(
        &self,
        rom_id: i64,
        started: i64,
        duration_ms: i64,
        device_id: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO play_log (rom_id, started, duration_ms, device_id) VALUES (?1, ?2, ?3, ?4)",
            params![rom_id, started, duration_ms, device_id],
        )?;
        Ok(())
    }

    /// Play statistics at `now` (unix seconds), with days in the time zone `offset`
    /// seconds east of UTC.
    pub fn play_stats(&self, now: i64, offset: i64, top: usize) -> Result<crate::PlayStats> {
        let mut st = self
            .conn
            .prepare_cached("SELECT rom_id, started, duration_ms FROM play_log")?;
        let log = st
            .query_map([], |r| {
                Ok(crate::stats::Entry {
                    rom_id: r.get(0)?,
                    started: r.get(1)?,
                    duration_ms: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let (mut stats, per) = crate::stats::summarize(&log, now, offset);
        let mut games: Vec<_> = per.into_iter().collect();
        games.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(&b.0)));
        let mut systems: HashMap<i64, i64> = HashMap::new();
        for (rom_id, (ms, sessions, last)) in games {
            let Some((rom, _)) = self.rom(rom_id)? else {
                continue;
            };
            *systems.entry(rom.platform_id).or_insert(0) += ms;
            if stats.top.len() < top {
                stats.top.push(crate::TopGame {
                    rom,
                    ms,
                    sessions,
                    last_played: last,
                });
            }
        }
        let names: HashMap<i64, String> = self
            .platforms_all()?
            .into_iter()
            .map(|p| (p.id, p.name))
            .collect();
        let mut systems: Vec<(String, i64)> = systems
            .into_iter()
            .filter_map(|(id, ms)| Some((names.get(&id)?.clone(), ms)))
            .collect();
        systems.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        systems.truncate(5);
        stats.systems = systems;
        Ok(stats)
    }

    pub fn queue_download(&self, rom_id: i64) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO download_queue (rom_id, seq)
             VALUES (?1, (SELECT COALESCE(MAX(seq), 0) + 1 FROM download_queue))",
            [rom_id],
        )?;
        Ok(())
    }

    pub fn unqueue_download(&self, rom_id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM download_queue WHERE rom_id = ?1", [rom_id])?;
        Ok(())
    }

    /// Queued downloads, oldest first.
    pub fn queued_downloads(&self) -> Result<Vec<i64>> {
        self.ids("SELECT rom_id FROM download_queue ORDER BY seq")
    }

    /// Store this user's data for a ROM (`rom_user`) as RomM returned it after a change.
    pub fn set_rom_user(&self, rom_id: i64, user: &serde_json::Value) -> Result<()> {
        self.groups_changed();
        self.conn.execute(
            "UPDATE roms SET json = json_set(json, '$.rom_user', json(?2)) WHERE id = ?1",
            params![rom_id, user.to_string()],
        )?;
        Ok(())
    }

    /// This user's data for a ROM (`rom_user`), if RomM sent it.
    pub fn rom_user(&self, rom_id: i64) -> Result<Option<serde_json::Value>> {
        let v: Option<String> = self
            .conn
            .query_row(
                "SELECT json_extract(json, '$.rom_user') FROM roms WHERE id = ?1",
                [rom_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok(v.and_then(|s| serde_json::from_str(&s).ok()))
    }

    /// Games on one of the user's play-status lists, by title.
    pub fn user_list(&self, list: UserList) -> Result<Vec<RomRow>> {
        let field = match list {
            UserList::Playing => "now_playing",
            UserList::Backlog => "backlogged",
        };
        let sql = format!(
            "{ROM_SELECT} WHERE json_extract(roms.json, '$.rom_user.{field}') = 1
             ORDER BY roms.sort_key, roms.id"
        );
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st
            .query_map([], rom_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Has the player marked this game as done with in RomM?
    pub fn is_finished(&self, rom_id: i64) -> Result<bool> {
        let sql = format!(
            "SELECT COALESCE(json_extract(json, '$.rom_user.status') IN ({DONE}), 0)
             FROM roms WHERE id = ?1"
        );
        Ok(self
            .conn
            .query_row(&sql, [rom_id], |r| r.get(0))
            .optional()?
            .unwrap_or(false))
    }

    /// Remember that a friend is playing at `now`. Sessions that a pause split (RomM
    /// starts a new one when a few heartbeats are late) are one.
    pub fn log_friend(&self, p: &FriendPlay, now: i64) -> Result<()> {
        const GAP: i64 = 900;
        let n = self.conn.execute(
            "UPDATE friend_log SET last_seen = MAX(last_seen, ?3), username = ?4
             WHERE rowid = (SELECT rowid FROM friend_log
                            WHERE user_id = ?1 AND rom_id = ?2 AND (started = ?5 OR last_seen > ?3 - ?6)
                            ORDER BY last_seen DESC LIMIT 1)",
            params![p.user_id, p.rom_id, now, p.username, p.started, GAP],
        )?;
        if n == 0 {
            self.conn.execute(
                "INSERT INTO friend_log (user_id, rom_id, started, last_seen, username, rom_name, platform)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![p.user_id, p.rom_id, p.started.min(now), now, p.username, p.rom_name, p.platform],
            )?;
        }
        Ok(())
    }

    /// What friends were seen playing since `since`, the latest first; `rom_id` for one game.
    pub fn friend_plays(&self, since: i64, rom_id: Option<i64>) -> Result<Vec<FriendPlay>> {
        let mut st = self.conn.prepare_cached(
            "SELECT user_id, username, rom_id, rom_name, platform, started, last_seen
             FROM friend_log WHERE last_seen >= ?1 AND (?2 IS NULL OR rom_id = ?2)
             ORDER BY last_seen DESC, started DESC LIMIT 200",
        )?;
        let rows = st
            .query_map(params![since, rom_id], |r| {
                Ok(FriendPlay {
                    user_id: r.get(0)?,
                    username: r.get(1)?,
                    rom_id: r.get(2)?,
                    rom_name: r.get(3)?,
                    platform: r.get(4)?,
                    started: r.get(5)?,
                    last_seen: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Downloaded games with their size on the device, largest first.
    pub fn installed_games(&self) -> Result<Vec<InstalledGame>> {
        let sql = &format!("SELECT roms.id, roms.platform_id, roms.title, roms.fs_name, roms.size_bytes,
                    roms.cover_small, roms.cover_large, roms.updated_at,
                    COALESCE(json_extract(roms.json, '$.platform_display_name'), ''),
                    installs.size_bytes, installs.installed_at,
                    NULLIF(MAX(COALESCE(played.last_played, 0),
                        COALESCE(unixepoch(json_extract(roms.json, '$.rom_user.last_played')), 0)), 0),
                    COALESCE(json_extract(roms.json, '$.rom_user.status') IN ({DONE}), 0)
             FROM installs
             JOIN roms ON roms.id = installs.rom_id
             LEFT JOIN played ON played.rom_id = roms.id
             ORDER BY installs.size_bytes DESC, roms.sort_key");
        let mut st = self.conn.prepare_cached(sql)?;
        let rows = st
            .query_map([], |r| {
                Ok(InstalledGame {
                    rom: rom_row(r)?,
                    platform: r.get(8)?,
                    disk_bytes: r.get::<_, i64>(9)?.max(0) as u64,
                    installed_at: r.get(10)?,
                    last_played: r.get(11)?,
                    finished: r.get(12)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn mark_played_now(&self, rom_id: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO played (rom_id, last_played) VALUES (?1, unixepoch())
             ON CONFLICT(rom_id) DO UPDATE SET last_played = excluded.last_played",
            [rom_id],
        )?;
        Ok(())
    }

    /// Recently played games, newest first: played here, or (per RomM) on any device.
    pub fn recently_played(&self, limit: usize) -> Result<Vec<RomRow>> {
        let sql = format!(
            "{ROM_SELECT}
             LEFT JOIN played ON played.rom_id = roms.id
             WHERE roms.id IN (SELECT rom_id FROM played
                UNION SELECT id FROM roms WHERE json_extract(json, '$.rom_user.last_played') IS NOT NULL)
             ORDER BY MAX(COALESCE(played.last_played, 0),
                          COALESCE(unixepoch(json_extract(roms.json, '$.rom_user.last_played')), 0)) DESC
             LIMIT ?1"
        );
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st
            .query_map([limit as i64], rom_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Games downloaded to this device, by title.
    pub fn installed_roms(&self) -> Result<Vec<RomRow>> {
        let sql = format!(
            "{ROM_SELECT} JOIN installs ON installs.rom_id = roms.id ORDER BY roms.sort_key, roms.id"
        );
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st
            .query_map([], rom_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Store RomM's recommendations for the user (ROM ids, best first).
    pub fn set_recommended(&self, ids: &[i64]) -> Result<()> {
        self.set_meta(META_RECOMMENDED, &serde_json::to_string(ids)?)
    }

    /// The recommended games that are in the cache, best first.
    pub fn recommended(&self) -> Result<Vec<RomRow>> {
        self.rows_in_order(&self.id_list(META_RECOMMENDED)?)
    }

    /// Store the games RomM says are like this one (ROM ids, most alike first).
    pub fn set_similar(&self, rom_id: i64, ids: &[i64]) -> Result<()> {
        self.set_meta(&format!("similar:{rom_id}"), &serde_json::to_string(ids)?)
    }

    /// The games like this one that are in the cache, one row per game, without the game
    /// itself or its other versions. None if RomM was never asked.
    pub fn similar(&self, rom_id: i64) -> Result<Option<Vec<RomRow>>> {
        let key = format!("similar:{rom_id}");
        if self.meta(&key)?.is_none() {
            return Ok(None);
        }
        let own = self.group_of(rom_id)?.map(|g| g.rep).unwrap_or(rom_id);
        let rows = self.collapse(self.rows_in_order(&self.id_list(&key)?)?)?;
        Ok(Some(
            rows.into_iter()
                .filter(|r| r.id != own && r.id != rom_id)
                .collect(),
        ))
    }

    fn id_list(&self, key: &str) -> Result<Vec<i64>> {
        Ok(self
            .meta(key)?
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default())
    }

    /// Rows for these ids in the same order, skipping ids not in the cache.
    fn rows_in_order(&self, ids: &[i64]) -> Result<Vec<RomRow>> {
        let sql = format!("{ROM_SELECT} WHERE roms.id = ?1");
        let mut st = self.conn.prepare_cached(&sql)?;
        let mut out = Vec::with_capacity(ids.len());
        for &id in ids {
            if let Some(r) = st.query_row([id], rom_row).optional()? {
                out.push(r);
            }
        }
        Ok(out)
    }

    /// What a filter looks at for each listed game. Installed and played count any
    /// version or disc of the game.
    fn facts(&self, ids: &[i64]) -> Result<Vec<(i64, crate::filter::Facts)>> {
        let mut meta = self.conn.prepare_cached(
            "SELECT json_extract(json, '$.metadatum.genres'), json_extract(json, '$.regions'),
                    json_extract(json, '$.metadatum.player_count'), json_extract(json, '$.metadatum.average_rating'),
                    json_extract(json, '$.rom_user.last_played')
             FROM roms WHERE id = ?1",
        )?;
        let mut installed = self
            .conn
            .prepare_cached("SELECT 1 FROM installs WHERE rom_id = ?1")?;
        let mut played = self
            .conn
            .prepare_cached("SELECT 1 FROM played WHERE rom_id = ?1")?;
        let list = |s: Option<String>| -> Vec<String> {
            s.and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
                .unwrap_or_default()
        };
        let mut out = Vec::with_capacity(ids.len());
        for &id in ids {
            let Some((genres, regions, players, rating, last_played)) = meta
                .query_row([id], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<f64>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                    ))
                })
                .optional()?
            else {
                continue;
            };
            let members: Vec<i64> = match self.group_of(id)? {
                Some(g) => std::iter::once(g.rep)
                    .chain(g.versions)
                    .chain(g.parts)
                    .collect(),
                None => vec![id],
            };
            let any = |st: &mut rusqlite::CachedStatement<'_>| -> Result<bool> {
                for m in &members {
                    if st.exists([m])? {
                        return Ok(true);
                    }
                }
                Ok(false)
            };
            let facts = crate::filter::Facts {
                genres: list(genres),
                regions: list(regions),
                max_players: players.as_deref().and_then(crate::filter::max_players),
                rating: rating.filter(|r| *r > 0.0),
                installed: any(&mut installed)?,
                played: last_played.is_some() || any(&mut played)?,
            };
            out.push((id, facts));
        }
        Ok(out)
    }

    /// The listed games the filter keeps, in the same order.
    pub fn filter_roms(&self, ids: &[i64], filter: &crate::RomFilter) -> Result<Vec<i64>> {
        if filter.is_empty() {
            return Ok(ids.to_vec());
        }
        Ok(self
            .facts(ids)?
            .into_iter()
            .filter(|(_, f)| filter.keeps(f))
            .map(|(id, _)| id)
            .collect())
    }

    /// The genres, regions and so on that the listed games have.
    pub fn filter_options(&self, ids: &[i64]) -> Result<crate::FilterOptions> {
        let facts = self.facts(ids)?;
        Ok(crate::filter::options(facts.iter().map(|(_, f)| f)))
    }

    /// A random game with cover art (for "Surprise me").
    pub fn random_rom(&self) -> Result<Option<RomRow>> {
        let sql =
            format!("{ROM_SELECT} WHERE roms.cover_small IS NOT NULL ORDER BY RANDOM() LIMIT 1");
        Ok(self.conn.query_row(&sql, [], rom_row).optional()?)
    }

    /// Discovery mode: up to `limit` games with cover art in random order. Versions of a
    /// game (same title and system) count once; the installed version is preferred.
    pub fn discover(&self, pool: DiscoverPool, limit: usize) -> Result<Vec<i64>> {
        let having = match pool {
            DiscoverPool::All => "1",
            DiscoverPool::Installed => "COUNT(installs.rom_id) > 0",
            DiscoverPool::Unplayed => "COUNT(played.rom_id) = 0",
        };
        let sql = format!(
            "SELECT COALESCE(MIN(CASE WHEN installs.rom_id IS NOT NULL THEN roms.id END), MIN(roms.id))
             FROM roms
             LEFT JOIN installs ON installs.rom_id = roms.id
             LEFT JOIN played ON played.rom_id = roms.id
             WHERE roms.cover_small IS NOT NULL
             GROUP BY roms.platform_id, roms.title
             HAVING {having}
             ORDER BY RANDOM() LIMIT ?1"
        );
        let mut st = self.conn.prepare(&sql)?;
        let ids = st
            .query_map([limit as i64], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        Ok(ids)
    }

    /// Replace all cached collections with the server's.
    pub fn replace_collections(&mut self, list: &[Collection]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM collections", [])?;
        for c in list {
            insert_collection(&tx, c)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Store one collection as the server returned it (after a change).
    pub fn upsert_collection(&self, c: &Collection) -> Result<()> {
        insert_collection(&self.conn, c)
    }

    /// Favourites first, then by name.
    pub fn collections(&self) -> Result<Vec<CollectionRow>> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, smart, name, is_favorite, rom_ids FROM collections
             ORDER BY is_favorite DESC, name COLLATE NOCASE, id",
        )?;
        let rows = st
            .query_map([], |r| {
                Ok(CollectionRow {
                    id: r.get(0)?,
                    smart: r.get(1)?,
                    name: r.get(2)?,
                    is_favorite: r.get(3)?,
                    rom_ids: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// The favourites collection, if the user has one.
    pub fn favourites(&self) -> Result<Option<CollectionRow>> {
        Ok(self
            .collections()?
            .into_iter()
            .find(|c| c.is_favorite && !c.smart))
    }

    /// Games of a collection that are in the cache, by title.
    pub fn collection_roms(&self, smart: bool, id: i64) -> Result<Vec<RomRow>> {
        let sql = format!(
            "{ROM_SELECT}
             JOIN json_each((SELECT rom_ids FROM collections WHERE smart = ?1 AND id = ?2)) j
               ON j.value = roms.id
             ORDER BY roms.sort_key, roms.id"
        );
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st
            .query_map(params![smart, id], rom_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Sync records of a game's save state files, by file name.
    pub fn state_records(&self, rom_id: i64) -> Result<HashMap<String, String>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT name, data FROM state_sync WHERE rom_id = ?1")?;
        let rows = st
            .query_map([rom_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<HashMap<_, _>>>()?;
        Ok(rows)
    }

    pub fn set_state_record(&self, rom_id: i64, name: &str, data: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO state_sync (rom_id, name, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(rom_id, name) DO UPDATE SET data = excluded.data",
            params![rom_id, name, data],
        )?;
        Ok(())
    }

    pub fn rom_count(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM roms", [], |r| r.get(0))?)
    }
}

fn insert_collection(conn: &Connection, c: &Collection) -> Result<()> {
    conn.execute(
        "INSERT INTO collections (smart, id, name, is_favorite, rom_ids) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(smart, id) DO UPDATE SET name = excluded.name,
           is_favorite = excluded.is_favorite, rom_ids = excluded.rom_ids",
        params![
            c.is_smart,
            c.id,
            c.name,
            c.is_favorite,
            serde_json::to_string(&c.rom_ids)?
        ],
    )?;
    Ok(())
}

const ROM_SELECT: &str = "SELECT roms.id, roms.platform_id, roms.title, roms.fs_name, roms.size_bytes, roms.cover_small, roms.cover_large, roms.updated_at FROM roms";

fn rom_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RomRow> {
    Ok(RomRow {
        id: r.get(0)?,
        platform_id: r.get(1)?,
        title: r.get(2)?,
        fs_name: r.get(3)?,
        size_bytes: r.get(4)?,
        cover_small: r.get(5)?,
        cover_large: r.get(6)?,
        updated_at: r.get(7)?,
        versions: 0,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    pub fn rom(id: i64, platform_id: i64, name: &str) -> Rom {
        serde_json::from_value(json!({
            "id": id, "platform_id": platform_id, "name": name, "fs_name": format!("{name}.bin"),
            "alternative_names": [], "updated_at": "2026-11-20T10:00:00"
        }))
        .unwrap()
    }

    pub fn platform(id: i64, name: &str) -> Platform {
        serde_json::from_value(
            json!({"id": id, "slug": name, "fs_slug": name, "name": name, "rom_count": 0}),
        )
        .unwrap()
    }

    /// Timing of what the home and systems screens read, with a library like a real one
    /// (8,600 games of about 20 kB each):
    /// `cargo test -p library-cache --release -- --ignored home_timing --nocapture`.
    #[test]
    #[ignore]
    fn home_timing() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = Cache::open(&dir.path().join("library.db")).unwrap();
        let systems: Vec<Platform> = (1..=30).map(|i| platform(i, &format!("s{i}"))).collect();
        c.upsert_platforms(&systems).unwrap();
        // Many small values, like RomM's metadata.
        let filler: Vec<_> = (0..260)
            .map(|i| json!({"id": i, "name": format!("Value number {i}"), "url": "/assets/some/path/file.png"}))
            .collect();
        let roms: Vec<Rom> = (1..=8600)
            .map(|i| {
                let mut r = rom(
                    i,
                    if i <= 2800 { 1 } else { 2 + i % 29 },
                    &format!("Game {i}"),
                );
                r.path_cover_small = Some(format!("/covers/{i}.webp"));
                r.extra.insert("filler".into(), json!(filler));
                r.extra.insert("sibling_roms".into(), json!([]));
                r.extra.insert(
                    "rom_user".into(),
                    json!({"now_playing": i % 2000 == 0, "backlogged": i % 1000 == 0,
                           "last_played": (i % 400 == 0).then_some("2026-11-20T10:00:00+00:00")}),
                );
                r
            })
            .collect();
        let t = std::time::Instant::now();
        c.upsert_roms(&roms).unwrap();
        eprintln!("upsert: {:?}", t.elapsed());
        let time = |name: &str, f: &dyn Fn() -> usize| {
            let t = std::time::Instant::now();
            let n = f();
            eprintln!("{name}: {n} rows in {:?}", t.elapsed());
        };
        time("platforms", &|| c.platforms().unwrap().len());
        time("platform_covers", &|| c.platform_covers(4).unwrap().len());
        time("recently_played", &|| c.recently_played(60).unwrap().len());
        time("playing", &|| c.user_list(UserList::Playing).unwrap().len());
        time("backlog", &|| c.user_list(UserList::Backlog).unwrap().len());
        time("roms, first time", &|| {
            c.roms(1, SortOrder::Title).unwrap().len()
        });
        time("roms, again", &|| {
            c.roms(1, SortOrder::Title).unwrap().len()
        });
        // The upgrade of a library from before the indexes.
        c.conn
            .execute_batch("DROP INDEX roms_now_playing; DROP INDEX roms_backlogged; DROP INDEX roms_last_played; DROP INDEX roms_covers; DROP INDEX roms_groups;")
            .unwrap();
        c.conn
            .pragma_update(None, "user_version", MIGRATIONS.len() - 1)
            .unwrap();
        drop(c);
        let t = std::time::Instant::now();
        let c = Cache::open(&dir.path().join("library.db")).unwrap();
        eprintln!("upgrade: {:?}", t.elapsed());
        assert_eq!(c.rom_count().unwrap(), 8600);
        assert_eq!(c.user_list(UserList::Backlog).unwrap().len(), 8);
    }

    /// Timing for big libraries: `cargo test -p library-cache --release -- --ignored big_platform --nocapture`.
    #[test]
    #[ignore]
    fn big_platform_timing() {
        let mut c = Cache::open_in_memory().unwrap();
        c.upsert_platforms(&[platform(1, "psx")]).unwrap();
        let roms: Vec<Rom> = (1..=8000)
            .map(|i| {
                // Every fourth game has a second version (a sibling).
                let mut r = rom(i, 1, &format!("Game {}", (i + 1) / 2));
                if i % 4 < 2 {
                    let other = if i % 2 == 1 { i + 1 } else { i - 1 };
                    r.extra
                        .insert("sibling_roms".into(), json!([{"id": other}]));
                }
                r
            })
            .collect();
        c.upsert_roms(&roms).unwrap();
        let t = std::time::Instant::now();
        let n = c.roms(1, SortOrder::Title).unwrap().len();
        eprintln!("roms(): {n} rows in {:?}", t.elapsed());
        let t = std::time::Instant::now();
        for id in [1, 4000, 7999] {
            c.group_of(id).unwrap();
        }
        eprintln!("group_of() x3: {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let n = c.search("game 1", 200).unwrap().len();
        eprintln!("search(): {n} rows in {:?}", t.elapsed());
    }

    #[test]
    fn cached_groups_follow_changes() {
        let mut c = Cache::open_in_memory().unwrap();
        c.upsert_platforms(&[platform(1, "snes")]).unwrap();
        c.upsert_roms(&[rom(1, 1, "Zelda (USA)"), rom(2, 1, "Zelda (Europe)")])
            .unwrap();
        assert_eq!(c.roms(1, SortOrder::Title).unwrap().len(), 2);
        // RomM now says they are versions of one game: the list shows one entry.
        let mut a = rom(1, 1, "Zelda (USA)");
        a.extra.insert("sibling_roms".into(), json!([{"id": 2}]));
        let mut b = rom(2, 1, "Zelda (Europe)");
        b.extra.insert("sibling_roms".into(), json!([{"id": 1}]));
        c.upsert_roms(&[a, b]).unwrap();
        assert_eq!(c.roms(1, SortOrder::Title).unwrap().len(), 1);
        // And a removed version leaves the group.
        c.retain_roms(&[1]).unwrap();
        assert_eq!(c.group_of(1).unwrap().map(|g| g.versions), Some(vec![]));
    }

    #[test]
    fn upsert_and_read() {
        let mut c = Cache::open_in_memory().unwrap();
        c.upsert_platforms(&[platform(1, "snes"), platform(2, "gba")])
            .unwrap();
        c.upsert_roms(&[
            rom(10, 1, "The Legend of Zelda"),
            rom(11, 1, "Aladdin"),
            rom(12, 1, "Contra"),
        ])
        .unwrap();
        let titles: Vec<_> = c
            .roms(1, SortOrder::Title)
            .unwrap()
            .into_iter()
            .map(|r| r.title)
            .collect();
        assert_eq!(titles, ["Aladdin", "Contra", "The Legend of Zelda"]);
        // gba has no ROMs, so it is hidden.
        assert_eq!(c.platforms().unwrap().len(), 1);
        assert_eq!(c.platforms().unwrap()[0].rom_count, 3);

        // Update in place.
        c.upsert_roms(&[rom(11, 1, "Aladdin (Rev 1)")]).unwrap();
        assert_eq!(c.rom(11).unwrap().unwrap().0.title, "Aladdin (Rev 1)");
        assert_eq!(c.rom_count().unwrap(), 3);
    }

    #[test]
    fn filters_by_cached_metadata_and_device_state() {
        let mut c = Cache::open_in_memory().unwrap();
        let mut a = rom(1, 1, "A");
        a.extra.insert(
            "metadatum".into(),
            json!({"genres": ["RPG"], "player_count": "1-2", "average_rating": 90.0}),
        );
        a.extra.insert("regions".into(), json!(["Japan"]));
        c.upsert_roms(&[a, rom(2, 1, "B"), rom(3, 1, "C")]).unwrap();
        c.set_install(3, "{}", 1).unwrap();
        c.mark_played_now(2).unwrap();
        let ids = [3, 2, 1];
        let keep = |f: crate::RomFilter| c.filter_roms(&ids, &f).unwrap();
        assert_eq!(keep(Default::default()), ids);
        let rpg = crate::RomFilter {
            genre: Some("RPG".into()),
            ..Default::default()
        };
        assert_eq!(keep(rpg), [1]);
        let multi = crate::RomFilter {
            multiplayer: true,
            ..Default::default()
        };
        assert_eq!(keep(multi), [1]);
        let here = crate::RomFilter {
            show: crate::Show::Installed,
            ..Default::default()
        };
        assert_eq!(keep(here), [3]);
        let new = crate::RomFilter {
            show: crate::Show::Unplayed,
            ..Default::default()
        };
        assert_eq!(keep(new), [3, 1]);
        let o = c.filter_options(&ids).unwrap();
        assert_eq!(
            (o.genres, o.regions),
            (vec!["RPG".to_string()], vec!["Japan".to_string()])
        );
        assert!(o.multiplayer && o.rated);
    }

    #[test]
    fn play_stats_rank_games_and_systems() {
        let mut c = Cache::open_in_memory().unwrap();
        c.upsert_platforms(&[platform(1, "SNES"), platform(2, "GBA")])
            .unwrap();
        c.upsert_roms(&[rom(1, 1, "A"), rom(2, 2, "B")]).unwrap();
        let now = 1_800_000_000;
        c.log_play(1, now - 100, 60_000, None).unwrap();
        // The same session again (from RomM's history) counts once.
        c.log_play(1, now - 100, 60_000, Some("deck")).unwrap();
        c.log_play(2, now - 50, 120_000, Some("tv")).unwrap();
        // A game no longer in the library counts in totals only.
        c.log_play(9, now - 10, 1_000, None).unwrap();
        let s = c.play_stats(now, 0, 10).unwrap();
        assert_eq!((s.sessions, s.games, s.total_ms), (3, 3, 181_000));
        let top: Vec<i64> = s.top.iter().map(|t| t.rom.id).collect();
        assert_eq!(top, [2, 1]);
        assert_eq!(
            s.systems,
            [("GBA".to_string(), 120_000), ("SNES".to_string(), 60_000)]
        );
    }

    #[test]
    fn similar_skips_the_game_itself() {
        let mut c = Cache::open_in_memory().unwrap();
        c.upsert_roms(&[rom(1, 1, "A"), rom(2, 1, "B"), rom(3, 1, "C")])
            .unwrap();
        assert_eq!(c.similar(1).unwrap(), None);
        c.set_similar(1, &[3, 1, 42, 2]).unwrap();
        let ids: Vec<i64> = c
            .similar(1)
            .unwrap()
            .unwrap()
            .iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(ids, [3, 2]);
    }

    #[test]
    fn recommended_keeps_server_order_and_skips_unknown_ids() {
        let mut c = Cache::open_in_memory().unwrap();
        assert!(c.recommended().unwrap().is_empty());
        c.upsert_roms(&[rom(1, 1, "A"), rom(2, 1, "B"), rom(3, 1, "C")])
            .unwrap();
        c.set_recommended(&[3, 99, 1]).unwrap();
        let ids: Vec<i64> = c.recommended().unwrap().iter().map(|r| r.id).collect();
        assert_eq!(ids, [3, 1]);
    }

    #[test]
    fn search_follows_updates_and_deletes() {
        let mut c = Cache::open_in_memory().unwrap();
        c.upsert_roms(&[rom(1, 1, "Super Metroid"), rom(2, 1, "Metroid Fusion")])
            .unwrap();
        assert_eq!(c.search("metr", 10).unwrap().len(), 2);
        assert_eq!(c.search("sup met", 10).unwrap()[0].id, 1);
        c.upsert_roms(&[rom(1, 1, "Super Mario World")]).unwrap();
        assert_eq!(c.search("metroid", 10).unwrap().len(), 1);
        assert_eq!(c.search("mario", 10).unwrap()[0].id, 1);
        c.retain_roms(&[1]).unwrap();
        assert!(c.search("fusion", 10).unwrap().is_empty());
        assert!(c.search("  ", 10).unwrap().is_empty());
        // Quotes and FTS syntax in the query are treated as plain text.
        assert!(c.search("\" OR *", 10).unwrap().is_empty());
    }

    #[test]
    fn lists_one_entry_per_game() {
        let mut c = Cache::open_in_memory().unwrap();
        let r = |id: i64, name: &str, sib: &[i64]| -> Rom {
            serde_json::from_value(json!({
                "id": id, "platform_id": 1, "name": "Alone in the Dark", "fs_name": name,
                "path_cover_small": "/c.png",
                "sibling_roms": sib.iter().map(|s| json!({"id": s})).collect::<Vec<_>>()
            }))
            .unwrap()
        };
        c.upsert_roms(&[
            r(1425, "Alone (USA) (Disc 1).chd", &[1424, 1426]),
            r(1424, "Alone (USA).m3u", &[1425, 1426]),
            r(1426, "Alone (USA) (Disc 2).chd", &[1424, 1425]),
            r(7, "Alone (Europe).m3u", &[]),
        ])
        .unwrap();
        let rows = c.roms(1, SortOrder::Title).unwrap();
        let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&1424) && ids.contains(&7));
        assert_eq!(c.group_of(1426).unwrap().unwrap().parts, vec![1425, 1426]);
        assert_eq!(c.search("alone", 10).unwrap().len(), 2);
    }

    #[test]
    fn play_status_lists_and_storage() {
        let mut c = Cache::open_in_memory().unwrap();
        c.upsert_roms(&[rom(1, 1, "Beta"), rom(2, 1, "Alpha"), rom(3, 1, "Gamma")])
            .unwrap();
        assert!(c.user_list(UserList::Playing).unwrap().is_empty());
        assert_eq!(c.rom_user(1).unwrap(), None);
        let user =
            json!({"now_playing": true, "backlogged": false, "status": "incomplete", "rating": 8});
        c.set_rom_user(1, &user).unwrap();
        c.set_rom_user(2, &json!({"now_playing": true, "backlogged": true}))
            .unwrap();
        assert_eq!(c.rom_user(1).unwrap().unwrap()["rating"], 8);
        let ids = |v: Vec<RomRow>| v.into_iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!(ids(c.user_list(UserList::Playing).unwrap()), [2, 1]);
        assert_eq!(ids(c.user_list(UserList::Backlog).unwrap()), [2]);
        // The rest of the game's data is kept.
        assert_eq!(c.rom(1).unwrap().unwrap().1["name"], "Beta");

        c.set_install(1, "{}", 100).unwrap();
        c.set_install(3, "{}", 900).unwrap();
        c.mark_played_now(1).unwrap();
        let games = c.installed_games().unwrap();
        assert_eq!(games.iter().map(|g| g.rom.id).collect::<Vec<_>>(), [3, 1]);
        assert_eq!(games[0].disk_bytes, 900);
        assert_eq!(games[0].last_played, None);
        assert!(games[1].last_played.is_some());
    }

    #[test]
    fn discover_pools() {
        let mut c = Cache::open_in_memory().unwrap();
        let covered = |id: i64, platform: i64, name: &str| -> Rom {
            serde_json::from_value(json!({
                "id": id, "platform_id": platform, "name": name,
                "fs_name": format!("{id}.bin"), "path_cover_small": "/c.png"
            }))
            .unwrap()
        };
        c.upsert_roms(&[
            covered(1, 1, "Alpha"),
            covered(2, 1, "Alpha"), // another version
            covered(3, 1, "Beta"),
            covered(4, 2, "Alpha"), // same title, other system
            rom(5, 1, "No cover"),
        ])
        .unwrap();
        let sorted = |mut v: Vec<i64>| {
            v.sort();
            v
        };
        assert_eq!(
            sorted(c.discover(DiscoverPool::All, 100).unwrap()),
            [1, 3, 4]
        );
        assert_eq!(c.discover(DiscoverPool::All, 2).unwrap().len(), 2);
        assert!(c.discover(DiscoverPool::Installed, 100).unwrap().is_empty());

        c.set_install(2, "{}", 10).unwrap();
        c.mark_played_now(3).unwrap();
        // The installed version stands for its game.
        assert_eq!(c.discover(DiscoverPool::Installed, 100).unwrap(), [2]);
        assert_eq!(
            sorted(c.discover(DiscoverPool::All, 100).unwrap()),
            [2, 3, 4]
        );
        assert_eq!(
            sorted(c.discover(DiscoverPool::Unplayed, 100).unwrap()),
            [2, 4]
        );
        c.mark_played_now(1).unwrap();
        assert_eq!(c.discover(DiscoverPool::Unplayed, 100).unwrap(), [4]);
    }

    #[test]
    fn random_rom_needs_a_cover() {
        let mut c = Cache::open_in_memory().unwrap();
        assert!(c.random_rom().unwrap().is_none());
        c.upsert_roms(&[rom(1, 1, "No cover")]).unwrap();
        assert!(c.random_rom().unwrap().is_none());
        let with: Rom = serde_json::from_value(json!({
            "id": 2, "platform_id": 1, "name": "Cover", "fs_name": "c.bin", "path_cover_small": "/c.png"
        }))
        .unwrap();
        c.upsert_roms(&[with]).unwrap();
        assert_eq!(c.random_rom().unwrap().unwrap().id, 2);
    }

    #[test]
    fn download_queue_keeps_order() {
        let c = Cache::open_in_memory().unwrap();
        for id in [5, 3, 9, 3] {
            c.queue_download(id).unwrap();
        }
        assert_eq!(c.queued_downloads().unwrap(), [5, 3, 9]);
        c.unqueue_download(3).unwrap();
        c.queue_download(3).unwrap();
        assert_eq!(c.queued_downloads().unwrap(), [5, 9, 3]);
    }

    #[test]
    fn recently_played_and_installed() {
        let mut c = Cache::open_in_memory().unwrap();
        let with_user = |id: i64, name: &str, last: Option<&str>| -> Rom {
            serde_json::from_value(json!({
                "id": id, "platform_id": 1, "name": name, "fs_name": "g.bin",
                "rom_user": {"last_played": last}
            }))
            .unwrap()
        };
        c.upsert_roms(&[
            with_user(1, "Old on RomM", Some("2020-01-01T00:00:00")),
            with_user(2, "Never", None),
            with_user(3, "Played here", None),
        ])
        .unwrap();
        c.mark_played_now(3).unwrap();
        let ids: Vec<i64> = c
            .recently_played(10)
            .unwrap()
            .iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(ids, [3, 1]);

        c.set_install(2, "{}", 1).unwrap();
        assert_eq!(c.installed_roms().unwrap()[0].id, 2);
    }

    #[test]
    fn installs_and_play_sessions() {
        let c = Cache::open_in_memory().unwrap();
        c.set_install(5, r#"{"launch":"/x"}"#, 100).unwrap();
        c.set_install(5, r#"{"launch":"/y"}"#, 200).unwrap();
        assert_eq!(c.install(5).unwrap().as_deref(), Some(r#"{"launch":"/y"}"#));
        assert_eq!(c.installed_ids().unwrap(), [5]);
        c.remove_install(5).unwrap();
        assert!(c.install(5).unwrap().is_none());

        assert!(c.save_record(5).unwrap().is_none());
        c.set_save_record(5, "{}").unwrap();
        c.set_save_record(5, r#"{"server_id":3}"#).unwrap();
        assert_eq!(
            c.save_record(5).unwrap().as_deref(),
            Some(r#"{"server_id":3}"#)
        );

        let s = QueuedSession {
            rom_id: 5,
            start_time: "2026-11-27T10:00:00Z".into(),
            end_time: "2026-11-27T10:30:00Z".into(),
            duration_ms: 1_800_000,
        };
        c.queue_play_session(&s).unwrap();
        c.queue_play_session(&s).unwrap();
        let q = c.queued_play_sessions().unwrap();
        assert_eq!(q.len(), 2);
        assert_eq!(q[0].1, s);
        c.delete_play_sessions(&[q[0].0]).unwrap();
        assert_eq!(c.queued_play_sessions().unwrap().len(), 1);
    }

    #[test]
    fn platform_covers_are_limited_per_platform() {
        let mut c = Cache::open_in_memory().unwrap();
        let with_cover = |id: i64, p: i64, updated: &str| -> Rom {
            serde_json::from_value(json!({
                "id": id, "platform_id": p, "name": format!("G{id}"), "fs_name": "g.bin",
                "path_cover_small": format!("/c/{id}.png"), "updated_at": updated
            }))
            .unwrap()
        };
        c.upsert_roms(&[
            with_cover(1, 1, "2026-01-01T00:00:00"),
            with_cover(2, 1, "2026-03-01T00:00:00"),
            with_cover(3, 1, "2026-02-01T00:00:00"),
            with_cover(4, 2, "2026-01-01T00:00:00"),
            rom(5, 2, "No cover"),
        ])
        .unwrap();
        let covers = c.platform_covers(2).unwrap();
        assert_eq!(covers[&1], ["/c/2.png", "/c/3.png"]);
        assert_eq!(covers[&2], ["/c/4.png"]);
    }

    #[test]
    fn retain_removes_missing() {
        let mut c = Cache::open_in_memory().unwrap();
        c.upsert_platforms(&[platform(1, "snes"), platform(2, "gba")])
            .unwrap();
        c.upsert_roms(&[rom(1, 1, "A"), rom(2, 2, "B"), rom(3, 2, "C")])
            .unwrap();
        assert_eq!(c.retain_roms(&[1, 2]).unwrap(), 1);
        assert_eq!(c.retain_platforms(&[1]).unwrap(), 1);
        assert_eq!(c.rom_count().unwrap(), 1);
        assert!(c.rom(2).unwrap().is_none());
    }

    #[test]
    fn collections_and_favourites() {
        let mut c = Cache::open_in_memory().unwrap();
        c.upsert_roms(&[
            rom(1, 1, "Zelda"),
            rom(2, 1, "Alundra"),
            rom(3, 1, "Metroid"),
        ])
        .unwrap();
        let col = |id, name: &str, ids: Vec<i64>, fav, smart| Collection {
            id,
            name: name.into(),
            rom_ids: ids,
            is_favorite: fav,
            is_smart: smart,
            updated_at: None,
        };
        c.replace_collections(&[
            col(5, "RPGs", vec![1, 2, 99], false, false),
            col(5, "Recent adds", vec![3], false, true),
            col(9, "Favourites", vec![3], true, false),
        ])
        .unwrap();
        let names: Vec<_> = c
            .collections()
            .unwrap()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, ["Favourites", "Recent adds", "RPGs"]);
        // Only games in the cache, by title; smart and regular ids don't clash.
        let ids = |rows: Vec<RomRow>| rows.into_iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!(ids(c.collection_roms(false, 5).unwrap()), [2, 1]);
        assert_eq!(ids(c.collection_roms(true, 5).unwrap()), [3]);
        assert_eq!(c.favourites().unwrap().unwrap().id, 9);
        c.upsert_collection(&col(9, "Favourites", vec![3, 1], true, false))
            .unwrap();
        assert_eq!(c.favourites().unwrap().unwrap().rom_ids, [3, 1]);
        c.replace_collections(&[]).unwrap();
        assert!(c.collections().unwrap().is_empty());
    }

    #[test]
    fn state_records_per_file() {
        let c = Cache::open_in_memory().unwrap();
        c.set_state_record(7, "Game.state", "a").unwrap();
        c.set_state_record(7, "Game.state1", "b").unwrap();
        c.set_state_record(7, "Game.state", "c").unwrap();
        let r = c.state_records(7).unwrap();
        assert_eq!((r.len(), r["Game.state"].as_str()), (2, "c"));
        assert!(c.state_records(8).unwrap().is_empty());
    }

    /// Every query of the home and systems screens must stay on its index.
    #[test]
    fn home_queries_do_not_scan_every_game() {
        let c = Cache::open_in_memory().unwrap();
        for (sql, index) in [
            (
                "SELECT id FROM roms WHERE json_extract(roms.json, '$.rom_user.now_playing') = 1 ORDER BY roms.sort_key, roms.id",
                "roms_now_playing",
            ),
            (
                "SELECT id FROM roms WHERE json_extract(roms.json, '$.rom_user.backlogged') = 1 ORDER BY roms.sort_key, roms.id",
                "roms_backlogged",
            ),
            (
                "SELECT id FROM roms WHERE json_extract(json, '$.rom_user.last_played') IS NOT NULL",
                "roms_last_played",
            ),
            (GROUPS_SQL, "COVERING INDEX roms_groups"),
            (COVERS_SQL, "COVERING INDEX roms_covers"),
        ] {
            let mut st = c
                .conn
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .unwrap();
            let args = vec![1i64; st.parameter_count()];
            let plan: Vec<String> = st
                .query_map(rusqlite::params_from_iter(args), |r| r.get(3))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            assert!(plan.iter().any(|l| l.contains(index)), "{sql}: {plan:?}");
        }
    }

    #[test]
    fn migrations_are_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("lib.db");
        Cache::open(&p).unwrap().set_meta("k", "v").unwrap();
        assert_eq!(
            Cache::open(&p).unwrap().meta("k").unwrap().as_deref(),
            Some("v")
        );
    }

    #[test]
    fn friends_sessions_are_remembered_and_joined() {
        let c = Cache::open_in_memory().unwrap();
        let play = |user, rom, started| FriendPlay {
            user_id: user,
            username: "Alex".into(),
            rom_id: rom,
            rom_name: "Game".into(),
            platform: "SNES".into(),
            started,
            last_seen: 0,
        };
        c.log_friend(&play(2, 9, 1000), 1060).unwrap();
        c.log_friend(&play(2, 9, 1000), 4000).unwrap();
        // A hiccup: RomM started a new session.
        c.log_friend(&play(2, 9, 4100), 4160).unwrap();
        c.log_friend(&play(3, 9, 4100), 4200).unwrap();
        // The next day.
        c.log_friend(&play(2, 9, 90_000), 90_600).unwrap();
        let got: Vec<_> = c
            .friend_plays(0, None)
            .unwrap()
            .iter()
            .map(|p| (p.user_id, p.started, p.last_seen))
            .collect();
        assert_eq!(got, [(2, 90_000, 90_600), (3, 4100, 4200), (2, 1000, 4160)]);
        assert_eq!(c.friend_plays(50_000, Some(9)).unwrap().len(), 1);
        assert!(c.friend_plays(0, Some(8)).unwrap().is_empty());
    }
}
