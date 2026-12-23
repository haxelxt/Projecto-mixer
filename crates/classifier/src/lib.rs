pub mod metadata_eq;
use autoeq_core::{
    ClassificationOrigin, ClassificationResult, OverrideScope, PlaybackStatus, TrackInfo,
    TrackMetadataHint, UserOverride,
};
use autoeq_metadata::{LocalKnowledgeBase, normalize_track};
use autoeq_presets::PresetLibrary;

const MIN_CONFIDENCE_THRESHOLD: f32 = 0.45;

/// Classify the recording first, then resolve genre and output preferences.
pub struct ClassifierEngine {
    kb: LocalKnowledgeBase,
}

impl ClassifierEngine {
    pub fn new() -> Self {
        Self {
            kb: LocalKnowledgeBase::new(),
        }
    }

    pub fn knowledge_base(&self) -> &LocalKnowledgeBase {
        &self.kb
    }

    /// Resolves the best matching preset according to the 8-level specification:
    /// 1. User track override
    /// 2. User album override
    /// 3. Specific song classification
    /// 4. User artist override
    /// 5. Subgenre
    /// 6. Genre
    /// 7. Local audio analysis (if provided)
    /// 8. Neutral fallback
    pub fn classify(
        &self,
        track: &TrackInfo,
        overrides: &[UserOverride],
        external_hint: Option<&TrackMetadataHint>,
        local_audio_hint: Option<&TrackMetadataHint>,
        presets: &PresetLibrary,
    ) -> ClassificationResult {
        let mut result = self.classify_inner(
            track,
            overrides,
            external_hint,
            local_audio_hint,
            presets,
            true,
        );
        apply_context_overrides(&mut result, track, overrides, presets, None, None);
        result
    }

    /// The curve generator handles version annotations and remote tags
    /// independently, so neither should displace the local musical context.
    pub fn local_context(
        &self,
        track: &TrackInfo,
        overrides: &[UserOverride],
        presets: &PresetLibrary,
    ) -> ClassificationResult {
        self.classify_inner(track, overrides, None, None, presets, false)
    }

