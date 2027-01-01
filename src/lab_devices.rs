use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{
    Device, FromSample, Sample, SampleFormat, SizedSample, StreamInstant, SupportedStreamConfig,
};

use crate::device::{RATE, endpoint};
pub fn devices() -> Result<String> {
    let describe = |input| -> Result<String> {
        let (device, config) = endpoint(input)?;
        Ok(format!(
            "{} ({} Hz, {} kanal, {:?})",
            device.name()?,
            config.sample_rate().0,
            config.channels(),
            config.sample_format()
        ))
    };
    Ok(format!(
        "Mikrofon: {}\nSes çıkışı: {}",
        describe(true)?,
        describe(false)?
    ))
}

pub fn capture(seconds: u32) -> Result<Vec<f32>> {
    let mic = start_recording(true, seconds, Arc::default())?;
    mic.finish(Duration::from_secs(u64::from(seconds) + 5), false)
}

pub fn capture_with_reference(seconds: u32) -> Result<(Vec<f32>, Vec<f32>)> {
    let origin = Arc::new(OnceLock::new());
    // WASAPI çıkış aygıtını giriş olarak açınca o aygıtın çaldığı sesi verir.
    let playback = start_recording(false, seconds, origin.clone())
        .context("Windows ses çıkışı yankı deneyi için açılamadı")?;
    let mic = start_recording(true, seconds, origin)?;
    let speech = mic.finish(Duration::from_secs(u64::from(seconds) + 5), false)?;
    // Sessiz bir çıkışta WASAPI paket göndermeyi tamamen durdurabilir.
    let reference = playback.finish(Duration::from_millis(100), true)?;
    ensure!(
        reference.iter().any(|sample| sample.abs() > 1e-7),
        "Ses çıkışı sessizdi. Deney sırasında varsayılan hoparlörden ses çalın."
    );
    Ok((speech, reference))
}

struct Recording {
    stream: cpal::Stream,
    samples: Arc<Mutex<Vec<f32>>>,
    done: mpsc::Receiver<Result<(), cpal::StreamError>>,
    rate: u32,
}

impl Recording {
    fn finish(self, timeout: Duration, allow_silent_tail: bool) -> Result<Vec<f32>> {
        match self.done.recv_timeout(timeout) {
            Ok(result) => result?,
            Err(mpsc::RecvTimeoutError::Timeout) if allow_silent_tail => {}
            Err(error) => return Err(error).context("Ses kaydı tamamlanamadı"),
        }
        drop(self.stream);
        let mut buffer = self
            .samples
            .lock()
            .map_err(|_| anyhow::anyhow!("Kayıt kesildi"))?;
        let samples = std::mem::take(&mut *buffer);
        if self.rate == RATE {
            return Ok(samples);
        }
        resample(&samples, self.rate, RATE)
    }
}

fn start_recording(
    mic: bool,
    seconds: u32,
    origin: Arc<OnceLock<StreamInstant>>,
) -> Result<Recording> {
    ensure!(seconds > 0, "Kayıt süresi sıfır olamaz");
    let (device, config) = endpoint(mic)?;
    match config.sample_format() {
        SampleFormat::F32 => record::<f32>(&device, &config, seconds, mic, origin),
        SampleFormat::I16 => record::<i16>(&device, &config, seconds, mic, origin),
        SampleFormat::I32 => record::<i32>(&device, &config, seconds, mic, origin),
        SampleFormat::I64 => record::<i64>(&device, &config, seconds, mic, origin),
        SampleFormat::U8 => record::<u8>(&device, &config, seconds, mic, origin),
        other => bail!("Desteklenmeyen kayıt biçimi: {other:?}"),
    }
}

fn record<T>(
    device: &Device,
    config: &SupportedStreamConfig,
    seconds: u32,
    mic: bool,
    origin: Arc<OnceLock<StreamInstant>>,
) -> Result<Recording>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let rate = config.sample_rate().0;
    let count = usize::try_from(u64::from(seconds) * u64::from(rate))?;
    let channels = usize::from(config.channels());
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(count)?;
    buffer.resize(count, 0.0);
    let samples = Arc::new(Mutex::new(buffer));
    let target = samples.clone();
    let (done, received) = mpsc::sync_channel(1);
    let failed = done.clone();
    let mut finished = false;
    let stream = device.build_input_stream(
        &config.config(),
        move |buffer: &[T], info| {
            if finished {
                return;
            }
            // İki akışın capture zamanları aynı Windows QPC saatini kullanır.
            // Geri çağrının geliş anı yerine ilk örneğin zamanını esas al.
            let stamp = info.timestamp().capture;
            if mic {
                origin.get_or_init(|| stamp);
            }
            let Some(start) = origin.get() else {
                return;
            };
            let frames = |d: Duration| (d.as_secs_f64() * f64::from(rate)).round() as usize;
            let offset = stamp.duration_since(start).map_or(0, frames).min(count);
            let skip = start.duration_since(&stamp).map_or(0, frames);
            // Her akış ayrı tampona yazar. Ana iş parçacığı tamponu ancak
            // akışı kapattıktan sonra okur. Eksik paketlerin yeri sıfır kalır.
            let Ok(mut output) = target.try_lock() else {
                return;
            };
            let source = buffer.chunks_exact(channels).skip(skip);
            let available = source.len();
            for (sample, frame) in output[offset..].iter_mut().zip(source) {
                let sum: f32 = frame.iter().copied().map(f32::from_sample).sum();
                *sample = (sum / channels as f32).clamp(-1.0, 1.0);
            }
            if available >= count - offset {
                finished = true;
                let _ = done.try_send(Ok(()));
            }
        },
        move |error| {
            let _ = failed.try_send(Err(error));
        },
        None,
    )?;
    stream.play()?;
    Ok(Recording {
        stream,
        samples,
        done: received,
        rate,
    })
}

