//! Offline 6-channel audio DSP processor matching the embedded YouTube browser EQ:
//! Bass Boost, Clarity (6kHz) + Air, Dynamic Boost compressor + makeup, Stereo Motion LFO pan,
//! Surround Sound mid/side widening, and Ambience room delay.

use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::DownloadError;

const SAMPLE_RATE: f64 = 48_000.0;
const CHUNK_FRAMES: usize = 4096;
const AMBIENCE_DELAY_SAMPLES: usize = 2640; // 55 ms at 48 kHz (Echo).
const AMBIENCE_FEEDBACK: f64 = 0.28;

const fn default_true() -> bool {
    true
}

const fn default_clarity() -> u8 {
    100
}

const fn default_ambience() -> u8 {
    0
}

const fn default_surround() -> u8 {
    10
}

const fn default_stereo() -> u8 {
    100
}

const fn default_dynamic() -> u8 {
    100
}

const fn default_bass() -> u8 {
    0
}

/// Persisted 6-channel DSP rack state (0..=100 per slider).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DspSettings {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_clarity")]
    pub clarity: u8,
    #[serde(default = "default_ambience")]
    pub ambience: u8,
    #[serde(default = "default_surround")]
    pub surround: u8,
    #[serde(default = "default_stereo")]
    pub stereo: u8,
    #[serde(default = "default_dynamic")]
    pub dynamic: u8,
    #[serde(default = "default_bass")]
    pub bass: u8,
}

impl Default for DspSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            clarity: default_clarity(),
            ambience: default_ambience(),
            surround: default_surround(),
            stereo: default_stereo(),
            dynamic: default_dynamic(),
            bass: default_bass(),
        }
    }
}

impl DspSettings {
    pub fn clamped(self) -> Self {
        Self {
            enabled: self.enabled,
            clarity: self.clarity.min(100),
            ambience: self.ambience.min(100),
            surround: self.surround.min(100),
            stereo: self.stereo.min(100),
            dynamic: self.dynamic.min(100),
            bass: self.bass.min(100),
        }
    }

    pub fn is_active(&self) -> bool {
        self.enabled
            && (self.clarity > 0
                || self.ambience > 0
                || self.surround > 0
                || self.stereo > 0
                || self.dynamic > 0
                || self.bass > 0)
    }

    pub fn summary(&self) -> String {
        let clamped = self.clamped();
        let mut parts = Vec::new();
        if clamped.clarity > 0 {
            parts.push(format!("Clarity {}%", clamped.clarity));
        }
        if clamped.ambience > 0 {
            parts.push(format!("Ambience {}%", clamped.ambience));
        }
        if clamped.surround > 0 {
            parts.push(format!("Surround {}%", clamped.surround));
        }
        if clamped.stereo > 0 {
            parts.push(format!("Stereo {}%", clamped.stereo));
        }
        if clamped.dynamic > 0 {
            parts.push(format!("Dynamic {}%", clamped.dynamic));
        }
        if clamped.bass > 0 {
            parts.push(format!("Bass {}%", clamped.bass));
        }
        if parts.is_empty() { "0% (Gốc)".to_owned() } else { parts.join(" · ") }
    }
}

#[derive(Clone, Copy)]
struct BiquadCoeff {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl BiquadCoeff {
    fn low_shelf(sample_rate: f64, frequency: f64, gain_db: f64) -> Self {
        let amp = 10.0_f64.powf(gain_db / 40.0);
        let omega = TAU * frequency / sample_rate;
        let sin_w = omega.sin();
        let cos_w = omega.cos();
        let sqrt_amp = amp.sqrt();
        let alpha = sin_w / 2.0 * 2.0_f64.sqrt();

        let a0 = (amp + 1.0) + (amp - 1.0) * cos_w + 2.0 * sqrt_amp * alpha;
        let b0 = amp * ((amp + 1.0) - (amp - 1.0) * cos_w + 2.0 * sqrt_amp * alpha);
        let b1 = 2.0 * amp * ((amp - 1.0) - (amp + 1.0) * cos_w);
        let b2 = amp * ((amp + 1.0) - (amp - 1.0) * cos_w - 2.0 * sqrt_amp * alpha);
        let a1 = -2.0 * ((amp - 1.0) + (amp + 1.0) * cos_w);
        let a2 = (amp + 1.0) + (amp - 1.0) * cos_w - 2.0 * sqrt_amp * alpha;
        Self::normalize(b0, b1, b2, a0, a1, a2)
    }

