//! Real FFmpeg runs. Media is generated with FFmpeg's own test sources, so no fixtures are needed.
//! If FFmpeg is missing the tests report it loudly; with PMH_REQUIRE_FFMPEG=1 (CI) they fail.

use pmh_media::*;
use std::path::{Path, PathBuf};
use std::process::Command;

fn tools() -> Option<Tools> {
    let dir = std::env::var_os("PMH_FFMPEG_DIR").map(PathBuf::from);
    match Tools::locate(dir.as_deref()) {
        Ok(t) => Some(t),
        Err(_) if std::env::var("PMH_REQUIRE_FFMPEG").as_deref() == Ok("1") => {
            panic!("FFmpeg is required (PMH_REQUIRE_FFMPEG=1) but was not found")
        }
        Err(_) => {
            eprintln!("WARNING: FFmpeg not found; FFmpeg integration test did NOT run");
            None
        }
    }
}

fn gen(t: &Tools, args: &[&str], out: &Path) {
    let s = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .arg(out)
        .status()
        .unwrap();
    assert!(s.success(), "generating fixture failed");
}

fn tone(t: &Tools, dir: &Path, name: &str, secs: u32, freq: u32) -> PathBuf {
    let p = dir.join(name);
    gen(
        t,
        &[
            "-f",
            "lavfi",
            "-i",
            &format!("sine=frequency={freq}:duration={secs}"),
        ],
        &p,
    );
    p
}

fn video(t: &Tools, dir: &Path) -> PathBuf {
    let p = dir.join("clip.mp4");
    gen(
        t,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x240:rate=25:duration=4",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=4",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
        &p,
    );
    p
}

fn close(a: Option<u64>, b: u64, tol: u64) -> bool {
    a.map(|a| a.abs_diff(b) <= tol).unwrap_or(false)
}

#[test]
fn inspect_reports_streams_and_duration() {
    let Some(t) = tools() else { return };
    let d = tempfile::tempdir().unwrap();
    let v = video(&t, d.path());
    let p = MediaProcessor::new(t);
    let info = p.inspect(&v).unwrap();
    assert!(info.has_video() && info.has_audio());
    assert!(close(info.duration_ms, 4000, 150), "{:?}", info.duration_ms);
    assert!(matches!(
        p.inspect(&d.path().join("missing.mp4")),
        Err(MediaError::InputMissing(_))
    ));
}

#[test]
fn extracts_audio_without_touching_the_original() {
    let Some(t) = tools() else { return };
    let d = tempfile::tempdir().unwrap();
    let v = video(&t, d.path());
    let before = std::fs::read(&v).unwrap();
    let p = MediaProcessor::new(t);
    let copy = p
        .extract_audio(&v, d.path(), AudioFormat::Copy, 192)
        .unwrap();
    assert_eq!(copy.extension().unwrap(), "m4a", "aac is copied into m4a");
    let mp3 = p
        .extract_audio(&v, d.path(), AudioFormat::Mp3, 128)
        .unwrap();
    let i = p.inspect(&mp3).unwrap();
    assert!(!i.has_video());
    assert_eq!(i.audio_codec(), Some("mp3"));
    assert_eq!(std::fs::read(&v).unwrap(), before, "input unchanged");
    // Second extraction does not overwrite the first.
    let again = p
        .extract_audio(&v, d.path(), AudioFormat::Mp3, 128)
        .unwrap();
    assert_ne!(again, mp3);
}

#[test]
fn precise_trim_is_exact_and_fast_trim_is_close() {
    let Some(t) = tools() else { return };
    let d = tempfile::tempdir().unwrap();
    let a = tone(&t, d.path(), "tone.wav", 10, 440);
    let p = MediaProcessor::new(t);
    let seg = Segment {
        start_ms: 2000,
        end_ms: 5500,
    };
    let precise = p.trim(&a, d.path(), seg, CutMode::Precise, 200).unwrap();
    assert!(close(p.inspect(&precise).unwrap().duration_ms, 3500, 30));
    let fast = p.trim(&a, d.path(), seg, CutMode::Fast, 0).unwrap();
    assert!(close(p.inspect(&fast).unwrap().duration_ms, 3500, 300));
    assert!(p
        .trim(
            &a,
            d.path(),
            Segment {
                start_ms: 20_000,
                end_ms: 21_000
            },
            CutMode::Fast,
            0
        )
        .is_err());
}

#[test]
fn split_exports_each_segment() {
    let Some(t) = tools() else { return };
    let d = tempfile::tempdir().unwrap();
    let a = tone(&t, d.path(), "tone.mp3", 9, 330);
    let p = MediaProcessor::new(t);
    let parts = p
        .split(
            &a,
            d.path(),
            &[
                Segment {
                    start_ms: 0,
                    end_ms: 2000,
                },
                Segment {
                    start_ms: 3000,
                    end_ms: 6000,
                },
                Segment {
                    start_ms: 7000,
                    end_ms: 9000,
                },
            ],
            CutMode::Precise,
            0,
        )
        .unwrap();
    assert_eq!(parts.len(), 3);
    let durs: Vec<_> = parts
        .iter()
        .map(|x| p.inspect(x).unwrap().duration_ms)
        .collect();
    assert!(
        close(durs[0], 2000, 120) && close(durs[1], 3000, 120) && close(durs[2], 2000, 120),
        "{durs:?}"
    );
}

#[test]
fn concatenates_different_formats() {
    let Some(t) = tools() else { return };
    let d = tempfile::tempdir().unwrap();
    let a = tone(&t, d.path(), "a.wav", 2, 440);
    let b = tone(&t, d.path(), "b.mp3", 3, 550);
    let p = MediaProcessor::new(t);
    let out = p
        .concatenate(&[a, b], d.path(), "joined", AudioFormat::M4a, 160)
        .unwrap();
    assert!(close(p.inspect(&out).unwrap().duration_ms, 5000, 200));
    assert!(p
        .concatenate(
            std::slice::from_ref(&out),
            d.path(),
            "x",
            AudioFormat::Mp3,
            128
        )
        .is_err());
}

#[test]
fn transcode_metadata_and_thumbnail() {
    let Some(t) = tools() else { return };
    let d = tempfile::tempdir().unwrap();
    let a = tone(&t, d.path(), "t.wav", 2, 440);
    let v = video(&t, d.path());
    let p = MediaProcessor::new(t);
    let flac = p
        .transcode_audio(&a, d.path(), AudioFormat::Flac, 0)
        .unwrap();
    assert_eq!(p.inspect(&flac).unwrap().audio_codec(), Some("flac"));

    let tagged = p
        .write_metadata(
            &flac,
            d.path(),
            &Metadata {
                title: Some("My Song".into()),
                artist: Some("Me".into()),
                album: None,
            },
        )
        .unwrap();
    let info = p.inspect(&tagged).unwrap();
    assert!(
        info.tags.contains(&("title".into(), "My Song".into())),
        "{:?}",
        info.tags
    );
    assert!(
        p.inspect(&flac)
            .unwrap()
            .tags
            .iter()
            .all(|(k, _)| k != "title"),
        "original keeps its tags"
    );

    let jpg = p.thumbnail(&v, d.path(), 99_000, 160).unwrap();
    assert!(std::fs::metadata(&jpg).unwrap().len() > 500);
    assert!(
        p.thumbnail(&a, d.path(), 0, 160).is_err(),
        "audio has no frames"
    );
}
