//! Recomps: native PC versions of console games, installed and started by RecompLauncher
//! (<https://github.com/elripalda/RecompLauncher>).
//!
//! RecompLauncher keeps its list of installed recomps in `library.json` and a copy of its
//! catalog in `cache/pc-catalog.json`. Romulus only reads those two. A catalog entry has
//! the game's IGDB number and console, and so does RomM, which is how a recomp is matched
//! to a game. `RecompLauncher --play <id>` starts one and stays until it is closed.

mod copy;

pub use copy::{CopyUse, copy_use};

use crate::play::Session;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use time::OffsetDateTime;

const APP: &str = "com.recomplauncher.app";
const FLATPAK: &str = "com.recomplauncher.RecompLauncher";
/// The name its processes have.
const PROCESS: &str = "recomplauncher";

/// RomM platform slug → the catalog's console, where a game is the same on both.
const CONSOLES: &[(&str, &str)] = &[
    ("psx", "ps1"),
    ("ps2", "ps2"),
    ("ps3", "ps3"),
    ("ps4", "ps4"),
    ("ps4--1", "ps4"),
    ("ps5", "ps5"),
    ("psp", "psp"),
    ("psvita", "vita"),
    ("n64", "n64"),
    ("ngc", "gc"),
    ("wii", "wii"),
    ("wiiu", "wiiu"),
    ("switch", "switch"),
    ("switch-2", "switch2"),
    ("nes", "nes"),
    ("famicom", "nes"),
    ("snes", "snes"),
    ("sfam", "snes"),
    ("gb", "gb"),
    ("gbc", "gbc"),
    ("gba", "gba"),
    ("nds", "ds"),
    ("3ds", "3ds"),
    ("new-nintendo-3ds", "3ds"),
    ("virtualboy", "vb"),
    ("dc", "dc"),
    ("saturn", "saturn"),
    ("genesis", "genesis"),
    ("sega32", "s32x"),
    ("gamegear", "gg"),
    ("xbox", "xbox"),
    ("xbox360", "x360"),
    ("arcade", "arcade"),
    ("amiga", "amiga"),
    ("atari2600", "atari2600"),
    ("tg16", "pce"),
    ("philips-cd-i", "cdi"),
];

/// How RecompLauncher is started.
#[derive(Debug, Clone, PartialEq)]
pub struct Launcher {
    program: String,
    args: Vec<String>,
    /// Its data folder.
    data: PathBuf,
}

/// The game a recomp is looked for.
#[derive(Debug, Clone, Default)]
pub struct Wanted {
    /// Its title and other names.
    pub titles: Vec<String>,
    pub platform_slug: String,
    pub igdb: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Recomp {
    /// What `--play` and links take.
    pub id: String,
    pub name: String,
    /// Players ran it on a Steam Deck.
    pub on_deck: bool,
}

/// The recomps of one game.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Found {
    /// The installed one (played last, when there are several).
    pub installed: Option<Recomp>,
    /// The best one to install, when none is.
    pub available: Option<Recomp>,
}

#[derive(Debug, Deserialize)]
struct Catalog {
    apps: Vec<App>,
}

#[derive(Debug, Deserialize)]
struct App {
    id: String,
    name: String,
    game: Option<String>,
    origin: Option<String>,
    systems: Option<Vec<String>>,
    downloads: Option<u64>,
    /// Not out yet.
    soon: Option<bool>,
    about: Option<About>,
    handheld: Option<Handheld>,
    /// The games of a recomp that has several.
    games: Option<Vec<Part>>,
}

