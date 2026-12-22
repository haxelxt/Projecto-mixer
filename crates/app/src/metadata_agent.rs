//! One cancellable lookup per recording. Only the media worker owns the result receiver.
use autoeq_core::{AppConfig, MetadataProvider, TrackInfo, TrackMetadataHint};
use autoeq_database::{Database, catalog::Catalog};
use autoeq_metadata::{LastFmProvider, LocalKnowledgeBase, MusicBrainzProvider};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::{sync::oneshot, task::JoinHandle};

type Provider = Arc<dyn MetadataProvider>;

#[derive(Default)]
pub struct Agent {
    key: Option<String>,
    task: Option<JoinHandle<()>>,
    result: Option<oneshot::Receiver<(TrackMetadataHint, &'static str)>>,
    source: &'static str,
    pub hint: Option<TrackMetadataHint>,
    catalog: Option<Arc<Mutex<Catalog>>>,
    catalog_status: String,
    musicbrainz: Arc<OnceLock<Provider>>,
    lastfm: Arc<OnceLock<Provider>>,
    // A blocking SQLite operation can outlive an aborted Tokio task.
    writes_disabled: Arc<Mutex<bool>>,
}

impl Agent {
    pub fn with_catalog(data_dir: &std::path::Path) -> Self {
        let mut paths = Vec::new();
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            paths.push(dir.join("data/catalog.sqlite"));
            // Cargo debug/release and the standalone build live in target/<profile>.
            if let Some(target) = dir.parent().filter(|p| p.ends_with("target"))
                && let Some(root) = target.parent()
            {
                paths.push(root.join("data/catalog.sqlite"));
            }
        }
        paths.push(data_dir.join("catalog.sqlite"));
        let mut agent = Self::default();
        agent.catalog_status = "Offline catalog not found".into();
        for path in paths.into_iter().filter(|path| path.is_file()) {
            match Catalog::open(&path) {
                Ok(catalog) => {
                    agent.catalog_status =
                        format!("Offline catalog - {} indexed tracks", catalog.tracks);
                    agent.catalog = Some(Arc::new(Mutex::new(catalog)));
                    break;
                }
                Err(err) => {
                    agent.catalog_status = "Offline catalog unavailable".into();
                    tracing::warn!(%err, ?path, "Cannot open offline catalog");
                }
            }
        }
        agent
    }

    pub fn catalog_status(&self) -> &str {
        &self.catalog_status
    }

    fn cancel(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.result = None;
        self.hint = None;
    }

    pub fn status(&self, enabled: bool) -> String {
        if !enabled {
            "Stopped".into()
        } else if self.result.is_some() {
            "Looking up metadata".into()
        } else if let Some(hint) = &self.hint {
            format!(
                "Running - {} / {} / {:.0}% / {}",
                self.source,
                hint.provider_name,
                hint.confidence * 100.0,
                hint.tags.join(", ")
            )
        } else if self.key.is_some() {
            "Running - no matching tags".into()
        } else {
            "Running - waiting for a track".into()
        }
    }

    pub fn reset_providers(&mut self) {
        self.cancel();
        self.key = None;
        self.lastfm = Default::default();
        self.disable_pending_writes();
    }

    fn disable_pending_writes(&mut self) {
        *self
            .writes_disabled
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = true;
        self.writes_disabled = Arc::new(Mutex::new(false));
    }

    pub fn wipe(&mut self, db: &Database) -> autoeq_core::Result<()> {
        self.cancel();
        // Keep the current key so the next progress tick cannot recreate it.
        self.disable_pending_writes();
        db.wipe_all_personal_data()
    }

