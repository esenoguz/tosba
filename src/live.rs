use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::settings::{self, Settings};
use anyhow::{Context, Result, bail, ensure};
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{Device, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};
use ropus::{Application, Bitrate, Channels, DecodeMode, Decoder, Encoder, InbandFec};
use sonora::config::{EchoCanceller, NoiseSuppression, NoiseSuppressionLevel};
use sonora::{AudioProcessing, Config, StreamConfig as AudioConfig};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

mod loudness;
mod rate;
use loudness::Loudness;

const RATE: u32 = 48_000;
const FRAME: usize = 480;
const PACKET: usize = 2 * FRAME;
const MAX_PEERS: usize = 9;
const MAX_BUFFERED: u64 = 6;
type Block = [f32; FRAME];
type Incoming = (String, u64, Vec<u8>);

static TESTING: AtomicBool = AtomicBool::new(false);

struct Meter {
    level: AtomicU32,
    playing: AtomicBool,
}

pub struct MicTest {
    local: Live,
    meter: Arc<Meter>,
}

impl MicTest {
    pub fn level(&self) -> u32 {
        self.meter.level.load(Ordering::Relaxed)
    }
    pub fn playing(&self) -> bool {
        self.meter.playing.load(Ordering::Relaxed)
    }
    pub fn error(&self) -> Option<String> {
        self.local.errors.try_recv().ok()
    }
}

impl Drop for MicTest {
    fn drop(&mut self) {
        self.local.shutdown();
        TESTING.store(false, Ordering::Release);
    }
}

pub fn test(settings: &Settings) -> Result<MicTest> {
    ensure!(
        !TESTING.swap(true, Ordering::AcqRel),
        "Mikrofon testi zaten çalışıyor"
    );
    let meter = Arc::new(Meter {
        level: AtomicU32::new(0),
        playing: AtomicBool::new(false),
    });
    match start_with(Some((Arc::new(settings.clone()), meter.clone()))) {
        Ok(local) => Ok(MicTest { local, meter }),
        Err(error) => {
            TESTING.store(false, Ordering::Release);
            Err(error)
        }
    }
}

