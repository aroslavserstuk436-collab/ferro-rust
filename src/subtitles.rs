//! Timed text conversion. Normalize times to integer milliseconds before rendering.
use encoding_rs::{UTF_16BE, UTF_16LE, WINDOWS_1251};
use regex::{Captures, Regex};
use roxmltree::{Document, Node};
use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;
use std::sync::LazyLock;

const MAX_TEXT: usize = 24 << 20;
const MAX_CUES: usize = 100_000;
const MAX_MS: u64 = 36_000_000_000;
const TOO_BIG: &str = "Файл субтитрів завеликий для обробки.";
const INVALID: &str = "Не вдалося прочитати часові мітки субтитрів. Перевірте формат файлу.";
const ENCODING: &str = "Збережіть субтитри в кодуванні UTF-8 або UTF-16.";
const ACCESS: &str = "Немає доступу до файлу або папки збереження.";
const UNSUPPORTED: &str = "Таке перетворення субтитрів недоступне.";
const TARGETS: &[&str] = &["srt", "vtt", "ass", "ssa", "sbv", "ttml", "lrc", "txt"];
type Parsed<T> = Result<T, &'static str>;

macro_rules! re {
    ($expr:expr) => {{
        static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new($expr).expect("subtitle regex"));
        &*RE
    }};
}
macro_rules! ts {
    () => {
        r"(?:[0-9]{1,5}:)?[0-9]{1,2}:[0-9]{2}(?:[.,][0-9]{1,3})?"
    };
}

fn decode(bytes: &[u8]) -> Parsed<String> {
    let (encoding, body) = match bytes {
        [0xff, 0xfe, rest @ ..] => (UTF_16LE, rest),
        [0xfe, 0xff, rest @ ..] => (UTF_16BE, rest),
        _ => {
            if let Ok(s) = std::str::from_utf8(bytes) {
                return Ok(s.trim_start_matches('\u{feff}').to_string());
            }
            (WINDOWS_1251, bytes)
        }
    };
    encoding
        .decode_without_bom_handling_and_without_replacement(body)
        .map(|s| s.into_owned())
        .ok_or(ENCODING)
}

fn load(path: &Path) -> Parsed<String> {
    let file = File::open(path).map_err(|_| ACCESS)?;
    if file.metadata().map_err(|_| ACCESS)?.len() > MAX_TEXT as u64 {
        return Err(TOO_BIG);
    }
    let mut bytes = Vec::new();
    file.take(MAX_TEXT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ACCESS)?;
    if bytes.len() > MAX_TEXT {
        return Err(TOO_BIG);
    }
    let text = decode(&bytes)?;
    if text.contains('\0') {
        return Err("Очікується текстовий файл субтитрів.");
    }
    Ok(text.replace("\r\n", "\n").replace('\r', "\n"))
}

#[derive(Debug, PartialEq)]
struct Cue {
    start: u64,
    end: u64,
    text: String,
}

#[derive(Default)]
struct Track {
    cues: Vec<Cue>,
    chars: usize,
}
impl Track {
    fn add(&mut self, start: u64, end: u64, body: &str) -> Parsed<()> {
        let text = re!(r"\n[ \t\n]*\n").replace_all(body.trim(), "\n");
        if text.is_empty() {
            return Ok(());
        }
        if start >= end || end >= MAX_MS {
            return Err(INVALID);
        }
        self.chars += text.chars().count();
        if self.chars > MAX_TEXT || self.cues.len() >= MAX_CUES {
            return Err(TOO_BIG);
        }
        self.cues.push(Cue {
            start,
            end,
            text: text.into_owned(),
        });
        Ok(())
    }
}

fn num(s: &str) -> Parsed<u64> {
    s.parse().map_err(|_| INVALID)
}
fn fraction(s: Option<regex::Match<'_>>) -> Parsed<u64> {
    match s {
        Some(n) => Ok(num(n.as_str())? * 10_u64.pow(3 - n.len() as u32)),
        None => Ok(0),
    }
}

