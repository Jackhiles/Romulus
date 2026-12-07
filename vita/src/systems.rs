//! Which emulator plays a RomM platform on the PS Vita, and where its games go.
//!
//! Retro systems run in RetroArch, which a frontend starts with
//! `psgm:play?titleid=RETROVITA&param=<core>&param2=<game>` (RetroArch 1.9.4 and newer).
//! PSP games go where Adrenaline looks for them. Vita games are installed as apps.

/// How a platform's games are played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runner {
    /// A RetroArch core, by its file name in RetroArch's app folder without
    /// `_libretro.self`.
    RetroArch(&'static str),
    /// Adrenaline (PSP ISO/CSO, and PS1/PSP EBOOTs).
    Adrenaline,
    /// A Vita game or homebrew (VPK), installed as an app.
    Vita,
    /// Can be downloaded, but Romulus does not know how to start it on the Vita.
    Unsupported,
}

/// RomM slug → RetroArch core. Cores are ones RetroArch for the Vita ships, picked for
/// full speed on the Vita's CPU.
const CORES: &[(&str, &str)] = &[
    ("nes", "fceumm"),
    ("famicom", "fceumm"),
    ("fds", "fceumm"),
    ("snes", "snes9x2005"),
    ("sfam", "snes9x2005"),
    ("gb", "gambatte"),
    ("gbc", "gambatte"),
    ("gba", "gpsp"),
    ("genesis-slash-megadrive", "genesis_plus_gx"),
    ("genesis", "genesis_plus_gx"),
    ("megadrive", "genesis_plus_gx"),
    ("sms", "genesis_plus_gx"),
    ("mastersystem", "genesis_plus_gx"),
    ("gamegear", "genesis_plus_gx"),
    ("segacd", "genesis_plus_gx"),
    ("sega-cd", "genesis_plus_gx"),
    ("sg1000", "genesis_plus_gx"),
    ("sega32", "picodrive"),
    ("sega32x", "picodrive"),
    ("psx", "pcsx_rearmed"),
    ("tg16", "mednafen_pce_fast"),
    ("pcengine", "mednafen_pce_fast"),
    ("turbografx-cd", "mednafen_pce_fast"),
    ("pcenginecd", "mednafen_pce_fast"),
    ("neo-geo-pocket", "mednafen_ngp"),
    ("neo-geo-pocket-color", "mednafen_ngp"),
    ("ngp", "mednafen_ngp"),
    ("ngpc", "mednafen_ngp"),
    ("wonderswan", "mednafen_wswan"),
    ("wonderswan-color", "mednafen_wswan"),
    ("lynx", "handy"),
    ("atarilynx", "handy"),
    ("atari2600", "stella2014"),
    ("atari7800", "prosystem"),
    ("colecovision", "bluemsx"),
    ("msx", "bluemsx"),
    ("msx2", "bluemsx"),
    ("arcade", "fbalpha2012"),
    ("fbneo", "fbalpha2012"),
    ("neogeoaes", "fbalpha2012"),
    ("neogeomvs", "fbalpha2012"),
    ("cps1", "fbalpha2012"),
    ("cps2", "fbalpha2012"),
    ("virtualboy", "mednafen_vb"),
    ("pokemon-mini", "pokemini"),
    ("vectrex", "vecx"),
];

/// How games of a platform are played on the Vita.
pub fn runner(slug: &str, fs_slug: &str) -> Runner {
    for s in [slug, fs_slug] {
        match s {
            "psp" => return Runner::Adrenaline,
            "psvita" | "vita" => return Runner::Vita,
            _ => {}
        }
        if let Some((_, core)) = CORES.iter().find(|(k, _)| *k == s) {
            return Runner::RetroArch(core);
        }
    }
    Runner::Unsupported
}

/// The `psgm:play` URI that starts RetroArch with `core` and `game`, or None when the
/// path would break the URI (RetroArch splits its parameters at `&`).
pub fn retroarch_uri(core: &str, game: &str) -> Option<String> {
    if game.contains('&') || game.is_empty() {
        return None;
    }
    Some(format!(
        "psgm:play?titleid=RETROVITA&param=app0:/{core}_libretro.self&param2={game}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_runners() {
        assert_eq!(runner("snes", "snes"), Runner::RetroArch("snes9x2005"));
        assert_eq!(
            runner("genesis-slash-megadrive", "genesis"),
            Runner::RetroArch("genesis_plus_gx")
        );
        // fs_slug is the fallback when the slug is unknown.
        assert_eq!(runner("something", "gba"), Runner::RetroArch("gpsp"));
        assert_eq!(runner("psp", "psp"), Runner::Adrenaline);
        assert_eq!(runner("psvita", "psvita"), Runner::Vita);
        assert_eq!(runner("ps3", "ps3"), Runner::Unsupported);
    }

    #[test]
    fn builds_retroarch_uris() {
        assert_eq!(
            retroarch_uri("gpsp", "ux0:data/Romulus/roms/gba/Metroid Fusion (USA).gba").as_deref(),
            Some(
                "psgm:play?titleid=RETROVITA&param=app0:/gpsp_libretro.self&param2=ux0:data/Romulus/roms/gba/Metroid Fusion (USA).gba"
            )
        );
        assert_eq!(retroarch_uri("gpsp", "ux0:data/a & b.gba"), None);
    }
}
