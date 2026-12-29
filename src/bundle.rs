use std::{
    env,
    fs::{self, File},
    io::{self, Cursor, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

pub fn home() -> io::Result<PathBuf> {
    #[cfg(feature = "qa")]
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../rust/qa");
    #[cfg(not(feature = "qa"))]
    let path =
        PathBuf::from(env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LOCALAPPDATA"))?)
            .join("FERRO-Rust");
    fs::create_dir_all(&path)?;
    Ok(path)
}

fn complete(path: &Path) -> bool {
    [
        "runtime/python.exe",
        "runtime/engine/main.py",
        "runtime/engine/ffmpeg.exe",
        "runtime/python312.dll",
    ]
    .iter()
    .all(|s| path.join(s).is_file())
}

// pack.py appends a standalone ZIP, its length, a build ID and an 8-byte marker.
// Publish a complete directory atomically even if two windows start together.
pub fn install(home: &Path) -> io::Result<PathBuf> {
    let mut exe = File::open(env::current_exe()?)?;
    let end = exe.seek(SeekFrom::End(-32))?;
    let mut footer = [0; 32];
    exe.read_exact(&mut footer)?;
    let length = u64::from_le_bytes(footer[..8].try_into().unwrap());
    if &footer[24..] != b"FERRORS3"
        || length > end
        || length > 512 << 20
        || !footer[8..24].iter().all(u8::is_ascii_hexdigit)
    {
        #[cfg(feature = "qa")]
        return Ok(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../build/runtime"));
        #[cfg(not(feature = "qa"))]
        return Err(io::Error::other(
            "FERRO-Rust.exe · run pack.py to bundle the runtime",
        ));
    }
    let version = std::str::from_utf8(&footer[8..24]).unwrap();
    let dest = home.join(format!("components-{version}"));
    if !complete(&dest) {
        exe.seek(SeekFrom::Start(end - length))?;
        let mut payload = vec![0; length as usize];
        exe.read_exact(&mut payload)?;
        let mut zip = zip::ZipArchive::new(Cursor::new(payload))?;
        let temp = home.join(format!(
            ".install-{version}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir(&temp)?;
        let result = (|| -> io::Result<()> {
            zip.extract(&temp)?;
            if !complete(&temp) {
                return Err(io::Error::other("Missing conversion components"));
            }
            fs::rename(&temp, &dest)
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&temp);
            if !complete(&dest) {
                result?;
            }
        }
    }
    Ok(dest.join("runtime"))
}
