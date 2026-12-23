#!/usr/bin/env python3
"""Turn fonts/*.txt into core/src/font_data.rs. Run from the repo root after changing a letter."""
import pathlib
root = pathlib.Path(__file__).resolve().parent.parent
out = ["//! Made by tools/font.py from fonts/*.txt. Don't edit.", "", "use crate::font::Glyph;", ""]
for name in ("plain", "roman"):
    glyphs = []
    for line in (root / "fonts" / f"{name}.txt").read_text().splitlines():
        if not line or line.startswith("# ") and not line.startswith("# 2 "):
            continue
        ch, top, rows = line.split(" ")
        rows = rows.split("/")
        w = len(rows[0])
        assert all(len(r) == w for r in rows), (name, ch, rows)
        assert w <= 16 and set("".join(rows)) <= set("#."), (name, ch)
        bits = [sum(1 << i for i, c in enumerate(r) if c == "#") for r in rows]
        glyphs.append((ord(ch), w, int(top), bits, ch))
    glyphs.sort()
    assert len({g[0] for g in glyphs}) == len(glyphs)
    out += [f"/// {len(glyphs)} letters, sorted by code.", f"pub static {name.upper()}: [Glyph; {len(glyphs)}] = ["]
    for code, w, top, bits, ch in glyphs:
        out.append(f"    Glyph {{ code: {code}, width: {w}, top: {top}, rows: &[{', '.join(map(str, bits))}] }},")
    out += ["];", ""]
(root / "core/src/font_data.rs").write_text("\n".join(out))
