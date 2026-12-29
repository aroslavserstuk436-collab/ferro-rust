//! Updates use a per-user versioned cache. The initially downloaded EXE is
//! always a working fallback, even if a download is cut short or corrupted.
use crate::{
    github, transport,
    window::{Channel, Event},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use windows::Win32::Security::Cryptography::*;

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const APP: &str = "FERRO-Rust.exe";
const MARKER: &str = "FERRO_STARTED_VERSION";
const BLOCKED: &str = "blocked";
type Result<T> = std::result::Result<T, &'static str>;

fn version(v: &str) -> Option<[u32; 3]> {
    let mut parts = v.split('.');
    let mut numbers = [0u32; 3];
    for n in &mut numbers {
        let s = parts.next()?;
        if s.is_empty()
            || (s.len() > 1 && s.starts_with('0'))
            || !s.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        *n = s.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

#[derive(Serialize, Deserialize, Debug, Clone)]
struct Release {
    version: String,
    id: u64,
    size: u64,
    digest: String,
}

impl Release {
    fn valid(&self) -> bool {
        version(&self.version).is_some()
            && self.id > 0
            && (1_000_000..=512 << 20).contains(&self.size)
            && self.digest.len() == 64
            && self.digest.bytes().all(|c| c.is_ascii_hexdigit())
    }
    fn file(&self, dir: &Path) -> PathBuf {
        dir.join(&self.digest).join(APP)
    }
    fn parse(data: &Value, current: &str) -> Result<Option<Self>> {
        if data["draft"] != false || data["prerelease"] != false {
            return Err("failed");
        }
        let name = data["tag_name"]
            .as_str()
            .and_then(|s| s.strip_prefix('v'))
            .ok_or("failed")?;
        if version(name).ok_or("failed")? <= version(current).ok_or("failed")? {
            return Ok(None);
        }
        let asset = data["assets"]
            .as_array()
            .ok_or("failed")?
            .iter()
            .find(|a| a["name"] == APP && a["state"] == "uploaded")
            .ok_or("failed")?;
        let value = Self {
            version: name.to_owned(),
            id: asset["id"].as_u64().ok_or("failed")?,
            size: asset["size"].as_u64().ok_or(BLOCKED)?,
            digest: asset["digest"]
                .as_str()
                .and_then(|d| d.strip_prefix("sha256:"))
                .ok_or(BLOCKED)?
                .to_ascii_lowercase(),
        };
        if !value.valid() {
            return Err(BLOCKED);
        }
        Ok(Some(value))
    }
    fn verified(&self, path: &Path) -> Result<File> {
        if !self.valid() {
            return Err(BLOCKED);
        }
        let meta = fs::symlink_metadata(path).map_err(|_| BLOCKED)?;
        if meta.file_attributes() & 0x400 != 0 || !meta.is_file() || meta.len() != self.size {
            return Err(BLOCKED);
        }
        // Keep the file open without sharing write or delete until CreateProcess finishes.
        let mut file = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(path)
            .map_err(|_| BLOCKED)?;
        let mut marker = [0; 8];
        file.seek(SeekFrom::End(-8))
            .and_then(|_| file.read_exact(&mut marker))
            .map_err(|_| BLOCKED)?;
        if &marker != b"FERRORS3" {
            return Err(BLOCKED);
        }
        file.rewind().map_err(|_| BLOCKED)?;
        if sha256(&mut file)? != self.digest {
            return Err(BLOCKED);
        }
        Ok(file)
    }
}

fn sha256(reader: &mut impl Read) -> Result<String> {
    struct Hash(BCRYPT_HASH_HANDLE);
    impl Drop for Hash {
        fn drop(&mut self) {
            unsafe {
                let _ = BCryptDestroyHash(self.0);
            }
        }
    }
    let mut h = BCRYPT_HASH_HANDLE::default();
    unsafe {
        BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut h, None, None, 0)
            .ok()
            .map_err(|_| BLOCKED)?;
    }
    let hash = Hash(h);
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|_| BLOCKED)?;
        if n == 0 {
            break;
        }
        unsafe {
            BCryptHashData(hash.0, &buf[..n], 0)
                .ok()
                .map_err(|_| BLOCKED)?;
        }
    }
    let mut out = [0; 32];
    unsafe {
        BCryptFinishHash(hash.0, &mut out, 0)
            .ok()
            .map_err(|_| BLOCKED)?;
    }
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}

