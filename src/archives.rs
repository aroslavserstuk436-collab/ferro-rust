//! Repack streams directly. Member paths are never opened on the filesystem.
use std::{
    collections::BTreeMap,
    ffi::{CStr, c_char, c_void},
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr,
    sync::OnceLock,
};

const CHUNK: usize = 256 * 1024;
const MAX_ENTRIES: u64 = 100_000;
const MAX_METADATA: u64 = 96 << 20;
const DIRECTORY: i32 = 0o040000;
const REGULAR: i32 = 0o100000;
const LIMIT: &str = "Архів завеликий для безпечної обробки.";
const BAD: &str = "Не вдалося прочитати архів. Перевірте формат, цілісність і наявність пароля.";
const LINK: &str = "Архів містить посилання або спеціальні файли. Для безпеки обробку зупинено.";
const NAME: &str = "В архіві є небезпечні або несумісні з Windows шляхи.";
const ENCRYPTED: &str = "Захищені паролем архіви не підтримуються.";
const WRITE: &str = "Не вдалося записати архів. Перевірте вільне місце та папку збереження.";
const UNAVAILABLE: &str = "Це перетворення архіву недоступне.";
const TARGETS: &[&str] = &[
    "zip", "7z", "tar", "tar.gz", "tar.bz2", "tar.xz", "tar.zst", "tar.lzma",
];

type Ptr = *mut c_void;
type Callback = unsafe extern "C" fn(Ptr, Ptr, *const u8, usize) -> isize;
type Status = Option<unsafe extern "C" fn(Ptr, Ptr) -> i32>;
type Release = unsafe extern "C" fn(Ptr) -> i32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: Ptr, flags: u32) -> Ptr;
    fn GetProcAddress(module: Ptr, name: *const c_char) -> Ptr;
}

// The Windows component is optional. Keep its reference for the lifetime of
// the process, never load DLLs from the working or input directory.
macro_rules! bindings {
    ($($name:ident: fn($($arg:ty),*) -> $out:ty),* $(,)?) => {
        struct Api { $($name: unsafe extern "C" fn($($arg),*) -> $out),* }
        impl Api {
            fn load() -> Option<Self> {
                let name: Vec<_> = "archiveint.dll\0".encode_utf16().collect();
                unsafe {
                    let module = LoadLibraryExW(name.as_ptr(),ptr::null_mut(),0x800);
                    if module.is_null() { return None; }
                    Some(Self { $($name: {
                        let addr=GetProcAddress(module,concat!("archive_",stringify!($name),"\0").as_ptr().cast());
                        if addr.is_null() {return None;}
                        std::mem::transmute::<Ptr,unsafe extern "C" fn($($arg),*) -> $out>(addr)
                    }),* })
                }
            }
        }
    };
}
bindings! {
    error_string: fn(Ptr)->*const c_char,
    read_new: fn()->Ptr,
    read_free: fn(Ptr)->i32,
    read_close: fn(Ptr)->i32,
    read_open_filename_w: fn(Ptr,*const u16,usize)->i32,
    read_next_header: fn(Ptr,*mut Ptr)->i32,
    read_data: fn(Ptr,*mut u8,usize)->isize,
    filter_bytes: fn(Ptr,i32)->i64,
    read_support_format_zip_seekable: fn(Ptr)->i32,
    read_support_format_tar: fn(Ptr)->i32,
    read_support_format_7zip: fn(Ptr)->i32,
    read_support_format_rar: fn(Ptr)->i32,
    read_support_format_rar5: fn(Ptr)->i32,
    read_support_format_iso9660: fn(Ptr)->i32,
    read_support_format_cab: fn(Ptr)->i32,
    read_support_format_cpio: fn(Ptr)->i32,
    read_support_format_xar: fn(Ptr)->i32,
    read_support_filter_gzip: fn(Ptr)->i32,
    read_support_filter_bzip2: fn(Ptr)->i32,
    read_support_filter_lzma: fn(Ptr)->i32,
    read_support_filter_xz: fn(Ptr)->i32,
    read_support_filter_zstd: fn(Ptr)->i32,
    write_new: fn()->Ptr,
    write_free: fn(Ptr)->i32,
    write_close: fn(Ptr)->i32,
    write_set_bytes_in_last_block: fn(Ptr,i32)->i32,
    write_open: fn(Ptr,Ptr,Status,Callback,Status)->i32,
    write_set_format_zip: fn(Ptr)->i32,
    write_set_options: fn(Ptr,*const c_char)->i32,
    write_set_format_7zip: fn(Ptr)->i32,
    write_set_format_pax_restricted: fn(Ptr)->i32,
    write_add_filter_gzip: fn(Ptr)->i32,
    write_add_filter_bzip2: fn(Ptr)->i32,
    write_add_filter_lzma: fn(Ptr)->i32,
    write_add_filter_xz: fn(Ptr)->i32,
    write_add_filter_zstd: fn(Ptr)->i32,
    write_header: fn(Ptr,Ptr)->i32,
    write_data: fn(Ptr,*const u8,usize)->isize,
    write_finish_entry: fn(Ptr)->i32,
    entry_new: fn()->Ptr,
    entry_free: fn(Ptr)->(),
    entry_pathname_w: fn(Ptr)->*const u16,
    entry_hardlink_w: fn(Ptr)->*const u16,
    entry_symlink_w: fn(Ptr)->*const u16,
    entry_filetype: fn(Ptr)->i32,
    entry_is_encrypted: fn(Ptr)->i32,
    entry_size: fn(Ptr)->i64,
    entry_mtime: fn(Ptr)->i64,
    entry_perm: fn(Ptr)->i32,
    entry_copy_pathname_w: fn(Ptr,*const u16)->(),
    entry_set_size: fn(Ptr,i64)->(),
    entry_set_filetype: fn(Ptr,i32)->(),
    entry_set_perm: fn(Ptr,i32)->(),
    entry_set_mtime: fn(Ptr,i64,i32)->(),
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(Api::load).as_ref()
}
fn canonical(ext: &str) -> &str {
    match ext {
        "tgz" => "tar.gz",
        "tbz" | "tbz2" => "tar.bz2",
        "txz" => "tar.xz",
        "tzst" => "tar.zst",
        "tlz" => "tar.lzma",
        _ => ext,
    }
}
pub fn supported(ext: &str, target: &str) -> bool {
    let ext = canonical(ext);
    ext != target
        && TARGETS.contains(&target)
        && (TARGETS.contains(&ext) || matches!(ext, "rar" | "iso" | "cab" | "cpio" | "xar"))
        && api().is_some()
}