#[derive(Debug, Deserialize)]
struct About {
    igdb: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct Handheld {
    ok: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct Part {
    id: String,
    name: String,
    about: Option<About>,
}

#[derive(Debug, Deserialize)]
struct Library {
    #[serde(default)]
    installed: HashMap<String, InstalledRecomp>,
}

#[derive(Debug, Deserialize)]
struct InstalledRecomp {
    path: Option<PathBuf>,
    last_played: Option<u64>,
}

/// A title without case, punctuation, "the" and tags in brackets.
fn plain(title: &str) -> String {
    let mut depth = 0u32;
    let kept: String = title
        .chars()
        .filter_map(|c| match c {
            '(' | '[' => {
                depth += 1;
                None
            }
            ')' | ']' => {
                depth = depth.saturating_sub(1);
                None
            }
            _ if depth > 0 => None,
            '\'' | '’' => None,
            '&' => Some('&'),
            c if c.is_alphanumeric() => Some(c),
            _ => Some(' '),
        })
        .collect();
    kept.to_lowercase()
        .replace('&', " and ")
        .split_whitespace()
        .filter(|w| *w != "the")
        .collect::<Vec<_>>()
        .join(" ")
}

impl App {
    /// This recomp for `want`: its id, with the game's own when it has several.
    fn play_id(&self, want: &Wanted, titles: &[String]) -> Option<String> {
        let same = |about: &Option<About>, name: &str| {
            let igdb = about.as_ref().and_then(|a| a.igdb);
            (igdb.is_some() && igdb == want.igdb) || titles.contains(&plain(name))
        };
        let parts = self.games.iter().flatten();
        for p in parts {
            if same(&p.about, &p.name) {
                return Some(format!("{}--{}", self.id, p.id));
            }
        }
        same(&self.about, self.game.as_deref().unwrap_or(&self.name)).then(|| self.id.clone())
    }

    fn recomp(&self, id: String) -> Recomp {
        Recomp {
            id,
            name: self.name.clone(),
            on_deck: self.handheld.as_ref().and_then(|h| h.ok) == Some(true),
        }
    }

    fn runs_on(&self, system: &str) -> bool {
        self.systems.iter().flatten().any(|s| s == system)
    }
}

fn find(catalog: &Catalog, library: &Library, want: &Wanted) -> Found {
    let Some((_, console)) = CONSOLES.iter().find(|(s, _)| *s == want.platform_slug) else {
        return Found::default();
    };
    let titles: Vec<String> = want
        .titles
        .iter()
        .map(|t| plain(t))
        .filter(|t| !t.is_empty())
        .collect();
    let hits: Vec<(&App, String)> = catalog
        .apps
        .iter()
        .filter(|a| a.origin.as_deref() == Some(console))
        .filter_map(|a| Some((a, a.play_id(want, &titles)?)))
        .collect();
    let installed = hits
        .iter()
        .filter_map(|h| Some((h, library.installed.get(&h.0.id)?)))
        // Its folder can be on a card that is out, or be deleted by hand.
        .filter(|(_, i)| i.path.as_ref().is_none_or(|p| p.is_dir()))
        .max_by_key(|(_, i)| i.last_played.unwrap_or(0))
        .map(|((a, id), _)| a.recomp(id.clone()));
    let available = installed
        .is_none()
        .then(|| {
            hits.iter()
                .filter(|(a, _)| a.soon != Some(true))
                // The Windows ones run too, through Proton.
                .filter(|(a, _)| a.runs_on("linux") || a.runs_on("windows"))
                .max_by_key(|(a, _)| (a.runs_on("linux"), a.downloads.unwrap_or(0)))
                .map(|(a, id)| a.recomp(id.clone()))
        })
        .flatten();
    Found {
        installed,
        available,
    }
}

/// The program in a desktop file's `Exec=` line, without its arguments.
fn exec_program(desktop: &str) -> Option<String> {
    let exec = desktop.lines().find_map(|l| l.strip_prefix("Exec="))?;
    let program = match exec.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?.0,
        None => exec.split_whitespace().next()?,
    };
    (!program.is_empty()).then(|| program.to_string())
}

/// Find RecompLauncher, if it has been used on this device. `data`: `~/.local/share`.
pub fn launcher(home: &Path, data: &Path) -> Option<Launcher> {
    let own = data.join(APP);
    if own.join("library.json").is_file() {
        // It writes this file each time it starts, so it has the copy used last.
        let entry = data.join("applications/recomplauncher-handler.desktop");
        let program = std::fs::read_to_string(entry)
            .ok()
            .and_then(|t| exec_program(&t))
            .map(PathBuf::from)
            .filter(|p| is_program(p))
            .or_else(|| newest_appimage(&home.join("Applications")))
            .or_else(|| {
                ["/usr/bin/recomplauncher", "/usr/local/bin/recomplauncher"]
                    .map(PathBuf::from)
                    .into_iter()
                    .find(|p| p.is_file())
            });
        if let Some(p) = program {
            return Some(Launcher {
                program: p.to_string_lossy().into_owned(),
                args: Vec::new(),
                data: own,
            });
        }
    }
    let sandboxed = home.join(".var/app").join(FLATPAK).join("data").join(APP);
    sandboxed.join("library.json").is_file().then(|| Launcher {
        program: "flatpak".into(),
        args: vec!["run".into(), FLATPAK.into()],
        data: sandboxed,
    })
}

/// A download cut short leaves an empty file.
fn is_program(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() > 0)
}