    fn high_shelf(sample_rate: f64, frequency: f64, gain_db: f64) -> Self {
        let amp = 10.0_f64.powf(gain_db / 40.0);
        let omega = TAU * frequency / sample_rate;
        let sin_w = omega.sin();
        let cos_w = omega.cos();
        let sqrt_amp = amp.sqrt();
        let alpha = sin_w / 2.0 * 2.0_f64.sqrt();

        let a0 = (amp + 1.0) - (amp - 1.0) * cos_w + 2.0 * sqrt_amp * alpha;
        let b0 = amp * ((amp + 1.0) + (amp - 1.0) * cos_w + 2.0 * sqrt_amp * alpha);
        let b1 = -2.0 * amp * ((amp - 1.0) + (amp + 1.0) * cos_w);
        let b2 = amp * ((amp + 1.0) + (amp - 1.0) * cos_w - 2.0 * sqrt_amp * alpha);
        let a1 = 2.0 * ((amp - 1.0) - (amp + 1.0) * cos_w);
        let a2 = (amp + 1.0) - (amp - 1.0) * cos_w - 2.0 * sqrt_amp * alpha;
        Self::normalize(b0, b1, b2, a0, a1, a2)
    }

    fn peaking(sample_rate: f64, frequency: f64, q_factor: f64, gain_db: f64) -> Self {
        let amp = 10.0_f64.powf(gain_db / 40.0);
        let omega = TAU * frequency / sample_rate;
        let sin_w = omega.sin();
        let cos_w = omega.cos();
        let alpha = sin_w / (2.0 * q_factor);

        let a0 = 1.0 + alpha / amp;
        let b0 = 1.0 + alpha * amp;
        let b1 = -2.0 * cos_w;
        let b2 = 1.0 - alpha * amp;
        let a1 = -2.0 * cos_w;
        let a2 = 1.0 - alpha / amp;
        Self::normalize(b0, b1, b2, a0, a1, a2)
    }

    fn low_pass(sample_rate: f64, frequency: f64, q_factor: f64) -> Self {
        let omega = TAU * frequency / sample_rate;
        let sin_w = omega.sin();
        let cos_w = omega.cos();
        let alpha = sin_w / (2.0 * q_factor);

        let a0 = 1.0 + alpha;
        let b0 = (1.0 - cos_w) * 0.5;
        let b1 = 1.0 - cos_w;
        let b2 = (1.0 - cos_w) * 0.5;
        let a1 = -2.0 * cos_w;
        let a2 = 1.0 - alpha;
        Self::normalize(b0, b1, b2, a0, a1, a2)
    }

    fn normalize(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        Self { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }
}

#[derive(Default)]
struct BiquadState {
    prev_in_1: f64,
    prev_in_2: f64,
    prev_out_1: f64,
    prev_out_2: f64,
}

impl BiquadState {
    fn step(&mut self, coeff: BiquadCoeff, input: f64) -> f64 {
        let output = coeff.b0 * input + coeff.b1 * self.prev_in_1 + coeff.b2 * self.prev_in_2
            - coeff.a1 * self.prev_out_1
            - coeff.a2 * self.prev_out_2;
        self.prev_in_2 = self.prev_in_1;
        self.prev_in_1 = input;
        self.prev_out_2 = self.prev_out_1;
        self.prev_out_1 = output;
        output
    }
}

struct StereoBiquad {
    coeff: BiquadCoeff,
    left: BiquadState,
    right: BiquadState,
}

impl StereoBiquad {
    fn new(coeff: BiquadCoeff) -> Self {
        Self { coeff, left: BiquadState::default(), right: BiquadState::default() }
    }

    fn process(&mut self, left_in: f64, right_in: f64) -> (f64, f64) {
        (self.left.step(self.coeff, left_in), self.right.step(self.coeff, right_in))
    }
}

struct DynamicCompressor {
    threshold_db: f64,
    ratio: f64,
    knee_db: f64,
    attack_coeff: f64,
    release_coeff: f64,
    makeup_gain: f64,
    envelope: f64,
}

impl DynamicCompressor {
    fn new(dynamic_norm: f64) -> Self {
        Self {
            threshold_db: -8.0 - dynamic_norm * 16.0,
            ratio: 1.0 + dynamic_norm * 2.8,
            knee_db: 18.0,
            attack_coeff: (-1.0 / (0.006 * SAMPLE_RATE)).exp(),
            release_coeff: (-1.0 / (0.180 * SAMPLE_RATE)).exp(),
            makeup_gain: 1.0 + dynamic_norm * 0.32,
            envelope: 0.0,
        }
    }