fn safe(raw: &str) -> Result<String, String> {
    if raw.is_empty() || raw.starts_with(['/', '\\']) || raw.encode_utf16().count() > 4096 {
        return Err(NAME.into());
    }
    let mut parts = Vec::new();
    for part in raw
        .split(['/', '\\'])
        .filter(|s| !s.is_empty() && *s != ".")
    {
        let base = part
            .split('.')
            .next()
            .unwrap()
            .trim_end()
            .to_ascii_uppercase();
        let port = base
            .strip_prefix("COM")
            .or_else(|| base.strip_prefix("LPT"));
        if part.ends_with(['.', ' '])
            || part.encode_utf16().count() > 255
            || parts.len() >= 128
            || part.chars().any(|c| c < ' ' || "<>:\"|?*".contains(c))
            || matches!(
                base.as_str(),
                "AUX" | "CON" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
            )
            || matches!(
                port,
                Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
            )
        {
            return Err(NAME.into());
        }
        parts.push(part);
    }
    Ok(parts.join("/"))
}

fn register(names: &mut BTreeMap<String, bool>, name: &str, dir: bool) -> Result<(), String> {
    let key = name.to_uppercase();
    for (index, _) in key.match_indices('/') {
        if names.get(&key[..index]) == Some(&false) {
            return Err(NAME.into());
        }
    }
    if !dir {
        let prefix = format!("{key}/");
        if names
            .range(prefix.clone()..)
            .next()
            .is_some_and(|(s, _)| s.starts_with(&prefix))
        {
            return Err(NAME.into());
        }
    }
    if names.insert(key, dir).is_some() {
        return Err("В архіві є файли з однаковими іменами.".into());
    }
    Ok(())
}

