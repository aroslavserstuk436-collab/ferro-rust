"""Local table and structured-data conversions. Workbooks are read row by row."""
from __future__ import annotations

import codecs
import csv
import datetime as dt
import html
import importlib.util
import io
import json
import os
from pathlib import Path
import re
import shutil
import tempfile
import tomllib
import zipfile
from contextlib import ExitStack
from itertools import chain, zip_longest


def _available(name):
    return importlib.util.find_spec(name) is not None


def routes() -> dict[str, list[str]]:
    office = ["xlsx", "xlsm", "xltx", "xltm", "ods"]
    if _available("xlrd"):
        office.append("xls")
    data = ["json", "jsonl", "ndjson", "xml", "toml"]
    formats = ["xlsx", "csv", "ods", "pdf", "json", "tsv", "html", "xml", "jsonl", "md", "txt"]
    if _available("yaml"):
        data.extend(["yaml", "yml"])
        formats.append("yaml")
    result = {}
    for source in office + ["csv", "tsv", "tab"] + data:
        preferred = {
            "xlsx": "pdf", "toml": "json", "yaml": "json", "yml": "json",
            "xml": "json", "json": "csv", "jsonl": "json", "ndjson": "json",
        }.get(source, "xlsx")
        result[source] = [preferred] + [
            ext for ext in formats if ext != preferred and ext != source
            and (source, ext) not in {("yml", "yaml"), ("ndjson", "jsonl"), ("tab", "tsv")}
        ]
    return result


_MAX_TREE = 64 * 1024 ** 2
_MAX_COLS = 16_384
_MAX_ROWS = 1_048_576
_XML_BAD = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\ud800-\udfff\ufffe\uffff]")
_DANGEROUS = re.compile(r"^[\s\ufeff]*[=+\-@＝＋－＠]")
_NUMBER = re.compile(r"[+-]?(?:\d+(?:[.,]\d*)?|[.,]\d+)(?:[Ee][+-]?\d+)?")
_TOO_BIG = "Завеликий файл або таблиця. Спробуйте розділити дані на менші файли."
_FORMULAS = "Збережено значення клітинок без макросів, оформлення й активних формул."
_HEADER = "Перший рядок використано як назви полів."


def _string(value):
    if value is None:
        return ""
    if isinstance(value, (dt.date, dt.time)):
        return value.isoformat()
    if isinstance(value, (dict, list)):
        return _json(value)
    if isinstance(value, bool):
        return "true" if value else "false"
    return str(value)


def _json(data):
    return json.dumps(data, ensure_ascii=False, allow_nan=False, default=_string, separators=(",", ":"))


def _encoding(path):
    with path.open("rb") as source:
        prefix = source.read(131072)
    if prefix.startswith((codecs.BOM_UTF32_LE, codecs.BOM_UTF32_BE)):
        return "utf-32"
    if prefix.startswith((codecs.BOM_UTF16_LE, codecs.BOM_UTF16_BE)):
        return "utf-16"
    try:
        codecs.getincrementaldecoder("utf-8-sig")().decode(prefix, final=False)
        return "utf-8-sig"
    except UnicodeDecodeError:
        return "cp1251"


def _csv_rows(path, ext):
    with path.open(encoding=_encoding(path), newline="") as src:
        delim = "\t"
        if ext == "csv":
            sample = src.read(8192)
            src.seek(0)
            if re.fullmatch(r"(?i)sep=[;,|\t]", sample.split("\n", 1)[0].rstrip("\r")):
                delim = src.readline()[4]
            else:
                try:
                    delim = csv.Sniffer().sniff(sample, delimiters=",;\t|").delimiter
                except csv.Error:
                    first = sample.partition("\n")[0]
                    delim = max(",;\t|", key=first.count)
        csv.field_size_limit(16 * 1024 ** 2)
        yield from csv.reader(src, delimiter=delim)


