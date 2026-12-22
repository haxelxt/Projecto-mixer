//! Map descriptive metadata to broad, overlapping tonal contributions.
//! These are listening preferences, not measurements of the recording.
use autoeq_core::{
    AppConfig, ClassificationOrigin as Origin, ClassificationResult, EQ_FREQUENCIES, EqCurve,
    PlaybackStatus, TrackInfo, TrackMetadataHint,
};
use std::collections::BTreeMap;

// Target changes in dB for bass, body, presence and air. Multiple descriptors
// can contribute to one tag (e.g. "acoustic rock").
fn tone(word: &str) -> Option<[f32; 4]> {
    Some(match word {
        "metal" | "metalcore" | "thrash" | "hardcore" => [1.4, -1.6, 2.1, 0.6],
        "rock" | "punk" | "grunge" | "guitar" => [1.0, -0.6, 1.5, 0.7],
        "pop" | "indie" => [1.0, -0.3, 1.2, 1.1],
        "acoustic" | "unplugged" | "folk" | "country" | "piano" => [0.1, 0.8, 1.0, 1.2],
        "vocal" | "vocals" | "singer" | "ballad" | "spoken" => [-0.5, 0.2, 2.0, 0.5],
        "jazz" | "blues" | "soul" | "funk" | "rnb" => [0.8, 0.9, 0.6, 0.5],
        "classical" | "orchestral" | "symphonic" | "strings" => [0.4, 0.3, 0.3, 0.9],
        "electronic" | "electronica" | "techno" | "house" | "edm" | "dance" | "remix"
        | "trance" => [2.2, -0.9, 0.4, 1.4],
        "bass" | "dubstep" | "rap" | "hiphop" | "reggae" | "trap" => [2.5, -0.5, 1.0, 0.3],
        "ambient" | "chill" | "atmospheric" => [0.8, 0.5, -0.5, 1.4],
        "live" | "concert" => [0.2, -1.2, 1.1, 0.3],
        "bright" | "harsh" => [0.0, 0.3, -0.7, -1.5],
        "dark" | "mellow" | "lofi" => [0.1, 0.2, 0.6, 1.0],
        _ => return None,
    })
}

#[derive(Default)]
struct Evidence(BTreeMap<String, (f32, f32)>);

impl Evidence {
    fn add(&mut self, label: &str, weight: f32, confidence: f32, minimum: f32) {
        if !weight.is_finite()
            || !confidence.is_finite()
            || confidence < minimum
            || confidence <= 0.0
            || weight <= 0.0
        {
            return;
        }
        let normalized = label
            .to_lowercase()
            .replace(['-', '_'], " ")
            .replace("hip hop", "hiphop")
            .replace("lo fi", "lofi")
            .replace("r&b", "rnb");
        for word in normalized.split(|c: char| !c.is_alphanumeric()) {
            if tone(word).is_none() {
                continue;
            }
            let entry = self.0.entry(word.to_owned()).or_default();
            if weight * confidence > entry.0 * entry.1 {
                *entry = (weight, confidence.clamp(0.0, 1.0));
            }
        }
    }
}

/// Unknown catalog labels should not suppress other providers.
pub fn has_known_tag(hint: &TrackMetadataHint) -> bool {
    let mut evidence = Evidence::default();
    hint.tags.iter().any(|label| {
        evidence.add(label, 1.0, hint.confidence, 0.0);
        !evidence.0.is_empty()
    })
}

