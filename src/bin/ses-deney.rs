#[path = "../device.rs"]
mod device;
#[path = "../lab_devices.rs"]
mod lab_devices;
#[path = "../pipeline.rs"]
mod pipeline;

use anyhow::{Context, Result, bail, ensure};
use std::io::{self, Write};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const RATE: usize = 48_000;
const MODES: [&str; 4] = ["opus", "sonora", "rnnoise", "deepfilter"];

fn prompt(message: &str) -> Result<String> {
    print!("{message} ");
    io::stdout().flush()?;
    let mut line = String::new();
    ensure!(io::stdin().read_line(&mut line)? > 0, "Giriş kapandı");
    Ok(line.trim().to_owned())
}

fn level(samples: &[f32]) -> f32 {
    let energy = samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32;
    10.0 * energy.max(1e-12).log10()
}

fn read_wav(path: &str) -> Result<Vec<f32>> {
    let mut file = hound::WavReader::open(path).context("Ses dosyası açılamadı")?;
    let spec = file.spec();
    ensure!(
        spec.sample_rate == 48000 && spec.channels == 1 && spec.bits_per_sample == 16,
        "48 kHz, tek kanal, 16 bit PCM WAV gerekli"
    );
    ensure!(
        (RATE..=30 * RATE).contains(&(file.duration() as usize)),
        "Dosya 1–30 saniye olmalı"
    );
    file.samples::<i16>()
        .map(|v| Ok(v? as f32 / 32768.0))
        .collect()
}

fn compare(mic: &[f32], playback: Option<&[f32]>) -> Result<()> {
    ensure!(level(mic) > -75.0, "Mikrofondan yeterli sinyal alınamadı");
    let mut modes = MODES;
    let mut seed = SystemTime::now().duration_since(UNIX_EPOCH)?.subsec_nanos() as usize;
    for i in (1..modes.len()).rev() {
        modes.swap(i, seed % (i + 1));
        seed /= i + 1;
    }
    println!("Dört örnek hazırlanıyor…");
    let mut clips = Vec::new();
    for mode in modes {
        clips.push(pipeline::process(mic, playback, 0, mode)?.samples);
    }
    // Match the loudest speech blocks, without amplifying quiet recordings.
    let loudest = |clip: &[f32]| clip.chunks(4800).map(level).fold(-120.0, f32::max);
    let target = clips.iter().map(|c| loudest(c)).fold(0.0, f32::min);
    for clip in &mut clips {
        let gain = 10f32.powf((target - loudest(clip)).max(-6.0) / 20.0);
        clip.iter_mut().for_each(|x| *x *= gain);
    }
    println!("İlk hece, ses doğallığı ve klavye sesini karşılaştırın.");
    loop {
        match prompt("Dinle [1/2/3/4]   Filtreleri göster [s]   Geri [0]")?.as_str() {
            "1" => lab_devices::play(&clips[0])?,
            "2" => lab_devices::play(&clips[1])?,
            "3" => lab_devices::play(&clips[2])?,
            "4" => lab_devices::play(&clips[3])?,
            "s" => {
                for (i, name) in modes.iter().enumerate() {
                    println!("{} — {name}", i + 1);
                }
                println!("opus = filtreler kapalı");
            }
            "0" => return Ok(()),
            _ => continue,
        }
    }
}

fn simulated_echo(reference: &[f32]) -> Vec<f32> {
    let mut mic = vec![0.0; reference.len()];
    for (delay, gain) in [(40, 0.45), (52, 0.12)] {
        for (out, sample) in mic.iter_mut().skip(delay * 48).zip(reference) {
            *out += sample * gain;
        }
    }
    mic
}

fn fixture() -> Vec<f32> {
    // Deterministic, amplitude-modulated broadband signal for repeatable lab tests.
    let mut state = 17_u32;
    let mut last = 0.0;
    (0..RATE * 6)
        .map(|i| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (state as i32) as f32 / i32::MAX as f32;
            last = 0.9 * last + 0.1 * noise;
            last * (0.6 + 0.3 * (i as f32 * 0.0004).sin())
        })
        .collect()
}