def _zip_check(path):
    with zipfile.ZipFile(path) as z:
        if sum(item.file_size for item in z.infolist()) > 1024 ** 3:
            raise ValueError(_TOO_BIG)


def _excel(path, stack, notes):
    from openpyxl import load_workbook
    _zip_check(path)
    # The cached workbook supplies displayed formula values. Its twin supplies
    # literal formula text for documents that have not been recalculated yet.
    values = load_workbook(path, read_only=True, data_only=True, keep_links=False)
    stack.callback(values.close)
    formulas = load_workbook(path, read_only=True, data_only=False, keep_links=False)
    stack.callback(formulas.close)

    def rows(sheet, raw):
        sheet.reset_dimensions()
        raw.reset_dimensions()
        for row, cells in zip(sheet.values, raw.iter_rows()):
            result = list(row)
            for col, cell in enumerate(cells):
                if cell.data_type == "f" and result[col] is None:
                    result[col] = getattr(cell.value, "text", None) or str(cell.value)
                    notes.add("Для формул без обчисленого результату записано їхній текст.")
            while result and result[-1] is None:
                result.pop()
            yield result

    sheets = [(s.title, rows(s, formulas[s.title])) for s in values.worksheets if s.sheet_state == "visible"]
    if len(sheets) < len(values.worksheets):
        notes.add("Приховані аркуші пропущено.")
    return sheets


def _xls(path, stack, notes):
    import xlrd
    book = xlrd.open_workbook(str(path), on_demand=True, ragged_rows=True, logfile=io.StringIO())
    stack.callback(book.release_resources)

    def value(cell):
        if cell.ctype == xlrd.XL_CELL_DATE:
            return xlrd.xldate_as_datetime(cell.value, book.datemode)
        if cell.ctype == xlrd.XL_CELL_BOOLEAN:
            return bool(cell.value)
        if cell.ctype == xlrd.XL_CELL_ERROR:
            return xlrd.error_text_from_code.get(cell.value, "#ERROR")
        if cell.ctype == xlrd.XL_CELL_NUMBER and cell.value.is_integer():
            return int(cell.value)
        return cell.value

    def rows(sheet):
        for i in range(sheet.nrows):
            yield [value(cell) for cell in sheet.row(i)]

    sheets = []
    for sheet in book.sheets():
        if sheet.visibility == 0:
            sheets.append((sheet.name, rows(sheet)))
        else:
            notes.add("Приховані аркуші пропущено.")
    return sheets


def _parse_xml(stream):
    from lxml import etree as xml
    tree = xml.parse(stream, xml.XMLParser(resolve_entities=False, load_dtd=False, no_network=True,
                                        remove_comments=True, remove_pis=True))
    if tree.docinfo.doctype:
        raise ValueError("XML із зовнішніми або вбудованими DTD не підтримується.")
    return tree.getroot()


_OD_NS = "urn:oasis:names:tc:opendocument:xmlns:"
_OD = {k: _OD_NS + k + ":1.0" for k in ("office", "table", "text")}
_T, _O, _X = ["{" + _OD[k] + "}" for k in ("table", "office", "text")]


def _od_text(element):
    items = [element.text or ""]
    size = len(items[0])
    for child in element:
        if child.tag == _X + "s":
            spaces = int(child.get(_X + "c", "1"))
            if not 1 <= spaces <= 1_048_576:
                raise ValueError(_TOO_BIG)
            items.append(" " * spaces)
        elif child.tag in (_X + "tab", _X + "line-break"):
            items.append("\t" if child.tag.endswith("tab") else "\n")
        else:
            items.append(_od_text(child))
        items.append(child.tail or "")
        size += len(items[-1]) + len(items[-2])
        if size > 1_048_576:
            raise ValueError(_TOO_BIG)
    return "".join(items)


