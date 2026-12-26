#!/usr/bin/env python3
"""facet-ref — Temporary Multi-Image Reference Fetcher, Contact Sheet Builder & Analyzer
Uses official public JSON APIs (Openverse, Wikimedia Commons) or caller-supplied URLs.
No anti-bot/CAPTCHA bypassing. Downloads to /tmp/facetpp_refs/<slug>/ and provides `clean`.
Combines PIL/NumPy quantitative analysis (palette hex, aspect, bbox, bilateral symmetry,
edge density) with optional Facet++ `facet-vision` verification so AIs get crisp data + one
single contact_sheet.png to inspect natively via read_file.
"""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.parse
import urllib.request

try:
    import numpy as np
    from PIL import Image, ImageDraw, ImageFont
except ImportError:
    np = None  # type: ignore[assignment]
    Image = None  # type: ignore[assignment]
    ImageDraw = None  # type: ignore[assignment]
    ImageFont = None  # type: ignore[assignment]

REF_ROOT = os.path.join(tempfile.gettempdir(), "facetpp_refs")
UA = "facetpp-RefTool/0.3 (educational 2D/3D reference helper)"


def _find_vision_bin() -> str | None:
    for name in ("facet-vision", "gem-vision"):
        p = shutil.which(name)
        if p:
            return p
    for env_k, fallback in (("FACETPP_HOME", "~/.facet++"), ("GEMPP_HOME", "~/.gem++")):
        base = os.environ.get(env_k) or os.path.expanduser(fallback)
        for name in ("facet-vision", "facet-vision.exe", "gem-vision", "gem-vision.exe"):
            cand = os.path.join(base, "bin", name)
            if os.path.exists(cand):
                return cand
    return None


GEM_VISION = _find_vision_bin()


def slugify(s: str) -> str:
    return re.sub(r"[^a-z0-9]+", "_", s.lower()).strip("_")[:48] or "ref"