fn newest_appimage(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            name.starts_with("recomplauncher")
                && name.ends_with(".appimage")
                && is_program(&e.path())
        })
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

/// Reads the catalog again only when RecompLauncher has written a new one: it is 20 MB.
#[derive(Default)]
pub struct Recomps(std::sync::Mutex<Option<Loaded>>);

struct Loaded {
    file: PathBuf,
    written: SystemTime,
    catalog: Arc<Catalog>,
}

impl Recomps {
    /// The recomps of a game.
    pub fn find(&self, launcher: &Launcher, want: &Wanted) -> Result<Found> {
        let catalog = self.catalog(&launcher.data.join("cache/pc-catalog.json"))?;
        let text = std::fs::read(launcher.data.join("library.json"))?;
        let library: Library = serde_json::from_slice(&text)
            .map_err(|e| Error::Setup(format!("RecompLauncher's library: {e}")))?;
        Ok(find(&catalog, &library, want))
    }

    fn catalog(&self, file: &Path) -> Result<Arc<Catalog>> {
        let written = std::fs::metadata(file)?.modified()?;
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = &*kept
            && l.file == file
            && l.written == written
        {
            return Ok(l.catalog.clone());
        }
        let catalog: Catalog = serde_json::from_slice(&std::fs::read(file)?)
            .map_err(|e| Error::Setup(format!("RecompLauncher's catalog: {e}")))?;
        let catalog = Arc::new(catalog);
        *kept = Some(Loaded {
            file: file.into(),
            written,
            catalog: catalog.clone(),
        });
        Ok(catalog)
    }
}

/// The file RecompLauncher keeps while a recomp runs.
fn marker(data: &Path, id: &str) -> PathBuf {
    // Its games share one when a recomp has several.
    let recomp = id.split_once("--").map_or(id, |(r, _)| r);
    let name: String = recomp
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    data.join("playing").join(name)
}

fn command(launcher: &Launcher, args: &[&str]) -> tokio::process::Command {
    let mut env = Vec::new();
    // An AppImage loses Steam's overlay on its way in; RecompLauncher hands the game the one
    // named here, as in its own Steam shortcuts.
    let overlay: Vec<String> = std::env::var("LD_PRELOAD")
        .unwrap_or_default()
        .split([' ', ':'])
        .filter(|p| p.contains("gameoverlayrenderer"))
        .map(str::to_string)
        .collect();
    if !overlay.is_empty() {
        env.push(("RL_STEAM_OVERLAY".to_string(), overlay.join(" ")));
    }
    let mut cmd = crate::env::host_command_with(&launcher.program, &env, None);
    cmd.args(&launcher.args)
        .args(args)
        .stdin(std::process::Stdio::null())
        // Never a pipe: RecompLauncher stays open after the game, and would hold it.
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    tokio::process::Command::from(cmd)
}

/// Is this `/proc/<pid>/stat` a RecompLauncher that runs? One that has ended stays there as
/// a zombie ("Z") while `--play`, which started it, waits for the game.
fn is_running_launcher(stat: &str) -> bool {
    stat.split_once(" (")
        .and_then(|(_, rest)| rest.rsplit_once(") "))
        .is_some_and(|(name, rest)| name == PROCESS && !rest.starts_with('Z'))
}

/// How many RecompLauncher processes run. None where that can't be seen.
fn processes() -> Option<usize> {
    if crate::env::in_flatpak() {
        return None;
    }
    let running = std::fs::read_dir("/proc").ok()?.flatten().filter(|e| {
        std::fs::read_to_string(e.path().join("stat")).is_ok_and(|s| is_running_launcher(&s))
    });
    Some(running.count())
}

/// How long RecompLauncher may take to show itself, and be gone, before a start is given up.
const APPEARS: Duration = Duration::from_secs(20);
const GONE: Duration = Duration::from_secs(4);

/// A game's marker is touched every 20 seconds; one this old was left behind.
const STALE: Duration = Duration::from_secs(90);

