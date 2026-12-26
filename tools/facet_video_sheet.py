#!/usr/bin/env python3
"""facet-video-sheet — 3-5 FPS Timestamped Contact-Sheet ("Spreadsheet") Generator.

Converts any video (.mp4/.webm/.mov/.mkv/.avi/.gif) OR frame directory into crisp
timestamped contact sheets at 3-5 FPS so image-only AI models can inspect animations,
gameplay clips, cutscenes, and videos accurately.

Skip this tool ONLY when the target AI model supports native video input directly.

Usage:
  facet-video-sheet preview.mp4 -o out_sheets --fps 4
  facet-video-sheet frames_dir/ -o out_sheets --fps 5 --cols 4 --rows 4 --tile-w 320
  facet-video-sheet clip.webm -o out_sheets --fps 3 --start 2.0 --duration 8.0
"""
from __future__ import annotations

import argparse
import glob
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from typing import Optional

IMG_EXTS = (".png", ".jpg", ".jpeg", ".webp", ".bmp", ".ppm")


def _fmt_ts(sec: float) -> str:
    m = int(sec // 60)
    s = sec - m * 60
    return f"{m:02d}:{s:05.2f}"


def _probe_duration(path: str) -> float | None:
    if not shutil.which("ffprobe"):
        return None
    try:
        p = subprocess.run(
            ["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1", path],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, timeout=10,
        )
        return float(p.stdout.strip()) if p.returncode == 0 and p.stdout.strip() else None
    except Exception:
        return None


def _extract_video_frames(src: str, work_dir: Path, fps: float, start: float, duration: float | None, tile_w: int) -> list[tuple[Path, float]]:
    if not shutil.which("ffmpeg"):
        raise RuntimeError("ffmpeg not found on PATH (required for video files; pass a frame directory instead).")
    cmd = ["ffmpeg", "-hide_banner", "-loglevel", "error", "-y"]
    if start > 0:
        cmd += ["-ss", str(start)]
    cmd += ["-i", src]
    if duration is not None and duration > 0:
        cmd += ["-t", str(duration)]
    vf = f"fps={fps},scale={tile_w}:-2"
    pattern = str(work_dir / "f_%05d.png")
    cmd += ["-vf", vf, pattern]
    r = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=180)
    if r.returncode != 0:
        raise RuntimeError(f"ffmpeg failed: {r.stderr.strip()[:240]}")
    files = sorted(work_dir.glob("f_*.png"))
    return [(fp, start + i / fps) for i, fp in enumerate(files)]


def _collect_dir_frames(src_dir: Path, fps: float, src_fps: float) -> list[tuple[Path, float]]:
    files = sorted(p for p in src_dir.iterdir() if p.is_file() and p.suffix.lower() in IMG_EXTS)
    if not files:
        raise RuntimeError(f"No image frames found in {src_dir}")
    step = max(1, int(round(src_fps / fps))) if src_fps > fps else 1
    out = []
    for idx in range(0, len(files), step):
        out.append((files[idx], idx / max(1e-6, src_fps)))
    return out


def _build_sheets_pil(frames: list[tuple[Path, float]], out_dir: Path, cols: int, rows: int, tile_w: int) -> list[str]:
    from PIL import Image, ImageDraw, ImageFont

    per_sheet = max(1, cols * rows)
    font = ImageFont.load_default()
    sheets: list[str] = []
    with Image.open(frames[0][0]) as raw_sample:
        sample = raw_sample.convert("RGB")
        tw = tile_w
        th = max(32, int(round(sample.height * (tw / max(1, sample.width)))))
    pad = 4
    hdr = 22
    cell_h = th + hdr
    for s_idx in range(math.ceil(len(frames) / per_sheet)):
        chunk = frames[s_idx * per_sheet : (s_idx + 1) * per_sheet]
        sw = cols * tw + (cols + 1) * pad
        sh = rows * cell_h + (rows + 1) * pad
        canvas = Image.new("RGB", (sw, sh), (12, 16, 22))
        draw = ImageDraw.Draw(canvas)
        for i, (fp, ts) in enumerate(chunk):
            r, c = divmod(i, cols)
            x = pad + c * (tw + pad)
            y = pad + r * (cell_h + pad)
            with Image.open(fp) as raw_im:
                im = raw_im.convert("RGB").resize((tw, th), Image.Resampling.LANCZOS)
            canvas.paste(im, (x, y + hdr))
            fnum = s_idx * per_sheet + i + 1
            draw.rectangle([x, y, x + tw, y + hdr - 1], fill=(22, 29, 41))
            draw.text((x + 6, y + 4), f"#{fnum:03d}  {_fmt_ts(ts)}", fill=(226, 232, 240), font=font)
        sp = out_dir / f"sheet_{s_idx + 1:03d}.png"
        canvas.save(sp, "PNG")
        sheets.append(str(sp))
    return sheets


