use autoeq_core::{
    AdaptiveConfig, AdaptiveWindow, AppConfig, AudioBackend, ClassificationOrigin, EqCurve,
    OperatingMode, PlaybackStatus, TrackInfo,
};
use autoeq_dsp::{adaptive::AdaptiveEngine, features::FeatureAnalyzer, interpolate_curves};
use autoeq_ui::{RuntimeUiEvent, state::AdaptiveView};
use std::{
    sync::mpsc::Sender,
    time::{Duration, Instant},
};

const STALE: Duration = Duration::from_secs(1);

pub fn eligible(
    cfg: &AppConfig,
    track: &TrackInfo,
    origin: ClassificationOrigin,
    edited: bool,
) -> bool {
    cfg.mode == OperatingMode::Adaptive
        && cfg.global_enabled
        && !edited
        && track.playback_status == PlaybackStatus::Playing
        && track.has_usable_metadata()
        && !track.is_podcast
        && !origin.is_override()
}

pub struct Session {
    analyzer: FeatureAnalyzer,
    engine: AdaptiveEngine,
    base: EqCurve,
    from: EqCurve,
    goal: EqCurve,
    transition_start: Instant,
    started: Instant,
    last: Option<Instant>,
    rate: u32,
    centroid: Option<f32>,
    last_view: Option<AdaptiveView>,
}

impl Session {
    pub fn new(base: &EqCurve, now: Instant) -> Self {
        Self {
            analyzer: FeatureAnalyzer::default(),
            engine: AdaptiveEngine::default(),
            base: base.clone(),
            from: base.clone(),
            goal: base.clone(),
            transition_start: now,
            started: now,
            last: None,
            rate: 0,
            centroid: None,
            last_view: None,
        }
    }

    pub fn retarget(&mut self, goal: EqCurve, now: Instant) {
        if goal != self.goal {
            self.from = self.base.clone();
            self.goal = goal;
            self.transition_start = now;
        }
    }

    pub fn base(&self) -> &EqCurve {
        &self.base
    }

    fn update(
        &mut self,
        windows: Vec<AdaptiveWindow>,
        cfg: &AdaptiveConfig,
        now: Instant,
    ) -> AdaptiveView {
        for window in windows {
            let at = window.captured_at;
            if at < self.started
                || now.saturating_duration_since(at) > STALE
                || self.last.is_some_and(|last| at <= last)
            {
                continue;
            }
            if self.rate != window.rate
                || self
                    .last
                    .is_some_and(|last| at.duration_since(last) > STALE)
            {
                self.engine = AdaptiveEngine::default();
            }
            self.rate = window.rate;
            self.last = Some(at);
            let features = self.analyzer.analyze(&window);
            self.centroid = features.map(|f| f.centroid_hz);
            self.engine.observe(features, cfg);
        }
        if self
            .last
            .is_some_and(|at| now.saturating_duration_since(at) > STALE)
        {
            self.engine = AdaptiveEngine::default();
            self.last = None;
            self.centroid = None;
        }
        let progress = now.duration_since(self.transition_start).as_secs_f32() / 2.0;
        self.base = if progress >= 1.0 {
            self.goal.clone()
        } else {
            interpolate_curves(&self.from, &self.goal, progress)
        };
        let status = if self.last.is_none() {
            "Waiting for audio"
        } else if self.centroid.is_none() {
            "Silence"
        } else if !self.engine.ready() {
            "Learning track balance"
        } else if cfg.gain_limit_db() == 0.0 || cfg.strength <= 0.0 {
            "Base only"
        } else {
            "Live"
        };
        AdaptiveView {
            render_gain_db: None,
            applied: self.engine.compose(&self.base, cfg),
            base: self.base.clone(),
            status,
            centroid_hz: self.centroid,
        }
    }

