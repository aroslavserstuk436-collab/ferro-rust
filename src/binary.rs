//! Streaming byte encodings and single-file ZIP packaging. Archive-to-archive
//! conversions are dispatched separately to preserve the input member paths.
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const INVALID: &str = "Файл містить некоректне кодування.";
const READ_ERROR: &str = "Немає доступу до файлу або папки збереження.";
const WRITE_ERROR: &str = "Неможливо створити файл. Змініть папку збереження.";
const UNKNOWN: &str = "Для цього файлу формат недоступний.";
const NOTE: &str = "Відновлено байти. Розширення BIN можна змінити на початкове, якщо воно відоме.";
const CHUNK: usize = 192 * 1024;
const DIGITS: &[u8; 16] = b"0123456789abcdef";

fn io_error(error: io::Error) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => READ_ERROR,
        io::ErrorKind::StorageFull => "На диску немає вільного місця.",
        io::ErrorKind::NotFound => "Вхідний файл переміщено або видалено.",
        _ => WRITE_ERROR,
    }
    .to_owned()
}

fn hex_digit(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(INVALID.to_owned()),
    }
}

#[derive(Copy, Clone, PartialEq)]
enum Mode {
    Raw,
    ToHex,
    FromHex,
    ToBase64,
    FromBase64,
}

fn transform(
    mut reader: impl Read,
    mut writer: impl Write,
    mode: Mode,
    length: u64,
    progress: &mut dyn FnMut(u8),
) -> Result<(), String> {
    let mut input = vec![0u8; CHUNK + 4];
    let mut output = vec![0u8; CHUNK * 2 + 8];
    let (mut remainder, mut total, mut last_percent) = (0usize, 0u64, 0u8);
    let mut ended = false;
    loop {
        let n = match reader.read(&mut input[remainder..remainder + CHUNK]) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            other => other.map_err(io_error)?,
        };
        let eof = n == 0;
        let mut size = n + remainder;
        if matches!(mode, Mode::FromHex | Mode::FromBase64) {
            let mut j = remainder;
            for i in remainder..size {
                let b = input[i];
                if !b.is_ascii_whitespace() && b != 0x0b {
                    input[j] = b;
                    j += 1;
                }
            }
            size = j;
            if ended && size != 0 {
                return Err(INVALID.into());
            }
        }
        let group = match mode {
            Mode::ToBase64 => 3,
            Mode::FromBase64 => 4,
            Mode::FromHex => 2,
            _ => 1,
        };
        let cut = if eof { size } else { size - size % group };
        let bytes = &input[..cut];
        let written = match mode {
            Mode::ToHex => {
                for (dest, &b) in output.chunks_exact_mut(2).zip(bytes) {
                    dest[0] = DIGITS[(b >> 4) as usize];
                    dest[1] = DIGITS[(b & 15) as usize];
                }
                2 * cut
            }
            Mode::FromHex => {
                if cut % 2 != 0 {
                    return Err(INVALID.into());
                }
                for (dest, pair) in output.iter_mut().zip(bytes.chunks_exact(2)) {
                    *dest = (hex_digit(pair[0])? << 4) | hex_digit(pair[1])?;
                }
                cut / 2
            }
            Mode::ToBase64 => STANDARD
                .encode_slice(bytes, &mut output)
                .map_err(|_| WRITE_ERROR.to_string())?,
            Mode::FromBase64 => {
                if bytes.contains(&b'=') {
                    if cut != size {
                        return Err(INVALID.into());
                    }
                    ended = true;
                }
                let engine = if cut % 4 == 0 {
                    &STANDARD
                } else {
                    &STANDARD_NO_PAD
                };
                engine
                    .decode_slice(bytes, &mut output)
                    .map_err(|_| INVALID.to_string())?
            }
            Mode::Raw => {
                writer.write_all(bytes).map_err(io_error)?;
                0
            }
        };
        if written > 0 {
            writer.write_all(&output[..written]).map_err(io_error)?;
        }
        if eof {
            break;
        }
        input.copy_within(cut..size, 0);
        remainder = size - cut;
        total += n as u64;
        if length != 0 {
            let pct = (total.saturating_mul(100) / length).min(99) as u8;
            if pct > last_percent {
                progress(pct);
                last_percent = pct;
            }
        }
    }
    writer.flush().map_err(io_error)
}

