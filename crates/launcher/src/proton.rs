//! Windows games, run with Steam's Proton.
//!
//! Windows games go in a `windows` folder beside RetroDECK's system folders. A zip from
//! RomM is unpacked after the download, and the game's `.exe` is picked from what is
//! there ([`choose_exe`]).
//!
//! Proton comes from Steam: the official builds in a library's `steamapps/common`
//! (`Proton 9.0`, `Proton - Experimental`, ...) and community builds in
//! `compatibilitytools.d` (GE-Proton). A build whose `toolmanifest.vdf` asks for a Steam
//! Linux Runtime (Proton 8 and later ask for "sniper") runs inside it, as Steam does.
//!
//! Each game gets its own Wine prefix (`STEAM_COMPAT_DATA_PATH`) outside the game folder,
//! because Windows games keep their saves in it: removing a game never touches it.

use crate::{Error, Result};
use std::path::{Path, PathBuf};

/// The folder (beside RetroDECK's) Windows games go in.
pub const SYSTEM: &str = "windows";

/// RomM platform slugs for Windows (IGDB's `win`). Windows 3.x is DOSBox's, not Proton's.
const SLUGS: &[&str] = &["win", "windows", "pc-windows"];

/// Is this RomM platform Windows?
pub fn is_windows(fs_slug: &str, slug: &str) -> bool {
    SLUGS.contains(&fs_slug) || SLUGS.contains(&slug)
}

/// Is this install a Windows game?
pub fn is_install(system_dir: &Path) -> bool {
    system_dir.file_name().is_some_and(|n| n == SYSTEM)
}

/// A Proton build.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Proton {
    /// The folder name (`Proton 9.0`, `GE-Proton9-20`).
    pub name: String,
    /// Its `proton` script.
    pub script: PathBuf,
    /// The Steam Linux Runtime it runs in (its `_v2-entry-point`), when it asks for one.
    pub runtime: Option<PathBuf>,
    /// From `compatibilitytools.d` (a community build).
    pub community: bool,
}

/// Steam's own folder, where it has one: the `~/.steam/steam` link, the usual install,
/// then the Flatpak's.
pub fn steam_root(home: &Path) -> Option<PathBuf> {
    [
        home.join(".steam/steam"),
        home.join(".local/share/Steam"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ]
    .into_iter()
    .find(|p| p.join("steamapps").is_dir())
    .map(|p| p.canonicalize().unwrap_or(p))
}

/// The `"key" "value"` pairs of a VDF text file, in order (nesting is ignored).
fn vdf_pairs(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let mut parts = l.split('"').skip(1).step_by(2);
            Some((parts.next()?.to_string(), parts.next()?.to_string()))
        })
        .collect()
}

/// Steam's library folders (`steamapps` inside each), the main one first.
pub fn libraries(root: &Path) -> Vec<PathBuf> {
    let mut libs = vec![root.to_path_buf()];
    if let Ok(t) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
        for (k, v) in vdf_pairs(&t) {
            let p = PathBuf::from(v.replace("\\\\", "\\"));
            if k == "path" && p.join("steamapps").is_dir() && !libs.contains(&p) {
                libs.push(p);
            }
        }
    }
    libs
}

/// The folder Steam installed `appid` in, from its app manifest in any library.
fn app_dir(libs: &[PathBuf], appid: &str) -> Option<PathBuf> {
    libs.iter().find_map(|lib| {
        let steamapps = lib.join("steamapps");
        let t = std::fs::read_to_string(steamapps.join(format!("appmanifest_{appid}.acf"))).ok()?;
        let dir = vdf_pairs(&t)
            .into_iter()
            .find(|(k, _)| k == "installdir")?
            .1;
        let p = steamapps.join("common").join(dir);
        p.is_dir().then_some(p)
    })
}

/// The runtime a Proton build asks for, from its `toolmanifest.vdf`: `Ok(None)` when it
/// needs none, `Err` when it needs one that isn't installed.
fn runtime_for(tool: &Path, libs: &[PathBuf]) -> std::result::Result<Option<PathBuf>, String> {
    let Ok(t) = std::fs::read_to_string(tool.join("toolmanifest.vdf")) else {
        return Ok(None);
    };
    let Some((_, appid)) = vdf_pairs(&t)
        .into_iter()
        .find(|(k, _)| k == "require_tool_appid")
    else {
        return Ok(None);
    };
    app_dir(libs, &appid)
        .map(|d| d.join("_v2-entry-point"))
        .filter(|e| e.is_file())
        .map(Some)
        .ok_or(appid)
}

/// The numbers in a build's name, for putting newer ones first (`GE-Proton10-4` →
/// [10, 4], `Proton 9.0` → [9, 0]).
fn version(name: &str) -> Vec<u32> {
    name.split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .collect()
}

/// Order of preference: community builds (made for games outside Steam), then
/// official numbered releases, then Experimental; newest first within each.
fn rank(p: &Proton) -> (u8, std::cmp::Reverse<Vec<u32>>) {
    let n = p.name.to_ascii_lowercase();
    let group = if p.community {
        0
    } else if n.contains("experimental") || n.contains("hotfix") {
        2
    } else {
        1
    };
    (group, std::cmp::Reverse(version(&p.name)))
}

