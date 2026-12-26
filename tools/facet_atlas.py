#!/usr/bin/env python3
"""facet-atlas — Power-of-Two Texture/Sprite Atlas Packer + JSON UV Manifest (reduces draw calls)."""
import argparse
import json
import math
from pathlib import Path


def next_pow2(n: int) -> int:
    return 1 << max(0, (n - 1).bit_length())


def pack_atlas(src_dir: str, out_png: str, out_json: str, pad: int = 2, max_size: int = 4096, trim: bool = False) -> dict:
    try:
        from PIL import Image
    except ImportError as imp_err:
        return {"ok": False, "err": f"optional dependency missing: {imp_err} (install pillow)"}
    pad = max(0, int(pad))
    max_size = max(16, int(max_size))
    imgs = []
    seen_names: set[str] = set()
    trimmed_count = 0
    src_p = Path(src_dir)
    if not src_p.is_dir():
        return {"ok": False, "err": f"directory not found: {src_dir}"}
    try:
        entries = sorted(src_p.iterdir())
    except OSError as e:
        return {"ok": False, "err": f"cannot list directory '{src_dir}': {e}"}
    for p in entries:
        if not p.is_file() or p.suffix.lower() != ".png":
            continue
        try:
            with Image.open(p) as raw_im:
                im = raw_im.convert("RGBA")
        except (OSError, ValueError) as e:
            return {"ok": False, "err": f"failed to open '{p.name}': {e}"}
        if trim:
            bbox = im.getbbox()
            if bbox and bbox != (0, 0, im.width, im.height):
                im = im.crop(bbox)
                trimmed_count += 1
        if im.width + pad * 2 > max_size or im.height + pad * 2 > max_size:
            return {"ok": False, "err": f"sprite '{p.name}' ({im.width}x{im.height}) exceeds max_size={max_size} with pad={pad}"}
        name = p.stem if p.stem not in seen_names else p.name
        seen_names.add(name)
        imgs.append((name, im))
    if not imgs:
        return {"ok": False, "err": f"no PNG files found in {src_dir}"}

    # Shelf packer sorted tallest first
    imgs.sort(key=lambda x: (-x[1].height, -x[1].width))
    total_area = sum((im.width + pad) * (im.height + pad) for _, im in imgs)
    est_w = max(next_pow2(int(math.ceil(math.sqrt(total_area)))), max(im.width + pad * 2 for _, im in imgs))
    est_w = max(16, min(max_size, max(64, est_w)))

    while True:
        cx, cy, row_h = pad, pad, 0
        placed = []
        fits = True
        for name, im in imgs:
            if cx + im.width + pad > est_w:
                cx = pad
                cy += row_h + pad
                row_h = 0
            if cy + im.height + pad > max_size:
                fits = False
                break
            placed.append((name, im, cx, cy))
            cx += im.width + pad
            row_h = max(row_h, im.height)
        if fits:
            atlas_h = next_pow2(cy + row_h + pad)
            if atlas_h <= max_size:
                break
        if est_w >= max_size:
            return {"ok": False, "err": "sprites do not fit within max_size"}
        est_w = min(max_size, est_w * 2)

    atlas = Image.new("RGBA", (est_w, atlas_h), (0, 0, 0, 0))
    frames = {}
    for name, im, x, y in placed:
        atlas.paste(im, (x, y))
        frames[name] = {
            "x": x, "y": y, "w": im.width, "h": im.height,
            "u0": round(x / est_w, 6), "v0": round(y / atlas_h, 6),
            "u1": round((x + im.width) / est_w, 6), "v1": round((y + im.height) / atlas_h, 6),
        }
    try:
        Path(out_png).parent.mkdir(parents=True, exist_ok=True)
        Path(out_json).parent.mkdir(parents=True, exist_ok=True)
        atlas.save(out_png, "PNG")
        used_px = sum(im.width * im.height for _, im, _, _ in placed)
        fill_pct = round(100.0 * used_px / max(1, est_w * atlas_h), 2)
        manifest = {
            "ok": True,
            "atlas": str(out_png),
            "width": est_w,
            "height": atlas_h,
            "count": len(frames),
            "trimmed_count": trimmed_count,
            "fill_pct": fill_pct,
            "frames": frames,
        }
        Path(out_json).write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    except OSError as e:
        return {"ok": False, "err": f"failed to write atlas output: {e}"}
    return manifest


def main() -> int:
    ap = argparse.ArgumentParser(prog="facet-atlas")
    ap.add_argument("src_dir")
    ap.add_argument("-o", "--out", required=True, help="Output atlas PNG path")
    ap.add_argument("--manifest", default="", help="Output JSON manifest path")
    ap.add_argument("--pad", type=int, default=2)
    ap.add_argument("--tight", action="store_true", help="Zero padding (pad=0)")
    ap.add_argument("--trim", action="store_true", help="Trim transparent borders per sprite")
    ap.add_argument("--max-size", type=int, default=4096)
    a = ap.parse_args()
    mf = a.manifest or str(Path(a.out).with_suffix(".json"))
    res = pack_atlas(a.src_dir, a.out, mf, pad=0 if a.tight else a.pad, max_size=a.max_size, trim=a.trim)
    print(json.dumps(res, indent=2))
    return 0 if res["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