pub struct Live {
    pub muted_peak: Arc<AtomicBool>,
    // Gate (including release), personal voice level (0–3), unmodified Opus.
    pub outgoing: Receiver<(bool, u8, Vec<u8>)>,
    pub incoming: SyncSender<Incoming>,
    pub muted: Arc<AtomicBool>,
    pub errors: Receiver<String>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl Live {
    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Worker {
    muted_peak: Arc<AtomicBool>,
    outgoing: SyncSender<(bool, u8, Vec<u8>)>,
    incoming: Receiver<Incoming>,
    muted: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    test: Option<(Arc<Settings>, Arc<Meter>)>,
}

pub fn start() -> Result<Live> {
    start_with(None)
}

fn start_with(test: Option<(Arc<Settings>, Arc<Meter>)>) -> Result<Live> {
    let (send, outgoing) = sync_channel(3);
    let (incoming, receive) = sync_channel(64);
    let (report, errors) = sync_channel(2);
    let (ready, opened) = sync_channel(1);
    let muted = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let muted_peak = Arc::new(AtomicBool::new(false));
    let audio = Worker {
        muted_peak: muted_peak.clone(),
        outgoing: send,
        incoming: receive,
        muted: muted.clone(),
        stop: stop.clone(),
        test,
    };
    let worker = thread::Builder::new()
        .name("ses-audio".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            if let Err(error) = audio.run(&ready) {
                let _ = report.try_send(format!("{error:#}"));
            }
        })?;
    let live = Live {
        muted_peak,
        outgoing,
        incoming,
        muted,
        errors,
        stop,
        worker: Some(worker),
    };
    if opened.recv().is_err() {
        bail!(
            "{}",
            live.errors
                .try_recv()
                .unwrap_or_else(|_| "Ses başlatılamadı".into())
        );
    }
    Ok(live)
}

// Aygıt geri çağrıları kodlayıcıyı veya ağı beklemez. Sıra dolarsa ses birikmez.
enum Event {
    Capture(Block, Duration),
    Render(Block, Duration),
    Failed(cpal::StreamError),
}

fn open_stream(
    events: SyncSender<Event>,
    playback: Option<Receiver<Block>>,
    name: &str,
) -> Result<Stream> {
    let (device, format) = if name.is_empty() {
        crate::device::endpoint(playback.is_none())?
    } else {
        crate::device::selected(playback.is_none(), name)?
    };
    ensure!(
        (8000..=384000).contains(&format.sample_rate().0) && format.channels() > 0,
        "{} için desteklenmeyen ses hızı veya kanal sayısı",
        device.name()?
    );
    let config = format.config();
    match format.sample_format() {
        SampleFormat::F32 => stream::<f32>(device, config, events, playback),
        SampleFormat::F64 => stream::<f64>(device, config, events, playback),
        SampleFormat::U16 => stream::<u16>(device, config, events, playback),
        SampleFormat::I16 => stream::<i16>(device, config, events, playback),
        SampleFormat::I32 => stream::<i32>(device, config, events, playback),
        SampleFormat::I64 => stream::<i64>(device, config, events, playback),
        SampleFormat::U8 => stream::<u8>(device, config, events, playback),
        other => bail!("Desteklenmeyen ses biçimi: {other:?}"),
    }
}

fn stream<T>(
    device: Device,
    config: StreamConfig,
    events: SyncSender<Event>,
    playback: Option<Receiver<Block>>,
) -> Result<Stream>
where
    T: SizedSample + FromSample<f32>,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels);
    let hz = config.sample_rate.0;
    let mut block = [0.0; FRAME];
    let mut cursor = 0;
    let failed = events.clone();
    let on_error = move |error| {
        let _ = failed.try_send(Event::Failed(error));
    };
    if let Some(audio) = playback {
        let mut rate = rate::Rate::new(RATE, hz);
        let latency = rate.delay();
        return Ok(device.build_output_stream(
            &config,
            move |data: &mut [T], info| {
                let stamp = info.timestamp();
                let delay = stamp
                    .playback
                    .duration_since(&stamp.callback)
                    .unwrap_or_default();
                for (i, frame) in data.chunks_exact_mut(channels).enumerate() {
                    let sample = loop {
                        if let Some(value) = rate.pop() {
                            break value;
                        }
                        if cursor == 0 {
                            block = audio.try_recv().unwrap_or([0.0; FRAME]);
                            // Referans, eksik tamponlarda çalınan sessizliği de içerir.
                            let offset =
                                latency + Duration::from_secs_f64(i as f64 / f64::from(hz));
                            let _ = events.try_send(Event::Render(block, delay + offset));
                        }
                        rate.push(block[cursor]);
                        cursor = (cursor + 1) % FRAME;
                    };
                    frame.fill(T::from_sample(sample));
                }
            },
            on_error,
            None,
        )?);
    }
    let mut rate = rate::Rate::new(hz, RATE);
    let latency = rate.delay();
    Ok(device.build_input_stream(
        &config,
        move |data: &[T], info| {
            let stamp = info.timestamp();
            let delay = stamp
                .callback
                .duration_since(&stamp.capture)
                .unwrap_or_default();
            for (i, frame) in data.chunks_exact(channels).enumerate() {
                let sum: f32 = frame.iter().copied().map(f32::from_sample).sum();
                rate.push((sum / channels as f32).clamp(-1.0, 1.0));
                while let Some(value) = rate.pop() {
                    block[cursor] = value;
                    cursor += 1;
                    if cursor == FRAME {
                        let end = Duration::from_secs_f64((i + 1) as f64 / f64::from(hz));
                        let age = (delay + latency + Duration::from_millis(10)).saturating_sub(end);
                        let _ = events.try_send(Event::Capture(block, age));
                        cursor = 0;
                    }
                }
            }
        },
        on_error,
        None,
    )?)
}

struct Speaker {
    decoder: Decoder,
    queued: BTreeMap<u64, Vec<u8>>,
    next: Option<u64>,
    last_received: Instant,
    missing: u8,
}