def _od_value(cell):
    kind = cell.get(_O + "value-type")
    if kind in ("float", "percentage", "currency") and _O + "value" in cell.attrib:
        number = float(cell.get(_O + "value"))
        return int(number) if number.is_integer() else number
    if kind == "boolean":
        return cell.get(_O + "boolean-value") == "true"
    if kind == "date":
        return cell.get(_O + "date-value")
    paragraphs = cell.findall(_X + "p")
    if paragraphs:
        buffer = io.StringIO()
        for idx, p in enumerate(paragraphs):
            if idx:
                buffer.write("\n")
            buffer.write(_od_text(p))
            if buffer.tell() > 1_048_576:
                raise ValueError(_TOO_BIG)
        return buffer.getvalue()
    return cell.get(_O + "string-value")


def _ods_rows(sheet):
    blanks = count = expanded = 0
    for row in sheet.iter(_T + "table-row"):
        repeat = int(row.get(_T + "number-rows-repeated", "1"))
        values, spaces = [], 0
        for cell in row:
            if cell.tag not in (_T + "table-cell", _T + "covered-table-cell"):
                continue
            amount = int(cell.get(_T + "number-columns-repeated", "1"))
            value = _od_value(cell)
            if value is None:
                spaces += amount
                continue
            if amount < 1 or spaces < 0 or len(values) + spaces + amount > _MAX_COLS:
                raise ValueError(_TOO_BIG)
            values.extend([None] * spaces)
            values.extend([value] * amount)
            spaces = 0
        if not values:
            blanks += repeat
            continue
        count += blanks + repeat
        expanded += repeat * sum(len(_string(v)) for v in values)
        if count > _MAX_ROWS or blanks < 0 or repeat < 1 or expanded > 256 * 1024 ** 2:
            raise ValueError(_TOO_BIG)
        for _ in range(blanks):
            yield []
        blanks = 0
        for _ in range(repeat):
            yield values


def _ods(path, notes):
    with zipfile.ZipFile(path) as z:
        if z.getinfo("content.xml").file_size > _MAX_TREE:
            raise ValueError(_TOO_BIG)
        with z.open("content.xml") as stream:
            root = _parse_xml(stream)
    sheets = []
    for sheet in root.findall("./office:body/office:spreadsheet/table:table", _OD):
        if sheet.get(_T + "display") == "false":
            notes.add("Приховані аркуші пропущено.")
            continue
        sheets.append((sheet.get(_T + "name", "Аркуш"), _ods_rows(sheet)))
    return sheets


def _xml_object(element):
    from lxml.etree import QName
    obj = {"@" + QName(k).localname: v for k, v in element.attrib.items()}
    text = (element.text or "") + "".join(sub.tail or "" for sub in element)
    if not obj and len(element) == 0:
        return text
    if text.strip():
        obj["#text"] = text.strip()
    for child in element:
        key = QName(child).localname
        value = _xml_object(child)
        if key in obj:
            if not isinstance(obj[key], list):
                obj[key] = [obj[key]]
            obj[key].append(value)
        else:
            obj[key] = value
    return obj


def _typed_xml_object(node):
    kind = node.get("type")
    if kind == "object":
        return {item.attrib["key"]: _typed_xml_object(item) for item in node}
    if kind == "array":
        return [_typed_xml_object(item) for item in node]
    if kind == "string":
        return node.text or ""
    return json.loads(node.text or "null")


def _raw_data(path, ext):
    if path.stat().st_size > _MAX_TREE:
        raise ValueError(_TOO_BIG)
    if ext == "xml":
        from lxml.etree import QName
        with path.open("rb") as source:
            root = _parse_xml(source)
        if root.tag == "data" and root.get("schema") == "typed-json-v1":
            return _typed_xml_object(root)
        return {QName(root).localname: _xml_object(root)}
    content = path.read_text(encoding=_encoding(path))
    if ext == "toml":
        return tomllib.loads(content)
    if ext in ("jsonl", "ndjson"):
        return [json.loads(line) for line in content.splitlines() if line.strip()]
    if ext == "json":
        return json.loads(content)
    import yaml

    class Loader(yaml.SafeLoader):
        def compose_node(self, parent, index):
            if self.check_event(yaml.AliasEvent):
                raise ValueError("Посилання на якорі YAML не підтримуються.")
            return super().compose_node(parent, index)

    return yaml.load(content, Loader=Loader)


