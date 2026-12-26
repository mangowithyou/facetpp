#!/usr/bin/env python3
"""facet-tex-gen — Fast Tileable PBR Image Texture Generator (Albedo + Roughness + Normal + ORM).
Eliminates flat solid-color plastic models! Creates real UV-ready PNG textures for:
  skin | fabric | leather | wood | metal | concrete
Outputs: <out_dir>/<name>_{albedo,rough,normal,orm}.png (pure numpy + PIL, zero extra deps).
"""
from __future__ import annotations

import argparse
import json
import math
import os
import re
try:
    import numpy as np
    from PIL import Image
except ImportError:
    np = None  # type: ignore[assignment]
    Image = None  # type: ignore[assignment]


def _hex_to_rgb01(hx: str) -> np.ndarray:
    h = hx.strip().lstrip("#")
    if len(h) != 6:
        return np.array([0.6, 0.55, 0.5], dtype=np.float32)
    try:
        return np.array([int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)], dtype=np.float32) / 255.0
    except ValueError:
        return np.array([0.6, 0.55, 0.5], dtype=np.float32)


def _tile_noise(size: int, freq: int, rng: np.random.Generator) -> np.ndarray:
    """Fast seamless tileable value noise via periodic bilinear upsampling."""
    f = max(2, min(size, int(freq)))
    grid = rng.random((f, f), dtype=np.float32)
    y = np.linspace(0, f, size, endpoint=False, dtype=np.float32)
    x = np.linspace(0, f, size, endpoint=False, dtype=np.float32)
    yi = np.floor(y).astype(np.int32)
    xi = np.floor(x).astype(np.int32)
    yf = y - yi
    xf = x - xi
    # smoothstep
    uy = yf * yf * (3.0 - 2.0 * yf)
    ux = xf * xf * (3.0 - 2.0 * xf)
    y0, y1 = yi % f, (yi + 1) % f
    x0, x1 = xi % f, (xi + 1) % f
    g00 = grid[np.ix_(y0, x0)]
    g10 = grid[np.ix_(y0, x1)]
    g01 = grid[np.ix_(y1, x0)]
    g11 = grid[np.ix_(y1, x1)]
    top = g00 * (1.0 - ux[None, :]) + g10 * ux[None, :]
    bot = g01 * (1.0 - ux[None, :]) + g11 * ux[None, :]
    return top * (1.0 - uy[:, None]) + bot * uy[:, None]


def _fbm(size: int, base_freq: int, octaves: int, rng: np.random.Generator) -> np.ndarray:
    acc = np.zeros((size, size), dtype=np.float32)
    amp = 0.5
    tot = 0.0
    freq = base_freq
    for _ in range(octaves):
        acc += _tile_noise(size, freq, rng) * amp
        tot += amp
        freq *= 2
        amp *= 0.5
    return np.clip(acc / max(tot, 1e-6), 0.0, 1.0)


def _height_to_normal(height: np.ndarray, strength: float = 2.0) -> np.ndarray:
    dy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5 * strength
    dx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5 * strength
    nx = -dx
    ny = dy  # OpenGL +Y normal
    nz = np.ones_like(height)
    inv = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-8)
    rgb = np.stack([(nx * inv) * 0.5 + 0.5, (ny * inv) * 0.5 + 0.5, (nz * inv) * 0.5 + 0.5], axis=-1)
    return np.clip(rgb, 0.0, 1.0)


PRESET_DEFAULTS = {
    "skin": ("#d2a182", 0.0, 1.6),
    "fabric": ("#4c5646", 0.0, 2.2),
    "leather": ("#5c3d28", 0.0, 2.4),
    "wood": ("#855a36", 0.0, 2.5),
    "metal": ("#6f767c", 0.88, 1.8),
    "concrete": ("#74756f", 0.0, 2.8),
    "brick": ("#8b4536", 0.0, 3.6),
    "cobble": ("#6d6b66", 0.0, 4.0),
    "bark": ("#4f3b2b", 0.0, 3.8),
    "grass": ("#4d6b34", 0.0, 2.4),
    "marble": ("#d9d7d1", 0.0, 0.9),
    "rust": ("#7d4327", 0.25, 3.2),
    "asphalt": ("#3a3d42", 0.0, 2.6),
    "carbon_fiber": ("#22262b", 0.35, 1.8),
    "ceramic": ("#c9d0d6", 0.0, 1.2),
    "denim": ("#334e6f", 0.0, 2.4),
}