/// Every Proton build Steam has installed that can run, preferred first.
pub fn find(home: &Path) -> Vec<Proton> {
    let Some(root) = steam_root(home) else {
        return vec![];
    };
    let libs = libraries(&root);
    let mut dirs: Vec<(PathBuf, bool)> = Vec::new();
    for lib in &libs {
        if let Ok(rd) = std::fs::read_dir(lib.join("steamapps/common")) {
            dirs.extend(rd.flatten().map(|e| (e.path(), false)));
        }
    }
    for tools in [
        root.join("compatibilitytools.d"),
        home.join(".local/share/Steam/compatibilitytools.d"),
    ] {
        if let Ok(rd) = std::fs::read_dir(tools) {
            dirs.extend(rd.flatten().map(|e| (e.path(), true)));
        }
    }
    let mut out: Vec<Proton> = Vec::new();
    for (dir, community) in dirs {
        let script = dir.join("proton");
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !script.is_file() || out.iter().any(|p| p.name == name) {
            continue;
        }
        match runtime_for(&dir, &libs) {
            Ok(runtime) => out.push(Proton {
                name,
                script,
                runtime,
                community,
            }),
            Err(appid) => tracing::info!("{name} needs Steam tool {appid}, which isn't installed"),
        }
    }
    out.sort_by_key(rank);
    out
}

/// The build to use: the one named in the settings if it is there, else the preferred.
pub fn pick<'a>(found: &'a [Proton], chosen: Option<&str>) -> Option<&'a Proton> {
    chosen
        .and_then(|c| found.iter().find(|p| p.name == c))
        .or(found.first())
}

/// What to run for a game: program, arguments, extra environment and working folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub dir: PathBuf,
}

/// The command that starts `exe` with `proton`, using the Wine prefix in `prefix`.
pub fn command(proton: &Proton, steam: &Path, prefix: &Path, exe: &Path) -> Launch {
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    command_for(
        proton,
        steam,
        prefix,
        &[exe.to_string_lossy().into_owned()],
        &dir,
    )
}

/// The command that runs `windows_args` (a program and its arguments, as Wine takes
/// them) with `proton` in `dir`. Proton's `waitforexitandrun` first waits for
/// everything still running in the prefix to end, so a command run after an
/// installer also waits for the programs the installer started.
pub fn command_for(
    proton: &Proton,
    steam: &Path,
    prefix: &Path,
    windows_args: &[String],
    dir: &Path,
) -> Launch {
    let s = |p: &Path| p.to_string_lossy().into_owned();
    let dir = dir.to_path_buf();
    let run: Vec<String> = [s(&proton.script), "waitforexitandrun".into()]
        .into_iter()
        .chain(windows_args.iter().cloned())
        .collect();
    let (program, args) = match &proton.runtime {
        // As Steam starts a game: the runtime's entry point runs Proton inside it.
        Some(entry) => (
            s(entry),
            ["--verb=waitforexitandrun".to_string(), "--".into()]
                .into_iter()
                .chain(run)
                .collect(),
        ),
        None => (run[0].clone(), run[1..].to_vec()),
    };
    Launch {
        program,
        args,
        env: vec![
            ("STEAM_COMPAT_DATA_PATH".into(), s(prefix)),
            ("STEAM_COMPAT_CLIENT_INSTALL_PATH".into(), s(steam)),
            ("STEAM_COMPAT_INSTALL_PATH".into(), s(&dir)),
        ],
        dir,
    }
}

/// Screen sizes old Windows games were made for, smallest first.
pub const SCREEN_SIZES: &[&str] = &["640x480", "800x600", "1024x768"];

/// `launch` inside gamescope, which gives the game a screen of `size` (one of
/// [`SCREEN_SIZES`]) and enlarges that to the whole display, keeping its shape. For games
/// that draw a small picture in the middle of a modern screen. An unknown size changes
/// nothing.
pub fn scaled(launch: Launch, size: &str) -> Launch {
    let Some((w, h)) = SCREEN_SIZES
        .contains(&size)
        .then(|| size.split_once('x'))
        .flatten()
    else {
        return launch;
    };
    let args = ["-w", w, "-h", h, "-f", "--"]
        .into_iter()
        .map(String::from)
        .chain([launch.program])
        .chain(launch.args)
        .collect();
    Launch {
        program: "gamescope".into(),
        args,
        ..launch
    }
}

/// Parts of an `.exe` name that mark it as not the game: installers, uninstallers,
/// runtimes, crash reporters and setup tools.
const NOT_THE_GAME: &[&str] = &[
    "unins",
    "setup",
    "install",
    "redist",
    "vcredist",
    "vc_redist",
    "dxsetup",
    "dxwebsetup",
    "directx",
    "dotnet",
    "ndp4",
    "oalinst",
    "physx",
    "crash",
    "report",
    "ue4prereq",
    "ueprereq",
    "prereq",
    "helper",
    "update",
    "patch",
    "config",
    "settings",
    "dosbox",
    "notification_helper",
    "easyanticheat",
    "unitycrashhandler",
    // InstallShield's own programs, beside SETUP.EXE on old discs.
    "_isdel",
    "_ins",
];

/// Folders whose programs are support files, not the game.
const SUPPORT_DIRS: &[&str] = &[
    "redist",
    "_commonredist",
    "commonredist",
    "directx",
    "vcredist",
    "support",
    "thirdparty",
    "prerequisites",
    "__installer",
    "easyanticheat",
    "_redist",
];

