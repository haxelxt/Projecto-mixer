//! Read-only song catalogue, kept separate from personal settings and history.
use autoeq_core::TrackMetadataHint;
use rusqlite::{Connection, OpenFlags, Result};
use std::path::Path;

pub fn key(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .replace(['’', '‘'], "'")
        .replace(['–', '—'], "-")
}

pub struct Catalog {
    conn: Connection,
    pub tracks: u32,
}

impl Catalog {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let tracks =
            conn.query_row("SELECT tracks FROM catalog_info WHERE version=1", [], |r| {
                r.get(0)
            })?;
        Ok(Self { conn, tracks })
    }

    pub fn lookup(
        &self,
        artist: &str,
        title: &str,
        album: &str,
        duration: f64,
    ) -> Result<Option<TrackMetadataHint>> {
        let (artist, title, album) = (key(artist), key(title), key(album));
        if artist.is_empty() || title.is_empty() {
            return Ok(None);
        }
        // Keep version annotations. Equally ranked editions must agree on EQ tags.
        let mut stmt = self.conn.prepare_cached(
            "SELECT artist, album, duration, genres, acousticness, speechiness, energy, danceability, inferred
             FROM tracks WHERE title=?1 AND (artist=?2 OR (?3<>'' AND album=?3))"
        )?;
        let mut rows = stmt.query([&title, &artist, &album])?;
        let mut best = 0;
        let mut hint: Option<TrackMetadataHint> = None;
        let mut conflicting_artist = false;
        while let Some(row) = rows.next()? {
            let credit: String = row.get(0)?;
            let same_album = !album.is_empty() && row.get::<_, String>(1)? == album;
            let seconds: Option<f64> = row.get(2)?;
            let timed = match seconds {
                Some(s) if duration > 0.0 && (s - duration).abs() > 3.0 => continue,
                Some(_) => duration > 0.0,
                None => false,
            };
            let inferred: bool = row.get(8)?;
            // Rank by identity, explicit credit and duration, in that order.
            let rank = if credit == artist {
                (if same_album { 8 } else { 4 }) + 2 * i32::from(!inferred)
            } else if credit.is_empty() && same_album && (title != album || timed) {
                1
            } else {
                conflicting_artist |= same_album && !credit.is_empty();
                continue;
            } + i32::from(timed);
            if rank < best {
                continue;
            }
            let mut tags: Vec<String> = row
                .get::<_, String>(3)?
                .split('|')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            let primary_genre = tags.first().cloned();
            // Descriptor heuristics, never interpret Spotify scores as dB measurements.
            let feature = |i: usize| row.get::<_, Option<f64>>(i);
            if feature(4)?.is_some_and(|x| x >= 0.8) {
                tags.push("acoustic".into());
            }
            if feature(5)?.is_some_and(|x| x >= 0.66) {
                tags.push("spoken".into());
            }
            if feature(6)?.is_some_and(|x| x <= 0.2) {
                tags.push("mellow".into());
            }
            if feature(7)?.is_some_and(|x| x >= 0.8) && feature(6)?.is_some_and(|x| x >= 0.65) {
                tags.push("dance".into());
            }
            if rank == best {
                if credit.is_empty() || hint.as_ref().is_some_and(|h| h.tags != tags) {
                    hint = None;
                }
                continue;
            }
            best = rank;
            hint = (!tags.is_empty()).then(|| TrackMetadataHint {
                primary_genre,
                subgenre: None,
                secondary_genres: vec![],
                tags,
                provider_name: if credit.is_empty() {
                    "Zenodo (album + title)"
                } else if inferred {
                    "Zenodo (estimated artist)"
                } else {
                    "Zenodo (artist + title)"
                }
                .into(),
                confidence: if credit.is_empty() {
                    0.58
                } else if inferred {
                    0.72
                } else if same_album {
                    0.95
                } else {
                    0.85
                },
            });
        }
        if conflicting_artist && best < 8 {
            return Ok(None);
        }
        Ok(hint)
    }
}