def _seamless_score(img: np.ndarray) -> float:
    dx = float(np.mean(np.abs(img[:, 0, :] - img[:, -1, :])))
    dy = float(np.mean(np.abs(img[0, :, :] - img[-1, :, :])))
    return round((dx + dy) * 0.5, 5)


def generate_pbr_textures(
    out_dir: str,
    name: str,
    preset: str = "fabric",
    base_hex: str | None = None,
    size: int = 512,
    seed: int = 42,
    metallic_override: float | None = None,
) -> dict:
    preset = preset.lower()
    if np is None or Image is None:
        raise RuntimeError("optional dependencies missing: numpy and pillow (install numpy pillow)")
    if preset not in PRESET_DEFAULTS:
        raise ValueError(f"unknown preset '{preset}', choose from {sorted(PRESET_DEFAULTS)}")
    def_hex, def_metal, norm_str = PRESET_DEFAULTS[preset]
    size = max(16, min(int(size), 4096))
    name = re.sub(r"[^A-Za-z0-9_.-]+", "_", os.path.basename(name)).strip("._") or "tex"
    base = _hex_to_rgb01(base_hex or def_hex)
    raw_metal = float(def_metal if metallic_override is None else metallic_override)
    if not math.isfinite(raw_metal):
        raise ValueError(f"metallic value must be finite, got {metallic_override}")
    metal_val = max(0.0, min(1.0, raw_metal))
    rng = np.random.default_rng(seed)

    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / float(size)
    n_low = _fbm(size, 4, 4, rng)
    n_mid = _fbm(size, 12, 3, rng)
    n_hi = _tile_noise(size, max(32, size // 4), rng)

    if preset == "skin":
        # Subsurface warmth mottle, fine micro-pores, subtle freckles/blemishes
        pores = _tile_noise(size, max(64, size // 3), rng)
        warm = np.array([1.08, 0.90, 0.84], dtype=np.float32)
        cool = np.array([0.92, 0.97, 1.03], dtype=np.float32)
        tint = cool[None, None, :] * (1.0 - n_low[..., None]) + warm[None, None, :] * n_low[..., None]
        albedo = base[None, None, :] * tint * (0.91 + 0.14 * n_mid[..., None])
        # Subtle pores & freckles
        freckle = (n_hi > 0.988).astype(np.float32) * (0.35 + 0.3 * n_low)
        albedo = albedo * (1.0 - 0.32 * freckle[..., None]) - 0.03 * (pores[..., None] - 0.5)
        height = 0.60 * n_mid + 0.40 * pores
        rough = 0.42 + 0.24 * n_low + 0.10 * (1.0 - pores)
        ao = 0.88 + 0.12 * height
        metal = np.zeros_like(rough)

    elif preset == "fabric":
        # Woven warp/weft grain + fiber noise + soft dirt/wear mottle (great for hats, coats, uniforms!)
        freq = max(32, size // 6)
        warp = 0.5 + 0.5 * np.sin(xx * freq * 2.0 * np.pi)
        weft = 0.5 + 0.5 * np.sin(yy * freq * 2.0 * np.pi)
        checker = ((np.floor(xx * freq * 2.0) + np.floor(yy * freq * 2.0)) % 2.0)
        weave = np.where(checker > 0.5, warp * 0.7 + weft * 0.3, weft * 0.7 + warp * 0.3)
        height = 0.55 * weave + 0.30 * n_mid + 0.15 * n_hi
        dirt = (1.0 - n_low) * 0.22
        albedo = base[None, None, :] * (0.78 + 0.28 * weave[..., None] + 0.14 * n_mid[..., None] - dirt[..., None])
        rough = 0.76 + 0.20 * (1.0 - weave) + 0.06 * n_hi
        ao = 0.78 + 0.22 * weave
        metal = np.zeros_like(rough)

    elif preset == "leather":
        # Pebbled grain + crease darkening + worn edge sheen
        pebble = _fbm(size, 24, 3, rng)
        crease = np.abs(n_low - 0.5) * 2.0
        height = 0.65 * pebble + 0.35 * crease
        wear = np.clip((n_mid - 0.62) * 2.8, 0.0, 1.0)
        edge_col = np.clip(base * 1.45 + 0.06, 0.0, 1.0)
        albedo = base[None, None, :] * (0.72 + 0.36 * height[..., None])
        albedo = albedo * (1.0 - 0.35 * wear[..., None]) + edge_col[None, None, :] * (0.35 * wear[..., None])
        rough = 0.38 + 0.36 * (1.0 - height) - 0.12 * wear
        ao = 0.72 + 0.28 * height
        metal = np.zeros_like(rough)

    elif preset == "wood":
        # Flowing woodgrain rings + fine fiber streaks + plank seams
        warp_x = xx + 0.08 * (n_low - 0.5) + 0.03 * (n_mid - 0.5)
        rings = 0.5 + 0.5 * np.sin((warp_x * 16.0 + n_low * 3.0) * 2.0 * np.pi)
        fibers = _fbm(size, 8, 2, rng) * 0.5 + np.sin(xx * 64.0 * 2.0 * np.pi) * 0.08
        streak = np.clip(0.55 * rings + 0.45 * fibers, 0.0, 1.0)
        dark = base * 0.52
        light = np.clip(base * 1.24, 0.0, 1.0)
        albedo = dark[None, None, :] * (1.0 - streak[..., None]) + light[None, None, :] * streak[..., None]
        # Subtle horizontal plank seam every 25% height
        seam = (np.abs((yy * 4.0) - np.round(yy * 4.0)) < 0.012).astype(np.float32)
        albedo *= (1.0 - 0.48 * seam[..., None])
        height = streak * (1.0 - 0.7 * seam)
        rough = 0.60 + 0.30 * (1.0 - streak) + 0.10 * seam
        ao = (0.78 + 0.22 * streak) * (1.0 - 0.45 * seam)
        metal = np.zeros_like(rough)

    elif preset == "metal":
        # Directional brushed streaks + micro-scratches + patina/rust variation
        brushed = _tile_noise(size, max(8, size // 12), rng)
        brushed = np.mean(np.stack([np.roll(brushed, k, axis=1) for k in range(-6, 7)], axis=0), axis=0)
        scratches = (np.abs(n_hi - 0.5) > 0.46).astype(np.float32) * 0.35
        rust_mask = np.clip((n_low - 0.72) * 3.4, 0.0, 1.0)
        rust_col = np.array([0.36, 0.17, 0.09], dtype=np.float32)
        albedo = base[None, None, :] * (0.82 + 0.28 * brushed[..., None] + 0.22 * scratches[..., None])
        albedo = albedo * (1.0 - 0.7 * rust_mask[..., None]) + rust_col[None, None, :] * (0.7 * rust_mask[..., None])
        height = 0.5 * brushed + 0.3 * n_mid + 0.2 * scratches - 0.25 * rust_mask
        rough = 0.22 + 0.24 * (1.0 - brushed) + 0.42 * rust_mask - 0.10 * scratches
        ao = 0.80 + 0.20 * (1.0 - rust_mask)
        metal = np.clip(metal_val * (1.0 - 0.85 * rust_mask), 0.0, 1.0)

    elif preset == "brick":
        rows, cols = 8.0, 4.0
        ry = yy * rows
        row_id = np.floor(ry)
        rx = xx * cols + (row_id % 2.0) * 0.5
        fy = ry - row_id
        fx = rx - np.floor(rx)
        mortar = ((fy < 0.07) | (fy > 0.93) | (fx < 0.04) | (fx > 0.96)).astype(np.float32)
        bvar = 0.82 + 0.34 * _tile_noise(size, 8, rng)
        brick_col = base[None, None, :] * bvar[..., None] * (0.85 + 0.25 * n_mid[..., None])
        mortar_col = np.array([0.52, 0.50, 0.47], dtype=np.float32)
        albedo = brick_col * (1.0 - mortar[..., None]) + mortar_col[None, None, :] * mortar[..., None]
        height = (1.0 - mortar) * (0.65 + 0.35 * n_mid) + mortar * 0.15
        rough = 0.78 + 0.18 * mortar + 0.08 * n_hi
        ao = 0.52 + 0.48 * (1.0 - mortar)
        metal = np.zeros_like(rough)

    elif preset == "cobble":
        # Rounded irregular square/rectangular stone pavers with mossy mortar
        gx, gy = 6.0, 5.0
        ry = yy * gy + 0.06 * (n_low - 0.5)
        row_id = np.floor(ry)
        rx = xx * gx + 0.5 * (row_id % 2.0) + 0.08 * (n_mid - 0.5)
        fx = np.abs((rx % 1.0) - 0.5) * 2.0
        fy = np.abs((ry % 1.0) - 0.5) * 2.0
        # Superellipse rounded-rect paver shape (looks like real stone blocks, not circles)
        d = (fx ** 4.2 + fy ** 4.2) ** (1.0 / 4.2)
        stone = np.clip((0.90 - d) * 7.5, 0.0, 1.0)
        svar = 0.78 + 0.38 * _tile_noise(size, 6, rng)
        moss = np.clip((n_low - 0.52) * 3.0, 0.0, 1.0) * (1.0 - stone)
        moss_col = np.array([0.16, 0.28, 0.13], dtype=np.float32)
        albedo = base[None, None, :] * svar[..., None] * (0.48 + 0.62 * stone[..., None]) * (0.82 + 0.32 * n_mid[..., None])
        albedo = albedo * (1.0 - moss[..., None]) + moss_col[None, None, :] * moss[..., None]
        height = stone * (0.65 + 0.35 * n_mid)
        rough = 0.62 + 0.28 * (1.0 - stone) + 0.08 * n_hi
        ao = 0.42 + 0.58 * stone
        metal = np.zeros_like(rough)

    elif preset == "bark":
        ridge = 0.5 + 0.5 * np.sin((xx * 18.0 + n_low * 2.4 + 0.2 * np.sin(yy * 12.0)) * 2.0 * np.pi)
        furrow = np.clip(ridge ** 1.6, 0.0, 1.0)
        height = 0.62 * furrow + 0.38 * n_mid
        albedo = base[None, None, :] * (0.48 + 0.72 * furrow[..., None]) * (0.85 + 0.25 * n_hi[..., None])
        rough = 0.80 + 0.18 * (1.0 - furrow)
        ao = 0.50 + 0.50 * furrow
        metal = np.zeros_like(rough)

    elif preset == "grass":
        blades = _tile_noise(size, max(32, size // 4), rng)
        blades = np.mean(np.stack([np.roll(blades, k, axis=0) for k in range(-3, 4)], axis=0), axis=0)
        dry = np.array([0.46, 0.44, 0.20], dtype=np.float32)
        albedo = base[None, None, :] * (0.68 + 0.62 * blades[..., None])
        albedo = albedo * (1.0 - 0.28 * n_low[..., None]) + dry[None, None, :] * (0.28 * n_low[..., None])
        height = 0.55 * blades + 0.45 * n_mid
        rough = 0.68 + 0.24 * (1.0 - blades)
        ao = 0.62 + 0.38 * blades
        metal = np.zeros_like(rough)

    elif preset == "marble":
        vein = np.abs(np.sin((xx * 3.0 + yy * 2.0 + n_low * 3.2 + 0.4 * n_mid) * np.pi))
        vein_line = np.clip(1.0 - vein * 4.5, 0.0, 1.0)
        vein_col = np.array([0.42, 0.43, 0.47], dtype=np.float32)
        albedo = base[None, None, :] * (0.94 + 0.08 * n_low[..., None])
        albedo = albedo * (1.0 - 0.65 * vein_line[..., None]) + vein_col[None, None, :] * (0.65 * vein_line[..., None])
        height = 0.85 - 0.18 * vein_line + 0.10 * n_mid
        rough = 0.14 + 0.16 * vein_line + 0.06 * n_mid
        ao = 0.92 + 0.08 * (1.0 - vein_line)
        metal = np.zeros_like(rough)

    elif preset == "rust":
        flake = _fbm(size, 18, 4, rng)
        orange = np.array([0.62, 0.25, 0.09], dtype=np.float32)
        dark = np.array([0.24, 0.12, 0.07], dtype=np.float32)
        albedo = dark[None, None, :] * (1.0 - flake[..., None]) + orange[None, None, :] * flake[..., None]
        albedo = 0.55 * albedo + 0.45 * base[None, None, :] * (0.7 + 0.6 * n_mid[..., None])
        height = 0.6 * flake + 0.4 * n_hi
        rough = 0.68 + 0.28 * flake
        ao = 0.62 + 0.38 * flake
        metal = np.clip(metal_val * (1.0 - 0.7 * flake), 0.0, 1.0)

    elif preset == "asphalt":
        grit = _tile_noise(size, max(64, size // 2), rng)
        crack = np.clip(1.0 - np.abs(n_low - 0.5) * 36.0, 0.0, 1.0) * (n_mid > 0.45).astype(np.float32)
        albedo = base[None, None, :] * (0.75 + 0.45 * grit[..., None] + 0.15 * n_low[..., None]) * (1.0 - 0.6 * crack[..., None])
        height = 0.55 * grit + 0.35 * n_mid - 0.5 * crack
        rough = 0.78 + 0.18 * grit
        ao = (0.76 + 0.24 * grit) * (1.0 - 0.5 * crack)
        metal = np.zeros_like(rough)

    elif preset == "carbon_fiber":
        twill = 0.5 + 0.5 * np.sin(((xx * 32.0 + yy * 32.0) * 0.5) * 2.0 * np.pi)
        cell = ((np.floor(xx * 32.0) + np.floor(yy * 32.0)) % 2.0)
        weave = np.where(cell > 0.5, 0.5 + 0.5 * np.sin(xx * 64.0 * np.pi), 0.5 + 0.5 * np.sin(yy * 64.0 * np.pi))
        pat = 0.65 * weave + 0.35 * twill
        albedo = base[None, None, :] * (0.72 + 0.65 * pat[..., None])
        height = pat
        rough = 0.18 + 0.26 * (1.0 - pat)
        ao = 0.74 + 0.26 * pat
        metal = np.full_like(rough, metal_val)

    elif preset == "ceramic":
        gx, gy = 6.0, 6.0
        fx, fy = (xx * gx) % 1.0, (yy * gy) % 1.0
        grout = ((fx < 0.05) | (fx > 0.95) | (fy < 0.05) | (fy > 0.95)).astype(np.float32)
        grout_col = np.array([0.45, 0.47, 0.49], dtype=np.float32)
        albedo = base[None, None, :] * (0.94 + 0.08 * n_low[..., None]) * (1.0 - grout[..., None]) + grout_col[None, None, :] * grout[..., None]
        height = (1.0 - grout) * 0.9 + grout * 0.2
        rough = 0.12 + 0.72 * grout + 0.05 * n_mid
        ao = 0.68 + 0.32 * (1.0 - grout)
        metal = np.zeros_like(rough)

    elif preset == "denim":
        diag = 0.5 + 0.5 * np.sin((xx * 64.0 + yy * 64.0) * 2.0 * np.pi)
        slub = 0.5 + 0.5 * np.sin(yy * 18.0 * 2.0 * np.pi) * (n_low - 0.5)
        height = 0.55 * diag + 0.30 * n_mid + 0.15 * slub
        fade = np.clip((n_low - 0.45) * 0.5, 0.0, 0.25)
        albedo = base[None, None, :] * (0.76 + 0.34 * diag[..., None]) + fade[..., None] * 0.45
        rough = 0.80 + 0.16 * (1.0 - diag)
        ao = 0.76 + 0.24 * diag
        metal = np.zeros_like(rough)

    else:  # concrete
        # Aggregate speckle, damp mottle, fine hairline cracks
        speck = _tile_noise(size, max(48, size // 3), rng)
        crack = np.clip(1.0 - np.abs(n_mid - 0.5) * 42.0, 0.0, 1.0) * (n_low > 0.42).astype(np.float32)
        albedo = base[None, None, :] * (0.74 + 0.30 * n_low[..., None] + 0.16 * (speck[..., None] - 0.5))
        albedo *= (1.0 - 0.52 * crack[..., None])
        height = 0.45 * n_mid + 0.35 * speck - 0.45 * crack
        rough = 0.74 + 0.22 * (1.0 - n_low) + 0.08 * speck
        ao = (0.72 + 0.28 * n_low) * (1.0 - 0.55 * crack)
        metal = np.zeros_like(rough)

    albedo = np.clip(albedo, 0.0, 1.0)
    rough = np.clip(rough, 0.05, 0.99)
    ao = np.clip(ao, 0.25, 1.0)
    metal = np.clip(metal, 0.0, 1.0)
    normal = _height_to_normal(height, strength=norm_str)
    orm = np.stack([ao, rough, metal], axis=-1)

    os.makedirs(out_dir, exist_ok=True)
    paths = {
        "albedo": os.path.join(out_dir, f"{name}_albedo.png"),
        "rough": os.path.join(out_dir, f"{name}_rough.png"),
        "normal": os.path.join(out_dir, f"{name}_normal.png"),
        "orm": os.path.join(out_dir, f"{name}_orm.png"),
    }
    Image.fromarray((albedo * 255).astype(np.uint8), "RGB").save(paths["albedo"])
    Image.fromarray((rough * 255).astype(np.uint8), "L").save(paths["rough"])
    Image.fromarray((normal * 255).astype(np.uint8), "RGB").save(paths["normal"])
    Image.fromarray((orm * 255).astype(np.uint8), "RGB").save(paths["orm"])
    sheet_path = os.path.join(out_dir, f"{name}_sheet.png")
    sheet = Image.new("RGB", (size * 2, size * 2))
    sheet.paste(Image.fromarray((albedo * 255).astype(np.uint8), "RGB"), (0, 0))
    sheet.paste(Image.fromarray((normal * 255).astype(np.uint8), "RGB"), (size, 0))
    sheet.paste(Image.fromarray((np.repeat(rough[..., None], 3, axis=-1) * 255).astype(np.uint8), "RGB"), (0, size))
    sheet.paste(Image.fromarray((orm * 255).astype(np.uint8), "RGB"), (size, size))
    sheet.thumbnail((1024, 1024))
    sheet.save(sheet_path)
    paths["sheet"] = sheet_path
    return {
        "ok": True,
        "preset": preset,
        "size": size,
        "metallic": metal_val,
        "seamless_err": _seamless_score(albedo),
        "paths": paths,
    }


def main():
    ap = argparse.ArgumentParser(prog="facet-tex-gen")
    ap.add_argument("--preset", choices=sorted(PRESET_DEFAULTS))
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--batch-all", action="store_true", help="Generate all 16 presets + 4x4 gallery PNG")
    ap.add_argument("--name", default="tex")
    ap.add_argument("--color", default=None, help="Base hex color like #d2a182")
    ap.add_argument("--size", type=int, default=512)
    ap.add_argument("--seed", type=int, default=42)
    ap.add_argument("--metallic", type=float, default=None)
    ap.add_argument("-o", "--out-dir", default=".")
    a = ap.parse_args()
    if a.batch_all:
        try:
            if np is None or Image is None:
                raise RuntimeError("optional dependencies missing: numpy and pillow (install numpy pillow)")
            names = sorted(PRESET_DEFAULTS)
            rows = {}
            tile = 256
            gal = Image.new("RGB", (tile * 4, tile * 4))
            for idx, pname in enumerate(names):
                res = generate_pbr_textures(os.path.join(a.out_dir, pname), pname, pname, None, a.size, a.seed + idx)
                rows[pname] = res["seamless_err"]
                with Image.open(res["paths"]["albedo"]) as raw_im:
                    im = raw_im.resize((tile, tile), Image.Resampling.BILINEAR)
                    gal.paste(im, ((idx % 4) * tile, (idx // 4) * tile))
            gal_p = os.path.join(a.out_dir, "all_presets_gallery.png")
            gal.save(gal_p)
            print(json.dumps({"ok": True, "count": len(names), "gallery": gal_p, "seamless_err": rows}, indent=2))
            return
        except (OSError, ValueError, RuntimeError) as e:
            print(json.dumps({"ok": False, "err": str(e)}, indent=2))
            raise SystemExit(1)
    if a.list or not a.preset:
        print(json.dumps({"presets": sorted(PRESET_DEFAULTS), "count": len(PRESET_DEFAULTS)}, indent=2))
        return
    try:
        print(json.dumps(generate_pbr_textures(a.out_dir, a.name, a.preset, a.color, a.size, a.seed, a.metallic), indent=2))
    except (OSError, ValueError, RuntimeError) as e:
        print(json.dumps({"ok": False, "err": str(e)}, indent=2))
        raise SystemExit(1)


if __name__ == "__main__":
    main()