// The seekable ZIP reader indexes the central directory before it returns
// the first header. Bound that allocation up front, including ZIP64 inputs.
fn check_zip(src: &Path) -> Result<(), String> {
    let mut file = File::open(src).map_err(|_| BAD)?;
    let len = file.metadata().map_err(|_| BAD)?.len();
    let mut tail = vec![0; len.min(20 + 22 + u16::MAX as u64) as usize];
    file.seek(SeekFrom::End(-(tail.len() as i64)))
        .and_then(|_| file.read_exact(&mut tail))
        .map_err(|_| BAD)?;
    let end = tail
        .windows(22)
        .rposition(|row| row.starts_with(b"PK\x05\x06"))
        .ok_or(BAD)?;
    let (count, size) = if end >= 20 && tail[end - 20..].starts_with(b"PK\x06\x07") {
        let address = u64::from_le_bytes(tail[end - 12..end - 4].try_into().unwrap());
        let mut record = [0; 56];
        file.seek(SeekFrom::Start(address))
            .and_then(|_| file.read_exact(&mut record))
            .map_err(|_| BAD)?;
        if !record.starts_with(b"PK\x06\x06") {
            return Err(BAD.into());
        }
        (
            u64::from_le_bytes(record[32..40].try_into().unwrap()),
            u64::from_le_bytes(record[40..48].try_into().unwrap()),
        )
    } else {
        let record = &tail[end..];
        (
            u16::from_le_bytes(record[10..12].try_into().unwrap()) as u64,
            u32::from_le_bytes(record[12..16].try_into().unwrap()) as u64,
        )
    };
    if count > MAX_ENTRIES || size > MAX_METADATA {
        return Err(LIMIT.into());
    }
    Ok(())
}

struct Handle(Ptr, Release);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                (self.1)(self.0);
            }
        }
    }
}

// File::create_new guarantees that an existing destination cannot be overwritten.
// The callback is synchronous, and the borrowed File outlives the write handle.
unsafe extern "C" fn write_block(_: Ptr, client: Ptr, data: *const u8, size: usize) -> isize {
    if size == 0 {
        return 0;
    }
    let mut file = unsafe { &*client.cast::<File>() };
    let bytes = unsafe { std::slice::from_raw_parts(data, size) };
    if file.write_all(bytes).is_ok() {
        size as isize
    } else {
        -1
    }
}

