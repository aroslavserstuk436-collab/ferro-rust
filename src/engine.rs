use crate::{archives, binary, media, pictures, subtitles};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::LazyLock,
};

pub static CATALOG: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../catalog.json")).expect("catalog"));
pub const INVALID: &str = "Для цього файлу формат недоступний.";
pub const FAILED: &str =
    "Не вдалося обробити файл. Перевірте його вміст або виберіть інший формат.";
pub const WRITE_ERROR: &str = "Неможливо створити файл. Змініть папку збереження.";
pub const MISSING: &str = "Вхідний файл переміщено або видалено.";

pub fn extension(src: &Path) -> String {
    let name = src
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    for (i, _) in name.match_indices('.') {
        let suffix = &name[i + 1..];
        if CATALOG["routes"].get(suffix).is_some() {
            return suffix.to_owned();
        }
    }
    src.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
pub fn allowed(ext: &str, target: &str) -> bool {
    ext != target
        && (matches!(target, "zip" | "b64" | "hex")
            || CATALOG["routes"][ext]
                .as_array()
                .is_some_and(|list| list.iter().any(|s| s == target)))
}

#[derive(Deserialize, Serialize)]
pub struct Task {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub target: String,
    #[serde(default)]
    pub options: Value,
}

fn specialist(task: &Task, runtime: &Path, progress: &mut dyn FnMut(u8)) -> Result<String, String> {
    let mut child = Command::new(runtime.join("python.exe"))
        .args(["-I", "-B", "-X", "utf8", r"engine\main.py"])
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)?;
    let written = serde_json::to_writer(child.stdin.take().unwrap(), task);
    let mut result = Err(FAILED.to_string());
    for line in BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map_while(Result::ok)
    {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(p) = msg["progress"].as_u64() {
            progress(p.min(99) as u8);
        }
        if let Some(err) = msg["error"].as_str() {
            result = Err(err.to_owned());
        } else if msg["done"] == true {
            result = Ok(msg["note"].as_str().unwrap_or_default().to_string());
        }
    }
    let status = child.wait().map_err(|_| FAILED)?;
    written.map_err(|_| FAILED)?;
    if !status.success() && result.is_ok() {
        return Err(FAILED.into());
    }
    result
}

fn convert(task: &Task, progress: &mut dyn FnMut(u8)) -> Result<String, String> {
    let Task {
        src,
        dst,
        target,
        options,
    } = task;
    let ext = extension(src);
    if !src.is_file() {
        return Err(MISSING.into());
    }
    if !allowed(&ext, target) {
        return Err(INVALID.into());
    }
    if dst.try_exists().unwrap_or(true) || !dst.to_string_lossy().ends_with(&format!(".{target}")) {
        return Err(WRITE_ERROR.into());
    }
    let kind = CATALOG["kinds"][&ext].as_str().unwrap_or("");
    let runtime = std::env::current_dir().map_err(|_| FAILED)?;
    let target = target.as_str();
    if matches!(target, "b64" | "hex" | "bin") || (target == "zip" && kind != "archive") {
        return binary::convert(src, dst, target, progress);
    }
    if matches!(kind, "video" | "audio")
        || (matches!(ext.as_str(), "gif" | "apng") && matches!(target, "mp4" | "webm" | "mov"))
    {
        return media::convert(
            &runtime.join("engine/ffmpeg.exe"),
            src,
            dst,
            target,
            options,
            progress,
        );
    }
    if kind == "sub" {
        return subtitles::convert(src, dst, target, progress);
    }
    if kind == "image" && pictures::supported(src, target) {
        return pictures::convert(src, dst, target, options, progress);
    }
    if kind == "archive" && archives::supported(&ext, target) {
        return archives::convert(src, dst, target, progress);
    }
    specialist(task, &runtime, progress)
}

pub fn worker() {
    let mut out = io::stdout().lock();
    let mut send = |m: Value| {
        let _ = writeln!(out, "{m}");
        let _ = out.flush();
    };
    let result = serde_json::from_reader::<_, Task>(io::stdin().lock())
        .map_err(|_| INVALID.to_string())
        .and_then(|task| convert(&task, &mut |p| send(json!({"progress":p}))));
    match result {
        Ok(note) => send(json!({"done":true,"note":note})),
        Err(error) => send(json!({"error":error})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn longest_suffix() {
        assert_eq!(extension(Path::new("Архів.05.TAR.GZ")), "tar.gz");
        assert_eq!(extension(Path::new("тест.PRIV")), "priv");
        assert_eq!(extension(Path::new("LICENSE")), "");
    }
    #[test]
    fn validation() {
        assert!(allowed("mp4", "mp3"));
        assert!(allowed("unknown", "zip"));
        assert!(!allowed("png", "mp3"));
        assert!(!allowed("mp4", "../txt"));
        assert!(!allowed("zip", "zip"));
    }
}