    fn classify_inner(
        &self,
        track: &TrackInfo,
        overrides: &[UserOverride],
        external_hint: Option<&TrackMetadataHint>,
        local_audio_hint: Option<&TrackMetadataHint>,
        presets: &PresetLibrary,
        use_acoustic_preset: bool,
    ) -> ClassificationResult {
        if matches!(
            track.playback_status,
            PlaybackStatus::Closed | PlaybackStatus::Stopped
        ) || track.title.trim().is_empty()
        {
            return ClassificationResult::default();
        }

        if track.is_advertisement {
            return ClassificationResult {
                custom_curve: None,
                primary_genre: "Advertisement".to_string(),
                secondary_genres: Vec::new(),
                subgenre: None,
                confidence: 1.0,
                origin: ClassificationOrigin::SpecificSongRule,
                preset_id: "flat".to_string(),
                preset_name: "Flat".to_string(),
                reason: "Spotify advertisement detected; applying neutral curve.".to_string(),
                is_conservative_fallback: true,
            };
        }

        if track.is_podcast {
            return ClassificationResult {
                custom_curve: None,
                primary_genre: "Spoken Word".to_string(),
                secondary_genres: vec!["Podcast".to_string()],
                subgenre: Some("Podcast".to_string()),
                confidence: 0.92,
                origin: ClassificationOrigin::SpecificSongRule,
                preset_id: "vocal".to_string(),
                preset_name: preset_display_name(presets, "vocal"),
                reason: "Podcast / spoken content detected; prioritizing vocal intelligibility."
                    .to_string(),
                is_conservative_fallback: false,
            };
        }

        let norm = normalize_track(&track.artist, &track.title);
        let raw_track_key = track.canonical_key();
        let norm_track_key = format!(
            "{}::{}",
            norm.primary_artist.to_lowercase(),
            norm.clean_title.to_lowercase()
        );
        let album_key = track.album.trim().to_lowercase();
        let raw_artist_key = norm.raw_artist.to_lowercase();
        let norm_artist_key = norm.primary_artist.to_lowercase();

        // 1. User Track Override
        if let Some(ov) = find_override(
            overrides,
            OverrideScope::Track,
            &[&raw_track_key, &norm_track_key],
        ) {
            return personal(ov, presets);
        }

        // 2. User Album Override
        if !album_key.is_empty()
            && let Some(ov) = find_override(overrides, OverrideScope::Album, &[&album_key])
        {
            return personal(ov, presets);
        }

        // 3. Specific Song Classification (or explicit Acoustic tag)
        if let Some(rule) = self.kb.match_specific_song(&track.artist, &track.title) {
            return ClassificationResult {
                custom_curve: None,
                primary_genre: rule.primary_genre.clone(),
                secondary_genres: rule.secondary_genres.clone(),
                subgenre: rule.subgenre.clone(),
                confidence: rule.confidence,
                origin: ClassificationOrigin::SpecificSongRule,
                preset_id: rule.preset_id.clone(),
                preset_name: preset_display_name(presets, &rule.preset_id),
                reason: rule.reason.clone(),
                is_conservative_fallback: false,
            };
        }
        if use_acoustic_preset && norm.is_acoustic {
            return ClassificationResult {
                custom_curve: None,
                primary_genre: "Acoustic".to_string(),
                secondary_genres: if norm.is_live {
                    vec!["Live".to_string()]
                } else {
                    Vec::new()
                },
                subgenre: Some("Acoustic".to_string()),
                confidence: 0.85,
                origin: ClassificationOrigin::SpecificSongRule,
                preset_id: "acoustic".to_string(),
                preset_name: preset_display_name(presets, "acoustic"),
                reason: format!(
                    "Detected acoustic/unplugged version in title '{}'; selected Acoustic profile.",
                    track.title
                ),
                is_conservative_fallback: false,
            };
        }

        // 4. User Artist Override
        if let Some(ov) = find_override(
            overrides,
            OverrideScope::Artist,
            &[&raw_artist_key, &norm_artist_key],
        ) {
            return personal(ov, presets);
        }

        // 5 & 6. Subgenre / Genre from external metadata hint or local artist knowledge base
        if let Some(hint) = external_hint
            && hint.confidence >= MIN_CONFIDENCE_THRESHOLD
        {
            if let Some(sub) = &hint.subgenre
                && let Some(p) = presets.find_best_for_genre(sub)
            {
                return ClassificationResult {
                    custom_curve: None,
                    primary_genre: hint.primary_genre.clone().unwrap_or_else(|| sub.clone()),
                    secondary_genres: hint.secondary_genres.clone(),
                    subgenre: Some(sub.clone()),
                    confidence: hint.confidence,
                    origin: ClassificationOrigin::SubgenreRule,
                    preset_id: p.id.clone(),
                    preset_name: p.name.clone(),
                    reason: format!("Matched subgenre '{}' via {}.", sub, hint.provider_name),
                    is_conservative_fallback: false,
                };
            }
            for candidate in hint
                .primary_genre
                .iter()
                .chain(hint.tags.iter())
                .chain(hint.secondary_genres.iter())
            {
                if let Some(p) = presets.find_best_for_genre(candidate) {
                    return ClassificationResult {
                        custom_curve: None,
                        primary_genre: hint
                            .primary_genre
                            .clone()
                            .unwrap_or_else(|| candidate.clone()),
                        secondary_genres: hint.secondary_genres.clone(),
                        subgenre: hint.subgenre.clone(),
                        confidence: hint.confidence,
                        origin: ClassificationOrigin::GenreRule,
                        preset_id: p.id.clone(),
                        preset_name: p.name.clone(),
                        reason: format!(
                            "Matched genre '{}' via {}.",
                            candidate, hint.provider_name
                        ),
                        is_conservative_fallback: false,
                    };
                }
            }
        }

        if let Some(artist_rule) = self.kb.match_artist(&track.artist) {
            let origin = if artist_rule.subgenre.is_some() {
                ClassificationOrigin::SubgenreRule
            } else {
                ClassificationOrigin::GenreRule
            };
            return ClassificationResult {
                custom_curve: None,
                primary_genre: artist_rule.primary_genre.clone(),
                secondary_genres: artist_rule.secondary_genres.clone(),
                subgenre: artist_rule.subgenre.clone(),
                confidence: artist_rule.confidence,
                origin,
                preset_id: artist_rule.default_preset_id.clone(),
                preset_name: preset_display_name(presets, &artist_rule.default_preset_id),
                reason: format!(
                    "Matched artist '{}' ({}) from local knowledge base.",
                    norm.primary_artist,
                    artist_rule
                        .subgenre
                        .as_deref()
                        .unwrap_or(&artist_rule.primary_genre)
                ),
                is_conservative_fallback: false,
            };
        }

        // 7. Local Audio Analysis (when real-time spectral engine provides a hint)
        if let Some(audio_hint) = local_audio_hint
            && audio_hint.confidence >= MIN_CONFIDENCE_THRESHOLD
            && let Some(genre) = &audio_hint.primary_genre
            && let Some(p) = presets.find_best_for_genre(genre)
        {
            return ClassificationResult {
                custom_curve: None,
                primary_genre: genre.clone(),
                secondary_genres: audio_hint.secondary_genres.clone(),
                subgenre: audio_hint.subgenre.clone(),
                confidence: audio_hint.confidence,
                origin: ClassificationOrigin::LocalAudioAnalysis,
                preset_id: p.id.clone(),
                preset_name: p.name.clone(),
                reason: format!(
                    "Classified from local audio spectrum ({:.0}% confidence).",
                    audio_hint.confidence * 100.0
                ),
                is_conservative_fallback: false,
            };
        }

        // 8. Neutral Conservative Fallback
        ClassificationResult {
            custom_curve: None,
            primary_genre: "Unclassified".to_string(),
            secondary_genres: Vec::new(),
            subgenre: None,
            confidence: 0.20,
            origin: ClassificationOrigin::NeutralFallback,
            preset_id: "flat".to_string(),
            preset_name: "Flat".to_string(),
            reason: format!(
                "Insufficient confidence for '{} - {}'; using conservative neutral profile.",
                track.artist, track.title
            ),
            is_conservative_fallback: true,
        }
    }
}

