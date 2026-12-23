use autoeq_core::{AutoEqError, EQ_BAND_COUNT, EqCurve, MAX_GAIN_DB, MIN_GAIN_DB, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// A 10-band musical preset stored as TOML or JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub genres: Vec<String>,
    /// Gains in dB for [31, 62, 125, 250, 500, 1k, 2k, 4k, 8k, 16k] Hz.
    pub bands_db: [f32; EQ_BAND_COUNT],
    pub preamp_db: f32,
    /// Recommended intensity in `0.0..=1.0`.
    pub recommended_intensity: f32,
    pub version: u32,
    #[serde(default)]
    pub is_builtin: bool,
}

impl Preset {
    pub fn export_to_file(&self, path: &Path) -> Result<()> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let content = if ext == "json" {
            self.to_json_string()?
        } else {
            self.to_toml_string()?
        };
        std::fs::write(path, content)?;
        Ok(())
    }

    pub fn to_eq_curve(&self, override_intensity: Option<f32>) -> EqCurve {
        EqCurve {
            bands_db: self.bands_db,
            preamp_db: self.preamp_db,
            intensity: override_intensity
                .unwrap_or(self.recommended_intensity)
                .clamp(0.0, 1.0),
            auto_headroom: true,
            clipping_protection: true,
            bypass: false,
            adaptive_level: false,
        }
        .clamped()
    }

    pub fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty() || self.name.trim().is_empty() {
            return Err(AutoEqError::InvalidPreset(
                "Preset id and name cannot be empty".to_string(),
            ));
        }
        for (idx, &g) in self.bands_db.iter().enumerate() {
            if !g.is_finite() || !(MIN_GAIN_DB..=MAX_GAIN_DB).contains(&g) {
                return Err(AutoEqError::InvalidPreset(format!(
                    "Band {idx} gain {g} dB out of range [{MIN_GAIN_DB}, {MAX_GAIN_DB}]"
                )));
            }
        }
        if !self.preamp_db.is_finite() || !(-18.0..=12.0).contains(&self.preamp_db) {
            return Err(AutoEqError::InvalidPreset(format!(
                "Preamp {} dB out of range [-18, 12]",
                self.preamp_db
            )));
        }
        Ok(())
    }

    pub fn to_toml_string(&self) -> Result<String> {
        toml::to_string_pretty(self).map_err(|e| AutoEqError::Serialization(e.to_string()))
    }

    pub fn to_json_string(&self) -> Result<String> {
        serde_json::to_string_pretty(self).map_err(|e| AutoEqError::Serialization(e.to_string()))
    }

    pub fn from_toml_str(raw: &str) -> Result<Self> {
        let p: Self = toml::from_str(raw).map_err(|e| AutoEqError::Serialization(e.to_string()))?;
        p.validate()?;
        Ok(p)
    }

    pub fn from_json_str(raw: &str) -> Result<Self> {
        let p: Self =
            serde_json::from_str(raw).map_err(|e| AutoEqError::Serialization(e.to_string()))?;
        p.validate()?;
        Ok(p)
    }
}

const BUILTIN_TOML_FILES: &[&str] = &[
    include_str!("../../../assets/presets/flat.toml"),
    include_str!("../../../assets/presets/rock.toml"),
    include_str!("../../../assets/presets/classic_rock.toml"),
    include_str!("../../../assets/presets/hard_rock.toml"),
    include_str!("../../../assets/presets/alternative_rock.toml"),
    include_str!("../../../assets/presets/progressive_rock.toml"),
    include_str!("../../../assets/presets/metal.toml"),
    include_str!("../../../assets/presets/heavy_metal.toml"),
    include_str!("../../../assets/presets/thrash_metal.toml"),
    include_str!("../../../assets/presets/black_metal.toml"),
    include_str!("../../../assets/presets/death_metal.toml"),
    include_str!("../../../assets/presets/metalcore.toml"),
    include_str!("../../../assets/presets/punk.toml"),
    include_str!("../../../assets/presets/grunge.toml"),
    include_str!("../../../assets/presets/pop.toml"),
    include_str!("../../../assets/presets/indie.toml"),
    include_str!("../../../assets/presets/hip_hop.toml"),
    include_str!("../../../assets/presets/rap.toml"),
    include_str!("../../../assets/presets/trap.toml"),
    include_str!("../../../assets/presets/electronic.toml"),
    include_str!("../../../assets/presets/edm.toml"),
    include_str!("../../../assets/presets/house.toml"),
    include_str!("../../../assets/presets/techno.toml"),
    include_str!("../../../assets/presets/drum_and_bass.toml"),
    include_str!("../../../assets/presets/dubstep.toml"),
    include_str!("../../../assets/presets/jazz.toml"),
    include_str!("../../../assets/presets/blues.toml"),
    include_str!("../../../assets/presets/funk.toml"),
    include_str!("../../../assets/presets/soul.toml"),
    include_str!("../../../assets/presets/r_and_b.toml"),
    include_str!("../../../assets/presets/classical.toml"),
    include_str!("../../../assets/presets/orchestral.toml"),
    include_str!("../../../assets/presets/acoustic.toml"),
    include_str!("../../../assets/presets/vocal.toml"),
    include_str!("../../../assets/presets/ambient.toml"),
    include_str!("../../../assets/presets/lo_fi.toml"),
    include_str!("../../../assets/presets/reggae.toml"),
    include_str!("../../../assets/presets/country.toml"),
];