fn clock(s: &str) -> Parsed<u64> {
    let c = re!(r"^(?:([0-9]{1,5}):)?([0-9]{1,2}):([0-9]{2})(?:[.,]([0-9]{1,3}))?$")
        .captures(s)
        .ok_or(INVALID)?;
    let h = c.get(1).map(|n| num(n.as_str())).transpose()?.unwrap_or(0);
    let (m, s) = (num(&c[2])?, num(&c[3])?);
    if m >= 60 || s >= 60 {
        return Err(INVALID);
    }
    Ok((h * 3600 + m * 60 + s) * 1000 + fraction(c.get(4))?)
}

fn markup() -> &'static Regex {
    re!(concat!(
        r"(?i)</?(?:i|b|u|s|strong|font|ruby|rt|c|v|lang|span)\b[^>]{0,1024}>|<",
        ts!(),
        ">"
    ))
}

fn unescape(s: &str) -> String {
    // WebVTT escapes, common subtitle entities, and decimal/hexadecimal code points.
    re!(r"&(#(?:[xX][0-9a-fA-F]{1,8}|[0-9]{1,10})|[a-zA-Z]{2,12});")
        .replace_all(s, |c: &Captures<'_>| {
            let entity = &c[1];
            if let Some(n) = entity.strip_prefix('#') {
                let code = match n.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => n.parse::<u32>(),
                };
                return code
                    .ok()
                    .and_then(char::from_u32)
                    .filter(|&v| v != '\0')
                    .unwrap_or('\u{fffd}')
                    .to_string();
            }
            match entity {
                "amp" | "AMP" => "&",
                "lt" | "LT" => "<",
                "gt" | "GT" => ">",
                "quot" | "QUOT" => "\"",
                "apos" => "'",
                "nbsp" => "\u{a0}",
                "lrm" => "\u{200e}",
                "rlm" => "\u{200f}",
                "hellip" => "…",
                "ndash" => "–",
                "mdash" => "—",
                "laquo" => "«",
                "raquo" => "»",
                "lsquo" => "‘",
                "rsquo" => "’",
                "ldquo" => "“",
                "rdquo" => "”",
                "bdquo" => "„",
                "copy" => "©",
                "reg" => "®",
                "trade" => "™",
                "bull" => "•",
                "euro" => "€",
                "pound" => "£",
                "deg" => "°",
                "times" => "×",
                "middot" => "·",
                _ => &c[0],
            }
            .to_owned()
        })
        .into_owned()
}

fn blocks(text: &str, fmt: &str, track: &mut Track) -> Parsed<()> {
    let range = if fmt == "sbv" {
        re!(concat!(r"^\s*(", ts!(), r")\s*,\s*(", ts!(), r")\s*$"))
    } else {
        re!(concat!(
            r"^\s*(",
            ts!(),
            r")\s*-->\s*(",
            ts!(),
            r")(?:\s+.*)?$"
        ))
    };
    for block in re!(r"\n[ \t]*\n+").split(text) {
        let block = block.trim();
        if fmt == "vtt" && re!(r"^(?:NOTE|STYLE|REGION)\b").is_match(block) {
            continue;
        }
        let mut lines = block.split('\n');
        let Some(c) = lines.by_ref().take(3).find_map(|line| range.captures(line)) else {
            if block.contains("-->") {
                return Err(INVALID);
            }
            continue;
        };
        let body = lines.collect::<Vec<_>>().join("\n");
        let body = re!(r"(?i)<br\s*/?>").replace_all(&body, "\n");
        let body = re!(r"\{\\[^{}]*\}").replace_all(&body, "");
        track.add(
            clock(&c[1])?,
            clock(&c[2])?,
            &unescape(&markup().replace_all(&body, "")),
        )?;
    }
    Ok(())
}

