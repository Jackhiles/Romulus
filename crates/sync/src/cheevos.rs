//! Whether RetroDECK's emulators are signed in to RetroAchievements, read from their own
//! settings. Read only: Romulus never writes RetroAchievements credentials (RetroDECK's
//! Configurator does that, for all its emulators at once).

use crate::layout::{Dirs, cfg_value, ini_value};
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct EmulatorLogin {
    /// "RetroArch", "PCSX2" or "DuckStation".
    pub emulator: &'static str,
    /// Its settings file was found.
    pub found: bool,
    /// Achievements are switched on.
    pub enabled: bool,
    /// The account it is signed in as (a username with a saved token).
    pub username: Option<String>,
    pub hardcore: bool,
}

fn yes(v: Option<String>) -> bool {
    v.is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1")
}

fn nonempty(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// RetroArch (`retroarch.cfg`). After logging in RetroArch keeps a token and clears the
/// password; either one means it can sign in.
pub fn retroarch(cfg: Option<&str>) -> EmulatorLogin {
    let t = cfg.unwrap_or_default();
    let user = nonempty(cfg_value(t, "cheevos_username"));
    let secret = nonempty(cfg_value(t, "cheevos_token"))
        .or_else(|| nonempty(cfg_value(t, "cheevos_password")));
    EmulatorLogin {
        emulator: "RetroArch",
        found: cfg.is_some(),
        enabled: yes(cfg_value(t, "cheevos_enable")),
        username: user.filter(|_| secret.is_some()),
        hardcore: yes(cfg_value(t, "cheevos_hardcore_mode_enable")),
    }
}

/// A standalone emulator's ini: `[section]` with Enabled, Username, Token,
/// ChallengeMode (hardcore).
fn ini_login(emulator: &'static str, ini: Option<&str>, section: &str) -> EmulatorLogin {
    let t = ini.unwrap_or_default();
    let user = nonempty(ini_value(t, section, "Username"));
    let token = nonempty(ini_value(t, section, "Token"));
    EmulatorLogin {
        emulator,
        found: ini.is_some(),
        enabled: yes(ini_value(t, section, "Enabled")),
        username: user.filter(|_| token.is_some()),
        hardcore: yes(ini_value(t, section, "ChallengeMode")),
    }
}

pub fn pcsx2(ini: Option<&str>) -> EmulatorLogin {
    ini_login("PCSX2", ini, "Achievements")
}

pub fn duckstation(ini: Option<&str>) -> EmulatorLogin {
    ini_login("DuckStation", ini, "Cheevos")
}

/// The sign-in state of every emulator RetroDECK uses for achievements.
pub fn logins(dirs: &Dirs) -> Vec<EmulatorLogin> {
    let read = |p: &std::path::Path| std::fs::read_to_string(p).ok();
    vec![
        retroarch(read(&dirs.retroarch_cfg).as_deref()),
        pcsx2(read(&dirs.pcsx2_ini).as_deref()),
        duckstation(read(&dirs.duckstation.join("settings.ini")).as_deref()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retroarch_needs_a_username_and_a_token_or_password() {
        let none = retroarch(None);
        assert!(!none.found && !none.enabled && none.username.is_none());

        let off = retroarch(Some(
            "cheevos_enable = \"false\"\ncheevos_username = \"\"\n",
        ));
        assert!(off.found && !off.enabled && off.username.is_none());

        let no_token = retroarch(Some(
            "cheevos_enable = \"true\"\ncheevos_username = \"tako\"\ncheevos_token = \"\"\ncheevos_password = \"\"\n",
        ));
        assert!(no_token.enabled);
        assert_eq!(no_token.username, None);

        let ok = retroarch(Some(
            "cheevos_enable = \"true\"\ncheevos_hardcore_mode_enable = \"true\"\ncheevos_username = \"tako\"\ncheevos_token = \"abc\"\n",
        ));
        assert_eq!(ok.username.as_deref(), Some("tako"));
        assert!(ok.hardcore);
    }

    #[test]
    fn standalone_emulators_read_their_section() {
        let ini = "[Cheevos]\nEnabled = true\nUsername = tako\nToken = abc\nChallengeMode = false\n\n[Main]\nUsername = other\n";
        let d = duckstation(Some(ini));
        assert!(d.found && d.enabled && !d.hardcore);
        assert_eq!(d.username.as_deref(), Some("tako"));
        // The section must match: PCSX2 keeps it under [Achievements].
        assert_eq!(pcsx2(Some(ini)).username, None);
        let p = pcsx2(Some(
            "[Achievements]\nEnabled=true\nUsername=tako\nToken=\n",
        ));
        assert!(p.enabled);
        assert_eq!(p.username, None);
    }
}
