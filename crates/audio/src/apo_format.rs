use autoeq_core::{EQ_BAND_COUNT, EQ_FREQUENCIES, EqCurve};
use autoeq_dsp::effective_gains_and_preamp;

pub const AUTOEQ_INCLUDE_FILENAME: &str = "autoeq.txt";

/// Formats an AutoEQ curve into valid Equalizer APO `Preamp` + `GraphicEQ` directives.
pub fn format_equalizer_apo_config(curve: &EqCurve) -> String {
    let (gains, preamp) = effective_gains_and_preamp(curve);
    let mut pairs = Vec::with_capacity(EQ_BAND_COUNT);
    for (idx, freq) in EQ_FREQUENCIES.iter().enumerate() {
        pairs.push(format!("{:.0} {:.2}", freq, gains[idx]));
    }

    format!(
        "# AutoEQ managed Equalizer APO include file\n\
         # Do not edit manually while AutoEQ is active.\n\
         Preamp: {preamp:.2} dB\n\
         GraphicEQ: {}\n",
        pairs.join("; ")
    )
}

/// Inserts `Include: autoeq.txt` into an existing Equalizer APO `config.txt` if not present.
pub fn ensure_include_line(existing_config: &str, include_target: &str) -> (String, bool) {
    let needle = include_target.to_lowercase();
    for line in existing_config.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('#') && trimmed.to_lowercase().contains(&needle) {
            return (existing_config.to_string(), false);
        }
    }

    let mut updated = existing_config.to_string();
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(&format!(
        "\n# Added by AutoEQ (original backed up as config.txt.autoeq.bak)\nInclude: {include_target}\n"
    ));
    (updated, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_graphic_eq_with_headroom() {
        let curve = EqCurve {
            bands_db: [3.0, 2.0, 0.0, -1.0, 0.0, 1.0, 2.0, 3.0, 1.0, 0.0],
            preamp_db: 0.0,
            intensity: 1.0,
            auto_headroom: true,
            clipping_protection: true,
            bypass: false,
            adaptive_level: false,
        };
        let txt = format_equalizer_apo_config(&curve);
        assert!(txt.contains("Preamp: -"));
        assert!(txt.contains("GraphicEQ: 31 3.00; 62 2.00;"));
        assert!(txt.contains("16000 0.00"));
    }

    #[test]
    fn ensure_include_is_idempotent() {
        let original = "Preamp: -2 dB\n";
        let (first, changed) = ensure_include_line(original, "autoeq.txt");
        assert!(changed);
        assert!(first.contains("Include: autoeq.txt"));

        let (second, changed2) = ensure_include_line(&first, "autoeq.txt");
        assert!(!changed2);
        assert_eq!(first, second);
    }
}