impl Speaker {
    fn new() -> Result<Self> {
        Ok(Self {
            decoder: Decoder::new(RATE, Channels::Mono)?,
            queued: BTreeMap::new(),
            next: None,
            last_received: Instant::now(),
            missing: 0,
        })
    }

    fn push(&mut self, seq: u64, packet: Vec<u8>) {
        if self.last_received.elapsed() > Duration::from_millis(150) {
            self.queued.clear();
            self.next = None;
        }
        if let Some(next) = self.next {
            if seq < next {
                return;
            }
            if seq - next >= MAX_BUFFERED {
                self.queued.clear();
                self.next = None;
            }
        }
        self.last_received = Instant::now();
        self.queued.entry(seq).or_insert(packet);
        if let Some((&latest, _)) = self.queued.last_key_value() {
            self.queued.retain(|&key, _| latest - key < MAX_BUFFERED);
        }
    }

    fn mix_into(&mut self, mix: &mut [f32; PACKET]) {
        // İlk paketin sırasını düzeltmek için bir paket süresi bekle.
        if self.next.is_none() {
            if self.queued.len() < 2 && self.last_received.elapsed() < Duration::from_millis(20) {
                return;
            }
            self.next = self.queued.keys().next().copied();
            self.missing = 0;
        }
        let Some(seq) = self.next else { return };
        let packet = self.queued.remove(&seq);
        self.next = seq.checked_add(1);
        let (data, mode) = if let Some(ref bytes) = packet {
            self.missing = 0;
            (bytes.as_slice(), DecodeMode::Normal)
        } else {
            self.missing += 1;
            if self.missing > 2 && self.queued.is_empty() {
                self.next = None;
                return;
            }
            // Sonraki paketin hata düzeltme verisini kullan. O da yoksa Opus PLC.
            match self.next.and_then(|n| self.queued.get(&n)) {
                Some(bytes) => (bytes.as_slice(), DecodeMode::Fec),
                None => (&[][..], DecodeMode::Normal),
            }
        };
        let mut decoded = [0.0; PACKET];
        if let Ok(PACKET) = self.decoder.decode_float(data, &mut decoded, mode) {
            for (sample, voice) in mix.iter_mut().zip(decoded) {
                if voice.is_finite() {
                    *sample += voice.clamp(-1.0, 1.0);
                }
            }
        }
    }
}

