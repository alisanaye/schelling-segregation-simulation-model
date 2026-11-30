"""Render a schelling-tui frame dump (JSON) into a PNG screenshot.

The JSON is produced by `schelling-tui --dump`, so the picture is pixel-for-pixel
what the TUI draws: every character cell keeps its foreground and background
colour.

usage: python render_preview.py frame.json out.png [font_size] [caption] [--view=...]
"""

import json
import sys

from PIL import Image, ImageDraw, ImageFont

FONT_CANDIDATES = [
    r"C:\Windows\Fonts\CascadiaMono.ttf",
    r"C:\Windows\Fonts\consola.ttf",
    r"C:\Windows\Fonts\lucon.ttf",
    r"C:\Windows\Fonts\Cour.ttf",
    "DejaVuSansMono.ttf",
]


def find_font() -> str:
    for path in FONT_CANDIDATES:
        try:
            ImageFont.truetype(path, 12)
            return path
        except OSError:
            continue
    raise SystemExit("no monospace font found; edit FONT_CANDIDATES in this script")

BG = (5, 7, 11)
CARD = (10, 13, 19)
CARD_EDGE = (30, 38, 52)
TITLE = (226, 232, 240)
SUBTLE = (100, 116, 139)


def main() -> None:
    frame_path, out_path = sys.argv[1], sys.argv[2]
    font_size = int(sys.argv[3]) if len(sys.argv) > 3 else 18
    caption = sys.argv[4] if len(sys.argv) > 4 else ""

    data = json.load(open(frame_path, encoding="utf-8"))
    cols, rows = data["width"], data["height"]

    font = ImageFont.truetype(find_font(), font_size)
    small = ImageFont.truetype(find_font(), max(11, font_size - 5))
    cell_w = round(font.getlength("M"))
    ascent, descent = font.getmetrics()
    cell_h = ascent + descent

    pad = 26
    bar = 46
    width = cols * cell_w + pad * 2
    height = rows * cell_h + bar + pad + 30

    img = Image.new("RGB", (width, height), BG)
    draw = ImageDraw.Draw(img)
    draw.rounded_rectangle(
        [0, 0, width - 1, height - 1], radius=16, fill=CARD, outline=CARD_EDGE, width=2
    )

    # fake window chrome
    draw.text((pad, 15), "schelling-tui", font=font, fill=TITLE, stroke_width=1, stroke_fill=TITLE)
    title_w = draw.textlength("schelling-tui", font=font) + 14
    draw.text((pad + title_w, 15), "Schelling's model of segregation", font=small, fill=SUBTLE)
    for i, colour in enumerate([(248, 113, 113), (251, 191, 36), (52, 211, 153)]):
        x = width - pad - 12 - i * 22
        draw.ellipse([x, 18, x + 11, 29], fill=colour)

    # terminal cells
    top = bar
    for j, row in enumerate(data["rows"]):
        y = top + j * cell_h
        for i, cell in enumerate(row):
            x = pad + i * cell_w
            bg = cell.get("b")
            if bg:
                draw.rectangle([x, y, x + cell_w, y + cell_h], fill=tuple(bg))
            symbol = cell.get("s", " ")
            fg = cell.get("f")
            if symbol.strip() and fg:
                draw.text((x, y + ascent), symbol, font=font, fill=tuple(fg), anchor="ls")

    if caption:
        draw.text((pad, top + rows * cell_h + 14), caption, font=small, fill=SUBTLE)

    img.save(out_path)
    print(f"wrote {out_path} ({width}x{height})")


if __name__ == "__main__":
    main()
