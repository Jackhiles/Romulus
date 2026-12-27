//! The controller for RPCS3, which picks it by name. RetroDECK's profile names it "Steam
//! Deck Controller 1", but newer versions of Steam pass on the name of a text they should
//! have translated ("#SettingsController_SteamController"), and a pad connected to the Deck
//! has its own name; RPCS3 then plays without a controller.
//!
//! SDL, which RPCS3 uses, reads the names of Steam's pads from the file in
//! [`STEAM_INFO`]. RPCS3 gets a copy with the names its profile has.

use std::path::Path;

/// The environment variable with the path of Steam's list of virtual gamepads.
pub const STEAM_INFO: &str = "SteamVirtualGamepadInfo";
/// PS3 games have up to 7 controllers.
const SLOTS: usize = 7;

/// The pads a profile (`input_configs/global/*.yml`) uses through SDL, for each player.
fn profile_names(profile: &str) -> Vec<Option<String>> {
    let mut out = Vec::new();
    let mut sdl = false;
    for line in profile.lines() {
        if line.starts_with("Player ") {
            out.push(None);
            sdl = false;
        } else if let Some(h) = line.strip_prefix("  Handler:") {
            sdl = h.trim() == "SDL";
        } else if let Some(d) = line.strip_prefix("  Device:")
            && sdl
            && let Some(last) = out.last_mut()
        {
            // RPCS3 numbers pads with the same name.
            *last = d
                .trim()
                .trim_matches('"')
                .rsplit_once(' ')
                .filter(|(name, n)| !name.is_empty() && n.parse::<u32>().is_ok())
                .map(|(name, _)| name.to_string());
        }
    }
    out
}

/// Steam's pads (`info`) under the names in RPCS3's `profile`. None when the first
/// player's pad is there already, or the profile doesn't use SDL.
pub fn renamed(info: &str, profile: &str) -> Option<String> {
    let names = profile_names(profile);
    let first = names.first()?.clone()?;
    let mut slots: Vec<Vec<&str>> = Vec::new();
    for line in info.lines().map(str::trim) {
        if line.starts_with("[slot ") {
            slots.push(Vec::new());
        } else if let Some(s) = slots.last_mut()
            && !line.is_empty()
        {
            s.push(line);
        }
    }
    let known = |s: &Vec<&str>| s.iter().any(|l| l.strip_prefix("name=") == Some(&first));
    if slots.is_empty() || slots.iter().any(known) {
        return None;
    }
    let mut out = String::new();
    // Also for pads that are connected later: this copy isn't updated.
    for i in 0..SLOTS {
        let name = names.get(i).cloned().flatten();
        out += &format!("[slot {i}]\nname={}\n", name.as_ref().unwrap_or(&first));
        for l in slots.get(i).unwrap_or(&slots[0]) {
            if !l.starts_with("name=") {
                out += l;
                out.push('\n');
            }
        }
    }
    Some(out)
}

/// Write the copy for RPCS3 (settings in `config`) to `file` when it needs one; returns the
/// environment to start it with.
pub fn env(config: &Path, info: Option<&Path>, file: &Path) -> Vec<(String, String)> {
    let make = || {
        let inputs = config.join("input_configs");
        let active = std::fs::read_to_string(inputs.join("active_input_configurations.yml"));
        let active = active.unwrap_or_default();
        let name = active
            .lines()
            .find_map(|l| l.trim().strip_prefix("global:"))
            .map_or("Default", |n| n.trim().trim_matches('"'));
        let profile =
            std::fs::read_to_string(inputs.join("global").join(format!("{name}.yml"))).ok()?;
        let text = renamed(&std::fs::read_to_string(info?).ok()?, &profile)?;
        if let Err(e) = std::fs::write(file, text) {
            tracing::warn!("could not write the controller names for RPCS3: {e}");
            return None;
        }
        tracing::info!("RPCS3 gets Steam's controllers under the names in its profile");
        Some((STEAM_INFO.to_string(), file.to_string_lossy().into_owned()))
    };
    make().into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = "[slot 0]\nname=#SettingsController_SteamController\nVID=0x28de\nPID=0x1205\nhandle=0x1\ntype=steam\n";
    const PROFILE: &str = "Player 1 Input:\n  Handler: SDL\n  Device: Steam Deck Controller 1\n  Config:\n    Start: Start\nPlayer 2 Input:\n  Handler: SDL\n  Device: Steam Deck Controller 2\n";

    #[test]
    fn pads_get_the_profiles_names() {
        let out = renamed(INFO, PROFILE).unwrap();
        assert!(out.starts_with(
            "[slot 0]\nname=Steam Deck Controller\nVID=0x28de\nPID=0x1205\nhandle=0x1\ntype=steam\n[slot 1]\nname=Steam Deck Controller\n"
        ));
        assert_eq!(out.matches("[slot ").count(), SLOTS);
        assert!(!out.contains('#'));
    }

    #[test]
    fn what_works_already_is_left_alone() {
        let named = INFO.replace(
            "#SettingsController_SteamController",
            "Steam Deck Controller",
        );
        assert_eq!(renamed(&named, PROFILE), None);
        assert_eq!(renamed(INFO, &PROFILE.replace("SDL", "Evdev")), None);
        assert_eq!(renamed("", PROFILE), None);
        assert_eq!(renamed(INFO, ""), None);
    }

    #[test]
    fn the_active_profile_is_used() {
        let t = tempfile::tempdir().unwrap();
        let global = t.path().join("input_configs/global");
        std::fs::create_dir_all(&global).unwrap();
        let (info, file) = (t.path().join("info.txt"), t.path().join("names.txt"));
        std::fs::write(&info, INFO).unwrap();
        assert!(env(t.path(), Some(&info), &file).is_empty());
        std::fs::write(global.join("Mine.yml"), PROFILE.replace("Steam Deck", "My")).unwrap();
        std::fs::write(
            t.path()
                .join("input_configs/active_input_configurations.yml"),
            "Active Configurations:\n  global: Mine",
        )
        .unwrap();
        let e = env(t.path(), Some(&info), &file);
        assert_eq!(e[0].0, STEAM_INFO);
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("name=My Controller\n")
        );
        assert!(env(t.path(), None, &file).is_empty());
    }
}