fn ass(text: &str, track: &mut Track) -> Parsed<()> {
    let (mut count, mut start, mut end, mut body) = (10, 1, 2, 9);
    let mut events = false;
    for line in text.lines() {
        let (label, value) = line.split_once(':').unwrap_or((line, ""));
        let label = label.trim();
        if label.starts_with('[') {
            events = label.eq_ignore_ascii_case("[events]")
        } else if events && label.eq_ignore_ascii_case("format") {
            let fields: Vec<_> = value.split(',').take(65).map(str::trim).collect();
            count = fields.len();
            if count > 64 {
                return Err(INVALID);
            }
            let index = |name: &str| {
                fields
                    .iter()
                    .position(|s| s.eq_ignore_ascii_case(name))
                    .ok_or(INVALID)
            };
            start = index("start")?;
            end = index("end")?;
            body = index("text")?;
        } else if label.eq_ignore_ascii_case("dialogue") {
            let parts: Vec<_> = value.trim_start().splitn(count, ',').collect();
            if parts.len() != count {
                return Err(INVALID);
            }
            let text = re!(r"\{[^{}]*\}")
                .replace_all(parts[body], "")
                .replace(r"\N", "\n")
                .replace(r"\n", "\n")
                .replace(r"\h", " ");
            track.add(
                clock(parts[start].trim())?,
                clock(parts[end].trim())?,
                &text,
            )?;
        }
    }
    Ok(())
}

fn lrc(text: &str, track: &mut Track) -> Parsed<()> {
    let shift = re!(r"(?i)\[offset:([+-]?[0-9]{1,9})\]")
        .captures(text)
        .map(|c| c[1].parse::<i64>())
        .transpose()
        .map_err(|_| INVALID)?
        .unwrap_or(0);
    let stamp = re!(r"\[([0-9]{1,5}):([0-9]{1,2})(?:[.:]([0-9]{1,3}))?\]");
    let mut items = Vec::new();
    let mut bodies = Vec::new();
    for line in text.lines() {
        if !stamp.find(line).is_some_and(|m| m.start() == 0) {
            continue;
        }
        let text = stamp.replace_all(line, "");
        let text = re!(r"<[0-9]{1,5}:[0-9]{2}[.:][0-9]{1,3}>").replace_all(&text, "");
        for c in stamp.captures_iter(line) {
            if items.len() >= MAX_CUES {
                return Err(TOO_BIG);
            }
            let ms = (num(&c[1])? * 60 + num(&c[2])?) * 1000 + fraction(c.get(3))?;
            items.push((ms.saturating_add_signed(-shift), bodies.len()));
        }
        bodies.push(text.trim().to_owned());
    }
    // Multiple lines at the same time share the next distinct marker, even if blank.
    items.sort_by_key(|item| item.0);
    let mut group = items.as_slice();
    while let Some(&(start, _)) = group.first() {
        let size = group.partition_point(|&(time, _)| time == start);
        let end = group.get(size).map_or(start + 5000, |item| item.0);
        for &(_, index) in &group[..size] {
            track.add(start, end, &bodies[index])?
        }
        group = &group[size..];
    }
    Ok(())
}

struct Timing {
    fps: f64,
    ticks: f64,
}

impl Timing {
    fn new(root: Node<'_, '_>) -> Parsed<Self> {
        let attr = |name: &str| {
            root.attributes()
                .find(|a| a.name() == name)
                .map(|a| a.value())
        };
        let rate = attr("frameRate");
        let mut fps = rate
            .unwrap_or("30")
            .trim()
            .parse::<f64>()
            .map_err(|_| INVALID)?;
        let mut factors = attr("frameRateMultiplier")
            .unwrap_or("1 1")
            .split_whitespace();
        let mut next = || {
            factors
                .next()
                .ok_or(INVALID)?
                .parse::<f64>()
                .map_err(|_| INVALID)
        };
        fps *= next()? / next()?;
        let ticks = attr("tickRate")
            .map(|v| v.trim().parse::<f64>())
            .transpose()
            .map_err(|_| INVALID)?
            .unwrap_or(if rate.is_some() { fps } else { 1.0 });
        if factors.next().is_some() || !(fps > 0. && fps < 10000. && ticks > 0. && ticks < 1e12) {
            return Err(INVALID);
        }
        Ok(Self { fps, ticks })
    }

