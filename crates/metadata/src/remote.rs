use async_trait::async_trait;
use autoeq_core::{AutoEqError, MetadataProvider, Result, TrackMetadataHint};
use serde::Deserialize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

use std::sync::atomic::{AtomicU64, Ordering};
static NEXT_MB: Mutex<Option<Instant>> = Mutex::const_new(None);
static REQUESTS: AtomicU64 = AtomicU64::new(0);
static FAILURES: AtomicU64 = AtomicU64::new(0);

pub struct MusicBrainzProvider {
    client: reqwest::Client,
    enabled: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Entity {
    id: String,
    title: String,
    name: String,
    disambiguation: String,
    artist_credit: Vec<Credit>,
    releases: Vec<Entity>,
    genres: Vec<MbTag>,
    tags: Vec<MbTag>,
}
#[derive(Deserialize)]
struct Credit {
    artist: Entity,
    #[serde(default)]
    name: String,
}
#[derive(Deserialize)]
struct MbTag {
    name: String,
    count: Option<i64>,
}
#[derive(Deserialize)]
struct Search {
    recordings: Vec<Entity>,
}

fn norm(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn version(s: &str) -> (String, u8) {
    let words = norm(s);
    let mut flags = 0;
    let base = words
        .split_whitespace()
        .filter(|w| {
            flags |= match *w {
                "live" => 1,
                "remix" => 2,
                "remaster" | "remastered" => 4,
                _ => return true,
            };
            false
        })
        .collect::<Vec<_>>()
        .join(" ");
    // Streaming services often append the mastering year to the title.
    let base = if flags & 4 != 0 {
        base.rsplit_once(' ')
            .filter(|(_, year)| year.len() == 4 && year.parse::<u16>().is_ok())
            .map(|(name, _)| name.to_owned())
            .unwrap_or(base)
    } else {
        base
    };
    (base, flags)
}

fn select_recording(
    rows: &[Entity],
    artist: &str,
    title: &str,
    album: &str,
) -> Option<(usize, Option<usize>, usize)> {
    let (base, flags) = version(title);
    let album = norm(album);
    let artist = norm(artist);
    rows.iter()
        .enumerate()
        .filter_map(|(i, row)| {
            let credit = row
                .artist_credit
                .iter()
                .position(|c| norm(&c.artist.name) == artist || norm(&c.name) == artist)?;
            let (candidate, kind) = version(&row.title);
            let kind = kind | version(&row.disambiguation).1;
            if kind & 3 != flags & 3 || (kind & 4 != 0 && flags & 4 == 0) {
                return None;
            }
            let release = row
                .releases
                .iter()
                .position(|r| !album.is_empty() && norm(&r.title) == album);
            let exact = norm(&row.title) == norm(title);
            if !exact
                && (base != candidate
                    || base.is_empty()
                    || (flags & 4 != 0 && kind & 4 == 0 && release.is_none()))
            {
                return None;
            }
            Some((
                (
                    release.is_some(),
                    exact,
                    kind == flags,
                    std::cmp::Reverse(i),
                ),
                (i, release, credit),
            ))
        })
        .max_by_key(|v| v.0)
        .map(|v| v.1)
}

fn hint(mut data: Entity, source: &str, confidence: f32) -> Option<TrackMetadataHint> {
    let mut labels = Vec::new();
    for list in [&mut data.genres, &mut data.tags] {
        list.sort_by_key(|t| std::cmp::Reverse(t.count.unwrap_or(1)));
        for tag in list {
            let name = tag.name.trim().to_lowercase();
            if tag.count.unwrap_or(1) > 0
                && !name.is_empty()
                && !labels.contains(&name)
                && labels.len() < 8
            {
                labels.push(name);
            }
        }
    }
    Some(TrackMetadataHint {
        primary_genre: Some(labels.first()?.clone()),
        subgenre: None,
        secondary_genres: labels.iter().skip(1).take(3).cloned().collect(),
        tags: labels,
        provider_name: format!("MusicBrainz ({source})"),
        confidence,
    })
}

fn mb_error(e: reqwest::Error) -> AutoEqError {
    FAILURES.fetch_add(1, Ordering::Relaxed);
    AutoEqError::Metadata(e.without_url().to_string())
}

impl MusicBrainzProvider {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            client: reqwest::Client::new(),
        }
    }
    pub fn counters() -> (u64, u64) {
        (
            REQUESTS.load(Ordering::Relaxed),
            FAILURES.load(Ordering::Relaxed),
        )
    }
    async fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
    ) -> Result<T> {
        for attempt in 0..=1 {
            let mut next = NEXT_MB.lock().await;
            if let Some(deadline) = *next {
                tokio::time::sleep(deadline.saturating_duration_since(Instant::now())).await;
            }
            *next = Some(Instant::now() + Duration::from_millis(1100));
            drop(next);
            REQUESTS.fetch_add(1, Ordering::Relaxed);
            let response = self
                .client
                .get(format!("https://musicbrainz.org/ws/2/{path}"))
                .header(
                    "User-Agent",
                    concat!(
                        "AutoEQ/",
                        env!("CARGO_PKG_VERSION"),
                        " ( https://github.com/haxelxt/Projecto-mixer )"
                    ),
                )
                .timeout(Duration::from_secs(30))
                .query(&[("fmt", "json")])
                .query(params)
                .send()
                .await
                .map_err(mb_error)?;
            if attempt == 0 && response.status() == reqwest::StatusCode::SERVICE_UNAVAILABLE {
                let wait = response
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(2);
                if wait <= 30 {
                    FAILURES.fetch_add(1, Ordering::Relaxed);
                    let mut next = NEXT_MB.lock().await;
                    *next = (*next).max(Some(Instant::now() + Duration::from_secs(wait)));
                    continue;
                }
            }
            return response
                .error_for_status()
                .map_err(mb_error)?
                .json::<T>()
                .await
                .map_err(mb_error);
        }
        Err(AutoEqError::Metadata("MusicBrainz busy".into()))
    }
    pub async fn test_api(&self) -> Result<()> {
        self.get::<Search>(
            "recording/",
            &[("query", "recording:Imagine"), ("limit", "1")],
        )
        .await
        .map(|_| ())
    }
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
        album: Option<&str>,
    ) -> Result<Option<TrackMetadataHint>> {
        if !self.enabled || artist.trim().is_empty() || title.trim().is_empty() {
            return Ok(None);
        }
        let album = album.unwrap_or_default();
        let escape = |s: &str| s.trim().replace('\\', "\\\\").replace('"', "\\\"");
        let (base, flags) = version(title);
        let search_title = if flags != 0 && !base.is_empty() {
            base
        } else {
            escape(title)
        };
        let mut query = format!(
            "recording:\"{}\" AND artist:\"{}\"",
            search_title,
            escape(artist)
        );
        if !album.trim().is_empty() {
            query = format!("({query}) AND (release:\"{}\"^4 OR {query})", escape(album));
        }
        let rows: Search = self
            .get("recording/", &[("query", &query), ("limit", "15")])
            .await?;
        let Some((i, release, credit)) = select_recording(&rows.recordings, artist, title, album)
        else {
            return Ok(None);
        };
        let mut rows = rows.recordings;
        let mut row = rows.swap_remove(i);
        let score = if release.is_some() { 0.92 } else { 0.78 };
        let sources = [
            ("recording", Some(row.id.clone()), score),
            ("release", release.map(|j| row.releases[j].id.clone()), 0.65),
            (
                "artist",
                Some(row.artist_credit[credit].artist.id.clone()),
                0.50,
            ),
        ];
        for (kind, id, confidence) in sources {
            let Some(id) = id
                .filter(|s| s.len() == 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
            else {
                continue;
            };
            let data = self
                .get::<Entity>(&format!("{kind}/{id}"), &[("inc", "genres+tags")])
                .await?;
            if data
                .genres
                .iter()
                .any(|g| g.count.unwrap_or(1) > 0 && !g.name.trim().is_empty())
            {
                return Ok(hint(data, kind, confidence));
            }
            if kind == "recording" {
                row.tags.extend(data.tags);
            }
        }
        Ok(hint(row, "tags", 0.55))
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
            .timeout(Duration::from_secs(30))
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separates_versions_and_prefers_album() -> serde_json::Result<()> {
        let search: Search = serde_json::from_value(serde_json::json!({"recordings":[
            {"title":"Song","artist-credit":[{"artist":{"name":"Other"}}]},
            {"title":"Song","artist-credit":[{"artist":{"name":"Band"}}],"disambiguation":"live at Wembley"},
            {"title":"Song","artist-credit":[{"artist":{"name":"Band"}}]},
            {"title":"Song","artist-credit":[{"artist":{"name":"Band"}}],"releases":[{"title":"Studio"}]},
            {"title":"Song (Remix)","artist-credit":[{"artist":{"name":"Band"}}]}
        ]}))?;
        let pick =
            |title| select_recording(&search.recordings, "Band", title, "Studio").map(|v| v.0);
        assert_eq!(pick("Song"), Some(3));
        assert_eq!(pick("Song - Live"), Some(1));
        assert_eq!(pick("Song - Remix"), Some(4));
        assert_eq!(pick("Song - 2020 Remaster"), Some(3));
        assert_eq!(pick("Other song"), None);
        Ok(())
    }
    #[test]
    fn genres_outrank_tags_and_duplicates_are_removed()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let row: Entity = serde_json::from_value(
            serde_json::json!({"genres":[{"name":"Rock","count":1}],"tags":[{"name":"bright","count":9},{"name":"rock"},{"name":"noise","count":-1}]}),
        )?;
        let result = hint(row, "recording", 0.92).ok_or("missing hint")?;
        assert_eq!(result.tags, ["rock", "bright"]);
        assert_eq!(result.primary_genre.as_deref(), Some("rock"));
        Ok(())
    }
    #[tokio::test]
    #[ignore = "requires public MusicBrainz API"]
    async fn musicbrainz_live_lookup() -> Result<()> {
        let result = MusicBrainzProvider::new(true)
            .lookup_track("Metallica", "Master of Puppets", Some("Master of Puppets"))
            .await?;
        assert!(result.is_some(), "expected genre or tags");
        Ok(())
    }
}
