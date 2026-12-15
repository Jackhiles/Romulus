//! Install requests (RomM 5.5+): games sent to this device from RomM's web interface;
//! also RomM's recommendations and similar games (5.4+).
//!
//! RomM keeps a queue per device. The device claims what is pending (claiming also
//! returns requests it took earlier and hasn't finished), installs the games, and reports
//! how each ended. Older servers answer 404 ([`Error::NotFound`]).

use crate::{Client, Error, Result};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use url::Url;

/// Paths used here, which only RomM 5.5 and later have.
#[cfg(test)]
pub(crate) const PATHS: &[&str] = &[
    "/api/devices/{device_id}/installs/claim",
    "/api/devices/{device_id}/installs/{request_id}",
    "/api/recommendations",
    "/api/roms/{id}/similar",
];

#[derive(Deserialize)]
struct Recommended {
    rom: RecommendedRom,
}

#[derive(Deserialize)]
struct RecommendedRom {
    id: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallStatus {
    Pending,
    Taken,
    Done,
    AlreadyInstalled,
    Failed,
    Cancelled,
    /// A status a newer server added.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InstallRequest {
    pub id: String,
    pub rom_id: i64,
    pub status: InstallStatus,
    #[serde(default)]
    pub created_at: Option<String>,
}

impl Client {
    /// `/api/devices/<device_id>/<rest...>`, with the device id escaped.
    fn device_url(&self, device_id: &str, rest: &[&str]) -> Result<Url> {
        let mut url = self.url("/api/devices/")?;
        {
            let mut seg = url
                .path_segments_mut()
                .map_err(|_| Error::InvalidUrl("cannot be a base".into()))?;
            seg.pop_if_empty().push(device_id);
            for r in rest {
                seg.push(r);
            }
        }
        Ok(url)
    }

    /// Games RomM recommends to the user (5.4+), best first, as ROM ids. Ranked from
    /// what is similar to the games they play.
    pub async fn recommendations(&self, limit: u32) -> Result<Vec<i64>> {
        let items: Vec<Recommended> = self
            .get_json("/api/recommendations", &[("limit", limit.to_string())])
            .await?;
        Ok(items.into_iter().map(|r| r.rom.id).collect())
    }

    /// Games like this one (5.4+), most alike first, as ROM ids.
    pub async fn similar(&self, rom_id: i64, limit: u32) -> Result<Vec<i64>> {
        let items: Vec<Recommended> = self
            .get_json(
                &format!("/api/roms/{rom_id}/similar"),
                &[("limit", limit.to_string())],
            )
            .await?;
        Ok(items.into_iter().map(|r| r.rom.id).collect())
    }

    /// Take every pending request for this device; returns all it holds, oldest first.
    pub async fn claim_install_requests(&self, device_id: &str) -> Result<Vec<InstallRequest>> {
        let url = self.device_url(device_id, &["installs", "claim"])?;
        let resp = self
            .send(|| Ok(self.http().request(Method::POST, url.clone())))
            .await?;
        resp.json().await.map_err(|e| Error::Decode(e.to_string()))
    }

    /// Report how a claimed request ended (`reason` is shown in RomM; at most 500
    /// characters are kept).
    pub async fn finish_install_request(
        &self,
        device_id: &str,
        request_id: &str,
        status: InstallStatus,
        reason: Option<&str>,
    ) -> Result<()> {
        let url = self.device_url(device_id, &["installs", request_id])?;
        let reason: Option<String> = reason.map(|r| r.chars().take(500).collect());
        let body = serde_json::json!({ "status": status, "reason": reason });
        self.send(|| Ok(self.http().request(Method::PUT, url.clone()).json(&body)))
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn claims_and_finishes_requests() {
        let s = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/devices/deck%201/installs/claim"))
            .and(header("authorization", "Bearer t"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                    "id": "r1", "user_id": 1, "device_id": "deck 1", "rom_id": 42,
                    "file_ids": [7], "status": "taken", "reason": null,
                    "created_at": "2026-12-15T10:00:00Z", "updated_at": "2026-12-15T10:00:01Z"
                }])),
            )
            .expect(1)
            .mount(&s)
            .await;
        Mock::given(method("PUT"))
            .and(path("/api/devices/deck%201/installs/r1"))
            .and(body_json(
                serde_json::json!({"status": "failed", "reason": "no room"}),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
            .expect(1)
            .mount(&s)
            .await;
        let c = Client::new(crate::normalize_server_url(&s.uri()).unwrap(), "t").unwrap();
        c.set_credentials(Some(crate::Credentials::ClientToken {
            token: "t".into(),
            device_id: Some("deck 1".into()),
            expires_at: None,
        }))
        .await;
        let reqs = c.claim_install_requests("deck 1").await.unwrap();
        assert_eq!(reqs.len(), 1);
        assert_eq!((reqs[0].rom_id, reqs[0].status), (42, InstallStatus::Taken));
        c.finish_install_request("deck 1", "r1", InstallStatus::Failed, Some("no room"))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn older_servers_say_not_found() {
        let s = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&s)
            .await;
        let c = Client::new(crate::normalize_server_url(&s.uri()).unwrap(), "t").unwrap();
        assert!(matches!(
            c.claim_install_requests("d").await,
            Err(Error::NotFound)
        ));
    }

    #[tokio::test]
    async fn reads_recommendations_in_order() {
        let s = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/recommendations"))
            .and(wiremock::matchers::query_param("limit", "30"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                {"rom": {"id": 9, "name": "Nine"}, "score": 0.9, "reasons": [],
                 "seed_rom_id": 2, "seed_rom_name": "Two"},
                {"rom": {"id": 4, "name": "Four"}, "score": 0.5, "reasons": []}
            ])))
            .mount(&s)
            .await;
        let c = Client::new(crate::normalize_server_url(&s.uri()).unwrap(), "t").unwrap();
        assert_eq!(c.recommendations(30).await.unwrap(), vec![9, 4]);
    }

    #[tokio::test]
    async fn reads_similar_games() {
        let s = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/roms/7/similar"))
            .and(wiremock::matchers::query_param("limit", "12"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                {"rom": {"id": 3}, "score": 0.8, "reasons": ["genre"]},
                {"rom": {"id": 1}, "score": 0.2, "reasons": []}
            ])))
            .mount(&s)
            .await;
        let c = Client::new(crate::normalize_server_url(&s.uri()).unwrap(), "t").unwrap();
        assert_eq!(c.similar(7, 12).await.unwrap(), vec![3, 1]);
    }

    #[test]
    fn unknown_statuses_still_parse() {
        let r: InstallRequest = serde_json::from_value(serde_json::json!({
            "id": "x", "rom_id": 1, "status": "paused"
        }))
        .unwrap();
        assert_eq!(r.status, InstallStatus::Unknown);
    }
}