/// Lower case letters and digits only, for comparing names.
fn squash(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// The program to start among a game's `files` (with their sizes), below `root`: not
/// an installer or tool, named like the game if one is, the least deep, then the
/// largest. Falls back to any `.exe` (a game that is only an installer).
pub fn choose_exe(files: &[(PathBuf, u64)], root: &Path, title: &str) -> Option<PathBuf> {
    best_exe(files, root, title, false)
}

/// The game on a disc whose installer added nothing, for old games that run straight
/// from their disc: at the top of the disc or named like the game, and never an
/// installer or tool (a disc also holds previews, registration tools and the like).
pub fn choose_on_disc(files: &[(PathBuf, u64)], disc: &Path, title: &str) -> Option<PathBuf> {
    let want = squash(title);
    let likely: Vec<(PathBuf, u64)> = files
        .iter()
        .filter(|(p, _)| {
            let stem = squash(&p.file_stem().unwrap_or_default().to_string_lossy());
            p.parent() == Some(disc) || (!want.is_empty() && stem == want)
        })
        .cloned()
        .collect();
    best_exe(&likely, disc, title, true)
}

/// See [`choose_exe`]; `strict` never falls back to an installer or tool.
fn best_exe(files: &[(PathBuf, u64)], root: &Path, title: &str, strict: bool) -> Option<PathBuf> {
    let want = squash(title);
    let exes: Vec<(&PathBuf, u64, Vec<String>)> = files
        .iter()
        .filter(|(p, _)| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
        .map(|(p, size)| {
            let parts = p
                .strip_prefix(root)
                .unwrap_or(p)
                .components()
                .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
                .collect();
            (p, *size, parts)
        })
        .collect();
    let usable = |parts: &[String]| {
        let Some((name, dirs)) = parts.split_last() else {
            return false;
        };
        !NOT_THE_GAME.iter().any(|w| name.contains(w))
            && !dirs.iter().any(|d| SUPPORT_DIRS.contains(&d.as_str()))
    };
    let score = |(_, size, parts): &&(&PathBuf, u64, Vec<String>)| {
        let stem = squash(parts.last().map_or("", |n| n.trim_end_matches(".exe")));
        let named =
            !want.is_empty() && !stem.is_empty() && (want.contains(&stem) || stem.contains(&want));
        // Unreal games: the real program is deep in Binaries/Win64, the small one at the
        // top starts it; either works, the top one is preferred like any other.
        (named, std::cmp::Reverse(parts.len()), *size)
    };
    exes.iter()
        .filter(|e| usable(&e.2))
        .max_by_key(score)
        .or_else(|| exes.iter().filter(|_| !strict).max_by_key(score))
        .map(|e| e.0.clone())
}

/// Unpack every zip in `files` (a finished download): a zip directly in `system_dir`
/// into a folder named after it, one inside a game folder into that folder. The zips
/// are removed once unpacked. Returns the files now there, with their sizes, and the
/// install's root.
#[cfg(feature = "desktop")]
fn unpack_zips(
    files: &[PathBuf],
    root: &Path,
    system_dir: &Path,
) -> Result<(Vec<(PathBuf, u64)>, PathBuf)> {
    use std::io::Read;
    let mut out = Vec::new();
    let mut root = root.to_path_buf();
    for f in files {
        let is_zip = f.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if !is_zip {
            out.push((
                f.clone(),
                std::fs::metadata(f).map(|m| m.len()).unwrap_or(0),
            ));
            continue;
        }
        let dest = if f.parent() == Some(system_dir) {
            let stem = f
                .file_stem()
                .ok_or_else(|| Error::BadLayout("zip without a name".into()))?;
            let d = system_dir.join(stem);
            root = d.clone();
            d
        } else {
            f.parent().unwrap_or(system_dir).to_path_buf()
        };
        let mut zip = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(f)?))
            .map_err(|e| Error::BadLayout(format!("{}: {e}", f.display())))?;
        let need: u64 = (0..zip.len())
            .filter_map(|i| zip.by_index_raw(i).ok().map(|e| e.size()))
            .sum();
        let free = fs4::available_space(system_dir)?;
        if !crate::install::fits(need, free) {
            return Err(Error::NoSpace {
                need_mb: need.div_ceil(1 << 20),
                free_mb: free / (1 << 20),
            });
        }
        tracing::info!("unpacking {} into {}", f.display(), dest.display());
        for i in 0..zip.len() {
            let mut entry = zip
                .by_index(i)
                .map_err(|e| Error::BadLayout(format!("{}: {e}", f.display())))?;
            // Never outside the destination (a "zip slip" path is skipped).
            let Some(rel) = entry.enclosed_name() else {
                continue;
            };
            let path = dest.join(rel);
            if entry.is_dir() {
                std::fs::create_dir_all(&path)?;
                continue;
            }
            if let Some(p) = path.parent() {
                std::fs::create_dir_all(p)?;
            }
            let mut w = std::fs::File::create(&path)?;
            let mut buf = vec![0u8; 1 << 20];
            loop {
                let n = entry.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                std::io::Write::write_all(&mut w, &buf[..n])?;
            }
            out.push((path, entry.size()));
        }
        std::fs::remove_file(f)?;
    }
    Ok((out, root))
}

