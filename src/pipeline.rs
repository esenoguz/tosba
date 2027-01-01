use anyhow::{Result, ensure};
use deep_filter_rt::tract::{DfParams, DfTract, RuntimeParams};
use ndarray::{ArrayView2, ArrayViewMut2};
use nnnoiseless::DenoiseState;
use ropus::{Application, Bitrate, Channels, DecodeMode, Decoder, Encoder};
use sonora::config::{EchoCanceller, NoiseSuppression, NoiseSuppressionLevel};
use sonora::{AudioProcessing, Config, StreamConfig};
use std::time::{Duration, Instant};

pub struct Processed {
    pub samples: Vec<f32>,
    pub packet_p95: Duration,
    pub missed_deadlines: usize,
}

const FRAME: usize = 480; // 10 ms at 48 kHz, mono
const PACKET: usize = FRAME * 2;

fn padded_frame(samples: &[f32], offset: usize) -> [f32; FRAME] {
    let mut frame = [0.0; FRAME];
    let count = samples.len().saturating_sub(offset).min(FRAME);
    if count > 0 {
        frame[..count].copy_from_slice(&samples[offset..offset + count]);
    }
    frame
}

/// Process a complete 48 kHz mono recording with normalized floating-point samples.
pub fn process(
    mic: &[f32],
    reference: Option<&[f32]>,
    delay_ms: u32,
    mode: &str,
) -> Result<Processed> {
    ensure!(
        matches!(mode, "opus" | "sonora" | "rnnoise" | "deepfilter" | "aec"),
        "Bilinmeyen ses işleme modu: {mode}"
    );
    ensure!(!mic.is_empty(), "Ses örneği boş");

    let echo = mode != "opus" && reference.is_some();
    let mut processor = (echo || mode == "sonora").then(|| {
        let config = Config {
            echo_canceller: echo.then(EchoCanceller::default),
            noise_suppression: (mode == "sonora").then_some(NoiseSuppression {
                level: NoiseSuppressionLevel::Moderate,
                ..Default::default()
            }),
            ..Default::default()
        };
        AudioProcessing::builder()
            .config(config)
            .capture_config(StreamConfig::new(48_000, 1))
            .render_config(StreamConfig::new(48_000, 1))
            .build()
    });
    let mut denoiser = (mode == "rnnoise").then(DenoiseState::new);
    let mut deep_filter = (mode == "deepfilter")
        .then(|| DfTract::new(DfParams::default(), &RuntimeParams::default()))
        .transpose()?;
    let mut encoder = Encoder::builder(48_000, Channels::Mono, Application::Voip)
        .bitrate(Bitrate::Bits(32_000))
        .build()?;
    let mut decoder = Decoder::new(48_000, Channels::Mono)?;

    // Drain the final samples with silence and trim the codec and RNNoise startup delay.
    let mut skip = encoder.lookahead() as usize + if denoiser.is_some() { FRAME } else { 0 };
    if let Some(df) = &deep_filter {
        skip += df.delay();
    }
    let mut output = Vec::with_capacity(mic.len());
    let mut pcm = [0.0; PACKET];
    let mut packet = [0_u8; 4_000];
    let mut decoded = [0.0; PACKET];
    let mut timings = Vec::with_capacity((mic.len() + skip).div_ceil(PACKET));
    for start in (0..mic.len() + skip).step_by(PACKET) {
        let begin = Instant::now();
        for (index, chunk) in pcm.chunks_exact_mut(FRAME).enumerate() {
            let offset = start + index * FRAME;
            let input = padded_frame(mic, offset);
            if let Some(apm) = processor.as_mut() {
                if let Some(render) = reference {
                    let playback = padded_frame(render, offset);
                    let mut rendered = [0.0; FRAME];
                    apm.process_render_f32(&[&playback], &mut [&mut rendered])?;
                    apm.set_stream_delay_ms(delay_ms.try_into()?)?;
                }
                apm.process_capture_f32(&[&input], &mut [&mut *chunk])?;
            } else {
                chunk.copy_from_slice(&input);
            }
            if let Some(df) = deep_filter.as_mut() {
                let mut enhanced = [0.0; FRAME];
                df.process(
                    ArrayView2::from_shape((1, FRAME), &*chunk)?,
                    ArrayViewMut2::from_shape((1, FRAME), &mut enhanced)?,
                )?;
                chunk.copy_from_slice(&enhanced);
            }
            if let Some(state) = denoiser.as_mut() {
                // nnnoiseless expects f32 samples scaled to the signed 16-bit range.
                let mut scaled = [0.0; FRAME];
                for (dest, sample) in scaled.iter_mut().zip(chunk.iter()) {
                    *dest = sample.clamp(-1.0, 1.0) * 32_767.0;
                }
                state.process_frame(chunk, &scaled);
                for sample in chunk {
                    *sample = (*sample / 32_767.0).clamp(-1.0, 1.0);
                }
            }
        }

        let size = encoder.encode_float(&pcm, &mut packet)?;
        let count = decoder.decode_float(&packet[..size], &mut decoded, DecodeMode::Normal)?;
        ensure!(count == PACKET, "Opus beklenmeyen sayıda örnek döndürdü");
        let first = skip.min(count);
        skip -= first;
        let take = (count - first).min(mic.len() - output.len());
        output.extend(
            decoded[first..first + take]
                .iter()
                .map(|x| x.clamp(-1.0, 1.0)),
        );
        timings.push(begin.elapsed());
    }
    timings.sort_unstable();
    Ok(Processed {
        samples: output,
        packet_p95: timings[(timings.len() * 95).div_ceil(100) - 1],
        missed_deadlines: timings
            .iter()
            .filter(|&&d| d > Duration::from_millis(20))
            .count(),
    })
}
