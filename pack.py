"""Build the portable FERRO executable with Python 3.11+ (standard library).

    python pack.py --prepare             # stage ../build/runtime into ../rust
    python pack.py --restore <exe>       # recover dependencies from a trusted FERRO-Rust.exe
    python pack.py --source              # package a release build and the project sources
    python pack.py --source-only         # archive sources without a release binary

Run cargo build --release --locked before packaging. Only the original staging
step needs the previous build directory. A restored ZIP also works offline.
"""
import argparse
from contextlib import contextmanager
import hashlib
import io
import os
from pathlib import Path, PurePosixPath
import shutil
import struct
import tempfile
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parent
BUILD = ROOT.parent / "build"
RUST = ROOT.parent / "rust"
CACHE = RUST / "ferro-runtime.zip"
OUT = ROOT.parents[1] / "outputs"
MAGIC = b"FERRORS3"
FOOTER = struct.Struct("<Q16s8s")
LIMIT = 512 << 20
ENGINE = "runtime/engine/"
MODULES = ("archives", "documents", "extras", "main", "messages", "pictures", "tables")
NOTICES = ("Components.txt", "WebView2-LICENSE.txt", "WebView2-NOTICE.txt",
           "GPL-3.0-or-later.txt", "Rust-NOTICES.txt")
REQUIRED = {*NOTICES, "runtime/python.exe", "runtime/python312.dll", "runtime/python312.zip",
            "runtime/python312._pth", "runtime/LICENSE.txt", ENGINE + "ffmpeg.exe"}


@contextmanager
def atomic(path):
    path.parent.mkdir(exist_ok=True, parents=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        temp = Path(f.name)
    try:
        yield temp
        temp.replace(path)
    finally:
        temp.unlink(missing_ok=True)


def payload_id(payload):
    return hashlib.sha256(payload).hexdigest()[:16].encode("ascii")


def recover(path):
    with path.open("rb") as exe:
        end = exe.seek(-FOOTER.size, os.SEEK_END)
        size, tag, magic = FOOTER.unpack(exe.read(FOOTER.size))
        if magic != MAGIC or not 0 < size <= min(end, LIMIT):
            raise ValueError("Expected a packaged FERRO-Rust.exe")
        exe.seek(end - size)
        data = exe.read(size)
    if payload_id(data) != tag or not data.startswith(b"PK\x03\x04"):
        raise ValueError("Invalid FERRO runtime payload")
    return data


def check(zip_file):
    names = zip_file.namelist()
    if missing := REQUIRED.difference(names):
        raise ValueError(f"Missing components: {sorted(missing)}")
    if len(names) != len(set(names)):
        raise ValueError("Duplicate ZIP entries")
    for name in names:
        if (name.startswith("/") or ":" in name or "\\" in name
                or ".." in PurePosixPath(name).parts
                or not (name in NOTICES or name.startswith(("runtime/", "Rust-licenses/")))):
            raise ValueError(f"Unexpected component: {name}")


def specialist_sources():
    return {ENGINE + name + ".py": (ROOT / "engine" / (name + ".py")).read_bytes()
            for name in MODULES}


def stage_notices(out):
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text("utf-8"))["package"]
    old = (BUILD / "Components.txt").read_text("utf-8-sig")
    ffmpeg = old[old.index("FFmpeg ", old.index("for notices.")):]
    text = (f"FERRO {manifest['version']} • Windows x64\n\n"
            "See Rust-NOTICES.txt and Rust-licenses/ for the Rust components, "
            "WebView2-LICENSE.txt and WebView2-NOTICE.txt for WebView2, "
            "runtime/LICENSE.txt for Python and runtime/packages/*.dist-info "
            "for the local conversion libraries. GPL-3.0-or-later.txt accompanies FFmpeg.\n\n")
    out.writestr(zipfile.ZipInfo("Components.txt"), (text + ffmpeg).encode("utf-8-sig"), zipfile.ZIP_DEFLATED)
    for name in ("WebView2-LICENSE.txt", "WebView2-NOTICE.txt"):
        out.write(BUILD / name, name)

    rustup = Path(os.environ.get("RUSTUP_HOME", RUST / "rustup"))
    docs = next(rustup.glob("toolchains/stable-*/share/doc/rust"))
    out.write(docs / "licenses/GPL-3.0-or-later.txt", "GPL-3.0-or-later.txt")
    out.write(docs / "COPYRIGHT-library.html", "Rust-licenses/COPYRIGHT-library.html")

    cargo = Path(os.environ.get("CARGO_HOME", RUST / "cargo"))
    registry = cargo / "registry/src"
    lines = ["Rust standard library and local crate license texts are in Rust-licenses/.", ""]
    for item in tomllib.loads((ROOT / "Cargo.lock").read_text("utf-8"))["package"]:
        if "source" not in item:
            continue
        ident = item["name"] + "-" + item["version"]
        folder = next(registry.glob("*/" + ident), None)
        if not folder:  # Cargo.lock also covers packages for other targets.
            continue
        info = tomllib.loads((folder / "Cargo.toml").read_text("utf-8"))["package"]
        lines.append(f"{ident}  {info.get('license', '')}  {info.get('repository', '')}")
        for path in sorted(folder.iterdir()):
            if path.is_file() and path.name.upper().startswith(("LICENSE", "COPYING", "NOTICE", "UNLICENSE")):
                out.write(path, "Rust-licenses/" + ident + "/" + path.name)
    out.writestr(zipfile.ZipInfo("Rust-NOTICES.txt"), "\n".join(lines) + "\n", zipfile.ZIP_DEFLATED)


