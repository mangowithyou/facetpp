#!/usr/bin/env python3
"""facet-sfx-gen — Crisp 48 kHz 16-bit Stereo Procedural SFX Pack Generator (NumPy).
Replaces harsh 22 kHz mono sine beeps with layered transient + sub-body + biquad-filtered
noise tail + Schroeder room reverb + stereo micro-spread + peak normalization (-1 dBFS).
"""
from __future__ import annotations

import argparse
import json
import os
import wave

try:
    import numpy as np
except ImportError:
    np = None  # type: ignore[assignment]

SR = 48000


def biquad_filter(x: np.ndarray, mode: str, freq: float, q: float = 0.8) -> np.ndarray:
    """Direct Form I biquad filter (lowpass / highpass / bandpass); uses scipy.signal.lfilter if installed."""
    if len(x) == 0:
        return x.astype(np.float32)
    w0 = 2.0 * np.pi * max(20.0, min(freq, SR * 0.45)) / SR
    alpha = np.sin(w0) / (2.0 * max(0.1, q))
    cw = np.cos(w0)
    if mode == "lowpass":
        b0, b1, b2 = (1 - cw) / 2, 1 - cw, (1 - cw) / 2
    elif mode == "highpass":
        b0, b1, b2 = (1 + cw) / 2, -(1 + cw), (1 + cw) / 2
    else:  # bandpass
        b0, b1, b2 = alpha, 0.0, -alpha
    a0, a1, a2 = 1 + alpha, -2 * cw, 1 - alpha
    b0, b1, b2, a1, a2 = b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0
    try:
        from scipy.signal import lfilter
        return lfilter([b0, b1, b2], [1.0, a1, a2], x.astype(np.float64)).astype(np.float32)
    except Exception:
        pass
    y = np.zeros_like(x, dtype=np.float64)
    x1 = x2 = y1 = y2 = 0.0
    for i, x0 in enumerate(x):
        yv = b0 * x0 + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2
        y[i] = yv
        x2, x1 = x1, x0
        y2, y1 = y1, yv
    return y.astype(np.float32)


def add_room_reverb(mono: np.ndarray, mix: float = 0.22, decay: float = 0.42) -> np.ndarray:
    """Stereo Haas + multi-tap comb reverb returning shape (N, 2)."""
    n = len(mono)
    out = np.zeros((n, 2), dtype=np.float32)
    out[:, 0] = mono
    out[:, 1] = mono
    taps_l = [(0.017, 0.45), (0.031, 0.34), (0.053, 0.26), (0.089, 0.18)]
    taps_r = [(0.021, 0.45), (0.037, 0.34), (0.061, 0.26), (0.097, 0.18)]
    for ch, taps in ((0, taps_l), (1, taps_r)):
        wet = np.zeros(n, dtype=np.float32)
        for d_s, g in taps:
            d = int(d_s * SR)
            if d < n:
                wet[d:] += mono[: n - d] * (g * decay * 2.0)
        wet = biquad_filter(wet, "lowpass", 3400.0, 0.7)
        out[:, ch] = mono * (1.0 - mix * 0.5) + wet * mix
    return out


