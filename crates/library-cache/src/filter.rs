//! Narrowing a game list by its cached metadata: genre, region, players, rating and
//! whether the game is on this device or has been played.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Which games to keep. The default keeps everything.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct RomFilter {
    pub genre: Option<String>,
    pub region: Option<String>,
    /// Only games for two or more players.
    pub multiplayer: bool,
    /// At least this many stars (0–5, from RomM's 0–100 average rating).
    pub min_stars: Option<f64>,
    pub show: Show,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Show {
    #[default]
    All,
    /// Downloaded onto this device (any version of the game).
    Installed,
    /// Never started here, and RomM has no last-played time.
    Unplayed,
}

impl RomFilter {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn keeps(&self, f: &Facts) -> bool {
        let has = |list: &[String], want: &Option<String>| {
            want.as_ref()
                .is_none_or(|w| list.iter().any(|x| x.eq_ignore_ascii_case(w)))
        };
        has(&f.genres, &self.genre)
            && has(&f.regions, &self.region)
            && (!self.multiplayer || f.max_players.is_some_and(|n| n > 1))
            && self
                .min_stars
                .is_none_or(|s| f.rating.is_some_and(|r| r / 20.0 >= s))
            && match self.show {
                Show::All => true,
                Show::Installed => f.installed,
                Show::Unplayed => !f.played,
            }
    }
}

/// What a filter looks at for one game.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Facts {
    pub genres: Vec<String>,
    pub regions: Vec<String>,
    pub max_players: Option<u32>,
    /// RomM's average rating, 0–100.
    pub rating: Option<f64>,
    pub installed: bool,
    pub played: bool,
}

/// The highest number in RomM's player count ("1-4", "2", "Up to 8").
pub(crate) fn max_players(s: &str) -> Option<u32> {
    s.split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .max()
}

/// The values a list's games have, most common first, for the filter menu.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct FilterOptions {
    pub genres: Vec<String>,
    pub regions: Vec<String>,
    /// Some games are for two or more players.
    pub multiplayer: bool,
    /// Some games have a rating.
    pub rated: bool,
}

pub(crate) fn options<'a>(facts: impl IntoIterator<Item = &'a Facts>) -> FilterOptions {
    fn ranked(counts: HashMap<String, usize>) -> Vec<String> {
        let mut v: Vec<_> = counts.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v.into_iter().map(|(k, _)| k).collect()
    }
    let mut genres = HashMap::new();
    let mut regions = HashMap::new();
    let mut out = FilterOptions::default();
    for f in facts {
        for g in &f.genres {
            *genres.entry(g.clone()).or_insert(0) += 1;
        }
        for r in &f.regions {
            *regions.entry(r.clone()).or_insert(0) += 1;
        }
        out.multiplayer |= f.max_players.is_some_and(|n| n > 1);
        out.rated |= f.rating.is_some();
    }
    out.genres = ranked(genres);
    out.regions = ranked(regions);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            genres: vec!["Action".into(), "RPG".into()],
            regions: vec!["USA".into()],
            max_players: Some(4),
            rating: Some(85.0),
            installed: false,
            played: true,
        }
    }

    #[test]
    fn each_condition_narrows() {
        let f = facts();
        assert!(RomFilter::default().keeps(&f));
        let keeps = |filter: RomFilter| filter.keeps(&f);
        assert!(keeps(RomFilter {
            genre: Some("rpg".into()),
            ..Default::default()
        }));
        assert!(!keeps(RomFilter {
            genre: Some("Racing".into()),
            ..Default::default()
        }));
        assert!(keeps(RomFilter {
            region: Some("USA".into()),
            ..Default::default()
        }));
        assert!(!keeps(RomFilter {
            region: Some("Japan".into()),
            ..Default::default()
        }));
        assert!(keeps(RomFilter {
            multiplayer: true,
            ..Default::default()
        }));
        assert!(keeps(RomFilter {
            min_stars: Some(4.0),
            ..Default::default()
        }));
        assert!(!keeps(RomFilter {
            min_stars: Some(4.5),
            ..Default::default()
        }));
        assert!(!keeps(RomFilter {
            show: Show::Installed,
            ..Default::default()
        }));
        assert!(!keeps(RomFilter {
            show: Show::Unplayed,
            ..Default::default()
        }));
    }

    #[test]
    fn missing_metadata_fails_a_condition_on_it() {
        let f = Facts::default();
        assert!(
            !RomFilter {
                multiplayer: true,
                ..Default::default()
            }
            .keeps(&f)
        );
        assert!(
            !RomFilter {
                min_stars: Some(1.0),
                ..Default::default()
            }
            .keeps(&f)
        );
        assert!(
            RomFilter {
                show: Show::Unplayed,
                ..Default::default()
            }
            .keeps(&f)
        );
    }

    #[test]
    fn reads_player_counts() {
        assert_eq!(max_players("1"), Some(1));
        assert_eq!(max_players("1-4"), Some(4));
        assert_eq!(max_players("Up to 8"), Some(8));
        assert_eq!(max_players(""), None);
    }

    #[test]
    fn options_are_most_common_first() {
        let a = facts();
        let b = Facts {
            genres: vec!["Action".into()],
            regions: vec!["Japan".into()],
            ..Default::default()
        };
        let o = options([&a, &b]);
        assert_eq!(o.genres, ["Action", "RPG"]);
        assert_eq!(o.regions, ["Japan", "USA"]);
        assert!(o.multiplayer && o.rated);
        assert_eq!(options([]), FilterOptions::default());
    }
}