impl Api {
    fn read_ok(&self, handle: Ptr, code: i32) -> Result<(), String> {
        if code == 0 {
            return Ok(());
        }
        unsafe {
            let message = (self.error_string)(handle);
            if !message.is_null() {
                let detail = CStr::from_ptr(message)
                    .to_string_lossy()
                    .to_ascii_lowercase();
                if detail.contains("encrypt") || detail.contains("passphrase") {
                    return Err(ENCRYPTED.into());
                }
            }
        }
        Err(BAD.into())
    }
    fn stream(
        &self,
        src: &Path,
        file: &File,
        fmt: &str,
        target: &str,
        progress: &mut dyn FnMut(u8),
    ) -> Result<(), String> {
        let bytes = src.metadata().map_err(|_| BAD)?.len().max(1);
        let mut limit = bytes.saturating_mul(1500).clamp(256 << 20, 32 << 30);
        let input: Vec<_> = src.as_os_str().encode_wide().chain([0]).collect();
        let mut names = BTreeMap::new();
        let mut name_bytes = 0;
        let mut buffer = vec![0u8; CHUNK];
        let mut last = 0;
        // Each reader owns its current header until the next read. The writer
        // receives a fresh header, never untrusted links, xattrs or ACLs.
        unsafe {
            let reader = Handle((self.read_new)(), self.read_free);
            let writer = Handle((self.write_new)(), self.write_free);
            let (r, w) = (reader.0, writer.0);
            if r.is_null() || w.is_null() {
                return Err(LIMIT.into());
            }
            let check = |code| self.read_ok(r, code);
            let written = |code| if code == 0 { Ok(()) } else { Err(WRITE) };
            let source = match fmt {
                "zip" => self.read_support_format_zip_seekable,
                "7z" => self.read_support_format_7zip,
                "rar" => {
                    check((self.read_support_format_rar5)(r))?;
                    self.read_support_format_rar
                }
                "iso" => self.read_support_format_iso9660,
                "cab" => self.read_support_format_cab,
                "cpio" => self.read_support_format_cpio,
                "xar" => self.read_support_format_xar,
                _ => self.read_support_format_tar,
            };
            check(source(r))?;
            let output = match target {
                "zip" => self.write_set_format_zip,
                "7z" => self.write_set_format_7zip,
                _ => self.write_set_format_pax_restricted,
            };
            written(output(w))?;
            if target == "zip" {
                written((self.write_set_options)(
                    w,
                    c"zip:hdrcharset=UTF-8".as_ptr(),
                ))?;
            }
            for (name, read_filter, write_filter) in [
                (
                    "tar.gz",
                    self.read_support_filter_gzip,
                    self.write_add_filter_gzip,
                ),
                (
                    "tar.xz",
                    self.read_support_filter_xz,
                    self.write_add_filter_xz,
                ),
                (
                    "tar.bz2",
                    self.read_support_filter_bzip2,
                    self.write_add_filter_bzip2,
                ),
                (
                    "tar.zst",
                    self.read_support_filter_zstd,
                    self.write_add_filter_zstd,
                ),
                (
                    "tar.lzma",
                    self.read_support_filter_lzma,
                    self.write_add_filter_lzma,
                ),
            ] {
                if name == fmt {
                    check(read_filter(r))?;
                }
                if name == target {
                    written(write_filter(w))?;
                }
            }
            check((self.read_open_filename_w)(r, input.as_ptr(), CHUNK))?;
            written((self.write_set_bytes_in_last_block)(w, 1))?;
            written((self.write_open)(
                w,
                ptr::from_ref(file).cast_mut().cast(),
                None,
                write_block,
                None,
            ))?;
            for count in 1.. {
                let mut entry = ptr::null_mut();
                let code = (self.read_next_header)(r, &mut entry);
                if code == 1 {
                    break;
                }
                check(code)?;
                if count > MAX_ENTRIES {
                    return Err(LIMIT.into());
                }
                if (self.entry_is_encrypted)(entry) != 0 {
                    return Err(ENCRYPTED.into());
                }
                let kind = (self.entry_filetype)(entry);
                if !matches!(kind, DIRECTORY | REGULAR)
                    || !(self.entry_hardlink_w)(entry).is_null()
                    || !(self.entry_symlink_w)(entry).is_null()
                {
                    return Err(LINK.into());
                }
                let dir = kind == DIRECTORY;
                let size = if dir && fmt == "iso" {
                    0
                } else {
                    (self.entry_size)(entry)
                };
                if size < 0 || size as u64 > limit {
                    return Err(LIMIT.into());
                }
                limit -= size as u64;
                let raw = (self.entry_pathname_w)(entry);
                if raw.is_null() {
                    return Err(NAME.into());
                }
                let len = (0..=4096).find(|&i| *raw.add(i) == 0).ok_or(NAME)?;
                let name = safe(
                    &String::from_utf16(std::slice::from_raw_parts(raw, len)).map_err(|_| NAME)?,
                )?;
                if dir && name.is_empty() {
                    continue;
                }
                if name.is_empty() || (dir && size != 0) {
                    return Err(BAD.into());
                }
                name_bytes += name.len() as u64;
                if name_bytes > MAX_METADATA {
                    return Err(LIMIT.into());
                }
                register(&mut names, &name, dir)?;
                let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
                let item = (self.entry_new)();
                if item.is_null() {
                    return Err(LIMIT.into());
                }
                (self.entry_copy_pathname_w)(item, wide.as_ptr());
                (self.entry_set_size)(item, size);
                (self.entry_set_filetype)(item, kind);
                let executable = dir || (self.entry_perm)(entry) & 0o111 != 0;
                (self.entry_set_perm)(item, if executable { 0o755 } else { 0o644 });
                (self.entry_set_mtime)(item, (self.entry_mtime)(entry).clamp(0, 4354819199), 0);
                let status = (self.write_header)(w, item);
                (self.entry_free)(item);
                written(status)?;
                let mut remaining = size;
                while !dir {
                    let n = (self.read_data)(r, buffer.as_mut_ptr(), CHUNK);
                    if n < 0 {
                        check(n as i32)?;
                    }
                    if n == 0 {
                        break;
                    }
                    if n as i64 > remaining {
                        return Err(BAD.into());
                    }
                    if (self.write_data)(w, buffer.as_ptr(), n as usize) != n {
                        return Err(WRITE.into());
                    }
                    remaining -= n as i64;
                    let consumed = (self.filter_bytes)(r, -1).max(0) as u64;
                    let percent = (consumed.saturating_mul(98) / bytes).min(98) as u8;
                    if percent > last {
                        progress(percent);
                        last = percent;
                    }
                }
                if remaining != 0 {
                    return Err(BAD.into());
                }
                written((self.write_finish_entry)(w))?;
            }
            check((self.read_close)(r))?;
            written((self.write_close)(w))?;
        }
        Ok(())
    }
}

