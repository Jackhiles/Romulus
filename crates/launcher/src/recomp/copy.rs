//! Does an installed recomp still need the game file it was set up from?
//!
//! Most do: they read it each time they start, some even though nothing in their set-up says
//! so. Only `prepare.keeps_copy` in a recomp's `recomplauncher.json` promises that its set-up
//! kept everything, also for building it again after an update. This is the rule behind
//! RecompLauncher's own Free Up Space, and anything it can't tell counts as "needed".

use super::Launcher;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

/// What a recomp has to do with a game file on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyUse {
    /// It was set up from this file and still needs it.
    Needed,
    /// It was set up from this file and runs without it.
    Spare,
}

#[derive(Debug, Deserialize)]
struct Library {
    #[serde(default)]
    installed: BTreeMap<String, Setup>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Setup {
    path: PathBuf,
    /// The installed release.
    tag: String,
    /// The release its last finished set-up was for.
    set_up: String,
    build_cut: bool,
    local: bool,
    setup_inputs: BTreeMap<String, PathBuf>,
    /// Disc images it unpacked, by input.
    unpacked_from: BTreeMap<String, PathBuf>,
    player_games: Vec<PlayerGame>,
    /// Copies of the rules it kept: the release's own, and RecompLauncher's.
    release_file: Option<Value>,
    ours_file: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct PlayerGame {
    file: PathBuf,
}

impl Setup {
    fn picks(&self) -> impl Iterator<Item = &PathBuf> {
        self.setup_inputs
            .values()
            .chain(self.unpacked_from.values())
            .chain(self.player_games.iter().map(|g| &g.file))
    }

    /// The rules it was set up by. Several copies can be here, of which one counts.
    fn rules(&self) -> Vec<Value> {
        let own = std::fs::read(self.path.join("recomplauncher.json"))
            .ok()
            .and_then(|t| serde_json::from_slice(&t).ok());
        own.into_iter().chain(self.release_file.clone()).collect()
    }

    /// A path in the rules. None for one that isn't surely a place of the recomp's own.
    fn fill(&self, path: &str) -> Option<PathBuf> {
        let data = self.path.join("recompdata");
        let full = path
            .replace("{data}", &data.to_string_lossy())
            .replace("{install}", &self.path.to_string_lossy());
        let full = PathBuf::from(full);
        let plain = !full.to_string_lossy().contains('{')
            && !full.components().any(|c| c == Component::ParentDir);
        (plain && full.is_absolute()).then_some(full)
    }

    /// Its set-up is finished, for this release, and kept what it needs.
    fn built(&self, rules: &Value) -> bool {
        let prepare = &rules["prepare"];
        let done = match &prepare["done"] {
            Value::String(s) => vec![s.as_str()],
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        prepare["keeps_copy"] == true
            && !self.set_up.is_empty()
            && self.set_up == self.tag
            && !self.build_cut
            && !done.is_empty()
            && done
                .iter()
                .all(|d| self.fill(d).is_some_and(|p| p.exists()))
            && self.kept_something(&rules["folders"]["game"])
    }

    /// The folder its set-up builds in has something in it.
    fn kept_something(&self, folders: &Value) -> bool {
        let applies = |f: &&Value| match f["if"].as_str() {
            None | Some("") => true,
            Some(p) => self.fill(p).is_some_and(|p| p.exists()),
        };
        folders
            .as_array()
            .and_then(|l| l.iter().find(applies))
            .and_then(|f| self.fill(f["path"].as_str()?))
            .filter(|p| *p != self.path)
            .and_then(|p| std::fs::read_dir(p).ok()?.next())
            .is_some()
    }

    /// Everything of the game it was given lies in `files`, and none of it is read again.
    fn done_with(&self, rules: &Value, files: &[PathBuf]) -> bool {
        // A recomp of several games keeps its set-up per game.
        let several = rules["games"].as_array().is_some_and(|g| !g.is_empty());
        if self.local || several || !rules["start"].is_object() {
            return false;
        }
        let start = rules["start"].to_string();
        if start.contains("{game}") {
            return false;
        }
        let none = Vec::new();
        let inputs = rules["inputs"].as_array().unwrap_or(&none);
        self.setup_inputs
            .iter()
            .filter(|(_, p)| p.exists())
            .all(|(id, picked)| {
                let ours = overlaps(picked, files);
                let input = inputs.iter().find(|i| i["id"] == id.as_str());
                // The older `game` block, without inputs.
                let empty = Value::Null;
                let input = match input {
                    Some(i) => i,
                    None if rules["game"].is_object() && (id == "game" || id == "update") => &empty,
                    None => return !ours,
                };
                let role = input["role"].as_str().unwrap_or("game");
                if !matches!(role, "game" | "disc" | "update" | "dlc") {
                    // A key or a program is only in the way when it would go too.
                    return !ours;
                }
                let text = |k: &str| input[k].as_str().unwrap_or_default().trim();
                let placed = !text("destination").is_empty() || !text("into").is_empty();
                ours && !placed && !start.contains(&format!("{{input:{id}}}"))
            })
    }
}

fn real(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.into())
}

/// `p` is one of `files`, holds one, or lies in one.
fn overlaps(p: &Path, files: &[PathBuf]) -> bool {
    let p = real(p);
    files.iter().any(|f| {
        let f = real(f);
        f.starts_with(&p) || p.starts_with(&f)
    })
}

/// What recomp `id` still has to do with a game's `files`. None: it was not set up from them.
pub fn copy_use(launcher: &Launcher, id: &str, files: &[PathBuf]) -> Result<Option<CopyUse>> {
    let text = std::fs::read(launcher.data.join("library.json"))?;
    let library: Library = serde_json::from_slice(&text)
        .map_err(|e| Error::Setup(format!("RecompLauncher's library: {e}")))?;
    let id = id.split_once("--").map_or(id, |(r, _)| r);
    let Some(recomp) = library.installed.get(id) else {
        return Ok(None);
    };
    if !recomp.picks().any(|p| overlaps(p, files)) {
        return Ok(None);
    }
    let rules = recomp.rules();
    let free = !rules.is_empty()
        && recomp.ours_file.is_none()
        && recomp.unpacked_from.is_empty()
        && recomp.player_games.is_empty()
        && !overlaps(&recomp.path, files)
        && rules
            .iter()
            .all(|r| recomp.built(r) && recomp.done_with(r, files))
        && !library
            .installed
            .iter()
            .any(|(other, o)| other != id && o.picks().any(|p| overlaps(p, files)));
    Ok(Some(if free {
        CopyUse::Spare
    } else {
        CopyUse::Needed
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A recomp set up from `rom.nsp`, that kept what it needs.
    struct Fixture {
        dir: tempfile::TempDir,
        library: Value,
        rules: Value,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let at = |p: &str| dir.path().join(p);
            std::fs::create_dir_all(at("port/build")).unwrap();
            for f in ["rom.nsp", "update.nsp", "prod.keys", "port/build/ready"] {
                std::fs::write(at(f), "x").unwrap();
            }
            let library = json!({ "installed": { "port": {
                "path": at("port"), "tag": "v2", "set_up": "v2",
                "setup_inputs": { "game": at("rom.nsp"), "keys": at("prod.keys") },
            } } });
            let rules = json!({
                "inputs": [{ "id": "game" }, { "id": "update", "role": "update" }, { "id": "keys", "role": "key" }],
                "prepare": { "args": ["--game={input:game}"], "done": ["{install}/build/ready"], "keeps_copy": true },
                "start": { "program": ["port"], "args": ["--play"] },
                "folders": { "game": [{ "path": "{install}/build" }] },
            });
            Fixture {
                dir,
                library,
                rules,
            }
        }

        fn at(&self, p: &str) -> PathBuf {
            self.dir.path().join(p)
        }

        fn port(&mut self) -> &mut Value {
            &mut self.library["installed"]["port"]
        }

        fn ask(&self, files: &[&str]) -> Option<CopyUse> {
            let write = |p: &str, v: &Value| std::fs::write(self.at(p), v.to_string()).unwrap();
            write("library.json", &self.library);
            write("port/recomplauncher.json", &self.rules);
            let l = Launcher {
                program: "sh".into(),
                args: Vec::new(),
                data: self.dir.path().into(),
            };
            let files: Vec<PathBuf> = files.iter().map(|f| self.at(f)).collect();
            copy_use(&l, "port", &files).unwrap()
        }
    }

    #[test]
    fn a_finished_build_that_kept_its_copy_is_done_with_the_file() {
        assert_eq!(Fixture::new().ask(&["rom.nsp"]), Some(CopyUse::Spare));
    }

    #[test]
    fn a_file_it_was_not_set_up_from_is_none_of_its_business() {
        assert_eq!(Fixture::new().ask(&["other.nsp"]), None);
    }

    #[test]
    fn anything_else_still_needs_it() {
        type Change = fn(&mut Fixture);
        let cases: &[(&str, Change)] = &[
            ("no promise", |f| {
                f.rules["prepare"]["keeps_copy"] = false.into()
            }),
            ("no set-up step", |f| f.rules["prepare"] = Value::Null),
            ("not set up", |f| f.port()["set_up"] = "".into()),
            ("an update to build", |f| f.port()["tag"] = "v3".into()),
            ("a build cut short", |f| f.port()["build_cut"] = true.into()),
            ("a build file gone", |f| {
                std::fs::remove_file(f.at("port/build/ready")).unwrap();
            }),
            ("nothing listed as done", |f| {
                f.rules["prepare"]["done"] = json!([])
            }),
            ("no build folder", |f| f.rules["folders"] = Value::Null),
            ("the start reads it", |f| {
                f.rules["start"]["args"] = json!(["--game={input:game}"]);
            }),
            ("the start reads it (old name)", |f| {
                f.rules["start"]["env"] = json!({ "ROM": "{game}" });
            }),
            ("put in the game's folder", |f| {
                f.rules["inputs"][0]["destination"] = "rom.nsp".into();
            }),
            ("several games", |f| {
                f.rules["games"] = json!([{ "id": "a" }])
            }),
            ("another copy of the rules disagrees", |f| {
                f.port()["release_file"] = json!({ "start": {} });
            }),
            ("another recomp uses it", |f| {
                let rom = f.at("rom.nsp");
                f.library["installed"]["second"] = json!({ "setup_inputs": { "game": rom } });
            }),
            ("only part of its copy would go", |f| {
                let update = f.at("update.nsp");
                f.port()["setup_inputs"]["update"] = json!(update);
            }),
        ];
        for (name, change) in cases {
            let mut f = Fixture::new();
            change(&mut f);
            assert_eq!(f.ask(&["rom.nsp"]), Some(CopyUse::Needed), "{name}");
        }
    }

    #[test]
    fn the_keys_never_go_with_it() {
        let f = Fixture::new();
        assert_eq!(f.ask(&["rom.nsp", "prod.keys"]), Some(CopyUse::Needed));
    }

    #[test]
    fn an_update_goes_along() {
        let mut f = Fixture::new();
        let update = f.at("update.nsp");
        f.port()["setup_inputs"]["update"] = json!(update);
        assert_eq!(f.ask(&["rom.nsp", "update.nsp"]), Some(CopyUse::Spare));
    }

    /// Says for each installed recomp whether the files it was set up from can go.
    #[test]
    #[ignore = "needs RecompLauncher"]
    fn reads_the_real_library() {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let l = super::super::launcher(&home, &home.join(".local/share")).unwrap();
        let text = std::fs::read(l.data.join("library.json")).unwrap();
        let library: Library = serde_json::from_slice(&text).unwrap();
        for (id, r) in &library.installed {
            let files: Vec<PathBuf> = r
                .setup_inputs
                .iter()
                .filter(|(k, _)| !k.contains("key") && *k != "firmware")
                .map(|(_, p)| p.clone())
                .collect();
            println!("{id}: {:?}", copy_use(&l, id, &files).unwrap());
        }
    }
}