def write_wav_stereo(path: str, stereo: np.ndarray, target_db: float = -1.0) -> None:
    if stereo.size == 0:
        stereo = np.zeros((1, 2), dtype=np.float32)
    clean = np.nan_to_num(stereo, nan=0.0, posinf=0.0, neginf=0.0)
    peak = float(np.max(np.abs(clean))) or 1.0
    gain = (10.0 ** (target_db / 20.0)) / peak
    pcm = np.clip(clean * gain, -1.0, 1.0)
    pcm16 = (pcm * 32767.0).astype(np.int16)
    with wave.open(path, "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        wf.writeframes(pcm16.tobytes())


def synth_gunshot(seed: int, dur: float, f0: float, f1: float, crack_hz: float, tail_hz: float, verb: float) -> np.ndarray:
    rng = np.random.default_rng(seed)
    n = int(SR * dur)
    t = np.arange(n, dtype=np.float32) / SR
    # 1. Transient supersonic snap
    snap = biquad_filter(rng.uniform(-1, 1, n).astype(np.float32), "highpass", crack_hz, 0.8)
    snap *= np.exp(-t * 95.0) * 1.15
    # 2. Sub-bass chamber punch (swept sine with soft saturation)
    freq = f1 + (f0 - f1) * np.exp(-t * 28.0)
    phase = np.cumsum(2.0 * np.pi * freq / SR)
    body = np.sin(phase) * np.exp(-t * 14.0) * 0.95
    # 3. Powder blast & filtered low-mid tail
    blast = biquad_filter(rng.uniform(-1, 1, n).astype(np.float32), "bandpass", tail_hz, 0.65)
    blast *= np.exp(-t * 10.5) * 1.35
    # 4. Crisp metallic bolt clack
    bolt_t = np.maximum(0.0, t - 0.032)
    bolt = biquad_filter(rng.uniform(-1, 1, n).astype(np.float32), "bandpass", 2800.0, 2.2)
    bolt *= np.where(t > 0.032, np.exp(-bolt_t * 110.0) * 0.35, 0.0)
    mono = np.tanh((snap + body + blast + bolt) * 1.45)
    return add_room_reverb(mono, mix=verb, decay=0.45)


def synth_headshot(seed: int) -> np.ndarray:
    rng = np.random.default_rng(seed)
    n = int(SR * 0.22)
    t = np.arange(n, dtype=np.float32) / SR
    crunch = biquad_filter(rng.uniform(-1, 1, n).astype(np.float32), "bandpass", 1800.0, 1.1) * np.exp(-t * 28.0)
    sub = np.sin(2.0 * np.pi * (190.0 - 110.0 * t / 0.22) * t) * np.exp(-t * 22.0) * 0.65
    chime = (np.sin(2.0 * np.pi * 1760.0 * t) * 0.25 + np.sin(2.0 * np.pi * 2637.0 * t) * 0.12) * np.exp(-t * 36.0)
    return add_room_reverb(np.tanh((crunch * 1.1 + sub + chime) * 1.3), mix=0.18, decay=0.35)


def synth_zombie_groan(seed: int, dur: float = 0.85, base_f: float = 95.0) -> np.ndarray:
    rng = np.random.default_rng(seed)
    n = int(SR * dur)
    t = np.arange(n, dtype=np.float32) / SR
    u = t / max(dur, 1e-4)
    f = base_f * (1.0 + 0.18 * np.sin(u * np.pi)) * (1.0 + 0.04 * np.sin(2.0 * np.pi * 6.5 * t))
    ph = np.cumsum(2.0 * np.pi * f / SR)
    # Rich formant-like sawtooth + raspy breath noise filtered through dual vocal formants
    raw = (2.0 * ((ph / (2.0 * np.pi)) % 1.0) - 1.0) * 0.6 + rng.uniform(-1, 1, n).astype(np.float32) * 0.4
    f1 = biquad_filter(raw, "bandpass", 340.0, 2.8)
    f2 = biquad_filter(raw, "bandpass", 780.0, 3.2) * 0.65
    env = np.sin(np.pi * np.clip(u, 0.0, 1.0)) ** 0.7
    mono = np.tanh((f1 + f2) * env * 2.2)
    return add_room_reverb(mono, mix=0.32, decay=0.55)


def synth_round_horn(dur: float = 2.6) -> np.ndarray:
    n = int(SR * dur)
    t = np.arange(n, dtype=np.float32) / SR
    # Warm detuned low brass/bell chord (D2 + A2 + F3)
    freqs = [73.42, 73.95, 110.0, 174.61]
    sig = sum(np.sin(2.0 * np.pi * f * t) / (1.0 + i * 0.45) for i, f in enumerate(freqs))
    sig = biquad_filter(sig.astype(np.float32), "lowpass", 950.0, 0.9)
    env = np.minimum(1.0, t * 4.5) * np.exp(-t * 1.15)
    return add_room_reverb(np.tanh(sig * env * 1.25), mix=0.42, decay=0.75)


def synth_bunker_ambience(seed: int = 115, dur: float = 6.0) -> np.ndarray:
    rng = np.random.default_rng(seed)
    n = int(SR * dur)
    t = np.arange(n, dtype=np.float32) / SR
    l = biquad_filter(rng.uniform(-1, 1, n).astype(np.float32), "lowpass", 320.0, 0.7)
    r = biquad_filter(rng.uniform(-1, 1, n).astype(np.float32), "lowpass", 340.0, 0.7)
    wind = 0.6 + 0.4 * np.sin(2.0 * np.pi * t / max(dur, 1e-4))
    hum = 0.08 * np.sin(2.0 * np.pi * 55.0 * t) + 0.04 * np.sin(2.0 * np.pi * 82.41 * t)
    stereo = np.stack([l * wind * 0.8 + hum, r * wind * 0.8 + hum], axis=1)
    # Crossfade loop seam (last 0.25s into first 0.25s; clamped safely for short durations)
    fade = min(int(SR * 0.25), n // 2)
    if fade > 0:
        alpha = np.linspace(0.0, 1.0, fade, dtype=np.float32)[:, None]
        stereo[:fade] = stereo[:fade] * alpha + stereo[-fade:] * (1.0 - alpha)
        return stereo[:-fade]
    return stereo


def _tone(freqs: list[float], dur: float, attack: float = 0.01, decay: float = 4.0, verb: float = 0.25) -> np.ndarray:
    t = np.linspace(0.0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    env = np.minimum(1.0, t / max(1e-4, attack)) * np.exp(-t * decay)
    sig = np.zeros_like(t)
    for idx, f in enumerate(freqs):
        sig += (np.sin(2.0 * np.pi * f * t) + 0.18 * np.sin(4.0 * np.pi * f * t)) / (1.0 + idx * 0.45)
    sig *= env
    return add_room_reverb(sig, mix=verb, decay=0.38)


def _sweep(f0: float, f1: float, dur: float, square: bool = False) -> np.ndarray:
    t = np.linspace(0.0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    freqs = np.linspace(f0, f1, len(t), dtype=np.float32)
    phase = 2.0 * np.pi * np.cumsum(freqs) / SR
    wave = np.sign(np.sin(phase)) * 0.65 if square else np.sin(phase)
    env = np.minimum(1.0, t / 0.005) * np.exp(-t * (4.0 / max(dur, 0.08)))
    mono = wave.astype(np.float32) * env
    return np.stack([mono, mono], axis=-1)


def generate_pack(out_dir: str, pack: str = "zombies") -> dict:
    if np is None:
        raise RuntimeError("optional dependency missing: numpy (install numpy)")
    os.makedirs(out_dir, exist_ok=True)
    files = {}

    def emit(name: str, data: np.ndarray, db: float = -1.5):
        p = os.path.join(out_dir, f"{name}.wav")
        write_wav_stereo(p, data, target_db=db)
        files[name] = p

    packs = ["zombies", "ui", "souls", "charging", "retro"] if pack == "all" else [pack]

    if "zombies" in packs:
        for i in range(1, 4):
            emit(f"pistol_0{i}", synth_gunshot(100 + i, 0.34, 185 + i * 7, 52, 1600, 520, 0.24))
            emit(f"smg_0{i}", synth_gunshot(200 + i, 0.26, 220 + i * 9, 68, 1900, 680, 0.22))
            emit(f"zombie_groan_0{i}", synth_zombie_groan(400 + i, 0.85, 86 + i * 11), db=-3.0)
        for i in range(1, 3):
            emit(f"shotgun_0{i}", synth_gunshot(300 + i, 0.62, 130 + i * 5, 34, 1100, 340, 0.34))
        emit("headshot_crunch", synth_headshot(501), db=-2.0)
        emit("round_horn", synth_round_horn(2.6), db=-2.5)
        emit("bunker_ambience", synth_bunker_ambience(115, 6.0), db=-12.0)

    if "ui" in packs:
        emit("ui_hover", _tone([1046.5], 0.06, 0.002, 28.0, 0.08), db=-8.0)
        emit("ui_confirm", _tone([587.3, 880.0], 0.24, 0.004, 8.5, 0.22), db=-4.0)
        emit("ui_toggle", _tone([740.0, 987.8], 0.09, 0.002, 22.0, 0.10), db=-6.0)
        emit("ui_error", _sweep(210.0, 92.0, 0.22, square=False), db=-5.0)
        emit("ui_notify", _tone([523.25, 659.25, 783.99], 0.55, 0.01, 4.5, 0.35), db=-3.5)

    if "charging" in packs:
        emit("plug_in", _tone([523.25, 659.25, 1046.5], 0.65, 0.008, 4.2, 0.32), db=-3.0)
        emit("unplug", _sweep(520.0, 260.0, 0.16), db=-6.0)
        emit("charge_full", _tone([587.33, 739.99, 880.0, 1174.66], 0.95, 0.012, 3.0, 0.40), db=-3.0)
        emit("low_battery", _tone([440.0, 311.13], 0.45, 0.005, 6.0, 0.15), db=-4.0)
        emit("alarm_bell", _tone([880.0, 1318.5, 1760.0], 1.1, 0.004, 2.8, 0.45), db=-2.5)
        emit("clock_tick", _tone([1420.0], 0.025, 0.001, 90.0, 0.04), db=-12.0)

    if "souls" in packs:
        rng = np.random.default_rng(77)
        sw = biquad_filter(rng.standard_normal(int(SR * 0.42)).astype(np.float32), "bandpass", 620.0, 1.4)
        sw *= np.sin(np.linspace(0.0, np.pi, len(sw), dtype=np.float32))
        emit("sword_swing", add_room_reverb(sw, mix=0.28, decay=0.45), db=-2.5)
        emit("parry_clang", _tone([612.0, 1288.0, 2140.0], 0.65, 0.001, 6.5, 0.48), db=-1.5)
        emit("level_up", _tone([261.63, 329.63, 392.0, 523.25], 1.8, 0.08, 1.8, 0.55), db=-2.5)
        emit("bonfire_whoosh", synth_gunshot(808, 1.1, 140, 48, 820, 280, 0.52), db=-4.0)

    if "retro" in packs:
        emit("retro_jump", _sweep(260.0, 740.0, 0.18, square=True), db=-6.0)
        emit("retro_coin", _tone([987.77, 1318.51], 0.22, 0.002, 12.0, 0.05), db=-6.0)
        emit("retro_laser", _sweep(1200.0, 180.0, 0.16, square=True), db=-6.0)
        emit("retro_powerup", _sweep(320.0, 1280.0, 0.42, square=True), db=-6.0)

    return {"ok": True, "pack": pack, "sample_rate": SR, "channels": 2, "bit_depth": 16, "count": len(files), "out_dir": out_dir, "files": files}


def main():
    ap = argparse.ArgumentParser(prog="facet-sfx-gen")
    ap.add_argument("-o", "--out-dir", required=True)
    ap.add_argument("--pack", default="zombies", choices=["zombies", "ui", "souls", "charging", "retro", "all"])
    args = ap.parse_args()
    try:
        print(json.dumps(generate_pack(args.out_dir, args.pack), indent=2))
    except (OSError, RuntimeError) as e:
        print(json.dumps({"ok": False, "err": str(e)}, indent=2))
        raise SystemExit(1)


if __name__ == "__main__":
    main()
