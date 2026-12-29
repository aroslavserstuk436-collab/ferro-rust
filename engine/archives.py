"""Streaming archive conversion. No member name is ever used as a local path."""
import bz2
import ctypes as C
import gzip
import lzma
import os
import stat
import tarfile
import time
import zipfile
import zlib
from contextlib import contextmanager
from pathlib import Path, PureWindowsPath

_CHUNK = 256 * 1024
_MAX_ENTRIES = 100_000
_LIMIT = "Архів завеликий для безпечної обробки."
_BAD = "Не вдалося прочитати архів. Перевірте формат, цілісність і наявність пароля."
_LINK = "Архів містить посилання або спеціальні файли. Для безпеки обробку зупинено."
_NAME = "В архіві є небезпечні або несумісні з Windows шляхи."
_ENC = "Захищені паролем архіви не підтримуються."


def _native():
    """Use the system libarchive when available. Load only from System32."""
    if os.name != "nt":
        return None
    p, w, i, n, s = C.c_void_p, C.c_wchar_p, C.c_int, C.c_int64, C.c_size_t
    try:
        lib = C.CDLL("archiveint.dll", winmode=0x800)
        def bind(name, restype, *args):
            fn = getattr(lib, "archive_" + name)
            fn.argtypes, fn.restype = args, restype
            setattr(lib, name, fn)
        bind("error_string", C.c_char_p, p)
        for op in ("read", "write"):
            bind(op + "_new", p)
            bind(op + "_free", i, p)
            bind(op + "_close", i, p)
            bind(op + "_data", C.c_ssize_t, p, p, s)
        bind("read_open_filename_w", i, p, w, s)
        bind("read_next_header", i, p, C.POINTER(p))
        bind("write_open_filename_w", i, p, w)
        bind("write_header", i, p, p)
        bind("write_finish_entry", i, p)
        for fmt in ("rar", "rar5", "7zip", "tar", "cab", "iso9660", "cpio", "xar"):
            bind("read_support_format_" + fmt, i, p)
        for filt in ("gzip", "bzip2", "xz", "zstd", "lzma"):
            bind("read_support_filter_" + filt, i, p)
        for fmt in ("7zip", "pax_restricted"):
            bind("write_set_format_" + fmt, i, p)
        for filt in ("zstd", "lzma"):
            bind("write_add_filter_" + filt, i, p)
        bind("entry_new", p)
        bind("entry_free", None, p)
        for key in ("pathname", "hardlink", "symlink"):
            bind("entry_" + key + "_w", w, p)
        for key in ("filetype", "is_encrypted", "perm"):
            bind("entry_" + key, i, p)
        for key in ("size", "mtime"):
            bind("entry_" + key, n, p)
        bind("entry_copy_pathname_w", None, p, w)
        bind("entry_set_size", None, p, n)
        bind("entry_set_filetype", None, p, i)
        bind("entry_set_perm", None, p, i)
        bind("entry_set_mtime", None, p, n, C.c_long)
        return lib
    except (OSError, AttributeError):
        return None


_LIB = _native()
_TAR = {"tar": "w", "tar.gz": "w:gz", "tar.bz2": "w:bz2", "tar.xz": "w:xz"}
_ALIASES = {"tgz": "tar.gz", "tbz": "tar.bz2", "tbz2": "tar.bz2", "txz": "tar.xz"}
_SINGLE = {"gz": gzip.open, "bz2": bz2.open, "xz": lzma.open, "lzma": lzma.open}
_FILTER = {"tar.gz": "gzip", "tar.bz2": "bzip2", "tar.xz": "xz", "tar.zst": "zstd", "tar.lzma": "lzma"}
_FORMATS = {"rar": ("rar", "rar5"), "7z": ("7zip",), "iso": ("iso9660",),
            "cab": ("cab",), "cpio": ("cpio",), "xar": ("xar",)}
_OUTPUTS = ["zip", *_TAR]
if _LIB:
    _OUTPUTS.insert(1, "7z")
    _OUTPUTS.extend(("tar.zst", "tar.lzma"))
    _ALIASES.update(tzst="tar.zst", tlz="tar.lzma")


def routes():
    sources = [*_OUTPUTS, *_ALIASES]
    if _LIB:
        sources.extend(_FORMATS)
    result = {fmt: [out for out in _OUTPUTS if out != _ALIASES.get(fmt, fmt)] for fmt in sources}
    for fmt in _SINGLE:
        result[fmt] = ["zip", *(out for out in _SINGLE if out != fmt)]
    return result