impl Default for ClassifierEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// Run after metadata enrichment so the genre matches the one shown in the UI.
/// New device bindings use endpoint IDs. Older bindings stored the route label.
pub fn apply_context_overrides(
    class: &mut ClassificationResult,
    track: &TrackInfo,
    overrides: &[UserOverride],
    presets: &PresetLibrary,
    output_id: Option<&str>,
    route: Option<&str>,
) {
    if class.origin.is_override()
        || !track.has_usable_metadata()
        || track.is_podcast
        || matches!(
            track.playback_status,
            PlaybackStatus::Closed | PlaybackStatus::Stopped
        )
    {
        return;
    }
    let genre = class.primary_genre.trim().to_lowercase();
    let matched = (!class.is_conservative_fallback)
        .then(|| find_override(overrides, OverrideScope::Genre, &[&genre]))
        .flatten()
        .or_else(|| {
            output_id.and_then(|id| {
                find_override(overrides, OverrideScope::Device, &[&id.to_lowercase()])
            })
        })
        .or_else(|| {
            route.and_then(|name| {
                find_override(overrides, OverrideScope::Device, &[&name.to_lowercase()])
            })
        });
    if let Some(ov) = matched {
        let mut result = personal(ov, presets);
        result.primary_genre.clone_from(&class.primary_genre);
        *class = result;
    }
}

