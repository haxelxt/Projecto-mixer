use super::*;
use autoeq_core::ClassificationOrigin;
use std::time::Instant;

pub(super) fn resolve_curve(class: &ClassificationResult, presets: &PresetLibrary) -> EqCurve {
    class
        .custom_curve
        .clone()
        .or_else(|| presets.get(&class.preset_id).map(|p| p.to_eq_curve(None)))
        .unwrap_or_default()
}

fn output_curve(mut curve: EqCurve, cfg: &AppConfig, status: PlaybackStatus) -> EqCurve {
    curve.intensity = cfg.intensity;
    curve.auto_headroom = cfg.auto_headroom;
    curve.clipping_protection = cfg.clipping_protection;
    curve.bypass = cfg.bypass_for(status);
    curve.adaptive_level = false;
    curve.clamped()
}

impl Worker {
    fn listening(&self) -> bool {
        self.config.global_enabled
            && self.config.metadata_eq.enabled
            && matches!(
                self.config.mode,
                OperatingMode::Auto | OperatingMode::Personal | OperatingMode::Adaptive
            )
            && self.track.playback_status == PlaybackStatus::Playing
            && self.track.has_usable_metadata()
            && !self.track.is_podcast
    }

    pub(super) async fn observe(&mut self, track: TrackInfo) {
        let changed = track.canonical_key() != self.track.canonical_key()
            || track.album != self.track.album
            || track.is_podcast != self.track.is_podcast
            || track.is_advertisement != self.track.is_advertisement;
        let status_changed = track.playback_status != self.track.playback_status;
        let genres_changed = track.session_genres != self.track.session_genres;
        self.track = track;
        if changed {
            self.profile = Default::default();
            self.edited = false;
            let _ = self.backend.take_analysis_windows();
        }
        self.agent.observe(&self.track, &self.config, &self.db);
        if changed || status_changed || genres_changed || self.agent.poll() {
            self.recalculate(changed || status_changed).await;
        } else {
            self.publish_track();
        }
    }

    pub(super) async fn tick(&mut self) {
        let windows = self.backend.take_analysis_windows();
        let ready = self.listening()
            && !self.edited
            && self.current.origin == ClassificationOrigin::NeutralFallback
            && self.profile.observe(&mut self.fft, windows);
        if self.agent.poll() || ready {
            self.recalculate(false).await;
        } else if let Some(session) = &mut self.adaptive {
            session
                .tick(
                    self.backend.as_ref(),
                    &self.config,
                    &mut self.active,
                    &self.events,
                )
                .await;
        }
        let (requests, failures) = autoeq_metadata::MusicBrainzProvider::counters();
        let status = format!(
            "{}\n{}\nMusicBrainz this session - {requests} requests / {failures} errors",
            self.agent.status(self.config.collect_metadata),
            self.agent.catalog_status()
        );
        if self.agent_status != status {
            self.agent_status = status.clone();
            let _ = self.events.send(Event::AgentStatus(status));
        }
    }

    fn classify(&self) -> (ClassificationResult, EqCurve) {
        let t = &self.track;
        let cfg = &self.config;
        let hint = self.agent.hint.as_ref();
        let mut class = if cfg.metadata_eq.enabled
            && !matches!(cfg.mode, OperatingMode::Manual | OperatingMode::Bypass)
        {
            self.classifier
                .local_context(t, &self.overrides, &self.presets)
        } else {
            self.classifier
                .classify(t, &self.overrides, hint, None, &self.presets)
        };
        let mut generated = autoeq_classifier::metadata_eq::calculate(t, &mut class, hint, cfg);
        autoeq_classifier::apply_context_overrides(
            &mut class,
            t,
            &self.overrides,
            &self.presets,
            self.route.output_id(),
            self.route.status.active_device_name.as_deref(),
        );
        if class.origin.is_override() {
            generated = None;
        }
        if self.listening()
            && generated.is_some()
            && class.origin == ClassificationOrigin::NeutralFallback
        {
            if let Some(c) = self.profile.curve(&mut class, cfg) {
                generated = Some(c);
            } else {
                class.reason =
                    "No matching tags. Waiting for audio from the selected source.".into();
            }
        }
        let curve = generated.unwrap_or_else(|| resolve_curve(&class, &self.presets));
        (class, curve)
    }

    pub(super) async fn recalculate(&mut self, reset: bool) {
        let (class, base) = self.classify();
        if (class != self.current || reset) && !self.track.title.is_empty() {
            let _ = self.events.send(Event::LogLine(format!(
                "Track: {} - {} -> {} ({:.0}% via {})",
                self.track.artist,
                self.track.title,
                class.preset_name,
                class.confidence * 100.0,
                class.origin.label()
            )));
        }
        self.current = class;
        let selected = if self.config.mode == OperatingMode::Manual || self.edited {
            self.manual.clone()
        } else {
            base
        };
        let next = output_curve(selected, &self.config, self.track.playback_status);
        if adaptive::eligible(&self.config, &self.track, self.current.origin, self.edited) {
            let now = Instant::now();
            let session = match &mut self.adaptive {
                Some(s) if !reset => {
                    s.retarget(next, now);
                    s
                }
                _ => self.adaptive.insert(adaptive::Session::new(&next, now)),
            };
            session
                .tick(
                    self.backend.as_ref(),
                    &self.config,
                    &mut self.active,
                    &self.events,
                )
                .await;
        } else {
            if self.adaptive.take().is_some() {
                let _ = self.events.send(Event::AdaptiveUpdated(None));
            }
            if self.active != next {
                self.active = next;
                self.apply().await;
            }
        }
        self.publish_track();
    }

    pub(super) async fn edit(&mut self, mut curve: EqCurve) {
        curve.bypass = false;
        curve.adaptive_level = false;
        self.manual = curve.clamped();
        self.edited = true;
        if self.adaptive.take().is_some() {
            let _ = self.events.send(Event::AdaptiveUpdated(None));
        }
        self.active = output_curve(
            self.manual.clone(),
            &self.config,
            self.track.playback_status,
        );
        self.apply().await;
        self.publish_track();
    }

    fn publish_track(&self) {
        let _ = self.events.send(Event::TrackUpdated {
            track: self.track.clone(),
            classification: self.current.clone(),
            applied_curve: self.active.clone(),
        });
    }
}
