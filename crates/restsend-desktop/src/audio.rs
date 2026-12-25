//! Minimal voice pipeline: microphone → mono 16 kHz WAV, and WAV → speaker.
//!
//! The device-facing parts are deliberately small. Pure helpers (resampling,
//! waveform bars, WAV read/write) are tested without audio hardware; device
//! failures surface as user-facing errors instead of panics.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};

pub const TARGET_RATE: u32 = 16_000;
pub const MAX_SECONDS: u32 = 60;
pub const WAVE_BARS: usize = 30;

/// One finished recording, already written to an account-local file.
#[derive(Debug, Clone)]
pub struct Recorded {
    pub path: PathBuf,
    pub duration_secs: u32,
    pub waveform: Vec<f32>,
}

pub struct Recorder {
    stream: cpal::Stream,
    buffer: Arc<Mutex<Vec<f32>>>,
    channels: u16,
    sample_rate: u32,
}

impl Recorder {
    pub fn start() -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or_else(|| "no input device".to_string())?;
        let supported = device
            .default_input_config()
            .map_err(|e| format!("input config: {e}"))?;
        let sample_format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let channels = config.channels;
        let sample_rate = config.sample_rate.0;
        let buffer: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));

        let err_fn = |err| eprintln!("restsend-desktop: audio input error: {err}");
        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                let buffer = buffer.clone();
                device.build_input_stream(
                    &config,
                    move |data: &[f32], _: &cpal::InputCallbackInfo| {
                        if let Ok(mut slot) = buffer.lock() {
                            slot.extend_from_slice(data);
                        }
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let buffer = buffer.clone();
                device.build_input_stream(
                    &config,
                    move |data: &[i16], _: &cpal::InputCallbackInfo| {
                        if let Ok(mut slot) = buffer.lock() {
                            slot.extend(data.iter().map(|s| *s as f32 / 32768.0));
                        }
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let buffer = buffer.clone();
                device.build_input_stream(
                    &config,
                    move |data: &[u16], _: &cpal::InputCallbackInfo| {
                        if let Ok(mut slot) = buffer.lock() {
                            slot.extend(data.iter().map(|s| (*s as f32 - 32768.0) / 32768.0));
                        }
                    },
                    err_fn,
                    None,
                )
            }
            other => return Err(format!("unsupported input sample format: {other:?}")),
        }
        .map_err(|e| format!("open input: {e}"))?;
        stream.play().map_err(|e| format!("start input: {e}"))?;
        Ok(Self {
            stream,
            buffer,
            channels,
            sample_rate,
        })
    }

    /// Stops capturing, converts to mono 16 kHz and writes a WAV under the app
    /// data directory. Returns the metadata the UI needs for the voice bubble.
    pub fn stop(self) -> Result<Recorded, String> {
        let Recorder {
            stream,
            buffer,
            channels,
            sample_rate,
        } = self;
        drop(stream);
        let raw = buffer.lock().map(|b| b.clone()).unwrap_or_default();
        if raw.is_empty() {
            return Err("nothing was recorded".into());
        }
        let mono = to_mono(&raw, channels.max(1) as usize);
        let mut resampled = resample_linear(&mono, sample_rate, TARGET_RATE);
        let max_len = (TARGET_RATE * MAX_SECONDS) as usize;
        if resampled.len() > max_len {
            resampled.truncate(max_len);
        }
        let duration_secs = ((resampled.len() as f32 / TARGET_RATE as f32).ceil() as u32).max(1);
        let waveform = normalize_waveform(&resampled, WAVE_BARS);
        let dir = crate::platform::data_dir().join("voice");
        std::fs::create_dir_all(&dir).map_err(|e| format!("voice dir: {e}"))?;
        let path = dir.join(format!("voice-{}.wav", crate::model::now_millis()));
        write_wav(&path, &resampled, TARGET_RATE)?;
        Ok(Recorded {
            path,
            duration_secs,
            waveform,
        })
    }
}