    pub fn observe(&mut self, track: &TrackInfo, config: &AppConfig, db: &Arc<Database>) {
        let key = (config.collect_metadata
            && track.has_usable_metadata()
            && !track.is_podcast
            && !track.artist.trim().is_empty())
        .then(|| {
            format!(
                "{}::{}",
                track.canonical_key(),
                track.album.trim().to_lowercase()
            )
        });
        if self.key == key {
            return;
        }
        self.cancel();
        self.key = key.clone();
        let Some(key) = key else { return };
        let mb = config.enable_musicbrainz.then(|| self.musicbrainz.clone());
        let fm = (config.enable_lastfm && !config.lastfm_api_key.trim().is_empty())
            .then(|| (self.lastfm.clone(), config.lastfm_api_key.clone()));
        let timeout = std::time::Duration::from_secs(config.agent_timeout_secs.clamp(1, 30));
        let lastfm_first = config.lastfm_first;
        let offline = mb.is_none() && fm.is_none();
        let reuse = config.reuse_cached_tags;
        let ttl = i64::from(config.metadata_cache_days.clamp(1, 365)) * 86400;
        let (tx, rx) = oneshot::channel();
        self.result = Some(rx);
        let db = db.clone();
        let (artist, title, album) = (
            track.artist.clone(),
            track.title.clone(),
            track.album.clone(),
        );
        let legacy_key = track.canonical_key();
        let duration = track.duration_secs;
        let catalog = self.catalog.clone().filter(|_| config.enable_catalog);
        let min_confidence = if config.metadata_eq.enabled {
            config.metadata_eq.minimum_confidence
        } else {
            0.0
        };
        let disabled = self.writes_disabled.clone();
        self.task = Some(tokio::spawn(async move {
            if let Some(catalog) = catalog {
                let (a, t, b) = (artist.clone(), title.clone(), album.clone());
                let hit = tokio::task::spawn_blocking(move || {
                    catalog
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .lookup(&a, &t, &b, duration)
                })
                .await;
                match hit {
                    Ok(Ok(Some(hint)))
                        if hint.confidence >= min_confidence
                            && autoeq_classifier::metadata_eq::has_known_tag(&hint) =>
                    {
                        let _ = tx.send((hint, "offline catalog"));
                        return;
                    }
                    Ok(Ok(_)) => {}
                    _ => tracing::warn!("Offline catalog lookup failed"),
                }
            }
            let cache = db.clone();
            let id = key.clone();
            let cached = tokio::task::spawn_blocking(move || {
                match cache.cached_metadata_age(&id)? {
                    Some(hint) => Ok(Some(hint)),
                    // Previous versions keyed the cache by artist and title alone.
                    None => cache.cached_metadata_age(&legacy_key),
                }
            })
            .await;
            let mut fallback = None;
            match cached {
                Ok(Ok(Some((h, age))))
                    if h.provider_name != "LocalKnowledgeBase"
                        && h.provider_name != "MediaSession" =>
                {
                    if offline || (reuse && (0..ttl).contains(&age)) {
                        let _ = tx.send((h, "cache"));
                        return;
                    }
                    fallback = Some(h);
                }
                Ok(Ok(Some(_))) if offline => return,
                Ok(Ok(Some(_))) => {}
                Ok(Ok(None)) => {
                    // Persist identity even when no online service is configured or reachable.
                    let local = LocalKnowledgeBase::new()
                        .lookup_track(&artist, &title, Some(&album))
                        .await
                        .ok()
                        .flatten()
                        .unwrap_or_else(|| TrackMetadataHint {
                            primary_genre: None,
                            subgenre: None,
                            secondary_genres: vec![],
                            tags: vec![],
                            provider_name: "MediaSession".into(),
                            confidence: 0.0,
                        });
                    save(db.clone(), disabled.clone(), key.clone(), local).await;
                }
                _ => tracing::warn!("Metadata cache read failed"),
            }
            let musicbrainz = mb.as_ref().map(|cell| {
                cell.get_or_init(|| Arc::new(MusicBrainzProvider::new(true)) as Provider)
            });
            let lastfm = fm.as_ref().map(|(cell, api_key)| {
                cell.get_or_init(|| {
                    Arc::new(LastFmProvider::new(true, api_key.clone())) as Provider
                })
            });
            let mut providers = [musicbrainz, lastfm];
            if lastfm_first {
                providers.reverse();
            }
            for provider in providers.into_iter().flatten() {
                let lookup = provider.lookup_track(&artist, &title, Some(&album));
                match tokio::time::timeout(timeout, lookup).await {
                    Ok(Ok(Some(hint))) => {
                        let _ = tx.send((hint.clone(), "online"));
                        save(db, disabled, key, hint).await;
                        return;
                    }
                    Ok(Ok(None)) => {}
                    Err(_) => {
                        tracing::warn!(provider = provider.name(), "Metadata lookup timed out")
                    }
                    Ok(Err(_)) => {
                        tracing::warn!(provider = provider.name(), "Metadata lookup failed")
                    }
                }
            }
            if let Some(h) = fallback {
                let _ = tx.send((h, "cache after failed refresh"));
            }
        }));
    }