def _grid(data, notes):
    # A single container such as {"orders":[...]} is a common JSON envelope.
    while isinstance(data, dict) and len(data) == 1:
        candidate = next(iter(data.values()))
        if not isinstance(candidate, (dict, list)):
            break
        data = candidate
        notes.add("У таблицю перенесено вміст вкладеного об’єкта.")
    if isinstance(data, dict):
        data = [data]
    if not isinstance(data, list):
        data = [data]
    if data and all(isinstance(record, dict) for record in data):
        columns = list(dict.fromkeys(k for record in data for k in record))
        if len(columns) > _MAX_COLS or len(columns) * len(data) > 20_000_000:
            raise ValueError(_TOO_BIG)
        yield list(map(str, columns))
        for rec in data:
            yield [rec.get(k) for k in columns]
    elif data and all(isinstance(record, list) for record in data):
        yield from data
    else:
        yield ["Значення"]
        for item in data:
            yield [item]


def _records(rows):
    it = iter(rows)
    header = next(it, [])
    keys, used, counts = [], set(), {}

    def add_key(label):
        name = _string(label) or f"Стовпець {len(keys) + 1}"
        key = name
        count = counts.get(name, 1)
        while key in used:
            count += 1
            key = f"{name} ({count})"
        counts[name] = count
        keys.append(key)
        used.add(key)

    for h in header:
        add_key(h)
    for row in it:
        while len(keys) < len(row):
            add_key(None)
        yield dict(zip_longest(keys, row))


def _write_xml(f, data, tag="data", attrs=' schema="typed-json-v1"'):
    if isinstance(data, dict):
        f.write(f'<{tag}{attrs} type="object">')
        for key, value in data.items():
            key = html.escape(_string(key)).replace("\n", "&#10;").replace("\r", "&#13;").replace("\t", "&#9;")
            _write_xml(f, value, "field", f' key="{key}"')
    elif isinstance(data, (list, tuple)) or hasattr(data, "__next__"):
        f.write(f'<{tag}{attrs} type="array">')
        for item in data:
            _write_xml(f, item, "item", "")
    else:
        if isinstance(data, (bool, int, float)) or data is None:
            kind = "null" if data is None else "boolean" if isinstance(data, bool) else "number"
            text = _json(data)
        else:
            kind = "string"
            text = html.escape(_string(data)).replace("\r", "&#13;")
        if _XML_BAD.search(text) or _XML_BAD.search(attrs):
            raise ValueError("Дані містять символи, які формат XML не підтримує.")
        f.write(f'<{tag}{attrs} type="{kind}">{text}')
    f.write(f"</{tag}>")


def _write_data(path, ext, data):
    with path.open("w", encoding="utf-8", newline="\n") as f:
        if ext == "xml":
            f.write('<?xml version="1.0" encoding="UTF-8"?>\n')
            _write_xml(f, data)
        elif ext == "yaml":
            import yaml

            class DataDumper(yaml.SafeDumper):
                pass

            for time_type in (dt.time, dt.timedelta):
                DataDumper.add_representer(time_type, lambda dumper, v: dumper.represent_str(_string(v)))
            if hasattr(data, "__next__"):
                empty = True
                for record in data:
                    empty = False
                    yaml.dump([record], f, Dumper=DataDumper, allow_unicode=True, sort_keys=False)
                if empty:
                    f.write("[]\n")
            else:
                yaml.dump(data, f, Dumper=DataDumper, allow_unicode=True, sort_keys=False)
        elif ext == "jsonl":
            if not isinstance(data, list) and not hasattr(data, "__next__"):
                data = [data]
            for record in data:
                f.write(_json(record) + "\n")
        elif hasattr(data, "__next__"):
            f.write("[")
            for i, record in enumerate(data):
                f.write((",\n  " if i else "\n  ") + _json(record))
            f.write("\n]\n")
        else:
            json.dump(data, f, ensure_ascii=False, allow_nan=False, default=_string, indent=2)


