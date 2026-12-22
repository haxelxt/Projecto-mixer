#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedTrack {
    pub raw_artist: String,
    pub raw_title: String,
    pub primary_artist: String,
    pub clean_title: String,
    pub is_acoustic: bool,
    pub is_live: bool,
    pub is_remaster: bool,
}

pub fn normalize_track(artist: &str, title: &str) -> NormalizedTrack {
    let raw_artist = artist.trim().to_string();
    let raw_title = title.trim().to_string();

    let primary_artist = strip_collaborations(&raw_artist);
    let lower_title = raw_title.to_lowercase();

    let is_acoustic =
        contains_marker(&lower_title, "acoustic") || contains_marker(&lower_title, "unplugged");
    let is_live = contains_marker(&lower_title, "live");
    let is_remaster = contains_marker(&lower_title, "remaster")
        || contains_marker(&lower_title, "anniversary edition")
        || contains_marker(&lower_title, "deluxe");

    let clean_title = clean_title_tags(&raw_title);

    NormalizedTrack {
        raw_artist,
        raw_title,
        primary_artist,
        clean_title,
        is_acoustic,
        is_live,
        is_remaster,
    }
}

fn contains_marker(haystack: &str, needle: &str) -> bool {
    haystack.contains(needle)
}

fn strip_collaborations(artist: &str) -> String {
    let lower = artist.to_lowercase();
    for sep in [
        " feat. ", " feat ", " ft. ", " ft ", " & ", ", ", " x ", " with ",
    ] {
        if let Some(idx) = lower.find(sep)
            && idx > 0
        {
            return artist[..idx].trim().to_string();
        }
    }
    artist.trim().to_string()
}

fn clean_title_tags(title: &str) -> String {
    let mut s = title.trim().to_string();

    // Strip trailing " - Remastered ...", " - Live ...", " - Acoustic ..."
    for sep in [" - ", " – ", " — "] {
        if let Some(idx) = s.find(sep) {
            let suffix = s[idx + sep.len()..].to_lowercase();
            if suffix.contains("remaster")
                || suffix.contains("live")
                || suffix.contains("acoustic")
                || suffix.contains("radio edit")
                || suffix.contains("deluxe")
                || suffix.contains("version")
                || suffix.contains("mono")
                || suffix.contains("stereo")
            {
                s = s[..idx].trim().to_string();
            }
        }
    }

    // Remove parenthetical or bracketed edition/feat tags
    loop {
        let stripped = strip_trailing_paren_or_bracket(&s);
        if stripped == s {
            break;
        }
        s = stripped;
    }

    s.trim().to_string()
}

fn strip_trailing_paren_or_bracket(input: &str) -> String {
    let trimmed = input.trim();
    for (open, close) in [('(', ')'), ('[', ']')] {
        if trimmed.ends_with(close)
            && let Some(open_idx) = trimmed.rfind(open)
        {
            let inner = trimmed[open_idx + 1..trimmed.len() - 1].to_lowercase();
            if inner.contains("remaster")
                || inner.contains("feat")
                || inner.contains("ft.")
                || inner.contains("live")
                || inner.contains("acoustic")
                || inner.contains("deluxe")
                || inner.contains("edit")
                || inner.contains("mix")
                || inner.contains("version")
            {
                return trimmed[..open_idx].trim().to_string();
            }
        }
    }
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_remaster_and_collaborations() {
        let n = normalize_track(
            "Daft Punk feat. Pharrell Williams",
            "Get Lucky (Radio Edit) - 2013 Remaster",
        );
        assert_eq!(n.primary_artist, "Daft Punk");
        assert_eq!(n.clean_title, "Get Lucky");
        assert!(n.is_remaster);
        assert!(!n.is_acoustic);
    }

    #[test]
    fn detects_acoustic_and_live_markers() {
        let n = normalize_track("Nirvana", "About a Girl (MTV Unplugged Acoustic Live)");
        assert!(n.is_acoustic);
        assert!(n.is_live);
        assert_eq!(n.clean_title, "About a Girl");
    }
}
