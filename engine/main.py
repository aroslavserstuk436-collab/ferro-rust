"""One local conversion requested by FERRO's Rust worker."""
import json
import re
import sys
import traceback
from pathlib import Path

import archives
import documents
import extras
import messages
import pictures
import tables


def emit(**event):
    print(json.dumps(event, ensure_ascii=True), flush=True)


def routes():
    return {
        suffix: (module, targets)
        for module in (pictures, documents, tables, archives, extras, messages)
        for suffix, targets in module.routes().items()
    }


def run(task):
    src, dst = Path(task["src"]), Path(task["dst"])
    target = task["target"]
    if not src.is_file():
        raise ValueError("Вхідний файл переміщено або видалено.")
    if dst.exists() or not str(dst).endswith("." + target):
        raise ValueError("Неможливо створити файл. Змініть папку збереження.")
    catalog = routes()
    name = src.name.lower()
    key = max((s for s in catalog if name.endswith("." + s)), key=len, default="")
    if not key or target not in catalog[key][1]:
        raise ValueError("Для цього файлу формат недоступний.")

    options = task.get("options") or {}
    quality = options.get("quality")
    scale = options.get("scale")
    return catalog[key][0].convert(src, dst, target, {
        "quality": quality if quality in range(10, 101) else 90,
        "scale": scale if scale in (25, 50, 75, 100, 150, 200) else 100,
        "_progress": lambda p: emit(progress=p),
    })


if __name__ == "__main__":
    if "--catalog" in sys.argv:
        emit(routes={k: targets for k, (_, targets) in routes().items()})
    else:
        try:
            task = json.loads(sys.stdin.buffer.read().decode("utf-8-sig"))
            emit(done=True, note=run(task) or "")
        except Exception as ex:
            traceback.print_exc(file=sys.stderr)
            msg = "Не вдалося обробити файл. Перевірте його вміст або виберіть інший формат."
            if isinstance(ex, MemoryError):
                msg = "Для цього файлу бракує оперативної пам’яті."
            elif isinstance(ex, PermissionError):
                msg = "Доступ заборонено. Закрийте файл або змініть папку збереження."
            elif isinstance(ex, OSError) and ex.errno == 28:
                msg = "На диску немає вільного місця."
            elif isinstance(ex, ValueError) and re.search("[а-яА-ЯіїєЄІЇ]", str(ex)):
                msg = str(ex)[:500]
            emit(error=msg)
            sys.exit(1)
