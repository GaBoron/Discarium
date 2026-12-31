use crate::tags::{self, Fields};
use anyhow::{Context, Result, ensure};
use ebur128::{EbuR128, Mode};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use symphonia::core::{
    audio::SampleBuffer, errors::Error, formats::FormatOptions, io::MediaSourceStream, probe::Hint,
};

#[derive(Deserialize)]
pub struct Source {
    pub path: PathBuf,
    pub stamp: String,
}

#[derive(Serialize, Default)]
pub struct Preview {
    current: Fields,
    loudness: Option<f64>,
    peak: Option<f64>,
    error: Option<String>,
}

#[derive(Serialize)]
pub struct Analysis {
    rows: Vec<Preview>,
    album: Option<(f64, f64)>,
}

fn valid(fields: &Fields) -> bool {
    let Some(gain) = fields.get("trackGain") else {
        return false;
    };
    let gain = gain.trim().to_ascii_lowercase();
    gain.strip_suffix("db")
        .unwrap_or(&gain)
        .trim()
        .parse::<f64>()
        .is_ok_and(f64::is_finite)
        && fields.get("trackPeak").is_some_and(|v| {
            v.trim()
                .parse::<f64>()
                .is_ok_and(|p| p.is_finite() && p > 0.0)
        })
}

fn measure(path: &Path, true_peak: bool, cancelled: &impl Fn() -> bool) -> Result<(EbuR128, f64)> {
    let input = MediaSourceStream::new(Box::new(File::open(path)?), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        hint.with_extension(ext);
    }
    let options = FormatOptions {
        enable_gapless: true,
        ..Default::default()
    };
    let mut format = symphonia::default::get_probe()
        .format(&hint, input, &options, &Default::default())?
        .format;
    let track = format.default_track().context("没有可解码的音轨")?;
    let id = track.id;
    let mut decoder =
        symphonia::default::get_codecs().make(&track.codec_params, &Default::default())?;
    let mode = if true_peak {
        Mode::TRUE_PEAK
    } else {
        Mode::SAMPLE_PEAK
    };
    let mut state = None;
    let mut buffer = None;
    loop {
        ensure!(!cancelled(), "已取消");
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.into()),
        };
        if packet.track_id() != id {
            continue;
        }
        let decoded = decoder.decode(&packet)?;
        let spec = *decoded.spec();
        let channels = spec.channels.count();
        // Avoid applying the default surround weights to an unknown channel layout.
        ensure!((1..=2).contains(&channels), "仅支持单声道或立体声");
        if state.is_none() {
            state = Some((
                spec,
                EbuR128::new(channels as u32, spec.rate, Mode::I | mode)?,
            ));
        }
        let (original, meter) = state.as_mut().unwrap();
        ensure!(spec == *original, "音频参数中途变化");
        let samples =
            buffer.get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        if samples.capacity() < decoded.frames() * channels {
            *samples = SampleBuffer::new(decoded.capacity() as u64, spec);
        }
        samples.copy_interleaved_ref(decoded);
        meter.add_frames_f32(samples.samples())?;
    }
    let (spec, meter) = state.context("没有可解码的音轨")?;
    let mut peak = 0.0_f64;
    for channel in 0..spec.channels.count() as u32 {
        let value = if true_peak {
            meter.true_peak(channel)?
        } else {
            meter.sample_peak(channel)?
        };
        peak = peak.max(value);
    }
    Ok((meter, peak))
}

pub fn analyze(
    sources: &[Source],
    album: bool,
    true_peak: bool,
    skip: bool,
    cancelled: impl Fn() -> bool,
    progress: impl Fn(usize) -> Result<()>,
) -> Result<Analysis> {
    let mut rows = Vec::new();
    let mut meters = Vec::new();
    let mut max_peak = 0.0_f64;
    for source in sources {
        ensure!(!cancelled(), "已取消");
        let mut row = Preview::default();
        let result = (|| -> Result<()> {
            let path = &source.path;
            ensure!(tags::stamp(path)? == source.stamp, "读取时文件已变化");
            row.current = tags::gain_fields(path)?;
            if !album && skip && valid(&row.current) {
                return Ok(());
            }
            let (meter, peak) = measure(path, true_peak, &cancelled)?;
            ensure!(tags::stamp(path)? == source.stamp, "读取时文件已变化");
            let loudness = meter.loudness_global()?;
            ensure!(
                loudness.is_finite() && peak.is_finite() && peak > 0.0,
                "音频太短或响度过低"
            );
            row.loudness = Some(loudness);
            row.peak = Some(peak);
            if album {
                max_peak = max_peak.max(peak);
                meters.push(meter);
            }
            Ok(())
        })();
        if let Err(error) = result {
            row.error = Some(error.to_string());
        }
        rows.push(row);
        progress(rows.len())?;
    }
    ensure!(!cancelled(), "已取消");
    // Apply one relative gate across all tracks, retaining the individual track boundaries.
    let album = if album && !meters.is_empty() && meters.len() == sources.len() {
        Some((EbuR128::loudness_global_multiple(meters.iter())?, max_peak))
    } else {
        None
    };
    Ok(Analysis { rows, album })
}

#[cfg(test)]
#[path = "../../test/replaygain.rs"]
mod tests;