def _write_delimited(path, ext, rows, notes):
    def literal(value):
        text = _string(value)
        if ext != "txt" and _DANGEROUS.match(text) and not _NUMBER.fullmatch(text):
            notes.add("Перед потенційними формулами додано апостроф для безпечного відкриття.")
            return "'" + text
        return text

    with path.open("w", encoding="utf-8" if ext == "txt" else "utf-8-sig", newline="") as f:
        writer = csv.writer(f, delimiter="," if ext == "csv" else "\t")
        for row in rows:
            writer.writerow(map(literal, row))


def _write_xlsx(path, sheets):
    from openpyxl import Workbook
    from openpyxl.cell import WriteOnlyCell
    from openpyxl.styles import Alignment, Font, PatternFill
    from openpyxl.utils import get_column_letter
    wb = Workbook(write_only=True)
    header_style = (Font(name="Calibri", bold=True, color="FFFFFF"),
                    PatternFill("solid", fgColor="23556A"))
    align = Alignment(vertical="top", wrap_text=True)

    def as_cell(v, first):
        if isinstance(v, (dt.datetime, dt.time)) and v.tzinfo is not None:
            v = v.isoformat()
        if isinstance(v, int) and abs(v) > 999_999_999_999_999:
            v = str(v)
        if not isinstance(v, (int, float, dt.date, dt.time, dt.timedelta, type(None))):
            v = _string(v)
            if len(v) > 32767 or _XML_BAD.search(v):
                raise ValueError("Комірка містить неприпустимі символи або понад 32 767 символів для XLSX.")
        cell = WriteOnlyCell(ws, value=v)
        if isinstance(v, str):
            cell.data_type = "s"  # Formula-like strings and error codes must remain inert text.
        if first:
            cell.font, cell.fill = header_style
        cell.alignment = align
        return cell

    try:
        for name, records in sheets:
            title = re.sub(r"[\\/?*\[\]:]", "_", name).strip("'")[:31] or "Аркуш"
            ws = wb.create_sheet(title)
            rows = iter(records)
            sample = []
            for _ in range(80):
                values = next(rows, None)
                if values is None:
                    break
                sample.append(values)
            cols = max(map(len, sample), default=0)
            if cols > _MAX_COLS:
                raise ValueError(_TOO_BIG)
            if len(sample) > 1:
                ws.freeze_panes = "A2"
            for col, values in enumerate(zip_longest(*sample), 1):
                length = max(len(_string(v)) for v in values)
                ws.column_dimensions[get_column_letter(col)].width = max(12, min(50, length + 4))
            for index, row in enumerate(chain(sample, rows)):
                if index >= _MAX_ROWS or len(row) > _MAX_COLS:
                    raise ValueError(_TOO_BIG)
                ws.append([as_cell(v, index == 0) for v in row])
        wb.save(path)
    except Exception:
        # Close the write-only XML streams and clean temporary worksheet files.
        for sheet in wb.worksheets:
            if sheet._writer is not None and not sheet.closed:
                sheet.close()
                sheet._writer.cleanup()
        raise
    finally:
        wb.close()


