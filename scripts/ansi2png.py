#!/usr/bin/env python3
"""Turns a terminal screen captured with `tmux capture-pane -e -p` into a
PNG, so the README shows what the app really drew.

    python3 scripts/ansi2png.py screen.ans out.png

Box-drawing lines and meter bars are drawn as shapes, not font glyphs, so
they join up the way they do in a terminal.
"""
import re
import sys

from PIL import Image, ImageDraw, ImageFont

FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"
BOLD = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf"
SIZE = 16
FG = (216, 222, 230)
BG = (18, 22, 28)
PAD = 18

# Which sides of the cell a box-drawing character reaches: up, right, down, left.
BOX = {
    "─": "rl", "│": "ud", "┌": "rd", "┐": "ld", "└": "ur", "┘": "ul",
    "├": "udr", "┤": "udl", "┬": "lrd", "┴": "lru", "┼": "udlr",
}
BARS = "▁▂▃▄▅▆▇█"


def parse(text):
    """Yields rows of cells: (char, fg, bg, bold, dim)."""
    rows = []
    fg, bg, bold, dim = None, None, False, False
    for line in text.split("\n"):
        row = []
        for part in re.split(r"(\x1b\[[0-9;]*m)", line):
            if part.startswith("\x1b["):
                codes = [int(c) if c else 0 for c in part[2:-1].split(";")]
                i = 0
                while i < len(codes):
                    c = codes[i]
                    if c == 0:
                        fg, bg, bold, dim = None, None, False, False
                    elif c == 1:
                        bold = True
                    elif c == 2:
                        dim = True
                    elif c == 22:
                        bold = dim = False
                    elif c == 39:
                        fg = None
                    elif c == 49:
                        bg = None
                    elif c in (38, 48) and i + 4 < len(codes) and codes[i + 1] == 2:
                        rgb = tuple(codes[i + 2 : i + 5])
                        if c == 38:
                            fg = rgb
                        else:
                            bg = rgb
                        i += 4
                    i += 1
            else:
                for ch in part:
                    row.append((ch, fg, bg, bold, dim))
        rows.append(row)
    while rows and not rows[-1]:
        rows.pop()
    return rows


def main(src, out):
    rows = parse(open(src, encoding="utf-8").read())
    font = ImageFont.truetype(FONT, SIZE)
    bold_font = ImageFont.truetype(BOLD, SIZE)
    cw = round(font.getlength("M"))
    ch = round(SIZE * 1.35)
    cols = max(len(r) for r in rows)
    img = Image.new("RGB", (cols * cw + PAD * 2, len(rows) * ch + PAD * 2), BG)
    d = ImageDraw.Draw(img)
    for y, row in enumerate(rows):
        for x, (c, fg, bg, bold, dim) in enumerate(row):
            px, py = PAD + x * cw, PAD + y * ch
            if bg:
                d.rectangle([px, py, px + cw - 1, py + ch - 1], fill=bg)
            color = fg or FG
            if dim:
                base = bg or BG
                color = tuple((a + b) // 2 for a, b in zip(color, base))
            if c in BOX:
                mx, my = px + cw // 2, py + ch // 2
                for side in BOX[c]:
                    if side == "u":
                        d.line([mx, py, mx, my], fill=color)
                    elif side == "d":
                        d.line([mx, my, mx, py + ch - 1], fill=color)
                    elif side == "l":
                        d.line([px, my, mx, my], fill=color)
                    elif side == "r":
                        d.line([mx, my, px + cw - 1, my], fill=color)
            elif c in BARS:
                h = round(ch * 0.8 * (BARS.index(c) + 1) / 8)
                bottom = py + round(ch * 0.85)
                d.rectangle([px + 1, bottom - h, px + cw - 2, bottom], fill=color)
            elif c != " ":
                d.text((px, py + 2), c, font=bold_font if bold else font, fill=color)
    img.save(out, optimize=True)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
