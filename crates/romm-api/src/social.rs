//! What happens around the library (RomM 5.4+): play history from every device, who is
//! playing right now, and the user's notifications. Older servers answer 404
//! ([`crate::Error::NotFound`]).

use crate::{Client, Result};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A finished play session as RomM has it (from any device).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PlayRecord {
    #[serde(default)]
    pub rom_id: Option<i64>,
    /// RFC 3339.
    pub start_time: String,
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub device_id: Option<String>,
}

/// Someone playing a game right now, on any device RomM knows about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityEntry {
    pub user_id: i64,
    pub username: String,
    #[serde(default)]
    pub avatar_path: String,
    pub rom_id: i64,
    pub rom_name: String,
    #[serde(default)]
    pub rom_cover_path: String,
    #[serde(default)]
    pub platform_name: String,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub device_type: String,
    #[serde(default)]
    pub started_at: String,
}

/// Picks out friends who just started a game, so each game is announced once.
#[derive(Debug, Default)]
pub struct FriendWatch {
    /// (user, game) → when it was last seen (Unix seconds) and the session's start.
    seen: HashMap<(i64, i64), (i64, String)>,
    primed: bool,
}

impl FriendWatch {
    /// Someone missing from the list for less than this (seconds) hasn't stopped playing:
    /// RomM drops a session when a few heartbeats are late.
    const GAP: i64 = 600;

    /// Take in who is playing at `now`; returns those who started since the last call.
    /// The first call returns nobody: they were already playing when Romulus opened.
    pub fn update<'a>(&mut self, friends: &'a [ActivityEntry], now: i64) -> Vec<&'a ActivityEntry> {
        let mut started = Vec::new();
        for f in friends {
            let before = self
                .seen
                .insert((f.user_id, f.rom_id), (now, f.started_at.clone()));
            // The same session after a long pause (nobody asks while a game runs here) is
            // no news either.
            let known =
                before.is_some_and(|(at, start)| now - at < Self::GAP || start == f.started_at);
            if !known {
                started.push(f);
            }
        }
        if !std::mem::replace(&mut self.primed, true) {
            started.clear();
        }
        started
    }
}

/// A message for the user from RomM (a scan finished, a game was installed, ...).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notification {
    pub id: i64,
    #[serde(default)]
    pub kind: String,
    /// info, success, warning or error.
    #[serde(default)]
    pub level: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub read_at: Option<String>,
    #[serde(default)]
    pub created_at: String,
}

impl Client {
    /// Every play session that started at or after `start_after` (RFC 3339), oldest
    /// first as RomM returns them.
    pub async fn play_history(&self, start_after: &str) -> Result<Vec<PlayRecord>> {
        self.get_json(
            "/api/play-sessions",
            &[("start_after", start_after.to_string())],
        )
        .await
    }

    /// Who is playing what right now.
    pub async fn activity(&self) -> Result<Vec<ActivityEntry>> {
        self.get_json("/api/activity", &[]).await
    }

    /// Tell RomM this device is playing a game. Repeat while it runs.
    pub async fn activity_heartbeat(&self, device_id: &str, rom_id: i64) -> Result<()> {
        let body = serde_json::json!({ "rom_id": rom_id, "device_id": device_id });
        self.send(|| {
            Ok(self
                .request(Method::POST, "/api/activity/heartbeat")?
                .json(&body))
        })
        .await?;
        Ok(())
    }

    /// Tell RomM the game on this device has ended.
    pub async fn activity_ended(&self, device_id: &str) -> Result<()> {
        self.send(|| {
            Ok(self
                .request(Method::DELETE, "/api/activity/heartbeat")?
                .query(&[("device_id", device_id)]))
        })
        .await?;
        Ok(())
    }

    /// The user's notifications, newest first.
    pub async fn notifications(&self) -> Result<Vec<Notification>> {
        self.get_json("/api/notifications", &[]).await
    }