def _build_sheets_ffmpeg(frames: list[tuple[Path, float]], out_dir: Path, cols: int, rows: int, tile_w: int) -> list[str]:
    with tempfile.TemporaryDirectory() as td:
        list_p = Path(td) / "frames.txt"
        lines = []
        for fp, _ts in frames:
            raw_fp = str(fp.resolve())
            if "\n" in raw_fp or "\r" in raw_fp:
                raise ValueError(f"Unsupported newline in frame path: {raw_fp!r}")
            esc = raw_fp.replace("'", "'\\''")
            lines.append(f"file '{esc}'\n")
        list_p.write_text("".join(lines), encoding="utf-8")
        out_pat = str(out_dir / "sheet_%03d.png")
        r = subprocess.run(
            ["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i", str(list_p), "-vf", f"scale={tile_w}:-2,tile={cols}x{rows}:padding=4:margin=4", out_pat],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=180,
        )
        if r.returncode != 0:
            raise RuntimeError(f"ffmpeg tile failed: {r.stderr.strip()[:240]}")
    return sorted(str(p) for p in out_dir.glob("sheet_*.png"))


def _find_vision_bin() -> Optional[str]:
    roots = [
        Path(__file__).resolve().parent.parent / "bin",
        Path(__file__).resolve().parent.parent / "target" / "release",
    ]
    for env_k in ("FACETPP_HOME", "GEMPP_HOME"):
        val = os.environ.get(env_k)
        if val:
            roots.append(Path(val) / "bin")
    for name in ("facet-vision", "gem-vision"):
        p = shutil.which(name)
        if p:
            return p
        for r in roots:
            cand = r / (name + (".exe" if os.name == "nt" else ""))
            if cand.exists():
                return str(cand)
    return None


def _png_to_ppm(png_path: str, ppm_path: Path) -> bool:
    try:
        from PIL import Image
        with Image.open(png_path) as raw_im:
            im = raw_im.convert("RGB")
            w, h = im.size
            with open(ppm_path, "wb") as f:
                f.write(f"P6\n{w} {h}\n255\n".encode("ascii"))
                f.write(im.tobytes())
        return True
    except Exception:
        pass
    if shutil.which("ffmpeg"):
        r = subprocess.run(
            ["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", png_path, "-f", "image2", str(ppm_path)],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=20,
        )
        return r.returncode == 0 and ppm_path.exists()
    return False


def _run_vision_on_sheets(sheets: list[str]) -> list[dict]:
    vbin = _find_vision_bin()
    if not vbin:
        return [{"ok": False, "err": "facet-vision binary not found on PATH or local build"}]
    results: list[dict] = []
    with tempfile.TemporaryDirectory() as td:
        for i, sp in enumerate(sheets):
            try:
                target = sp
                if not sp.lower().endswith(".ppm"):
                    ppm = Path(td) / f"sheet_{i:03d}.ppm"
                    if not _png_to_ppm(sp, ppm):
                        results.append({"ok": False, "sheet": sp, "err": "failed to convert sheet PNG to PPM (need Pillow or ffmpeg)"})
                        continue
                    target = str(ppm)
                r = subprocess.run([vbin, "image", target], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=30)
                if r.returncode == 0 and r.stdout.strip():
                    data = json.loads(r.stdout.strip().splitlines()[-1])
                    data["sheet"] = sp
                    results.append(data)
                else:
                    results.append({"ok": False, "sheet": sp, "err": (r.stderr or r.stdout).strip()[:200]})
            except Exception as e:
                results.append({"ok": False, "sheet": sp, "err": str(e)[:200]})
    return results


