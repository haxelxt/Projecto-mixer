use autoeq_core::{AutoEqError, EqCurve, Result, SpectrumSnapshot};
use autoeq_dsp::{DspMetrics, SpectralAnalyzer, TenBandEqProcessor};
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use std::f32::consts::PI;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestSignalKind {
    MultiBandMusicSim,
    PinkishNoise,
    LowMidHighSweep,
}

impl TestSignalKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::MultiBandMusicSim => "Multi-Band Music Simulation (60Hz + 1kHz + 6kHz)",
            Self::PinkishNoise => "Broadband Pink-like Noise",
            Self::LowMidHighSweep => "Log Frequency Sweep (30Hz -> 16kHz)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LocalFileDspReport {
    pub input_path: String,
    pub output_path: Option<String>,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub total_frames: usize,
    pub duration_secs: f32,
    pub metrics: DspMetrics,
    pub pre_spectrum: SpectrumSnapshot,
    pub post_spectrum: SpectrumSnapshot,
}

/// Generates a stereo 48 kHz 32-bit float WAV file for testing the DSP pipeline locally.
pub fn generate_test_wav(path: &Path, kind: TestSignalKind, duration_secs: f32) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let sample_rate = 48_000_u32;
    let total_frames = (sample_rate as f32 * duration_secs.clamp(0.5, 10.0)) as usize;
    let spec = WavSpec {
        channels: 2,
        sample_rate,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut writer =
        WavWriter::create(path, spec).map_err(|e| AutoEqError::AudioBackend(e.to_string()))?;

    let mut lcg: u64 = 0x1234_5678_9ABC_DEF0;
    let mut b0 = 0.0_f32;
    let mut b1 = 0.0_f32;
    let mut b2 = 0.0_f32;

    for i in 0..total_frames {
        let t = i as f32 / sample_rate as f32;
        let sample = match kind {
            TestSignalKind::MultiBandMusicSim => {
                0.28 * (2.0 * PI * 62.0 * t).sin()
                    + 0.22 * (2.0 * PI * 250.0 * t).sin()
                    + 0.20 * (2.0 * PI * 1000.0 * t).sin()
                    + 0.14 * (2.0 * PI * 4000.0 * t).sin()
                    + 0.10 * (2.0 * PI * 10000.0 * t).sin()
            }
            TestSignalKind::PinkishNoise => {
                lcg = lcg.wrapping_mul(6364136223846793005).wrapping_add(1);
                let white = ((lcg >> 33) as f32 / (u32::MAX >> 1) as f32) - 1.0;
                b0 = 0.997 * b0 + white * 0.029;
                b1 = 0.985 * b1 + white * 0.032;
                b2 = 0.950 * b2 + white * 0.048;
                (b0 + b1 + b2 + white * 0.08).clamp(-0.9, 0.9) * 0.5
            }
            TestSignalKind::LowMidHighSweep => {
                let dur = (total_frames as f32) / sample_rate as f32;
                let f0 = 30.0_f32;
                let f1 = 16000.0_f32;
                let k = (f1 / f0).ln() / dur;
                let phase = 2.0 * PI * f0 * ((k * t).exp() - 1.0) / k;
                0.45 * phase.sin()
            }
        };

        writer
            .write_sample(sample)
            .map_err(|e| AutoEqError::AudioBackend(e.to_string()))?;
        writer
            .write_sample(sample)
            .map_err(|e| AutoEqError::AudioBackend(e.to_string()))?;
    }

    writer
        .finalize()
        .map_err(|e| AutoEqError::AudioBackend(e.to_string()))?;
    Ok(())
}