def _safe(raw):
    raw = raw.replace("\\", "/")
    if not raw or raw.startswith("/") or len(raw) > 4096:
        raise ValueError(_NAME)
    parts = [s for s in raw.split("/") if s and s != "."]
    if len(parts) > 128:
        raise ValueError(_NAME)
    for part in parts:
        if (part.endswith((".", " ")) or len(part) > 255 or PureWindowsPath(part).is_reserved()
            or any(ord(c) < 32 or c in '<>:"|?*' for c in part)):
            raise ValueError(_NAME)
        part.encode("utf-8")  # reject undecodable byte escapes
    return "/".join(parts)


def _check(code, handle):
    if code != 0:
        detail = (_LIB.error_string(handle) or b"").lower()
        if b"encrypt" in detail or b"passphrase" in detail:
            raise ValueError(_ENC)
        raise ValueError(_BAD)


class _NativeStream:
    def __init__(self, handle):
        self.handle = handle
        self.buf = C.create_string_buffer(_CHUNK)

    def read(self, size):
        count = _LIB.read_data(self.handle, self.buf, min(size, _CHUNK))
        if count < 0:
            _check(count, self.handle)
        return self.buf[:count]


def _read_native(src, fmt):
    a = _LIB
    handle = a.read_new()
    if not handle:
        raise MemoryError
    try:
        for name in _FORMATS.get(fmt, ("tar",)):
            _check(getattr(a, "read_support_format_" + name)(handle), handle)
        if fmt in _FILTER:
            _check(getattr(a, "read_support_filter_" + _FILTER[fmt])(handle), handle)
        _check(a.read_open_filename_w(handle, os.fspath(src), _CHUNK), handle)
        entry = C.c_void_p()
        stream = _NativeStream(handle)
        while True:
            code = a.read_next_header(handle, C.byref(entry))
            if code == 1:  # ARCHIVE_EOF
                break
            _check(code, handle)
            if a.entry_is_encrypted(entry):
                raise ValueError(_ENC)
            kind = a.entry_filetype(entry)
            if (kind not in (stat.S_IFDIR, stat.S_IFREG) or a.entry_hardlink_w(entry) is not None
                or a.entry_symlink_w(entry) is not None):
                raise ValueError(_LINK)
            name = a.entry_pathname_w(entry)
            if not name:
                raise ValueError(_NAME)
            size = 0 if kind == stat.S_IFDIR and fmt == "iso" else a.entry_size(entry)
            yield (name, kind == stat.S_IFDIR, size,
                   a.entry_mtime(entry), a.entry_perm(entry), stream)
        _check(a.read_close(handle), handle)
    finally:
        a.read_free(handle)


def _read(src, fmt):
    if fmt == "zip":
        # ZipFile loads the entire central directory on open, so bound it first.
        with src.open("rb") as f:
            meta = zipfile._EndRecData(f)
            if not meta:
                raise ValueError(_BAD)
            if meta[zipfile._ECD_ENTRIES_TOTAL] > _MAX_ENTRIES or meta[zipfile._ECD_SIZE] > 96 << 20:
                raise ValueError(_LIMIT)
        with zipfile.ZipFile(src) as archive:
            for member in archive.infolist():
                if member.flag_bits & 1:
                    raise ValueError(_ENC)
                mode = member.external_attr >> 16
                if stat.S_IFMT(mode) not in (0, stat.S_IFREG, stat.S_IFDIR) or member.external_attr & 0x400:
                    raise ValueError(_LINK)
                if "\x00" in member.orig_filename:
                    raise ValueError(_NAME)
                with archive.open(member) as file:
                    yield (member.filename, member.is_dir(), member.file_size,
                           int(time.mktime((*member.date_time, 0, 0, -1))), mode, file)
    elif _LIB:
        yield from _read_native(src, fmt)
    else:
        with tarfile.open(src, "r|*") as archive:
            for member in archive:
                if member.isdir():
                    yield member.name, True, 0, member.mtime, member.mode, None
                elif member.isfile():
                    with archive.extractfile(member) as file:
                        yield member.name, False, member.size, member.mtime, member.mode, file
                else:
                    raise ValueError(_LINK)


@contextmanager
def _writer(dst, fmt):
    if fmt == "zip":
        with zipfile.ZipFile(dst, "w", compression=zipfile.ZIP_DEFLATED) as z:
            yield z
    elif fmt in _TAR:
        with tarfile.open(dst, _TAR[fmt]) as t:
            yield t
    else:
        a = _LIB
        handle = a.write_new()
        if not handle:
            raise MemoryError
        try:
            if fmt == "7z":
                _check(a.write_set_format_7zip(handle), handle)
            else:
                _check(a.write_set_format_pax_restricted(handle), handle)
                _check(getattr(a, "write_add_filter_" + _FILTER[fmt])(handle), handle)
            _check(a.write_open_filename_w(handle, os.fspath(dst)), handle)
            yield handle
            _check(a.write_close(handle), handle)
        finally:
            a.write_free(handle)


