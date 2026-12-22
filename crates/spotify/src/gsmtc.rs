use async_trait::async_trait;
use autoeq_core::{AutoEqError, MediaSource, PlaybackStatus, Result, TrackInfo};
use std::sync::Arc;
use tokio::sync::{Mutex, Notify};
use tokio::time::{Duration, timeout};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs, SessionsChangedEventArgs, TimelinePropertiesChangedEventArgs,
};
use windows::Storage::Streams::{DataReader, InputStreamOptions};

/// Event-driven Windows GSMTC media watcher targeting Spotify Desktop.
pub struct GsmtcMediaSource {
    notify: Arc<Notify>,
    state: Arc<Mutex<GsmtcState>>,
}

struct GsmtcState {
    manager: Option<GlobalSystemMediaTransportControlsSessionManager>,
    attached_session_id: String,
    hooks_installed: bool,
}

impl GsmtcMediaSource {
    pub fn new() -> Self {
        Self {
            notify: Arc::new(Notify::new()),
            state: Arc::new(Mutex::new(GsmtcState {
                manager: None,
                attached_session_id: String::new(),
                hooks_installed: false,
            })),
        }
    }

    async fn ensure_manager(&self) -> Result<GlobalSystemMediaTransportControlsSessionManager> {
        {
            let guard = self.state.lock().await;
            if let Some(mgr) = &guard.manager {
                return Ok(mgr.clone());
            }
        }

        let notify = Arc::clone(&self.notify);
        let mgr = tokio::task::spawn_blocking(move || {
            let op = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .map_err(|e| AutoEqError::MediaDetection(e.to_string()))?;
            let mgr = op
                .join()
                .map_err(|e| AutoEqError::MediaDetection(e.to_string()))?;
            Ok::<_, AutoEqError>(mgr)
        })
        .await
        .map_err(|e| AutoEqError::MediaDetection(e.to_string()))??;

        let mut guard = self.state.lock().await;
        if !guard.hooks_installed {
            let n1 = Arc::clone(&notify);
            let _ = mgr.SessionsChanged(&TypedEventHandler::new(
                move |_: windows::core::Ref<
                    '_,
                    GlobalSystemMediaTransportControlsSessionManager,
                >,
                      _: windows::core::Ref<'_, SessionsChangedEventArgs>| {
                    n1.notify_waiters();
                    Ok(())
                },
            ));

            let n2 = Arc::clone(&notify);
            let _ = mgr.CurrentSessionChanged(&TypedEventHandler::new(
                move |_: windows::core::Ref<
                    '_,
                    GlobalSystemMediaTransportControlsSessionManager,
                >,
                      _: windows::core::Ref<'_, CurrentSessionChangedEventArgs>| {
                    n2.notify_waiters();
                    Ok(())
                },
            ));
            guard.hooks_installed = true;
        }
        guard.manager = Some(mgr.clone());
        Ok(mgr)
    }
}

impl Default for GsmtcMediaSource {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl MediaSource for GsmtcMediaSource {
    fn name(&self) -> &str {
        "Windows GSMTC (Spotify Desktop)"
    }

    async fn current_track(&self) -> Result<TrackInfo> {
        let mgr = self.ensure_manager().await?;
        let notify = Arc::clone(&self.notify);
        let state = Arc::clone(&self.state);

        let (track, spotify_session_opt, source_id) = tokio::task::spawn_blocking(move || {
            let sessions = mgr
                .GetSessions()
                .map_err(|e| AutoEqError::MediaDetection(e.to_string()))?;
            let count = sessions.Size().unwrap_or(0) as usize;

            let mut spotify_session: Option<GlobalSystemMediaTransportControlsSession> = None;
            let mut matched_id = String::new();

            for idx in 0..count {
                if let Ok(sess) = sessions.GetAt(idx as u32) {
                    let app_id = sess
                        .SourceAppUserModelId()
                        .map(|h| h.to_string_lossy())
                        .unwrap_or_default();
                    if app_id.to_lowercase().contains("spotify") {
                        matched_id = app_id;
                        spotify_session = Some(sess);
                        break;
                    }
                }
            }

            let Some(session) = spotify_session else {
                return Ok::<_, AutoEqError>((
                    TrackInfo {
                        playback_status: PlaybackStatus::Closed,
                        detected_sessions_count: count,
                        ..Default::default()
                    },
                    None,
                    String::new(),
                ));
            };

            let playback_status = match session
                .GetPlaybackInfo()
                .and_then(|info| info.PlaybackStatus())
            {
                Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing) => {
                    PlaybackStatus::Playing
                }
                Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused) => {
                    PlaybackStatus::Paused
                }
                Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped) => {
                    PlaybackStatus::Stopped
                }
                Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed) => {
                    PlaybackStatus::Closed
                }
                _ => PlaybackStatus::Unknown,
            };

