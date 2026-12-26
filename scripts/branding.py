"""Render the checked-in icon and README header with Python 3 + Pillow."""
import math
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
ICONS = ROOT / 'assets' / 'icon'
DOCS = ROOT / 'docs' / 'images'
for folder in [ICONS, DOCS]:
    folder.mkdir(parents=True, exist_ok=True)

INK = '#0d1923'
MINT = '#53efb0'
WHITE = '#f2fbff'

def stroke(d, points, color, width):
    d.line(points, fill=color, width=width, joint='curve')
    r = width // 2
    for x, y in points:
        d.ellipse((x-r, y-r, x+r, y+r), fill=color)


def icon():
    im = Image.new('RGBA', (2048, 2048))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((90, 90, 1958, 1958), 430, fill=INK, outline='#243d49', width=15)
    # A split orbit and a continuous pulse leave a clear silhouette at 16px.
    for start in (23, 203):
        pts = [(1024+589*math.cos(math.radians(t)), 1024+589*math.sin(math.radians(t)))
               for t in range(start, start+135)]
        stroke(d, pts, WHITE, 118)
    stroke(d, [(335,1040),(716,1040),(882,744),(1144,1330),(1313,1040),(1713,1040)], MINT, 119)
    return im.resize((1024,1024), Image.Resampling.LANCZOS)


def font(size, weight):
    f = ImageFont.truetype(str(ROOT/'assets/fonts/InterVariable.ttf'), size)
    f.set_variation_by_axes([32, weight])
    return f


logo = icon()
logo.save(ICONS/'NetPulse.png')
logo.save(ICONS/'NetPulse.ico', sizes=[(n,n) for n in (16,20,24,32,40,48,64,96,128,256)])
logo.save(ICONS/'NetPulse.icns')
logo.resize((128,128), Image.Resampling.LANCZOS).save(ICONS/'window.png')
canvas = Image.new('RGB', (1800, 414), INK)
draw = ImageDraw.Draw(canvas)
for x in range(975,1800,36):
    for y in range(27,410,36):
        draw.ellipse((x-2,y-2,x+2,y+2), '#2a424a')
wave = [(958,231),(1030,231),(1066,207),(1102,231),(1178,231),(1214,250),
        (1268,154),(1322,304),(1380,93),(1436,231),(1508,231),(1544,187),
        (1580,231),(1652,231),(1688,207),(1724,231),(1800,231)]
stroke(draw, wave, MINT, 9)
for x,y in [wave[6],wave[8],wave[11]]:
    draw.ellipse((x-12,y-12,x+12,y+12), INK, WHITE, 6)
canvas.paste(logo.resize((288,288), Image.Resampling.LANCZOS), (53,63), logo.resize((288,288), Image.Resampling.LANCZOS))
draw.text((384,218), 'NetPulse', fill=WHITE, font=font(130,700), anchor='ls')
draw.text((392,291), 'IP   /   GEO   /   PING', fill=MINT, font=font(39,600), anchor='ls')
canvas.save(DOCS/'banner.png')