def _copy(file, write, size):
    while size:
        buf = file.read(min(_CHUNK, size))
        if not buf or write(buf) != len(buf):
            raise ValueError(_BAD)
        size -= len(buf)


def _store(out, fmt, name, directory, size, mtime, mode, file):
    mtime = max(0, min(int(mtime), 4354819199))
    perm = 0o755 if directory or mode & 0o111 else 0o644
    kind = stat.S_IFDIR if directory else stat.S_IFREG
    if fmt == "zip":
        if directory:
            name += "/"
        date = time.localtime(max(315619200, mtime))[:6]
        item = zipfile.ZipInfo(name, date)
        item.file_size = size
        item.create_system = 3
        item.external_attr = ((perm | kind) << 16) | (16 if directory else 0)
        item.compress_type = zipfile.ZIP_STORED if directory else zipfile.ZIP_DEFLATED
        with out.open(item, "w") as dest:
            _copy(file, dest.write, size)
    elif fmt in _TAR:
        item = tarfile.TarInfo(name)
        item.type = tarfile.DIRTYPE if directory else tarfile.REGTYPE
        item.mtime, item.size, item.mode = mtime, size, perm
        out.addfile(item, None if directory else file)
    else:
        a = _LIB
        item = a.entry_new()
        if not item:
            raise MemoryError
        try:
            a.entry_copy_pathname_w(item, name)
            a.entry_set_size(item, size)
            a.entry_set_filetype(item, kind)
            a.entry_set_perm(item, perm)
            a.entry_set_mtime(item, mtime, 0)
            _check(a.write_header(out, item), out)
            _copy(file, lambda buf: a.write_data(out, buf, len(buf)), size)
            _check(a.write_finish_entry(out), out)
        finally:
            a.entry_free(item)


def _single(src, dst, fmt, target, limit):
    with _SINGLE[fmt](src, "rb") as input_file:
        with _single_output(src, dst, target) as output:
            while data := input_file.read(_CHUNK):
                limit -= len(data)
                if limit < 0:
                    raise ValueError(_LIMIT)
                output.write(data)


@contextmanager
def _single_output(src, dst, target):
    if target == "zip":
        with zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED) as archive:
            with archive.open(_safe(src.stem), "w", force_zip64=True) as output:
                yield output
    else:
        opts = {"format": lzma.FORMAT_ALONE} if target == "lzma" else {}
        with _SINGLE[target](dst, "wb", **opts) as output:
            yield output


def _separate(src, dst):
    if src.resolve() == dst.resolve() or dst.exists() and src.samefile(dst):
        raise ValueError("Оберіть інше місце для збереження результату.")


def convert(src: Path, dst: Path, target: str, options: dict):
    _separate(src, dst)
    choices = routes()
    key = max((ext for ext in choices if src.name.lower().endswith("." + ext)), key=len, default="")
    if target not in choices.get(key, []):
        raise ValueError("Це перетворення архіву недоступне.")
    fmt = _ALIASES.get(key, key)
    limit = min(32 << 30, max(256 << 20, src.stat().st_size * 1500))
    created = not dst.exists()
    try:
        if fmt in _SINGLE:
            return _single(src, dst, fmt, target, limit)
        entries = _read(src, fmt)
        files, folders, seen = set(), set(), set()
        try:
            with _writer(dst, target) as out:
                for count, (raw, directory, size, mtime, mode, stream) in enumerate(entries, 1):
                    limit -= size
                    if size < 0 or limit < 0 or count > _MAX_ENTRIES:
                        raise ValueError(_LIMIT)
                    name = _safe(raw)
                    if directory and not name:
                        continue
                    if not name or directory and size:
                        raise ValueError(_BAD)
                    key = name.casefold()
                    if key in seen or (not directory and key in folders):
                        raise ValueError("В архіві є файли з однаковими іменами.")
                    seen.add(key)
                    parent = key
                    while "/" in parent:
                        parent = parent.rsplit("/", 1)[0]
                        if parent in files:
                            raise ValueError(_NAME)
                        if parent in folders:
                            break
                        folders.add(parent)
                    (folders if directory else files).add(key)
                    _store(out, target, name, directory, size, mtime, mode, stream)
                    if not directory and stream.read(1):
                        raise ValueError(_BAD)
        finally:
            entries.close()
    except Exception as exc:
        if created:
            dst.unlink(missing_ok=True)
        if isinstance(exc, (zipfile.BadZipFile, tarfile.TarError, EOFError, zlib.error,
                            lzma.LZMAError, UnicodeError, RuntimeError, OverflowError, gzip.BadGzipFile)):
            raise ValueError(_BAD) from exc
        if isinstance(exc, OSError) and exc.errno is None:
            raise ValueError(_BAD) from exc
        raise