#[derive(Debug, Clone)]
pub struct PresetLibrary {
    presets: BTreeMap<String, Preset>,
}

impl PresetLibrary {
    pub fn load_with_builtins(user_dir: Option<&Path>) -> Self {
        let mut presets = BTreeMap::new();
        for raw in BUILTIN_TOML_FILES {
            match Preset::from_toml_str(raw) {
                Ok(mut p) => {
                    p.is_builtin = true;
                    presets.insert(p.id.clone(), p);
                }
                Err(err) => {
                    tracing::error!(%err, "Failed to parse embedded built-in preset");
                }
            }
        }

        if let Some(dir) = user_dir
            && dir.exists()
            && let Ok(entries) = std::fs::read_dir(dir)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if let Ok(raw) = std::fs::read_to_string(&path) {
                    let parsed = match ext.as_str() {
                        "toml" => Preset::from_toml_str(&raw),
                        "json" => Preset::from_json_str(&raw),
                        _ => continue,
                    };
                    match parsed {
                        Ok(mut p) => {
                            p.is_builtin = false;
                            presets.insert(p.id.clone(), p);
                        }
                        Err(err) => {
                            tracing::warn!(path = %path.display(), %err, "Ignoring invalid user preset");
                        }
                    }
                }
            }
        }

        Self { presets }
    }

    pub fn get(&self, id: &str) -> Option<&Preset> {
        self.presets.get(id)
    }

    pub fn all(&self) -> Vec<&Preset> {
        self.presets.values().collect()
    }

    pub fn upsert_user_preset(
        &mut self,
        mut preset: Preset,
        user_dir: Option<&Path>,
    ) -> Result<()> {
        preset.validate()?;
        preset.is_builtin = false;
        if let Some(dir) = user_dir {
            std::fs::create_dir_all(dir)?;
            let safe_id: String = preset
                .id
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let path = dir.join(format!("{safe_id}.toml"));
            std::fs::write(path, preset.to_toml_string()?)?;
        }
        self.presets.insert(preset.id.clone(), preset);
        Ok(())
    }

    pub fn find_best_for_genre(&self, genre: &str) -> Option<&Preset> {
        let needle = genre.trim().to_lowercase();
        if needle.is_empty() {
            return None;
        }
        if let Some(exact_id) = self.presets.get(&needle.replace([' ', '-'], "_")) {
            return Some(exact_id);
        }
        self.presets.values().find(|p| {
            p.name.to_lowercase() == needle || p.genres.iter().any(|g| g.to_lowercase() == needle)
        })
    }

    pub fn import_from_file(&mut self, path: &Path, user_dir: Option<&Path>) -> Result<Preset> {
        let raw = std::fs::read_to_string(path)?;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let preset = if ext == "json" {
            Preset::from_json_str(&raw)?
        } else {
            Preset::from_toml_str(&raw)?
        };
        self.upsert_user_preset(preset.clone(), user_dir)?;
        Ok(preset)
    }

    pub fn export_to_file(&self, id: &str, path: &Path) -> Result<()> {
        let preset = self
            .get(id)
            .ok_or_else(|| AutoEqError::InvalidPreset(format!("Unknown preset '{id}'")))?;
        preset.export_to_file(path)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn loads_all_38_required_builtin_presets_within_conservative_bounds() {
        let lib = PresetLibrary::load_with_builtins(None);
        assert_eq!(lib.all().len(), 38);

        let required_ids = [
            "flat",
            "rock",
            "classic_rock",
            "hard_rock",
            "alternative_rock",
            "progressive_rock",
            "metal",
            "heavy_metal",
            "thrash_metal",
            "black_metal",
            "death_metal",
            "metalcore",
            "punk",
            "grunge",
            "pop",
            "indie",
            "hip_hop",
            "rap",
            "trap",
            "electronic",
            "edm",
            "house",
            "techno",
            "drum_and_bass",
            "dubstep",
            "jazz",
            "blues",
            "funk",
            "soul",
            "r_and_b",
            "classical",
            "orchestral",
            "acoustic",
            "vocal",
            "ambient",
            "lo_fi",
            "reggae",
            "country",
        ];
        for id in required_ids {
            let preset = lib.get(id).unwrap_or_else(|| panic!("Missing preset {id}"));
            assert!(preset.validate().is_ok());
            for g in preset.bands_db {
                assert!(
                    (-3.0..=3.0).contains(&g),
                    "Preset {id} band {g} exceeds conservative [-3, +3] dB"
                );
            }
        }
    }

    #[test]
    fn roundtrips_json_and_toml() {
        let lib = PresetLibrary::load_with_builtins(None);
        let metal = lib.get("metal").expect("metal preset");
        let toml_str = metal.to_toml_string().expect("to toml");
        let json_str = metal.to_json_string().expect("to json");
        assert_eq!(
            Preset::from_toml_str(&toml_str).expect("from toml").id,
            "metal"
        );
        assert_eq!(
            Preset::from_json_str(&json_str).expect("from json").id,
            "metal"
        );
    }
}