    pub async fn tick(
        &mut self,
        backend: &dyn AudioBackend,
        cfg: &AppConfig,
        active: &mut EqCurve,
        events: &Sender<RuntimeUiEvent>,
    ) {
        self.goal.intensity = cfg.intensity;
        self.from.intensity = cfg.intensity;
        let mut view = self.update(
            backend.take_adaptive_windows(),
            &cfg.adaptive,
            Instant::now(),
        );
        // Even a flat or unchanged base must switch the backend's gain policy.
        view.applied.adaptive_level = true;
        let measured = backend.take_render_gain_db();
        if active.adaptive_level {
            view.render_gain_db = measured;
        }
        if *active != view.applied {
            if let Err(err) = backend.transition_curve(&view.applied).await {
                tracing::warn!(%err, "Adaptive curve update failed");
                return;
            }
            *active = view.applied.clone();
        }
        if self.last_view.as_ref() != Some(&view) {
            self.last_view = Some(view.clone());
            let _ = events.send(RuntimeUiEvent::AdaptiveUpdated(Some(view)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_and_user_choices_gate_adaptation() {
        let mut cfg = AppConfig {
            mode: OperatingMode::Adaptive,
            ..Default::default()
        };
        let mut track = TrackInfo {
            title: "Test".into(),
            playback_status: PlaybackStatus::Playing,
            ..Default::default()
        };
        let origin = ClassificationOrigin::LocalAudioAnalysis;
        assert!(eligible(&cfg, &track, origin, false));
        assert!(!eligible(&cfg, &track, origin, true));
        for saved in [
            ClassificationOrigin::UserTrackOverride,
            ClassificationOrigin::UserAlbumOverride,
            ClassificationOrigin::UserArtistOverride,
            ClassificationOrigin::UserGenreOverride,
            ClassificationOrigin::UserDeviceOverride,
        ] {
            assert!(!eligible(&cfg, &track, saved, false));
        }
        track.is_podcast = true;
        assert!(!eligible(&cfg, &track, origin, false));
        track.is_podcast = false;
        track.is_advertisement = true;
        assert!(!eligible(&cfg, &track, origin, false));
        track.is_advertisement = false;
        track.playback_status = PlaybackStatus::Paused;
        assert!(!eligible(&cfg, &track, origin, false));
        track.playback_status = PlaybackStatus::Playing;
        cfg.global_enabled = false;
        assert!(!eligible(&cfg, &track, origin, false));
        cfg.global_enabled = true;
        for mode in [
            OperatingMode::Auto,
            OperatingMode::Personal,
            OperatingMode::Manual,
            OperatingMode::Bypass,
        ] {
            cfg.mode = mode;
            assert!(!eligible(&cfg, &track, origin, false));
        }
    }

    #[test]
    fn late_metadata_blends_and_stale_audio_never_carries_over() {
        let start = Instant::now();
        let mut session = Session::new(&EqCurve::flat(), start);
        let cfg = AdaptiveConfig::default();
        let target = EqCurve {
            bands_db: [4.0; 10],
            ..Default::default()
        };
        session.retarget(target.clone(), start);
        let mid = session.update(vec![], &cfg, start + Duration::from_secs(1));
        assert_eq!(mid.applied.bands_db, [2.0; 10]);
        let tone = |captured_at| AdaptiveWindow {
            captured_at,
            rate: 48000,
            samples: std::array::from_fn(|i| (i as f32 * 0.1).sin() * 0.5),
        };
        let mut now = start + Duration::from_secs(2);
        let view = session.update(vec![tone(start)], &cfg, now);
        assert_eq!(view.applied, target);
        assert!(view.centroid_hz.is_none());
        for _ in 0..12 {
            session.update(vec![tone(now)], &cfg, now);
            now += Duration::from_millis(250);
        }
        assert!(session.engine.ready());
        let expired = session.update(vec![], &cfg, now + STALE);
        assert_eq!(expired.applied, target);
        assert!(!session.engine.ready());
        let mut next = Session::new(&EqCurve::flat(), now);
        let view = next.update(vec![tone(now - Duration::from_millis(50))], &cfg, now);
        assert!(view.centroid_hz.is_none());
        assert_eq!(view.applied, EqCurve::flat());
    }
}
