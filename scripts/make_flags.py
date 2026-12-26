#!/usr/bin/env python3
"""Собрать атлас флагов стран для программы: assets/flags/atlas.png и assets/flags/codes.txt.

    python3 scripts/make_flags.py [--cache КАТАЛОГ]

Флаги — из набора flag-icons (https://github.com/lipis/flag-icons, лицензия MIT), вариант 4:3:
все флаги одного размера, в таблице стоят ровно. Берутся только двухбуквенные коды (страны и
территории ISO 3166-1, плюс EU, UN, XK). Каждый SVG рисуется ffmpeg (librsvg) крупно и уменьшается
до ячейки атласа; вокруг ячейки — поле из её же крайних пикселей, чтобы при уменьшении на экране
соседние флаги не «протекали» друг в друга.

Запускать заново нужно, только чтобы обновить набор флагов: готовые файлы лежат в репозитории.
Нужны ffmpeg с librsvg и Pillow.
"""
import argparse
import io
import subprocess
import sys
import tarfile
import urllib.request
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
VERSION = "v7.6.0"
URL = f"https://github.com/lipis/flag-icons/archive/refs/tags/{VERSION}.tar.gz"
# В codes.txt храним сетку исходных флагов; для PNG масштабируем её целиком
# в 5/8 (см. Sheet::embedded). На экране до 20×15 точек, на Retina — 40×30 пикселей.
SOURCE_CELL = (64, 48)
SOURCE_PAD = 8
CELL = tuple(n * 5 // 8 for n in SOURCE_CELL)
PAD = SOURCE_PAD * 5 // 8
STEP = (CELL[0] + PAD * 2, CELL[1] + PAD * 2)
COLS = 16
OVERSAMPLE = 4  # во сколько раз крупнее рисуется SVG перед уменьшением


def paste_flag(atlas: Image.Image, i: int, source: Image.Image) -> None:
    # Уменьшаем каждый флаг отдельно, без подмешивания соседей. Поля строим после фильтрации.
    small = source.resize(CELL, Image.LANCZOS)
    edge = Image.new("RGBA", STEP)
    for dx in range(STEP[0]):
        for dy in range(STEP[1]):
            sx = min(max(dx - PAD, 0), CELL[0] - 1)
            sy = min(max(dy - PAD, 0), CELL[1] - 1)
            edge.putpixel((dx, dy), small.getpixel((sx, sy)))
    atlas.paste(edge, ((i % COLS) * STEP[0], (i // COLS) * STEP[1]))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--cache", type=Path, default=Path("/tmp/netpulse-flags"), help="куда скачать и распаковать набор")
    args = ap.parse_args()
    args.cache.mkdir(parents=True, exist_ok=True)
    archive = args.cache / f"flag-icons-{VERSION}.tar.gz"
    if not archive.is_file():
        print("скачиваю", URL)
        archive.write_bytes(urllib.request.urlopen(URL, timeout=120).read())

    svgs: dict[str, bytes] = {}
    licence = None
    with tarfile.open(archive) as tar:
        for member in tar.getmembers():
            path = Path(member.name)
            if path.name == "LICENSE" and len(path.parts) == 2:
                licence = tar.extractfile(member).read()
            if path.parent.name == "4x3" and path.suffix == ".svg" and len(path.stem) == 2 and path.stem.isalpha():
                svgs[path.stem.upper()] = tar.extractfile(member).read()
    if not svgs or licence is None:
        print("в архиве нет флагов 4x3 или файла лицензии", file=sys.stderr)
        return 1

    codes = sorted(svgs)
    rows = -(-len(codes) // COLS)
    atlas = Image.new("RGBA", (COLS * STEP[0], rows * STEP[1]), (0, 0, 0, 0))
    big = (SOURCE_CELL[0] * OVERSAMPLE, SOURCE_CELL[1] * OVERSAMPLE)
    for i, code in enumerate(codes):
        svg = args.cache / f"{code}.svg"
        svg.write_bytes(svgs[code])
        done = subprocess.run(
            ["ffmpeg", "-loglevel", "error", "-keep_ar", "0", "-width", str(big[0]), "-height", str(big[1]),
             "-i", str(svg), "-frames:v", "1", "-f", "image2pipe", "-c:v", "png", "-"],
            capture_output=True,
        )
        if done.returncode != 0 or not done.stdout:
            print(f"{code}: ffmpeg не нарисовал флаг: {done.stderr.decode()[-300:]}", file=sys.stderr)
            return 1
        flag = Image.open(io.BytesIO(done.stdout)).convert("RGBA")
        if flag.size != big:
            flag = flag.resize(big, Image.LANCZOS)
        # Флаг непрозрачный: подложка убирает полупрозрачные края, которые оставляет растеризатор.
        solid = Image.new("RGBA", big, (255, 255, 255, 255))
        solid.alpha_composite(flag)
        paste_flag(atlas, i, solid.resize(SOURCE_CELL, Image.LANCZOS))

    out = ROOT / "assets" / "flags"
    out.mkdir(parents=True, exist_ok=True)
    atlas.save(out / "atlas.png", optimize=True)
    (out / "codes.txt").write_text(f"{SOURCE_CELL[0]} {SOURCE_CELL[1]} {SOURCE_PAD} {COLS}\n{' '.join(codes)}\n", encoding="utf-8")
    (out / "LICENSE-flag-icons.txt").write_bytes(licence)
    print(f"{len(codes)} флагов, атлас {atlas.size[0]}x{atlas.size[1]}, {(out / 'atlas.png').stat().st_size} байт")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
