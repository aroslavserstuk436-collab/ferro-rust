"""Read local messages, contacts and calendar entries without resolving any links."""
import csv
import html
import json
import mailbox
import quopri
import re
from email import policy
from email.errors import MessageError
from email.parser import BytesParser
from html.parser import HTMLParser
from pathlib import Path

_MAIL = ("eml", "mbox")
_CONTACT = ("vcf", "vcard")
_EVENT = ("ics", "vcs")
_LIMIT = "Забагато даних. Розділіть файл на менші частини."
_ERROR = "Не вдалося прочитати записи. Перевірте формат файлу."
_TITLE = {"eml": "Лист", "mbox": "Пошта", "vcf": "Контакти", "vcard": "Контакти",
          "ics": "Календар", "vcs": "Календар"}


def routes():
    return {fmt: ["txt", "html", "json", "csv"] if fmt in _MAIL else ["csv", "json", "txt", "html"]
            for fmt in _TITLE}


class _VisibleText(HTMLParser):
    """Handle simple HTML-only MIME bodies. Drop the markup and all its attributes."""
    hidden = {"script", "style", "head", "template", "svg", "iframe", "noscript", "object"}
    blocks = {"br", "hr", "div", "p", "li", "tr", "blockquote", "h1", "h2", "h3", "pre"}

    def __init__(self):
        super().__init__()
        self.parts = []
        self.depth = 0

    def handle_starttag(self, tag, attrs):
        if tag in self.hidden:
            self.depth += 1
        elif not self.depth and tag in self.blocks:
            self.parts.append("\n")
        elif not self.depth and tag in ("td", "th"):
            self.parts.append(" ")

    def handle_endtag(self, tag):
        if tag in self.hidden:
            self.depth = max(0, self.depth - 1)
        elif not self.depth and tag in self.blocks:
            self.parts.append("\n")

    def handle_data(self, data):
        if not self.depth:
            self.parts.append(data)

    def extract(self, data):
        self.feed(data)
        self.close()
        return "\n".join(line.strip() for line in "".join(self.parts).splitlines() if line.strip())


def _decode(raw, charset=None):
    for codec in (charset, "utf-8-sig", "cp1251"):
        if codec:
            try:
                return raw.decode(codec)
            except (UnicodeError, LookupError, ValueError):
                pass
    return raw.decode("utf-8", "replace")


def _body(part, depth=0):
    if depth > 32:
        raise ValueError(_LIMIT)
    if part.get_content_disposition() == "attachment" or part.get_filename():
        return ""
    kind = part.get_content_type()
    if part.get_content_maintype() == "multipart" and part.is_multipart():
        parts = list(part.iter_parts())
        if kind == "multipart/alternative":
            parts.sort(key=lambda p: p.get_content_type() != "text/plain")
        for child in parts:
            candidate = _body(child, depth + 1)
            if candidate:
                return candidate
        return ""
    if kind not in ("text/plain", "text/html") or part.is_multipart():
        return ""
    content = _decode(part.get_payload(decode=True) or b"", part.get_content_charset())
    if kind == "text/html":
        return _VisibleText().extract(content)
    return content.replace("\r\n", "\n").strip()


def _mail(raw):
    if len(raw) > 64 << 20:
        raise ValueError(_LIMIT)
    msg = BytesParser(policy=policy.default).parsebytes(raw)
    if not any(name in msg for name in ("Subject", "Date", "From", "To", "Message-ID", "Content-Type")):
        raise ValueError(_ERROR)
    return {"Тема": str(msg.get("Subject", "")), "Від": str(msg.get("From", "")),
            "Кому": str(msg.get("To", "")), "Копія": str(msg.get("Cc", "")),
            "Дата": str(msg.get("Date", "")), "Текст": _body(msg)}


def _messages(path, fmt):
    if fmt == "eml":
        yield _mail(path.read_bytes())
        return
    box = mailbox.mbox(str(path), create=False)
    try:
        for key in box.iterkeys():
            yield _mail(box.get_bytes(key))
    finally:
        box.close()