/// A Windows game after [`unpack`].
#[derive(Debug, Clone, PartialEq)]
pub struct Unpacked {
    /// Every file of the install, with its size.
    pub files: Vec<(PathBuf, u64)>,
    pub root: PathBuf,
    /// Unpacked installer discs, in order (empty for a game that runs as it is).
    pub discs: Vec<PathBuf>,
}

/// Is there room for `need` more bytes next to `dir`?
#[cfg(feature = "desktop")]
fn room_for(need: u64, dir: &Path) -> Result<()> {
    let free = fs4::available_space(dir)?;
    if crate::install::fits(need, free) {
        Ok(())
    } else {
        Err(Error::NoSpace {
            need_mb: need.div_ceil(1 << 20),
            free_mb: free / (1 << 20),
        })
    }
}

/// Unpack a finished download: zips first (see [`unpack_zips`]), then disc images
/// (`.iso`, `.cue` with its `.bin`, a lone `.bin`), each into a folder named after it
/// in the game's folder. Images and zips are removed once unpacked.
#[cfg(feature = "desktop")]
pub fn unpack(files: &[PathBuf], root: &Path, system_dir: &Path) -> Result<Unpacked> {
    let (mut files, mut root) = unpack_zips(files, root, system_dir)?;
    let ext = |p: &Path| {
        p.extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    // The data files of cue sheets are read through their sheet.
    let mut used: Vec<PathBuf> = Vec::new();
    for (f, _) in files.iter().filter(|(f, _)| ext(f) == "cue") {
        if let Ok(bin) = crate::disc::cue_data_file(f) {
            used.push(bin);
        }
    }
    let mut images: Vec<PathBuf> = files
        .iter()
        .map(|(f, _)| f.clone())
        .filter(|f| crate::disc::is_image(f) && !used.contains(f))
        .collect();
    images.sort_by_key(|f| f.file_name().map(|n| n.to_ascii_lowercase()));
    if images.is_empty() {
        return Ok(Unpacked {
            files,
            root,
            discs: vec![],
        });
    }
    // A loose image: its game folder is named after it.
    if !root.is_dir() {
        let stem = images[0]
            .file_stem()
            .ok_or_else(|| Error::BadLayout("disc image without a name".into()))?;
        root = system_dir.join(stem);
    }
    let mut discs = Vec::new();
    for img in &images {
        let stem = img
            .file_stem()
            .ok_or_else(|| Error::BadLayout("disc image without a name".into()))?;
        let dest = root.join(stem);
        room_for(crate::disc::data_size(img)?, system_dir)?;
        tracing::info!("unpacking disc {} into {}", img.display(), dest.display());
        let u = crate::disc::unpack(img, &dest)?;
        let label = dest.join(".windows-label");
        if label.is_file() {
            files.push((label, u.label.len() as u64));
        }
        files.extend(u.files);
        // The image (and a cue sheet's data file) is not needed any more.
        let mut gone = vec![img.clone()];
        if ext(img) == "cue"
            && let Ok(bin) = crate::disc::cue_data_file(img)
        {
            gone.push(bin);
        }
        for g in &gone {
            std::fs::remove_file(g)?;
        }
        files.retain(|(f, _)| !gone.contains(f));
        discs.push(dest);
    }
    Ok(Unpacked { files, root, discs })
}

/// The installer on an unpacked disc: what `autorun.inf` opens, else a top-level
/// `setup`/`install`/`autorun` program, else any top-level program.
pub fn choose_setup(disc: &Path) -> Option<PathBuf> {
    let top: Vec<PathBuf> = std::fs::read_dir(disc)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    let named = |want: &str| {
        top.iter()
            .find(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(want))
            })
            .cloned()
    };
    let is_exe = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    let from_autorun = named("autorun.inf")
        .and_then(|inf| std::fs::read(inf).ok())
        .and_then(|bytes| {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            text.lines().find_map(|l| {
                let (k, v) = l.split_once('=')?;
                if !k.trim().eq_ignore_ascii_case("open") {
                    return None;
                }
                let v = v.trim();
                let prog = match v.strip_prefix('"') {
                    Some(q) => q.split('"').next()?,
                    None => v.split_whitespace().next()?,
                };
                // Only a program at the top of the disc (`setup.exe`, `.\setup.exe`).
                let prog = prog.trim_start_matches(".\\");
                (!prog.contains(['\\', '/'])).then(|| named(prog)).flatten()
            })
        })
        .filter(is_exe);
    from_autorun
        .or_else(|| {
            ["setup.exe", "install.exe", "autorun.exe", "autoplay.exe"]
                .iter()
                .find_map(|n| named(n))
        })
        .or_else(|| top.iter().filter(|p| is_exe(p)).min().cloned())
}

/// Drive letters for discs: D:, E:, ...
pub fn drive_letter(i: usize) -> Option<char> {
    (b'd'..=b'z').nth(i).map(char::from)
}

/// The Wine prefix's `C:` folder.
pub fn drive_c(prefix: &Path) -> PathBuf {
    prefix.join("pfx/drive_c")
}

/// Every Windows program in the prefix's `C:` outside `C:\windows`, for spotting what an
/// installer added.
pub fn programs_in(prefix: &Path) -> Vec<(PathBuf, u64)> {
    let c = drive_c(prefix);
    let mut out = Vec::new();
    let mut stack = vec![(c.clone(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                let windows = depth == 0
                    && p.file_name()
                        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("windows"));
                if !windows && depth < 12 {
                    stack.push((p, depth + 1));
                }
            } else if ft.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
                out.push((p, e.metadata().map(|m| m.len()).unwrap_or(0)));
            }
        }
    }
    out
}

