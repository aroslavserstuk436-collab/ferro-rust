"""Offline document converters. No document links, scripts or macros are run."""
from __future__ import annotations

import base64
import codecs
import html
import io
import os
import posixpath
import re
import uuid
import zipfile
from dataclasses import dataclass, field
from pathlib import Path
from urllib.parse import unquote


_WORD = ("docx", "dotx", "docm")
_SLIDES = ("pptx", "ppsx", "pptm")
_HTML = ("html", "htm", "xhtml")
_MD = ("md", "markdown")
_OD = ("odt", "odp", "fodt")
_BOOKS = ("epub", "fb2")
_IMAGES = ("png.zip", "jpg.zip", "png", "jpg", "webp")
_TARGETS = ("pdf", "docx", "txt", "html", "md", "rtf", "odt", "epub")
_EMU = 12700


def routes():
    source = (*_WORD, *_SLIDES, *_HTML, *_MD, *_OD, *_BOOKS, "txt", "rtf", "pdf", "doc")
    result = {s: [t for t in _TARGETS if t != s] for s in source}
    result["doc"] = ["docx", "pdf", "txt", "html", "md", "rtf", "odt", "epub"]
    result["pdf"] = ["docx", "txt", "pptx", *_IMAGES, "html", "md", "odt", "rtf", "epub"]
    return result


@dataclass
class Span:
    text: str
    bold: bool = False
    italic: bool = False
    underline: bool = False
    size: float | None = None
    color: str | None = None
    face: str | None = None


@dataclass
class Block:
    spans: list[Span] = field(default_factory=list)
    level: int = 0
    align: str = "left"
    bullet: bool = False
    br: bool = False
    rows: list[list[str]] | None = None
    image: bytes | None = None
    width: float = 0
    height: float = 0
    before: float = 0
    after: float = 5
    left: float = 0
    indent: float = 0
    leading: float = 1.22

    @property
    def text(self):
        return "".join(s.text for s in self.spans)


@dataclass
class Doc:
    title: str
    blocks: list[Block] = field(default_factory=list)
    page: tuple = (595.28, 841.89)
    margins: tuple = (52, 52, 56, 56)
    skipped: bool = False
    image_pixels: int = 0
    media_bytes: int = 0

    def paragraph(self, text, **kw):
        self.blocks.append(Block([Span(clean(text))], **kw))

    def picture(self, data, width=0, height=0, align="center"):
        from PIL import Image, ImageOps

        if width < 0 or height < 0 or self.media_bytes > 220 * 1024**2:
            self.skipped = True
            return
        self.media_bytes += len(data)
        try:
            with Image.open(io.BytesIO(data)) as original:
                pixels = original.width * original.height
                if pixels > 30_000_000 or self.image_pixels + pixels > 130_000_000:
                    self.skipped = True
                    return
                self.image_pixels += pixels
                image = ImageOps.exif_transpose(original)
                if not width:
                    width = image.width * .75
                if not height:
                    height = width * image.height / image.width
                image.thumbnail((3000, 3000))
                buf = io.BytesIO()
                image.convert("RGBA" if image.has_transparency_data else "RGB").save(buf, "PNG")
                self.blocks.append(Block(image=buf.getvalue(), width=width, height=height, align=align))
        except Exception:
            self.skipped = True

    def zipped_picture(self, z, name, *dimensions):
        if not name or name not in z.NameToInfo or self.media_bytes > 220 * 1024**2:
            self.skipped = True
            return
        self.picture(z.read(name), *dimensions)


def clean(text):
    return re.sub(r"[\x00-\x08\x0b-\x0c\x0e-\x1f\ud800-\udfff\ufffe\uffff]", "", text or "")


def _number(value, default=0):
    try:
        return int(value)
    except (ValueError, TypeError, OverflowError):
        return default


def _check_zip(z):
    entries = z.infolist()
    if len(entries) > 16000 or sum(f.file_size for f in entries) > 512 * 1024**2:
        raise ValueError("Розпакований документ завеликий для обробки.")
    if any(f.flag_bits & 1 for f in entries):
        raise ValueError("Цей документ захищено паролем.")
    if any(f.file_size > 96 * 1024**2 for f in entries):
        raise ValueError("Документ містить занадто великий вкладений файл.")


def _xml(data):
    from lxml import etree

    p = etree.XMLParser(resolve_entities=False, load_dtd=False, no_network=True, huge_tree=False)
    root = etree.fromstring(data, p)
    if root.getroottree().docinfo.internalDTD is not None:
        raise ValueError("Вбудовані визначення DTD у документах не підтримуються.")
    return root


def _local(tag):
    return tag.rsplit("}", 1)[-1] if isinstance(tag, str) else ""


def _decode(data):
    if data.startswith((codecs.BOM_UTF32_LE, codecs.BOM_UTF32_BE)):
        return data.decode("utf-32")
    if data.startswith((codecs.BOM_UTF16_LE, codecs.BOM_UTF16_BE)):
        return data.decode("utf-16")
    if b"\0" in data[:4096]:
        raise ValueError("Файл не схожий на текст. Спробуйте зберегти його в UTF-8.")
    try:
        return data.decode("utf-8-sig")
    except UnicodeDecodeError:
        return data.decode("cp1251", errors="replace")


def _markdown(doc, text):
    code = False
    for line in text.splitlines():
        if line.lstrip().startswith("```"):
            code = not code
            continue
        if code:
            doc.blocks.append(Block([Span(line, face="mono")]))
            continue
        match = re.match(r"^\s{0,3}(#{1,6}|[-*+])\s+(.+)$", line)
        level, bullet = 0, False
        if match:
            marker, line = match.groups()
            bullet = marker[0] != "#"
            level = 0 if bullet else len(marker)
        spans = []
        # Limited, non-recursive Markdown emphasis. Leave URL text visible.
        for part in re.split(r"(\*\*[^*\n]+\*\*|\*[^*\n]+\*|`[^`\n]+`)", line):
            if not part:
                continue
            if part.startswith("**") and part.endswith("**") and len(part) > 4:
                spans.append(Span(part[2:-2], bold=True))
            elif part.startswith("*") and part.endswith("*") and len(part) > 2:
                spans.append(Span(part[1:-1], italic=True))
            elif part.startswith("`") and part.endswith("`") and len(part) > 2:
                spans.append(Span(part[1:-1], face="mono"))
            else:
                spans.append(Span(part))
        doc.blocks.append(Block(spans, level, bullet=bullet))


