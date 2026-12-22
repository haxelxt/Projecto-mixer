use crate::normalize::normalize_track;
use async_trait::async_trait;
use autoeq_core::{MetadataProvider, Result, TrackMetadataHint};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct SongSpecificRule {
    pub artist_key: String,
    pub title_key: String,
    pub preset_id: String,
    pub primary_genre: String,
    pub subgenre: Option<String>,
    pub secondary_genres: Vec<String>,
    pub reason: String,
    pub confidence: f32,
}

#[derive(Debug, Clone)]
pub struct ArtistRule {
    pub primary_genre: String,
    pub subgenre: Option<String>,
    pub secondary_genres: Vec<String>,
    pub default_preset_id: String,
    pub confidence: f32,
}

/// Curated offline knowledge base distinguishing songs even within the same artist.
pub struct LocalKnowledgeBase {
    song_rules: Vec<SongSpecificRule>,
    artist_rules: HashMap<String, ArtistRule>,
}

impl LocalKnowledgeBase {
    pub fn new() -> Self {
        let song_rules = vec![
            SongSpecificRule {
                artist_key: "metallica".into(),
                title_key: "master of puppets".into(),
                preset_id: "thrash_metal".into(),
                primary_genre: "Metal".into(),
                subgenre: Some("Thrash Metal".into()),
                secondary_genres: vec!["Heavy Metal".into()],
                reason: "Matched song-specific profile for Metallica - Master of Puppets (Thrash Metal: defined guitars, tight low-end).".into(),
                confidence: 0.96,
            },
            SongSpecificRule {
                artist_key: "metallica".into(),
                title_key: "nothing else matters".into(),
                preset_id: "acoustic".into(),
                primary_genre: "Rock".into(),
                subgenre: Some("Acoustic Rock".into()),
                secondary_genres: vec!["Acoustic".into(), "Rock Ballad".into()],
                reason: "Matched song-specific profile for Metallica - Nothing Else Matters (Acoustic Rock: natural timbre & string detail).".into(),
                confidence: 0.96,
            },
            SongSpecificRule {
                artist_key: "metallica".into(),
                title_key: "one".into(),
                preset_id: "thrash_metal".into(),
                primary_genre: "Metal".into(),
                subgenre: Some("Thrash Metal".into()),
                secondary_genres: vec!["Heavy Metal".into()],
                reason: "Matched song-specific profile for Metallica - One (Thrash Metal dynamics).".into(),
                confidence: 0.93,
            },
            SongSpecificRule {
                artist_key: "metallica".into(),
                title_key: "the unforgiven".into(),
                preset_id: "rock".into(),
                primary_genre: "Rock".into(),
                subgenre: Some("Hard Rock".into()),
                secondary_genres: vec!["Acoustic".into()],
                reason: "Matched song-specific profile for Metallica - The Unforgiven (balanced acoustic intro & heavy chorus).".into(),
                confidence: 0.91,
            },
            SongSpecificRule {
                artist_key: "daft punk".into(),
                title_key: "one more time".into(),
                preset_id: "electronic".into(),
                primary_genre: "Electronic".into(),
                subgenre: Some("House".into()),
                secondary_genres: vec!["French House".into(), "Dance".into()],
                reason: "Matched song-specific profile for Daft Punk - One More Time (Electronic / French House: warm low-end presence).".into(),
                confidence: 0.96,
            },
            SongSpecificRule {
                artist_key: "daft punk".into(),
                title_key: "within".into(),
                preset_id: "ambient".into(),
                primary_genre: "Electronic".into(),
                subgenre: Some("Ambient".into()),
                secondary_genres: vec!["Acoustic".into()],
                reason: "Matched song-specific profile for Daft Punk - Within (piano-driven ambient electronic).".into(),
                confidence: 0.90,
            },
            SongSpecificRule {
                artist_key: "adele".into(),
                title_key: "hello".into(),
                preset_id: "vocal".into(),
                primary_genre: "Vocal".into(),
                subgenre: Some("Vocal Pop".into()),
                secondary_genres: vec!["Pop".into(), "Soul".into()],
                reason: "Matched song-specific profile for Adele - Hello (Vocal: prioritized voice clarity & reduced boxiness).".into(),
                confidence: 0.96,
            },
            SongSpecificRule {
                artist_key: "adele".into(),
                title_key: "rolling in the deep".into(),
                preset_id: "soul".into(),
                primary_genre: "Soul".into(),
                subgenre: Some("Pop Soul".into()),
                secondary_genres: vec!["Pop".into()],
                reason: "Matched song-specific profile for Adele - Rolling in the Deep (Soul punch & vocal presence).".into(),
                confidence: 0.93,
            },
            SongSpecificRule {
                artist_key: "pink floyd".into(),
                title_key: "comfortably numb".into(),
                preset_id: "progressive_rock".into(),
                primary_genre: "Rock".into(),
                subgenre: Some("Progressive Rock".into()),
                secondary_genres: vec!["Classic Rock".into()],
                reason: "Matched song-specific profile for Pink Floyd - Comfortably Numb (Progressive Rock: orchestral & guitar solo detail).".into(),
                confidence: 0.96,
            },
            SongSpecificRule {
                artist_key: "pink floyd".into(),
                title_key: "wish you were here".into(),
                preset_id: "acoustic".into(),
                primary_genre: "Rock".into(),
                subgenre: Some("Acoustic Rock".into()),
                secondary_genres: vec!["Progressive Rock".into()],
                reason: "Matched song-specific profile for Pink Floyd - Wish You Were Here (12-string acoustic clarity).".into(),
                confidence: 0.94,
            },
            SongSpecificRule {
                artist_key: "led zeppelin".into(),
                title_key: "stairway to heaven".into(),
                preset_id: "classic_rock".into(),
                primary_genre: "Rock".into(),
                subgenre: Some("Classic Rock".into()),
                secondary_genres: vec!["Acoustic".into()],
                reason: "Matched song-specific profile for Led Zeppelin - Stairway to Heaven (Classic Rock).".into(),
                confidence: 0.92,
            },
            SongSpecificRule {
                artist_key: "queen".into(),
                title_key: "bohemian rhapsody".into(),
                preset_id: "classic_rock".into(),
                primary_genre: "Rock".into(),
                subgenre: Some("Progressive Rock".into()),
                secondary_genres: vec!["Classic Rock".into(), "Vocal".into()],
                reason: "Matched song-specific profile for Queen - Bohemian Rhapsody (Classic / Progressive Rock).".into(),
                confidence: 0.93,
            },
        ];

        let mut artist_rules = HashMap::new();
        let seed_artists = [
            ("metallica", "Metal", Some("Thrash Metal"), "metal"),
            ("slayer", "Metal", Some("Thrash Metal"), "thrash_metal"),
            ("megadeth", "Metal", Some("Thrash Metal"), "thrash_metal"),
            ("iron maiden", "Metal", Some("Heavy Metal"), "heavy_metal"),
            ("judas priest", "Metal", Some("Heavy Metal"), "heavy_metal"),
            ("mayhem", "Metal", Some("Black Metal"), "black_metal"),
            ("death", "Metal", Some("Death Metal"), "death_metal"),
            ("architects", "Metal", Some("Metalcore"), "metalcore"),
            (
                "pink floyd",
                "Rock",
                Some("Progressive Rock"),
                "progressive_rock",
            ),
            ("tool", "Rock", Some("Progressive Rock"), "progressive_rock"),
            (
                "dream theater",
                "Rock",
                Some("Progressive Rock"),
                "progressive_rock",
            ),
            ("led zeppelin", "Rock", Some("Classic Rock"), "classic_rock"),
            (
                "the rolling stones",
                "Rock",
                Some("Classic Rock"),
                "classic_rock",
            ),
            ("ac/dc", "Rock", Some("Hard Rock"), "hard_rock"),
            ("guns n' roses", "Rock", Some("Hard Rock"), "hard_rock"),
            (
                "foo fighters",
                "Rock",
                Some("Alternative Rock"),
                "alternative_rock",
            ),
            (
                "radiohead",
                "Rock",
                Some("Alternative Rock"),
                "alternative_rock",
            ),
            ("nirvana", "Rock", Some("Grunge"), "grunge"),
            ("pearl jam", "Rock", Some("Grunge"), "grunge"),
            ("green day", "Rock", Some("Punk"), "punk"),
            ("ramones", "Rock", Some("Punk"), "punk"),
            ("arctic monkeys", "Indie", Some("Indie Rock"), "indie"),
            ("tame impala", "Indie", Some("Psychedelic Pop"), "indie"),
            ("daft punk", "Electronic", Some("House"), "electronic"),
            ("deadmau5", "Electronic", Some("EDM"), "edm"),
            ("disclosure", "Electronic", Some("House"), "house"),
            ("charlotte de witte", "Electronic", Some("Techno"), "techno"),
            (
                "pendulum",
                "Electronic",
                Some("Drum and Bass"),
                "drum_and_bass",
            ),
            ("skrillex", "Electronic", Some("Dubstep"), "dubstep"),
            ("adele", "Pop", Some("Vocal"), "vocal"),
            ("taylor swift", "Pop", None, "pop"),
            ("kendrick lamar", "Hip Hop", Some("Rap"), "hip_hop"),
            ("eminem", "Hip Hop", Some("Rap"), "rap"),
            ("travis scott", "Hip Hop", Some("Trap"), "trap"),
            ("miles davis", "Jazz", None, "jazz"),
            ("john coltrane", "Jazz", None, "jazz"),
            ("b.b. king", "Blues", None, "blues"),
            ("james brown", "Funk", None, "funk"),
            ("aretha franklin", "Soul", None, "soul"),
            ("the weeknd", "R&B", None, "r_and_b"),
            ("ludovico einaudi", "Classical", None, "classical"),
            ("hans zimmer", "Orchestral", None, "orchestral"),
            ("brian eno", "Ambient", None, "ambient"),
            ("nujabes", "Lo-Fi", None, "lo_fi"),
            ("bob marley", "Reggae", None, "reggae"),
            ("johnny cash", "Country", None, "country"),
        ];

        for (artist, genre, subgenre, preset_id) in seed_artists {
            artist_rules.insert(
                artist.to_string(),
                ArtistRule {
                    primary_genre: genre.to_string(),
                    subgenre: subgenre.map(str::to_string),
                    secondary_genres: Vec::new(),
                    default_preset_id: preset_id.to_string(),
                    confidence: 0.82,
                },
            );
        }

        Self {
            song_rules,
            artist_rules,
        }
    }