    pub fn poll(&mut self) -> bool {
        if let Some(rx) = &mut self.result {
            match rx.try_recv() {
                Ok((hint, source)) => {
                    self.source = source;
                    self.hint = Some(hint);
                    self.result = None;
                    return true;
                }
                Err(oneshot::error::TryRecvError::Closed) => self.result = None,
                Err(oneshot::error::TryRecvError::Empty) => {}
            }
        }
        false
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.cancel();
    }
}

async fn save(db: Arc<Database>, disabled: Arc<Mutex<bool>>, key: String, hint: TrackMetadataHint) {
    let result = tokio::task::spawn_blocking(move || {
        let guard = disabled.lock().unwrap_or_else(|e| e.into_inner());
        if !*guard {
            db.put_cached_metadata(&key, &hint)?;
        }
        Ok::<_, autoeq_core::AutoEqError>(())
    })
    .await;
    if !matches!(result, Ok(Ok(()))) {
        tracing::warn!("Metadata cache write failed");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::sync::Notify;

    struct Slow {
        started: Notify,
        release: Notify,
    }

    #[async_trait::async_trait]
    impl MetadataProvider for Slow {
        fn name(&self) -> &str {
            "Fake"
        }
        async fn lookup_track(
            &self,
            _: &str,
            _: &str,
            _: Option<&str>,
        ) -> autoeq_core::Result<Option<TrackMetadataHint>> {
            self.started.notify_one();
            self.release.notified().await;
            Ok(Some(TrackMetadataHint {
                primary_genre: Some("Rock".into()),
                subgenre: None,
                secondary_genres: vec![],
                tags: vec!["rock".into()],
                provider_name: self.name().into(),
                confidence: 0.8,
            }))
        }
    }

    fn track(album: &str) -> TrackInfo {
        TrackInfo {
            artist: "Band".into(),
            title: "Song".into(),
            album: album.into(),
            ..Default::default()
        }
    }

    async fn finish(agent: &mut Agent) {
        tokio::time::timeout(Duration::from_secs(3), agent.task.take().unwrap())
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn stop_restart_and_refresh_with_lastfm_timeout() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let mut agent = Agent::default();
        let slow = Arc::new(Slow {
            started: Notify::new(),
            release: Notify::new(),
        });
        assert!(agent.musicbrainz.set(slow.clone()).is_ok());
        let mut cfg = AppConfig {
            enable_musicbrainz: true,
            ..Default::default()
        };
        let song = track("Studio");
        agent.observe(&song, &cfg, &db);
        tokio::time::timeout(Duration::from_secs(3), slow.started.notified())
            .await
            .unwrap();
        let old = agent.task.as_ref().unwrap().abort_handle();
        cfg.collect_metadata = false;
        agent.reset_providers();
        agent.observe(&song, &cfg, &db);
        assert!(agent.task.is_none());
        assert_eq!(agent.status(false), "Stopped");
        cfg.collect_metadata = true;
        slow.release.notify_one();
        agent.observe(&song, &cfg, &db);
        finish(&mut agent).await;
        assert!(old.is_finished());
        assert!(agent.poll());

        agent.reset_providers();
        cfg.enable_lastfm = true;
        cfg.lastfm_api_key = "test".into();
        cfg.lastfm_first = true;
        cfg.reuse_cached_tags = false;
        cfg.agent_timeout_secs = 1;
        let fm = Arc::new(Slow {
            started: Notify::new(),
            release: Notify::new(),
        });
        assert!(agent.lastfm.set(fm.clone()).is_ok());
        slow.release.notify_one();
        agent.observe(&song, &cfg, &db);
        finish(&mut agent).await;
        tokio::time::timeout(Duration::from_secs(1), fm.started.notified())
            .await
            .unwrap();
        assert!(agent.poll());
        assert!(agent.status(true).contains("Fake"));
        assert_eq!(agent.source, "online");
        agent.reset_providers();
        cfg.enable_lastfm = false;
        agent.observe(&song, &cfg, &db);
        finish(&mut agent).await;
        assert!(agent.poll());
        assert_eq!(agent.source, "cache after failed refresh");
        assert_eq!(agent.hint.as_ref().unwrap().tags, ["rock"]);
    }

    #[tokio::test]
    #[ignore = "requires data/catalog.sqlite generated from Zenodo 11453410"]
    async fn zenodo_catalog_precedes_network_and_drives_eq() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let mut agent = Agent::with_catalog(&data);
        assert!(agent.catalog.is_some());
        let db = Arc::new(Database::open_in_memory().unwrap());
        let slow = Arc::new(Slow {
            started: Notify::new(),
            release: Notify::new(),
        });
        assert!(agent.musicbrainz.set(slow).is_ok());
        let cfg = AppConfig {
            enable_musicbrainz: true,
            ..Default::default()
        };
        for (artist, title, album, duration) in [
            ("The Weeknd", "Blinding Lights", "After Hours", 200.0),
            ("Metallica", "Master of Puppets", "Master Of Puppets", 515.0),
            (
                "Phoebe Bridgers",
                "Friday I'm In Love - Recorded at Spotify Studios NYC",
                "Spotify Singles",
                0.0,
            ),
        ] {
            let song = TrackInfo {
                artist: artist.into(),
                title: title.into(),
                album: album.into(),
                duration_secs: duration,
                playback_status: autoeq_core::PlaybackStatus::Playing,
                ..Default::default()
            };
            agent.observe(&song, &cfg, &db);
            finish(&mut agent).await;
            assert!(agent.poll(), "{title}");
            assert_eq!(agent.source, "offline catalog");
            let mut class = autoeq_core::ClassificationResult::default();
            let curve = autoeq_classifier::metadata_eq::calculate(
                &song,
                &mut class,
                agent.hint.as_ref(),
                &cfg,
            )
            .unwrap();
            assert!(!curve.is_effectively_flat());
            println!("{title} - {} {:?}", class.reason, curve.bands_db);
        }
    }

    #[tokio::test]
    async fn cached_tags_drive_track_eq_without_a_genre_preset() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let mut agent = Agent::default();
        let config = AppConfig::default();
        let track = TrackInfo {
            playback_status: autoeq_core::PlaybackStatus::Playing,
            ..track("Studio")
        };
        let hint = TrackMetadataHint {
            primary_genre: Some("Unlisted style".into()),
            subgenre: None,
            secondary_genres: vec![],
            tags: vec!["piano".into(), "bright".into()],
            provider_name: "MusicBrainz".into(),
            confidence: 0.72,
        };
        db.put_cached_metadata("band::song::studio", &hint).unwrap();
        agent.observe(&track, &config, &db);
        finish(&mut agent).await;
        assert!(agent.poll());
        let mut class = autoeq_core::ClassificationResult::default();
        let curve = autoeq_classifier::metadata_eq::calculate(
            &track,
            &mut class,
            agent.hint.as_ref(),
            &config,
        )
        .unwrap();
        assert!(!curve.is_effectively_flat());
        assert!(class.reason.contains("piano") && class.reason.contains("bright"));
        assert!(class.preset_id.is_empty());
        let disabled = AppConfig {
            collect_metadata: false,
            ..config
        };
        agent.observe(&track, &disabled, &db);
        assert!(agent.hint.is_none() && agent.task.is_none());
    }

    #[tokio::test]
    async fn switching_during_lookup_cancels_the_old_provider() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let mut agent = Agent::default();
        let slow = Arc::new(Slow {
            started: Notify::new(),
            release: Notify::new(),
        });
        assert!(agent.musicbrainz.set(slow.clone()).is_ok());
        let config = AppConfig {
            enable_musicbrainz: true,
            ..Default::default()
        };
        agent.observe(&track("Live"), &config, &db);
        tokio::time::timeout(Duration::from_secs(3), slow.started.notified())
            .await
            .unwrap();
        let old = agent.task.as_ref().unwrap().abort_handle();
        agent.observe(&track("Studio"), &AppConfig::default(), &db);
        finish(&mut agent).await;
        assert!(old.is_finished());
        assert!(!agent.poll());
        assert!(
            db.get_cached_metadata("band::song::studio")
                .unwrap()
                .is_some()
        );
        for excluded in [
            TrackInfo {
                is_podcast: true,
                ..track("Podcast")
            },
            TrackInfo {
                is_advertisement: true,
                ..track("Ad")
            },
            TrackInfo::default(),
        ] {
            agent.observe(&excluded, &config, &db);
            assert!(agent.task.is_none());
        }
    }

    #[tokio::test]
    async fn pending_provider_does_not_block_and_old_result_is_discarded() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let mut agent = Agent::default();
        let slow = Arc::new(Slow {
            started: Notify::new(),
            release: Notify::new(),
        });
        assert!(agent.musicbrainz.set(slow.clone()).is_ok());
        let config = AppConfig {
            enable_musicbrainz: true,
            ..Default::default()
        };
        agent.observe(&track("Live"), &config, &db);
        tokio::time::timeout(Duration::from_secs(3), slow.started.notified())
            .await
            .unwrap();
        agent.observe(&track("Live"), &config, &db);
        assert!(!agent.poll());
        assert_eq!(
            db.get_cached_metadata("band::song::live")
                .unwrap()
                .unwrap()
                .provider_name,
            "MediaSession"
        );
        slow.release.notify_one();
        finish(&mut agent).await;
        // Switch before consuming the completed response.
        agent.observe(&track("Studio"), &AppConfig::default(), &db);
        finish(&mut agent).await;
        assert!(!agent.poll());
        agent.observe(&track("Live"), &config, &db);
        finish(&mut agent).await; // No second permit: only a cache hit can complete.
        assert!(agent.poll());
        assert_eq!(agent.hint.as_ref().unwrap().tags, ["rock"]);
        assert!(!agent.poll());
        assert!(agent.hint.is_some());
    }

    #[tokio::test]
    async fn offline_metadata_survives_reopen_and_wipe_fences_old_writers() {
        let path = std::env::temp_dir().join(format!(
            "autoeq-test-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut agent = Agent::default();
        let db = Arc::new(Database::open(&path).unwrap());
        let song = TrackInfo {
            artist: "Metallica".into(),
            title: "Master of Puppets".into(),
            ..Default::default()
        };
        let config = AppConfig::default();
        agent.observe(&song, &config, &db);
        finish(&mut agent).await;
        drop(db);
        let db = Arc::new(Database::open(&path).unwrap());
        let key = agent.key.clone().unwrap();
        let hint = db.get_cached_metadata(&key).unwrap().unwrap();
        assert_eq!(hint.subgenre.as_deref(), Some("Thrash Metal"));
        let old = agent.writes_disabled.clone();
        agent.wipe(&db).unwrap();
        save(db.clone(), old, key.clone(), hint).await;
        agent.observe(&song, &config, &db);
        assert!(agent.task.is_none());
        assert!(db.get_cached_metadata(&key).unwrap().is_none());
        drop(db);
        std::fs::remove_file(path).unwrap();
    }
}
