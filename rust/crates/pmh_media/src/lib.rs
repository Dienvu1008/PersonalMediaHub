//! Media processing through the FFmpeg command-line tools.
//!
//! FFmpeg runs as a child process with an explicit argument list (never through a shell).
//! Outputs are always new files: an existing file, including the input, is never overwritten.

use pmh_domain::filename::sanitize_file_name;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("FFmpeg was not found. Install FFmpeg or set its location in Settings.")]
    FfmpegMissing,
    #[error("The input file does not exist: {0}")]
    InputMissing(String),
    #[error("Invalid request: {0}")]
    Invalid(String),
    #[error("FFmpeg failed: {0}")]
    Failed(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, MediaError>;

/// Located `ffmpeg` and `ffprobe` executables.
#[derive(Debug, Clone)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn runs(p: &Path) -> bool {
    Command::new(p)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

impl Tools {
    /// Search order: explicit directory, directory of the running executable, then PATH.
    pub fn locate(preferred_dir: Option<&Path>) -> Result<Tools> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Some(d) = preferred_dir {
            dirs.push(d.to_path_buf());
        }
        if let Ok(me) = std::env::current_exe() {
            if let Some(d) = me.parent() {
                dirs.push(d.to_path_buf());
                dirs.push(d.join("ffmpeg"));
            }
        }
        for d in dirs {
            let (f, p) = (d.join(exe("ffmpeg")), d.join(exe("ffprobe")));
            if f.is_file() && p.is_file() && runs(&f) {
                return Ok(Tools {
                    ffmpeg: f,
                    ffprobe: p,
                });
            }
        }
        let (f, p) = (PathBuf::from(exe("ffmpeg")), PathBuf::from(exe("ffprobe")));
        if runs(&f) && runs(&p) {
            return Ok(Tools {
                ffmpeg: f,
                ffprobe: p,
            });
        }
        Err(MediaError::FfmpegMissing)
    }

    pub fn version(&self) -> Result<String> {
        let out = Command::new(&self.ffmpeg).arg("-version").output()?;
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .to_string())
    }
}

// ---- inspection ----

#[derive(Debug, Clone, PartialEq)]
pub struct StreamInfo {
    pub index: u32,
    /// `audio`, `video`, `subtitle`, …
    pub kind: String,
    pub codec: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaInfo {
    pub duration_ms: Option<u64>,
    pub format: String,
    pub bit_rate: Option<u64>,
    pub streams: Vec<StreamInfo>,
    pub tags: Vec<(String, String)>,
}

impl MediaInfo {
    pub fn has_audio(&self) -> bool {
        self.streams.iter().any(|s| s.kind == "audio")
    }
    pub fn has_video(&self) -> bool {
        self.streams
            .iter()
            .any(|s| s.kind == "video" && s.codec != "mjpeg" && s.codec != "png")
    }
    pub fn audio_codec(&self) -> Option<&str> {
        self.streams
            .iter()
            .find(|s| s.kind == "audio")
            .map(|s| s.codec.as_str())
    }
}

pub fn parse_probe_json(json: &str) -> Result<MediaInfo> {
    let v: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| MediaError::Failed(format!("unreadable ffprobe output: {e}")))?;
    let fmt = &v["format"];
    let num = |x: &serde_json::Value| -> Option<f64> {
        x.as_str()
            .and_then(|s| s.parse().ok())
            .or_else(|| x.as_f64())
    };
    let streams = v["streams"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|s| StreamInfo {
                    index: s["index"].as_u64().unwrap_or(0) as u32,
                    kind: s["codec_type"].as_str().unwrap_or("").to_string(),
                    codec: s["codec_name"].as_str().unwrap_or("").to_string(),
                    width: s["width"].as_u64().map(|x| x as u32),
                    height: s["height"].as_u64().map(|x| x as u32),
                    sample_rate: num(&s["sample_rate"]).map(|x| x as u32),
                    channels: s["channels"].as_u64().map(|x| x as u32),
                })
                .collect()
        })
        .unwrap_or_default();
    let tags = fmt["tags"]
        .as_object()
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.to_ascii_lowercase(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();
    Ok(MediaInfo {
        duration_ms: num(&fmt["duration"]).map(|d| (d * 1000.0).round() as u64),
        format: fmt["format_name"].as_str().unwrap_or("").to_string(),
        bit_rate: num(&fmt["bit_rate"]).map(|b| b as u64),
        streams,
        tags,
    })
}

// ---- requests ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioFormat {
    Mp3,
    M4a,
    Opus,
    Flac,
    Wav,
    /// Keep the original audio stream without re-encoding (when the container allows it).
    Copy,
}