fn pack(
    src: &Path,
    input: File,
    file: File,
    length: u64,
    progress: &mut dyn FnMut(u8),
) -> Result<(), String> {
    let name = src.file_name().and_then(|s| s.to_str()).ok_or(READ_ERROR)?;
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.starts_with("COM") || stem.starts_with("LPT"))
        && matches!(
            &stem[3..],
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
        );
    if name.is_empty()
        || name.ends_with([' ', '.'])
        || reserved
        || name.chars().any(|c| c < ' ' || "/\\<>:\"|?*".contains(c))
    {
        return Err("В архіві є небезпечні або несумісні з Windows шляхи.".into());
    }
    let mut zip = ZipWriter::new(BufWriter::new(file));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(length >= 0xff00_0000);
    zip.start_file(name, options)
        .map_err(|_| WRITE_ERROR.to_string())?;
    transform(input, &mut zip, Mode::Raw, length, progress)?;
    let mut out = zip.finish().map_err(|_| WRITE_ERROR.to_string())?;
    out.flush().map_err(io_error)
}

pub fn convert(
    src: &Path,
    dst: &Path,
    target: &str,
    progress: &mut dyn FnMut(u8),
) -> Result<String, String> {
    let ext = src
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mode = match target {
        "zip" => Mode::Raw,
        "b64" => Mode::ToBase64,
        "hex" => Mode::ToHex,
        "bin" if ext == "hex" => Mode::FromHex,
        "bin" if matches!(ext.as_str(), "b64" | "base64") => Mode::FromBase64,
        _ => return Err(UNKNOWN.into()),
    };
    let input = File::open(src).map_err(io_error)?;
    let len = input.metadata().map_err(io_error)?.len();
    let output = File::create_new(dst).map_err(io_error)?;
    let result = if mode == Mode::Raw {
        pack(src, input, output, len, progress)
    } else {
        transform(input, BufWriter::new(output), mode, len, progress)
    };
    if let Err(err) = result {
        let _ = fs::remove_file(dst);
        return Err(err);
    }
    Ok(if target == "bin" {
        NOTE.into()
    } else {
        String::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(input: &[u8], mode: Mode) -> Result<Vec<u8>, String> {
        let mut data = Vec::new();
        transform(input, &mut data, mode, input.len() as u64, &mut |_| {})?;
        Ok(data)
    }
    #[test]
    fn streams_boundaries_and_whitespace() {
        for n in [0, 1, 2, 3, CHUNK - 1, CHUNK, CHUNK + 2, CHUNK * 3 + 1] {
            let bytes: Vec<u8> = (0..n).map(|i| i as u8).collect();
            let encoded = run(&bytes, Mode::ToBase64).unwrap();
            assert_eq!(encoded, STANDARD.encode(&bytes).as_bytes());
            let wrapped = encoded
                .chunks(73)
                .collect::<Vec<_>>()
                .join(b"\r\n " as &[u8]);
            assert_eq!(run(&wrapped, Mode::FromBase64).unwrap(), bytes);
            let hex = run(&bytes, Mode::ToHex).unwrap();
            assert_eq!(run(&hex, Mode::FromHex).unwrap(), bytes);
        }
        assert_eq!(run(b"aGk", Mode::FromBase64).unwrap(), b"hi");
        assert_eq!(run(b"4A ff", Mode::FromHex).unwrap(), [0x4a, 255]);
    }
    #[test]
    fn rejects_malformed_encodings() {
        for text in ["A", "AA==AA==", "a=bc", "AA?A", "YQ==x"] {
            assert!(run(text.as_bytes(), Mode::FromBase64).is_err());
        }
        for text in ["a", "0g", "1z"] {
            assert!(run(text.as_bytes(), Mode::FromHex).is_err());
        }
    }
}