def stage_dependencies(out):
    stage_notices(out)
    for path in sorted((BUILD / "runtime").rglob("*")):
        if not path.is_file() or "__pycache__" in path.parts or path.suffix in (".pyc", ".pyo"):
            continue
        name = path.relative_to(BUILD).as_posix()
        if name.startswith(ENGINE) and name != ENGINE + "ffmpeg.exe":
            continue
        out.write(path, name)


def prepare(restore, force):
    modules = specialist_sources()
    cached = None
    if restore:
        cached = recover(restore)
    elif CACHE.exists() and not (force and (BUILD / "runtime").exists()):
        cached = CACHE.read_bytes()
    elif not (BUILD / "runtime").exists():
        raise SystemExit("First run pack.py --restore <path-to-FERRO-Rust.exe>")

    if cached:
        with zipfile.ZipFile(io.BytesIO(cached)) as old:
            check(old)
            scripts = {n: old.read(n) for n in old.namelist() if n.startswith(ENGINE) and n.endswith(".py")}
            if scripts == modules:
                if restore:
                    if bad := old.testzip():
                        raise ValueError(f"Damaged component: {bad}")
                    with atomic(CACHE) as tmp:
                        tmp.write_bytes(cached)
                return

    with atomic(CACHE) as tmp:
        with zipfile.ZipFile(tmp, "w", zipfile.ZIP_DEFLATED, compresslevel=5, strict_timestamps=False) as out:
            if cached:
                # Rebuild only from the original dependency set and the current worker sources.
                with zipfile.ZipFile(io.BytesIO(cached)) as old:
                    for name in old.namelist():
                        if name.startswith(ENGINE) and name != ENGINE + "ffmpeg.exe":
                            continue
                        with old.open(name) as source, out.open(name, "w") as dest:
                            shutil.copyfileobj(source, dest)
            else:
                stage_dependencies(out)
            for name, content in modules.items():
                out.writestr(zipfile.ZipInfo(name), content, zipfile.ZIP_DEFLATED)
            check(out)
        if tmp.stat().st_size > LIMIT:
            raise ValueError("Runtime exceeds the 512 MiB loader limit")


def package(binary, destination):
    payload = CACHE.read_bytes()
    with binary.open("rb") as src, atomic(destination) as tmp, tmp.open("wb") as out:
        shutil.copyfileobj(src, out)
        out.write(payload)
        out.write(FOOTER.pack(len(payload), payload_id(payload), MAGIC))
    print(destination)


def archive_sources(destination):
    # Allowlist build inputs. Exclude Cargo targets, generated payloads and local QA runs.
    paths = [p for p in ROOT.iterdir() if p.is_file() and
             (p.name in {"Cargo.lock", "Cargo.toml", "app.ico", "app.manifest", "catalog.json",
                         "build.rs", "pack.py", "test_conversions.py", ".gitignore", ".gitattributes"} or p.suffix in {".md", ".txt", ".cmd", ".ps1"})]
    if (ROOT / "docs/preview.png").is_file():
        paths.append(ROOT / "docs/preview.png")
    paths.extend(p for p in (ROOT / "samples").iterdir() if p.is_file())
    for folder, extensions in (("src", {".rs"}), ("tests", {".rs"}), ("engine", {".py"}),
                               ("ui", {".html", ".js", ".css", ".svg", ".woff2", ".png"})):
        paths.extend(p for p in (ROOT / folder).rglob("*") if p.is_file() and p.suffix in extensions)
    with atomic(destination) as tmp:
        with zipfile.ZipFile(tmp, "w", zipfile.ZIP_DEFLATED) as out:
            for path in sorted(paths):
                out.write(path, "ferro-rs/" + path.relative_to(ROOT).as_posix())
    print(destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--prepare", action="store_true", help="refresh the runtime cache only")
    mode.add_argument("--restore", type=Path, metavar="EXE", help="restore the runtime cache only")
    mode.add_argument("--source-only", action="store_true", help="only archive sources")
    parser.add_argument("--source", action="store_true", help="also archive sources")
    parser.add_argument("--binary", type=Path, help="path to the Rust release executable")
    parser.add_argument("--output-dir", type=Path, default=OUT)
    args = parser.parse_args()
    if not args.source_only:
        prepare(args.restore, args.prepare)
        if args.prepare or args.restore:
            print(CACHE, CACHE.stat().st_size, "bytes")
        else:
            target = Path(os.environ.get("CARGO_TARGET_DIR", RUST / "target"))
            binary = args.binary or target / "release/ferro.exe"
            if not binary.exists() and not args.binary:
                binary = ROOT / "target/release/ferro.exe"
            package(binary, args.output_dir / "FERRO-Rust.exe")
    if args.source or args.source_only:
        archive_sources(args.output_dir / "FERRO-Rust-source.zip")


if __name__ == "__main__":
    main()