/// Return None for paths owned by the user or the legacy classifier.
/// In generated mode insufficient evidence deliberately yields flat EQ.
pub fn calculate(
    track: &TrackInfo,
    class: &mut ClassificationResult,
    hint: Option<&TrackMetadataHint>,
    config: &AppConfig,
) -> Option<EqCurve> {
    let opts = &config.metadata_eq;
    if !opts.enabled
        || !track.has_usable_metadata()
        || track.is_podcast
        || matches!(
            track.playback_status,
            PlaybackStatus::Closed | PlaybackStatus::Stopped
        )
        || matches!(
            class.origin,
            Origin::UserTrackOverride | Origin::UserAlbumOverride | Origin::UserArtistOverride
        )
        || matches!(
            config.mode,
            autoeq_core::OperatingMode::Manual | autoeq_core::OperatingMode::Bypass
        )
    {
        return None;
    }
    let mut evidence = Evidence::default();
    let min = opts.minimum_confidence.clamp(0.0, 1.0);
    let genre = opts.genre_weight.clamp(0.0, 2.0);
    let tags = opts.tag_weight.clamp(0.0, 2.0);
    let version = opts.version_weight.clamp(0.0, 2.0);
    evidence.add(&track.session_genres, genre, 0.85, min);
    let session_match = !evidence.0.is_empty();
    if !class.is_conservative_fallback {
        evidence.add(&class.primary_genre, genre, class.confidence, min);
        if let Some(sub) = &class.subgenre {
            evidence.add(sub, genre * 1.3, class.confidence, min);
        }
        for tag in &class.secondary_genres {
            evidence.add(tag, tags, class.confidence, min);
        }
    }
    if let Some(h) = hint {
        for label in h.primary_genre.iter().chain(&h.subgenre) {
            evidence.add(label, genre, h.confidence, min);
        }
        for tag in h.tags.iter().chain(&h.secondary_genres) {
            if Some(tag) != h.primary_genre.as_ref() && Some(tag) != h.subgenre.as_ref() {
                evidence.add(tag, tags, h.confidence, min);
            }
        }
    }
    // Only inspect edition annotations, never arbitrary words in song names.
    for title in [&track.title, &track.album] {
        for part in title
            .split(['(', '[', '–'])
            .flat_map(|s| s.split(" - "))
            .skip(1)
        {
            for word in part.split(|c: char| !c.is_alphanumeric()) {
                let w = word.to_lowercase();
                if matches!(
                    w.as_str(),
                    "live" | "acoustic" | "unplugged" | "remix" | "concert"
                ) {
                    evidence.add(&w, version * 1.8, 0.85, min);
                }
            }
        }
    }
    let mut curve = EqCurve {
        intensity: config.intensity,
        auto_headroom: config.auto_headroom,
        clipping_protection: config.clipping_protection,
        ..EqCurve::flat()
    };
    if evidence.0.is_empty() {
        *class = ClassificationResult {
            reason:
                "Metadata EQ: no recognized descriptors above the configured threshold. Flat EQ."
                    .into(),
            ..Default::default()
        };
        return Some(curve.clamped());
    }
    let mut axes = [0.0; 4];
    let mut total = 0.0;
    let mut confidence = 0.0;
    for (word, &(weight, score)) in &evidence.0 {
        let scale = if opts.scale_by_confidence { score } else { 1.0 };
        if let Some(target) = tone(word) {
            for (axis, value) in axes.iter_mut().zip(target) {
                *axis += value * weight * scale;
            }
        }
        confidence += weight * score;
        total += weight;
    }
    let limit = opts.gain_limit_db();
    // Bell widths are expressed in octaves, independent of the graphic EQ grid.
    for (gain, hz) in curve.bands_db.iter_mut().zip(EQ_FREQUENCIES) {
        for (i, (center, width, amount)) in [
            (63.0, 1.05, opts.bass),
            (315.0, 0.85, opts.warmth),
            (2400.0, 0.95, opts.presence),
            (11000.0, 0.8, opts.air),
        ]
        .into_iter()
        .enumerate()
        {
            if !amount.is_finite() {
                continue;
            }
            let distance = (hz / center).log2() / width;
            *gain += axes[i] / total * amount.clamp(0.0, 2.0) * (-0.5 * distance * distance).exp();
        }
        *gain = gain.clamp(-limit, limit);
    }
    let labels = evidence.0.keys().cloned().collect::<Vec<_>>().join(", ");
    if class.is_conservative_fallback {
        class.primary_genre = hint
            .and_then(|h| h.primary_genre.clone())
            .or_else(|| session_match.then(|| track.session_genres.clone()))
            .unwrap_or_else(|| "Unclassified".into());
    }
    class.origin = Origin::MetadataEq;
    class.is_conservative_fallback = false;
    class.confidence = confidence / total;
    class.preset_id.clear();
    class.preset_name = "Track EQ".into();
    class.reason = format!(
        "{} • {} • ±{limit:.1} dB limit",
        hint.map_or(
            if session_match {
                "Windows media session"
            } else {
                "Local"
            },
            |h| &h.provider_name
        ),
        labels
    );
    Some(curve.clamped())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::ClassifierEngine;
    use autoeq_presets::PresetLibrary;

    fn song(title: &str) -> TrackInfo {
        TrackInfo {
            title: title.into(),
            artist: "Unknown band".into(),
            playback_status: PlaybackStatus::Playing,
            ..Default::default()
        }
    }

    #[test]
    fn windows_genre_works_offline() {
        let mut track = song("Unknown");
        track.session_genres = "rock".into();
        let mut class = ClassificationResult::default();
        let curve = calculate(&track, &mut class, None, &AppConfig::default()).unwrap();
        assert!(!curve.is_effectively_flat());
        assert_eq!(class.primary_genre, "rock");
        assert_eq!(class.origin, Origin::MetadataEq);
    }

    fn metadata(tag: &str) -> TrackMetadataHint {
        TrackMetadataHint {
            primary_genre: Some("Rock".into()),
            subgenre: None,
            secondary_genres: vec![],
            tags: vec![tag.into()],
            provider_name: "Last.fm".into(),
            confidence: 0.7,
        }
    }

    fn curve(title: &str, tag: &str, config: &AppConfig) -> EqCurve {
        calculate(
            &song(title),
            &mut ClassificationResult::default(),
            Some(&metadata(tag)),
            config,
        )
        .unwrap()
    }

    #[test]
    fn same_genre_different_tags_change_the_shape_without_a_preset() {
        let config = AppConfig::default();
        let bright = curve("A", "bright", &config);
        let dark = curve("B", "dark", &config);
        assert!(bright.bands_db[8] < dark.bands_db[8]);
        assert_eq!(bright, curve("B", "bright", &config));
        let mut class = ClassificationResult::default();
        let mut hint = metadata("bright");
        hint.tags.extend(["Bright".into(), "BRIGHT".into()]);
        let duplicate = calculate(&song("A"), &mut class, Some(&hint), &config).unwrap();
        assert_eq!(duplicate, bright);
        assert_eq!(class.origin, Origin::MetadataEq);
        assert!(class.preset_id.is_empty() && class.reason.contains("bright"));
    }

    #[test]
    fn threshold_weights_scaling_and_cap_are_effective() {
        let mut config = AppConfig::default();
        config.metadata_eq.tag_weight = 0.0;
        let scaled = curve("A", "bright", &config);
        assert_eq!(scaled, curve("B", "dark", &config));
        config.metadata_eq.scale_by_confidence = false;
        let full = curve("A", "bright", &config);
        assert!((scaled.bands_db[6] - 0.7 * full.bands_db[6]).abs() < 0.0001);
        config.metadata_eq.max_gain_db = 0.3;
        let capped = curve("A", "bright", &config);
        assert!(capped.bands_db.iter().all(|v| v.abs() <= 0.3));
        assert_eq!(capped.bands_db[6], 0.3);
        config.metadata_eq.minimum_confidence = 0.9;
        assert!(curve("A", "bright", &config).is_effectively_flat());
    }

    #[test]
    fn local_song_rules_accept_version_and_provider_evidence() {
        let mut config = AppConfig::default();
        let engine = ClassifierEngine::new();
        let presets = PresetLibrary::load_with_builtins(None);
        let resolve = |title: &str, hint: Option<&TrackMetadataHint>, cfg: &AppConfig| {
            let track = TrackInfo {
                artist: "Metallica".into(),
                ..song(title)
            };
            let mut class = engine.local_context(&track, &[], &presets);
            assert_eq!(class.origin, Origin::SpecificSongRule);
            calculate(&track, &mut class, hint, cfg).unwrap()
        };
        let studio = resolve("Master of Puppets", None, &config);
        let live = resolve("Master of Puppets (Live)", None, &config);
        assert_ne!(studio, live);
        assert_ne!(
            studio,
            resolve("Master of Puppets", Some(&metadata("dark")), &config)
        );
        config.metadata_eq.version_weight = 0.0;
        assert_eq!(studio, resolve("Master of Puppets (Live)", None, &config));
    }

    #[test]
    fn explicit_choices_and_special_tracks_are_preserved() {
        let mut config = AppConfig::default();
        let mut class = ClassificationResult::default();
        for origin in [
            Origin::UserTrackOverride,
            Origin::UserArtistOverride,
            Origin::UserAlbumOverride,
        ] {
            class.origin = origin;
            assert!(calculate(&song("X"), &mut class, Some(&metadata("rock")), &config).is_none());
        }
        class = ClassificationResult::default();
        for track in [
            TrackInfo {
                is_podcast: true,
                ..song("X")
            },
            TrackInfo {
                is_advertisement: true,
                ..song("X")
            },
        ] {
            assert!(calculate(&track, &mut class, Some(&metadata("rock")), &config).is_none());
        }
        assert!(
            calculate(&song("Alive"), &mut class, None, &config)
                .unwrap()
                .is_effectively_flat()
        );
        config.metadata_eq.enabled = false;
        assert!(calculate(&song("X"), &mut class, Some(&metadata("rock")), &config).is_none());
    }
}
