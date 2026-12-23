pub mod catalog;

use autoeq_core::{
    AutoEqError, EQ_BAND_COUNT, EqCurve, OverrideScope, Result, TrackMetadataHint, UserOverride,
};
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// Thread-safe SQLite store for user overrides, metadata cache, and local preference history.
pub struct Database {
    conn: Mutex<Connection>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreferenceEvent {
    pub id: i64,
    pub artist: String,
    pub title: String,
    pub genre: String,
    pub band_deltas: [f32; EQ_BAND_COUNT],
    pub created_at: String,
}

#[derive(Debug, Serialize)]
struct ExportDump {
    exported_at: String,
    overrides: Vec<UserOverride>,
    preference_events: Vec<PreferenceEvent>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Self::from_connection(Connection::open(path).map_err(database_error)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::from_connection(Connection::open_in_memory().map_err(database_error)?)
    }

    fn from_connection(conn: Connection) -> Result<Self> {
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn connection(&self) -> Result<MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|e| AutoEqError::Database(e.to_string()))
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.connection()?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS user_overrides (
                scope TEXT NOT NULL,
                match_key TEXT NOT NULL,
                display_label TEXT NOT NULL,
                preset_id TEXT,
                custom_curve_json TEXT,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (scope, match_key)
            );
            CREATE TABLE IF NOT EXISTS metadata_cache (
                cache_key TEXT PRIMARY KEY,
                primary_genre TEXT,
                subgenre TEXT,
                secondary_genres_json TEXT NOT NULL,
                tags_json TEXT NOT NULL,
                provider_name TEXT NOT NULL,
                confidence REAL NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS preference_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                artist TEXT NOT NULL,
                title TEXT NOT NULL,
                genre TEXT NOT NULL,
                band_deltas_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            ",
        )
        .map_err(database_error)?;
        Ok(())
    }

    pub fn upsert_override(&self, ov: &UserOverride) -> Result<()> {
        self.save_binding(ov, None)
    }

    /// Only explicit saves are history events. Band deltas are relative to flat EQ.
    pub fn save_binding(
        &self,
        ov: &UserOverride,
        context: Option<(&str, &str, &str)>,
    ) -> Result<()> {
        let mut connection = self.connection()?;
        let conn = connection.transaction().map_err(database_error)?;
        let curve_json = ov
            .custom_curve
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| AutoEqError::Serialization(e.to_string()))?;

        conn.execute(
            "
            INSERT INTO user_overrides (scope, match_key, display_label, preset_id, custom_curve_json, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(scope, match_key) DO UPDATE SET
                display_label = excluded.display_label,
                preset_id = excluded.preset_id,
                custom_curve_json = excluded.custom_curve_json,
                updated_at = excluded.updated_at
            ",
            params![
                scope_to_str(ov.scope),
                ov.match_key.trim().to_lowercase(),
                ov.display_label,
                ov.preset_id,
                curve_json,
                Utc::now().to_rfc3339(),
            ],
        )
        .map_err(database_error)?;
        if let (Some((artist, title, genre)), Some(curve)) = (context, &ov.custom_curve) {
            Self::insert_preference(&conn, artist, title, genre, &curve.bands_db)?;
        }
        conn.commit().map_err(database_error)
    }

    pub fn list_overrides(&self) -> Result<Vec<UserOverride>> {
        let conn = self.connection()?;
        let mut stmt = conn
            .prepare(
                "SELECT scope, match_key, display_label, preset_id, custom_curve_json, updated_at
                 FROM user_overrides ORDER BY updated_at DESC",
            )
            .map_err(database_error)?;

        let rows = stmt
            .query_map([], |row| {
                let scope_s: String = row.get(0)?;
                let curve_s: Option<String> = row.get(4)?;
                let custom_curve: Option<EqCurve> = curve_s
                    .as_deref()
                    .and_then(|raw| serde_json::from_str(raw).ok());
                Ok(UserOverride {
                    scope: str_to_scope(&scope_s),
                    match_key: row.get(1)?,
                    display_label: row.get(2)?,
                    preset_id: row.get(3)?,
                    custom_curve,
                    updated_at: row.get(5)?,
                })
            })
            .map_err(database_error)?;

        rows.collect::<rusqlite::Result<_>>()
            .map_err(database_error)
    }