/// Processes a local `.wav` file through the real 10-band biquad DSP engine + `rustfft` analyzer.
pub fn process_wav_with_curve(
    input_path: &Path,
    output_path: Option<&Path>,
    curve: &EqCurve,
) -> Result<LocalFileDspReport> {
    let mut reader =
        WavReader::open(input_path).map_err(|e| AutoEqError::AudioBackend(e.to_string()))?;
    let spec = reader.spec();
    if spec.channels == 0 || spec.channels > 2 {
        return Err(AutoEqError::AudioBackend(format!(
            "Unsupported channel count {} (expected mono or stereo)",
            spec.channels
        )));
    }

    let raw_mono_or_stereo: Vec<f32> = match (spec.sample_format, spec.bits_per_sample) {
        (SampleFormat::Float, _) => reader.samples::<f32>().map(|s| s.unwrap_or(0.0)).collect(),
        (SampleFormat::Int, 16) => reader
            .samples::<i16>()
            .map(|s| s.unwrap_or(0) as f32 / 32768.0)
            .collect(),
        (SampleFormat::Int, 24) => reader
            .samples::<i32>()
            .map(|s| s.unwrap_or(0) as f32 / 8_388_608.0)
            .collect(),
        (SampleFormat::Int, 32) => reader
            .samples::<i32>()
            .map(|s| s.unwrap_or(0) as f32 / 2_147_483_648.0)
            .collect(),
        _ => {
            return Err(AutoEqError::AudioBackend(format!(
                "Unsupported WAV format {:?} / {} bits",
                spec.sample_format, spec.bits_per_sample
            )));
        }
    };

    let mut stereo: Vec<f32> = if spec.channels == 1 {
        let mut out = Vec::with_capacity(raw_mono_or_stereo.len() * 2);
        for s in raw_mono_or_stereo {
            out.push(s);
            out.push(s);
        }
        out
    } else {
        raw_mono_or_stereo
    };

    let total_frames = stereo.len() / 2;
    let duration_secs = total_frames as f32 / spec.sample_rate.max(1) as f32;

    // Extract a mid-file mono window for pre-EQ FFT analysis
    let mut analyzer = SpectralAnalyzer::new();
    let window_start = (total_frames / 3).min(total_frames.saturating_sub(2048));
    let window_end = (window_start + 2048).min(total_frames);
    let pre_mono: Vec<f32> = (window_start..window_end)
        .map(|f| 0.5 * (stereo[f * 2] + stereo[f * 2 + 1]))
        .collect();
    let pre_spectrum = analyzer.analyze_mono(
        &pre_mono,
        spec.sample_rate as f32,
        "Local WAV File (Pre-EQ)",
    );

    let mut processor = TenBandEqProcessor::new(spec.sample_rate as f32);
    processor.update_curve(curve);
    let metrics = processor.process_stereo_interleaved(&mut stereo);

    let post_mono: Vec<f32> = (window_start..window_end)
        .map(|f| 0.5 * (stereo[f * 2] + stereo[f * 2 + 1]))
        .collect();
    let post_spectrum = analyzer.analyze_mono(
        &post_mono,
        spec.sample_rate as f32,
        "Local WAV File (Post-EQ)",
    );

    if let Some(out_path) = output_path {
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let out_spec = WavSpec {
            channels: 2,
            sample_rate: spec.sample_rate,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        };
        let mut writer = WavWriter::create(out_path, out_spec)
            .map_err(|e| AutoEqError::AudioBackend(e.to_string()))?;
        for s in &stereo {
            writer
                .write_sample(*s)
                .map_err(|e| AutoEqError::AudioBackend(e.to_string()))?;
        }
        writer
            .finalize()
            .map_err(|e| AutoEqError::AudioBackend(e.to_string()))?;
    }

    Ok(LocalFileDspReport {
        input_path: input_path.display().to_string(),
        output_path: output_path.map(|p| p.display().to_string()),
        sample_rate_hz: spec.sample_rate,
        channels: spec.channels,
        total_frames,
        duration_secs,
        metrics,
        pre_spectrum,
        post_spectrum,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn processes_generated_wav_without_clipping() {
        let dir = std::env::temp_dir().join("autoeq_dsp_wav_test");
        let _ = std::fs::create_dir_all(&dir);
        let in_wav = dir.join("test_in.wav");
        let out_wav = dir.join("test_out.wav");

        generate_test_wav(&in_wav, TestSignalKind::MultiBandMusicSim, 0.5).unwrap();
        let curve = EqCurve {
            bands_db: [3.0, 2.0, 0.0, -1.0, 0.0, 1.0, 2.0, 3.0, 1.5, 0.5],
            preamp_db: 0.0,
            intensity: 1.0,
            auto_headroom: true,
            clipping_protection: true,
            bypass: false,
            adaptive_level: false,
        };

        let report = process_wav_with_curve(&in_wav, Some(&out_wav), &curve).unwrap();
        assert_eq!(report.metrics.clipped_samples, 0);
        assert!(report.post_spectrum.available);
        assert!(!report.post_spectrum.is_demo_data);
        assert!(out_wav.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