    fn stamp(&self, s: &str) -> Parsed<u64> {
        if let Some(c) = re!(r"^([0-9]{1,12}(?:\.[0-9]{1,9})?)(ms|h|m|s|f|t)$").captures(s) {
            let scale = match &c[2] {
                "ms" => 1.0,
                "h" => 3600000.0,
                "m" => 60000.0,
                "s" => 1000.0,
                "f" => 1000. / self.fps,
                "t" => 1000. / self.ticks,
                _ => return Err(INVALID),
            };
            return Ok(
                (c[1].parse::<f64>().map_err(|_| INVALID)? * scale).round_ties_even() as u64,
            );
        }
        if let Some(c) = re!(r"^([0-9]{1,5}:[0-9]{2}:[0-9]{2}):([0-9]{1,4})$").captures(s) {
            return Ok(clock(&c[1])?
                .saturating_add((num(&c[2])? as f64 * 1000. / self.fps).round_ties_even() as u64));
        }
        clock(s)
    }

    fn visit(
        &self,
        node: Node<'_, '_>,
        parent: u64,
        mut until: Option<u64>,
        depth: u8,
        track: &mut Track,
    ) -> Parsed<()> {
        if depth > 64 {
            return Err(TOO_BIG);
        }
        let start = parent.saturating_add(self.stamp(node.attribute("begin").unwrap_or("0s"))?);
        if let Some(end) = node.attribute("end") {
            until = Some(parent.saturating_add(self.stamp(end)?))
        }
        if let Some(dur) = node.attribute("dur") {
            until = Some(start.saturating_add(self.stamp(dur)?))
        }
        if node.tag_name().name() == "p" {
            let mut text = String::new();
            for part in node.descendants() {
                if part.is_text() {
                    text.push_str(part.text().unwrap_or_default())
                } else if part.tag_name().name() == "br" {
                    text.push('\n')
                }
            }
            track.add(start, until.ok_or(INVALID)?, &text)?;
        } else {
            for child in node.children().filter(Node::is_element) {
                self.visit(child, start, until, depth + 1, track)?;
            }
        }
        Ok(())
    }
}

fn parse(text: &str, fmt: &str) -> Parsed<Vec<Cue>> {
    let mut track = Track::default();
    match fmt {
        "ass" | "ssa" => ass(text, &mut track)?,
        "lrc" => lrc(text, &mut track)?,
        "ttml" | "dfxp" => {
            if re!(r"(?i)<!\s*(?:DOCTYPE|ENTITY)\b").is_match(text) {
                return Err("Для безпеки субтитри з XML-сутностями не обробляються.");
            }
            let options = roxmltree::ParsingOptions {
                nodes_limit: 1_000_000,
                ..Default::default()
            };
            let doc = Document::parse_with_options(text, options)
                .map_err(|_| "Помилка структури XML у файлі субтитрів.")?;
            let root = doc.root_element();
            Timing::new(root)?.visit(root, 0, None, 0, &mut track)?;
        }
        _ => blocks(text, fmt, &mut track)?,
    }
    if track.cues.is_empty() {
        return Err(INVALID);
    }
    Ok(track.cues)
}

fn timestamp(ms: u64, fmt: &str) -> String {
    let short = matches!(fmt, "ass" | "ssa" | "lrc");
    let ticks = if short { (ms + 5) / 10 } else { ms };
    let scale = if short { 100 } else { 1000 };
    let frac = ticks % scale;
    let total = ticks / scale;
    let (m, s) = (total / 60, total % 60);
    if fmt == "lrc" {
        return format!("[{m:02}:{s:02}.{frac:02}]");
    }
    let (h, m) = (m / 60, m % 60);
    match fmt {
        "ssa" | "ass" => format!("{h}:{m:02}:{s:02}.{frac:02}"),
        "sbv" => format!("{h}:{m:02}:{s:02}.{frac:03}"),
        "srt" => format!("{h:02}:{m:02}:{s:02},{frac:03}"),
        _ => format!("{h:02}:{m:02}:{s:02}.{frac:03}"),
    }
}