            let (position_secs, duration_secs) = match session.GetTimelineProperties() {
                Ok(tl) => {
                    let pos = tl
                        .Position()
                        .map(|ts| (ts.duration as f64) / 10_000_000.0)
                        .unwrap_or(0.0)
                        .max(0.0);
                    let end = tl
                        .EndTime()
                        .map(|ts| (ts.duration as f64) / 10_000_000.0)
                        .unwrap_or(0.0)
                        .max(0.0);
                    (pos, end)
                }
                Err(_) => (0.0, 0.0),
            };

            let props = session
                .TryGetMediaPropertiesAsync()
                .and_then(|op| op.join())
                .ok();

            let (title, artist, album, cover_art, genres_str) = if let Some(props) = props {
                let title = props
                    .Title()
                    .map(|h| h.to_string_lossy())
                    .unwrap_or_default();
                let artist = props
                    .Artist()
                    .map(|h| h.to_string_lossy())
                    .unwrap_or_default();
                let album = props
                    .AlbumTitle()
                    .map(|h| h.to_string_lossy())
                    .unwrap_or_default();
                let genres = props
                    .Genres()
                    .ok()
                    .and_then(|g| g.First().ok())
                    .map(|it| {
                        let mut acc = Vec::new();
                        while it.HasCurrent().unwrap_or(false) {
                            if let Ok(val) = it.Current() {
                                acc.push(val.to_string_lossy().to_lowercase());
                            }
                            if !it.MoveNext().unwrap_or(false) {
                                break;
                            }
                        }
                        acc.join(", ")
                    })
                    .unwrap_or_default();

                let cover_art = props.Thumbnail().ok().and_then(|thumb| {
                    let stream = thumb.OpenReadAsync().ok()?.join().ok()?;
                    let size = stream.Size().ok()? as usize;
                    if size == 0 || size > 8 * 1024 * 1024 {
                        return None;
                    }
                    let reader = DataReader::CreateDataReader(&stream).ok()?;
                    let _ = reader.SetInputStreamOptions(InputStreamOptions::ReadAhead);
                    let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()? as usize;
                    let mut buf = vec![0u8; loaded];
                    reader.ReadBytes(&mut buf).ok()?;
                    Some(buf)
                });

                (title, artist, album, cover_art, genres)
            } else {
                (
                    String::new(),
                    String::new(),
                    String::new(),
                    None,
                    String::new(),
                )
            };

            let title_lower = title.to_lowercase();
            let is_advertisement = (title_lower == "advertisement" || title_lower == "spotify")
                && artist.trim().is_empty()
                && duration_secs <= 60.0;
            let is_podcast = genres_str.contains("podcast")
                || (duration_secs > 900.0 && album.trim().is_empty() && !artist.trim().is_empty());

            Ok((
                TrackInfo {
                    title,
                    artist,
                    album,
                    cover_art,
                    playback_status,
                    position_secs,
                    duration_secs,
                    source_app_id: matched_id.clone(),
                    is_podcast,
                    is_advertisement,
                    session_genres: genres_str,
                    is_remote_connect: false,
                    detected_sessions_count: count,
                },
                Some(session),
                matched_id,
            ))
        })
        .await
        .map_err(|e| AutoEqError::MediaDetection(e.to_string()))??;

        if let Some(session) = spotify_session_opt {
            let mut guard = state.lock().await;
            if guard.attached_session_id != source_id {
                let n1 = Arc::clone(&notify);
                let _ = session.MediaPropertiesChanged(&TypedEventHandler::new(
                    move |_: windows::core::Ref<'_, GlobalSystemMediaTransportControlsSession>,
                          _: windows::core::Ref<'_, MediaPropertiesChangedEventArgs>| {
                        n1.notify_waiters();
                        Ok(())
                    },
                ));
                let n2 = Arc::clone(&notify);
                let _ = session.PlaybackInfoChanged(&TypedEventHandler::new(
                    move |_: windows::core::Ref<'_, GlobalSystemMediaTransportControlsSession>,
                          _: windows::core::Ref<'_, PlaybackInfoChangedEventArgs>| {
                        n2.notify_waiters();
                        Ok(())
                    },
                ));
                let n3 = Arc::clone(&notify);
                let _ = session.TimelinePropertiesChanged(&TypedEventHandler::new(
                    move |_: windows::core::Ref<'_, GlobalSystemMediaTransportControlsSession>,
                          _: windows::core::Ref<'_, TimelinePropertiesChangedEventArgs>| {
                        n3.notify_waiters();
                        Ok(())
                    },
                ));
                guard.attached_session_id = source_id;
            }
        }

        Ok(track)
    }

    async fn wait_for_change(&self, fallback_timeout: Duration) -> Result<()> {
        let _ = timeout(fallback_timeout, self.notify.notified()).await;
        Ok(())
    }
}
