"""Exercise FERRO's public worker protocol using only the Python standard library.

Run with an EXE path and optionally a runtime directory. Pass -k media, for
example, to rerun just the media checks. Nothing is written to ../samples.
"""
import argparse
import base64
from email.message import EmailMessage
import json
from pathlib import Path
import struct
import subprocess
import sys
import tarfile
import tempfile
import unittest
import wave
from zipfile import ZipFile


WORK = Path(__file__).resolve().parents[1]
SAMPLES = Path(__file__).resolve().parent / "samples"
PNG = b"\x89PNG\r\n\x1a\n"
VIDEO = "mov mkv webm avi m4v wmv flv mpg ts ogv".split()
AUDIO = "mp3 wav flac m4a aac ogg opus aiff wma mka ac3 mp2 caf au m4r wv".split()


class Conversions(unittest.TestCase):
    exe: Path
    runtime: Path
    calls = 0

    @classmethod
    def setUpClass(cls):
        scratch = WORK / "rust"
        scratch.mkdir(exist_ok=True)
        directory = tempfile.TemporaryDirectory(prefix="ferro-tests-", dir=scratch)
        cls.addClassCleanup(directory.cleanup)
        cls.temp = Path(directory.name)

    @classmethod
    def tearDownClass(cls):
        print(f"\nWorker requests: {cls.calls}", flush=True)

    def fixture(self, name, data, encoding="utf-8"):
        path = self.temp / name
        path.write_bytes(data if isinstance(data, bytes) else data.encode(encoding))
        return path

    def worker(self, src, target, *, dst=None, reject=False, **options):
        type(self).calls += 1
        if dst is None:
            dst = self.temp / f"результат ({self.calls}).{target}"
        self.assertEqual(dst.parent, self.temp)
        before = dst.read_bytes() if dst.exists() else None
        job = dict(src=str(src), dst=str(dst), target=target, options=options)
        result = subprocess.run(
            [str(self.exe), "--worker"], cwd=self.runtime,
            input=json.dumps(job, ensure_ascii=False).encode("utf-8"),
            capture_output=True, timeout=90,
        )
        label = f"{src.name} -> {target} (exit {result.returncode})"
        detail = f"{label}\n{result.stdout[-1200:]!r}\n{result.stderr[-1200:]!r}"
        try:
            events = [json.loads(line) for line in result.stdout.decode("utf-8").splitlines() if line]
        except ValueError as exc:
            self.fail(f"Invalid worker response: {exc}\n{detail}")
        self.assertTrue(events and all(isinstance(e, dict) for e in events), detail)
        last = 0
        for event in events[:-1]:
            self.assertEqual(set(event), {"progress"}, detail)
            pct = event["progress"]
            self.assertTrue(type(pct) is int and last <= pct <= 100, detail)
            last = pct
        end = events[-1]
        if reject:
            self.assertTrue(isinstance(end.get("error"), str) and end["error"].strip(), detail)
            self.assertNotIn("done", end, detail)
            self.assertEqual(dst.read_bytes() if dst.exists() else None, before, label)
            return end["error"]
        self.assertEqual(result.returncode, 0, detail)
        self.assertIs(end.get("done"), True, detail)
        self.assertNotIn("error", end, detail)
        self.assertIsInstance(end.get("note"), str, detail)
        self.assertTrue(dst.is_file() and dst.stat().st_size > 0, label)
        return dst

    def check_png(self, path, dimensions=None):
        data = path.read_bytes()
        self.assertTrue(data.startswith(PNG) and b"IEND" in data[-12:])
        width, height = struct.unpack_from(">II", data, 16)
        self.assertGreater(min(width, height), 0)
        if dimensions:
            self.assertEqual((width, height), dimensions)

    def check_wave(self, path):
        with wave.open(str(path), "rb") as stream:
            self.assertGreater(stream.getnchannels(), 0)
            self.assertGreater(stream.getnframes(), stream.getframerate() // 4)
            self.assertTrue(stream.readframes(128))

    def test_media_from_movie(self):
        movie = SAMPLES / "тест кіно.mp4"
        for target in VIDEO + AUDIO:
            with self.subTest(target=target):
                output = self.worker(movie, target, height=480, bitrate=192)
                # Also check that every encoder produced a readable audio stream.
                self.check_wave(output if target == "wav" else self.worker(output, "wav"))
                if target in VIDEO:
                    self.check_png(self.worker(output, "png"))
        self.check_png(self.worker(movie, "png"), (352, 240))
        self.assertTrue(self.worker(movie, "jpg").read_bytes().startswith(b"\xff\xd8"))
        self.assertTrue(self.worker(movie, "gif").read_bytes().startswith(b"GIF8"))

    def test_media_animation_and_audio(self):
        clip = self.worker(SAMPLES / "приклад.gif", "mp4")
        self.assertEqual(clip.read_bytes()[4:8], b"ftyp")
        self.check_png(self.worker(clip, "png"))
        self.worker(clip, "mp3", reject=True)
        song = self.worker(SAMPLES / "тест кіно.wav", "flac")
        self.assertTrue(song.read_bytes().startswith(b"fLaC"))
        self.check_wave(self.worker(self.worker(song, "mp3", bitrate=320), "wav"))

    def test_images(self):
        image = SAMPLES / "моє фото.png"
        for fmt in "jpg bmp gif tiff tga ppm pgm pbm qoi heic avif webp jp2".split():
            with self.subTest(fmt=fmt):
                converted = self.worker(image, fmt, quality=87)
                self.check_png(self.worker(converted, "png"), (205, 180))
        self.check_png(self.worker(SAMPLES / "моє фото.jpg", "png", scale=50), (102, 90))
        self.check_png(self.worker(SAMPLES / "мій вектор.svg", "png"), (250, 200))
        self.assertTrue(self.worker(image, "ico").read_bytes().startswith(b"\0\0\1\0"))
        photo_pdf = self.worker(image, "pdf")
        self.assertTrue(photo_pdf.read_bytes().startswith(b"%PDF-"))
        with ZipFile(self.worker(photo_pdf, "docx")) as word:
            self.assertIn(b"<w:drawing>", word.read("word/document.xml"))
            self.assertTrue(any(name.startswith("word/media/") for name in word.namelist()))
        self.worker(photo_pdf, "txt", reject=True)

    def test_documents(self):
        text = self.fixture("Ґанок & їжак.txt", "Привіт Україні!\nДва рядки & текст <тут>.")
        docx = self.worker(text, "docx")
        with ZipFile(docx) as z:
            self.assertIn("Привіт", z.read("word/document.xml").decode("utf-8"))
        for target in ["rtf", "odt", "epub", "html", "md"]:
            with self.subTest(target=target):
                result = self.worker(self.worker(docx, target), "txt")
                self.assertIn("Привіт", result.read_text(encoding="utf-8-sig"))
        pdf = self.worker(docx, "pdf")
        self.assertTrue(pdf.read_bytes().startswith(b"%PDF-"))
        self.assertIn("Привіт", self.worker(pdf, "txt").read_text(encoding="utf-8-sig"))
        for fmt, item in [("docx", "word/document.xml"), ("pptx", "ppt/presentation.xml")]:
            with self.subTest(target=fmt), ZipFile(self.worker(pdf, fmt)) as z:
                self.assertIn(item, z.namelist())
                self.assertIsNone(z.testzip())
        with ZipFile(self.worker(pdf, "png.zip")) as z:
            self.assertTrue(any(z.read(n).startswith(PNG) for n in z.namelist()))

    def test_tables_and_data(self):
        table = self.fixture("таблиця.csv", 'Назва;Кількість\n"яблука; зелені";6\nгруші;8\n')
        for fmt in ("xlsx", "ods"):
            with self.subTest(fmt=fmt):
                book = self.worker(table, fmt)
                with ZipFile(book) as z:
                    self.assertIsNone(z.testzip())
                result = self.worker(book, "json")
                rows = json.loads(result.read_text(encoding="utf-8-sig"))
                self.assertEqual([r["Назва"] for r in rows], ["яблука; зелені", "груші"])
                self.assertEqual([str(r["Кількість"]) for r in rows], ["6", "8"])
        data = self.fixture("фрукти.json", '[{"назва":"груша","вага":6}]')
        for fmt in ("yaml", "xml", "jsonl"):
            with self.subTest(fmt=fmt):
                readback = self.worker(self.worker(data, fmt), "json")
                obj = json.loads(readback.read_text(encoding="utf-8-sig"))
                self.assertIn("груша", str(obj))

    def test_subtitles(self):
        text = ("1\r\n00:00:01,200 --> 00:00:02,560\r\n<i>Привіт, світе!</i>\r\nДругий рядок.\r\n\r\n"
                "2\r\n00:01:23,450 --> 00:01:23,900\r\nHello <b>&amp;</b> Bye!\r\n")
        source = self.fixture("пісня.SRT", text, "cp1251")
        for fmt in ("vtt", "ass", "ssa", "sbv", "ttml", "lrc"):
            with self.subTest(target=fmt):
                out = self.worker(self.worker(source, fmt), "srt").read_text(encoding="utf-8")
                self.assertIn("Привіт, світе!", out)
                self.assertIn("00:01:23,450", out)
                self.assertIn("Hello &amp; Bye!", out)
                if fmt != "lrc":
                    self.assertIn("00:00:02,560", out)
                    self.assertIn("!\nДругий рядок.", out)
        source = self.fixture("відео.srt", text, "utf-16")
        plain = self.worker(source, "txt").read_text(encoding="utf-8")
        self.assertEqual(plain, "Привіт, світе!\nДругий рядок.\nHello & Bye!\n")
        xml = '<tt><body begin="1s"><p begin="120ms" dur="1.1s">абв<br/>123</p></body></tt>'
        result = self.worker(self.fixture("мітки.dfxp", xml), "vtt")
        self.assertIn("00:00:01.120 --> 00:00:02.220\nабв\n123", result.read_text(encoding="utf-8"))

    def test_mail_calendar_contacts(self):
        card = "BEGIN:VCARD\nVERSION:3.0\nFN:Олеся\nTEL:+380000000000\nEND:VCARD\n"
        result = self.worker(self.fixture("контакт.vcf", card), "csv")
        self.assertIn("Олеся", result.read_text(encoding="utf-8-sig"))
        calendar = ("BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nSUMMARY:Зустріч\n"
                    "DTSTART:20261229T080000Z\nEND:VEVENT\nEND:VCALENDAR\n")
        result = self.worker(self.fixture("подія.ics", calendar), "json")
        self.assertIn("Зустріч", str(json.loads(result.read_text(encoding="utf-8-sig"))))
        msg = EmailMessage()
        msg["Subject"] = "Звіт"
        msg.set_content("Текст повідомлення.")
        msg.add_attachment(b"attachment-data", maintype="text", subtype="plain", filename="extra.txt")
        result = self.worker(self.fixture("лист.eml", msg.as_bytes()), "txt")
        body = result.read_text(encoding="utf-8-sig")
        self.assertIn("Текст повідомлення.", body)
        self.assertNotIn("attachment-data", body)

    def test_models_and_fonts(self):
        glb = self.worker(SAMPLES / "куб.stl", "glb")
        self.assertEqual(glb.read_bytes()[:4], b"glTF")
        self.assertGreater(self.worker(glb, "stl").stat().st_size, 84)
        local_font = Path("C:/Windows/Fonts/arial.ttf")
        if not local_font.is_file():
            self.skipTest("No local TrueType font fixture")
        ttf = self.worker(self.worker(local_font, "woff2"), "ttf")
        self.assertEqual(ttf.read_bytes()[:4], b"\x00\x01\x00\x00")
        self.assertEqual(self.worker(ttf, "woff").read_bytes()[:4], b"wOFF")

    def test_binary_and_archives(self):
        raw = bytes(range(256)) * 2049 + b"\0\xff"
        source = self.fixture("дані [тест] & 100%.unknown", raw)
        for fmt in ("b64", "hex"):
            with self.subTest(fmt=fmt):
                encoded = self.worker(source, fmt)
                data = encoded.read_text(encoding="ascii")
                self.assertEqual(base64.b64decode(data) if fmt == "b64" else bytes.fromhex(data), raw)
                self.assertEqual(self.worker(encoded, "bin").read_bytes(), raw)
        archive = self.worker(source, "zip")
        with ZipFile(archive) as z:
            self.assertEqual(z.read(source.name), raw)
        with tarfile.open(self.worker(archive, "tar.gz")) as tar:
            self.assertEqual(tar.extractfile(source.name).read(), raw)
        with ZipFile(self.worker(self.worker(archive, "7z"), "zip")) as z:
            self.assertEqual(z.read(source.name), raw)
        self.assertEqual(source.read_bytes(), raw)

    def test_invalid_inputs(self):
        for name, payload, target in [
            ("неприпустимий.hex", "F03", "bin"),
            ("неприпустимий.b64", "A@@@==", "bin"),
            ("час.srt", "00:00:40,500 --> 00:00:01,000\nX", "vtt"),
            ("час.ttml", '<!DOCTYPE tt [<!ENTITY txt "test">]><tt/>', "srt"),
            ("помилка.mp4", b"bad movie", "wav"),
            ("дані.txt", "plain text", "mp4"),
        ]:
            with self.subTest(source=name):
                self.worker(self.fixture(name, payload), target, reject=True)
        self.worker(SAMPLES / "bad.jpg", "png", reject=True)
        self.worker(self.temp / "відсутнє.png", "jpg", reject=True)
        existing = self.fixture("збережене.jpg", b"keep me")
        self.worker(SAMPLES / "моє фото.png", "jpg", dst=existing, reject=True)
        archive = self.temp / "несумісні імена.zip"
        with ZipFile(archive, "w") as z:
            z.writestr("bad:name.txt", b"X")
        self.worker(archive, "tar", reject=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("runtime", nargs="?", type=Path, default=WORK / "build" / "runtime")
    parser.add_argument("-k", help="run tests containing this substring")
    args = parser.parse_args()
    Conversions.exe = args.exe.resolve()
    Conversions.runtime = args.runtime.resolve()
    if not Conversions.exe.is_file() or not Conversions.runtime.is_dir() or not SAMPLES.is_dir():
        parser.error("Expected a worker executable, runtime directory and samples/.")
    unittest.main(argv=[sys.argv[0], "-v"] + (["-k", args.k] if args.k else []))