    pub fn match_specific_song(&self, artist: &str, title: &str) -> Option<&SongSpecificRule> {
        let norm = normalize_track(artist, title);
        let artist_l = norm.primary_artist.to_lowercase();
        let clean_l = norm.clean_title.to_lowercase();
        let raw_l = norm.raw_title.to_lowercase();

        self.song_rules
            .iter()
            .find(|r| r.artist_key == artist_l && (r.title_key == clean_l || r.title_key == raw_l))
    }

    pub fn match_artist(&self, artist: &str) -> Option<&ArtistRule> {
        let norm = normalize_track(artist, "");
        self.artist_rules.get(&norm.primary_artist.to_lowercase())
    }

    pub fn all_known_artists(&self) -> Vec<(String, ArtistRule)> {
        let mut items: Vec<_> = self
            .artist_rules
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        items.sort_by(|a, b| a.0.cmp(&b.0));
        items
    }
}

impl Default for LocalKnowledgeBase {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl MetadataProvider for LocalKnowledgeBase {
    fn name(&self) -> &str {
        "LocalKnowledgeBase"
    }

    async fn lookup_track(
        &self,
        artist: &str,
        title: &str,
        _album: Option<&str>,
    ) -> Result<Option<TrackMetadataHint>> {
        if let Some(song) = self.match_specific_song(artist, title) {
            return Ok(Some(TrackMetadataHint {
                primary_genre: Some(song.primary_genre.clone()),
                subgenre: song.subgenre.clone(),
                secondary_genres: song.secondary_genres.clone(),
                tags: vec![song.preset_id.clone()],
                provider_name: self.name().to_string(),
                confidence: song.confidence,
            }));
        }

        if let Some(rule) = self.match_artist(artist) {
            return Ok(Some(TrackMetadataHint {
                primary_genre: Some(rule.primary_genre.clone()),
                subgenre: rule.subgenre.clone(),
                secondary_genres: rule.secondary_genres.clone(),
                tags: vec![rule.default_preset_id.clone()],
                provider_name: self.name().to_string(),
                confidence: rule.confidence,
            }));
        }

        Ok(None)
    }
}
