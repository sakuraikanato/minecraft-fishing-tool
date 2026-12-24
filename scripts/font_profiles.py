"""Build non-renderable ink histograms for the four Japanese caption labels.
Only the developer needs a local Java Edition font cache. No game files are packaged.
"""
import json
import os
import zipfile
from pathlib import Path

base = Path(os.environ["APPDATA"]) / ".minecraft/assets"
labels = ["浮きが投げられる", "浮きが沈む", "浮きが回収される", "アイテムが壊れる"]
glyphs = set("".join(labels))
output = set()


def add_profile(label, matrix):
    ys = [y for y, row in enumerate(matrix) if any(row)]
    xs = [x for x, col in enumerate(zip(*matrix)) if any(col)]
    if not ys or not xs:
        return
    mat = [r[xs[0]:xs[-1]+1] for r in matrix[ys[0]:ys[-1]+1]]
    width, height = len(mat[0]), len(mat)
    if height < 6:
        return
    # Three vertical projections, plus horizontal row totals.
    bins = [sum(c[band*height//3:(band+1)*height//3]) for c in zip(*mat) for band in range(3)]
    bins += [sum(row) for row in mat]
    output.add(bytes([label, height]) + width.to_bytes(2, "little") + bytes(bins))


def render(font):
    for i, text in enumerate(labels):
        for scale in range(1, 11):
            for xp, yp in ((0, 0), (0, 1), (1, 0), (1, 1)) if scale % 2 else ((0, 0),):
                for spacing in (0, 1):
                    mat = [[] for _ in range(8*scale)]
                    for c in text:
                        rows = font[c]
                        xs = [x for x in range(16) if any(row & (0x8000 >> x) for row in rows)]
                        start, end = min(xs), max(xs)
                        size = end - start + 1
                        advance = ((size+spacing)//2 + 1)*scale
                        for y, row in enumerate(mat):
                            mask = rows[(2*y+yp)//scale]
                            for x in range(advance):
                                bit = (2*x+xp)//scale
                                row.append(int(bit < size and bool(mask & (0x8000 >> (start+bit)))))
                    add_profile(i, mat)


seen = set()
for file in ["5.json", "17.json", "36.json"]:
    index = json.loads((base / "indexes" / file).read_text(encoding="utf8"))["objects"]
    font = {}
    for key in ["unifont", "unifont_jp"]:
        data = index.get("minecraft/font/"+key+".zip")
        if not data:
            continue
        sha = data["hash"]
        with zipfile.ZipFile(base / "objects" / sha[:2] / sha) as package:
            name = next(p for p in package.namelist() if p.endswith(".hex"))
            for line in package.read(name).decode().splitlines():
                cp, value = line.split(":")
                if chr(int(cp,16)) in glyphs:
                    font[chr(int(cp,16))] = tuple(int(value[k:k+4],16) for k in range(0,64,4))
        fingerprint = tuple(sorted(font.items()))
        if fingerprint not in seen:
            seen.add(fingerprint)
            render(font)
Path("assets/captions.bin").write_bytes(b"".join(sorted(output)))
print(len(output), "caption profiles")
