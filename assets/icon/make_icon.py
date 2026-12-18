"""Draws the Rumbo icon: a compass whose needle is a short Git history.

The north half of the needle points north-east; the south half is a line of
commits (a node at the center and one at the tail). Writes rumbo.svg,
rumbo.png (1024 px), rumbo.ico (16 to 256 px) and png/rumbo-N.png (the sizes
installers use on macOS and Linux). Needs Pillow.
Run: python assets/icon/make_icon.py
"""

import math
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
S = 1024  # design size
BG = (26, 111, 230)  # the app's blue: hsl(214, 80%, 50%)
FG = (255, 255, 255)
ANGLE = math.radians(45)  # the needle points north-east

C = S / 2
RADIUS, CORNER = S / 2, 224  # rounded square
RING_R, RING_W = 330, 44
TIP = 252  # needle tip distance from the center
HALF_W = 74  # needle half width at the center
NODE_R, NODE_W = 62, 30  # commit at the center (hollow)
TAIL, TAIL_R, LINE_W = 236, 50, 36  # commit at the tail (solid)


def polar(d, a):
    # Screen y grows downwards, so north-east is (+cos, -sin).
    return (C + d * math.cos(a), C - d * math.sin(a))


tip = polar(TIP, ANGLE)
left = polar(HALF_W, ANGLE + math.pi / 2)
right = polar(HALF_W, ANGLE - math.pi / 2)
tail = polar(TAIL, ANGLE + math.pi)


def svg():
    f = lambda p: f"{p[0]:.1f},{p[1]:.1f}"
    hexa = lambda c: "#%02x%02x%02x" % c
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {S} {S}">
  <rect width="{S}" height="{S}" rx="{CORNER}" fill="{hexa(BG)}"/>
  <circle cx="{C}" cy="{C}" r="{RING_R}" fill="none" stroke="{hexa(FG)}" stroke-width="{RING_W}"/>
  <polygon points="{f(tip)} {f(left)} {f(right)}" fill="{hexa(FG)}"/>
  <line x1="{C}" y1="{C}" x2="{tail[0]:.1f}" y2="{tail[1]:.1f}" stroke="{hexa(FG)}" stroke-width="{LINE_W}"/>
  <circle cx="{tail[0]:.1f}" cy="{tail[1]:.1f}" r="{TAIL_R}" fill="{hexa(FG)}"/>
  <circle cx="{C}" cy="{C}" r="{NODE_R}" fill="{hexa(BG)}" stroke="{hexa(FG)}" stroke-width="{NODE_W}"/>
</svg>
"""


def raster(scale=4):
    n = S * scale
    k = lambda v: v * scale
    pt = lambda p: (k(p[0]), k(p[1]))
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([0, 0, n - 1, n - 1], radius=k(CORNER), fill=BG)

    def circle(r, fill=None, outline=None, width=0):
        d.ellipse([k(C - r), k(C - r), k(C + r), k(C + r)], fill=fill, outline=outline, width=k(width))

    circle(RING_R + RING_W / 2, outline=FG, width=RING_W)
    d.polygon([pt(tip), pt(left), pt(right)], fill=FG)
    d.line([pt((C, C)), pt(tail)], fill=FG, width=k(LINE_W))
    d.ellipse([k(tail[0] - TAIL_R), k(tail[1] - TAIL_R), k(tail[0] + TAIL_R), k(tail[1] + TAIL_R)], fill=FG)
    circle(NODE_R + NODE_W / 2, fill=FG)
    circle(NODE_R - NODE_W / 2, fill=BG)
    return img.resize((S, S), Image.LANCZOS)


if __name__ == "__main__":
    (HERE / "rumbo.svg").write_text(svg(), encoding="utf-8")
    big = raster()
    big.save(HERE / "rumbo.png")
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    big.save(HERE / "rumbo.ico", sizes=[(s, s) for s in sizes])
    (HERE / "png").mkdir(exist_ok=True)
    for n in (32, 48, 64, 128, 256, 512):
        big.resize((n, n), Image.LANCZOS).save(HERE / "png" / f"rumbo-{n}.png")
    # macOS icons only take 1024 px as the retina version of 512.
    big.save(HERE / "png" / "rumbo-512@2x.png")
    print("wrote", ", ".join(p.name for p in sorted(HERE.glob("rumbo.*"))))