pub fn convert(
    src: &Path,
    dst: &Path,
    target: &str,
    progress: &mut dyn FnMut(u8),
) -> Result<String, String> {
    let filename = src
        .file_name()
        .ok_or(BAD)?
        .to_string_lossy()
        .to_ascii_lowercase();
    let ext = filename.rsplit_once('.').map(|(_, s)| s).unwrap_or("");
    let fmt = TARGETS
        .iter()
        .find(|s| filename.ends_with(&format!(".{s}")))
        .copied()
        .unwrap_or(canonical(ext));
    if !supported(fmt, target) {
        return Err(UNAVAILABLE.into());
    }
    let api = api().ok_or(UNAVAILABLE)?;
    if fmt == "zip" {
        check_zip(src)?;
    }
    let file = File::create_new(dst).map_err(|_| WRITE)?;
    let result = api.stream(src, &file, fmt, target, progress);
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(dst);
    }
    result.map(|_| String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

    #[test]
    fn paths() {
        for path in [
            "../outside",
            "a\\..\\b",
            "C:bad",
            "\\net",
            "folder/CON",
            "f:a",
            "bad. ",
            "dir./f",
            "COM¹.txt",
        ] {
            assert!(safe(path).is_err(), "{path}");
        }
        let mut names = BTreeMap::new();
        register(&mut names, "a/b", false).unwrap();
        assert!(register(&mut names, "A", false).is_err());
        assert!(register(&mut names, "A/B/c", false).is_err());
        assert!(register(&mut names, "A/B", false).is_err());
        assert!(!supported("gz", "zip"));
    }

    #[test]
    fn unsafe_zip_entries_leave_no_output() {
        if api().is_none() {
            return;
        }
        let tmp = std::env::temp_dir().join(format!("ferro-safety-{}", std::process::id()));
        fs::create_dir(&tmp).unwrap();
        let src = tmp.join("bad.zip");
        let dst = tmp.join("out.tar");
        for name in ["../outside", "dir/CON.bin", "FiLe", "link"] {
            let mut zip = ZipWriter::new(File::create_new(&src).unwrap());
            let opts = SimpleFileOptions::default();
            zip.start_file("file", opts).unwrap();
            zip.write_all(b"safe").unwrap();
            if name == "link" {
                zip.add_symlink(name, "../target", opts).unwrap();
            } else {
                zip.start_file(name, opts).unwrap();
            }
            zip.finish().unwrap();
            let initial = fs::read(&src).unwrap();
            assert!(convert(&src, &src, "tar", &mut |_| {}).is_err());
            assert!(convert(&src, &dst, "tar", &mut |_| {}).is_err(), "{name}");
            assert!(!dst.exists());
            assert_eq!(fs::read(&src).unwrap(), initial);
            fs::remove_file(&src).unwrap();
        }
        fs::remove_dir(tmp).unwrap();
    }

    #[test]
    fn zip_round_trip() {
        if api().is_none() {
            return;
        }
        let tmp = std::env::temp_dir().join(format!("ferro-archive-{}", std::process::id()));
        fs::create_dir(&tmp).unwrap();
        let src = tmp.join("вхід.zip");
        let mut zip = ZipWriter::new(File::create_new(&src).unwrap());
        let opts = SimpleFileOptions::default();
        let name = "Тека/日本語🍜.txt";
        let data = vec![42; CHUNK + 123];
        zip.add_directory("empty/", opts).unwrap();
        zip.start_file(name, opts).unwrap();
        zip.write_all(&data).unwrap();
        zip.start_file("zero", opts).unwrap();
        zip.finish().unwrap();
        for &target in &TARGETS[1..] {
            let mid = tmp.join(format!("mid.{target}"));
            let dst = tmp.join("result.zip");
            convert(&src, &mid, target, &mut |_| {})
                .unwrap_or_else(|e| panic!("zip -> {target}: {e}"));
            convert(&mid, &dst, "zip", &mut |_| {})
                .unwrap_or_else(|e| panic!("{target} -> zip: {e}"));
            let mut zip = ZipArchive::new(File::open(&dst).unwrap()).unwrap();
            assert_eq!(zip.len(), 3);
            assert!(zip.by_name("empty/").unwrap().is_dir());
            assert_eq!(zip.by_name("zero").unwrap().size(), 0);
            assert_eq!(
                std::io::read_to_string(zip.by_name(name).unwrap())
                    .unwrap()
                    .as_bytes(),
                data
            );
            drop(zip);
            fs::remove_file(dst).unwrap();
            fs::remove_file(mid).unwrap();
        }
        fs::remove_file(src).unwrap();
        fs::remove_dir(tmp).unwrap();
    }
}