/// Plays a WAV file on the default output device. Decoding/resampling happens
/// before spawning the playback thread; the call returns once playback starts.
pub fn play_file(path: &Path) -> Result<(), String> {
    let (samples, input_rate) = read_wav(path)?;
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
    std::thread::spawn(move || {
        let result = (|| -> Result<(cpal::Stream, f32), String> {
            let host = cpal::default_host();
            let device = host
                .default_output_device()
                .ok_or_else(|| "no output device".to_string())?;
            let supported = device
                .default_output_config()
                .map_err(|e| format!("output config: {e}"))?;
            let sample_format = supported.sample_format();
            let channels = supported.channels() as usize;
            let out_rate = supported.sample_rate().0;
            let resampled = resample_linear(&samples, input_rate, out_rate);
            let seconds = resampled.len() as f32 / out_rate as f32;
            let config = cpal::StreamConfig {
                channels: supported.channels(),
                sample_rate: supported.sample_rate(),
                buffer_size: cpal::BufferSize::Default,
            };
            let err_fn = |err| eprintln!("restsend-desktop: audio output error: {err}");
            let stream = match sample_format {
                cpal::SampleFormat::F32 => {
                    build_output::<f32>(&device, &config, resampled, channels, err_fn)
                }
                cpal::SampleFormat::I16 => {
                    build_output::<i16>(&device, &config, resampled, channels, err_fn)
                }
                cpal::SampleFormat::U16 => {
                    build_output::<u16>(&device, &config, resampled, channels, err_fn)
                }
                other => Err(format!("unsupported output sample format: {other:?}")),
            }?;
            stream.play().map_err(|e| format!("start output: {e}"))?;
            Ok((stream, seconds))
        })();
        match result {
            Ok((stream, seconds)) => {
                let _ = ready_tx.send(Ok(()));
                std::thread::sleep(Duration::from_secs_f32(seconds.max(0.2) + 0.45));
                drop(stream);
            }
            Err(error) => {
                let _ = ready_tx.send(Err(error));
            }
        }
    });
    ready_rx
        .recv_timeout(Duration::from_secs(3))
        .unwrap_or_else(|_| Err("audio output did not start".into()))
}

fn build_output<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    samples: Vec<f32>,
    channels: usize,
    err_fn: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = channels.max(1);
    let mut cursor = 0usize;
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                for frame in data.chunks_mut(channels) {
                    let value = samples.get(cursor).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
                    let sample = T::from_sample(value);
                    for slot in frame.iter_mut() {
                        *slot = sample;
                    }
                    cursor += 1;
                }
            },
            err_fn,
            None,
        )
        .map_err(|e| format!("open output: {e}"))
}

pub fn to_mono(samples: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return samples.to_vec();
    }
    samples
        .chunks(channels)
        .map(|frame| frame.iter().sum::<f32>() / frame.len() as f32)
        .collect()
}

/// Linear interpolation resampler. Enough for voice; not intended for music.
pub fn resample_linear(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if input.is_empty() || from == 0 || to == 0 {
        return Vec::new();
    }
    if from == to {
        return input.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let out_len = ((input.len() as f64) / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let left = pos.floor() as usize;
        let frac = (pos - left as f64) as f32;
        let a = input.get(left).copied().unwrap_or(0.0);
        let b = input.get(left + 1).copied().unwrap_or(a);
        out.push(a + (b - a) * frac);
    }
    out
}

/// Produces `bars` RMS values in 0.15..=1.0 for the waveform canvas.
pub fn normalize_waveform(samples: &[f32], bars: usize) -> Vec<f32> {
    let bars = bars.max(1);
    if samples.is_empty() {
        return vec![0.15; bars];
    }
    let mut values = Vec::with_capacity(bars);
    for i in 0..bars {
        let start = i * samples.len() / bars;
        let end = ((i + 1) * samples.len() / bars)
            .max(start + 1)
            .min(samples.len());
        let chunk = &samples[start.min(samples.len() - 1)..end];
        let rms = (chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len().max(1) as f32).sqrt();
        values.push(rms);
    }
    let peak = values.iter().fold(0.0f32, |a, b| a.max(*b));
    let scale = if peak > 0.0001 { 1.0 / peak } else { 0.0 };
    values
        .into_iter()
        .map(|v| (0.15 + (v * scale) * 0.85).clamp(0.15, 1.0))
        .collect()
}

pub fn write_wav(path: &Path, samples: &[f32], sample_rate: u32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
        writer.write_sample(value).map_err(|e| e.to_string())?;
    }
    writer.finalize().map_err(|e| e.to_string())
}

pub fn read_wav(path: &Path) -> Result<(Vec<f32>, u32), String> {
    let mut reader = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let mut mono = Vec::new();
    let mut frame = Vec::with_capacity(channels);
    for sample in reader.samples::<i16>() {
        let value = sample.map_err(|e| e.to_string())? as f32 / 32768.0;
        frame.push(value);
        if frame.len() == channels {
            mono.push(frame.iter().sum::<f32>() / channels as f32);
            frame.clear();
        }
    }
    Ok((mono, spec.sample_rate))
}

