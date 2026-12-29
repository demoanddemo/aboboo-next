//! T-101b / ARCH §6: compare first import and repeated headless opens.
//! Default: synthetic 30-minute WAV. Use --mp3-30 or --mp3-60 for silent
//! MP3 fixtures, or pass a local path for a real recording.
//! The database and caches are isolated from the user's workspace.
use el_app::AppService;
use std::{
    fmt::Write as _,
    io::Write as _,
    path::{Path, PathBuf},
    time::Instant,
};

fn fixture(dir: &Path, mp3_minutes: Option<usize>) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = if let Some(minutes) = mp3_minutes {
        // MPEG-1 Layer III stereo, 128 kbit/s, 48 kHz. 2500 silent
        // frames of 1152 samples each give exactly one minute of silence.
        let path = dir.join("lesson.mp3");
        let mut frame = [0_u8; 384];
        frame[..4].copy_from_slice(&[0xff, 0xfb, 0x94, 0]);
        let minute = frame.repeat(2500);
        let mut file = std::fs::File::create(&path)?;
        for _ in 0..minutes {
            file.write_all(&minute)?;
        }
        path
    } else {
        let path = dir.join("lesson.wav");
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 44_100,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )?;
        for n in 0..(44_100 * 60 * 30) {
            writer.write_sample(if n % 100 < 50 { 1200_i16 } else { -1200_i16 })?;
        }
        writer.finalize()?;
        path
    };
    let mut lines = String::new();
    for n in 0..mp3_minutes.unwrap_or(30) * 20 {
        writeln!(lines, "[{:02}:{:02}.00]Sentence {n}", n / 20, n % 20 * 3)?;
    }
    std::fs::write(path.with_extension("lrc"), lines)?;
    Ok(path)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let media = match std::env::args_os().nth(1) {
        None => fixture(dir.path(), None)?,
        Some(arg) if arg == "--mp3-30" => fixture(dir.path(), Some(30))?,
        Some(arg) if arg == "--mp3-60" => fixture(dir.path(), Some(60))?,
        Some(arg) => PathBuf::from(arg),
    };
    let mut app = AppService::new(dir.path().join("data"))?;
    for round in 0..6 {
        let start = Instant::now();
        let ws = app.open_media(&media, true)?;
        println!(
            "round={round} elapsed_ms={} duration_ms={} segments={}",
            start.elapsed().as_millis(),
            ws.duration_ms,
            ws.segments.len()
        );
    }
    Ok(())
}