    /// Mark notifications read.
    pub async fn mark_notifications_read(&self, ids: &[i64]) -> Result<()> {
        let body = serde_json::json!({ "ids": ids });
        self.send(|| {
            Ok(self
                .request(Method::POST, "/api/notifications/read")?
                .json(&body))
        })
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{ActivityEntry, FriendWatch};
    use crate::Client;
    use wiremock::matchers::{body_json, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn client(s: &MockServer) -> Client {
        Client::new(crate::normalize_server_url(&s.uri()).unwrap(), "t").unwrap()
    }

    fn playing(user: i64, rom: i64, start: &str) -> ActivityEntry {
        serde_json::from_value(serde_json::json!({
            "user_id": user, "username": "u", "rom_id": rom, "rom_name": "r", "started_at": start
        }))
        .unwrap()
    }

    #[test]
    fn friends_are_announced_once_per_session() {
        let mut w = FriendWatch::default();
        let mut news = |list: &[ActivityEntry], now| -> Vec<(i64, i64)> {
            w.update(list, now)
                .iter()
                .map(|f| (f.user_id, f.rom_id))
                .collect()
        };
        let (a, b) = (playing(2, 9, "t0"), playing(3, 9, "t1"));
        // Already playing when Romulus opened.
        assert!(news(std::slice::from_ref(&a), 0).is_empty());
        // Another friend, then nothing new.
        assert_eq!(news(&[a.clone(), b.clone()], 60), [(3, 9)]);
        assert!(news(&[a.clone(), b.clone()], 120).is_empty());
        // Another game.
        assert_eq!(news(&[playing(2, 10, "t2")], 180), [(2, 10)]);
        // Dropped for a moment: RomM starts a new session, but it isn't news.
        assert!(news(&[], 240).is_empty());
        assert!(news(&[playing(3, 9, "t3")], 300).is_empty());
        // Not asked for hours, still the same session.
        assert!(news(&[playing(3, 9, "t3")], 9000).is_empty());
        // Back the next day.
        assert_eq!(news(&[playing(3, 9, "t4")], 90000), [(3, 9)]);
    }

    #[test]
    fn nobody_playing_at_first_still_counts_as_the_first_look() {
        let mut w = FriendWatch::default();
        assert!(w.update(&[], 0).is_empty());
        assert_eq!(w.update(&[playing(2, 9, "t")], 60).len(), 1);
    }

    #[tokio::test]
    async fn reads_the_users_id() {
        let s = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/users/me"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"id": 4, "username": "sam"})),
            )
            .mount(&s)
            .await;
        assert_eq!(client(&s).await.user_id().await.unwrap(), 4);
    }

    #[tokio::test]
    async fn reads_play_history_since_a_time() {
        let s = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/play-sessions"))
            .and(query_param("start_after", "2026-01-01T00:00:00Z"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                {"id": 1, "user_id": 1, "device_id": "deck", "rom_id": 5, "save_slot": null,
                 "start_time": "2026-02-01T10:00:00Z", "end_time": "2026-02-01T11:00:00Z",
                 "duration_ms": 3600000, "created_at": "x", "updated_at": "x"},
                {"id": 2, "user_id": 1, "device_id": null, "rom_id": null, "save_slot": null,
                 "start_time": "2026-02-02T10:00:00Z", "end_time": "2026-02-02T10:30:00Z",
                 "duration_ms": 1800000, "created_at": "x", "updated_at": "x"}
            ])))
            .mount(&s)
            .await;
        let h = client(&s)
            .await
            .play_history("2026-01-01T00:00:00Z")
            .await
            .unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].rom_id, h[0].duration_ms), (Some(5), 3_600_000));
        assert_eq!(h[1].rom_id, None);
    }

    #[tokio::test]
    async fn reads_activity_and_sends_heartbeats() {
        let s = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/activity"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                {"user_id": 2, "username": "sam", "avatar_path": "", "rom_id": 9,
                 "rom_name": "Nine", "platform_slug": "snes", "platform_name": "SNES",
                 "device_id": "tv", "device_type": "android", "started_at": "2026-02-01T10:00:00Z"}
            ])))
            .mount(&s)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/activity/heartbeat"))
            .and(body_json(
                serde_json::json!({"rom_id": 9, "device_id": "deck"}),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
            .expect(1)
            .mount(&s)
            .await;
        Mock::given(method("DELETE"))
            .and(path("/api/activity/heartbeat"))
            .and(query_param("device_id", "deck"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
            .expect(1)
            .mount(&s)
            .await;
        let c = client(&s).await;
        let a = c.activity().await.unwrap();
        assert_eq!((a[0].username.as_str(), a[0].rom_id), ("sam", 9));
        c.activity_heartbeat("deck", 9).await.unwrap();
        c.activity_ended("deck").await.unwrap();
    }

    #[tokio::test]
    async fn reads_and_marks_notifications() {
        let s = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/notifications"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                {"id": 3, "kind": "scan_completed", "level": "success", "title": "Scan done",
                 "body": "12 games added", "link": null, "icon": null, "data": {}, "actor": null,
                 "read_at": null, "created_at": "2026-02-01T10:00:00Z"}
            ])))
            .mount(&s)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/notifications/read"))
            .and(body_json(serde_json::json!({"ids": [3]})))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
            .expect(1)
            .mount(&s)
            .await;
        let c = client(&s).await;
        let n = c.notifications().await.unwrap();
        assert_eq!((n[0].id, n[0].title.as_deref()), (3, Some("Scan done")));
        c.mark_notifications_read(&[3]).await.unwrap();
    }
}