    fn process(&mut self, left_in: f64, right_in: f64) -> (f64, f64) {
        let peak = left_in.abs().max(right_in.abs());
        let smooth = if peak > self.envelope { self.attack_coeff } else { self.release_coeff };
        self.envelope = smooth * self.envelope + (1.0 - smooth) * peak;

        let level_db = if self.envelope > 1.0e-7 { 20.0 * self.envelope.log10() } else { -140.0 };
        let half_knee = self.knee_db * 0.5;
        let over_db = level_db - self.threshold_db;
        let slope = 1.0 - 1.0 / self.ratio;
        let gain_reduction_db = if over_db <= -half_knee {
            0.0
        } else if over_db < half_knee {
            let delta = over_db + half_knee;
            slope * (delta * delta) / (2.0 * self.knee_db)
        } else {
            slope * over_db
        };
        let total_gain = 10.0_f64.powf(-gain_reduction_db / 20.0) * self.makeup_gain;
        (left_in * total_gain, right_in * total_gain)
    }
}

struct DspProcessor {
    apply_bass: bool,
    apply_clarity: bool,
    apply_dynamic: bool,
    apply_stereo: bool,
    apply_surround: bool,
    apply_ambience: bool,
    bass_filter: StereoBiquad,
    clarity_filter: StereoBiquad,
    air_filter: StereoBiquad,
    compressor: DynamicCompressor,
    lfo_depth: f64,
    lfo_phase: f64,
    lfo_step: f64,
    side_gain: f64,
    wet_gain: f64,
    room_filter: StereoBiquad,
    delay_left: Vec<f64>,
    delay_right: Vec<f64>,
    delay_index: usize,
}

impl DspProcessor {
    fn new(settings: DspSettings) -> Self {
        let clamped = settings.clamped();
        let clarity_norm = f64::from(clamped.clarity) / 100.0;
        let ambience_norm = f64::from(clamped.ambience) / 100.0;
        let surround_norm = f64::from(clamped.surround) / 100.0;
        let stereo_norm = f64::from(clamped.stereo) / 100.0;
        let dynamic_norm = f64::from(clamped.dynamic) / 100.0;
        let bass_norm = f64::from(clamped.bass) / 100.0;

        Self {
            apply_bass: clamped.bass > 0,
            apply_clarity: clamped.clarity > 0,
            apply_dynamic: clamped.dynamic > 0,
            apply_stereo: clamped.stereo > 0,
            apply_surround: clamped.surround > 0,
            apply_ambience: clamped.ambience > 0,
            bass_filter: StereoBiquad::new(BiquadCoeff::low_shelf(SAMPLE_RATE, 80.0, bass_norm * 11.0)),
            clarity_filter: StereoBiquad::new(BiquadCoeff::peaking(SAMPLE_RATE, 6000.0, 1.05, clarity_norm * 7.5)),
            air_filter: StereoBiquad::new(BiquadCoeff::high_shelf(SAMPLE_RATE, 11500.0, clarity_norm * 3.0)),
            compressor: DynamicCompressor::new(dynamic_norm),
            lfo_depth: stereo_norm * 0.92,
            lfo_phase: 0.0,
            lfo_step: TAU * 0.35 / SAMPLE_RATE,
            side_gain: surround_norm * 0.85,
            wet_gain: ambience_norm * 0.34,
            room_filter: StereoBiquad::new(BiquadCoeff::low_pass(SAMPLE_RATE, 3600.0, PI.recip() * 2.2)),
            delay_left: vec![0.0; AMBIENCE_DELAY_SAMPLES],
            delay_right: vec![0.0; AMBIENCE_DELAY_SAMPLES],
            delay_index: 0,
        }
    }