def _html(doc, data, z=None, member=""):
    from lxml import etree

    if isinstance(data, bytes):
        data = _decode(data)
    root = etree.fromstring(data.encode("utf-8"), etree.HTMLParser(encoding="utf-8", no_network=True))
    if root is None:
        return
    blocks = {"p", "div", "section", "tr", "li", "article", "header", "footer", "blockquote", "pre",
              "h1", "h2", "h3", "h4", "h5", "h6"}
    spans = []

    def flush(level, bullet=False):
        if spans and any(s.text.strip() for s in spans):
            spans[0].text = spans[0].text.lstrip()
            spans[-1].text = spans[-1].text.rstrip()
            doc.blocks.append(Block(spans.copy(), level, bullet=bullet))
        spans.clear()

    def walk(el, tags=(), level=0, bullet=False):
        tag = _local(el.tag).lower()
        if tag in {"head", "style", "script", "template", "noscript", "object", "iframe", "svg", "math", ""}:
            return
        if tag in blocks:
            flush(level, bullet)
            level = int(tag[1]) if re.fullmatch("h[1-6]", tag) else 0
            bullet = tag == "li"
        tags = tags + (tag,)

        def add(value):
            if value:
                t = value if "pre" in tags else re.sub(r"\s+", " ", value)
                spans.append(Span(clean(t), bool({"b", "strong", "th"}.intersection(tags)),
                                  bool({"i", "em"}.intersection(tags)), "u" in tags,
                                  face="mono" if {"code", "pre"}.intersection(tags) else None))
        if tag == "br":
            spans.append(Span("\n"))
        elif tag == "img":
            source = el.get("src", "")
            if re.match(r"^data:image/(?:png|jpeg|gif|webp);base64,", source, re.I):
                flush(level, bullet)
                try:
                    doc.picture(base64.b64decode(source.partition(",")[2], validate=True))
                except ValueError:
                    doc.skipped = True
            elif z and source:
                flush(level, bullet)
                path = posixpath.normpath(posixpath.join(posixpath.dirname(member), unquote(source.partition("#")[0])))
                doc.zipped_picture(z, path)
            else:
                add(el.get("alt", ""))
                doc.skipped = True
        add(el.text)
        for child in el:
            walk(child, tags, level, bullet)
            add(child.tail)
        if tag in ("td", "th"):
            spans.append(Span("\t"))
        if tag in blocks:
            flush(level, bullet)

    walk(root)
    flush(0)


def _epub(doc, z):
    container = _xml(z.read("META-INF/container.xml"))
    opf = container.find(".//{*}rootfile").get("full-path")
    package = _xml(z.read(opf))
    base = posixpath.dirname(opf)
    manifest = {item.get("id"): item.get("href") for item in package.findall(".//{*}manifest/{*}item")}
    seen = set()
    for ref in package.findall(".//{*}spine/{*}itemref"):
        href = manifest.get(ref.get("idref"))
        if not href:
            continue
        path = posixpath.normpath(posixpath.join(base, unquote(href.partition("#")[0])))
        if path in seen or path not in z.NameToInfo:
            continue
        if doc.blocks:
            doc.blocks.append(Block(br=True))
        seen.add(path)
        _html(doc, z.read(path), z, path)


def _open_document(doc, root, z=None):
    def visit(el, bullet=False):
        tag = _local(el.tag)
        if tag in ("p", "h"):
            parts = []
            for how, node in etree.iterwalk(el, events=("start", "end")):
                if how == "start":
                    if z and _local(node.tag) == "image":
                        doc.zipped_picture(z, node.get("{http://www.w3.org/1999/xlink}href"))
                    parts.append({"s": " ", "tab": "\t", "line-break": "\n"}.get(_local(node.tag), ""))
                    parts.append(node.text or "")
                elif node is not el:
                    parts.append(node.tail or "")
            if any(parts) or el.find(".//{*}image") is None:
                doc.paragraph("".join(parts), level=1 if tag == "h" else 0, bullet=bullet)
        elif tag == "image" and z:
            href = el.get("{http://www.w3.org/1999/xlink}href")
            doc.zipped_picture(z, href)
        elif tag == "table":
            rows = [[" ".join("".join(c.itertext()).split()) for c in tr.findall("{*}table-cell")]
                    for tr in el.findall(".//{*}table-row")]
            if rows:
                doc.blocks.append(Block(rows=rows))
        else:
            if tag == "page" and doc.blocks:
                doc.blocks.append(Block(br=True))
            for child in el:
                visit(child, bullet or tag == "list-item")
    from lxml import etree
    body = root.find(".//{*}body")
    if body is not None:
        visit(body)


def _fb2(doc, root):
    for body in root.findall("{*}body"):
        for el in body.iter():
            if _local(el.tag) in ("p", "subtitle", "v", "text-author"):
                doc.paragraph("".join(el.itertext()), level=1 if _local(el.getparent().tag) == "title" else 0)


def _rtf(doc, data):
    value = data.decode("latin1")
    if not value.lstrip().startswith(r"{\rtf"):
        raise ValueError("Файл RTF пошкоджено або він має інший формат.")
    match = re.search(r"\\ansicpg(\d{1,5})\b", value[:1024])
    codepage = "cp" + match[1] if match else "cp1252"
    if codepage not in {"cp1250", "cp1251", "cp1252", "cp1253", "cp1254", "cp1255", "cp1256", "cp1257", "cp1258"}:
        codepage = "cp1252"
    skip_groups = {"fonttbl", "colortbl", "stylesheet", "info", "pict", "object", "filetbl",
                   "listtable", "listoverridetable", "header", "footer", "headerl", "headerr",
                   "footerl", "footerr", "fldinst", "datastore", "generator", "nonshppict",
                   "shppict", "themedata", "colorschememapping", "xmlnstbl", "pntext"}
    replacements = {"par": "\n", "line": "\n", "tab": "\t", "emdash": "—", "endash": "–",
                    "bullet": "•", "lquote": "‘", "rquote": "’", "ldblquote": "“", "rdblquote": "”",
                    "page": "\f", "row": "\n", "cell": "\t"}
    token = re.compile(r"\\([a-zA-Z]+)(-?\d{1,12})? ?|\\'([0-9a-fA-F]{2})|\\(.)|([{}])|([^\\{}\r\n]+)")
    stack = []
    ignore, uc, skip, binary = False, 1, 0, 0
    text = []
    for m in token.finditer(value):
        if m.start() < binary:
            continue
        word, arg, byte, control, brace, raw = m.groups()
        if brace == "{":
            if len(stack) > 500:
                raise ValueError("Структура RTF занадто складна.")
            stack.append((ignore, uc))
        elif brace == "}":
            if stack:
                ignore, uc = stack.pop()
        elif word in skip_groups or control == "*":
            ignore = True
        elif word == "bin":
            binary = m.end() + max(0, _number(arg))
        elif ignore:
            continue
        elif word == "uc":
            uc = max(0, min(16, _number(arg)))
        elif word == "u":
            text.append(chr(_number(arg) & 65535))
            skip = uc
        else:
            t = ""
            if raw:
                t = raw.encode("latin1").decode(codepage, "replace")
            elif byte:
                t = bytes([int(byte, 16)]).decode(codepage, "replace")
            elif control:
                t = {"~": " ", "_": "-", "\\": "\\", "{": "{", "}": "}"}.get(control, "")
            elif word:
                t = replacements.get(word, "")
            if t:
                text.append(t[skip:])
                skip = max(0, skip - len(t))
    content = "".join(text).encode("utf-16-le", "surrogatepass").decode("utf-16-le", "replace")
    for idx, page in enumerate(content.rstrip("\n").split("\f")):
        if idx:
            doc.blocks.append(Block(br=True))
        for line in page.split("\n"):
            doc.paragraph(line)


