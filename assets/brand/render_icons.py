"""Renders the ForwardClash mark from assets/brand/logo.svg geometry.

The SVG is the canonical drawing. This script repeats its coordinates so the
traced PNG and ICO files match the vector. Edit both together.
"""

from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent

FIELD = (231, 166, 196, 255)      # #e7a6c4 plum blossom
INK = (43, 17, 25, 255)           # #2b1119 near-black plum
RADIUS = 96

UPPER = [(80, 160), (320, 160), (320, 112), (456, 192), (320, 272), (320, 224), (80, 224)]
LOWER = [(432, 352), (192, 352), (192, 400), (56, 320), (192, 240), (192, 288), (432, 288)]

SUPERSAMPLE = 8
BASE = 512


def render(size: int) -> Image.Image:
    scale = size * SUPERSAMPLE / BASE
    canvas = Image.new("RGBA", (size * SUPERSAMPLE, size * SUPERSAMPLE), (0, 0, 0, 0))
    draw = ImageDraw.Draw(canvas)
    draw.rounded_rectangle(
        (0, 0, canvas.width - 1, canvas.height - 1),
        radius=RADIUS * scale,
        fill=FIELD,
    )
    for points in (UPPER, LOWER):
        scaled = [(x * scale, y * scale) for x, y in points]
        draw.polygon(scaled, fill=INK)
    return canvas.resize((size, size), Image.LANCZOS)


def main() -> None:
    sizes = [16, 24, 32, 48, 64, 128, 256, 512]
    frames = {size: render(size) for size in sizes}
    for size in sizes:
        frames[size].save(HERE / f"icon-{size}.png")
    frames[256].save(
        HERE / "icon.ico",
        format="ICO",
        sizes=[(s, s) for s in sizes if s <= 256],
    )
    # The tray loads a single PNG frame.
    frames[64].save(ROOT / "src" / "icon.png")
    (ROOT / "src" / "icon.svg").write_text(
        (HERE / "logo.svg").read_text(encoding="utf-8"), encoding="utf-8"
    )
    print("wrote icon PNGs, icon.ico, src/icon.png and src/icon.svg")


if __name__ == "__main__":
    main()