    fn process_frame(&mut self, mut left: f64, mut right: f64) -> (f64, f64) {
        if self.apply_bass {
            (left, right) = self.bass_filter.process(left, right);
        }
        if self.apply_clarity {
            (left, right) = self.clarity_filter.process(left, right);
            (left, right) = self.air_filter.process(left, right);
        }
        if self.apply_dynamic {
            (left, right) = self.compressor.process(left, right);
        }
        if self.apply_stereo {
            let pan = self.lfo_phase.sin() * self.lfo_depth;
            self.lfo_phase = (self.lfo_phase + self.lfo_step) % TAU;
            if pan <= 0.0 {
                let angle = (pan + 1.0) * FRAC_PI_2;
                let next_left = left + right * angle.cos();
                let next_right = right * angle.sin();
                left = next_left;
                right = next_right;
            } else {
                let angle = pan * FRAC_PI_2;
                let next_left = left * angle.cos();
                let next_right = right + left * angle.sin();
                left = next_left;
                right = next_right;
            }
        }
        if self.apply_surround {
            let side = 0.5 * (left - right);
            left += side * self.side_gain;
            right -= side * self.side_gain;
        }
        if self.apply_ambience {
            let delayed_left = self.delay_left[self.delay_index];
            let delayed_right = self.delay_right[self.delay_index];
            let (wet_left, wet_right) = self.room_filter.process(delayed_left, delayed_right);
            self.delay_left[self.delay_index] = left + wet_left * AMBIENCE_FEEDBACK;
            self.delay_right[self.delay_index] = right + wet_right * AMBIENCE_FEEDBACK;
            self.delay_index = (self.delay_index + 1) % AMBIENCE_DELAY_SAMPLES;
            left += wet_left * self.wet_gain;
            right += wet_right * self.wet_gain;
        }
        (soft_limit(left), soft_limit(right))
    }
}

fn soft_limit(sample: f64) -> f64 {
    const KNEE_THRESHOLD: f64 = 0.90;
    const CEILING: f64 = 0.985;
    let magnitude = sample.abs();
    if magnitude <= KNEE_THRESHOLD {
        return sample;
    }
    let headroom = CEILING - KNEE_THRESHOLD;
    let excess = magnitude - KNEE_THRESHOLD;
    let shaped = KNEE_THRESHOLD + headroom * (excess / (excess + headroom));
    sample.signum() * shaped.min(CEILING)
}

/// Streams stereo 48 kHz `s16le` PCM through the 6-channel DSP chain without loading the whole
/// track into memory.
pub fn process_s16le_pcm(input_path: &Path, output_path: &Path, settings: &DspSettings) -> Result<(), DownloadError> {
    let input = File::open(input_path).map_err(|error| DownloadError::file("R70039", "open DSP input PCM", error))?;
    let output =
        File::create(output_path).map_err(|error| DownloadError::file("R70039", "create DSP output PCM", error))?;
    let mut reader = BufReader::new(input);
    let mut writer = BufWriter::new(output);
    let mut processor = DspProcessor::new(*settings);

    let mut buffer = vec![0u8; CHUNK_FRAMES * 4];
    let mut out_bytes = Vec::with_capacity(CHUNK_FRAMES * 4);
    let mut carry = Vec::with_capacity(4);

    loop {
        let read_bytes =
            reader.read(&mut buffer).map_err(|error| DownloadError::file("R70039", "read DSP PCM", error))?;
        if read_bytes == 0 {
            break;
        }
        carry.extend_from_slice(&buffer[..read_bytes]);
        let aligned_bytes = (carry.len() / 4) * 4;
        if aligned_bytes > 0 {
            out_bytes.clear();
            for frame in carry[..aligned_bytes].chunks_exact(4) {
                let left_raw = i16::from_le_bytes([frame[0], frame[1]]);
                let right_raw = i16::from_le_bytes([frame[2], frame[3]]);
                let left_norm = f64::from(left_raw) / 32768.0;
                let right_norm = f64::from(right_raw) / 32768.0;
                let (left_out, right_out) = processor.process_frame(left_norm, right_norm);
                let left_sample = (left_out * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
                let right_sample = (right_out * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
                out_bytes.extend_from_slice(&left_sample.to_le_bytes());
                out_bytes.extend_from_slice(&right_sample.to_le_bytes());
            }
            writer
                .write_all(&out_bytes)
                .map_err(|error| DownloadError::file("R70039", "write DSP PCM", error))?;
            carry.drain(..aligned_bytes);
        }
    }
    writer.flush().map_err(|error| DownloadError::file("R70039", "flush DSP PCM", error))?;
    Ok(())
}