fn notification_samples(kind: &str) -> Vec<f32> {
    // Short, distinct built-in notification tones (16 kHz mono).
    let (notes, total): (&[(f64, f64, f64)], f64) = match kind {
        "soft" => (&[(523.25, 0.00, 0.34), (659.25, 0.13, 0.38)], 0.65),
        "alert" => (
            &[
                (659.25, 0.00, 0.24),
                (880.0, 0.12, 0.24),
                (880.0, 0.30, 0.28),
            ],
            0.72,
        ),
        // default chime
        _ => (
            &[
                (783.99, 0.00, 0.32),
                (987.77, 0.12, 0.34),
                (1174.66, 0.24, 0.40),
            ],
            0.78,
        ),
    };
    let sr = TARGET_RATE;
    let len = (sr as f64 * total) as usize;
    let mut out = vec![0.0f32; len];
    for &(freq, start, dur) in notes {
        let start_i = (start * sr as f64) as usize;
        let count = (dur * sr as f64) as usize;
        for i in 0..count {
            if start_i + i >= out.len() {
                break;
            }
            let t = i as f32 / sr as f32;
            let attack = (t / 0.008).min(1.0);
            let release = ((dur as f32 - t) / 0.06).clamp(0.0, 1.0);
            let env = attack * release * (-(t * 7.5)).exp();
            let phase = std::f32::consts::TAU * freq as f32 * t;
            out[start_i + i] += env * (phase.sin() + 0.22 * (phase * 2.0).sin());
        }
    }
    let peak = out.iter().fold(0.0f32, |acc, v| acc.max(v.abs()));
    if peak > 0.0001 {
        for sample in &mut out {
            *sample = *sample / peak * 0.55;
        }
    }
    out
}

/// Validate a user-selected WAV notification sound.
pub fn validate_wav(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err("file not found".into());
    }
    let (samples, rate) = read_wav(path)?;
    if samples.is_empty() || rate == 0 {
        return Err("empty or invalid WAV".into());
    }
    Ok(())
}

/// Play the configured notification sound. Built-in tones are rendered once
/// and cached under `<data>/sounds/`; invalid custom files fall back to the
/// built-in tone so an incoming message never fails loudly.
pub fn play_notification_sound(kind: &str, custom_path: &str) -> Result<(), String> {
    let custom = custom_path.trim();
    if !custom.is_empty() {
        let path = Path::new(custom);
        if validate_wav(path).is_ok() {
            return play_file(path);
        }
    }
    let kind = match kind {
        "soft" | "alert" => kind,
        _ => "chime",
    };
    let dir = crate::platform::data_dir().join("sounds");
    let path = dir.join(format!("notify-{kind}.wav"));
    let valid = validate_wav(&path).is_ok();
    if !valid {
        let _ = std::fs::create_dir_all(&dir);
        let samples = notification_samples(kind);
        write_wav(&path, &samples, TARGET_RATE)?;
    }
    play_file(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_round_trip_and_waveform_shape() {
        let dir = std::env::temp_dir().join(format!(
            "restsend-desktop-test-{}",
            crate::model::now_millis()
        ));
        let path = dir.join("voice.wav");
        let mut samples = Vec::new();
        for i in 0..1600 {
            let phase = i as f32 / 1600.0 * std::f32::consts::TAU * 4.0;
            samples.push(phase.sin() * 0.5);
        }
        write_wav(&path, &samples, TARGET_RATE).unwrap();
        let (decoded, rate) = read_wav(&path).unwrap();
        assert_eq!(rate, TARGET_RATE);
        assert_eq!(decoded.len(), samples.len());
        assert!((decoded[100] - samples[100]).abs() < 0.001);
        let bars = normalize_waveform(&decoded, WAVE_BARS);
        assert_eq!(bars.len(), WAVE_BARS);
        assert!(bars.iter().all(|v| (0.15..=1.0).contains(v)));
        assert!(bars.iter().cloned().fold(0.0, f32::max) > 0.9);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn resampling_and_mono_math() {
        let input: Vec<f32> = (0..8).map(|i| i as f32).collect();
        assert_eq!(resample_linear(&input, 8, 8), input);
        let half = resample_linear(&input, 8, 4);
        assert_eq!(half.len(), 4);
        assert!((half[0] - 0.0).abs() < 1e-4);
        assert!((half[2] - 4.0).abs() < 1e-4);
        assert!(resample_linear(&[], 8, 4).is_empty());
        assert_eq!(to_mono(&[1.0, 0.0, 0.5, 0.5], 2), vec![0.5, 0.5]);
        assert_eq!(to_mono(&[0.25, 0.75], 1), vec![0.25, 0.75]);
    }

    #[test]
    fn notification_tones_render_distinct_audio() {
        let chime = notification_samples("chime");
        let soft = notification_samples("soft");
        let alert = notification_samples("alert");
        assert!(!chime.is_empty() && !soft.is_empty() && !alert.is_empty());
        assert_ne!(chime.len(), soft.len());
        let peak = chime.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!(peak > 0.5 && peak <= 0.56);
        let path = std::env::temp_dir().join(format!(
            "restsend-notify-test-{}.wav",
            crate::model::now_millis()
        ));
        write_wav(&path, &notification_samples("soft"), TARGET_RATE).unwrap();
        validate_wav(&path).unwrap();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn silence_still_produces_a_minimum_waveform() {
        let bars = normalize_waveform(&[0.0; 100], 10);
        assert_eq!(bars, vec![0.15; 10]);
        assert_eq!(normalize_waveform(&[], 3), vec![0.15; 3]);
    }
}
