//! Local audio/video conversion. FFmpeg runs in the worker's kill-on-close job.
//! Progress and diagnostics share a pipe so the duration arrives before timestamps.
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

const INPUTS: &str = concat!(
    "mov,mp4,m4a,3gp,3g2,mj2,avi,asf,matroska,webm,mpeg,mpegvideo,mpegts,flv,live_flv,ogg,gif,apng,",
    "jpeg_pipe,png_pipe,mjpeg,dv,mxf,rm,nut,yuv4mpegpipe,h264,hevc,av1,obu,mp3,wav,flac,aac,",
    "aiff,ac3,eac3,amr,amrnb,amrwb,au,ape,caf,wv,tta,dts,mpc,mpc8,tak,voc,dsf,iff"
);
const FAILED: &str =
    "FFmpeg не зміг обробити файл. Перевірте, чи він відтворюється, або виберіть інший формат.";
const MISSING_AUDIO: &str = "У файлі немає аудіодоріжки.";
const MISSING_VIDEO: &str = "Відеодоріжку не знайдено.";
const FIRST_FRAME: &str = "Збережено перший кадр відео.";
const NO_SPACE: &str = "Недостатньо вільного місця на диску.";
const ACCESS: &str = "Немає доступу до файлу або папки збереження.";

fn choice(opts: &Value, key: &str, allowed: &[u64], default: u64) -> u64 {
    opts.get(key)
        .and_then(Value::as_u64)
        .filter(|v| allowed.contains(v))
        .unwrap_or(default)
}

/// Configure the first audio stream only, excluding artwork and other tracks.
fn audio_args(cmd: &mut Command, target: &str, rate: &str) -> bool {
    let enc: &[&str] = match target {
        "mp3" => &["libmp3lame", "-b:a", rate, "-ac", "2", "-ar", "44100"],
        "wav" | "caf" => &["pcm_s16le"],
        "flac" | "mka" => &["flac"],
        "m4a" | "aac" => &["aac", "-b:a", rate],
        "m4r" => &["aac", "-b:a", rate, "-f", "ipod"],
        "ogg" => &["libvorbis", "-q:a", "6", "-ac", "2"],
        "opus" => &["libopus", "-b:a", rate, "-ac", "2", "-ar", "48000"],
        "aiff" | "au" => &["pcm_s16be"],
        "wma" => &["wmav2", "-b:a", rate, "-ac", "2", "-ar", "44100"],
        "ac3" => &["ac3", "-b:a", rate, "-ar", "48000", "-ac", "2"],
        "mp2" => &["mp2", "-b:a", rate, "-ac", "2", "-ar", "44100"],
        "wv" => &["wavpack"],
        _ => return false,
    };
    cmd.args(["-map", "0:a:0", "-vn", "-c:a"]).args(enc);
    true
}

fn video_args(
    cmd: &mut Command,
    target: &str,
    rate: &str,
    height: u64,
    crf: u32,
) -> Result<(), String> {
    cmd.args(["-map", "0:V:0"]); // No attached cover images.
    if matches!(target, "png" | "jpg") {
        cmd.args(["-an", "-frames:v", "1", "-update", "1", "-q:v", "2"]);
        return Ok(());
    }
    if target == "gif" {
        let scale = if height == 0 {
            "scale='min(800,iw)':-1:flags=lanczos".to_owned()
        } else {
            format!(
                "scale='min(800,iw)':'min({height},ih)':force_original_aspect_ratio=decrease:flags=lanczos"
            )
        };
        let filter = format!(
            "fps=12,{scale},split[u][v];[u]palettegen=stats_mode=single[p];[v][p]paletteuse=new=1"
        );
        cmd.args(["-an", "-vf", &filter, "-loop", "0"]);
        return Ok(());
    }

    let pad = "pad=ceil(iw/2)*2:ceil(ih/2)*2";
    let scale = if height == 0 {
        pad.to_owned()
    } else {
        format!("scale=-2:'min(ih,{height})',{pad}")
    };
    cmd.args([
        "-map", "0:a:0?", "-pix_fmt", "yuv420p", "-vf", &scale, "-ac", "2",
    ]);
    match target {
        "mp4" | "m4v" | "mov" | "mkv" | "flv" | "ts" => {
            cmd.args([
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                &crf.to_string(),
                "-c:a",
                "aac",
            ]);
            if matches!(target, "mp4" | "m4v" | "mov") {
                let muxer = if target == "mov" { "mov" } else { "mp4" };
                cmd.args(["-movflags", "+faststart", "-f", muxer]);
            }
        }
        "webm" => {
            cmd.args([
                "-c:v",
                "libvpx-vp9",
                "-crf",
                &(crf + 8).to_string(),
                "-b:v",
                "0",
                "-cpu-used",
                "4",
                "-row-mt",
                "1",
                "-c:a",
                "libopus",
            ]);
        }
        "ogv" => {
            cmd.args(["-c:v", "libtheora", "-q:v", "7", "-c:a", "libvorbis"]);
        }
        "avi" => {
            cmd.args([
                "-c:v",
                "mpeg4",
                "-q:v",
                "3",
                "-c:a",
                "libmp3lame",
                "-ar",
                "44100",
            ]);
        }
        "wmv" => {
            cmd.args(["-c:v", "wmv2", "-q:v", "3", "-c:a", "wmav2", "-ar", "44100"]);
        }
        "mpg" => {
            cmd.args([
                "-c:v",
                "mpeg2video",
                "-r",
                "25",
                "-q:v",
                "3",
                "-c:a",
                "mp2",
                "-ar",
                "44100",
            ]);
        }
        _ => return Err("Для цього файлу формат недоступний.".to_owned()),
    }
    cmd.args(["-b:a", rate, "-threads", "6"]);
    Ok(())
}

