#!/usr/bin/env python3
"""Снимки мини-окна NetPulse с образцом данных — проверить вёрстку без Mac и Windows.

    python3 scripts/shots.py КАТАЛОГ [страница[:состояние] ...] [--scale 2] [--theme light:blue]

Страницы: main, settings. Состояния: bases, loading, offline, nov6, empty, many, desktop
(что в них показано — в `demo_fill`, src/app.rs).

Перед снимком можно пощёлкать и навести мышь — проверить кнопки, переключатели, подсказки:
    --click 300,23 --hover 100,300        координаты в точках окна, по порядку

Запускает отладочную сборку (`cargo build`) во временном X-сервере (Xvfb) в режиме
NETPULSE_DEMO — окно с образцом данных, без обращений в сеть и без значка в трее — и сохраняет
PNG каждой страницы. Высоту окно подбирает само; снимок обрезается по окну, а углы скругляются
так же, как их скругляет программа (во временном X-сервере прозрачности нет, углы были бы чёрными).
Шрифты у egui свои, поэтому картинка совпадает с тем, что будет на macOS и Windows; тень окна
и само появление у значка здесь не видны. Нужны Xvfb, ffmpeg и Pillow. Настройки пользователя
не трогает: у программы на время съёмки свой домашний каталог.
"""
import argparse
import ctypes
import ctypes.util
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
PAGES = ("main", "settings")
# Ширина окна, наибольшая высота и скругление углов — как в src/app.rs (WIDTH, MAX_H, RADIUS).
WIDTH, MAX_H, RADIUS = 340, 640, 12


class Pointer:
    """Мышь во временном X-сервере (расширение XTEST) — без установки xdotool."""

    def __init__(self, display: str, scale: int):
        self.x11 = ctypes.CDLL(ctypes.util.find_library("X11") or "libX11.so.6")
        self.xtst = ctypes.CDLL(ctypes.util.find_library("Xtst") or "libXtst.so.6")
        self.x11.XOpenDisplay.restype = ctypes.c_void_p
        self.dpy = ctypes.c_void_p(self.x11.XOpenDisplay(display.encode()))
        if not self.dpy:
            raise RuntimeError(f"не удалось открыть дисплей {display}")
        self.scale = scale

    def move(self, x: float, y: float) -> None:
        self.xtst.XTestFakeMotionEvent(self.dpy, -1, int(x * self.scale), int(y * self.scale), 0)
        self.x11.XFlush(self.dpy)

    def click(self, x: float, y: float) -> None:
        self.move(x, y)
        time.sleep(0.25)
        for down in (1, 0):
            self.xtst.XTestFakeButtonEvent(self.dpy, 1, down, 0)
            self.x11.XFlush(self.dpy)
            time.sleep(0.12)


class Step(argparse.Action):
    """--click и --hover складываются в один список в том порядке, в каком написаны."""

    def __call__(self, parser, namespace, values, option_string=None):
        x, y = (float(v) for v in values.split(","))
        namespace.steps = (getattr(namespace, "steps", None) or []) + [(option_string.lstrip("-"), x, y)]


def trim(path: Path, size: tuple[int, int], scale: int) -> None:
    """Обрезать снимок экрана по окну и скруглить углы."""
    image = Image.open(path).convert("RGBA").crop((0, 0, size[0] * scale, size[1] * scale))
    mask = Image.new("L", image.size, 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, image.width - 1, image.height - 1), RADIUS * scale, fill=255)
    image.putalpha(ImageChops.multiply(image.getchannel("A"), mask))
    image.save(path)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("out", type=Path)
    ap.add_argument("pages", nargs="*", default=list(PAGES))
    ap.add_argument("--scale", type=int, default=2, help="плотность пикселей: 2 — как на Retina")
    ap.add_argument("--lang", choices=("ru", "en"), default="ru")
    ap.add_argument("--display", default=":97")
    ap.add_argument("--theme", default="", metavar="ТЕМА[:АКЦЕНТ]",
                    help="оформление: dark | light | system и green | teal | blue | violet | pink, например light:blue")
    ap.add_argument("--suffix", default="", help="добавка к имени файла; с дефиса — через знак равенства: --suffix=-light")
    ap.add_argument("--click", action=Step, metavar="X,Y", help="щёлкнуть перед снимком")
    ap.add_argument("--hover", action=Step, metavar="X,Y", help="навести мышь перед снимком")
    args = ap.parse_args()
    binary = ROOT / "target" / "debug" / "netpulse"
    if not binary.is_file():
        print("нет target/debug/netpulse — сначала cargo build", file=sys.stderr)
        return 1
    # Экран — с запасом под подсказки, которые выходят за край окна вниз.
    w, h = WIDTH * args.scale, (MAX_H + 60) * args.scale
    args.out.mkdir(parents=True, exist_ok=True)
    xvfb = subprocess.Popen(["Xvfb", args.display, "-screen", "0", f"{w}x{h}x24", "-nolisten", "tcp", "-nocursor"],
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    failed = False
    try:
        time.sleep(1.0)
        for page in args.pages:
            with tempfile.TemporaryDirectory() as home:
                size_file = Path(home) / "window-size"
                env = {"PATH": os.environ["PATH"], "DISPLAY": args.display, "HOME": home, "XDG_CONFIG_HOME": home,
                       "NETPULSE_LANG": args.lang, "NETPULSE_DEMO": page, "NETPULSE_DEMO_THEME": args.theme, "NETPULSE_DEMO_SIZE_FILE": str(size_file),
                       "WINIT_X11_SCALE_FACTOR": str(args.scale), "LIBGL_ALWAYS_SOFTWARE": "1"}
                app = subprocess.Popen([str(binary)], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
                try:
                    # Мышь — в угол экрана под окном: иначе она стоит посреди окна и вызывает подсказку.
                    Pointer(args.display, args.scale).move(WIDTH - 1, MAX_H + 59)
                    time.sleep(3.5)
                    for kind, x, y in getattr(args, "steps", None) or []:
                        pointer = Pointer(args.display, args.scale)
                        (pointer.click if kind == "click" else pointer.move)(x, y)
                        time.sleep(1.2 if kind == "hover" else 0.7)
                    if app.poll() is not None:
                        _, err = app.communicate()
                        print(f"{page}: программа завершилась: {err.decode()[-600:]}", file=sys.stderr)
                        failed = True
                        continue
                    target = args.out / f"{page.replace(':', '-')}{args.suffix}.png"
                    grab = subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "x11grab", "-draw_mouse", "0", "-video_size", f"{w}x{h}",
                                           "-i", args.display, "-frames:v", "1", str(target)], capture_output=True, text=True)
                    if grab.returncode != 0:
                        print(f"{page}: снимок не получился: {grab.stderr[-300:]}", file=sys.stderr)
                        failed = True
                        continue
                    try:
                        size = tuple(int(float(v)) for v in size_file.read_text().split("x"))
                    except (OSError, ValueError):
                        print(f"{page}: программа не сообщила размер окна, снимок не обрезан", file=sys.stderr)
                        failed = True
                    else:
                        # С подсказкой или выпадающим списком снимок остаётся целым: они могут выходить за окно.
                        if not any(kind == "hover" for kind, _, _ in getattr(args, "steps", None) or []):
                            trim(target, size, args.scale)
                        print(f"{target}  окно {size[0]}x{size[1]}")
                finally:
                    app.kill()
                    app.wait()
    finally:
        xvfb.terminate()
        xvfb.wait()
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())