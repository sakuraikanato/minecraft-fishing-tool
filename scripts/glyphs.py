"""Generate scale-independent, non-renderable character signatures for Rust OCR.

Run from the repository root with Python 3 and Pillow. Only this developer tool
reads the installed Java Edition assets. The executable uses the finished table.
"""
from collections import Counter
from itertools import groupby
from pathlib import Path
import io
import json
import os
import struct
import zipfile

from PIL import Image

ROOT = Path(os.environ["APPDATA"]) / ".minecraft"
ASSETS = ROOT / "assets"
INDEXES = ("5", "17", "36")
FIXTURES = ("浮きが投げられる", "浮きが沈む", "浮きが回収される", "アイテムが壊れる",
            "浮きが沈まない", "足音", "遠くで浮きが沈む音", "水が流れる", "魚が跳ねる", "猫が鳴く")


def asset(index, name):
    key = index["minecraft/" + name]["hash"]
    return ASSETS / "objects" / key[:2] / key


def crop(matrix):
    ys = [i for i, row in enumerate(matrix) if any(row)]
    xs = [i for i, col in enumerate(zip(*matrix)) if any(col)]
    if not ys or not xs:
        return []
    return [row[xs[0]:xs[-1]+1] for row in matrix[ys[0]:ys[-1]+1]]


def signature(mat):
    # Repeated adjacent columns/rows carry only scaling information.
    cols = [col for col, _ in groupby(zip(*mat))]
    rows = [row for row, _ in groupby(zip(*cols))]
    if not rows or len(rows)*len(cols) < 6:
        return None
    value = len(cols)
    for row in rows:
        bits = sum(v << x for x, v in enumerate(row))
        value = (value*0x100000001b3 ^ (bits+1)) & 0xffffffffffffffff
    return value


def glyphs(index, source):
    with zipfile.ZipFile(asset(index, "font/" + source + ".zip")) as archive:
        name = next(n for n in archive.namelist() if n.endswith(".hex"))
        for line in archive.read(name).decode().splitlines():
            code, mask = line.split(":")
            n = int(code,16)
            if not (0x3000 <= n <= 0x30ff or 0x4e00 <= n <= 0x9fff or 0xff01 <= n <= 0xff5e):
                continue
            if len(mask) == 64:
                yield chr(n), tuple(int(mask[k:k+4], 16) for k in range(0,64,4))


def matrix(rows):
    return [[(row >> (15-i)) & 1 for i in range(16)] for row in rows]


def test_images(font):
    # A few synthetic 2x text lines for cargo test, encoded as packed white pixels.
    data = bytearray()
    for text in FIXTURES:
        rows = [[] for _ in range(16)]
        for char in text:
            glyph = matrix(font[char])
            ink = [i for i, col in enumerate(zip(*glyph)) if any(col)]
            for row, src in zip(rows, glyph):
                row.extend(src[ink[0]:ink[-1]+1])
                row.extend([0,0])
        width = len(rows[0])
        data.extend(struct.pack("<H", width))
        for row in rows:
            data.extend(sum(v << i for i,v in enumerate(row)).to_bytes((width+7)//8,"little"))
    Path("tests").mkdir(exist_ok=True)
    Path("tests/caption_lines.bin").write_bytes(data)


def main():
    freq = Counter()
    variants = set()
    for id_ in INDEXES:
        index = json.loads((ASSETS / "indexes" / (id_+".json")).read_text(encoding="utf8"))["objects"]
        lang = json.loads(asset(index,"lang/ja_jp.json").read_text(encoding="utf8"))
        for key, text in lang.items():
            if key.startswith("subtitles."):
                freq.update(text)
        font = dict(glyphs(index,"unifont"))
        variants.update(font.items())
        if "minecraft/font/unifont_jp.zip" in index:
            font.update(glyphs(index,"unifont_jp"))
            variants.update(font.items())

    codes = {}
    def record(c, glyph):
        key = signature(crop(glyph))
        if key is None:
            return
        # Identical shapes can have different code points. Prefer those common in subtitles.
        rank = (freq[c], c.isascii(), -ord(c))
        if key not in codes or rank > codes[key][0]:
            codes[key] = (rank, c)

    for c, rows in variants:
        mat = matrix(rows)
        record(c, mat)
        if freq[c] or ord(c) < 0x3100:
            # At 1x the game samples every other source pixel.
            left = next((i for i, col in enumerate(zip(*mat)) if any(col)),0)
            for a in (0,1):
                for b in (0,1):
                    record(c, [r[left+a::2] for r in mat[b::2]])

    # Read only fingerprints for printable ASCII from the default display font.
    with zipfile.ZipFile(ROOT / "versions/1.21.11/1.21.11.jar") as archive:
        mask = Image.open(io.BytesIO(archive.read("assets/minecraft/textures/font/ascii.png"))).convert("RGBA").getchannel("A")
        for n in range(33,127):
            x,y = n%16*8,n//16*8
            record(chr(n), [[int(mask.getpixel((x+i,y+j))>0) for i in range(8)] for j in range(8)])
    Path("assets/glyphs.bin").write_bytes(b"".join(
        struct.pack("<QH",key,ord(c)) for key, (_,c) in sorted(codes.items())))
    test_images(font)
    print(len(codes), "shape signatures for", len(set(c for _,c in codes.values())), "characters")


if __name__ == "__main__":
    main()