fn duration_us(line: &str) -> Option<u64> {
    let value = line.strip_prefix("  Duration: ")?.split(',').next()?;
    let mut parts = value.split(':');
    let hours = parts.next()?.parse::<u64>().ok()?;
    let minutes = parts.next()?.parse::<u64>().ok()?;
    let seconds = parts.next()?.parse::<f64>().ok()?;
    if parts.next().is_some() || minutes >= 60 || !(0.0..60.0).contains(&seconds) {
        return None;
    }
    let total = (hours as f64 * 3600. + minutes as f64 * 60. + seconds) * 1e6;
    let micros = total.round() as u64;
    (micros > 0).then_some(micros)
}

fn percentage(line: &str, duration: u64) -> Option<u8> {
    let t = line
        .strip_prefix("out_time_us=")?
        .trim()
        .parse::<u64>()
        .ok()?;
    // Completion is reported by the host only after a successful exit and rename.
    Some((t.saturating_mul(100).checked_div(duration)?).min(99) as u8)
}

pub fn convert(
    ffmpeg: &Path,
    src: &Path,
    dst: &Path,
    target: &str,
    options: &Value,
    progress: &mut dyn FnMut(u8),
) -> Result<String, String> {
    let quality = options
        .get("quality")
        .and_then(Value::as_u64)
        .filter(|v| (10..=100).contains(v))
        .unwrap_or(90);
    let crf = ((46.0 - quality as f64 * 0.28).round() as u32).clamp(15, 35);
    let height = choice(options, "height", &[0, 360, 480, 720, 1080, 1440, 2160], 0);
    let bitrate = choice(options, "bitrate", &[64, 96, 128, 160, 192, 256, 320], 192);
    let rate = format!("{bitrate}k");
    let mut cmd = Command::new(ffmpeg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    cmd.args([
        "-hide_banner",
        "-nostdin",
        "-n",
        "-nostats",
        "-progress",
        "pipe:2",
        "-abort_on",
        "empty_output",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        INPUTS,
        "-i",
    ])
    .arg(src)
    .args(["-sn", "-dn", "-map_metadata", "-1", "-map_chapters", "-1"]);
    let audio_only = audio_args(&mut cmd, target, &rate);
    if !audio_only {
        video_args(&mut cmd, target, &rate, height, crf)?;
    }

    let mut child = cmd.arg(dst).spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => ACCESS.to_owned(),
        _ => FAILED.to_owned(),
    })?;
    let mut duration = 0;
    let mut last = 0;
    let mut error = FAILED;
    let stderr = child.stderr.take().expect("FFmpeg stderr is piped");
    for input in BufReader::new(stderr).split(b'\n') {
        let Ok(bytes) = input else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(FAILED.to_owned());
        };
        let line = String::from_utf8_lossy(&bytes);
        if duration == 0 {
            duration = duration_us(&line).unwrap_or(0);
        }
        if let Some(next) = percentage(&line, duration) {
            if next > last {
                progress(next);
                last = next;
            }
        }
        if line.contains("No space left") {
            error = NO_SPACE;
        } else if line.contains("Permission denied") {
            error = ACCESS;
        } else if line.contains("matches no streams")
            || line.contains("does not contain any stream")
        {
            error = if audio_only {
                MISSING_AUDIO
            } else {
                MISSING_VIDEO
            };
        }
    }
    if !child.wait().is_ok_and(|status| status.success())
        || !dst.metadata().is_ok_and(|m| m.len() > 0)
    {
        return Err(error.to_owned());
    }
    Ok(if matches!(target, "png" | "jpg") {
        FIRST_FRAME.to_owned()
    } else {
        String::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measured_progress_only() {
        let d = duration_us("  Duration: 01:02:03.45, start: 0.000").unwrap();
        assert_eq!(d, 3_723_450_000);
        assert_eq!(duration_us("  Duration: N/A, bitrate: N/A"), None);
        assert_eq!(duration_us("  Duration: 00:00:00.00"), None);
        assert_eq!(percentage("out_time_us=500000\r", 1_000_000), Some(50));
        assert_eq!(percentage("out_time_us=500000", 0), None);
        assert_eq!(percentage("out_time_us=N/A", d), None);
        assert_eq!(percentage("out_time_us=1030000", 1_000_000), Some(99));
        assert_eq!(percentage("out_time_us=-9200", 1_000_000), None);
    }
}
