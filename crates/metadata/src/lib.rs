pub mod local_kb;
pub mod normalize;
pub mod remote;

pub use local_kb::{LocalKnowledgeBase, SongSpecificRule};
pub use normalize::{NormalizedTrack, normalize_track};
pub use remote::{LastFmProvider, MusicBrainzProvider};