def _legacy_word(doc, src):
    """Read main-story text from the Word 97–2003 FIB and CLX only."""
    import struct
    import olefile

    with src.open("rb") as f:
        head = f.read(1024).lstrip()
    if src.stat().st_size > 256 * 1024**2:
        raise ValueError("Файл DOC завеликий. Розділіть його на частини.")
    if head.startswith(b"{\\rtf"):
        _rtf(doc, src.read_bytes())
        return
    if head.lower().startswith((b"<html", b"<!doctype html", b"<head", b"<body")):
        _html(doc, src.read_bytes())
        return
    bad = "Не вдалося прочитати структуру DOC. Підтримуються документи Word 97–2003 без пароля."
    if not head.startswith(olefile.MAGIC):
        raise ValueError(bad)
    try:
        with olefile.OleFileIO(str(src)) as compound:
            if not compound.exists("WordDocument"):
                raise ValueError(bad)
            if compound.get_size("WordDocument") > 128 * 1024**2:
                raise ValueError("Завеликий потік тексту в DOC.")
            data = compound.openstream("WordDocument").read()
            if len(data) < 426:
                raise ValueError(bad)
            ident, version, _, language, _, flags = struct.unpack_from("<6H", data)
            if ident != 0xA5EC or version < 0x00C1:
                raise ValueError(bad)
            if flags & 0x8100:
                raise ValueError("Документ DOC зашифровано. Спочатку збережіть копію без пароля.")
            table_name = "1Table" if flags & 0x0200 else "0Table"
            if not compound.exists(table_name) or compound.get_size(table_name) > 64 * 1024**2:
                raise ValueError(bad)
            table = compound.openstream(table_name).read()
    except (OSError, IndexError, struct.error) as exc:
        raise ValueError(bad) from exc
    # Word 97+ keeps ccpText at FibRgLw97[3] and fcClx/lcbClx at FibRgFcLcb97[33].
    if (struct.unpack_from("<H", data, 32)[0] != 14 or
            struct.unpack_from("<H", data, 62)[0] != 22 or
            struct.unpack_from("<H", data, 152)[0] < 34):
        raise ValueError(bad)
    ccp = struct.unpack_from("<I", data, 76)[0]
    if ccp > 8_000_000:
        raise ValueError("Забагато тексту в DOC. Розділіть його на частини.")
    start, length = struct.unpack_from("<II", data, 418)
    end = start + length
    if end > len(table):
        raise ValueError(bad)
    pos = start
    while pos + 3 <= end and table[pos] == 1:
        pos += 3 + struct.unpack_from("<H", table, pos + 1)[0]
    if pos + 5 > end or table[pos] != 2:
        raise ValueError(bad)
    size = struct.unpack_from("<I", table, pos + 1)[0]
    pos += 5
    n, remainder = divmod(size - 4, 12)
    if pos + size > end or remainder or n < 1 or n > 500_000:
        raise ValueError(bad)
    desc = pos + 4 * (n + 1)
    parts = []
    read = 0
    codepage = "cp1251" if language & 1023 in (2, 25, 34, 35, 47) else "cp1252"
    for i in range(n):
        first, last = struct.unpack_from("<II", table, pos + i * 4)
        if first != read or last < first:
            raise ValueError(bad)
        offset = struct.unpack_from("<I", table, desc + i * 8 + 2)[0]
        compressed = bool(offset & 0x40000000)
        offset &= 0x3fffffff
        count = min(last, ccp) - first
        if compressed:
            offset //= 2
        stop = offset + count * (1 if compressed else 2)
        if stop > len(data) or (count and offset < 426):
            raise ValueError(bad)
        # Keep UTF-16 intact across piece boundaries, including split surrogate pairs.
        fragment = data[offset:stop]
        parts.append(fragment.decode(codepage, "replace").encode("utf-16-le") if compressed else fragment)
        read += count
        if read == ccp:
            break
    if read != ccp:
        raise ValueError(bad)
    value = b"".join(parts).decode("utf-16-le", "replace")
    # Hide field instructions (e.g. link targets) while retaining displayed results.
    visible = []
    fields = []
    hidden = 0
    for part in re.split(r"([\x13-\x15])", value):
        if part == "\x13":
            fields.append(True)
            hidden += 1
        elif part == "\x14":
            if fields and fields[-1]:
                fields[-1] = False
                hidden -= 1
        elif part == "\x15":
            if fields:
                hidden -= int(fields.pop())
        elif not hidden:
            visible.append(part)
    text = "".join(visible).replace("\x07", "\t").replace("\x0b", "\n").replace("\x1e", "-")
    for i, page in enumerate(text.split("\f")):
        if i:
            doc.blocks.append(Block(br=True))
        for line in page.splitlines():
            doc.paragraph(line)


