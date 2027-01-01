use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait};
use cpal::{Device, SampleRate, SupportedStreamConfig};
pub(crate) const RATE: u32 = 48_000;

// Keep the choice stable if Windows changes its default endpoint.
fn devices(input: bool) -> Result<Vec<(String, Device)>> {
    let host = cpal::default_host();
    let mut result = Vec::new();
    let mut collect = |device: Device| {
        if let Ok(mut name) = device.name()
            && !name.is_empty()
        {
            let base = name.clone();
            let mut index = 1;
            while result.iter().any(|(label, _)| label == &name) {
                index += 1;
                name = format!("{base} ({index})");
            }
            result.push((name, device));
        }
    };
    if input {
        host.input_devices()?.for_each(&mut collect);
    } else {
        host.output_devices()?.for_each(&mut collect);
    }
    Ok(result)
}

pub fn names(input: bool) -> Result<Vec<String>> {
    Ok(devices(input)?.into_iter().map(|(name, _)| name).collect())
}

// Windows'ta CPAL'in varsayılan arka ucu WASAPI'dir.
pub(crate) fn endpoint(input: bool) -> Result<(Device, SupportedStreamConfig)> {
    selected(input, "")
}

pub(crate) fn selected(input: bool, name: &str) -> Result<(Device, SupportedStreamConfig)> {
    let host = cpal::default_host();
    let device = if !name.is_empty() {
        devices(input)?
            .into_iter()
            .find_map(|(label, device)| (label == name).then_some(device))
            .with_context(|| {
                format!("Ses aygıtı bulunamadı ({name}). Ayarlardan başka bir aygıt seç.")
            })?
    } else if input {
        host.default_input_device()
            .context("Varsayılan mikrofon bulunamadı")?
    } else {
        host.default_output_device()
            .context("Varsayılan ses çıkışı bulunamadı")?
    };
    let default = if input {
        device.default_input_config()?
    } else {
        device.default_output_config()?
    };
    if default.sample_rate().0 == RATE {
        return Ok((device, default));
    }

    let supported = if input {
        device
            .supported_input_configs()
            .map(|configs| configs.collect::<Vec<_>>())
    } else {
        device
            .supported_output_configs()
            .map(|configs| configs.collect::<Vec<_>>())
    };
    let config = supported
        .unwrap_or_default()
        .into_iter()
        .filter_map(|range| range.try_with_sample_rate(SampleRate(RATE)))
        .max_by_key(|candidate| {
            (
                candidate.channels() == default.channels(),
                candidate.sample_format() == default.sample_format(),
            )
        })
        .unwrap_or(default);
    Ok((device, config))
}
