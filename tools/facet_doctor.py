#!/usr/bin/env python3
"""facet-doctor — Cross-Platform Health Audit for the Facet++ Language & Skill Toolchain."""
from __future__ import annotations

import argparse
import json
import os
import platform
import shutil
import subprocess
import sys
from pathlib import Path

HOME = Path.home()
GEM_HOME = Path(os.environ.get("FACETPP_HOME", os.environ.get("GEMPP_HOME", str(HOME / ".facet++"))))
GEM_BIN = GEM_HOME / "bin"
EXT = ".exe" if os.name == "nt" else ""
SHIM_EXT = ".cmd" if os.name == "nt" else ""

CORE_RUST_BINS = ["facetc", "facet-vision", "facet-lift", "facet-ipc", "facet-mcp"]
CLI_TOOLS = [
    "facet-ref", "facet-perf-audit", "facet-game-opt", "facet-xml", "facet-android",
    "facet-tex-gen", "facet-sfx-gen", "facet-orm-pack", "facet-3dfind-prep",
    "facet-clock-tune", "facet-shader", "facet-atlas", "facet-unreal", "facet-video-sheet", "facet-doctor",
]

HOST_TOOLS = [
    "cargo", "rustc", "cc", "clang", "gcc", "git", "python3", "python",
    "blender", "godot", "ffmpeg", "inkscape", "node", "adb",
]

SKILL_CHECK_PATHS = {
    "antigravity": HOME / ".gemini" / "config" / "skills" / "facetpp" / "SKILL.md",
    "claude-code": HOME / ".claude" / "skills" / "facetpp" / "SKILL.md",
    "codex": HOME / ".codex" / "skills" / "facetpp" / "SKILL.md",
    "gemini-cli": HOME / ".gemini" / "GEMINI.md",
    "opencode": HOME / ".config" / "opencode" / "AGENTS.md",
    "continue": HOME / ".continue" / "rules" / "facetpp.md",
    "goose": HOME / ".config" / "goose" / "facetpp_skill.md",
}


def _ver(cmd: list[str]) -> str:
    try:
        p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=4)
        return (p.stdout.strip().splitlines() or ["ok"])[0][:80]
    except Exception:
        return "missing"


def _bin_path(name: str, is_rust: bool) -> Path:
    return GEM_BIN / (name + (EXT if is_rust else SHIM_EXT))


def main() -> int:
    ap = argparse.ArgumentParser(prog="facet-doctor")
    ap.add_argument("--deep", action="store_true", help="Run live smoke checks against core Facet++ binaries")
    args = ap.parse_args()

    bins = {}
    missing_bins = []
    for b in CORE_RUST_BINS:
        p = _bin_path(b, True)
        ok = p.exists() and (os.name == "nt" or os.access(p, os.X_OK))
        bins[b] = ok
        if not ok:
            missing_bins.append(b)
    for b in CLI_TOOLS:
        p = _bin_path(b, False)
        ok = p.exists() and (os.name == "nt" or os.access(p, os.X_OK))
        bins[b] = ok
        if not ok:
            missing_bins.append(b)

    host = {t: {"installed": shutil.which(t) is not None, "path": shutil.which(t) or ""} for t in HOST_TOOLS}
    py_mods = {}
    for m in ("numpy", "PIL"):
        try:
            __import__(m)
            py_mods[m] = True
        except Exception:
            py_mods[m] = False

    installed_skills = {k: p.exists() for k, p in SKILL_CHECK_PATHS.items()}
    norm_bin = os.path.normpath(str(GEM_BIN)).lower()
    in_path = any(os.path.normpath(os.path.expanduser(x)).lower() == norm_bin for x in os.environ.get("PATH", "").split(os.pathsep) if x)

    deep_checks = {}
    if args.deep:
        facetc = _bin_path("facetc", True)
        gvis = _bin_path("facet-vision", True)
        gipc = _bin_path("facet-ipc", True)
        checks = {
            "facetc_doc": [str(facetc), "doc", "--json"],
            "facet_vision_selftest": [str(gvis), "selftest"],
            "facet_ipc_loopback": [str(gipc), "tcp-loopback", "--frames", "2"],
            "facet_unreal_cvars": [str(_bin_path("facet-unreal", False)), "cvars", "--ue", "5"],
            "facet_shader_list": [str(_bin_path("facet-shader", False)), "list"],
            "facet_video_sheet_help": [str(_bin_path("facet-video-sheet", False)), "--help"],
            "facet_game_opt_sysinfo": [str(_bin_path("facet-game-opt", False)), "sysinfo"],
            "facet_clock_tune_profiles": [str(_bin_path("facet-clock-tune", False)), "profiles"],
        }
        for name, cmd in checks.items():
            try:
                p = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=8)
                deep_checks[name] = (p.returncode == 0)
            except Exception:
                deep_checks[name] = False
        try:
            mp = subprocess.run(
                [str(_bin_path("facet-mcp", True))],
                input='{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}\n',
                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, timeout=8,
            )
            deep_checks["facet_mcp_tools"] = (mp.returncode == 0 and '"facet_compile"' in mp.stdout)
        except Exception:
            deep_checks["facet_mcp_tools"] = False

    tips = []
    if not in_path:
        if os.name == "nt":
            tips.append(f'Add "{GEM_BIN}" to your Windows User PATH.')
        else:
            tips.append(f'Add `export PATH="{GEM_BIN}:$PATH"` to your shell profile.')
    if missing_bins:
        tips.append("Run `python3 setup.py` (or `install.sh` / `install.ps1`) to build/install missing binaries.")

    report = {
        "ok": len(missing_bins) == 0 and all(deep_checks.values()),
        "platform": platform.system(),
        "release": platform.release(),
        "arch": platform.machine(),
        "python": sys.version.split()[0],
        "gem_home": str(GEM_HOME),
        "gem_bin_dir": str(GEM_BIN),
        "in_path": in_path,
        "gem_bins_ok": sum(bins.values()),
        "gem_bins_total": len(bins),
        "missing_bins": missing_bins,
        "optional_python_modules": py_mods,
        "host_tools": host,
        "ai_skills_detected": installed_skills,
        "versions": {
            "rustc": _ver(["rustc", "--version"]) if host["rustc"]["installed"] else "missing",
            "cargo": _ver(["cargo", "--version"]) if host["cargo"]["installed"] else "missing",
            "blender": _ver(["blender", "--version"]) if host["blender"]["installed"] else "missing",
            "godot": _ver(["godot", "--version"]) if host["godot"]["installed"] else "missing",
            "ffmpeg": _ver(["ffmpeg", "-version"]) if host["ffmpeg"]["installed"] else "missing",
        },
        "deep_checks": deep_checks if args.deep else None,
        "tips": tips,
    }
    print(json.dumps(report, indent=2))
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