fn personal(ov: &UserOverride, presets: &PresetLibrary) -> ClassificationResult {
    let origin = match ov.scope {
        OverrideScope::Track => ClassificationOrigin::UserTrackOverride,
        OverrideScope::Album => ClassificationOrigin::UserAlbumOverride,
        OverrideScope::Artist => ClassificationOrigin::UserArtistOverride,
        OverrideScope::Genre => ClassificationOrigin::UserGenreOverride,
        OverrideScope::Device => ClassificationOrigin::UserDeviceOverride,
    };
    ClassificationResult {
        custom_curve: ov.custom_curve.clone(),
        primary_genre: "Personal".into(),
        confidence: 1.0,
        origin,
        preset_id: ov.preset_id.clone().unwrap_or_else(|| "custom".into()),
        preset_name: ov
            .preset_id
            .as_deref()
            .map(|id| preset_display_name(presets, id))
            .unwrap_or_else(|| format!("Custom ({})", ov.display_label)),
        reason: format!(
            "Applied your personal {} override for '{}'.",
            ov.scope.label().to_lowercase(),
            ov.display_label
        ),
        is_conservative_fallback: false,
        ..Default::default()
    }
}

fn find_override<'a>(
    overrides: &'a [UserOverride],
    scope: OverrideScope,
    keys: &[&str],
) -> Option<&'a UserOverride> {
    keys.iter().filter(|k| !k.is_empty()).find_map(|k| {
        overrides
            .iter()
            .find(|ov| ov.scope == scope && ov.match_key == *k)
    })
}

fn preset_display_name(presets: &PresetLibrary, id: &str) -> String {
    presets
        .get(id)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing_track(artist: &str, title: &str, album: &str) -> TrackInfo {
        TrackInfo {
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            playback_status: PlaybackStatus::Playing,
            ..Default::default()
        }
    }

    #[test]
    fn distinguishes_same_artist_different_songs() {
        let presets = PresetLibrary::load_with_builtins(None);
        let engine = ClassifierEngine::new();

        let puppets = engine.classify(
            &playing_track("Metallica", "Master of Puppets", "Master of Puppets"),
            &[],
            None,
            None,
            &presets,
        );
        assert_eq!(puppets.preset_id, "thrash_metal");

        let nothing = engine.classify(
            &playing_track("Metallica", "Nothing Else Matters", "Metallica"),
            &[],
            None,
            None,
            &presets,
        );
        assert_eq!(nothing.preset_id, "acoustic");
    }

    #[test]
    fn priority_respects_user_track_over_specific_song() {
        let presets = PresetLibrary::load_with_builtins(None);
        let engine = ClassifierEngine::new();
        let track = playing_track("Metallica", "Nothing Else Matters", "Metallica");
        let ov = UserOverride {
            scope: OverrideScope::Track,
            match_key: "metallica::nothing else matters".into(),
            display_label: "Metallica - Nothing Else Matters".into(),
            preset_id: Some("rock".into()),
            custom_curve: None,
            updated_at: "2026-12-22T00:00:00Z".into(),
        };

        let res = engine.classify(&track, &[ov], None, None, &presets);
        assert_eq!(res.origin, ClassificationOrigin::UserTrackOverride);
        assert_eq!(res.preset_id, "rock");
    }

    #[test]
    fn handles_reference_tracks() {
        let presets = PresetLibrary::load_with_builtins(None);
        let engine = ClassifierEngine::new();

        let daft = engine.classify(
            &playing_track("Daft Punk", "One More Time", "Discovery"),
            &[],
            None,
            None,
            &presets,
        );
        assert_eq!(daft.preset_id, "electronic");

        let adele = engine.classify(
            &playing_track("Adele", "Hello", "25"),
            &[],
            None,
            None,
            &presets,
        );
        assert_eq!(adele.preset_id, "vocal");

        let floyd = engine.classify(
            &playing_track("Pink Floyd", "Comfortably Numb", "The Wall"),
            &[],
            None,
            None,
            &presets,
        );
        assert_eq!(floyd.preset_id, "progressive_rock");
    }
}