/// Start recomp `id` and wait until it is closed. `started` is told when the game itself
/// runs: RecompLauncher syncs its save first, or asks for the player's copy of the game.
/// None: it never ran (set-up was closed, or the start was cancelled).
///
/// `stay`: wait for RecompLauncher itself, too. `--play` gives up on a game after five
/// minutes, but its set-up can take longer and starts the game at its end.
pub async fn play(
    launcher: &Launcher,
    id: &str,
    stay: bool,
    started: impl FnOnce(),
) -> Result<Option<Session>> {
    let pressed = SystemTime::now();
    let marker = marker(&launcher.data, id);
    let touched = || std::fs::metadata(&marker).and_then(|m| m.modified()).ok();
    tracing::info!("starting recomp {id} with {}", launcher.program);
    let mut child = command(launcher, &["--play", id])
        .spawn()
        .map_err(|e| Error::Setup(format!("could not start RecompLauncher: {e}")))?;
    let begun = Instant::now();
    let mut alone: Option<Instant> = None;
    let mut started = Some(started);
    let mut running: Option<(OffsetDateTime, Instant)> = None;
    let mut exit = None;
    loop {
        const TICK: Duration = Duration::from_millis(500);
        if exit.is_none() {
            if let Ok(status) = tokio::time::timeout(TICK, child.wait()).await {
                exit = Some(status?);
                if running.is_some() || !stay {
                    break;
                }
            }
        } else {
            tokio::time::sleep(TICK).await;
        }
        if running.is_some() {
            // The waiting process gave up before the game ran, so its marker tells.
            let gone = || touched().is_none_or(|at| at.elapsed().is_ok_and(|e| e > STALE));
            if exit.is_some() && gone() {
                break;
            }
            continue;
        }
        if touched().is_some_and(|at| at >= pressed) {
            running = Some((OffsetDateTime::now_utc(), Instant::now()));
            if let Some(f) = started.take() {
                f();
            }
            continue;
        }
        // Its window was closed meanwhile? Then only the waiting process itself is left.
        let waiting = usize::from(exit.is_none());
        let closed = processes().is_none_or(|n| n <= waiting);
        if exit.is_some() && closed {
            break;
        }
        if exit.is_none() && begun.elapsed() > APPEARS && processes().is_some() && closed {
            if alone.get_or_insert_with(Instant::now).elapsed() > GONE {
                tracing::info!("RecompLauncher was closed before {id} started");
                child.start_kill()?;
                child.wait().await?;
                break;
            }
        } else {
            alone = None;
        }
    }
    let Some((start, clock)) = running else {
        return Ok(None);
    };
    let duration_ms = clock.elapsed().as_millis() as u64;
    tracing::info!("recomp {id} closed after {} s", duration_ms / 1000);
    Ok(Some(Session {
        start,
        end: start + time::Duration::milliseconds(duration_ms as i64),
        duration_ms,
        exit_code: exit.and_then(|s| s.code()),
        stderr_tail: String::new(),
    }))
}