def _unfold(text):
    current = []
    qp = False
    for line in text.splitlines():
        if current and qp and current[-1].endswith("="):
            current[-1] = current[-1][:-1]
            current.append(line.lstrip(" \t"))
        elif current and line.startswith((" ", "\t")):
            current.append(line[1:])
        else:
            if current:
                yield "".join(current)
            current = [line]
            qp = "QUOTED-PRINTABLE" in line[:512].partition(":")[0].upper()
    if current:
        yield "".join(current)


def _display_date(value, params):
    date = re.fullmatch(r"(\d{4})(\d\d)(\d\d)(?:T(\d\d)(\d\d)(\d\d)?)?(Z?)", value)
    if not date:
        return value
    out = f"{date[1]}-{date[2]}-{date[3]}"
    if date[4]:
        out += f" {date[4]}:{date[5]}"
        if date[6] and date[6] != "00":
            out += ":" + date[6]
        zone = "UTC" if date[7] else params.get("TZID")
        if zone:
            out += " " + zone
    return out


def _value(key, data, params):
    if params.get("ENCODING", "").upper() == "QUOTED-PRINTABLE":
        data = _decode(quopri.decodestring(data.encode("utf-8")), params.get("CHARSET"))
    if key in ("N", "ADR", "ORG"):
        parts = [part for part in re.split(r"(?<!\\);", data) if part]
        data = (", " if key == "ADR" else " ").join(parts)
    data = re.sub(r"\\([nN,;\\])", lambda match: "\n" if match[1] in "nN" else match[1], data)
    if key in ("DTSTART", "DTEND", "DUE", "BDAY"):
        data = _display_date(data, params)
    if key in ("EMAIL", "TEL", "ATTENDEE", "ORGANIZER"):
        data = re.sub(r"^(?:tel|mailto):", "", data, flags=re.I)
        if params.get("CN"):
            data = f"{params['CN']} <{data}>"
    return data.strip()


_FIELDS = {
    "FN": "Ім’я", "TEL": "Телефон", "EMAIL": "Електронна пошта",
    "ORG": "Організація", "TITLE": "Посада", "ADR": "Адреса",
    "URL": "Сайт", "BDAY": "День народження", "NOTE": "Примітки"
}
_CAL_FIELDS = {
    "SUMMARY": "Назва", "DTSTART": "Початок", "DTEND": "Кінець", "DUE": "Термін",
    "DURATION": "Тривалість", "LOCATION": "Місце", "DESCRIPTION": "Опис",
    "ORGANIZER": "Організатор", "ATTENDEE": "Учасники", "RRULE": "Повторення",
    "URL": "Посилання", "STATUS": "Статус"
}


def _cards(path, fmt):
    raw = path.read_bytes()
    text = _decode(raw, "utf-16" if raw.startswith((b"\xff\xfe", b"\xfe\xff")) else None)
    calendar = fmt in _EVENT
    schema = _CAL_FIELDS if calendar else _FIELDS
    tags = ("VEVENT", "VTODO", "VJOURNAL") if calendar else ("VCARD",)
    section, depth, entries = None, 0, {}
    for line in _unfold(text):
        label, sep, data = line.partition(":")
        if not sep or len(label) > 4096:
            continue
        field, *attributes = label.split(";")
        field = field.split(".")[-1].upper()
        if field == "BEGIN":
            if section:
                depth += 1
            elif data.strip().upper() in tags:
                section, depth, entries = data.strip().upper(), 0, {}
        elif field == "END" and section:
            if depth:
                depth -= 1
            elif data.strip().upper() == section:
                if not calendar and not entries.get("FN"):
                    entries["FN"] = entries.get("N", [])
                row = {title: "\n".join(entries.get(key, [])) for key, title in schema.items()}
                if calendar:
                    row["Тип"] = {"VEVENT": "Подія", "VTODO": "Завдання", "VJOURNAL": "Запис"}[section]
                if any(row.values()):
                    yield row
                section = None
        elif section and not depth and (field in schema or field == "N"):
            params = {}
            for attr in attributes:
                key, _, val = attr.partition("=")
                params[key.upper()] = val.strip('"')
            if params.get("ENCODING", "").upper() in ("B", "BASE64"):
                continue
            value = _value(field, data, params)
            if value:
                entries.setdefault(field, []).append(value)
    if section:
        raise ValueError(_ERROR)


