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
    let s = |p: &Path| p.to_string_lossy().into_owned();
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let run = [s(&proton.script), "waitforexitandrun".into(), s(exe)];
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
        .or_else(|| exes.iter().max_by_key(score))
        .map(|e| e.0.clone())
}

/// Unpack every zip in `files` (a finished download): a zip directly in `system_dir`
/// into a folder named after it, one inside a game folder into that folder. The zips
/// are removed once unpacked. Returns the files now there, with their sizes, and the
/// install's root.
#[cfg(feature = "desktop")]
pub fn unpack(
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

        let (files, root) = unpack(std::slice::from_ref(&zp), &zp, &sys).unwrap();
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