fn processor_config(s: &Settings) -> Config {
    Config {
        echo_canceller: s.echo.then(EchoCanceller::default),
        noise_suppression: s.noise.then(|| NoiseSuppression {
            level: NoiseSuppressionLevel::Moderate,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn volume(block: &mut [f32], percent: u32) {
    let gain = percent.min(200) as f32 / 100.0;
    for sample in block {
        *sample = (*sample * gain).clamp(-1.0, 1.0);
    }
}

// Track a quiet background quickly when it falls, but avoid following syllables.
// The release covers short pauses within a word (11 packets of 20 ms).
struct Gate {
    floor: f32,
    hold: u8,
    voiced: bool,
}

impl Gate {
    fn new() -> Self {
        Self {
            floor: 0.001,
            hold: 0,
            voiced: false,
        }
    }
    fn active(&mut self, rms: f32, auto: bool, sensitivity: u32) -> bool {
        let speed = if rms < self.floor { 0.08 } else { 0.005 };
        self.floor += (rms.min(0.012) - self.floor) * speed;
        let threshold = if auto {
            (self.floor * 2.8).clamp(0.002, 0.025)
        } else {
            // -20 to -70 dBFS, midpoint -45 dBFS.
            10.0f32.powf(-1.0 - sensitivity.min(100) as f32 * 0.025)
        };
        self.voiced = rms >= threshold;
        if self.voiced {
            self.hold = 11;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            return false;
        }
        true
    }
}

// Alternate two seconds of capture and replay. Capture is ignored throughout
// replay so speaker feedback cannot recursively feed the test.
struct Preview {
    meter: Arc<Meter>,
    frames: Vec<Block>,
    read: usize,
    quiet: usize,
}

impl Preview {
    const COUNT: usize = 200;
    fn new(meter: Arc<Meter>) -> Self {
        Self {
            meter,
            frames: Vec::with_capacity(Self::COUNT),
            read: 0,
            quiet: 0,
        }
    }
    fn meter(&self, block: &[f32]) {
        let peak = block.iter().map(|v| v.abs()).fold(0.0_f32, f32::max);
        let level = (100.0 + 40.0 * peak.max(0.00001).log10()).clamp(0.0, 100.0) as u32;
        let fall = self.meter.level.load(Ordering::Relaxed).saturating_sub(3);
        self.meter.level.store(level.max(fall), Ordering::Relaxed);
    }
    fn record(&mut self, block: &[f32]) {
        if self.quiet > 0 {
            self.quiet -= 1;
        } else if self.frames.len() < Self::COUNT {
            self.meter(block);
            let mut data = [0.0; FRAME];
            data.copy_from_slice(block);
            self.frames.push(data);
            if self.frames.len() == Self::COUNT {
                self.meter.playing.store(true, Ordering::Relaxed);
            }
        }
    }
    fn render(&mut self) -> Block {
        if self.frames.len() < Self::COUNT {
            return [0.0; FRAME];
        }
        let next = self.frames[self.read];
        self.meter(&next);
        self.read += 1;
        if self.read == Self::COUNT {
            self.frames.clear();
            self.read = 0;
            self.quiet = 15;
            self.meter.playing.store(false, Ordering::Relaxed);
        }
        next
    }
}

impl Worker {
    fn mix(
        &self,
        speakers: &mut HashMap<String, Speaker>,
        gain: &mut f32,
    ) -> Result<[f32; PACKET]> {
        speakers.retain(|_, speaker| speaker.last_received.elapsed() < Duration::from_secs(2));
        for (id, seq, bytes) in self.incoming.try_iter().take(64) {
            if bytes.is_empty() || bytes.len() > 1275 {
                continue;
            }
            if !speakers.contains_key(&id) && speakers.len() < MAX_PEERS {
                speakers.insert(id.clone(), Speaker::new()?);
            }
            if let Some(speaker) = speakers.get_mut(&id) {
                speaker.push(seq, bytes);
            }
        }
        let mut mix = [0.0; PACKET];
        for speaker in speakers.values_mut() {
            speaker.mix_into(&mut mix);
        }
        // Anında sınırla, konuşma tepe noktaları geçince kazancı yavaşça geri getir.
        let peak = mix.iter().map(|x| x.abs()).fold(0.98_f32, f32::max);
        *gain = (*gain + 0.04).min(0.98 / peak);
        for sample in &mut mix {
            *sample *= *gain;
        }
        Ok(mix)
    }

    fn run(&self, ready: &SyncSender<()>) -> Result<()> {
        let mut initial = Some(ready);
        while !self.stop.load(Ordering::Acquire) {
            let options = self
                .test
                .as_ref()
                .map(|t| t.0.clone())
                .unwrap_or_else(settings::get);
            self.session(initial.take(), options)?;
        }
        Ok(())
    }

    // A device switch closes both WASAPI streams before opening new ones.
    // Other settings take effect in place without resetting the jitter buffers.
    fn session(&self, ready: Option<&SyncSender<()>>, mut options: Arc<Settings>) -> Result<()> {
        let format = AudioConfig::new(RATE, 1);
        let mut processor = AudioProcessing::builder()
            .config(processor_config(&options))
            .capture_config(format)
            .render_config(format)
            .build();
        let mut encoder = Encoder::builder(RATE, Channels::Mono, Application::Voip)
            .bitrate(Bitrate::Bits(32_000))
            .packet_loss_perc(5)
            .inband_fec(InbandFec::Enabled)
            .build()?;
        let (events, receiver) = sync_channel(16);
        let (playback, audio) = sync_channel(2);
        let input =
            open_stream(events.clone(), None, &options.input).context("Mikrofon açılamadı")?;
        let output =
            open_stream(events, Some(audio), &options.output).context("Ses çıkışı açılamadı")?;
        output.play()?;
        input.play()?;
        if let Some(ready) = ready {
            ready.send(())?;
        }
        let mut preview = self.test.as_ref().map(|t| Preview::new(t.1.clone()));
        let mut gate = Gate::new();
        let mut loudness = Loudness::default();
        let mut cool_down = 0;

        let mut speakers = HashMap::new();
        let mut gain = 1.0;
        let mut mixed = [0.0; PACKET];
        let mut play_offset = 0;
        let mut capture = [0.0; PACKET];
        let mut muted_frames = 0u32;
        let mut captured = 0;
        let mut render_delay = Duration::ZERO;
        let mut last_input = Instant::now();
        let mut last_output = Instant::now();
        while !self.stop.load(Ordering::Acquire) {
            ensure!(
                last_input.elapsed() < Duration::from_secs(3),
                "Mikrofondan veri gelmiyor"
            );
            ensure!(
                last_output.elapsed() < Duration::from_secs(3),
                "Ses çıkışı yanıt vermiyor"
            );
            match receiver.recv_timeout(Duration::from_millis(30)) {
                Ok(Event::Render(block, delay)) => {
                    last_output = Instant::now();
                    render_delay = delay;
                    let mut rendered = [0.0; FRAME];
                    processor.process_render_f32(&[&block], &mut [&mut rendered])?;
                    if let Some(test) = preview.as_mut() {
                        let mut next = test.render();
                        volume(&mut next, options.output_volume);
                        let _ = playback.try_send(next);
                        continue;
                    }
                    if play_offset == 0 {
                        mixed = self.mix(&mut speakers, &mut gain)?;
                    }
                    let mut next = [0.0; FRAME];
                    next.copy_from_slice(&mixed[play_offset..play_offset + FRAME]);
                    volume(&mut next, options.output_volume);
                    let _ = playback.try_send(next);
                    play_offset = (play_offset + FRAME) % PACKET;
                }
                Ok(Event::Capture(block, delay)) => {
                    last_input = Instant::now();
                    if preview.is_none() {
                        let current = settings::get();
                        if !Arc::ptr_eq(&current, &options) {
                            if current.input != options.input || current.output != options.output {
                                return Ok(());
                            }
                            if current.noise != options.noise || current.echo != options.echo {
                                processor.apply_config(processor_config(&current));
                                gate = Gate::new();
                            }
                            if current.input_volume != options.input_volume
                                || current.noise != options.noise
                                || current.echo != options.echo
                                || current.auto_sensitivity != options.auto_sensitivity
                                || current.sensitivity != options.sensitivity
                            {
                                loudness = Loudness::default();
                            }
                            if current.ptt != options.ptt || current.ptt_key != options.ptt_key {
                                captured = 0;
                                gate = Gate::new();
                                loudness.pause();
                            }
                            options = current;
                        }
                    }
                    let delay_ms = (render_delay + delay).as_millis().min(500) as i32;
                    processor.set_stream_delay_ms(delay_ms)?;
                    let processed = &mut capture[captured..captured + FRAME];
                    processor.process_capture_f32(&[&block], &mut [&mut *processed])?;
                    volume(processed, options.input_volume);
                    if let Some(test) = preview.as_mut() {
                        test.record(processed);
                        continue;
                    }
                    if TESTING.load(Ordering::Acquire) {
                        cool_down = 25;
                    }
                    let talk = !options.ptt
                        || ((1..=254).contains(&options.ptt_key)
                            && unsafe { GetAsyncKeyState(options.ptt_key as i32) } < 0);
                    if self.muted.load(Ordering::Relaxed)
                        && options.crew
                        && processed.iter().any(|x| x.abs() > 0.09)
                    {
                        muted_frames += 1;
                        if muted_frames == 12 {
                            self.muted_peak.store(true, Ordering::Relaxed);
                        }
                        if muted_frames > 500 {
                            muted_frames = 0;
                        }
                    } else {
                        muted_frames = muted_frames.saturating_sub(1);
                    }
                    if self.muted.load(Ordering::Acquire)
                        || !talk
                        || cool_down != 0
                        || options.input_volume == 0
                    {
                        if cool_down != 0 {
                            cool_down -= 1;
                        }
                        gate.hold = 0;
                        loudness.pause();
                        captured = 0;
                        continue;
                    }
                    captured += FRAME;
                    if captured == PACKET {
                        captured = 0;
                        let rms =
                            (capture.iter().map(|s| s * s).sum::<f32>() / PACKET as f32).sqrt();
                        let speaking =
                            gate.active(rms, options.auto_sensitivity, options.sensitivity);
                        if !options.ptt && !speaking {
                            loudness.pause();
                            continue;
                        }
                        let mut packet = [0_u8; 1275];
                        let size = encoder.encode_float(&capture, &mut packet)?;
                        if !self.muted.load(Ordering::Acquire) && !TESTING.load(Ordering::Acquire) {
                            let level = loudness.observe(rms, gate.voiced);
                            let _ =
                                self.outgoing
                                    .try_send((speaking, level, packet[..size].to_vec()));
                        }
                    }
                }
                Ok(Event::Failed(error)) => return Err(error.into()),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => bail!("Ses aygıtları bağlantısı kesildi"),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processing_can_be_changed_mid_call() {
        thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn(check_processing)
            .unwrap()
            .join()
            .unwrap();
    }

    fn check_processing() {
        let mut options = Settings::default();
        let format = AudioConfig::new(RATE, 1);
        let mut processor = AudioProcessing::builder()
            .config(processor_config(&options))
            .capture_config(format)
            .render_config(format)
            .build();
        let mut audio = [0.0; FRAME];
        for (echo, noise) in [(true, false), (false, false), (false, true), (true, true)] {
            options.echo = echo;
            options.noise = noise;
            processor.apply_config(processor_config(&options));
            processor
                .process_render_f32(&[&[0.01; FRAME]], &mut [&mut audio])
                .unwrap();
            processor.set_stream_delay_ms(10).unwrap();
            processor
                .process_capture_f32(&[&[0.05; FRAME]], &mut [&mut audio])
                .unwrap();
            assert!(audio.iter().all(|s| s.is_finite()));
        }
    }

    #[test]
    fn sensitivity_sets_activation_threshold_and_release() {
        let mut gate = Gate::new();
        assert!(!gate.active(0.003, false, 0));
        assert!(gate.active(0.003, false, 100));
        assert!(gate.voiced);
        assert!(gate.active(0.0, false, 100));
        assert!(!gate.voiced, "A held gate is not a new voice sample");
        for _ in 0..11 {
            gate.active(0.0, false, 100);
        }
        assert!(!gate.active(0.0, false, 100));
        for _ in 0..500 {
            gate.active(0.006, true, 50);
        }
        assert!(!gate.active(0.006, true, 50));
        assert!(gate.active(0.08, true, 50));
    }

    #[test]
    fn volume_is_clipped_and_can_silence() {
        let mut data = [-1.0, 0.25, 0.95];
        volume(&mut data, 200);
        assert_eq!(data, [-1.0, 0.5, 1.0]);
        volume(&mut data, 0);
        assert_eq!(data, [0.0; 3]);
    }

    #[test]
    fn local_replay_ignores_microphone_during_playback() {
        let meter = Arc::new(Meter {
            level: AtomicU32::new(0),
            playing: AtomicBool::new(false),
        });
        let mut preview = Preview::new(meter.clone());
        for _ in 0..Preview::COUNT {
            assert_eq!(preview.render(), [0.0; FRAME]);
            preview.record(&[0.25; FRAME]);
        }
        assert!(meter.playing.load(Ordering::Relaxed));
        assert!(meter.level.load(Ordering::Relaxed) > 0);
        for _ in 0..Preview::COUNT {
            preview.record(&[0.8; FRAME]);
            assert_eq!(preview.render(), [0.25; FRAME]);
        }
        assert!(!meter.playing.load(Ordering::Relaxed));
        assert_eq!(preview.render(), [0.0; FRAME]);
    }
}
