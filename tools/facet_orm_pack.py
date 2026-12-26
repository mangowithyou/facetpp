#!/usr/bin/env python3
"""facet_orm_pack.py — Pack AO (R), Roughness (G), and Metallic (B) into one glTF/Godot ORM PNG.
Cuts texture sampler reads and VRAM bandwidth by ~3x while preserving crisp PBR detail.
Reports per-channel mean/stddev and flags flat roughness maps (avoid solid-color PBR textures!).
"""
import argparse
import json
import os


def load_gray(path: str | None, size: tuple[int, int], fill: float, invert: bool = False):
    import numpy as np
    from PIL import Image
    if not path:
        arr = np.full((size[1], size[0]), int(round(fill * 255.0)), dtype=np.uint8)
        return (255 - arr) if invert else arr
    if not os.path.isfile(path):
        raise FileNotFoundError(f"texture not found: {path}")
    with Image.open(path) as raw_im:
        img = raw_im.convert("L")
        if img.size != size:
            img = img.resize(size, Image.Resampling.LANCZOS)
        arr = np.asarray(img, dtype=np.uint8)
    return (255 - arr) if invert else arr


def main():
    ap = argparse.ArgumentParser(prog="facet-orm-pack")
    ap.add_argument("--ao", default=None, help="Ambient Occlusion PNG (default: white=1.0)")
    ap.add_argument("--rough", default=None, help="Roughness (or Smoothness with --invert-rough) PNG")
    ap.add_argument("--metal", default=None, help="Metallic PNG (default: 0.0)")
    ap.add_argument("--invert-rough", action="store_true", help="Convert Unity Smoothness/Glossiness -> Roughness")
    ap.add_argument("--size", type=int, default=0, help="Optional square cap (e.g. 1024)")
    ap.add_argument("-o", "--out", required=True)
    args = ap.parse_args()

    try:
        if not args.out or os.path.isdir(args.out):
            raise ValueError(f"output path must be a file path: {args.out}")
        if args.size < 0:
            raise ValueError(f"--size must be >= 0 (got {args.size})")
        try:
            import numpy as np
            from PIL import Image
        except ImportError as imp_err:
            raise RuntimeError(f"optional dependency missing: {imp_err} (install numpy and pillow)") from imp_err
        ref = next((p for p in (args.ao, args.rough, args.metal) if p), None)
        if ref and not os.path.isfile(ref):
            raise FileNotFoundError(f"texture not found: {ref}")
        if args.size > 0:
            s_cap = max(1, min(args.size, 8192))
            sz = (s_cap, s_cap)
        elif ref:
            with Image.open(ref) as rim:
                sz = rim.size
        else:
            sz = (512, 512)

        r = load_gray(args.ao, sz, 1.0)
        g = load_gray(args.rough, sz, 0.65, invert=args.invert_rough)
        b = load_gray(args.metal, sz, 0.0)
        orm = np.stack([r, g, b], axis=2)
        os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
        Image.fromarray(orm, mode="RGB").save(args.out, format="PNG")
        rough_std = round(float(g.std() / 255.0), 4)
        print(json.dumps({
            "ok": True,
            "out": args.out,
            "size": list(sz),
            "invert_rough": args.invert_rough,
            "bytes": os.path.getsize(args.out),
            "channel_means": {
                "ao": round(float(r.mean() / 255.0), 4),
                "rough": round(float(g.mean() / 255.0), 4),
                "metal": round(float(b.mean() / 255.0), 4),
            },
            "rough_std": rough_std,
            "flat_roughness_warning": bool(args.rough and rough_std < 0.005),
        }))
    except Exception as e:
        print(json.dumps({"ok": False, "err": str(e)}))
        raise SystemExit(1)


if __name__ == "__main__":
    main()