def _word(doc, z):
    # Reading the main OOXML parts directly prevents following external relationships.
    w = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
    root = _xml(z.read("word/document.xml"))
    body = root.find(w + "body")
    if body is None:
        raise ValueError("Непідтримувана структура документа Word.")
    rels = {}
    if "word/_rels/document.xml.rels" in z.NameToInfo:
        for rel in _xml(z.read("word/_rels/document.xml.rels")):
            if rel.get("TargetMode", "").lower() != "external" and rel.get("Type", "").endswith("/image"):
                path = posixpath.normpath(posixpath.join("word", unquote(rel.get("Target", "")))).lstrip("/")
                if path in z.NameToInfo:
                    rels[rel.get("Id")] = path
    styles = {}
    defaults = None
    if "word/styles.xml" in z.NameToInfo:
        s = _xml(z.read("word/styles.xml"))
        defaults = s.find(".//{*}rPrDefault/{*}rPr")
        styles = {e.get(w + "styleId"): e for e in s.findall(w + "style")}

    def attr(el, key="val", default=None):
        return el.get(w + key, default) if el is not None else default

    def val(el, name, default=None):
        return attr(el.find(w + name), default=default) if el is not None else default

    def parents(name):
        seen = set()
        while name in styles and name not in seen and len(seen) < 10:
            seen.add(name)
            yield styles[name]
            name = val(styles[name], "basedOn")

    def span(text, rp, chain):
        levels = [rp, *(s.find(w + "rPr") for s in parents(val(rp, "rStyle"))), *chain, defaults]
        def setting(tag):
            return next((e for s in levels if s is not None and (e := s.find(w + tag)) is not None), None)
        def on(tag):
            e = setting(tag)
            return e is not None and attr(e) not in ("false", "0", "off", "none")
        face = attr(setting("rFonts"), "ascii", "").lower()
        face = ("serif" if "times" in face or "cambria" in face else
                "mono" if "courier" in face or "consol" in face else "calibri" if "calibri" in face else None)
        color = attr(setting("color"), default="")
        size = _number(attr(setting("sz"))) / 2
        return Span(text, on("b"), on("i"), on("u"), min(size, 144) if size > 0 else None,
                    color if re.fullmatch(r"[a-fA-F0-9]{6}", color) else None, face)

    section = body.find(w + "sectPr")
    if section is not None:
        pg = section.find(w + "pgSz")
        dims = tuple(_number(attr(pg, axis)) / 20 for axis in ("w", "h"))
        if all(145 <= dim <= 3000 for dim in dims):
            doc.page = dims
        margins = section.find(w + "pgMar")
        doc.margins = tuple(max(0, min(doc.page[i // 2] * .35, _number(attr(margins, key), 1080) / 20))
                            for i, key in enumerate(("left", "right", "top", "bottom")))

    def paragraph(p):
        pp = p.find(w + "pPr")
        name = val(pp, "pStyle", "Normal")
        chain = list(parents(name))
        rprops = [s.find(w + "rPr") for s in chain]
        pprops = [pp, *(s.find(w + "pPr") for s in chain)]
        def setting(tag):
            return next((e for s in pprops if s is not None and (e := s.find(w + tag)) is not None), None)
        level = _number(attr(setting("outlineLvl")), 8) + 1
        if level > 6:
            m = re.search(r"heading\s*([1-6])", name, re.I)
            level = int(m[1]) if m else 1 if name.lower() == "title" else 0
        align = {"center": "center", "right": "right", "both": "justify", "end": "right"}.get(attr(setting("jc")), "left")
        bullet = setting("numPr") is not None or "listbullet" in name.lower()
        spacing, ind = setting("spacing"), setting("ind")
        kwargs = dict(level=level, align=align, bullet=bullet,
                      before=max(0, min(96, _number(attr(spacing, "before")) / 20)),
                      after=max(0, min(96, _number(attr(spacing, "after"), 100) / 20)),
                      left=max(0, min(doc.page[0] / 5, _number(attr(ind, "left")) / 20)),
                      indent=max(0, min(doc.page[0] / 5, _number(attr(ind, "firstLine")) / 20)),
                      leading=min(3, max(1.06, _number(attr(spacing, "line"), 240) / 200)))
        before = setting("pageBreakBefore")
        if before is not None and attr(before) not in ("false", "0") and doc.blocks:
            doc.blocks.append(Block(br=True))
        spans = []
        n = len(doc.blocks)
        for run in p.iter(w + "r"):
            rp = run.find(w + "rPr")
            if rp is not None and rp.find(w + "vanish") is not None:
                continue
            for el in run:
                kind = _local(el.tag)
                if kind == "t":
                    spans.append(span(el.text or "", rp, rprops))
                elif kind == "tab":
                    spans.append(Span("\t"))
                elif kind == "br" and attr(el, "type") == "page":
                    if spans:
                        doc.blocks.append(Block(spans, **kwargs))
                        spans = []
                    doc.blocks.append(Block(br=True))
                elif kind in ("br", "cr"):
                    spans.append(Span("\n"))
                elif kind == "drawing":
                    ref, extent = el.find(".//{*}blip"), el.find(".//{*}extent")
                    if ref is None or extent is None:
                        doc.skipped = True
                        continue
                    rel = ref.get("{http://schemas.openxmlformats.org/officeDocument/2006/relationships}embed")
                    if rel not in rels:
                        doc.skipped = True
                        continue
                    if spans:
                        doc.blocks.append(Block(spans, **kwargs))
                        spans = []
                    doc.zipped_picture(z, rels[rel], _number(extent.get("cx")) / _EMU,
                                       _number(extent.get("cy")) / _EMU, align)
        if spans or n == len(doc.blocks):
            doc.blocks.append(Block(spans, **kwargs))

    for child in body:
        if child.tag == w + "p":
            paragraph(child)
        elif child.tag == w + "tbl":
            rows = [["\n".join("".join(el.text or "" for el in p.iter(w + "t"))
                               for p in cell.findall(w + "p")) for cell in row.findall(w + "tc")]
                    for row in child.findall(w + "tr")]
            if any(rows):
                doc.blocks.append(Block(rows=rows))
        elif child.tag == w + "sdt":
            for p in child.findall(".//{*}p"):
                paragraph(p)


def _pdf_fonts():
    from reportlab.pdfbase import pdfmetrics
    from reportlab.pdfbase.ttfonts import TTFont

    if "LocalSans" in pdfmetrics.getRegisteredFontNames():
        return
    path = Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts"
    for face, stem, suffixes in [
        ("LocalSans", "arial", ("", "bd", "i", "bi")),
        ("LocalMono", "cour", ("", "bd", "i", "bi")),
        ("LocalSerif", "times", ("", "bd", "i", "bi")),
        ("LocalCalibri", "calibri", ("", "b", "i", "z")),
    ]:
        fonts = [path / (stem + ext + ".ttf") for ext in suffixes]
        if not all(f.is_file() for f in fonts):
            fonts = [path / ("arial" + ext + ".ttf") for ext in ("", "bd", "i", "bi")]
        registered = []
        for suffix, name in zip(("", "Bold", "Italic", "BoldItalic"), fonts):
            pdfmetrics.registerFont(TTFont(face + suffix, str(name)))
            registered.append(face + suffix)
        pdfmetrics.registerFontFamily(face, *registered)


def _paragraph(b, size=None):
    from reportlab.lib.enums import TA_LEFT, TA_RIGHT, TA_CENTER, TA_JUSTIFY
    from reportlab.lib.styles import ParagraphStyle
    from reportlab.platypus import Paragraph
    align = {"center": TA_CENTER, "right": TA_RIGHT, "justify": TA_JUSTIFY}.get(b.align, TA_LEFT)
    size = size or (11, 20, 16, 14, 13, 12, 11)[b.level]
    biggest = max((s.size or size for s in b.spans), default=size)
    style = ParagraphStyle("Doc", fontName="LocalSans", fontSize=size, alignment=align,
                           leading=biggest * b.leading, spaceAfter=b.after, spaceBefore=b.before,
                           leftIndent=b.left, firstLineIndent=b.indent, splitLongWords=1,
                           allowWidows=1, allowOrphans=1)
    text = "•&#160; " if b.bullet else ""
    for s in b.spans:
        face = {"mono": "LocalMono", "serif": "LocalSerif", "calibri": "LocalCalibri"}.get(s.face, "LocalSans")
        face += ("Bold" if b.level or s.bold else "") + ("Italic" if s.italic else "")
        color = s.color or "161616"
        value = html.escape(s.text, quote=False).replace("\t", "&#160;" * 4).replace("\n", "<br/>")
        value = re.sub(r" {2,}", lambda m: "&#160;" * (len(m[0]) - 1) + " ", value)
        if s.underline:
            value = "<u>" + value + "</u>"
        text += f'<font name="{face}" size="{s.size or size}" color="#{color}">{value}</font>'
    return Paragraph(text if b.text.strip() else "&#160;", style)


def _table(b, width):
    from reportlab.platypus import Table, TableStyle
    from reportlab.lib import colors
    count = max(map(len, b.rows), default=0)
    if not count or count * len(b.rows) > 100_000:
        raise ValueError("Таблиця має забагато клітинок для друку.")
    content = [[_paragraph(Block([Span(v)], after=0), 9) for v in row] for row in b.rows]
    grid = TableStyle([("GRID", (0, 0), (-1, -1), .45, colors.HexColor("#9BA2AE")),
                       ("VALIGN", (0, 0), (-1, -1), "TOP"),
                       ("LEFTPADDING", (0, 0), (-1, -1), 3),
                       ("RIGHTPADDING", (0, 0), (-1, -1), 3)])
    return Table(content, colWidths=[width / count] * count, style=grid, splitInRow=1, spaceAfter=8)


def _to_pdf(doc, dst):
    from reportlab.platypus import SimpleDocTemplate, Image, PageBreak
    _pdf_fonts()
    l, r, t, btm = doc.margins
    width, height = doc.page[0] - l - r - 13, doc.page[1] - t - btm - 13
    pdf = SimpleDocTemplate(str(dst), pagesize=doc.page, leftMargin=l, rightMargin=r,
                            topMargin=t, bottomMargin=btm, title=doc.title, author="")
    story = []
    for b in doc.blocks:
        if b.br:
            story.append(PageBreak())
        elif b.image:
            scale = min(1, width / b.width, height / b.height)
            pic = Image(io.BytesIO(b.image), width=b.width * scale, height=b.height * scale)
            pic.hAlign = "LEFT" if b.align == "left" else "RIGHT" if b.align == "right" else "CENTER"
            story.append(pic)
        elif b.rows:
            if max(map(len, b.rows)) * 16 > width:
                for row in b.rows:
                    story.append(_paragraph(Block([Span(" | ".join(row))])))
            else:
                story.append(_table(b, width))
        else:
            story.append(_paragraph(b))
    pdf.build(story)


def _slides(doc, z, dst=None):
    # Read only locally embedded images and explicitly positioned drawing objects.
    def links(path):
        base, part = posixpath.split(path)
        p = posixpath.join(base, "_rels", part + ".rels")
        if p not in z.NameToInfo:
            return {}
        return {e.get("Id"): posixpath.normpath(posixpath.join(base, unquote(e.get("Target", "")))).lstrip("/")
                for e in _xml(z.read(p)) if e.get("TargetMode", "").lower() != "external"}

    def color(el, pattern):
        node = el.find(pattern)
        value = node.get("val", "") if node is not None else ""
        return value if re.fullmatch(r"[a-fA-F0-9]{6}", value) else None

    def bound(el, tag, key, default):
        if el is None:
            return default
        node = el.find("{*}" + tag)
        return _number(node.get(key)) / _EMU if node is not None else default

    def rel_id(el, key):
        return el.get("{http://schemas.openxmlformats.org/officeDocument/2006/relationships}" + key)

    canvas = None
    main = _xml(z.read("ppt/presentation.xml"))
    size = main.find("{*}sldSz")
    if size is not None:
        dims = tuple(_number(size.get(k)) / _EMU for k in ("cx", "cy"))
        if all(100 <= d <= 5000 for d in dims):
            doc.page = dims
    pw, ph = doc.page
    if dst is not None:
        from reportlab.pdfgen.canvas import Canvas
        from reportlab.lib.utils import ImageReader
        from reportlab.lib.colors import HexColor
        _pdf_fonts()
        canvas = Canvas(str(dst), pagesize=doc.page)
        canvas.setTitle(doc.title)
    order = links("ppt/presentation.xml")
    seen = set()
    for node in main.findall("{*}sldIdLst/{*}sldId"):
        path = order.get(rel_id(node, "id"))
        if path not in z.NameToInfo or path in seen:
            continue
        if seen:
            doc.blocks.append(Block(br=True))
        seen.add(path)
        current = _xml(z.read(path))
        rels = links(path)
        tree = current.find(".//{*}spTree")
        if tree is None:
            continue
        bg = color(current, ".//{*}bgPr/{*}solidFill/{*}srgbClr")
        if canvas and bg:
            canvas.setFillColor(HexColor("#" + bg))
            canvas.rect(0, 0, pw, ph, stroke=0, fill=1)
        for sh in tree.iter():
            if _local(sh.tag) not in ("sp", "pic", "graphicFrame", "cxnSp"):
                continue
            placeholder = sh.find(".//{*}ph")
            kind = placeholder.get("type") if placeholder is not None else ""
            title = kind in ("title", "ctrTitle")
            tr = sh.find(".//{*}xfrm")
            x = bound(tr, "off", "x", pw * .06)
            y = bound(tr, "off", "y", ph * (.32 if kind == "ctrTitle" else .065 if title else .26))
            w = bound(tr, "ext", "cx", pw * .88)
            h = bound(tr, "ext", "cy", ph * (.22 if title else .66))
            if w <= 0 or h <= 0:
                continue
            fill = color(sh, "{*}spPr/{*}solidFill/{*}srgbClr")
            if canvas and fill:
                canvas.setFillColor(HexColor("#" + fill))
                canvas.rect(x, ph - y - h, w, h, stroke=0, fill=1)
            pic = sh.find(".//{*}blip")
            if pic is not None:
                img = rels.get(rel_id(pic, "embed"))
                if img in z.NameToInfo:
                    previous = len(doc.blocks)
                    doc.zipped_picture(z, img, w, h)
                    if canvas and len(doc.blocks) > previous:
                        canvas.drawImage(ImageReader(io.BytesIO(doc.blocks[-1].image)), x, ph - y - h, w, h, mask="auto")
                else:
                    doc.skipped = True
            table = sh.find(".//{*}tbl")
            flow = []
            if table is not None:
                rows = [[" ".join(t.text or "" for t in cell.iterfind(".//{*}t")) for cell in row.findall("{*}tc")]
                        for row in table.findall("{*}tr")]
                if any(rows):
                    doc.blocks.append(Block(rows=rows))
                    if canvas:
                        flow.append(_table(doc.blocks[-1], w))
            for para in sh.findall("{*}txBody/{*}p"):
                pp = para.find("{*}pPr")
                align = pp.get("algn", "") if pp is not None else ""
                align = {"ctr": "center", "r": "right", "l": "left"}.get(align, "center" if title else "left")
                b = Block(level=1 if title else 0, align=align,
                          bullet=pp is not None and pp.find("{*}buChar") is not None)
                for run in para:
                    if _local(run.tag) == "br":
                        b.spans.append(Span("\n"))
                        continue
                    text = run.findtext("{*}t", "")
                    if not text:
                        continue
                    r = run.find("{*}rPr")
                    attrs = r.attrib if r is not None else {}
                    size = _number(attrs.get("sz")) / 100
                    clr = color(run, "{*}rPr/{*}solidFill/{*}srgbClr")
                    base = fill or bg
                    if not clr and base and sum(bytes.fromhex(base)) < 320 and canvas:
                        clr = "FFFFFF"
                    b.spans.append(Span(text, attrs.get("b") == "1", attrs.get("i") == "1",
                                        size=min(200, size) if size > 0 else None, color=clr))
                if b.spans:
                    doc.blocks.append(b)
                    if canvas:
                        flow.append(_paragraph(b, 33 if title else 20))
            if canvas and flow:
                heights = [item.wrap(w, 10000)[1] + 4 for item in flow]
                total = sum(heights)
                scale = min(1, h / max(1, total))
                offset = (h - total * scale) / 2 if title or placeholder is None else 0
                canvas.saveState()
                canvas.translate(x + w * (1 - scale) / 2, ph - y - offset)
                canvas.scale(scale, scale)
                current_y = 0
                for item, height in zip(flow, heights):
                    current_y -= height
                    item.drawOn(canvas, 0, current_y)
                canvas.restoreState()
        if canvas:
            canvas.showPage()
    if not seen:
        raise ValueError("У презентації немає слайдів.")
    if canvas:
        canvas.save()


def _pdf(doc, src, dst, target, options):
    import pypdfium2 as pdfium
    progress = options.get("_progress", lambda _: None)
    try:
        pdf = pdfium.PdfDocument(str(src))
    except pdfium.PdfiumError as exc:
        raise ValueError("Не вдалося відкрити PDF. Перевірте, чи він цілий і чи немає пароля.") from exc
    try:
        if len(pdf) < 1:
            raise ValueError("У PDF немає сторінок.")
        if target in _IMAGES or target == "pptx":
            fmt = target.split(".")[0]
            zipped = target.endswith(".zip")
            presentation = None
            if target == "pptx":
                from pptx import Presentation
                from pptx.util import Pt
                presentation = Presentation()
                fmt = "png"
                page = pdf[0]
                try:
                    pw, ph = page.get_size()
                finally:
                    page.close()
                resize = 960 / max(pw, ph)
                slide_w, slide_h = max(72, pw * resize), max(72, ph * resize)
                presentation.slide_width = Pt(slide_w)
                presentation.slide_height = Pt(slide_h)
                picture_bytes = 0
            quality = max(1, min(100, _number(options.get("quality"), 92)))
            scale = max(.1, min(4, _number(options.get("scale"), 100) / 100)) * 2
            archive = zipfile.ZipFile(dst, "w", allowZip64=True) if zipped else None
            try:
                page_count = len(pdf) if zipped or presentation is not None else 1
                last_progress = -1
                for index in range(page_count):
                    page = pdf[index]
                    try:
                        width, height = page.get_size()
                        if width * height * scale**2 > 48_000_000 or max(width, height) * scale > 32000:
                            raise ValueError("Завелика сторінка PDF. Зменште масштаб.")
                        bitmap = page.render(scale=scale, may_draw_forms=False)
                        try:
                            with bitmap.to_pil() as image:
                                buf = io.BytesIO()
                                image.convert("RGB").save(buf, "JPEG" if fmt == "jpg" else fmt.upper(), quality=quality)
                                if presentation is not None:
                                    picture_bytes += buf.tell()
                                    if picture_bytes > 400 * 1024**2:
                                        raise ValueError("Презентація завелика. Зменште масштаб або розділіть PDF.")
                                    slide = presentation.slides.add_slide(presentation.slide_layouts[6])
                                    fit = min(slide_w / width, slide_h / height)
                                    x, y = (slide_w - width * fit) / 2, (slide_h - height * fit) / 2
                                    buf.seek(0)
                                    slide.shapes.add_picture(buf, Pt(x), Pt(y), Pt(width * fit), Pt(height * fit))
                                elif zipped:
                                    archive.writestr(f"page-{index + 1:04d}.{fmt}", buf.getvalue())
                                else:
                                    dst.write_bytes(buf.getvalue())
                        finally:
                            bitmap.close()
                    finally:
                        page.close()
                    pct = (index + 1) * 95 // page_count
                    if pct > last_progress:
                        progress(pct)
                        last_progress = pct
            finally:
                if archive:
                    archive.close()
            if presentation is not None:
                presentation.save(str(dst))
                return "Кожна сторінка стала окремим слайдом-зображенням. Текст не можна редагувати."
            return "Збережено лише першу сторінку. Для всіх сторінок виберіть ZIP." if not zipped and len(pdf) > 1 else None
        chars = 0
        scans = 0
        last_progress = -1
        for index in range(len(pdf)):
            page = pdf[index]
            try:
                tp = page.get_textpage()
                try:
                    text = clean(tp.get_text_bounded())
                finally:
                    tp.close()
                if index:
                    doc.blocks.append(Block(br=True))
                # Keep a page without extractable text in its original position.
                if target == "docx" and not text.strip():
                    width, height = page.get_size()
                    if min(width, height) <= 0:
                        raise ValueError("Не вдалося відкрити PDF. Перевірте, чи він цілий і чи немає пароля.")
                    scale = min(2 * _number(options.get("scale"), 100) / 100, 2900 / max(width, height))
                    if doc.image_pixels + width * height * scale**2 > 130_000_000:
                        raise ValueError("Документ завеликий. Розділіть його на частини.")
                    bitmap = page.render(scale=scale, may_draw_forms=False)
                    try:
                        with bitmap.to_pil() as image:
                            buf = io.BytesIO()
                            image.convert("RGB").save(buf, "PNG")
                            fit = min(486 / width, 673 / height)
                            doc.picture(buf.getvalue(), width * fit, height * fit)
                            if doc.skipped or doc.media_bytes > 220 * 1024**2:
                                raise ValueError("Документ завеликий. Розділіть його на частини.")
                            doc.blocks[-1].after = 0
                            scans += 1
                            text = ""
                    finally:
                        bitmap.close()
            finally:
                page.close()
            chars += len(text)
            if chars > 8_000_000:
                raise ValueError("Забагато тексту у PDF. Розділіть документ на частини.")
            for line in text.splitlines():
                doc.paragraph(line, after=1)
            pct = (index + 1) * 60 // len(pdf)
            if pct > last_progress:
                progress(pct)
                last_progress = pct
        if scans:
            return "Сторінки без текстового шару вставлено як зображення. Текст на них не редагується."
        if not any(b.text.strip() for b in doc.blocks):
            raise ValueError("У PDF немає текстового шару. Для сканів потрібне розпізнавання тексту.")
        return "Вилучено текст без зображень і початкової верстки."
    finally:
        pdf.close()


def _to_docx(doc, dst):
    from docx import Document
    from docx.enum.text import WD_ALIGN_PARAGRAPH
    from docx.shared import Pt, RGBColor
    result = Document()
    result.core_properties.title = doc.title[:240]
    page = result.sections[0]
    page.page_width, page.page_height = map(Pt, doc.page)
    l, r, t, btm = doc.margins
    page.left_margin, page.right_margin = Pt(l), Pt(r)
    page.top_margin, page.bottom_margin = Pt(t), Pt(btm)
    body = result.styles["Normal"]
    body.font.name = "Calibri"
    body.font.size = Pt(11)
    for b in doc.blocks:
        if b.br:
            result.add_page_break()
            continue
        if b.rows:
            cols = max(map(len, b.rows))
            if cols > 63 or cols * len(b.rows) > 100_000:
                for row in b.rows:
                    result.add_paragraph("\t".join(row))
                continue
            table = result.add_table(rows=len(b.rows), cols=cols)
            table.style = "Table Grid"
            for row, values in zip(table.rows, b.rows):
                for cell, value in zip(row.cells, values):
                    cell.text = value
            continue
        p = result.add_paragraph(style=f"Heading {b.level}" if b.level else "List Bullet" if b.bullet else None)
        p.alignment = {"center": WD_ALIGN_PARAGRAPH.CENTER, "right": WD_ALIGN_PARAGRAPH.RIGHT,
                       "justify": WD_ALIGN_PARAGRAPH.JUSTIFY}.get(b.align, WD_ALIGN_PARAGRAPH.LEFT)
        p.paragraph_format.space_after = Pt(b.after)
        p.paragraph_format.space_before = Pt(b.before)
        if b.image:
            scale = min(1, (doc.page[0] - l - r) / b.width, (doc.page[1] - t - btm) / b.height)
            p.add_run().add_picture(io.BytesIO(b.image), width=Pt(b.width * scale), height=Pt(b.height * scale))
            continue
        for span in b.spans:
            run = p.add_run(span.text)
            run.bold = span.bold or bool(b.level)
            run.italic = span.italic
            run.underline = span.underline
            if span.size:
                run.font.size = Pt(max(1, min(200, span.size)))
            if span.color:
                run.font.color.rgb = RGBColor.from_string(span.color)
            if span.face:
                run.font.name = {"serif": "Times New Roman", "mono": "Consolas"}.get(span.face, "Calibri")
    result.save(str(dst))


def _html_body(doc, images=None):
    result = []
    for b in doc.blocks:
        if b.br:
            result.append('<hr style="break-before:page;border:0"/>')
        elif b.image:
            if images is None:
                path = "data:image/png;base64," + base64.b64encode(b.image).decode("ascii")
            else:
                path = f"image-{len(images)+1}.png"
                images[path] = b.image
            result.append(f'<p style="text-align:{b.align}"><img alt="" src="{path}" style="max-width:100%"/></p>')
        elif b.rows:
            result.append("<table>")
            for row in b.rows:
                result.append("<tr>" + "".join("<td>" + html.escape(v) + "</td>" for v in row) + "</tr>")
            result.append("</table>")
        else:
            node = "h" + str(b.level) if b.level else "p"
            result.append(f'<{node} style="text-align:{b.align}">')
            if b.bullet:
                result.append("• ")
            for span in b.spans:
                value = html.escape(span.text).replace("\n", "<br/>")
                for tag, on in (("b", span.bold), ("i", span.italic), ("u", span.underline), ("code", span.face == "mono")):
                    if on:
                        value = f"<{tag}>{value}</{tag}>"
                css = (f"color:#{span.color};" if span.color else "") + (f"font-size:{span.size}pt;" if span.size else "")
                result.append(f'<span style="{css}">{value}</span>' if css else value)
            result.append(f"</{node}>")
    return "".join(result)


_CSS = ("body{margin:2em auto;padding:0 1em;max-width:52em;font:1em/1.5 sans-serif;color:#171717}"
        "p,td{white-space:pre-wrap;overflow-wrap:anywhere}table{border-collapse:collapse}"
        "td{border:1px solid #bec3ca;padding:.3em .6em}")


def _to_epub(doc, dst):
    from datetime import datetime, timezone

    images = {}
    title = html.escape(doc.title)
    body = _html_body(doc, images)
    uid = uuid.uuid4()
    now = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    with zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("mimetype", "application/epub+zip", compress_type=zipfile.ZIP_STORED)
        z.writestr("META-INF/container.xml",
                   '<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">'
                   '<rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/>'
                   '</rootfiles></container>')
        extra = ""
        for i, (path, blob) in enumerate(images.items()):
            z.writestr(path, blob)
            extra += f'<item id="img{i}" href="{path}" media-type="image/png"/>'
        z.writestr("book.opf", '<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">'
                   '<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">'
                   f'<dc:identifier id="uid">urn:uuid:{uid}</dc:identifier><dc:title>{title}</dc:title>'
                   f'<dc:language>und</dc:language><meta property="dcterms:modified">{now}</meta></metadata>'
                   '<manifest><item id="body" href="text.xhtml" media-type="application/xhtml+xml"/>'
                   '<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>'
                   f'{extra}</manifest><spine><itemref idref="body"/></spine></package>')
        z.writestr("nav.xhtml", '<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">'
                   f'<head><title>{title}</title></head><body><nav epub:type="toc"><ol>'
                   f'<li><a href="text.xhtml">{title}</a></li></ol></nav></body></html>')
        z.writestr("text.xhtml", '<html xmlns="http://www.w3.org/1999/xhtml">'
                   f'<head><title>{title}</title><style>{_CSS}</style></head><body>{body}</body></html>')


def _to_odt(doc, dst):
    mime = "application/vnd.oasis.opendocument.text"
    ns = "urn:oasis:names:tc:opendocument:xmlns:"
    namespaces = " ".join(f'xmlns:{name}="{ns}{name}:1.0"'
                          for name in ("office", "text", "table", "style", "fo", "draw"))
    namespaces = namespaces.replace(ns + "fo:1.0", ns + "xsl-fo-compatible:1.0")
    namespaces = namespaces.replace(ns + "draw:1.0", ns + "drawing:1.0")
    namespaces += f' xmlns:svg="{ns}svg-compatible:1.0" xmlns:xlink="http://www.w3.org/1999/xlink"'
    rows = [f'<office:document-content {namespaces} office:version="1.2"><office:automatic-styles>'
            '<style:style style:name="break" style:family="paragraph">'
            '<style:paragraph-properties fo:break-before="page"/></style:style>']
    for flags in range(1, 8):
        props = (' fo:font-weight="bold"' if flags & 1 else "") + (' fo:font-style="italic"' if flags & 2 else "")
        props += ' style:text-underline-style="solid"' if flags & 4 else ""
        rows.append(f'<style:style style:name="s{flags}" style:family="text"><style:text-properties{props}/></style:style>')
    rows.append("</office:automatic-styles><office:body><office:text>")
    manifest = [f'<manifest:manifest xmlns:manifest="{ns}manifest:1.0" manifest:version="1.2">'
                f'<manifest:file-entry manifest:media-type="{mime}" manifest:full-path="/"/>'
                '<manifest:file-entry manifest:media-type="text/xml" manifest:full-path="content.xml"/>']
    with zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("mimetype", mime, compress_type=zipfile.ZIP_STORED)
        for idx, b in enumerate(doc.blocks):
            if b.br:
                rows.append('<text:p text:style-name="break"/>')
            elif b.image:
                path = f"Pictures/image-{idx}.png"
                z.writestr(path, b.image)
                manifest.append(f'<manifest:file-entry manifest:media-type="image/png" manifest:full-path="{path}"/>')
                factor = min(1, 440 / b.width, 680 / b.height)
                rows.append('<text:p><draw:frame text:anchor-type="as-char" '
                            f'svg:width="{b.width * factor:.2f}pt" svg:height="{b.height * factor:.2f}pt">'
                            f'<draw:image xlink:href="{path}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/>'
                            '</draw:frame></text:p>')
            elif b.rows:
                rows.append(f'<table:table table:name="Table{idx}">')
                rows.append(f'<table:table-column table:number-columns-repeated="{max(map(len, b.rows))}"/>')
                for row in b.rows:
                    rows.append("<table:table-row>")
                    for cell in row:
                        rows.append('<table:table-cell office:value-type="string"><text:p>' + html.escape(cell)
                                    + "</text:p></table:table-cell>")
                    rows.append("</table:table-row>")
                rows.append("</table:table>")
            else:
                rows.append(f'<text:h text:outline-level="{b.level}">' if b.level else "<text:p>")
                if b.bullet:
                    rows.append("• ")
                for span in b.spans:
                    flags = span.bold + 2 * span.italic + 4 * span.underline
                    content = html.escape(span.text).replace("\n", "<text:line-break/>").replace("\t", "<text:tab/>")
                    rows.append(f'<text:span text:style-name="s{flags}">{content}</text:span>' if flags else content)
                rows.append("</text:h>" if b.level else "</text:p>")
        rows.append("</office:text></office:body></office:document-content>")
        manifest.append("</manifest:manifest>")
        z.writestr("content.xml", "".join(rows))
        z.writestr("META-INF/manifest.xml", "".join(manifest))


def _to_rtf(doc, dst):
    def escaped(text):
        result = []
        for ch in text:
            if ch in "\\{}":
                result.append("\\" + ch)
            elif ch in "\n\t":
                result.append("\\line " if ch == "\n" else "\\tab ")
            elif ord(ch) < 128:
                result.append(ch)
            else:
                raw = ch.encode("utf-16-le")
                for i in range(0, len(raw), 2):
                    result.append("\\u" + str(int.from_bytes(raw[i:i+2], "little", signed=True)) + "?")
        return "".join(result)

    result = [r"{\rtf1\ansi\deff0{\fonttbl{\f0\fswiss Arial;}}\uc1\f0\fs22 "]
    for b in doc.blocks:
        if b.br:
            result.append(r"\page ")
        elif b.rows:
            for row in b.rows:
                result.append(escaped("\t".join(row)) + r"\par ")
        elif b.image:
            result.append(r"{\pict\pngblip\picwgoal" + str(int(b.width * 20)) + r"\pichgoal"
                          + str(int(b.height * 20)) + " " + b.image.hex() + r"}\par ")
        else:
            result.append(r"\pard" + {"center": r"\qc", "right": r"\qr", "justify": r"\qj"}.get(b.align, r"\ql") + " ")
            if b.bullet:
                result.append(r"\bullet ")
            for span in b.spans:
                size = span.size or (11, 20, 16, 14, 13, 12, 11)[b.level]
                result.append(r"{\fs" + str(int(size * 2)) + (r"\b" if span.bold or b.level else "")
                              + (r"\i" if span.italic else "") + (r"\ul" if span.underline else "")
                              + " " + escaped(span.text) + "}")
            result.append(r"\par ")
    result.append("}")
    dst.write_text("".join(result), encoding="ascii")


def _plain(doc, markdown):
    lines = []
    for b in doc.blocks:
        if b.br:
            lines.append("\n---\n" if markdown else "\f")
        elif b.rows:
            lines.extend("\t".join(row) for row in b.rows)
        elif not b.image:
            if markdown:
                prefix = "#" * b.level + " " if b.level else "- " if b.bullet else ""
                result = []
                for span in b.spans:
                    marker = ("**" if span.bold else "") + ("*" if span.italic else "")
                    result.append(marker + html.escape(span.text, quote=False) + marker)
                lines.append(prefix + "".join(result))
            else:
                lines.append(("• " if b.bullet else "") + b.text)
    return ("\n\n" if markdown else "\n").join(lines)


def convert(src: Path, dst: Path, target: str, options: dict) -> str | None:
    src, dst = Path(src), Path(dst)
    fmt = src.suffix.lower().lstrip(".")
    if target not in routes().get(fmt, []):
        raise ValueError("Це перетворення документа не підтримується.")
    doc = Doc(clean(src.stem))
    warn = None
    try:
        if fmt == "pdf":
            warn = _pdf(doc, src, dst, target, options)
            if target in _IMAGES or target == "pptx":
                return warn
        elif fmt == "doc":
            _legacy_word(doc, src)
            warn = "З DOC перенесено основний текст без початкового оформлення, зображень і макросів."
        elif fmt in (*_WORD, *_SLIDES, "epub", "odt", "odp"):
            with zipfile.ZipFile(src) as z:
                _check_zip(z)
                if fmt in _WORD:
                    _word(doc, z)
                elif fmt in _SLIDES:
                    _slides(doc, z, dst if target == "pdf" else None)
                    if target == "pdf":
                        return "Оформлення слайдів наближене. Анімації й окремі об’єкти не перенесено."
                elif fmt == "epub":
                    _epub(doc, z)
                else:
                    _open_document(doc, _xml(z.read("content.xml")), z)
        else:
            if src.stat().st_size > 48 * 1024**2:
                raise ValueError("Текстовий документ завеликий. Розділіть його на частини.")
            data = src.read_bytes()
            if fmt == "rtf":
                _rtf(doc, data)
            elif fmt == "fb2":
                _fb2(doc, _xml(data))
            elif fmt == "fodt":
                _open_document(doc, _xml(data))
            elif fmt in _HTML:
                _html(doc, data)
            elif fmt in _MD:
                _markdown(doc, clean(_decode(data)))
            else:
                for i, page in enumerate(_decode(data).split("\f")):
                    if i:
                        doc.blocks.append(Block(br=True))
                    for line in page.splitlines():
                        doc.paragraph(line, after=1)
        has_text = any(b.text.strip() or b.rows for b in doc.blocks)
        if not has_text and (target in ("txt", "md") or not any(b.image for b in doc.blocks)):
            raise ValueError("Документ не містить доступного тексту для цього перетворення.")
        if len(doc.blocks) > 175_000 or sum(len(b.text) for b in doc.blocks) > 8_000_000:
            raise ValueError("Документ завеликий. Розділіть його на частини.")
        if target == "pdf":
            _to_pdf(doc, dst)
        elif target == "docx":
            _to_docx(doc, dst)
        elif target == "html":
            dst.write_text('<!doctype html><html><head><meta charset="utf-8"><title>' + html.escape(doc.title)
                           + "</title><style>" + _CSS + "</style></head><body>" + _html_body(doc) + "</body></html>",
                           encoding="utf-8")
        elif target == "epub":
            _to_epub(doc, dst)
        elif target == "odt":
            _to_odt(doc, dst)
        elif target == "rtf":
            _to_rtf(doc, dst)
        else:
            dst.write_text(_plain(doc, target == "md"), encoding="utf-8")
        if warn:
            return warn
        if target in ("txt", "md") and fmt != "txt":
            return "Збережено текст без зображень і початкової верстки."
        if doc.skipped:
            return "Деякі зображення чи об’єкти не вдалося перенести."
        if fmt != "txt":
            return "Збережено основний вміст. Складне оформлення може відрізнятися."
        return None
    except (zipfile.BadZipFile, KeyError) as exc:
        raise ValueError("Документ пошкоджено, зашифровано або його формат не відповідає розширенню.") from exc
    except (UnicodeError, SyntaxError) as exc:
        raise ValueError("Не вдалося прочитати розмітку або кодування документа.") from exc