def _build_manifest(
    src: str,
    fps: float,
    duration_s: float | None,
    frame_count: int,
    sheets: list[str],
    cols: int,
    rows: int,
    mode: str,
    vision: list[dict] | None = None,
) -> dict:
    man = {
        "ok": True,
        "source": src,
        "fps": fps,
        "duration_s": round(duration_s, 3) if duration_s is not None else None,
        "frames_sampled": frame_count,
        "grid": f"{cols}x{rows}",
        "renderer": mode,
        "sheet_count": len(sheets),
        "sheets": sheets,
        "note": "Use 3-5 FPS contact sheets for image-only AI inspection; skip only if the AI supports native video input directly.",
    }
    if vision is not None:
        man["vision"] = vision
    return man


def main() -> int:
    ap = argparse.ArgumentParser(prog="facet-video-sheet", description="3-5 FPS Timestamped Video/Animation Contact-Sheet Generator")
    ap.add_argument("input", help="Video file (.mp4/.webm/.mov/...) or directory of frames")
    ap.add_argument("-o", "--out-dir", required=True, help="Output directory for sheet_*.png and manifest.json")
    ap.add_argument("--fps", type=float, default=4.0, help="Target sheet sampling FPS (recommended 3-5; default 4)")
    ap.add_argument("--allow-any-fps", action="store_true", help="Do not clamp --fps into [3, 5]")
    ap.add_argument("--src-fps", type=float, default=24.0, help="Source FPS when input is a directory of frames (default 24)")
    ap.add_argument("--cols", type=int, default=4)
    ap.add_argument("--rows", type=int, default=4)
    ap.add_argument("--tile-w", type=int, default=320)
    ap.add_argument("--start", type=float, default=0.0)
    ap.add_argument("--duration", type=float, default=None)
    ap.add_argument("--vision", action="store_true", help="Run facet-vision image stats (luma/contrast/NaN) on each generated sheet")
    args = ap.parse_args()

    if not math.isfinite(args.fps) or args.fps <= 0:
        print(json.dumps({"ok": False, "err": f"invalid --fps value: {args.fps}"}, indent=2))
        return 1
    if not math.isfinite(args.src_fps) or args.src_fps <= 0:
        print(json.dumps({"ok": False, "err": f"invalid --src-fps value: {args.src_fps}"}, indent=2))
        return 1
    if not math.isfinite(args.start) or args.start < 0:
        print(json.dumps({"ok": False, "err": f"invalid --start value: {args.start}"}, indent=2))
        return 1
    if args.duration is not None and (not math.isfinite(args.duration) or args.duration <= 0):
        print(json.dumps({"ok": False, "err": f"invalid --duration value: {args.duration}"}, indent=2))
        return 1
    fps = args.fps if args.allow_any_fps else max(3.0, min(5.0, args.fps))
    src_p = Path(args.input)
    if not src_p.exists():
        print(json.dumps({"ok": False, "err": f"input not found: {args.input}"}, indent=2))
        return 1

    cols = max(1, min(32, args.cols))
    rows = max(1, min(32, args.rows))
    tile_w = max(64, min(2048, args.tile_w))
    out_dir = Path(args.out_dir)
    try:
        out_dir.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory() as td:
            if src_p.is_dir():
                frames = _collect_dir_frames(src_p, fps, args.src_fps)
                dur = len(list(p for p in src_p.iterdir() if p.is_file() and p.suffix.lower() in IMG_EXTS)) / max(1e-6, args.src_fps)
            else:
                frames = _extract_video_frames(str(src_p), Path(td), fps, args.start, args.duration, tile_w)
                dur = args.duration if args.duration is not None else _probe_duration(str(src_p))
            if not frames:
                raise RuntimeError("No frames extracted.")
            has_pil = False
            try:
                import PIL  # noqa: F401
                has_pil = True
            except ImportError:
                pass
            if not has_pil and not shutil.which("ffmpeg"):
                raise RuntimeError("Install Pillow (pip install pillow) or ffmpeg to compose contact sheets.")
            for old in out_dir.glob("sheet_*.png"):
                old.unlink()
            if has_pil:
                sheets = _build_sheets_pil(frames, out_dir, cols, rows, tile_w)
                mode = "pillow_labeled"
            else:
                sheets = _build_sheets_ffmpeg(frames, out_dir, cols, rows, tile_w)
                mode = "ffmpeg_tile"
        vision = _run_vision_on_sheets(sheets) if args.vision else None
        man = _build_manifest(str(src_p), fps, dur, len(frames), sheets, cols, rows, mode, vision=vision)
        (out_dir / "manifest.json").write_text(json.dumps(man, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(man, indent=2))
        return 0
    except Exception as e:
        print(json.dumps({"ok": False, "err": str(e)}, indent=2))
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