    pub fn delete_override(&self, scope: OverrideScope, match_key: &str) -> Result<()> {
        let conn = self.connection()?;
        conn.execute(
            "DELETE FROM user_overrides WHERE scope = ?1 AND match_key = ?2",
            params![scope_to_str(scope), match_key.trim().to_lowercase()],
        )
        .map_err(database_error)?;
        Ok(())
    }

    pub fn get_cached_metadata(&self, cache_key: &str) -> Result<Option<TrackMetadataHint>> {
        Ok(self.cached_metadata_age(cache_key)?.map(|(hint, _)| hint))
    }

    pub fn cached_metadata_age(&self, cache_key: &str) -> Result<Option<(TrackMetadataHint, i64)>> {
        let conn = self.connection()?;
        let row = conn
            .query_row(
                "SELECT primary_genre, subgenre, secondary_genres_json, tags_json, provider_name, confidence,
                 COALESCE(unixepoch() - unixepoch(updated_at), 9223372036854775807)
                 FROM metadata_cache WHERE cache_key = ?1",
                params![cache_key],
                |r| {
                    let sec_json: String = r.get(2)?;
                    let tags_json: String = r.get(3)?;
                    Ok((TrackMetadataHint {
                        primary_genre: r.get(0)?,
                        subgenre: r.get(1)?,
                        secondary_genres: serde_json::from_str(&sec_json).unwrap_or_default(),
                        tags: serde_json::from_str(&tags_json).unwrap_or_default(),
                        provider_name: r.get(4)?,
                        confidence: r.get(5)?,
                    }, r.get(6)?))
                },
            )
            .optional()
            .map_err(database_error)?;
        Ok(row)
    }

    pub fn put_cached_metadata(&self, cache_key: &str, hint: &TrackMetadataHint) -> Result<()> {
        let conn = self.connection()?;
        let sec_json = serde_json::to_string(&hint.secondary_genres)
            .map_err(|e| AutoEqError::Serialization(e.to_string()))?;
        let tags_json = serde_json::to_string(&hint.tags)
            .map_err(|e| AutoEqError::Serialization(e.to_string()))?;

        conn.execute(
            "
            INSERT INTO metadata_cache (cache_key, primary_genre, subgenre, secondary_genres_json, tags_json, provider_name, confidence, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(cache_key) DO UPDATE SET
                primary_genre = excluded.primary_genre,
                subgenre = excluded.subgenre,
                secondary_genres_json = excluded.secondary_genres_json,
                tags_json = excluded.tags_json,
                provider_name = excluded.provider_name,
                confidence = excluded.confidence,
                updated_at = excluded.updated_at
            ",
            params![
                cache_key,
                hint.primary_genre,
                hint.subgenre,
                sec_json,
                tags_json,
                hint.provider_name,
                hint.confidence,
                Utc::now().to_rfc3339(),
            ],
        )
        .map_err(database_error)?;
        Ok(())
    }

    pub fn record_preference_event(
        &self,
        artist: &str,
        title: &str,
        genre: &str,
        band_deltas: &[f32; EQ_BAND_COUNT],
    ) -> Result<()> {
        let conn = self.connection()?;
        Self::insert_preference(&conn, artist, title, genre, band_deltas)
    }

    fn insert_preference(
        conn: &Connection,
        artist: &str,
        title: &str,
        genre: &str,
        band_deltas: &[f32; EQ_BAND_COUNT],
    ) -> Result<()> {
        let deltas_json = serde_json::to_string(band_deltas)
            .map_err(|e| AutoEqError::Serialization(e.to_string()))?;
        conn.execute(
            "INSERT INTO preference_events (artist, title, genre, band_deltas_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![artist, title, genre, deltas_json, Utc::now().to_rfc3339()],
        )
        .map_err(database_error)?;
        Ok(())
    }

    pub fn list_preference_events(&self) -> Result<Vec<PreferenceEvent>> {
        let conn = self.connection()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, artist, title, genre, band_deltas_json, created_at
                 FROM preference_events ORDER BY id DESC LIMIT 200",
            )
            .map_err(database_error)?;

        let rows = stmt
            .query_map([], |r| {
                let deltas_json: String = r.get(4)?;
                let band_deltas =
                    serde_json::from_str(&deltas_json).unwrap_or([0.0; EQ_BAND_COUNT]);
                Ok(PreferenceEvent {
                    id: r.get(0)?,
                    artist: r.get(1)?,
                    title: r.get(2)?,
                    genre: r.get(3)?,
                    band_deltas,
                    created_at: r.get(5)?,
                })
            })
            .map_err(database_error)?;

        rows.collect::<rusqlite::Result<_>>()
            .map_err(database_error)
    }