fn selected(dir: &Path) -> Option<Release> {
    let path = dir.join("current.json");
    if fs::metadata(&path).ok()?.len() > 4096 {
        return None;
    }
    let release: Release = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    release.valid().then_some(release)
}

pub fn handoff(home: &Path) -> bool {
    if cfg!(feature = "qa") || env::var_os(MARKER).is_some() {
        return false;
    }
    let Some((mut cmd, _lock)) = candidate(home, CURRENT) else {
        return false;
    };
    cmd.args(env::args_os().skip(1)).spawn().is_ok()
}

fn candidate(home: &Path, current: &str) -> Option<(Command, File)> {
    let dir = home.join("Updates");
    let release = selected(&dir)?;
    if version(&release.version)? <= version(current)? {
        return None;
    }
    let path = release.file(&dir);
    let lock = release.verified(&path).ok()?;
    let mut command = Command::new(&path);
    command.env(MARKER, &release.version);
    Some((command, lock))
}

pub fn just_updated(home: &Path) -> bool {
    if env::var(MARKER).as_deref() != Ok(CURRENT) {
        return false;
    }
    let seen = home.join("Updates").join("last-started.txt");
    if fs::read_to_string(&seen).as_deref().ok() == Some(CURRENT) {
        return false;
    }
    let _ = fs::write(&seen, CURRENT);
    true
}

struct PartialFile(PathBuf);
impl Drop for PartialFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
struct Cancellable<'a> {
    file: File,
    cancelled: &'a AtomicBool,
}
impl Write for Cancellable<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(std::io::Error::other("Cancelled"));
        }
        self.file.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

fn stage(
    home: &Path,
    release: &Release,
    token: Option<&str>,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(u8),
) -> Result<()> {
    let dir = home.join("Updates");
    let dest = release.file(&dir);
    let folder = dest.parent().ok_or(BLOCKED)?;
    fs::create_dir_all(folder).map_err(|_| BLOCKED)?;
    let nonce = windows::core::GUID::new().map_err(|_| BLOCKED)?.to_u128();
    if release.verified(&dest).is_err() {
        let temp = PartialFile(folder.join(format!("{nonce:x}.part")));
        let mut sink = Cancellable {
            file: File::create_new(&temp.0).map_err(|_| BLOCKED)?,
            cancelled,
        };
        transport::download(token, release.id, release.size, &mut sink, &mut progress)?;
        sink.file.sync_all().map_err(|_| BLOCKED)?;
        drop(sink);
        release.verified(&temp.0)?;
        if cancelled.load(Ordering::Acquire) {
            return Err("disabled");
        }
        if fs::rename(&temp.0, &dest).is_err() {
            release.verified(&dest)?;
        }
    }
    let _lock = release.verified(&dest)?;
    if cancelled.load(Ordering::Acquire) {
        return Err("disabled");
    }
    let temp = PartialFile(dir.join(format!("{nonce:x}.tmp")));
    let mut file = File::create_new(&temp.0).map_err(|_| BLOCKED)?;
    serde_json::to_writer(&mut file, release).map_err(|_| BLOCKED)?;
    file.sync_all().map_err(|_| BLOCKED)?;
    drop(file);
    if selected(&dir).is_some_and(|r| version(&r.version) > version(&release.version)) {
        return Err("failed");
    }
    fs::rename(&temp.0, dir.join("current.json")).map_err(|_| BLOCKED)?;
    Ok(())
}

fn check(home: &Path, manual: bool, cancelled: &AtomicBool, tx: &Channel) -> Result<Value> {
    let (data, token) = github::latest(home)?;
    let Some(release) = Release::parse(&data, CURRENT)? else {
        return Ok(json!({"type":"update","state":"latest","manual":manual,"version":CURRENT}));
    };
    if cancelled.load(Ordering::Acquire) {
        return Err("disabled");
    }
    let progress = |n: u8| {
        tx.send(Event::Update(json!({"type":"update","state":"downloading","manual":manual,"version":release.version,"percent":n})))
    };
    progress(0);
    stage(home, &release, token.as_deref(), cancelled, progress)?;
    Ok(json!({"type":"update","state":"ready","manual":manual,"version":release.version}))
}