def _od_cell(value):
    if value is None:
        return "<table:table-cell/>"
    text = _string(value)
    if _XML_BAD.search(text):
        raise ValueError("У даних є символи, які не підтримує формат ODS.")
    if isinstance(value, bool):
        kind = f'office:value-type="boolean" office:boolean-value="{text}"'
    elif isinstance(value, (int, float)) and abs(value) < 10 ** 15:
        kind = f'office:value-type="float" office:value="{text}"'
    elif isinstance(value, dt.date):
        kind = f'office:value-type="date" office:date-value="{text}"'
    else:
        kind = 'office:value-type="string"'
    text = html.escape(text).replace("\r\n", "\n").replace("\r", "\n")
    text = re.sub(r" +", lambda m: f'<text:s text:c="{len(m[0])}"/>', text)
    text = text.replace("\t", "<text:tab/>").replace("\n", "</text:p><text:p>")
    return f"<table:table-cell {kind}><text:p>{text}</text:p></table:table-cell>"


def _write_ods(path, sheets):
    mime = "application/vnd.oasis.opendocument.spreadsheet"
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as z:
        z.writestr("mimetype", mime, compress_type=zipfile.ZIP_STORED)
        z.writestr("META-INF/manifest.xml",
                   f'<manifest:manifest xmlns:manifest="{_OD_NS}manifest:1.0" manifest:version="1.2">'
                   f'<manifest:file-entry manifest:full-path="/" manifest:media-type="{mime}" manifest:version="1.2"/>'
                   '<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>'
                   '</manifest:manifest>')
        with z.open("content.xml", "w") as stream, io.TextIOWrapper(stream, encoding="utf-8") as f:
            attrs = " ".join(f'xmlns:{key}="{ns}"' for key, ns in _OD.items())
            f.write(f'<office:document-content {attrs} office:version="1.2"><office:body><office:spreadsheet>')
            for name, rows in sheets:
                f.write(f'<table:table table:name="{html.escape(name)}">')
                # ODF column declarations precede cells. Spool the rows until
                # their actual maximum width is known, including ragged data.
                with tempfile.SpooledTemporaryFile(4 * 1024 ** 2, mode="w+t", encoding="utf-8") as body:
                    columns = 1
                    for i, row in enumerate(rows):
                        columns = max(columns, len(row))
                        if i >= _MAX_ROWS or columns > _MAX_COLS:
                            raise ValueError(_TOO_BIG)
                        body.write("<table:table-row>")
                        body.write("".join(map(_od_cell, row)) or "<table:table-cell/>")
                        body.write("</table:table-row>")
                    if body.tell() == 0:
                        body.write("<table:table-row><table:table-cell/></table:table-row>")
                    f.write(f'<table:table-column table:number-columns-repeated="{columns}"/>')
                    body.seek(0)
                    shutil.copyfileobj(body, f, 65536)
                f.write("</table:table>")
            f.write("</office:spreadsheet></office:body></office:document-content>")


def _write_markup(path, ext, sheets):
    markdown = ext == "md"
    with path.open("w", encoding="utf-8", newline="\n") as f:
        if not markdown:
            f.write('<!doctype html><html lang="uk"><meta charset="utf-8"><title>Таблиця</title>'
                    '<style>body{font:15px system-ui;margin:32px;color:#163246}table{border-collapse:collapse}'
                    'th,td{padding:8px 12px;border:1px solid #d5e2e8;vertical-align:top;text-align:left;white-space:pre-wrap}'
                    'th{background:#23556A;color:white}tr:nth-child(even){background:#f1f6f8}</style><body>\n')
        for name, rows in sheets:
            if markdown:
                if len(sheets) > 1:
                    f.write("## " + html.escape(name) + "\n\n")
            else:
                f.write("<h2>" + html.escape(name) + "</h2><table>\n")
            for i, row in enumerate(rows):
                cells = [html.escape(_string(v)) for v in row] or [""]
                if markdown:
                    fields = [v.replace("\\", "\\\\").replace("|", "\\|").replace("\n", "<br>") for v in cells]
                    f.write("| " + " | ".join(fields) + " |\n")
                    if i == 0:
                        f.write("|" + "---|" * len(cells) + "\n")
                else:
                    tag = "th" if i == 0 else "td"
                    f.write("<tr>" + "".join(f"<{tag}>{v}</{tag}>" for v in cells) + "</tr>\n")
            f.write("\n" if markdown else "</table>\n")
        if not markdown:
            f.write("</body></html>")