fn benchmark(reference: &[f32]) -> Result<()> {
    ensure!(level(reference) > -75.0, "Örnek sessiz");
    let echo = simulated_echo(reference);
    let tail = reference.len() / 2;
    println!("Yapay yankı, 40 ve 52 ms. Son yarıdaki seviye düşüşü ve işlem süresi:");
    for mode in ["opus", "aec", "sonora", "rnnoise", "deepfilter"] {
        let start = Instant::now();
        let result = pipeline::process(&echo, Some(reference), 40, mode)?;
        let out = &result.samples;
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        ensure!(
            out.len() == reference.len() && out.iter().all(|v| v.is_finite()),
            "Geçersiz çıktı"
        );
        println!(
            "{mode:10} {:5.1} dB   {:6.1} ms / {:.1} sn ses   Paket p95 {:.2} ms   20 ms aşımı {}",
            level(&echo[tail..]) - level(&out[tail..]),
            ms,
            reference.len() as f64 / RATE as f64,
            result.packet_p95.as_secs_f64() * 1000.0,
            result.missed_deadlines
        );
    }
    Ok(())
}

fn interactive() -> Result<()> {
    println!(
        "SES   /   Mikrofon deneyi\nKayıt yalnızca bellekte tutulur. Dinleme kayıt bittikten sonra başlar."
    );
    loop {
        println!(
            "\n[1] Mikrofon deneyi (8 sn)\n[2] Ses cihazları\n[3] Yapay yankı testi\n[4] Mikrofon + hoparlör yankısı (8 sn)\n[0] Çıkış"
        );
        let result = match prompt("Seçim")?.as_str() {
            "1" => {
                println!(
                    "Önce klavyeye basın, sonra ‘Sağdan iki kişi geliyor’ deyin. Kayıt başladı…"
                );
                lab_devices::capture(8).and_then(|mic| compare(&mic, None))
            }
            "2" => lab_devices::devices().map(|info| println!("{info}")),
            "3" => benchmark(&fixture()),
            "4" => {
                println!(
                    "Varsayılan hoparlörden konuşma çalın. İlk 4 sn sessiz kalın, sonra siz de konuşun."
                );
                println!("Mikrofon ve bilgisayarda çalan ses 8 saniye boyunca belleğe alınacak.");
                if !prompt("Başlatmak için Enter, geri dönmek için 0")?.is_empty() {
                    continue;
                }
                println!("Kayıt başladı…");
                lab_devices::capture_with_reference(8)
                    .and_then(|(mic, playback)| compare(&mic, Some(&playback)))
            }
            "0" => return Ok(()),
            _ => continue,
        };
        if let Err(error) = result {
            eprintln!("{error:#}");
        }
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => return interactive(),
        [arg] if arg == "--mikrofon" => return interactive(),
        [arg] if arg == "--cihazlar" => println!("{}", lab_devices::devices()?),
        [arg] if arg == "--test" => return benchmark(&fixture()),
        [arg, path] if arg == "--test" => return benchmark(&read_wav(path)?),
        [arg, path] if arg == "--dinle" => return compare(&read_wav(path)?, None),
        _ => bail!("ses-deney.exe [--cihazlar | --test [örnek.wav] | --dinle örnek.wav]"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echo_reduction_preserves_a_local_signal() -> Result<()> {
        let reference = fixture();
        let echo = simulated_echo(&reference);
        let mut double_talk = echo.clone();
        let split = 4 * RATE;
        // An independent local signal starts after the echo filter has adapted.
        let local = &reference[..2 * RATE];
        for (mic, near) in double_talk[split..].iter_mut().zip(local) {
            *mic += near;
        }
        let result = pipeline::process(&double_talk, Some(&reference), 40, "aec")?;
        let before = 2 * RATE..split;
        let reduction = level(&echo[before.clone()]) - level(&result.samples[before]);
        ensure!(reduction > 10.0, "Yankı azalması {reduction:.1} dB");
        let retained = level(&result.samples[split + RATE..]) - level(&local[RATE..]);
        ensure!(retained > -12.0, "Yerel sinyal {retained:.1} dB değişti");
        Ok(())
    }

    #[test]
    fn incomplete_packet_preserves_length_and_bounds() -> Result<()> {
        let samples = fixture();
        let mic = &samples[..RATE + 137];
        for mode in MODES {
            let out = pipeline::process(mic, None, 0, mode)?.samples;
            assert_eq!(out.len(), mic.len(), "{mode}");
            assert!(
                out.iter().all(|x| x.is_finite() && x.abs() <= 1.0),
                "{mode}"
            );
        }
        Ok(())
    }
}
