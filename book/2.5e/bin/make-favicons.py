#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow>=11"]
# ///
"""Make the favicons from the hornbill's head and beak on the cover.

Usage: bin/make-favicons.py   (from book/2.5e; writes the icons to this directory)

  favicon.ico            16, 32, and 48 px, tuned for small sizes (browser tabs)
  apple-touch-icon.png   180 px on white (iOS fills transparency with black)
  icon-192.png           192 px, transparent (web app manifest)
  icon-512.png           512 px, transparent (web app manifest)
  icon-512-maskable.png  512 px on white, inside the maskable safe zone

The files are listed under `project: resources:` in _quarto.yml, so Quarto
copies them to the root of the site; favicon.html links to them.
"""

from collections import deque
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageEnhance, ImageFilter

COVER = Path("images/cover.png")
OUT = Path(".")
WHITE = (255, 255, 255, 255)

# The head and beak in cover.png (2100 x 2756)
REGION = (800, 1000, 1700, 1560)
# Cut off the neck along this line (coordinates within REGION); below it goes
NECK_CUT = [(0, 330), (100, 330), (250, 372), (400, 372), (520, 350), (570, 335), (620, 370), (645, 470)]
# Pixels of the back of the head to leave out, so the face is larger
TRIM_LEFT = 40


def is_background(p, t=232):
    r, g, b, _ = p
    return r > t and g > t and b > t and max(r, g, b) - min(r, g, b) < 18


def cut_out_head():
    im = Image.open(COVER).convert("RGBA").crop(REGION)
    w, h = im.size
    px = im.load()

    # The white background: flood fill from every edge
    bg = Image.new("L", (w, h), 0)
    bp = bg.load()
    q = deque(
        [(x, 0) for x in range(w)] + [(x, h - 1) for x in range(w)]
        + [(0, y) for y in range(h)] + [(w - 1, y) for y in range(h)]
    )
    while q:
        x, y = q.popleft()
        if not (0 <= x < w and 0 <= y < h) or bp[x, y] or not is_background(px[x, y]):
            continue
        bp[x, y] = 255
        q.extend(((x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)))

    neck = Image.new("L", (w, h), 0)
    ImageDraw.Draw(neck).polygon(NECK_CUT + [(NECK_CUT[-1][0], h), (0, h)], fill=255)

    alpha = Image.new("L", (w, h), 255)
    alpha.paste(0, mask=bg)
    alpha.paste(0, mask=neck)
    alpha = alpha.filter(ImageFilter.GaussianBlur(1.2))  # soften the edges
    im = Image.composite(im, Image.new("RGBA", (w, h), (0, 0, 0, 0)), alpha)
    box = alpha.point(lambda a: 255 if a > 8 else 0).getbbox()
    return im.crop((box[0] + TRIM_LEFT, box[1], box[2], box[3]))


def icon(head, size, padding, background=None):
    """The head centered in a square of `size` px, with `padding` (a fraction) on each side."""
    side = max(head.size)
    canvas = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    canvas.paste(head, ((side - head.width) // 2, (side - head.height) // 2), head)
    inner = round(size * (1 - 2 * padding))
    out = Image.new("RGBA", (size, size), background or (0, 0, 0, 0))
    offset = (size - inner) // 2
    scaled = canvas.resize((inner, inner), Image.LANCZOS)
    out.alpha_composite(scaled, (offset, offset))
    return out


def tune_small(img, size):
    """Small sizes: more saturation, sharpen, and a thin dark outline so the
    cream beak stays visible on light tabs."""
    alpha = img.getchannel("A")
    rgb = ImageEnhance.Color(img.convert("RGB")).enhance(1.25)
    rgb = rgb.filter(ImageFilter.UnsharpMask(radius=1, percent=80 if size > 16 else 60, threshold=0))
    img = rgb.convert("RGBA")
    img.putalpha(alpha)
    ring = ImageChops.subtract(alpha.filter(ImageFilter.MaxFilter(3)), alpha)
    outline = Image.new("RGBA", img.size, (45, 28, 20, 0))
    outline.putalpha(ring.point(lambda v: int(v * 0.85)))
    return Image.alpha_composite(outline, img)


def main():
    head = cut_out_head()

    small = [tune_small(icon(head, s, 0.0), s) for s in (16, 32, 48)]
    small[2].save(OUT / "favicon.ico", sizes=[(16, 16), (32, 32), (48, 48)], append_images=small[:2])

    icon(head, 180, 0.08, WHITE).convert("RGB").save(OUT / "apple-touch-icon.png", optimize=True)
    icon(head, 192, 0.04).save(OUT / "icon-192.png", optimize=True)
    icon(head, 512, 0.04).save(OUT / "icon-512.png", optimize=True)
    # Maskable: the safe zone is the circle with a diameter of 80% of the icon
    icon(head, 512, 0.17, WHITE).convert("RGB").save(OUT / "icon-512-maskable.png", optimize=True)


if __name__ == "__main__":
    main()