def _write_pdf(path, sheets):
    from reportlab.lib.pagesizes import A4, landscape
    from reportlab.lib.utils import simpleSplit
    from reportlab.pdfbase import pdfmetrics
    from reportlab.pdfbase.ttfonts import TTFont
    from reportlab.pdfgen.canvas import Canvas

    font_folder = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Fonts"
    regular, bold = "TableRegular", "TableBold"
    for tag, candidates in ((regular, ["arial.ttf", "segoeui.ttf"]), (bold, ["arialbd.ttf", "segoeuib.ttf"])):
        font = next((font_folder / name for name in candidates if (font_folder / name).exists()), None)
        if not font:
            raise ValueError("Для експорту PDF потрібен шрифт Arial або Segoe UI.")
        if tag not in pdfmetrics.getRegisteredFontNames():
            pdfmetrics.registerFont(TTFont(tag, str(font)))
    width, height = landscape(A4)
    c = Canvas(str(path), pagesize=(width, height), pageCompression=1)
    c.setTitle("Таблиця")
    margin, bottom, font_size, line = 31, 33, 9, 12
    available = width - margin * 2

    def wrap(value, font, max_width):
        lines = []
        for part in value.replace("\t", "    ").splitlines() or [""]:
            for text in simpleSplit(part, font, font_size, max_width) or [""]:
                if pdfmetrics.stringWidth(text, font, font_size) <= max_width:
                    lines.append(text)
                    continue
                # Split long URLs or identifiers that do not contain spaces.
                chunk = ""
                used = 0
                for ch in text:
                    advance = pdfmetrics.stringWidth(ch, font, font_size)
                    if used + advance > max_width:
                        lines.append(chunk)
                        chunk = ""
                        used = 0
                    chunk += ch
                    used += advance
                lines.append(chunk)
        return lines or [""]

    def draw(values, y, start, length, kind):
        size = length * line + 8
        c.setFillColorRGB(*((0.13, 0.33, 0.42) if kind == -1 else (0.94, 0.97, 0.98) if kind else (1, 1, 1)))
        c.rect(margin, y - size, available, size, fill=1, stroke=0)
        c.setFillColorRGB(*((1, 1, 1) if kind == -1 else (0.08, 0.18, 0.25)))
        c.setFont(bold if kind == -1 else regular, font_size)
        x = margin
        for cell, col_width in zip(values, widths):
            for i, text in enumerate(cell[start:start + length]):
                c.drawString(x + 6, y - 13 - i * line, text)
            x += col_width
        return y - size

    def page():
        c.setFillColorRGB(0.08, 0.18, 0.25)
        c.setFont(bold, 15)
        c.drawString(margin, height - 33, name[:52])
        c.setFont(regular, 9)
        if count > stop or begin:
            c.drawRightString(width - margin, height - 33, f"Стовпці {begin+1}–{stop} із {count}")
        c.drawRightString(width - margin, 19, f"Сторінка {c.getPageNumber()}")
        return draw(header, height - 48, 0, max(map(len, header)), -1)

    for name, rows in sheets:
        matrix = []
        cells = chars = 0
        for row in rows:
            values = list(map(_string, row))
            cells += max(1, len(values))
            chars += sum(map(len, values))
            if cells > 750_000 or chars > 20_000_000:
                raise ValueError("Завелика таблиця для PDF. Спробуйте CSV або XLSX.")
            matrix.append(values)
        count = max(1, max(map(len, matrix), default=0))
        if count * len(matrix) > 2_000_000:
            raise ValueError(_TOO_BIG)
        basis = [max(80, min(225, max(len(row[i]) if len(row) > i else 0 for row in matrix or [[]]) * 5 + 17))
                 for i in range(count)]
        begin = 0
        while begin < count:
            stop = begin
            while stop < count and sum(basis[begin:stop + 1]) <= available:
                stop += 1
            widths = [v * available / sum(basis[begin:stop]) for v in basis[begin:stop]]

            def wrapped(row, font):
                return [wrap(row[i] if i < len(row) else "", font, w - 12) for i, w in enumerate(widths, begin)]

            header = wrapped(matrix[0] if matrix else [], bold)
            first_data = 1
            if max(map(len, header)) > 8:
                header = [[f"Стовпець {i+1}"] for i in range(begin, stop)]
                first_data = 0
            y = page()
            for row_i in range(first_data, len(matrix)):
                values = wrapped(matrix[row_i], regular)
                lines = max(map(len, values))
                offset = 0
                while offset < lines:
                    room = int((y - bottom - 8) // line)
                    if room < 1 or (room < lines <= 25 and offset == 0):
                        c.showPage()
                        y = page()
                        room = int((y - bottom - 8) // line)
                    section = min(lines - offset, room)
                    y = draw(values, y, offset, section, row_i % 2)
                    offset += section
            c.showPage()
            begin = stop
    c.save()


def convert(src: Path, dst: Path, target: str, options: dict) -> str | None:
    ext, target = src.suffix[1:].lower(), target.lower()
    if target not in routes().get(ext, []):
        raise ValueError("Ця пара форматів таблиць не підтримується.")
    notes = set()
    data_targets = ("yaml", "xml", "json", "jsonl")
    try:
        with ExitStack() as stack:
            if ext in ("csv", "tsv", "tab"):
                sheets = [("Аркуш 1", _csv_rows(src, ext))]
            elif ext in ("xlsx", "xlsm", "xltx", "xltm", "xls", "ods"):
                notes.add(_FORMULAS)
                if ext == "ods":
                    sheets = _ods(src, notes)
                elif ext == "xls":
                    sheets = _xls(src, stack, notes)
                else:
                    sheets = _excel(src, stack, notes)
            else:
                raw = _raw_data(src, ext)
                if target in data_targets:
                    _write_data(dst, target, raw)
                    return None
                sheets = [("Аркуш 1", _grid(raw, notes))]
            if not sheets:
                raise ValueError("У цьому файлі немає видимих аркушів із даними.")
            if target == "xlsx":
                _write_xlsx(dst, sheets)
            elif target == "ods":
                _write_ods(dst, sheets)
            elif target in ("html", "md"):
                _write_markup(dst, target, sheets)
            elif target == "pdf":
                _write_pdf(dst, sheets)
            else:
                if len(sheets) > 1:
                    notes.add("Експортовано лише перший видимий аркуш.")
                rows = sheets[0][1]
                if target in data_targets:
                    notes.add(_HEADER)
                    _write_data(dst, target, _records(rows))
                else:
                    _write_delimited(dst, target, rows, notes)
    except (UnicodeError, csv.Error) as exc:
        raise ValueError("Не вдалося прочитати текст або розпізнати роздільники. Спробуйте кодування UTF-8.") from exc
    except json.JSONDecodeError as exc:
        raise ValueError(f"Помилка в JSON, рядок {exc.lineno}, позиція {exc.colno}.") from exc
    except (ValueError, OSError) as exc:
        if isinstance(exc, OSError) or re.search(r"[а-яіїєґ]", str(exc), re.I):
            raise
        raise ValueError(f"Не вдалося перетворити дані {ext.upper()}. Перевірте вміст файлу.") from exc
    except Exception as exc:
        raise ValueError(f"Помилка читання або запису таблиці. Перевірте формат {ext.upper()} і захист файлу.") from exc
    return " ".join(sorted(notes)) or None
