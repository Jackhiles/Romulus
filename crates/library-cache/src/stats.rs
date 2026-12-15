//! Play statistics from the play log (this device's sessions plus RomM's history).

use crate::RomRow;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};

const DAY: i64 = 86_400;
/// Weeks in the chart.
pub const WEEKS: usize = 12;

/// One logged session.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub rom_id: i64,
    /// Unix seconds.
    pub started: i64,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PlayStats {
    pub total_ms: i64,
    pub sessions: usize,
    /// Different games played.
    pub games: usize,
    /// The last seven days (today included).
    pub week_ms: i64,
    /// Play per week, oldest first; the last is the current seven days.
    pub weeks: Vec<i64>,
    /// Days in a row with play, up to today (or yesterday, before today's first game).
    pub streak_days: u32,
    pub top: Vec<TopGame>,
    /// Systems by play time: (name, ms).
    pub systems: Vec<(String, i64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TopGame {
    #[serde(flatten)]
    pub rom: RomRow,
    pub ms: i64,
    pub sessions: usize,
    /// Unix seconds.
    pub last_played: i64,
}

/// Per game: (ms, sessions, last start).
pub(crate) type PerGame = HashMap<i64, (i64, usize, i64)>;

/// Totals, the weekly chart and the streak. `now` and `offset` (seconds east of UTC)
/// place day boundaries in the user's time zone. Also returns the per-game totals.
pub(crate) fn summarize(entries: &[Entry], now: i64, offset: i64) -> (PlayStats, PerGame) {
    let day = |t: i64| (t + offset).div_euclid(DAY);
    let today = day(now);
    let mut s = PlayStats {
        weeks: vec![0; WEEKS],
        ..Default::default()
    };
    let mut per: PerGame = HashMap::new();
    let mut days = BTreeSet::new();
    for e in entries {
        s.total_ms += e.duration_ms;
        s.sessions += 1;
        let g = per.entry(e.rom_id).or_insert((0, 0, 0));
        g.0 += e.duration_ms;
        g.1 += 1;
        g.2 = g.2.max(e.started);
        let d = day(e.started);
        days.insert(d);
        let ago = today - d;
        if (0..7).contains(&ago) {
            s.week_ms += e.duration_ms;
        }
        if ago >= 0 && (ago / 7) < WEEKS as i64 {
            s.weeks[WEEKS - 1 - (ago / 7) as usize] += e.duration_ms;
        }
    }
    s.games = per.len();
    let mut d = if days.contains(&today) {
        today
    } else {
        today - 1
    };
    while days.contains(&d) {
        s.streak_days += 1;
        d -= 1;
    }
    (s, per)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000; // a Friday, 08:00 UTC
    fn e(rom_id: i64, days_ago: i64, mins: i64) -> Entry {
        Entry {
            rom_id,
            started: NOW - days_ago * DAY,
            duration_ms: mins * 60_000,
        }
    }

    #[test]
    fn totals_weeks_and_streak() {
        let log = [
            e(1, 0, 30),
            e(1, 1, 60),
            e(2, 2, 10),
            e(2, 9, 20),
            e(3, 200, 5),
        ];
        let (s, per) = summarize(&log, NOW, 0);
        assert_eq!(s.total_ms, 125 * 60_000);
        assert_eq!((s.sessions, s.games), (5, 3));
        assert_eq!(s.week_ms, 100 * 60_000);
        assert_eq!(s.weeks.len(), WEEKS);
        assert_eq!(s.weeks[WEEKS - 1], 100 * 60_000);
        assert_eq!(s.weeks[WEEKS - 2], 20 * 60_000);
        // 200 days ago is outside the chart.
        assert_eq!(s.weeks.iter().sum::<i64>(), 120 * 60_000);
        assert_eq!(s.streak_days, 3);
        assert_eq!(per[&1], (90 * 60_000, 2, NOW));
    }

    #[test]
    fn streak_survives_until_today_is_played() {
        let (s, _) = summarize(&[e(1, 1, 30), e(1, 2, 30)], NOW, 0);
        assert_eq!(s.streak_days, 2);
        let (s, _) = summarize(&[e(1, 2, 30)], NOW, 0);
        assert_eq!(s.streak_days, 0);
        let (s, _) = summarize(&[], NOW, 0);
        assert_eq!((s.streak_days, s.total_ms), (0, 0));
    }

    #[test]
    fn days_follow_the_time_zone() {
        // 23:30 the evening before, in UTC; already today at UTC+2.
        let late = Entry {
            rom_id: 1,
            started: NOW - 8 * 3600 - 1800,
            duration_ms: 1,
        };
        assert_eq!(
            summarize(std::slice::from_ref(&late), NOW, 0).0.streak_days,
            1
        );
        assert_eq!(summarize(&[late], NOW, 2 * 3600).0.streak_days, 1);
    }
}