const ASS: &str = "[Script Info]
ScriptType: v4.00+
PlayResX: 1280
PlayResY: 720

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Arial,40,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,30,30,32,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
";
const SSA: &str = "[Script Info]
ScriptType: v4.00
PlayResX: 1280
PlayResY: 720

[V4 Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, TertiaryColour, BackColour, Bold, Italic, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, AlphaLevel, Encoding
Style: Default,Arial,40,16777215,65535,0,0,0,0,1,2,1,2,30,30,32,0,1

[Events]
Format: Marked, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
";

fn render(
    out: &mut impl Write,
    cues: &[Cue],
    target: &str,
    progress: &mut dyn FnMut(u8),
) -> io::Result<()> {
    let header = match target {
        "ass" => ASS,
        "ssa" => SSA,
        "vtt" => "WEBVTT\n\n",
        "ttml" => {
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<tt xmlns=\"http://www.w3.org/ns/ttml\"><body><div>\n"
        }
        _ => "",
    };
    out.write_all(header.as_bytes())?;
    let mut last = 0;
    for (i, cue) in cues.iter().enumerate() {
        let a = timestamp(cue.start, target);
        let mut b = timestamp(cue.end, target);
        let text = &cue.text;
        let escaped = || {
            text.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        match target {
            "txt" => writeln!(out, "{text}")?,
            "lrc" => writeln!(out, "{a}{}", text.replace('\n', " "))?,
            "sbv" => writeln!(out, "{a},{b}\n{text}\n")?,
            "ttml" => writeln!(
                out,
                r#"<p begin="{a}" end="{b}">{}</p>"#,
                escaped().replace('\n', "<br/>")
            )?,
            "ass" | "ssa" => {
                if a == b {
                    b = timestamp(cue.end + 10, target)
                }
                let prefix = if target == "ass" { "0" } else { "Marked=0" };
                let body = text
                    .replace('\n', r"\N")
                    .replace('{', r"\{")
                    .replace('}', r"\}");
                writeln!(out, "Dialogue: {prefix},{a},{b},Default,,0,0,0,,{body}")?;
            }
            _ => {
                if target == "srt" {
                    writeln!(out, "{}", i + 1)?
                }
                writeln!(out, "{a} --> {b}\n{}\n", escaped())?;
            }
        }
        let percent = (40 + (i + 1) * 59 / cues.len()) as u8;
        if percent > last {
            progress(percent);
            last = percent
        }
    }
    if target == "ttml" {
        writeln!(out, "</div></body></tt>")?
    }
    out.flush()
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
        .unwrap_or_default()
        .to_ascii_lowercase();
    let fmt = ext.as_str();
    if fmt == target
        || !TARGETS.contains(&target)
        || fmt == "txt"
        || (fmt != "dfxp" && !TARGETS.contains(&fmt))
    {
        return Err(UNSUPPORTED.into());
    }
    let text = load(src)?;
    progress(10);
    let text = text.trim();
    let cues = parse(text, fmt)?;
    progress(40);
    let file =
        File::create_new(dst).map_err(|_| "Неможливо створити файл. Змініть папку збереження.")?;
    render(&mut BufWriter::new(file), &cues, target, progress).map_err(|error| {
        match error.kind() {
            io::ErrorKind::StorageFull => "На диску немає вільного місця.",
            _ => ACCESS,
        }
    })?;
    Ok(match target {
        "txt" => "Збережено лише текст без часових міток.",
        "lrc" => "У LRC збережено час початку кожної репліки.",
        _ if fmt == "lrc" => "Час завершення реплік визначено за наступними мітками.",
        _ if matches!(fmt, "ass" | "ssa" | "ttml" | "dfxp") || markup().is_match(text) => {
            "Збережено текст і часові мітки без вихідних стилів та позицій."
        }
        _ => "",
    }
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn output(cues: &[Cue], fmt: &str) -> String {
        let mut bytes = Vec::new();
        render(&mut bytes, cues, fmt, &mut |_| {}).unwrap();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn all_subtitle_formats() {
        let cues = parse(
            "1\n00:00:01,120 --> 00:00:02,220\n<i>Привіт,</i> &amp; &#x456;<br/>Світ!",
            "srt",
        )
        .unwrap();
        assert_eq!(output(&cues, "txt"), "Привіт, & і\nСвіт!\n");
        for fmt in ["srt", "vtt", "ass", "ssa", "sbv", "ttml"] {
            let rendered = output(&cues, fmt);
            assert_eq!(parse(&rendered, fmt).unwrap(), cues, "{fmt}");
        }
        let lyrics = output(&cues, "lrc");
        assert_eq!(lyrics, "[00:01.12]Привіт, & і Світ!\n");
        let lyric_cues = parse(&lyrics, "lrc").unwrap();
        assert_eq!((lyric_cues[0].start, lyric_cues[0].end), (1120, 6120));
    }

    #[test]
    fn lrc_multiple_stamps_offset_and_empty_marker() {
        let cues = parse(
            "[offset:+100]\n[00:03.2][00:01.2]А\n[00:01.2]Б\n[00:02.1]\n",
            "lrc",
        )
        .unwrap();
        assert_eq!(output(&cues, "txt"), "А\nБ\nА\n");
        assert_eq!(
            (cues[0].start, cues[0].end, cues[1].end, cues[2].start),
            (1100, 2000, 2000, 3100)
        );
    }

    #[test]
    fn dfxp_inherited_times_frames_and_ticks() {
        let xml = r#"<tt xmlns:t="urn:t" t:frameRate="25" t:tickRate="10"><body begin="1s">
            <p begin="120ms" dur="1.1s"><span>А</span><br/>Б</p>
            <p begin="00:00:01:10" dur="3t">В</p></body></tt>"#;
        let cues = parse(xml, "dfxp").unwrap();
        assert_eq!(
            output(&cues, "vtt"),
            "WEBVTT\n\n00:00:01.120 --> 00:00:02.220\nА\nБ\n\n00:00:02.400 --> 00:00:02.700\nВ\n\n"
        );
    }

    #[test]
    fn rejects_bad_clocks_and_dtd() {
        for text in [
            "00:60:00,000 --> 01:01:00,000\nA",
            "00:05 --> 00:04\nB",
            "garbage",
        ] {
            assert_eq!(parse(text, "srt").unwrap_err(), INVALID);
        }
        assert!(
            parse(
                "<!DOCTYPE tt><tt><p begin=\"1s\" end=\"2s\">X</p></tt>",
                "ttml"
            )
            .is_err()
        );
        let xml = format!(
            "{}<p dur=\"1s\">X</p>{}",
            "<div>".repeat(66),
            "</div>".repeat(66)
        );
        assert_eq!(parse(&xml, "ttml").unwrap_err(), TOO_BIG);
    }

    #[test]
    fn accepts_legacy_cyrillic_and_utf16() {
        assert_eq!(
            decode(&[0xcf, 0xf0, 0xe8, 0xe2, 0xb3, 0xf2]).unwrap(),
            "Привіт"
        );
        assert_eq!(decode(&[0xff, 0xfe, 0x56, 0x04]).unwrap(), "і");
        assert_eq!(decode(&[0xfe, 0xff, 0x04, 0x56]).unwrap(), "і");
        assert_eq!(decode(&[0xff, 0xfe, 0x56]).unwrap_err(), ENCODING);
    }
}