/// Open RecompLauncher where it offers to install recomp `id`, and wait until it is closed.
/// `big`: in its own controller interface.
pub async fn open_install(launcher: &Launcher, id: &str, big: bool) -> Result<()> {
    let link = format!("recomplauncher://install/{id}");
    let mut args = vec![link.as_str()];
    if big {
        args.push("--bigpicture");
    }
    let mut child = command(launcher, &args)
        .spawn()
        .map_err(|e| Error::Setup(format!("could not start RecompLauncher: {e}")))?;
    child.wait().await?;
    // One that was open already took the link over.
    while processes().is_some_and(|n| n > 0) {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Catalog {
        serde_json::from_value(serde_json::json!({ "apps": [
            { "id": "mm-win", "name": "Mask Port", "game": "The Legend of Zelda: Majora's Mask", "origin": "n64",
              "systems": ["windows"], "downloads": 900, "soon": null, "handheld": null, "games": null, "about": { "igdb": 1030 } },
            { "id": "mm", "name": "Zelda 64: Recompiled", "game": "The Legend of Zelda: Majora's Mask", "origin": "n64",
              "systems": ["linux", "windows"], "downloads": 500, "handheld": { "ok": true }, "about": { "igdb": 1030 } },
            { "id": "mm-soon", "name": "Next", "game": "The Legend of Zelda: Majora's Mask", "origin": "n64",
              "systems": ["linux"], "downloads": 9000, "soon": true, "about": { "igdb": 1030 } },
            { "id": "mm-3ds", "name": "Mask 3D", "game": "Majora's Mask 3D", "origin": "3ds",
              "systems": ["linux"], "about": { "igdb": 1030 } },
            { "id": "bundle", "name": "Two Towers and more", "game": "The Lord of the Rings", "origin": "xbox",
              "systems": ["windows"], "about": null,
              "games": [{ "id": "tt", "name": "The Two Towers", "about": { "igdb": 2965 } }, { "id": "rk", "name": "Return of the King" }] },
        ]}))
        .unwrap()
    }

    fn library(ids: &[(&str, u64)]) -> Library {
        Library {
            installed: ids
                .iter()
                .map(|(id, at)| {
                    let i = InstalledRecomp {
                        path: None,
                        last_played: Some(*at),
                    };
                    (id.to_string(), i)
                })
                .collect(),
        }
    }

    fn want(title: &str, slug: &str, igdb: Option<i64>) -> Wanted {
        Wanted {
            titles: vec![title.into()],
            platform_slug: slug.into(),
            igdb,
        }
    }

    fn id(r: Option<Recomp>) -> Option<String> {
        r.map(|r| r.id)
    }

    #[test]
    fn offers_the_linux_one_that_is_out() {
        let f = find(
            &catalog(),
            &library(&[]),
            &want("Whatever", "n64", Some(1030)),
        );
        assert_eq!(f.installed, None);
        assert_eq!(
            f.available,
            Some(Recomp {
                id: "mm".into(),
                name: "Zelda 64: Recompiled".into(),
                on_deck: true
            })
        );
    }

    #[test]
    fn an_installed_one_wins_and_the_last_played_of_several() {
        let w = want("x", "n64", Some(1030));
        let f = find(&catalog(), &library(&[("mm-win", 5)]), &w);
        assert_eq!(
            (id(f.installed), f.available),
            (Some("mm-win".into()), None)
        );
        let f = find(&catalog(), &library(&[("mm-win", 5), ("mm", 9)]), &w);
        assert_eq!(id(f.installed), Some("mm".into()));
    }

    #[test]
    fn a_recomp_whose_folder_is_gone_is_not_installed() {
        let mut l = library(&[("mm", 1)]);
        l.installed.get_mut("mm").unwrap().path = Some("/nowhere/at/all".into());
        let f = find(&catalog(), &l, &want("x", "n64", Some(1030)));
        assert_eq!(f.installed, None);
        assert_eq!(id(f.available), Some("mm".into()));
    }

    #[test]
    fn only_the_same_console_matches() {
        let f = |slug| find(&catalog(), &library(&[]), &want("x", slug, Some(1030))).available;
        assert_eq!(id(f("3ds")), Some("mm-3ds".into()));
        assert_eq!(id(f("gba")), None);
        assert_eq!(id(f("unheard-of")), None);
    }

    #[test]
    fn matches_by_title_without_an_igdb_number() {
        let w = want("Legend of Zelda, The: Majoras Mask (USA) [b]", "n64", None);
        assert_eq!(
            id(find(&catalog(), &library(&[]), &w).available),
            Some("mm".into())
        );
        assert_eq!(
            find(&catalog(), &library(&[]), &want("", "n64", None)),
            Found::default()
        );
    }

    #[test]
    fn matches_another_name_of_the_game() {
        let mut w = want("Majora's Mask: Special Edition", "n64", Some(1));
        assert_eq!(id(find(&catalog(), &library(&[]), &w).available), None);
        w.titles.push("The Legend of Zelda: Majora's Mask".into());
        assert_eq!(
            id(find(&catalog(), &library(&[]), &w).available),
            Some("mm".into())
        );
    }

    #[test]
    fn a_recomp_of_several_games_starts_the_right_one() {
        let f = |t: &str, i| id(find(&catalog(), &library(&[]), &want(t, "xbox", i)).available);
        assert_eq!(f("x", Some(2965)), Some("bundle--tt".into()));
        assert_eq!(f("Return of the King", None), Some("bundle--rk".into()));
        let data = Path::new("/d");
        assert_eq!(marker(data, "bundle--tt"), Path::new("/d/playing/bundle"));
    }

    #[test]
    fn reads_the_program_of_a_desktop_file() {
        let quoted = "[Desktop Entry]\nExec=\"/home/a b/RL (1).AppImage\" %u\n";
        assert_eq!(
            exec_program(quoted).as_deref(),
            Some("/home/a b/RL (1).AppImage")
        );
        assert_eq!(exec_program("Exec=/opt/rl %u").as_deref(), Some("/opt/rl"));
        assert_eq!(exec_program("Name=x"), None);
    }

    #[test]
    fn finds_the_launcher() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join(".local/share");
        assert_eq!(launcher(home.path(), &data), None);
        let own = data.join(APP);
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("library.json"), "{}").unwrap();
        // The entry names a copy that is gone; one in Applications is left.
        std::fs::create_dir_all(data.join("applications")).unwrap();
        std::fs::write(
            data.join("applications/recomplauncher-handler.desktop"),
            "Exec=\"/gone.AppImage\" %u",
        )
        .unwrap();
        let apps = home.path().join("Applications");
        std::fs::create_dir_all(&apps).unwrap();
        let copy = apps.join("RecompLauncher_0.95.0_amd64.AppImage");
        std::fs::write(&copy, "x").unwrap();
        std::fs::write(apps.join("RecompLauncher_0.96.0_amd64.AppImage"), "").unwrap();
        let l = launcher(home.path(), &data).unwrap();
        assert_eq!(l.program, copy.to_string_lossy());
        assert_eq!(l.data, own);
    }

    #[test]
    fn an_ended_launcher_is_not_running() {
        assert!(is_running_launcher("289382 (recomplauncher) S 285898 1 1"));
        assert!(!is_running_launcher("289400 (recomplauncher) Z 289382 1 1"));
        assert!(!is_running_launcher("289382 (romulus) S 285898 1 1"));
        assert!(!is_running_launcher(""));
    }

    /// A stand-in for RecompLauncher.
    #[cfg(target_os = "linux")]
    fn fake(dir: &Path, script: &str) -> Launcher {
        std::fs::create_dir_all(dir.join("playing")).unwrap();
        Launcher {
            program: "sh".into(),
            args: vec!["-c".into(), script.into(), dir.display().to_string()],
            data: dir.into(),
        }
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn times_the_game_from_when_it_runs() {
        let dir = tempfile::tempdir().unwrap();
        // One left behind by a crash doesn't count.
        let l = fake(
            dir.path(),
            r#"[ "$1 $2" = "--play mm" ] || exit 3; sleep 1; echo 1 > "$0/playing/mm"; sleep 2; rm "$0/playing/mm""#,
        );
        let old = std::fs::File::create(dir.path().join("playing/mm")).unwrap();
        old.set_modified(SystemTime::now() - Duration::from_secs(600))
            .unwrap();
        let mut told = false;
        let s = play(&l, "mm", false, || told = true)
            .await
            .unwrap()
            .unwrap();
        assert!(told);
        assert!((1000..2900).contains(&s.duration_ms), "{}", s.duration_ms);
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_start_that_never_happens_is_no_session() {
        let dir = tempfile::tempdir().unwrap();
        let l = fake(dir.path(), "exit 0");
        // `stay` waits for a RecompLauncher the player may have open on this computer.
        let stay = processes() == Some(0);
        assert!(play(&l, "mm", stay, || {}).await.unwrap().is_none());
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_long_set_up_still_ends_in_the_game() {
        let dir = tempfile::tempdir().unwrap();
        // A copy of `sleep` with RecompLauncher's name stays open after `--play` has given up.
        std::fs::copy("/usr/bin/sleep", dir.path().join(PROCESS)).unwrap();
        let l = fake(
            dir.path(),
            r#""$0/recomplauncher" 5 & (sleep 1; echo 1 > "$0/playing/mm"; sleep 2; rm "$0/playing/mm") & exit 0"#,
        );
        let s = play(&l, "mm", true, || {}).await.unwrap().unwrap();
        assert!((1000..3500).contains(&s.duration_ms), "{}", s.duration_ms);
    }

    /// With the real files on this computer.
    #[test]
    #[ignore = "needs RecompLauncher"]
    fn reads_the_real_catalog() {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let l = launcher(&home, &home.join(".local/share")).unwrap();
        let r = Recomps::default();
        let t = Instant::now();
        let f = r.find(&l, &want("", "psx", Some(7357))).unwrap();
        println!("{l:?}\n{f:?} in {:?}", t.elapsed());
        assert_eq!(id(f.installed), Some("parasite-eve-pc".into()));
    }
}