#[derive(Default)]
pub struct Updater {
    running: Option<Arc<AtomicBool>>,
    ready: bool,
}
impl Updater {
    pub fn schedule(&self, events: Channel) {
        if cfg!(feature = "qa") {
            return;
        }
        thread::spawn(move || {
            loop {
                thread::sleep(Duration::from_secs(6 * 60 * 60));
                events.send(Event::PeriodicCheck);
            }
        });
    }
    pub fn start(&mut self, home: &Path, events: Channel, manual: bool) {
        if cfg!(feature = "qa") || self.running.is_some() || self.ready {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.running = Some(cancel.clone());
        let root = home.to_owned();
        events.send(Event::Update(
            json!({"type":"update","state":"checking","manual":manual}),
        ));
        thread::spawn(move || {
            let result = check(&root, manual, &cancel, &events)
                .unwrap_or_else(|code| json!({"type":"update","state":code,"manual":manual}));
            events.send(Event::Update(result));
        });
    }
    pub fn process(&mut self, msg: &Value) -> bool {
        let in_progress = matches!(msg["state"].as_str(), Some("checking" | "downloading"));
        let cancelled = self
            .running
            .as_ref()
            .is_some_and(|c| c.load(Ordering::Acquire));
        if !in_progress {
            self.running = None;
            self.ready = msg["state"] == "ready";
        }
        !cancelled
    }
    pub fn disable(&mut self) -> bool {
        if let Some(c) = &self.running {
            c.store(true, Ordering::Release);
        }
        !self.ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_numeric_versions() {
        assert!(version("3.10.0") > version("3.9.12"));
        for s in ["3.0", "3.1.0-rc1", "3.00.0", "../../x", "3.1.0.1", "+4.0.1"] {
            assert!(version(s).is_none())
        }
    }
    #[test]
    fn metadata_rules() {
        let mut m = json!({"tag_name":"v3.2.0","draft":false,"prerelease":false,"assets":[{"name":APP,"id":345,"state":"uploaded","size":25_000_000,"digest":format!("sha256:{}","a".repeat(64))}]});
        assert!(Release::parse(&m, "3.1.1").unwrap().is_some());
        assert!(Release::parse(&m, "3.2.0").unwrap().is_none());
        assert!(Release::parse(&m, "4.0.0").unwrap().is_none());
        m["draft"] = json!(true);
        assert!(Release::parse(&m, "3.0.0").is_err());
        m["draft"] = json!(false);
        m["assets"][0]["digest"] = json!("sha256:bad");
        assert!(Release::parse(&m, "3.0.0").is_err());
    }
    #[test]
    fn system_hash_matches_known_vector() {
        assert_eq!(
            sha256(&mut &b"abc"[..]).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
    #[test]
    #[ignore = "Downloads the current release with the user's existing GitHub session"]
    fn download_release() {
        let home = std::env::temp_dir().join(format!("ferro-live-{}", std::process::id()));
        fs::create_dir_all(&home).unwrap();
        let (m, tok) = github::latest(&home).unwrap();
        let release = Release::parse(&m, "0.0.0").unwrap().unwrap();
        let mut last = 0;
        stage(
            &home,
            &release,
            tok.as_deref(),
            &AtomicBool::new(false),
            |n| last = n,
        )
        .unwrap();
        let dir = home.join("Updates");
        let saved = selected(&dir).unwrap();
        let path = saved.file(&dir);
        saved.verified(&path).unwrap();
        eprintln!(
            "Verified release {} ({} bytes, download {}%)",
            saved.version, saved.size, last
        );
        // Exercise the next-launch path as an older installation. A worker
        // started without a task returns a JSON error without opening a UI.
        assert!(candidate(&home, &saved.version).is_none());
        {
            let (mut command, _lock) = candidate(&home, "0.0.0").unwrap();
            let response = command.arg("--worker").output().unwrap();
            assert!(response.status.success());
            let event: Value = serde_json::from_slice(&response.stdout).unwrap();
            assert!(event["error"].is_string());
        }
        let mut mismatch = saved.clone();
        mismatch.digest = "0".repeat(64);
        assert!(mismatch.verified(&path).is_err());
        fs::write(&path, b"truncated download").unwrap();
        assert!(candidate(&home, "0.0.0").is_none());
        fs::remove_dir_all(home).unwrap();
    }
}