    pub fn export_all_json(&self) -> Result<String> {
        let dump = ExportDump {
            exported_at: Utc::now().to_rfc3339(),
            overrides: self.list_overrides()?,
            preference_events: self.list_preference_events()?,
        };
        serde_json::to_string_pretty(&dump).map_err(|e| AutoEqError::Serialization(e.to_string()))
    }

    pub fn wipe_all_personal_data(&self) -> Result<()> {
        let conn = self.connection()?;
        conn.execute_batch(
            "
            DELETE FROM user_overrides;
            DELETE FROM metadata_cache;
            DELETE FROM preference_events;
            ",
        )
        .map_err(database_error)?;
        Ok(())
    }
}

fn database_error(error: rusqlite::Error) -> AutoEqError {
    AutoEqError::Database(error.to_string())
}

fn scope_to_str(scope: OverrideScope) -> &'static str {
    match scope {
        OverrideScope::Track => "track",
        OverrideScope::Album => "album",
        OverrideScope::Artist => "artist",
        OverrideScope::Genre => "genre",
        OverrideScope::Device => "device",
    }
}

fn str_to_scope(raw: &str) -> OverrideScope {
    match raw {
        "album" => OverrideScope::Album,
        "artist" => OverrideScope::Artist,
        "genre" => OverrideScope::Genre,
        "device" => OverrideScope::Device,
        _ => OverrideScope::Track,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn cache_age_tracks_expiry_and_refresh() {
        let db = Database::open_in_memory().expect("db");
        let hint = TrackMetadataHint {
            primary_genre: Some("rock".into()),
            subgenre: None,
            secondary_genres: vec![],
            tags: vec![],
            provider_name: "MusicBrainz".into(),
            confidence: 0.9,
        };
        db.put_cached_metadata("song", &hint).expect("cache");
        let age = || {
            db.cached_metadata_age("song")
                .expect("read")
                .expect("hit")
                .1
        };
        assert!((0..60).contains(&age()));
        db.connection()
            .expect("lock")
            .execute(
                "UPDATE metadata_cache SET updated_at=datetime('now','-31 days')",
                [],
            )
            .expect("age");
        assert!(age() > 30 * 86400);
        db.put_cached_metadata("song", &hint).expect("refresh");
        assert!((0..60).contains(&age()));
    }

    #[test]
    fn bypass_is_runtime_only_even_for_legacy_overrides() -> serde_json::Result<()> {
        let mut stored = serde_json::to_value(EqCurve {
            bypass: true,
            ..EqCurve::flat()
        })?;
        assert!(stored.get("bypass").is_none());
        stored["bypass"] = serde_json::json!(true);
        assert!(!serde_json::from_value::<EqCurve>(stored)?.bypass);
        Ok(())
    }

    #[test]
    fn crud_export_and_wipe_work() {
        let db = Database::open_in_memory().expect("in-memory db");
        let ov = UserOverride {
            scope: OverrideScope::Artist,
            match_key: "metallica".into(),
            display_label: "Metallica".into(),
            preset_id: Some("metal".into()),
            custom_curve: None,
            updated_at: String::new(),
        };
        db.upsert_override(&ov).expect("upsert");
        assert_eq!(db.list_overrides().expect("list").len(), 1);

        let json = db.export_all_json().expect("export");
        assert!(json.contains("metallica"));

        db.wipe_all_personal_data().expect("wipe");
        assert!(db.list_overrides().expect("list after wipe").is_empty());
    }
}