pub fn play(samples: &[f32]) -> Result<()> {
    if samples.is_empty() {
        return Ok(());
    }
    let (device, config) = endpoint(false)?;
    let audio = if config.sample_rate().0 == RATE {
        samples.to_vec()
    } else {
        resample(samples, RATE, config.sample_rate().0)?
    };
    match config.sample_format() {
        SampleFormat::F32 => output::<f32>(&device, &config, audio),
        SampleFormat::I16 => output::<i16>(&device, &config, audio),
        SampleFormat::I32 => output::<i32>(&device, &config, audio),
        SampleFormat::I64 => output::<i64>(&device, &config, audio),
        SampleFormat::U8 => output::<u8>(&device, &config, audio),
        other => bail!("Desteklenmeyen çıkış biçimi: {other:?}"),
    }
}

fn output<T>(device: &Device, config: &SupportedStreamConfig, audio: Vec<f32>) -> Result<()>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = usize::from(config.channels());
    let rate = f64::from(config.sample_rate().0);
    let timeout = Duration::from_secs_f64(audio.len() as f64 / rate + 5.0);
    let (done, received) = mpsc::sync_channel(1);
    let failed = done.clone();
    let mut cursor = 0;
    let stream = device.build_output_stream(
        &config.config(),
        move |buffer: &mut [T], info| {
            buffer.fill(T::EQUILIBRIUM);
            let frames = (buffer.len() / channels).min(audio.len() - cursor);
            if frames == 0 {
                return;
            }
            for frame in buffer.chunks_exact_mut(channels).take(frames) {
                frame.fill(T::from_sample(audio[cursor].clamp(-1.0, 1.0)));
                cursor += 1;
            }
            if cursor == audio.len() {
                let stamp = info.timestamp();
                let queued = stamp
                    .playback
                    .duration_since(&stamp.callback)
                    .unwrap_or_default();
                let tail = Duration::from_secs_f64(frames as f64 / rate);
                let _ = done.try_send(Ok(queued + tail));
            }
        },
        move |error| {
            let _ = failed.try_send(Err(error));
        },
        None,
    )?;
    stream.play()?;
    let tail = received
        .recv_timeout(timeout)
        .context("Ses çalma tamamlanamadı")??;
    // WASAPI son tamponu hoparlöre iletene kadar akış açık kalmalı.
    std::thread::sleep(tail);
    Ok(())
}

// Dönüşümü ses iş parçacığının dışında yap. Pencereli sinc filtresi, örnekleme
// hızı düşerken yüksek frekansların konuşma bandına katlanmasını sınırlar.
fn resample(input: &[f32], from: u32, to: u32) -> Result<Vec<f32>> {
    use std::f64::consts::PI;

    let length = (input.len() as u128 * u128::from(to) + u128::from(from / 2)) / u128::from(from);
    let mut result = Vec::new();
    result.try_reserve_exact(usize::try_from(length)?)?;
    let cutoff = (f64::from(to) / f64::from(from)).min(1.0);
    let radius = 16.0 / cutoff;
    for index in 0..length {
        let center = index as f64 * f64::from(from) / f64::from(to);
        let first = (center - radius).ceil() as usize;
        let end = ((center + radius).ceil() as usize).min(input.len());
        let mut weighted_sum = 0.0;
        let mut weight_sum = 0.0;
        for (offset, &sample) in input[first..end].iter().enumerate() {
            let distance = (first + offset) as f64 - center;
            let x = PI * distance * cutoff;
            let sinc = if x == 0.0 { 1.0 } else { x.sin() / x };
            let window = 0.5 + 0.5 * (PI * distance / radius).cos();
            let weight = sinc * window;
            weighted_sum += f64::from(sample) * weight;
            weight_sum += weight;
        }
        result.push((weighted_sum / weight_sum).clamp(-1.0, 1.0) as f32);
    }
    Ok(result)
}