def http_get_json(url: str, timeout: int = 12):
    req = urllib.request.Request(url, headers={"User-Agent": UA, "Accept": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read().decode("utf-8", errors="replace"))


def http_download_image(url: str, dest: str, timeout: int = 12) -> bool:
    if not url.lower().startswith(("http://", "https://")):
        return False
    try:
        req = urllib.request.Request(url, headers={"User-Agent": UA})
        with urllib.request.urlopen(req, timeout=timeout) as r:
            data = r.read(8 * 1024 * 1024)
        with Image.open(io.BytesIO(data)) as raw_im:
            img = raw_im.convert("RGB")
            img.thumbnail((640, 640), Image.Resampling.LANCZOS)
            img.save(dest, format="PNG")
        return True
    except Exception:
        return False


def discover_openverse(query: str, limit: int) -> list[dict]:
    q = urllib.parse.urlencode({"q": query, "page_size": max(limit * 2, 10)})
    data = http_get_json(f"https://api.openverse.org/v1/images/?{q}")
    out = []
    for item in data.get("results", []):
        u = item.get("thumbnail") or item.get("url")
        if u and u.startswith(("http://", "https://")):
            out.append({"url": u, "title": item.get("title", "")[:60], "source": "openverse"})
    return out


def discover_wikimedia(query: str, limit: int) -> list[dict]:
    params = {
        "action": "query",
        "format": "json",
        "generator": "search",
        "gsrnamespace": "6",
        "gsrsearch": query,
        "gsrlimit": str(max(limit * 2, 10)),
        "prop": "imageinfo",
        "iiprop": "url|mime|size",
        "iiurlwidth": "640",
    }
    url = "https://commons.wikimedia.org/w/api.php?" + urllib.parse.urlencode(params)
    data = http_get_json(url)
    out = []
    for page in (data.get("query", {}).get("pages", {}) or {}).values():
        infos = page.get("imageinfo") or []
        if not infos:
            continue
        info = infos[0]
        mime = info.get("mime", "")
        if mime not in ("image/jpeg", "image/png", "image/webp"):
            continue
        u = info.get("thumburl") or info.get("url")
        if u:
            out.append({"url": u, "title": page.get("title", "")[:60], "source": "wikimedia"})
    return out


def analyze_single_image(path: str) -> dict:
    with Image.open(path) as raw_im:
        img = raw_im.convert("RGB")
    w, h = img.size
    arr = np.asarray(img, dtype=np.float32) / 255.0

    # Background estimate from 4 corners
    corners = np.vstack([
        arr[0:4, 0:4].reshape(-1, 3),
        arr[0:4, -4:].reshape(-1, 3),
        arr[-4:, 0:4].reshape(-1, 3),
        arr[-4:, -4:].reshape(-1, 3),
    ])
    bg = np.median(corners, axis=0)
    dist = np.linalg.norm(arr - bg[None, None, :], axis=2)
    fg_mask = dist > 0.14
    fg_cov = float(fg_mask.mean())
    if fg_cov > 0.01:
        ys, xs = np.where(fg_mask)
        bbox = [int(xs.min()), int(ys.min()), int(xs.max()), int(ys.max())]
        bw, bh = max(1, bbox[2] - bbox[0] + 1), max(1, bbox[3] - bbox[1] + 1)
        subj_aspect = round(bw / bh, 3)
    else:
        bbox = [0, 0, w - 1, h - 1]
        subj_aspect = round(w / max(1, h), 3)

    # Bilateral left-right symmetry score on luminance (1.0 = perfectly symmetric)
    luma = 0.2126 * arr[:, :, 0] + 0.7152 * arr[:, :, 1] + 0.0722 * arr[:, :, 2]
    flipped = np.fliplr(luma)
    sym_mse = float(np.mean((luma - flipped) ** 2))
    symmetry = round(max(0.0, 1.0 - np.sqrt(sym_mse) * 2.0), 3)

    # Edge density (simple Sobel-style gradient; guard tiny <3x3 images)
    if h >= 3 and w >= 3:
        gx = np.abs(luma[:, 2:] - luma[:, :-2])[1:-1, :]
        gy = np.abs(luma[2:, :] - luma[:-2, :])[:, 1:-1]
        edge_density = round(float((np.sqrt(gx * gx + gy * gy) > 0.12).mean()), 4)
    else:
        edge_density = 0.0

    # Quantized top-6 dominant hex palette via PIL median cut on small thumbnail
    small = img.resize((96, 96), Image.Resampling.BILINEAR)
    pal_img = small.quantize(colors=6, method=Image.Quantize.MEDIANCUT)
    raw_pal = (pal_img.getpalette() or [])[:18]
    counts = pal_img.getcolors() or []
    counts.sort(reverse=True)
    total_px = sum(c for c, _ in counts) or 1
    palette = []
    for cnt, idx in counts[:6]:
        if idx * 3 + 2 >= len(raw_pal):
            continue
        r, g, b = raw_pal[idx * 3 : idx * 3 + 3]
        palette.append({"hex": f"#{r:02x}{g:02x}{b:02x}", "pct": round(100.0 * cnt / total_px, 1)})

    # Optional cross-check via Facet++ `facet-vision`
    gem_vision_stats = None
    if GEM_VISION and os.path.exists(GEM_VISION):
        fd, ppm_tmp = tempfile.mkstemp(prefix="facet_ref_", suffix=".ppm")
        os.close(fd)
        try:
            img.resize((min(w, 240), min(h, 240))).save(ppm_tmp, format="PPM")
            out = subprocess.check_output([GEM_VISION, "image", ppm_tmp], text=True, stderr=subprocess.DEVNULL, timeout=20)
            gem_vision_stats = json.loads(out.strip())
        except Exception:
            pass
        finally:
            try:
                if os.path.exists(ppm_tmp):
                    os.remove(ppm_tmp)
            except OSError:
                pass

    return {
        "file": os.path.basename(path),
        "size": [w, h],
        "fg_coverage": round(fg_cov, 3),
        "fg_bbox": bbox,
        "subject_aspect_wh": subj_aspect,
        "symmetry": symmetry,
        "luma_mean": round(float(luma.mean()), 3),
        "edge_density": edge_density,
        "palette": palette,
        "gem_vision_exposure": gem_vision_stats.get("exposure_flag") if gem_vision_stats else None,
        "gem_vision_nan_pixels": gem_vision_stats.get("nan_pixels") if gem_vision_stats else None,
    }


def build_contact_sheet(paths: list[str], out_path: str, cols: int = 3, tile: int = 280) -> None:
    if not paths:
        return
    cols = max(1, int(cols))
    tile = max(32, int(tile))
    rows = (len(paths) + cols - 1) // cols
    sheet = Image.new("RGB", (cols * tile + (cols + 1) * 8, rows * (tile + 24) + (rows + 1) * 8), (16, 22, 34))
    draw = ImageDraw.Draw(sheet)
    font = ImageFont.load_default()
    for i, p in enumerate(paths):
        with Image.open(p) as raw_im:
            img = raw_im.convert("RGB")
        img.thumbnail((tile, tile), Image.Resampling.LANCZOS)
        r, c = divmod(i, cols)
        x0 = 8 + c * (tile + 8)
        y0 = 8 + r * (tile + 32)
        draw.rectangle([x0 - 1, y0 - 1, x0 + tile, y0 + tile + 22], fill=(24, 34, 52), outline=(56, 86, 130))
        ox = x0 + (tile - img.width) // 2
        oy = y0 + (tile - img.height) // 2
        sheet.paste(img, (ox, oy))
        draw.text((x0 + 6, y0 + tile + 4), f"#{i+1} {os.path.basename(p)}", fill=(186, 230, 253), font=font)
    sheet.save(out_path, format="PNG")


def cmd_fetch(args):
    if np is None or Image is None:
        print(json.dumps({"ok": False, "err": "optional dependencies missing: numpy and pillow (install numpy pillow)"}))
        sys.exit(1)
    slug = slugify(args.slug or args.query)
    out_dir = os.path.join(REF_ROOT, slug)
    try:
        os.makedirs(out_dir, exist_ok=True)
    except OSError as e:
        print(json.dumps({"ok": False, "err": str(e)}))
        sys.exit(1)
    candidates = []
    if args.urls:
        for u in args.urls:
            candidates.append({"url": u, "title": "", "source": "explicit"})
    else:
        queries = [args.query]
        words = [w for w in args.query.split() if len(w) > 2]
        if len(words) > 2:
            queries.append(" ".join(words[:2]))
        if len(words) >= 1 and words[0] != args.query:
            queries.append(words[0])
        for q_try in queries:
            for name, fn in (("openverse", discover_openverse), ("wikimedia", discover_wikimedia)):
                try:
                    got = fn(q_try, args.count)
                    candidates.extend(got)
                except Exception as e:
                    print(json.dumps({"warn": f"{name} fetch failed: {e}"}), file=sys.stderr)
            if len(candidates) >= args.count * 2:
                break

    seen = set()
    saved = []
    for cand in candidates:
        u = cand["url"]
        h = hashlib.sha1(u.encode()).hexdigest()[:8]
        if h in seen:
            continue
        seen.add(h)
        dest = os.path.join(out_dir, f"ref_{len(saved)+1:02d}_{h}.png")
        if http_download_image(u, dest):
            saved.append(dest)
            if len(saved) >= max(1, min(20, args.count)):
                break

    if not saved:
        print(json.dumps({"ok": False, "err": "no reference images downloaded", "dir": out_dir}))
        sys.exit(1)

    sheet = os.path.join(out_dir, "contact_sheet.png")
    build_contact_sheet(saved, sheet, cols=min(3, max(1, len(saved))))
    analyses = [analyze_single_image(p) for p in saved]
    avg_sym = round(sum(a["symmetry"] for a in analyses) / len(analyses), 3)
    avg_asp = round(sum(a["subject_aspect_wh"] for a in analyses) / len(analyses), 3)
    avg_edge = round(sum(a["edge_density"] for a in analyses) / len(analyses), 4)

    manifest = {
        "ok": True,
        "query": args.query,
        "slug": slug,
        "dir": out_dir,
        "count": len(saved),
        "contact_sheet": sheet,
        "consensus": {
            "avg_symmetry": avg_sym,
            "avg_subject_aspect_wh": avg_asp,
            "avg_edge_density": avg_edge,
            "recommended_inspector": (
                "both: facet-vision for palette/bbox/symmetry/exposure + read_file(contact_sheet.png) for likeness"
            ),
        },
        "refs": analyses,
        "cleanup_cmd": f"facet-ref clean {slug}",
    }
    manifest_p = os.path.join(out_dir, "manifest.json")
    with open(manifest_p, "w", encoding="utf-8") as mf:
        mf.write(json.dumps(manifest, indent=2))
    print(json.dumps(manifest, indent=2))


def cmd_analyze(args):
    if not os.path.exists(args.path):
        print(json.dumps({"ok": False, "err": f"path not found: {args.path}"}))
        sys.exit(1)
    paths = []
    if os.path.isdir(args.path):
        try:
            entries = sorted(os.listdir(args.path))
        except OSError as e:
            print(json.dumps({"ok": False, "err": str(e)}))
            sys.exit(1)
        for fn in entries:
            if fn.lower().endswith((".png", ".jpg", ".jpeg", ".webp", ".ppm")) and fn != "contact_sheet.png":
                paths.append(os.path.join(args.path, fn))
    else:
        paths = [args.path]
    if not paths:
        print(json.dumps({"ok": False, "err": "no images found"}))
        sys.exit(1)
    out_dir = os.path.dirname(os.path.abspath(paths[0]))
    if np is None or Image is None:
        print(json.dumps({"ok": False, "err": "optional dependencies missing: numpy and pillow (install numpy pillow)"}))
        sys.exit(1)
    sheet = os.path.join(out_dir, "contact_sheet.png") if len(paths) > 1 else ""
    try:
        if sheet:
            build_contact_sheet(paths, sheet, cols=min(3, len(paths)))
        analyses = [analyze_single_image(p) for p in paths]
    except Exception as e:
        print(json.dumps({"ok": False, "err": str(e)}))
        sys.exit(1)
    print(json.dumps({
        "ok": True,
        "count": len(analyses),
        "contact_sheet": sheet or None,
        "refs": analyses,
    }, indent=2))


def cmd_clean(args):
    if args.slug:
        target = os.path.join(REF_ROOT, slugify(args.slug))
    else:
        target = REF_ROOT
    if os.path.exists(target):
        try:
            shutil.rmtree(target)
        except OSError as e:
            print(json.dumps({"ok": False, "err": str(e)}))
            sys.exit(1)
        print(json.dumps({"ok": True, "removed": target}))
    else:
        print(json.dumps({"ok": True, "removed": None, "note": "already clean"}))


def main():
    ap = argparse.ArgumentParser(prog="facet-ref")
    sub = ap.add_subparsers(dest="cmd", required=True)

    pf = sub.add_parser("fetch", help="Download temp refs into /tmp/facetpp_refs/<slug>, build contact sheet, analyze")
    pf.add_argument("query")
    pf.add_argument("--count", type=int, default=6)
    # clamped at runtime inside cmd_fetch
    pf.add_argument("--slug", default="")
    pf.add_argument("--urls", nargs="*", default=[])
    pf.set_defaults(func=cmd_fetch)

    pa = sub.add_parser("analyze", help="Analyze local image or folder of temp refs")
    pa.add_argument("path")
    pa.set_defaults(func=cmd_analyze)

    pc = sub.add_parser("clean", help="Delete temporary reference images")
    pc.add_argument("slug", nargs="?", default="")
    pc.set_defaults(func=cmd_clean)

    args = ap.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