impl AudioFormat {
    fn ext(&self, source_codec: Option<&str>) -> &'static str {
        match self {
            AudioFormat::Mp3 => "mp3",
            AudioFormat::M4a => "m4a",
            AudioFormat::Opus => "opus",
            AudioFormat::Flac => "flac",
            AudioFormat::Wav => "wav",
            AudioFormat::Copy => match source_codec {
                Some("mp3") => "mp3",
                Some("aac") | Some("alac") => "m4a",
                Some("opus") => "opus",
                Some("vorbis") => "ogg",
                Some("flac") => "flac",
                Some(c) if c.starts_with("pcm_") => "wav",
                _ => "mka",
            },
        }
    }

    fn codec_args(&self, bitrate_kbps: u32) -> Vec<String> {
        let b = format!("{}k", bitrate_kbps.clamp(32, 512));
        match self {
            AudioFormat::Mp3 => vec!["-c:a".into(), "libmp3lame".into(), "-b:a".into(), b],
            AudioFormat::M4a => vec!["-c:a".into(), "aac".into(), "-b:a".into(), b],
            AudioFormat::Opus => vec!["-c:a".into(), "libopus".into(), "-b:a".into(), b],
            AudioFormat::Flac => vec!["-c:a".into(), "flac".into()],
            AudioFormat::Wav => vec!["-c:a".into(), "pcm_s16le".into()],
            AudioFormat::Copy => vec!["-c:a".into(), "copy".into()],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutMode {
    /// Stream copy: instant and lossless, but cuts snap to the nearest keyframe/frame boundary.
    Fast,
    /// Re-encode: exact cut points, takes longer, re-compresses the audio.
    Precise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub start_ms: u64,
    pub end_ms: u64,
}

impl Segment {
    fn validate(&self, duration_ms: Option<u64>) -> Result<()> {
        if self.end_ms <= self.start_ms {
            return Err(MediaError::Invalid(
                "the end of a segment must be after its start".into(),
            ));
        }
        if let Some(d) = duration_ms {
            if self.start_ms >= d {
                return Err(MediaError::Invalid(
                    "a segment starts after the end of the file".into(),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default)]
pub struct Metadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

fn secs(ms: u64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

/// A unique path in `dir` built from `stem` + `suffix` + `.ext`; never an existing file.
pub fn unique_output(dir: &Path, stem: &str, suffix: &str, ext: &str) -> PathBuf {
    let base = sanitize_file_name(&format!("{stem}{suffix}"));
    let mut p = dir.join(format!("{base}.{ext}"));
    let mut n = 1;
    while p.exists() {
        p = dir.join(format!("{base} ({n}).{ext}"));
        n += 1;
    }
    p
}

fn stem_of(p: &Path) -> String {
    p.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output")
        .to_string()
}

fn ext_of(p: &Path) -> String {
    p.extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mka")
        .to_ascii_lowercase()
}

fn metadata_args(m: &Metadata) -> Vec<String> {
    let mut a = Vec::new();
    for (k, v) in [
        ("title", &m.title),
        ("artist", &m.artist),
        ("album", &m.album),
    ] {
        if let Some(v) = v {
            // Control characters would corrupt tag blocks.
            let clean: String = v.chars().filter(|c| !c.is_control()).collect();
            a.push("-metadata".into());
            a.push(format!("{k}={clean}"));
        }
    }
    a
}

/// Media processing operations. Every method returns the path(s) of the new file(s).
pub struct MediaProcessor {
    tools: Tools,
}

impl MediaProcessor {
    pub fn new(tools: Tools) -> Self {
        Self { tools }
    }

    pub fn tools(&self) -> &Tools {
        &self.tools
    }

    fn check_input(input: &Path) -> Result<()> {
        if !input.is_file() {
            return Err(MediaError::InputMissing(input.display().to_string()));
        }
        Ok(())
    }

    fn run(&self, args: &[String], output: &Path) -> Result<()> {
        // -n: refuse to overwrite. -nostdin: never wait for input. -hide_banner: shorter logs.
        let out = Command::new(&self.tools.ffmpeg)
            .args(["-hide_banner", "-nostdin", "-n", "-loglevel", "error"])
            .args(args)
            .arg(output)
            .stdin(Stdio::null())
            .output()?;
        if !out.status.success() {
            let _ = std::fs::remove_file(output); // partial output, never the input
            let err = String::from_utf8_lossy(&out.stderr);
            let last = err
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("unknown error");
            return Err(MediaError::Failed(last.chars().take(300).collect()));
        }
        if !output.is_file() {
            return Err(MediaError::Failed("no output file was produced".into()));
        }
        Ok(())
    }

    pub fn inspect(&self, input: &Path) -> Result<MediaInfo> {
        Self::check_input(input)?;
        let out = Command::new(&self.tools.ffprobe)
            .args([
                "-v",
                "error",
                "-print_format",
                "json",
                "-show_format",
                "-show_streams",
            ])
            .arg(input)
            .stdin(Stdio::null())
            .output()?;
        if !out.status.success() {
            return Err(MediaError::Failed(
                String::from_utf8_lossy(&out.stderr)
                    .trim()
                    .chars()
                    .take(300)
                    .collect(),
            ));
        }
        parse_probe_json(&String::from_utf8_lossy(&out.stdout))
    }

    /// Extract the audio track of a (video) file into a new audio file.
    pub fn extract_audio(
        &self,
        input: &Path,
        out_dir: &Path,
        format: AudioFormat,
        bitrate_kbps: u32,
    ) -> Result<PathBuf> {
        let info = self.inspect(input)?;
        if !info.has_audio() {
            return Err(MediaError::Invalid("this file has no audio track".into()));
        }
        let ext = format.ext(info.audio_codec());
        let out = unique_output(out_dir, &stem_of(input), " (audio)", ext);
        let mut args: Vec<String> = vec![
            "-i".into(),
            input.display().to_string(),
            "-vn".into(),
            "-sn".into(),
        ];
        args.extend(format.codec_args(bitrate_kbps));
        self.run(&args, &out)?;
        Ok(out)
    }

    fn cut_args(
        input: &Path,
        seg: Segment,
        mode: CutMode,
        fade_ms: u64,
        reencode: AudioFormat,
        bitrate: u32,
        audio_only: bool,
    ) -> Vec<String> {
        let mut a: Vec<String> = Vec::new();
        let len = seg.end_ms - seg.start_ms;
        match mode {
            // Input seeking is fast and, for stream copy, lands on a keyframe.
            CutMode::Fast => {
                a.extend([
                    "-ss".into(),
                    secs(seg.start_ms),
                    "-i".into(),
                    input.display().to_string(),
                    "-t".into(),
                    secs(len),
                ]);
                a.extend([
                    "-map".into(),
                    "0".into(),
                    "-c".into(),
                    "copy".into(),
                    "-avoid_negative_ts".into(),
                    "make_zero".into(),
                ]);
            }
            CutMode::Precise => {
                a.extend([
                    "-i".into(),
                    input.display().to_string(),
                    "-ss".into(),
                    secs(seg.start_ms),
                    "-t".into(),
                    secs(len),
                ]);
                if audio_only {
                    a.push("-vn".into());
                }
                if fade_ms > 0 {
                    let f = (fade_ms.min(len / 2)) as f64 / 1000.0;
                    let out_start = len as f64 / 1000.0 - f;
                    a.extend([
                        "-af".into(),
                        format!("afade=t=in:st=0:d={f:.3},afade=t=out:st={out_start:.3}:d={f:.3}"),
                    ]);
                }
                a.extend(reencode.codec_args(bitrate));
            }
        }
        a
    }

    /// Cut one segment into a new file. Fast mode keeps the original format; Precise
    /// re-encodes (to `reencode`, or the source format family when `Copy` is given).
    pub fn trim(
        &self,
        input: &Path,
        out_dir: &Path,
        seg: Segment,
        mode: CutMode,
        fade_ms: u64,
    ) -> Result<PathBuf> {
        let info = self.inspect(input)?;
        seg.validate(info.duration_ms)?;
        let (ext, codec) = self.output_kind(input, &info, mode);
        let out = unique_output(
            out_dir,
            &stem_of(input),
            &format!(" ({}-{})", clock(seg.start_ms), clock(seg.end_ms)),
            &ext,
        );
        let args = Self::cut_args(input, seg, mode, fade_ms, codec, 192, !info.has_video());
        self.run(&args, &out)?;
        Ok(out)
    }

    /// Precise re-encodes audio-only sources to a sensible codec for their container.
    fn output_kind(&self, input: &Path, info: &MediaInfo, mode: CutMode) -> (String, AudioFormat) {
        let ext = ext_of(input);
        if mode == CutMode::Fast || info.has_video() {
            return (ext, AudioFormat::M4a);
        }
        let fmt = match ext.as_str() {
            "mp3" => AudioFormat::Mp3,
            "flac" => AudioFormat::Flac,
            "wav" => AudioFormat::Wav,
            "opus" | "ogg" => AudioFormat::Opus,
            _ => AudioFormat::M4a,
        };
        let ext = match fmt {
            AudioFormat::Opus => "opus".to_string(),
            AudioFormat::M4a => "m4a".to_string(),
            _ => ext,
        };
        (ext, fmt)
    }

    /// Export each segment as its own file.
    pub fn split(
        &self,
        input: &Path,
        out_dir: &Path,
        segments: &[Segment],
        mode: CutMode,
        fade_ms: u64,
    ) -> Result<Vec<PathBuf>> {
        if segments.is_empty() {
            return Err(MediaError::Invalid("choose at least one segment".into()));
        }
        let info = self.inspect(input)?;
        for s in segments {
            s.validate(info.duration_ms)?;
        }
        let (ext, codec) = self.output_kind(input, &info, mode);
        let mut outs = Vec::new();
        for (i, s) in segments.iter().enumerate() {
            let out = unique_output(
                out_dir,
                &stem_of(input),
                &format!(" (part {})", i + 1),
                &ext,
            );
            let args = Self::cut_args(input, *s, mode, fade_ms, codec, 192, !info.has_video());
            if let Err(e) = self.run(&args, &out) {
                // Leave already exported parts: they are valid, separate files.
                return Err(e);
            }
            outs.push(out);
        }
        Ok(outs)
    }

    /// Join audio files into one, re-encoding to `format` (works across different source codecs).
    pub fn concatenate(
        &self,
        inputs: &[PathBuf],
        out_dir: &Path,
        name: &str,
        format: AudioFormat,
        bitrate_kbps: u32,
    ) -> Result<PathBuf> {
        if inputs.len() < 2 {
            return Err(MediaError::Invalid(
                "choose at least two files to join".into(),
            ));
        }
        for i in inputs {
            let info = self.inspect(i)?;
            if !info.has_audio() {
                return Err(MediaError::Invalid(format!("{} has no audio", i.display())));
            }
        }
        let format = if format == AudioFormat::Copy {
            AudioFormat::M4a
        } else {
            format
        };
        let out = unique_output(out_dir, name, "", format.ext(None));
        let mut args: Vec<String> = Vec::new();
        for i in inputs {
            args.extend(["-i".into(), i.display().to_string()]);
        }
        let labels: String = (0..inputs.len()).map(|i| format!("[{i}:a:0]")).collect();
        args.extend([
            "-filter_complex".into(),
            format!("{labels}concat=n={}:v=0:a=1[out]", inputs.len()),
            "-map".into(),
            "[out]".into(),
        ]);
        args.extend(format.codec_args(bitrate_kbps));
        self.run(&args, &out)?;
        Ok(out)
    }

    /// Convert to another audio format. Video inputs keep only their audio.
    pub fn transcode_audio(
        &self,
        input: &Path,
        out_dir: &Path,
        format: AudioFormat,
        bitrate_kbps: u32,
    ) -> Result<PathBuf> {
        let info = self.inspect(input)?;
        if !info.has_audio() {
            return Err(MediaError::Invalid("this file has no audio track".into()));
        }
        let out = unique_output(out_dir, &stem_of(input), "", format.ext(info.audio_codec()));
        let mut args: Vec<String> = vec![
            "-i".into(),
            input.display().to_string(),
            "-vn".into(),
            "-map_metadata".into(),
            "0".into(),
        ];
        args.extend(format.codec_args(bitrate_kbps));
        self.run(&args, &out)?;
        Ok(out)
    }

    /// Write a copy with new tags (stream copy, no quality loss). The original is unchanged.
    pub fn write_metadata(&self, input: &Path, out_dir: &Path, meta: &Metadata) -> Result<PathBuf> {
        Self::check_input(input)?;
        let out = unique_output(out_dir, &stem_of(input), " (tagged)", &ext_of(input));
        let mut args: Vec<String> = vec![
            "-i".into(),
            input.display().to_string(),
            "-map".into(),
            "0".into(),
            "-c".into(),
            "copy".into(),
            "-map_metadata".into(),
            "0".into(),
        ];
        args.extend(metadata_args(meta));
        self.run(&args, &out)?;
        Ok(out)
    }

    /// JPEG frame from a video at `at_ms` (clamped into the file).
    pub fn thumbnail(
        &self,
        input: &Path,
        out_dir: &Path,
        at_ms: u64,
        width: u32,
    ) -> Result<PathBuf> {
        let info = self.inspect(input)?;
        if !info.has_video() {
            return Err(MediaError::Invalid("this file has no video".into()));
        }
        let at = info
            .duration_ms
            .map(|d| at_ms.min(d.saturating_sub(100)))
            .unwrap_or(at_ms);
        let out = unique_output(out_dir, &stem_of(input), " (thumbnail)", "jpg");
        let args: Vec<String> = vec![
            "-ss".into(),
            secs(at),
            "-i".into(),
            input.display().to_string(),
            "-frames:v".into(),
            "1".into(),
            "-vf".into(),
            format!("scale={}:-2", width.clamp(64, 1920)),
            "-q:v".into(),
            "3".into(),
        ];
        self.run(&args, &out)?;
        Ok(out)
    }
}

/// `m:ss` / `h:mm:ss` with `.` replaced so it is safe in a file name.
fn clock(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}h{m:02}m{sec:02}s")
    } else {
        format!("{m}m{sec:02}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffprobe_json() {
        let j = r#"{"streams":[{"index":0,"codec_type":"video","codec_name":"h264","width":640,"height":360},
            {"index":1,"codec_type":"audio","codec_name":"aac","sample_rate":"44100","channels":2}],
            "format":{"format_name":"mov,mp4,m4a","duration":"12.345","bit_rate":"128000","tags":{"TITLE":"Hi"}}}"#;
        let i = parse_probe_json(j).unwrap();
        assert_eq!(i.duration_ms, Some(12345));
        assert!(i.has_video() && i.has_audio());
        assert_eq!(i.audio_codec(), Some("aac"));
        assert_eq!(i.streams[1].sample_rate, Some(44100));
        assert_eq!(i.tags, vec![("title".into(), "Hi".into())]);
        assert!(parse_probe_json("nope").is_err());
    }

    #[test]
    fn cover_art_is_not_video() {
        let j = r#"{"streams":[{"index":0,"codec_type":"audio","codec_name":"mp3"},{"index":1,"codec_type":"video","codec_name":"mjpeg"}],"format":{}}"#;
        assert!(!parse_probe_json(j).unwrap().has_video());
    }

    #[test]
    fn unique_output_never_returns_existing_files() {
        let d = tempfile::tempdir().unwrap();
        let a = unique_output(d.path(), "song", " (audio)", "mp3");
        std::fs::write(&a, b"x").unwrap();
        let b = unique_output(d.path(), "song", " (audio)", "mp3");
        assert_ne!(a, b);
        assert!(b.to_string_lossy().ends_with("song (audio) (1).mp3"));
        let evil = unique_output(d.path(), "../../x", "", "mp3");
        assert_eq!(evil.parent().unwrap(), d.path());
    }

    #[test]
    fn segments_are_validated() {
        assert!(Segment {
            start_ms: 5,
            end_ms: 5
        }
        .validate(None)
        .is_err());
        assert!(Segment {
            start_ms: 10_000,
            end_ms: 12_000
        }
        .validate(Some(9_000))
        .is_err());
        assert!(Segment {
            start_ms: 0,
            end_ms: 1
        }
        .validate(Some(9_000))
        .is_ok());
    }

    #[test]
    fn fast_cut_uses_stream_copy_and_precise_reencodes_with_fades() {
        let p = Path::new("in.mp3");
        let seg = Segment {
            start_ms: 1500,
            end_ms: 4000,
        };
        let fast =
            MediaProcessor::cut_args(p, seg, CutMode::Fast, 500, AudioFormat::Mp3, 192, true);
        assert!(fast.windows(2).any(|w| w[0] == "-c" && w[1] == "copy"));
        assert_eq!(fast[..2], ["-ss".to_string(), "1.500".to_string()]);
        assert!(
            !fast.iter().any(|a| a.contains("afade")),
            "no filters in stream copy"
        );
        let precise =
            MediaProcessor::cut_args(p, seg, CutMode::Precise, 500, AudioFormat::Mp3, 192, true);
        assert!(precise.iter().any(|a| a == "libmp3lame"));
        let af = precise.iter().find(|a| a.contains("afade")).unwrap();
        assert!(af.contains("afade=t=out:st=2.000:d=0.500"), "{af}");
    }

    #[test]
    fn metadata_strips_control_characters() {
        let a = metadata_args(&Metadata {
            title: Some("A\nB\u{0}C".into()),
            ..Default::default()
        });
        assert_eq!(a, vec!["-metadata".to_string(), "title=ABC".to_string()]);
    }

    #[test]
    fn clock_labels_are_file_name_safe() {
        assert_eq!(clock(65_000), "1m05s");
        assert_eq!(clock(3_725_000), "1h02m05s");
    }
}