/// What Romulus remembers about a Windows game in its prefix.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct PrefixState {
    /// A disc game: the program the installer put there.
    #[serde(skip_serializing_if = "Option::is_none")]
    exe: Option<PathBuf>,
    /// When that was: files changed later can be saves (see [`crate::winsaves`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    installed: Option<std::time::SystemTime>,
    /// The screen size to give the game (see [`scaled`]); the display's own when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    screen: Option<String>,
}

fn read_state(prefix: &Path) -> PrefixState {
    std::fs::read(state_path(prefix))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write_state(prefix: &Path, s: &PrefixState) -> Result<()> {
    std::fs::create_dir_all(prefix)?;
    std::fs::write(
        state_path(prefix),
        serde_json::to_vec_pretty(s).map_err(|e| Error::Setup(e.to_string()))?,
    )?;
    Ok(())
}

/// The screen size chosen for a game, if one is.
pub fn screen_size(prefix: &Path) -> Option<String> {
    read_state(prefix)
        .screen
        .filter(|s| SCREEN_SIZES.contains(&s.as_str()))
}

/// Remember the screen size for a game; `None` for the display's own.
pub fn set_screen_size(prefix: &Path, size: Option<&str>) -> Result<()> {
    if size.is_some_and(|s| !SCREEN_SIZES.contains(&s)) {
        return Err(Error::Setup("unknown screen size".into()));
    }
    let mut s = read_state(prefix);
    s.screen = size.map(str::to_string);
    write_state(prefix, &s)
}

fn state_path(prefix: &Path) -> PathBuf {
    prefix.join("romulus.json")
}

/// The installed program of a disc game, if it was installed and is still there. An
/// installer's tool on the disc doesn't count: Romulus 0.10.8 remembered those when the
/// installer had failed, and the game has to be installed again.
pub fn installed_exe(prefix: &Path) -> Option<PathBuf> {
    let exe = read_state(prefix).exe?;
    let name = exe.file_name()?.to_string_lossy().to_ascii_lowercase();
    let tool = !exe.starts_with(drive_c(prefix)) && NOT_THE_GAME.iter().any(|w| name.contains(w));
    (!tool && exe.is_file()).then_some(exe)
}

/// When a disc game's installer ended.
pub fn installed_time(prefix: &Path) -> Option<std::time::SystemTime> {
    read_state(prefix).installed
}

pub fn remember_exe(prefix: &Path, exe: &Path) -> Result<()> {
    let mut s = read_state(prefix);
    s.exe = Some(exe.to_path_buf());
    s.installed = Some(std::time::SystemTime::now());
    write_state(prefix, &s)
}

/// Point drives D:, E:, ... of the prefix at the unpacked discs (Wine's
/// `dosdevices/d:` links). Only links are ever replaced.
///
/// Wine gives free letters to the PC's own drives (USB sticks, SD cards) as `d::` links to
/// the device, and removes the `d:` link of such a letter whenever that drive isn't
/// mounted. So the device link goes too; Wine then gives the drive another letter.
pub fn link_drives(prefix: &Path, discs: &[PathBuf]) -> Result<()> {
    let dev = prefix.join("pfx/dosdevices");
    std::fs::create_dir_all(&dev)?;
    for (i, disc) in discs.iter().enumerate() {
        let Some(l) = drive_letter(i) else { break };
        let device = dev.join(format!("{l}::"));
        if std::fs::symlink_metadata(&device).is_ok_and(|m| m.file_type().is_symlink()) {
            std::fs::remove_file(&device)?;
        }
        let link = dev.join(format!("{l}:"));
        if let Ok(m) = std::fs::symlink_metadata(&link) {
            if !m.file_type().is_symlink() {
                return Err(Error::Setup(format!(
                    "{} is not a link; leaving it alone",
                    link.display()
                )));
            }
            if std::fs::read_link(&link).ok().as_deref() == Some(disc.as_path()) {
                continue;
            }
            std::fs::remove_file(&link)?;
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(disc, &link)?;
    }
    Ok(())
}

/// The Windows command (run with [`command_for`]) that makes the disc drives CD drives
/// in Wine's registry, which installers look for.
pub fn cdrom_command(n: usize) -> Vec<String> {
    let adds: Vec<String> = (0..n)
        .filter_map(drive_letter)
        .map(|l| format!("reg add HKLM\\Software\\Wine\\Drives /v {l}: /d cdrom /f"))
        .collect();
    vec!["cmd".into(), "/c".into(), adds.join(" & ")]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    #[test]
    fn knows_windows_platforms() {
        assert!(is_windows("win", "win"));
        assert!(is_windows("", "windows"));
        assert!(!is_windows("win3x", "win3x"));
        assert!(!is_windows("psx", "psx"));
    }

    #[test]
    fn finds_proton_builds_and_their_runtime() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join(".local/share/Steam");
        let common = root.join("steamapps/common");
        touch(&common.join("Proton 8.0/proton"), "");
        touch(
            &common.join("Proton 8.0/toolmanifest.vdf"),
            "\"manifest\"\n{\n  \"commandline\" \"/proton %verb%\"\n  \"require_tool_appid\" \"1628350\"\n}\n",
        );
        touch(&common.join("Proton 9.0 (Beta)/proton"), "");
        touch(
            &common.join("Proton 9.0 (Beta)/toolmanifest.vdf"),
            "\"require_tool_appid\" \"1628350\"",
        );
        touch(&common.join("Proton - Experimental/proton"), "");
        touch(&common.join("Proton 7.0/proton"), "");
        // Asks for a runtime that isn't installed: skipped.
        touch(&common.join("Proton Broken/proton"), "");
        touch(
            &common.join("Proton Broken/toolmanifest.vdf"),
            "\"require_tool_appid\" \"999\"",
        );
        touch(&common.join("Some Game/game.exe"), "");
        touch(&common.join("SteamLinuxRuntime_sniper/_v2-entry-point"), "");
        touch(
            &root.join("steamapps/appmanifest_1628350.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"1628350\"\n\t\"installdir\"\t\t\"SteamLinuxRuntime_sniper\"\n}\n",
        );
        touch(&root.join("compatibilitytools.d/GE-Proton9-20/proton"), "");
        touch(&root.join("compatibilitytools.d/GE-Proton10-4/proton"), "");

        let found = find(home.path());
        let names: Vec<&str> = found.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "GE-Proton10-4",
                "GE-Proton9-20",
                "Proton 9.0 (Beta)",
                "Proton 8.0",
                "Proton 7.0",
                "Proton - Experimental"
            ]
        );
        let p8 = &found[3];
        assert!(
            p8.runtime
                .as_ref()
                .unwrap()
                .ends_with("SteamLinuxRuntime_sniper/_v2-entry-point")
        );
        assert_eq!(found[4].runtime, None);
        assert_eq!(pick(&found, Some("Proton 7.0")).unwrap().name, "Proton 7.0");
        assert_eq!(pick(&found, Some("gone")).unwrap().name, "GE-Proton10-4");
        assert_eq!(pick(&[], None), None);
    }

    #[test]
    fn reads_extra_libraries() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join(".local/share/Steam");
        let sd = home.path().join("sd");
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        std::fs::create_dir_all(sd.join("steamapps")).unwrap();
        touch(
            &root.join("steamapps/libraryfolders.vdf"),
            &format!(
                "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
                root.display(),
                sd.display()
            ),
        );
        let libs = libraries(&root);
        assert_eq!(libs, [root, sd]);
    }

    #[test]
    fn builds_the_command_steam_would() {
        let p = Proton {
            name: "Proton 9.0".into(),
            script: "/s/common/Proton 9.0/proton".into(),
            runtime: Some("/s/common/SteamLinuxRuntime_sniper/_v2-entry-point".into()),
            community: false,
        };
        let l = command(
            &p,
            Path::new("/s"),
            Path::new("/data/proton/12"),
            Path::new("/roms/windows/Game/game.exe"),
        );
        assert_eq!(
            l.program,
            "/s/common/SteamLinuxRuntime_sniper/_v2-entry-point"
        );
        assert_eq!(
            l.args,
            [
                "--verb=waitforexitandrun",
                "--",
                "/s/common/Proton 9.0/proton",
                "waitforexitandrun",
                "/roms/windows/Game/game.exe"
            ]
        );
        assert_eq!(l.dir, Path::new("/roms/windows/Game"));
        assert!(
            l.env
                .contains(&("STEAM_COMPAT_DATA_PATH".into(), "/data/proton/12".into()))
        );
        let bare = command(
            &Proton { runtime: None, ..p },
            Path::new("/s"),
            Path::new("/p"),
            Path::new("/g/a.exe"),
        );
        assert_eq!(bare.program, "/s/common/Proton 9.0/proton");
        assert_eq!(bare.args, ["waitforexitandrun", "/g/a.exe"]);
    }

    #[test]
    fn chooses_the_games_exe() {
        let root = Path::new("/w/Hollow Quest");
        let f = |p: &str, s: u64| (root.join(p), s);
        let files = vec![
            f("unins000.exe", 3_000_000),
            f("setup.exe", 90_000_000),
            f("_CommonRedist/vcredist_x64.exe", 20_000_000),
            f("HollowQuest.exe", 600_000),
            f("tools/editor.exe", 80_000_000),
            f("UnityCrashHandler64.exe", 1_000_000),
            f("data.pak", 900_000_000),
        ];
        assert_eq!(
            choose_exe(&files, root, "Hollow Quest"),
            Some(root.join("HollowQuest.exe"))
        );
        // No exe named like the game: the least deep, then the largest.
        let files = vec![f("bin/a.exe", 10), f("run.exe", 5), f("go.exe", 7)];
        assert_eq!(choose_exe(&files, root, "Other"), Some(root.join("go.exe")));
        // Only an installer: use it.
        let files = vec![f("setup.exe", 10)];
        assert_eq!(choose_exe(&files, root, "X"), Some(root.join("setup.exe")));
        assert_eq!(choose_exe(&[f("readme.txt", 1)], root, "X"), None);
    }

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/disc.iso")
    }

    #[test]
    fn unpacks_installer_discs_and_finds_the_setup() {
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("windows");
        let game = sys.join("Hollow Quest");
        std::fs::create_dir_all(&game).unwrap();
        let d1 = game.join("Hollow Quest (Disc 1).iso");
        let d2 = game.join("Hollow Quest (Disc 2).iso");
        std::fs::copy(fixture(), &d1).unwrap();
        std::fs::copy(fixture(), &d2).unwrap();
        let u = unpack(&[d2.clone(), d1.clone()], &game, &sys).unwrap();
        assert_eq!(u.root, game);
        assert_eq!(
            u.discs,
            [
                game.join("Hollow Quest (Disc 1)"),
                game.join("Hollow Quest (Disc 2)")
            ]
        );
        assert!(!d1.exists() && !d2.exists());
        assert!(
            u.files
                .iter()
                .all(|(f, _)| f.starts_with(&game) && f.is_file())
        );
        assert!(u.files.iter().any(|(f, _)| f.ends_with(".windows-label")));
        // autorun.inf says `open=SETUP.EXE /auto`.
        assert_eq!(
            choose_setup(&u.discs[0]),
            Some(u.discs[0].join("SETUP.EXE"))
        );
    }

    #[test]
    fn a_loose_disc_gets_a_game_folder() {
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("windows");
        std::fs::create_dir_all(&sys).unwrap();
        let iso = sys.join("Neon Rally.iso");
        std::fs::copy(fixture(), &iso).unwrap();
        let u = unpack(std::slice::from_ref(&iso), &iso, &sys).unwrap();
        assert_eq!(u.root, sys.join("Neon Rally"));
        assert_eq!(u.discs, [sys.join("Neon Rally/Neon Rally")]);
    }

    #[test]
    fn setup_without_autorun() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("Install.EXE"), "");
        touch(&dir.path().join("readme.txt"), "");
        assert_eq!(
            choose_setup(dir.path()),
            Some(dir.path().join("Install.EXE"))
        );
        let other = tempfile::tempdir().unwrap();
        touch(&other.path().join("game.exe"), "");
        assert_eq!(
            choose_setup(other.path()),
            Some(other.path().join("game.exe"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn links_disc_drives_and_remembers_the_installed_game() {
        let dir = tempfile::tempdir().unwrap();
        let prefix = dir.path().join("proton/7");
        let discs = [dir.path().join("d1"), dir.path().join("d2")];
        link_drives(&prefix, &discs).unwrap();
        link_drives(&prefix, &discs[1..]).unwrap();
        let dev = prefix.join("pfx/dosdevices");
        assert_eq!(std::fs::read_link(dev.join("d:")).unwrap(), discs[1]);
        assert_eq!(std::fs::read_link(dev.join("e:")).unwrap(), discs[1]);
        assert_eq!(
            cdrom_command(2)[2],
            "reg add HKLM\\Software\\Wine\\Drives /v d: /d cdrom /f & reg add HKLM\\Software\\Wine\\Drives /v e: /d cdrom /f"
        );

        assert_eq!(installed_exe(&prefix), None);
        let c = drive_c(&prefix);
        touch(&c.join("windows/system32/notepad.exe"), "");
        let before = programs_in(&prefix);
        assert!(before.is_empty());
        let exe = c.join("Program Files/Hollow Quest/HQ.exe");
        touch(&exe, "MZ");
        touch(&c.join("Program Files/Hollow Quest/uninst.exe"), "");
        let new = programs_in(&prefix);
        assert_eq!(choose_exe(&new, &c, "Hollow Quest"), Some(exe.clone()));
        remember_exe(&prefix, &exe).unwrap();
        assert_eq!(installed_exe(&prefix), Some(exe.clone()));
        std::fs::remove_file(&exe).unwrap();
        assert_eq!(installed_exe(&prefix), None);
    }

    #[cfg(unix)]
    #[test]
    fn disc_drives_take_the_letter_from_a_usb_stick() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let prefix = dir.path().join("proton/7");
        let dev = prefix.join("pfx/dosdevices");
        std::fs::create_dir_all(&dev).unwrap();
        symlink("/dev/sdd", dev.join("d::")).unwrap();
        symlink("/dev/sdd3", dev.join("e::")).unwrap();
        let disc = dir.path().join("d1");
        link_drives(&prefix, std::slice::from_ref(&disc)).unwrap();
        assert_eq!(std::fs::read_link(dev.join("d:")).unwrap(), disc);
        assert!(std::fs::symlink_metadata(dev.join("d::")).is_err());
        // Letters no disc needs stay as Wine set them.
        assert!(std::fs::symlink_metadata(dev.join("e::")).is_ok());
        // Also when the disc's own link is already right.
        symlink("/dev/sdd", dev.join("d::")).unwrap();
        link_drives(&prefix, std::slice::from_ref(&disc)).unwrap();
        assert!(std::fs::symlink_metadata(dev.join("d::")).is_err());
        assert_eq!(std::fs::read_link(dev.join("d:")).unwrap(), disc);
    }

    /// The programs of the "JumpStart 2nd Grade" disc.
    #[test]
    fn a_failed_installer_does_not_make_its_tools_the_game() {
        let disc = Path::new("/w/JumpStart 2nd Grade");
        let f = |p: &str, s: u64| (disc.join(p), s);
        let files = vec![
            f("_ISDEL.EXE", 8_192),
            f("SETUP.EXE", 59_392),
            f("JSPREV/PREV32.EXE", 400_000),
            f("NETMARK/NETMKT32.EXE", 300_000),
            f("SUPPORT/AUTORUN/AUTORUN.EXE", 90_000),
            f("SUPPORT/W32/2G.EXE", 689_664),
        ];
        let title = "JumpStart 2nd Grade";
        assert_eq!(choose_on_disc(&files, disc, title), None);
        // Discs that do hold the game itself.
        let mut top = files.clone();
        top.push(f("JS2ND.EXE", 5));
        assert_eq!(
            choose_on_disc(&top, disc, title),
            Some(disc.join("JS2ND.EXE"))
        );
        let mut named = files;
        named.push(f("WIN/JumpStart2ndGrade.exe", 5));
        assert_eq!(
            choose_on_disc(&named, disc, title),
            Some(disc.join("WIN/JumpStart2ndGrade.exe"))
        );
        // What its installer really adds to C:.
        let c = Path::new("/p/pfx/drive_c");
        let new = vec![
            (
                c.join("users/steamuser/AppData/Local/Temp/_ISTMP1.DIR/IsUninst.Exe"),
                306_688,
            ),
            (c.join("KA/2G/2G.EXE"), 689_664),
        ];
        assert_eq!(choose_exe(&new, c, title), Some(c.join("KA/2G/2G.EXE")));
    }

    #[test]
    fn scales_a_small_game_with_gamescope() {
        let l = Launch {
            program: "/s/entry".into(),
            args: vec!["--".into(), "/p/proton".into()],
            env: vec![("A".into(), "b".into())],
            dir: "/g".into(),
        };
        let s = scaled(l.clone(), "640x480");
        assert_eq!(s.program, "gamescope");
        assert_eq!(
            s.args,
            [
                "-w",
                "640",
                "-h",
                "480",
                "-f",
                "--",
                "/s/entry",
                "--",
                "/p/proton"
            ]
        );
        assert_eq!((&s.env, &s.dir), (&l.env, &l.dir));
        assert_eq!(scaled(l.clone(), "1x1"), l);
    }

    #[test]
    fn remembers_the_screen_size_beside_the_installed_game() {
        let dir = tempfile::tempdir().unwrap();
        // Also before the game ever ran (no prefix yet).
        let prefix = dir.path().join("proton/7");
        assert_eq!(screen_size(&prefix), None);
        set_screen_size(&prefix, Some("640x480")).unwrap();
        let exe = drive_c(&prefix).join("KA/2G/2G.EXE");
        touch(&exe, "MZ");
        remember_exe(&prefix, &exe).unwrap();
        assert_eq!(screen_size(&prefix).as_deref(), Some("640x480"));
        assert!(set_screen_size(&prefix, Some("9x9")).is_err());
        set_screen_size(&prefix, None).unwrap();
        assert_eq!(screen_size(&prefix), None);
        assert_eq!(installed_exe(&prefix), Some(exe.clone()));
        // The file Romulus 0.10.9 and earlier wrote.
        touch(
            &prefix.join("romulus.json"),
            &serde_json::json!({ "exe": exe }).to_string(),
        );
        assert_eq!(installed_exe(&prefix), Some(exe));
        assert_eq!(screen_size(&prefix), None);
    }

    #[test]
    fn forgets_an_installer_tool_remembered_as_the_game() {
        let dir = tempfile::tempdir().unwrap();
        let prefix = dir.path().join("proton/7");
        std::fs::create_dir_all(&prefix).unwrap();
        let tool = dir.path().join("disc/_ISDEL.EXE");
        touch(&tool, "MZ");
        remember_exe(&prefix, &tool).unwrap();
        assert_eq!(installed_exe(&prefix), None);
        // A game that runs from its disc is fine.
        let game = dir.path().join("disc/JS2ND.EXE");
        touch(&game, "MZ");
        remember_exe(&prefix, &game).unwrap();
        assert_eq!(installed_exe(&prefix), Some(game));
        // So is anything the installer put on C:.
        let odd = drive_c(&prefix).join("Game/Setup.exe");
        touch(&odd, "MZ");
        remember_exe(&prefix, &odd).unwrap();
        assert_eq!(installed_exe(&prefix), Some(odd));
    }

    #[test]
    fn unpacks_a_zip_into_a_game_folder() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("windows");
        std::fs::create_dir_all(&sys).unwrap();
        let zp = sys.join("Hollow Quest.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zp).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("HollowQuest.exe", o).unwrap();
        z.write_all(b"MZ").unwrap();
        z.start_file("data/level1.dat", o).unwrap();
        z.write_all(b"level").unwrap();
        z.start_file("../escape.txt", o).unwrap();
        z.write_all(b"no").unwrap();
        z.finish().unwrap();

        let Unpacked { files, root, discs } = unpack(std::slice::from_ref(&zp), &zp, &sys).unwrap();
        assert!(discs.is_empty());
        assert_eq!(root, sys.join("Hollow Quest"));
        assert!(!zp.exists());
        assert!(!dir.path().join("escape.txt").exists());
        let mut names: Vec<_> = files.iter().map(|(p, _)| p.clone()).collect();
        names.sort();
        assert_eq!(
            names,
            [root.join("HollowQuest.exe"), root.join("data/level1.dat")]
        );
        assert_eq!(
            choose_exe(&files, &root, "Hollow Quest"),
            Some(root.join("HollowQuest.exe"))
        );
    }
}
