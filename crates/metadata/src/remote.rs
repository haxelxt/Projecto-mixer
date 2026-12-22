use async_trait::async_trait;
use autoeq_core::{AutoEqError, MetadataProvider, Result, TrackMetadataHint};
use serde::Deserialize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// Rate-limited MusicBrainz metadata client (max 1 request / second, descriptive User-Agent).
pub struct MusicBrainzProvider {
    client: reqwest::Client,
    last_request: Arc<Mutex<Option<Instant>>>,
    enabled: bool,
}

impl MusicBrainzProvider {
    pub fn new(enabled: bool) -> Self {
        let client = reqwest::Client::builder()
            .user_agent("AutoEQ/0.2.0 ( https://github.com/autoeq/autoeq )")
            .timeout(Duration::from_secs(6))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            client,
            last_request: Arc::new(Mutex::new(None)),
            enabled,
        }
    }

    async fn respect_rate_limit(&self) {
        let mut guard = self.last_request.lock().await;
        if let Some(last) = *guard {
            let min_interval = Duration::from_millis(1100);
            let elapsed = last.elapsed();
            if elapsed < min_interval {
                tokio::time::sleep(min_interval - elapsed).await;
            }
        }
        *guard = Some(Instant::now());
    }
}

#[derive(Debug, Deserialize)]
struct MbSearchResponse {
    recordings: Option<Vec<MbRecording>>,
}

#[derive(Debug, Deserialize)]
struct MbRecording {
    tags: Option<Vec<MbTag>>,
}

#[derive(Debug, Deserialize)]
struct MbTag {
    name: String,
    count: Option<i64>,
}

#[async_trait]
impl MetadataProvider for MusicBrainzProvider {
    fn name(&self) -> &str {
        "MusicBrainz"
    }

    async fn lookup_track(
        &self,
        artist: &str,
        title: &str,
        _album: Option<&str>,
    ) -> Result<Option<TrackMetadataHint>> {
        if !self.enabled || artist.trim().is_empty() || title.trim().is_empty() {
            return Ok(None);
        }

        self.respect_rate_limit().await;

        let query = format!(
            "recording:\"{}\" AND artist:\"{}\"",
            title.trim(),
            artist.trim()
        );
        let resp = self
            .client
            .get("https://musicbrainz.org/ws/2/recording")
            .query(&[("query", query.as_str()), ("fmt", "json"), ("limit", "3")])
            .send()
            .await
            .map_err(|e| AutoEqError::Metadata(e.to_string()))?;

        if !resp.status().is_success() {
            tracing::warn!(status = %resp.status(), "MusicBrainz lookup returned non-200");
            return Ok(None);
        }

        let parsed: MbSearchResponse = resp
            .json()
            .await
            .map_err(|e| AutoEqError::Metadata(e.to_string()))?;

        let mut tags: Vec<(String, i64)> = parsed
            .recordings
            .unwrap_or_default()
            .into_iter()
            .flat_map(|r| r.tags.unwrap_or_default())
            .map(|t| (t.name, t.count.unwrap_or(1)))
            .collect();

        tags.sort_by_key(|t| std::cmp::Reverse(t.1));
        if tags.is_empty() {
            return Ok(None);
        }

        let primary = tags.first().map(|t| t.0.clone());
        let secondary = tags.iter().skip(1).take(3).map(|t| t.0.clone()).collect();
        let all_tags = tags.into_iter().take(6).map(|t| t.0).collect();

        Ok(Some(TrackMetadataHint {
            primary_genre: primary,
            subgenre: None,
            secondary_genres: secondary,
            tags: all_tags,
            provider_name: self.name().to_string(),
            confidence: 0.72,
        }))
    }
}

/// Optional Last.fm metadata client (requires user API key, rate-limited <= 2 req/sec).
pub struct LastFmProvider {
    client: reqwest::Client,
    last_request: Arc<Mutex<Option<Instant>>>,
    api_key: String,
    enabled: bool,
}

impl LastFmProvider {
    pub fn new(enabled: bool, api_key: String) -> Self {
        let client = reqwest::Client::builder()
            .user_agent("AutoEQ/0.2.0")
            .timeout(Duration::from_secs(6))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            client,
            last_request: Arc::new(Mutex::new(None)),
            api_key,
            enabled,
        }
    }

    async fn respect_rate_limit(&self) {
        let mut guard = self.last_request.lock().await;
        if let Some(last) = *guard {
            let min_interval = Duration::from_millis(550);
            let elapsed = last.elapsed();
            if elapsed < min_interval {
                tokio::time::sleep(min_interval - elapsed).await;
            }
        }
        *guard = Some(Instant::now());
    }
}

#[derive(Debug, Deserialize)]
struct LastFmTopTagsResp {
    toptags: Option<LastFmTagList>,
}

#[derive(Debug, Deserialize)]
struct LastFmTagList {
    tag: Option<Vec<LastFmTag>>,
}

#[derive(Debug, Deserialize)]
struct LastFmTag {
    name: String,
}

#[async_trait]
impl MetadataProvider for LastFmProvider {
    fn name(&self) -> &str {
        "Last.fm"
    }

    async fn lookup_track(
        &self,
        artist: &str,
        title: &str,
        _album: Option<&str>,
    ) -> Result<Option<TrackMetadataHint>> {
        if !self.enabled || self.api_key.trim().is_empty() || artist.trim().is_empty() {
            return Ok(None);
        }

        self.respect_rate_limit().await;

        let resp = self
            .client
            .get("https://ws.audioscrobbler.com/2.0/")
            .query(&[
                ("method", "track.getTopTags"),
                ("artist", artist.trim()),
                ("track", title.trim()),
                ("api_key", self.api_key.trim()),
                ("format", "json"),
                ("autocorrect", "1"),
            ])
            .send()
            .await
            .map_err(|e| AutoEqError::Metadata(e.to_string()))?;

        if !resp.status().is_success() {
            return Ok(None);
        }

        let parsed: LastFmTopTagsResp = resp
            .json()
            .await
            .map_err(|e| AutoEqError::Metadata(e.to_string()))?;

        let tags: Vec<String> = parsed
            .toptags
            .and_then(|l| l.tag)
            .unwrap_or_default()
            .into_iter()
            .map(|t| t.name)
            .take(5)
            .collect();

        if tags.is_empty() {
            return Ok(None);
        }

        Ok(Some(TrackMetadataHint {
            primary_genre: tags.first().cloned(),
            subgenre: None,
            secondary_genres: tags.iter().skip(1).take(2).cloned().collect(),
            tags,
            provider_name: self.name().to_string(),
            confidence: 0.70,
        }))
    }
}