def _csv_safe(value):
    if value.lstrip().startswith(("=", "+", "-", "@")) or value.startswith(("\r", "\n", "\t")):
        return "'" + value
    return value


_HTML = """<!doctype html><html lang="uk"><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title}</title>
<style>body{{font:16px/1.5 system-ui,sans-serif;max-width:54rem;margin:auto;padding:1rem;background:#f1f4fa;color:#16243c}}
article{{background:white;margin-bottom:1rem;padding:1.3rem;border:1px solid #dce4ee;border-radius:1rem;break-inside:avoid}}
h2{{font-size:1.1rem;margin:0;color:#294190}}dt{{font-size:.85rem;color:#51617a}}
dd{{margin:0 0 .7rem;overflow-wrap:anywhere;white-space:pre-wrap}}dl{{margin-bottom:0}}</style>
<body><h1>{title}</h1>
"""


def _save(dst, target, title, records):
    with dst.open("w", encoding="utf-8-sig" if target == "csv" else "utf-8", newline="") as out:
        count = 0
        if target == "html":
            out.write(_HTML.format(title=title))
        elif target == "csv":
            writer = csv.writer(out, delimiter=";", quoting=csv.QUOTE_ALL)
        elif target == "json":
            out.write("[\n")
        for count, row in enumerate(records, 1):
            if count > 100000:
                raise ValueError(_LIMIT)
            if target == "txt":
                text = "\n".join(f"{key} — {value}" for key, value in row.items() if value)
                out.write(("\n" if count > 1 else "") + text + "\n")
            elif target == "csv":
                if count == 1:
                    writer.writerow(row.keys())
                writer.writerow(_csv_safe(value) for value in row.values())
            elif target == "json":
                if count > 1:
                    out.write(",\n")
                json.dump(row, out, ensure_ascii=False, indent=2)
            else:
                out.write(f"<article><h2>№ {count}</h2><dl>")
                for key, value in row.items():
                    if value:
                        out.write(f"<dt>{html.escape(key)}</dt><dd>{html.escape(value)}</dd>")
                out.write("</dl></article>\n")
        if not count:
            raise ValueError(_ERROR)
        if target == "html":
            out.write("</body></html>\n")
        elif target == "json":
            out.write("\n]\n")


def convert(src: Path, dst: Path, target: str, options: dict):
    fmt = src.suffix[1:].lower()
    if target not in routes().get(fmt, []):
        raise ValueError("Перетворення в цей формат недоступне.")
    if src.stat().st_size > (256 << 20 if fmt == "mbox" else 64 << 20):
        raise ValueError(_LIMIT)
    if src.resolve() == dst.resolve() or dst.exists() and src.samefile(dst):
        raise ValueError("Оберіть іншу назву для результату.")
    records = _messages(src, fmt) if fmt in _MAIL else _cards(src, fmt)
    new = not dst.exists()
    try:
        _save(dst, target, _TITLE[fmt], records)
    except Exception as exc:
        if new:
            dst.unlink(missing_ok=True)
        if isinstance(exc, (MessageError, mailbox.Error, RecursionError, UnicodeError, IndexError, AssertionError)):
            raise ValueError(_ERROR) from exc
        raise
    finally:
        records.close()
    if fmt in _MAIL:
        return "Збережено заголовки й текст листів без вкладень і зовнішнього вмісту."
    if fmt in _EVENT:
        return "Збережено записи календаря без нагадувань. Події, що повторюються, подано одним записом."
    return "Збережено основні поля контактів без фотографій і вкладень."
