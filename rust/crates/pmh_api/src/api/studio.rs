//! Media Studio (FFmpeg). Every operation writes new files; inputs are never modified.

use pmh_media::{AudioFormat, CutMode, MediaProcessor, Metadata, Segment, Tools};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct StudioStatus {
    pub available: bool,
    /// FFmpeg version line, or the reason it is unavailable.
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioAudioFormat {
    Mp3,
    M4a,
    Opus,
    Flac,
    Wav,
    Copy,
}

impl From<StudioAudioFormat> for AudioFormat {
    fn from(f: StudioAudioFormat) -> Self {
        match f {
            StudioAudioFormat::Mp3 => AudioFormat::Mp3,
            StudioAudioFormat::M4a => AudioFormat::M4a,
            StudioAudioFormat::Opus => AudioFormat::Opus,
            StudioAudioFormat::Flac => AudioFormat::Flac,
            StudioAudioFormat::Wav => AudioFormat::Wav,
            StudioAudioFormat::Copy => AudioFormat::Copy,
        }
    }
}

#[derive(Debug, Clone)]
pub struct StudioStream {
    pub kind: String,
    pub codec: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct StudioInfo {
    pub duration_ms: Option<u64>,
    pub format: String,
    pub bit_rate: Option<u64>,
    pub has_audio: bool,
    pub has_video: bool,
    pub streams: Vec<StudioStream>,
}

#[derive(Debug, Clone, Copy)]
pub struct StudioSegment {
    pub start_ms: u64,
    pub end_ms: u64,
}

fn processor(ffmpeg_dir: Option<String>) -> Result<MediaProcessor, String> {
    let dir = ffmpeg_dir
        .filter(|d| !d.trim().is_empty())
        .map(PathBuf::from);
    Tools::locate(dir.as_deref())
        .map(MediaProcessor::new)
        .map_err(|e| e.to_string())
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

fn out_dir(input: &str, out_dir: Option<String>) -> PathBuf {
    out_dir
        .filter(|d| !d.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| Path::new(input).parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn s(p: PathBuf) -> String {
    p.to_string_lossy().to_string()
}

pub async fn studio_status(ffmpeg_dir: Option<String>) -> Result<StudioStatus, String> {
    blocking(move || {
        Ok(match processor(ffmpeg_dir) {
            Ok(p) => StudioStatus {
                available: true,
                detail: p.tools().version().unwrap_or_else(|_| "FFmpeg".into()),
            },
            Err(e) => StudioStatus {
                available: false,
                detail: e,
            },
        })
    })
    .await
}

pub async fn studio_inspect(
    ffmpeg_dir: Option<String>,
    input: String,
) -> Result<StudioInfo, String> {
    blocking(move || {
        let i = processor(ffmpeg_dir)?
            .inspect(Path::new(&input))
            .map_err(|e| e.to_string())?;
        Ok(StudioInfo {
            duration_ms: i.duration_ms,
            format: i.format.clone(),
            bit_rate: i.bit_rate,
            has_audio: i.has_audio(),
            has_video: i.has_video(),
            streams: i
                .streams
                .into_iter()
                .map(|x| StudioStream {
                    kind: x.kind,
                    codec: x.codec,
                    width: x.width,
                    height: x.height,
                    sample_rate: x.sample_rate,
                    channels: x.channels,
                })
                .collect(),
        })
    })
    .await
}

pub async fn studio_extract_audio(
    ffmpeg_dir: Option<String>,
    input: String,
    output_dir: Option<String>,
    format: StudioAudioFormat,
    bitrate_kbps: u32,
) -> Result<String, String> {
    blocking(move || {
        let dir = out_dir(&input, output_dir);
        processor(ffmpeg_dir)?
            .extract_audio(Path::new(&input), &dir, format.into(), bitrate_kbps)
            .map(s)
            .map_err(|e| e.to_string())
    })
    .await
}

/// One segment exports a single trimmed file; several export one file each.
pub async fn studio_cut(
    ffmpeg_dir: Option<String>,
    input: String,
    output_dir: Option<String>,
    segments: Vec<StudioSegment>,
    precise: bool,
    fade_ms: u64,
) -> Result<Vec<String>, String> {
    blocking(move || {
        let p = processor(ffmpeg_dir)?;
        let dir = out_dir(&input, output_dir);
        let mode = if precise {
            CutMode::Precise
        } else {
            CutMode::Fast
        };
        let segs: Vec<Segment> = segments
            .iter()
            .map(|x| Segment {
                start_ms: x.start_ms,
                end_ms: x.end_ms,
            })
            .collect();
        if segs.len() == 1 {
            p.trim(Path::new(&input), &dir, segs[0], mode, fade_ms)
                .map(|o| vec![s(o)])
                .map_err(|e| e.to_string())
        } else {
            p.split(Path::new(&input), &dir, &segs, mode, fade_ms)
                .map(|v| v.into_iter().map(s).collect())
                .map_err(|e| e.to_string())
        }
    })
    .await
}

pub async fn studio_concatenate(
    ffmpeg_dir: Option<String>,
    inputs: Vec<String>,
    output_dir: String,
    name: String,
    format: StudioAudioFormat,
    bitrate_kbps: u32,
) -> Result<String, String> {
    blocking(move || {
        let ins: Vec<PathBuf> = inputs.iter().map(PathBuf::from).collect();
        processor(ffmpeg_dir)?
            .concatenate(
                &ins,
                Path::new(&output_dir),
                &name,
                format.into(),
                bitrate_kbps,
            )
            .map(s)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Convert several files; returns one result per input (`Ok` path or error text) so one bad
/// file does not stop the batch.
pub async fn studio_batch_convert(
    ffmpeg_dir: Option<String>,
    inputs: Vec<String>,
    output_dir: Option<String>,
    format: StudioAudioFormat,
    bitrate_kbps: u32,
) -> Result<Vec<String>, String> {
    blocking(move || {
        let p = processor(ffmpeg_dir)?;
        Ok(inputs
            .iter()
            .map(|i| {
                let dir = out_dir(i, output_dir.clone());
                match p.transcode_audio(Path::new(i), &dir, format.into(), bitrate_kbps) {
                    Ok(o) => s(o),
                    Err(e) => format!(
                        "ERROR: {}: {e}",
                        Path::new(i)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(i)
                    ),
                }
            })
            .collect())
    })
    .await
}

pub async fn studio_write_metadata(
    ffmpeg_dir: Option<String>,
    input: String,
    output_dir: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
) -> Result<String, String> {
    blocking(move || {
        let dir = out_dir(&input, output_dir);
        processor(ffmpeg_dir)?
            .write_metadata(
                Path::new(&input),
                &dir,
                &Metadata {
                    title,
                    artist,
                    album,
                },
            )
            .map(s)
            .map_err(|e| e.to_string())
    })
    .await
}

pub async fn studio_thumbnail(
    ffmpeg_dir: Option<String>,
    input: String,
    output_dir: Option<String>,
    at_ms: u64,
) -> Result<String, String> {
    blocking(move || {
        let dir = out_dir(&input, output_dir);
        processor(ffmpeg_dir)?
            .thumbnail(Path::new(&input), &dir, at_ms, 640)
            .map(s)
            .map_err(|e| e.to_string())
    })
    .await
}
