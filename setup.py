#!/usr/bin/env python3
"""Facet++ Universal Cross-Platform Installer & AI App Auto-Detector.

Zero third-party Python dependencies. Works on Linux, macOS, Windows, OpenBSD,
FreeBSD, NetBSD, DragonFlyBSD, Solaris/illumos, WSL, and Android/Termux.

Usage:
  python3 setup.py                       # Interactive auto-detect + install
  python3 setup.py --detect              # Show OS, hardware, and detected AI apps
  python3 setup.py --list-apps           # List all supported AI coding apps & LLMs
  python3 setup.py --yes --all-detected  # Non-interactive install for detected apps
  python3 setup.py --apps antigravity,claude-code,codex
  python3 setup.py --manual-app "MyAgent:~/.myagent/rules.md"
  python3 setup.py --dry-run             # Preview every action without writing
  python3 setup.py --uninstall           # Remove ~/.facet++ installation
"""
from __future__ import annotations

import argparse
import ctypes
import hashlib
import json
import os
import platform
import re
import shlex
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
import zipfile
from pathlib import Path
from typing import Any

REPO_URL = "https://github.com/mangowithyou/facetpp.git"
RELEASE_BASE = "https://github.com/mangowithyou/facetpp/releases/latest/download"
VERSION = "0.1.0"
ROOT = Path(__file__).resolve().parent
HOME = Path.home()
GEM_HOME = Path(os.environ.get("FACETPP_HOME", os.environ.get("GEMPP_HOME", str(HOME / ".facet++"))))
GEM_BIN = GEM_HOME / "bin"
GEM_TOOLS = GEM_HOME / "tools"
CUSTOM_APPS_FILE = GEM_HOME / "custom_apps.json"
MARKER_START = "<!-- FACETPP:START -->"
MARKER_END = "<!-- FACETPP:END -->"

RUST_BINS = ["facetc", "facet-vision", "facet-lift", "facet-ipc", "facet-mcp"]
LEGACY_RUST_ALIASES = {"gemc": "facetc", "gem-vision": "facet-vision", "gem-lift": "facet-lift", "gem-ipc": "facet-ipc", "gem-mcp": "facet-mcp"}
PY_TOOLS = {
    "facet_ref.py": "facet-ref",
    "facet_perf_audit.py": "facet-perf-audit",
    "facet_game_opt.py": "facet-game-opt",
    "facet_xml.py": "facet-xml",
    "facet_android.py": "facet-android",
    "facet_tex_gen.py": "facet-tex-gen",
    "facet_sfx_gen.py": "facet-sfx-gen",
    "facet_orm_pack.py": "facet-orm-pack",
    "facet_3dfind_prep.py": "facet-3dfind-prep",
    "facet_clock_tune.py": "facet-clock-tune",
    "facet_shader_gen.py": "facet-shader",
    "facet_atlas.py": "facet-atlas",
    "facet_unreal.py": "facet-unreal",
    "facet_video_sheet.py": "facet-video-sheet",
    "facet_doctor.py": "facet-doctor",
}
EXTRA_SCRIPTS = ["facet_blender_hero_kit.py", "facet_rig_kit.py"]


# ---------------------------------------------------------------------------
# OS, Hardware & Workspace Detection
# ---------------------------------------------------------------------------

def _run_text(cmd: list[str], timeout: int = 4) -> str:
    try:
        p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, timeout=timeout)
        return p.stdout.strip() if p.returncode == 0 else ""
    except Exception:
        return ""


def detect_os_id() -> str:
    sys_name = platform.system().lower()
    if sys_name == "windows":
        return "windows"
    if sys_name == "darwin":
        return "macos"
    if sys_name == "openbsd":
        return "openbsd"
    if sys_name == "freebsd":
        return "freebsd"
    if sys_name == "netbsd":
        return "netbsd"
    if sys_name == "dragonfly":
        return "dragonfly"
    if sys_name == "sunos":
        return "sunos"
    if sys_name == "linux":
        if os.environ.get("TERMUX_VERSION") or "/com.termux/" in os.environ.get("PREFIX", ""):
            return "termux"
        try:
            ver = Path("/proc/version").read_text(encoding="utf-8", errors="ignore").lower()
            if "microsoft" in ver or "wsl" in ver:
                return "wsl"
        except OSError:
            pass
        return "linux"
    return sys_name or "unknown"


def detect_cpu_model(os_id: str) -> str:
    if os_id in ("linux", "wsl", "termux"):
        try:
            for ln in Path("/proc/cpuinfo").read_text(encoding="utf-8", errors="ignore").splitlines():
                if ln.lower().startswith("model name") or ln.lower().startswith("hardware"):
                    return ln.split(":", 1)[1].strip()
        except OSError:
            pass
    elif os_id == "macos":
        m = _run_text(["sysctl", "-n", "machdep.cpu.brand_string"]) or _run_text(["sysctl", "-n", "hw.model"])
        if m:
            return m
    elif os_id in ("openbsd", "freebsd", "netbsd", "dragonfly"):
        m = _run_text(["sysctl", "-n", "hw.model"])
        if m:
            return m
    elif os_id == "windows":
        return os.environ.get("PROCESSOR_IDENTIFIER") or platform.processor() or "x86/ARM CPU"
    return platform.processor() or platform.machine() or "unknown"


def detect_ram_gb(os_id: str) -> float | None:
    try:
        if os_id in ("linux", "wsl", "termux"):
            for ln in Path("/proc/meminfo").read_text(encoding="utf-8", errors="ignore").splitlines():
                if ln.startswith("MemTotal:"):
                    kb = int(ln.split()[1])
                    return round(kb / (1024 * 1024), 1)
        elif os_id in ("macos", "freebsd", "netbsd", "dragonfly", "openbsd"):
            key = "hw.memsize" if os_id == "macos" else "hw.physmem"
            out = _run_text(["sysctl", "-n", key])
            if out.isdigit():
                return round(int(out) / (1024 ** 3), 1)
        elif os_id == "windows":
            class MEMORYSTATUSEX(ctypes.Structure):
                _fields_ = [
                    ("dwLength", ctypes.c_ulong),
                    ("dwMemoryLoad", ctypes.c_ulong),
                    ("ullTotalPhys", ctypes.c_ulonglong),
                    ("ullAvailPhys", ctypes.c_ulonglong),
                    ("ullTotalPageFile", ctypes.c_ulonglong),
                    ("ullAvailPageFile", ctypes.c_ulonglong),
                    ("ullTotalVirtual", ctypes.c_ulonglong),
                    ("ullAvailVirtual", ctypes.c_ulonglong),
                    ("ullAvailExtendedVirtual", ctypes.c_ulonglong),
                ]
            st = MEMORYSTATUSEX()
            st.dwLength = ctypes.sizeof(MEMORYSTATUSEX)
            if ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(st)):
                return round(st.ullTotalPhys / (1024 ** 3), 1)
    except Exception:
        pass
    return None


def detect_gpu(os_id: str) -> str:
    if os_id in ("linux", "wsl") and shutil.which("lspci"):
        out = _run_text(["lspci"])
        for ln in out.splitlines():
            if any(k in ln for k in ("VGA compatible controller", "3D controller", "Display controller")):
                return ln.split(":", 2)[-1].strip()[:90]
    elif os_id == "macos" and shutil.which("system_profiler"):
        out = _run_text(["system_profiler", "SPDisplaysDataType"], timeout=8)
        for ln in out.splitlines():
            if "Chipset Model:" in ln:
                return ln.split(":", 1)[1].strip()[:90]
    elif os_id in ("freebsd", "dragonfly") and shutil.which("pciconf"):
        out = _run_text(["pciconf", "-lv"])
        if "vgapci" in out:
            return "PCI VGA device detected (pciconf)"
    elif os_id == "windows" and shutil.which("powershell"):
        out = _run_text(["powershell", "-NoProfile", "-Command", "(Get-CimInstance Win32_VideoController | Select-Object -First 1 -ExpandProperty Name)"], timeout=6)
        if out:
            return out.splitlines()[0].strip()[:90]
    return "unknown / headless"


def detect_system(workspace: Path) -> dict[str, Any]:
    os_id = detect_os_id()
    tools = {
        t: shutil.which(t) is not None
        for t in ("cargo", "rustc", "cc", "clang", "gcc", "cl", "git", "python3", "python", "blender", "godot", "ffmpeg", "inkscape", "node", "adb")
    }
    return {
        "os_id": os_id,
        "system": platform.system(),
        "release": platform.release(),
        "arch": platform.machine(),
        "cpu_model": detect_cpu_model(os_id),
        "cpu_cores": os.cpu_count() or 1,
        "ram_gb": detect_ram_gb(os_id),
        "gpu": detect_gpu(os_id),
        "python": sys.version.split()[0],
        "workspace": str(workspace),
        "gem_home": str(GEM_HOME),
        "tools": tools,
    }


def dep_hint(os_id: str, pkg_kind: str) -> str:
    hints = {
        "rust": {
            "openbsd": "pkg_add rust",
            "freebsd": "pkg install rust",
            "netbsd": "pkgin install rust",
            "termux": "pkg install rust",
            "windows": "winget install Rustlang.Rustup  (or https://rustup.rs)",
            "macos": "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh",
        },
        "cc": {
            "openbsd": "Base system includes clang/cc",
            "freebsd": "pkg install llvm  (or base cc)",
            "netbsd": "pkgin install gcc",
            "termux": "pkg install clang",
            "macos": "xcode-select --install",
            "windows": "winget install Microsoft.VisualStudio.2022.BuildTools  (optional for C11 emit)",
        },
    }
    default_rust = "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
    default_cc = "Install gcc or clang via your distro package manager (apt/dnf/pacman/apk/zypper)."
    return hints.get(pkg_kind, {}).get(os_id, default_rust if pkg_kind == "rust" else default_cc)


def ensure_rust_toolchain(sysinfo: dict[str, Any], yes: bool, no_deps: bool, dry_run: bool) -> bool:
    if sysinfo["tools"]["cargo"] and sysinfo["tools"]["rustc"]:
        return True
    os_id = sysinfo["os_id"]
    print("\n[!] Rust toolchain (cargo/rustc) not found.")
    print(f"    Recommended: {dep_hint(os_id, 'rust')}")
    if no_deps or dry_run:
        return False
    if os_id in ("openbsd", "netbsd", "freebsd", "termux", "sunos"):
        print("    Please install Rust using your system package manager above, then re-run setup.py.")
        return False
    if not yes:
        ans = input("    Install Rust via official rustup installer now? [y/N]: ").strip().lower()
        if ans not in ("y", "yes"):
            return False
    if os_id == "windows":
        if shutil.which("winget"):
            rc = subprocess.call(["winget", "install", "-e", "--id", "Rustlang.Rustup"])
            return rc == 0
        print("    Please install rustup from https://rustup.rs and re-run install.ps1.")
        return False
    if not shutil.which("curl"):
        print("    `curl` not found; please install Rust manually from https://rustup.rs.")
        return False
    rc = subprocess.call(["sh", "-c", "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y"])
    cargo_bin = HOME / ".cargo" / "bin"
    if cargo_bin.exists():
        os.environ["PATH"] = str(cargo_bin) + os.pathsep + os.environ.get("PATH", "")
    return rc == 0 and shutil.which("cargo") is not None


# ---------------------------------------------------------------------------
# Build & Install Core Language
# ---------------------------------------------------------------------------

def _backup_once(path: Path, dry_run: bool) -> None:
    if not path.exists() or dry_run:
        return
    bak = path.with_name(path.name + ".facetpp.bak")
    if not bak.exists():
        shutil.copy2(path, bak)


def _install_file_atomic(src: Path, dst: Path, executable: bool = False) -> None:
    """Copy src -> temp file -> os.replace(tmp, dst) to avoid ETXTBSY during live upgrades."""
    dst.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=".facet_tmp_", dir=str(dst.parent))
    os.close(fd)
    tmp_p = Path(tmp_name)
    try:
        shutil.copy2(src, tmp_p)
        if executable and os.name != "nt":
            tmp_p.chmod(tmp_p.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
        os.replace(tmp_p, dst)
    except Exception:
        try:
            tmp_p.unlink()
        except OSError:
            pass
        raise


def _write_shim(name: str, py_file: Path, dry_run: bool) -> None:
    if os.name == "nt":
        shim = GEM_BIN / f"{name}.cmd"
        body = f'@echo off\r\n"{sys.executable}" "{py_file}" %*\r\n'
    else:
        shim = GEM_BIN / name
        body = f'#!/bin/sh\nexec {shlex.quote(sys.executable)} {shlex.quote(str(py_file))} "$@"\n'
    if dry_run:
        print(f"  [dry-run] shim -> {shim}")
        return
    shim.write_text(body, encoding="utf-8")
    if os.name != "nt":
        shim.chmod(shim.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def _detect_musl() -> bool:
    try:
        if any(Path("/lib").glob("ld-musl-*.so.*")):
            return True
    except OSError:
        pass
    out = _run_text(["ldd", "--version"])
    return "musl" in out.lower()


def release_asset_name(os_id: str, arch: str) -> str | None:
    a = arch.lower()
    if a in ("x86_64", "amd64", "x64"):
        norm = "x86_64"
    elif a in ("aarch64", "arm64", "armv8l", "armv8b"):
        norm = "arm64"
    elif a in ("i386", "i486", "i586", "i686", "x86"):
        norm = "x86"
    elif a in ("armv7l", "armv7", "armhf", "arm"):
        norm = "armv7"
    else:
        return None
    if os_id in ("linux", "wsl"):
        if norm == "x86_64" and _detect_musl():
            return "facetpp-linux-x86_64-musl.tar.gz"
        return {
            "x86_64": "facetpp-linux-x86_64.tar.gz",
            "x86": "facetpp-linux-x86.tar.gz",
            "arm64": "facetpp-linux-arm64.tar.gz",
            "armv7": "facetpp-linux-armv7.tar.gz",
        }.get(norm)
    if os_id == "macos":
        return {"arm64": "facetpp-macos-arm64.tar.gz", "x86_64": "facetpp-macos-x86_64.tar.gz"}.get(norm)
    if os_id == "windows":
        return {
            "x86_64": "facetpp-windows-x86_64.zip",
            "arm64": "facetpp-windows-arm64.zip",
            "x86": "facetpp-windows-x86.zip",
        }.get(norm)
    return None


MAX_ARCHIVE_UNPACKED_BYTES = 256 * 1024 * 1024


def _safe_extract_tar(tf: tarfile.TarFile, dest: Path) -> None:
    base = dest.resolve()
    total = 0
    for m in tf.getmembers():
        if m.issym() or m.islnk() or m.isdev():
            raise ValueError(f"unsafe tar entry (link/device): {m.name}")
        target = (base / m.name).resolve()
        if base != target and base not in target.parents:
            raise ValueError(f"unsafe tar entry: {m.name}")
        total += max(0, int(m.size))
        if total > MAX_ARCHIVE_UNPACKED_BYTES:
            raise ValueError("tar archive exceeds 256 MiB unpacked limit")
    if sys.version_info >= (3, 12):
        tf.extractall(base, filter="data")
    else:
        tf.extractall(base)


def _safe_extract_zip(zf: zipfile.ZipFile, dest: Path) -> None:
    base = dest.resolve()
    total = 0
    for zi in zf.infolist():
        if stat.S_ISLNK(zi.external_attr >> 16):
            raise ValueError(f"unsafe zip entry (symlink): {zi.filename}")
        target = (base / zi.filename).resolve()
        if base != target and base not in target.parents:
            raise ValueError(f"unsafe zip entry: {zi.filename}")
        total += max(0, int(zi.file_size))
        if total > MAX_ARCHIVE_UNPACKED_BYTES:
            raise ValueError("zip archive exceeds 256 MiB unpacked limit")
    zf.extractall(base)


def _sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def try_install_prebuilt(sysinfo: dict[str, Any], dry_run: bool) -> bool:
    ext = ".exe" if os.name == "nt" else ""
    bundled_bin = ROOT / "bin"
    if all((bundled_bin / (b + ext)).exists() for b in RUST_BINS):
        print(f"\n=== Installing bundled prebuilt binaries from {bundled_bin} ===")
        if dry_run:
            print(f"  [dry-run] copy {bundled_bin}/* -> {GEM_BIN}/")
            return True
        GEM_BIN.mkdir(parents=True, exist_ok=True)
        for b in RUST_BINS:
            _install_file_atomic(bundled_bin / (b + ext), GEM_BIN / (b + ext), executable=True)
        return True

    asset = release_asset_name(sysinfo["os_id"], sysinfo["arch"])
    if not asset:
        return False
    url = f"{RELEASE_BASE}/{asset}"
    sums_url = f"{RELEASE_BASE}/SHA256SUMS.txt"
    print(f"\n=== Downloading prebuilt release binary: {asset} ===")
    if dry_run:
        print(f"  [dry-run] GET {url}")
        print(f"  [dry-run] verify SHA-256 against {sums_url}")
        return True
    try:
        with tempfile.TemporaryDirectory() as td:
            td_p = Path(td)
            archive_p = td_p / asset
            with urllib.request.urlopen(url, timeout=60) as resp, archive_p.open("wb") as out_f:
                shutil.copyfileobj(resp, out_f)
            try:
                with urllib.request.urlopen(sums_url, timeout=15) as sr:
                    sums_txt = sr.read().decode("utf-8", errors="ignore")
            except Exception as e:
                print(f"  [!] Could not fetch SHA256SUMS.txt ({e}); refusing unverified archive and falling back to source build.")
                return False
            expected = None
            for ln in sums_txt.splitlines():
                parts = ln.split()
                if len(parts) >= 2 and parts[-1].lstrip("*") == asset:
                    expected = parts[0].lower()
                    break
            if not expected:
                print(f"  [!] {asset} missing from SHA256SUMS.txt; refusing unverified archive and falling back to source build.")
                return False
            actual = _sha256_file(archive_p)
            if actual != expected:
                print(f"[!] SHA-256 mismatch for {asset} (expected {expected[:12]}..., got {actual[:12]}...). Falling back to source build.")
                return False
            print(f"  SHA-256 verified ({actual[:12]}...)")
            ext_dir = td_p / "extracted"
            ext_dir.mkdir()
            if asset.endswith(".zip"):
                with zipfile.ZipFile(archive_p) as zf:
                    _safe_extract_zip(zf, ext_dir)
            else:
                with tarfile.open(archive_p, "r:gz") as tf:
                    _safe_extract_tar(tf, ext_dir)
            src_bin = ext_dir / "facetpp" / "bin"
            if not all((src_bin / (b + ext)).exists() for b in RUST_BINS):
                return False
            GEM_BIN.mkdir(parents=True, exist_ok=True)
            for b in RUST_BINS:
                _install_file_atomic(src_bin / (b + ext), GEM_BIN / (b + ext), executable=True)
            return True
    except Exception as e:
        print(f"  [i] Prebuilt download unavailable ({e}); will build from source.")
        return False


def _find_prebuilt_bin(name: str, ext: str) -> Path | None:
    """Locate prebuilt Rust binary in source build, portable archive, system package, or PATH."""
    candidates = [
        ROOT / "target" / "release" / (name + ext),
        ROOT / "bin" / (name + ext),
        ROOT.parent.parent / "bin" / (name + ext),
    ]
    for c in candidates:
        if c.is_file():
            return c
    which = shutil.which(name + ext)
    return Path(which) if which else None


def build_and_install_core(skip_build: bool, dry_run: bool, prebuilt_installed: bool = False) -> bool:
    ext = ".exe" if os.name == "nt" else ""
    if not skip_build and not prebuilt_installed:
        print("\n=== Building Facet++ zero-dependency Rust toolchain (release) ===")
        if dry_run:
            print("  [dry-run] cargo build --release --workspace")
        else:
            rc = subprocess.call(["cargo", "build", "--release", "--workspace"], cwd=str(ROOT))
            if rc != 0:
                print("[!] cargo build failed.", file=sys.stderr)
                return False

    print(f"=== Installing Facet++ core into {GEM_HOME} ===")
    dirs = [
        GEM_BIN, GEM_TOOLS, GEM_HOME / "spec", GEM_HOME / "examples",
        GEM_HOME / "runtime", GEM_HOME / "web", GEM_HOME / "adapters",
        GEM_HOME / "skill" / "facetpp",
    ]
    for d in dirs:
        if dry_run:
            print(f"  [dry-run] mkdir {d}")
        else:
            d.mkdir(parents=True, exist_ok=True)

    if not prebuilt_installed:
        for b in RUST_BINS:
            src = _find_prebuilt_bin(b, ext) if skip_build else (ROOT / "target" / "release" / (b + ext))
            dst = GEM_BIN / (b + ext)
            if dry_run:
                print(f"  [dry-run] install {src or (ROOT / 'target' / 'release' / (b + ext))} -> {dst}")
                continue
            if src is None or not src.is_file():
                print(f"[!] Missing built binary for {b}{ext} (checked target/release, bin, package bin, PATH)", file=sys.stderr)
                return False
            if dst.exists() and src.resolve() == dst.resolve():
                continue
            _install_file_atomic(src, dst, executable=True)

    # Install legacy Gem++ compatibility shims (gemc / gem-*)
    if not dry_run:
        for legacy, target in LEGACY_RUST_ALIASES.items():
            tpath = GEM_BIN / (target + ext)
            if os.name == "nt":
                (GEM_BIN / f"{legacy}.cmd").write_text(f'@echo off\r\n"{tpath}" %*\r\n', encoding="utf-8")
            else:
                lp = GEM_BIN / legacy
                if lp.exists() or lp.is_symlink():
                    lp.unlink()
                lp.symlink_to(target)
        if (ROOT / "web" / "facet-load.js").exists():
            shutil.copy2(ROOT / "web" / "facet-load.js", GEM_HOME / "web" / "gem-load.js")

    for src_name, bin_name in PY_TOOLS.items():
        src = ROOT / "tools" / src_name
        dst_py = GEM_TOOLS / src_name
        if not src.exists():
            continue
        if dry_run:
            print(f"  [dry-run] copy {src_name} -> {dst_py}")
        else:
            shutil.copy2(src, dst_py)
        _write_shim(bin_name, dst_py, dry_run)
        _write_shim("gem-" + bin_name.removeprefix("facet-"), dst_py, dry_run)

    for s in EXTRA_SCRIPTS:
        src = ROOT / "tools" / s
        if src.exists() and not dry_run:
            shutil.copy2(src, GEM_TOOLS / s)

    for folder in ("spec", "examples", "runtime", "web", "adapters"):
        src_d = ROOT / folder
        if src_d.is_dir():
            if dry_run:
                print(f"  [dry-run] copy {folder}/ -> {GEM_HOME / folder}/")
            else:
                shutil.copytree(src_d, GEM_HOME / folder, dirs_exist_ok=True)
    if (ROOT / "llms.txt").exists() and not dry_run:
        shutil.copy2(ROOT / "llms.txt", GEM_HOME / "adapters" / "llms.txt")

    if (ROOT / "skill" / "facetpp").is_dir():
        if dry_run:
            print(f"  [dry-run] copy skill/facetpp/ -> {GEM_HOME / 'skill' / 'facetpp'}/")
        else:
            shutil.copytree(ROOT / "skill" / "facetpp", GEM_HOME / "skill" / "facetpp", dirs_exist_ok=True)
    return True


# ---------------------------------------------------------------------------
# AI Coding App & LLM Auto-Detection + Safe Wiring
# ---------------------------------------------------------------------------

def _mcp_bin_path() -> str:
    return str(GEM_BIN / ("facet-mcp.exe" if os.name == "nt" else "facet-mcp"))


def _compact_skill_block() -> str:
    spec_path = GEM_HOME / "spec" / "FACETPP_SPEC.md"
    skill_path = GEM_HOME / "skill" / "facetpp" / "SKILL.md"
    return (
        f"{MARKER_START}\n"
        "## Facet++ Language & Engineering Skill\n"
        f"- Core binaries (`{GEM_BIN}`): `facetc`, `facet-vision`, `facet-lift`, `facet-ipc`, `facet-mcp`.\n"
        f"- Companion CLI tools: `facet-game-opt`, `facet-clock-tune`, `facet-unreal`, `facet-video-sheet`, `facet-tex-gen`, `facet-orm-pack`, `facet-shader`, `facet-atlas`, `facet-sfx-gen`, `facet-perf-audit`, `facet-ref`, `facet-3dfind-prep`, `facet-xml`, `facet-android`, `facet-doctor`.\n"
        f"- Full skill instructions: `{skill_path}` | Spec: `{spec_path}`.\n"
        "- Discipline: no cutting corners — guessing is cutting corners. Verify with real tool output before claiming success or impossibility. Never silently substitute a simplified clone when asked to port/rework an existing project (verify whether a faithful port is possible; if not, say clearly that you can't and why).\n"
        "- Model tiers & swarm: scale step size to capability (local/small LLM = tiny edits + `facetc patch` + generators; fast = strict verify checkpoints; frontier = architecture/3D under hard gates). In swarms, keep disjoint file ownership, isolated branches/worktrees, single-writer manifests/lockfiles, and worker-scoped temp dirs (`skill/facetpp/references/ai_model_tiers_and_swarm.md`).\n"
        "- Workflow: emit compact flat-SSA `.fpp` (legacy `.gpp` supported) -> run `facetc check` -> repair via JSON diagnostics & `facetc patch` -> verify visuals/meshes with `facet-vision` (for animations/games/videos, use 3-5 FPS `facet-video-sheet` spreadsheets unless the AI supports native video input).\n"
        "- Keep diagnostics non-invasive (never bypass anti-cheat/DRM or modify CPU voltages/MSRs).\n"
        f"{MARKER_END}"
    )


def _upsert_fenced_md(path: Path, block: str, dry_run: bool, header: str = "") -> str:
    if dry_run:
        return f"[dry-run] upsert Facet++ block -> {path}"
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.exists():
        _backup_once(path, dry_run=False)
        txt = path.read_text(encoding="utf-8", errors="ignore")
        pat = re.compile(r"(?:" + re.escape(MARKER_START) + r".*?" + re.escape(MARKER_END) + r"|<!-- GEMPP:START -->.*?<!-- GEMPP:END -->)", re.S)
        if pat.search(txt):
            new_txt = pat.sub(lambda _m: block, txt, count=1)
        else:
            sep = "\n\n" if txt.strip() else ""
            new_txt = txt.rstrip() + sep + block + "\n"
    else:
        new_txt = (header + "\n\n" if header else "") + block + "\n"
    path.write_text(new_txt, encoding="utf-8")
    return f"updated {path}"


def _copy_skill_dir(dst: Path, dry_run: bool) -> str:
    src = ROOT / "skill" / "facetpp"
    if dry_run:
        return f"[dry-run] copy skill -> {dst}"
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copytree(src, dst, dirs_exist_ok=True)
    return f"installed skill dir {dst}"


def _merge_mcp_json(path: Path, root_key: str, entry: dict[str, Any], dry_run: bool) -> str:
    if dry_run:
        return f"[dry-run] merge MCP '{root_key}.facetpp' -> {path}"
    path.parent.mkdir(parents=True, exist_ok=True)
    data: dict[str, Any] = {}
    if path.exists():
        raw = path.read_text(encoding="utf-8-sig", errors="ignore").strip()
        if raw:
            try:
                parsed = json.loads(raw)
                if not isinstance(parsed, dict):
                    raise ValueError("top-level JSON is not an object")
                data = parsed
            except Exception:
                snippet = path.with_name(path.name + ".facetpp-snippet.json")
                snippet.write_text(json.dumps({root_key: {"facetpp": entry}}, indent=2) + "\n", encoding="utf-8")
                return f"skipped invalid/JSONC {path}; wrote snippet {snippet}"
        _backup_once(path, dry_run=False)
    section = data.get(root_key)
    if not isinstance(section, dict):
        section = {}
    section["facetpp"] = entry
    data[root_key] = section
    path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    return f"merged MCP '{root_key}.facetpp' in {path}"


def _load_custom_apps() -> list[dict[str, Any]]:
    if not CUSTOM_APPS_FILE.exists():
        return []
    try:
        items = json.loads(CUSTOM_APPS_FILE.read_text(encoding="utf-8"))
        return items if isinstance(items, list) else []
    except Exception:
        return []


def _save_custom_app(entry: dict[str, Any], dry_run: bool) -> None:
    if dry_run:
        return
    GEM_HOME.mkdir(parents=True, exist_ok=True)
    cur = _load_custom_apps()
    cur = [x for x in cur if x.get("id") != entry.get("id")]
    cur.append(entry)
    CUSTOM_APPS_FILE.write_text(json.dumps(cur, indent=2) + "\n", encoding="utf-8")


def _app_catalog(ws: Path) -> list[dict[str, Any]]:
    appdata = Path(os.environ.get("APPDATA", str(HOME / "AppData" / "Roaming")))
    xdg = Path(os.environ.get("XDG_CONFIG_HOME", str(HOME / ".config")))
    mcp_cmd = {"command": _mcp_bin_path(), "args": []}
    mcp_opencode = {"type": "local", "command": [_mcp_bin_path()], "enabled": True}
    mcp_zed = {"command": {"path": _mcp_bin_path(), "args": []}}

    catalog: list[dict[str, Any]] = [
        {
            "id": "antigravity",
            "name": "Google Antigravity",
            "detect": lambda: (HOME / ".gemini" / "config").exists() or (HOME / ".gemini" / "antigravity").exists(),
            "skills": [HOME / ".gemini" / "config" / "skills" / "facetpp"],
            "rules": [],
            "mcp": (HOME / ".gemini" / "config" / "mcp_config.json", "mcpServers", mcp_cmd),
        },
        {
            "id": "claude-code",
            "name": "Claude Code (Anthropic)",
            "detect": lambda: shutil.which("claude") is not None or (HOME / ".claude").exists(),
            "skills": [HOME / ".claude" / "skills" / "facetpp"],
            "rules": [(HOME / ".claude" / "commands" / "facetpp.md", ""), (ws / "CLAUDE.md", "# CLAUDE.md")],
            "mcp": (HOME / ".claude.json", "mcpServers", mcp_cmd),
        },
        {
            "id": "codex",
            "name": "OpenAI Codex CLI / ChatGPT",
            "detect": lambda: shutil.which("codex") is not None or (HOME / ".codex").exists(),
            "skills": [HOME / ".codex" / "skills" / "facetpp"],
            "rules": [(HOME / ".codex" / "AGENTS.md", "# Codex Global Instructions"), (ws / "AGENTS.md", "# AGENTS.md")],
            "mcp": None,
        },
        {
            "id": "gemini-cli",
            "name": "Gemini CLI",
            "detect": lambda: shutil.which("gemini") is not None or (HOME / ".gemini" / "settings.json").exists(),
            "skills": [],
            "rules": [(HOME / ".gemini" / "GEMINI.md", "# Gemini CLI Instructions"), (ws / "GEMINI.md", "# GEMINI.md")],
            "mcp": (HOME / ".gemini" / "settings.json", "mcpServers", mcp_cmd),
        },
        {
            "id": "cursor",
            "name": "Cursor",
            "detect": lambda: shutil.which("cursor") is not None or (HOME / ".cursor").exists() or (ws / ".cursor").exists(),
            "skills": [],
            "rules": [(ws / ".cursor" / "rules" / "facetpp.mdc", "---\ndescription: Facet++ language and engineering skill\nalwaysApply: true\n---")],
            "mcp": (HOME / ".cursor" / "mcp.json", "mcpServers", mcp_cmd),
        },
        {
            "id": "windsurf",
            "name": "Windsurf (Codeium)",
            "detect": lambda: shutil.which("windsurf") is not None or (HOME / ".codeium" / "windsurf").exists(),
            "skills": [],
            "rules": [(ws / ".windsurfrules", "")],
            "mcp": (HOME / ".codeium" / "windsurf" / "mcp_config.json", "mcpServers", mcp_cmd),
        },
        {
            "id": "copilot",
            "name": "VS Code / GitHub Copilot",
            "detect": lambda: shutil.which("code") is not None or (appdata / "Code").exists() or (xdg / "Code").exists() or (ws / ".vscode").exists(),
            "skills": [],
            "rules": [(ws / ".github" / "copilot-instructions.md", "# GitHub Copilot Instructions")],
            "mcp": (ws / ".vscode" / "mcp.json", "servers", {"type": "stdio", **mcp_cmd}),
        },
        {
            "id": "cline",
            "name": "Cline",
            "detect": lambda: (ws / ".clinerules").exists() or (HOME / ".cline").exists(),
            "skills": [],
            "rules": [(ws / ".clinerules" / "facetpp.md", "")],
            "mcp": None,
        },
        {
            "id": "roo-code",
            "name": "Roo Code",
            "detect": lambda: (ws / ".roo").exists() or (ws / ".roomodes").exists(),
            "skills": [],
            "rules": [(ws / ".roo" / "rules" / "facetpp.md", "")],
            "mcp": None,
        },
        {
            "id": "kilo-code",
            "name": "Kilo Code",
            "detect": lambda: (ws / ".kilocode").exists(),
            "skills": [],
            "rules": [(ws / ".kilocode" / "rules" / "facetpp.md", "")],
            "mcp": None,
        },
        {
            "id": "continue",
            "name": "Continue.dev",
            "detect": lambda: (HOME / ".continue").exists(),
            "skills": [],
            "rules": [(HOME / ".continue" / "rules" / "facetpp.md", "")],
            "mcp": None,
        },
        {
            "id": "aider",
            "name": "Aider",
            "detect": lambda: shutil.which("aider") is not None or (HOME / ".aider.conf.yml").exists() or (ws / ".aider.conf.yml").exists(),
            "skills": [],
            "rules": [(ws / "CONVENTIONS.md", "# Aider Conventions")],
            "mcp": None,
        },
        {
            "id": "opencode",
            "name": "OpenCode",
            "detect": lambda: shutil.which("opencode") is not None or (xdg / "opencode").exists(),
            "skills": [],
            "rules": [(xdg / "opencode" / "AGENTS.md", "# OpenCode Instructions")],
            "mcp": (xdg / "opencode" / "opencode.json", "mcp", mcp_opencode),
        },
        {
            "id": "zed",
            "name": "Zed Editor",
            "detect": lambda: shutil.which("zed") is not None or (xdg / "zed").exists(),
            "skills": [],
            "rules": [],
            "mcp": (xdg / "zed" / "settings.json", "context_servers", mcp_zed),
        },
        {
            "id": "goose",
            "name": "Goose (Block)",
            "detect": lambda: shutil.which("goose") is not None or (xdg / "goose").exists(),
            "skills": [],
            "rules": [(xdg / "goose" / "facetpp_skill.md", "# Goose Facet++ Skill")],
            "mcp": None,
        },
        {
            "id": "amazon-q",
            "name": "Amazon Q Developer",
            "detect": lambda: shutil.which("q") is not None or (HOME / ".aws" / "amazonq").exists() or (ws / ".amazonq").exists(),
            "skills": [],
            "rules": [(ws / ".amazonq" / "rules" / "facetpp.md", "")],
            "mcp": None,
        },
        {
            "id": "trae",
            "name": "Trae",
            "detect": lambda: (ws / ".trae").exists() or (HOME / ".trae").exists(),
            "skills": [],
            "rules": [(ws / ".trae" / "rules" / "facetpp.md", "")],
            "mcp": None,
        },
        {
            "id": "jetbrains",
            "name": "JetBrains AI Assistant",
            "detect": lambda: (ws / ".aiassistant").exists() or (xdg / "JetBrains").exists(),
            "skills": [],
            "rules": [(ws / ".aiassistant" / "rules" / "facetpp.md", "")],
            "mcp": None,
        },
        {
            "id": "amp",
            "name": "Amp / Universal AGENTS.md",
            "detect": lambda: shutil.which("amp") is not None or (ws / "AGENTS.md").exists(),
            "skills": [],
            "rules": [(ws / "AGENTS.md", "# AGENTS.md")],
            "mcp": None,
        },
        {
            "id": "ollama",
            "name": "Ollama (Local LLMs)",
            "detect": lambda: shutil.which("ollama") is not None or (HOME / ".ollama").exists(),
            "skills": [],
            "rules": [],
            "mcp": None,
            "export_adapters": GEM_HOME / "adapters",
            "note": f"Run: ollama create facetpp -f \"{GEM_HOME / 'adapters' / 'Modelfile.facetpp'}\"",
        },
        {
            "id": "generic-llm",
            "name": "Any LLM (LM Studio / ChatGPT / Claude / APIs)",
            "detect": lambda: (HOME / ".lmstudio").exists() or (HOME / ".cache" / "lm-studio").exists(),
            "skills": [],
            "rules": [],
            "mcp": None,
            "export_adapters": ws / ".facetpp-adapters",
            "note": "Exports SYSTEM_PROMPT.md, llms.txt, openai_tools.json, anthropic_tools.json, Modelfile.facetpp",
        },
    ]

    for c in _load_custom_apps():
        rp = Path(os.path.expanduser(c["rules_path"])) if c.get("rules_path") else None
        mp = Path(os.path.expanduser(c["mcp_path"])) if c.get("mcp_path") else None
        catalog.append({
            "id": c["id"],
            "name": f"{c['name']} (custom)",
            "detect": lambda p=rp: p is not None and p.parent.exists(),
            "skills": [rp] if rp and c.get("is_skill_dir") else [],
            "rules": [(rp, "")] if rp and not c.get("is_skill_dir") else [],
            "mcp": (mp, c.get("mcp_key", "mcpServers"), mcp_cmd) if mp else None,
        })
    return catalog


def _parse_manual_spec(spec: str) -> dict[str, Any]:
    parts = [p.strip() for p in spec.split(":")]
    if len(parts) < 2 or not parts[0] or not parts[1]:
        raise ValueError("Manual app format must be Name:rules_path[:mcp_json_path]")
    name = parts[0]
    slug = re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-") or "custom-app"
    # Handle Windows drive letters like C:\...
    rest = parts[1:]
    paths: list[str] = []
    i = 0
    while i < len(rest):
        if len(rest[i]) == 1 and rest[i].isalpha() and i + 1 < len(rest) and rest[i + 1].startswith(("\\", "/")):
            paths.append(rest[i] + ":" + rest[i + 1])
            i += 2
        else:
            paths.append(rest[i])
            i += 1
    rules_path = paths[0]
    mcp_path = paths[1] if len(paths) > 1 and paths[1] else ""
    is_skill_dir = rules_path.endswith(("/", "\\")) or (Path(os.path.expanduser(rules_path)).is_dir())
    return {"id": slug, "name": name, "rules_path": rules_path, "mcp_path": mcp_path, "is_skill_dir": is_skill_dir, "mcp_key": "mcpServers"}


def _prompt_manual_app(dry_run: bool) -> dict[str, Any] | None:
    print("\n--- Add Custom / Manual AI App ---")
    name = input("  App display name (blank to cancel): ").strip()
    if not name:
        return None
    rules_p = input("  Rules file or skill folder path (e.g. ~/.myai/rules.md or ~/.myai/skills/facetpp/): ").strip()
    if not rules_p:
        print("  Cancelled (path required).")
        return None
    mcp_p = input("  Optional MCP JSON config path (Enter to skip): ").strip()
    save = input("  Save this custom app for future Facet++ updates? [Y/n]: ").strip().lower()
    slug = re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-") or "custom-app"
    is_dir = rules_p.endswith(("/", "\\")) or Path(os.path.expanduser(rules_p)).is_dir()
    entry = {"id": slug, "name": name, "rules_path": rules_p, "mcp_path": mcp_p, "is_skill_dir": is_dir, "mcp_key": "mcpServers"}
    if save not in ("n", "no"):
        _save_custom_app(entry, dry_run)
    return entry


def install_app(app: dict[str, Any], dry_run: bool) -> list[str]:
    msgs: list[str] = []
    block = _compact_skill_block()
    for sdir in app.get("skills", []):
        msgs.append(_copy_skill_dir(sdir, dry_run))
    for rfile, hdr in app.get("rules", []):
        msgs.append(_upsert_fenced_md(rfile, block, dry_run, header=hdr))
    if app.get("mcp"):
        mpath, root_key, entry = app["mcp"]
        msgs.append(_merge_mcp_json(mpath, root_key, entry, dry_run))
    if app.get("export_adapters"):
        dst = Path(app["export_adapters"])
        if dry_run:
            msgs.append(f"[dry-run] export LLM adapters -> {dst}")
        else:
            dst.mkdir(parents=True, exist_ok=True)
            shutil.copytree(ROOT / "adapters", dst, dirs_exist_ok=True)
            if (ROOT / "llms.txt").exists():
                shutil.copy2(ROOT / "llms.txt", dst / "llms.txt")
            msgs.append(f"exported LLM adapters to {dst}")
    if app.get("note"):
        msgs.append(app["note"])
    return msgs


def interactive_select(catalog: list[dict[str, Any]], dry_run: bool) -> list[dict[str, Any]]:
    detected_ids = {a["id"] for a in catalog if a["detect"]()}
    selected = set(detected_ids)
    while True:
        print("\n=== Detected & Supported AI Coding Apps / LLMs ===")
        for idx, app in enumerate(catalog, 1):
            mark = "x" if app["id"] in selected else " "
            tag = " [detected]" if app["id"] in detected_ids else ""
            print(f"  {idx:2d}. [{mark}] {app['name']}{tag}")
        print("\nCommands: numbers to toggle (e.g. 1,3,5) | all | detected | none | m = add manual app | Enter/y = install | q = skip")
        raw = input("> ").strip().lower()
        if raw in ("", "y", "yes"):
            return [a for a in catalog if a["id"] in selected]
        if raw in ("q", "quit"):
            return []
        if raw == "all":
            selected = {a["id"] for a in catalog}
        elif raw == "detected":
            selected = set(detected_ids)
        elif raw == "none":
            selected.clear()
        elif raw == "m":
            entry = _prompt_manual_app(dry_run)
            if entry:
                rp = Path(os.path.expanduser(entry["rules_path"]))
                mp = Path(os.path.expanduser(entry["mcp_path"])) if entry["mcp_path"] else None
                mcp_cmd = {"command": _mcp_bin_path(), "args": []}
                new_app = {
                    "id": entry["id"],
                    "name": f"{entry['name']} (custom)",
                    "detect": lambda: True,
                    "skills": [rp] if entry["is_skill_dir"] else [],
                    "rules": [(rp, "")] if not entry["is_skill_dir"] else [],
                    "mcp": (mp, "mcpServers", mcp_cmd) if mp else None,
                }
                catalog.append(new_app)
                selected.add(new_app["id"])
                print(f"  Added and selected: {new_app['name']}")
        else:
            for tok in re.split(r"[\s,]+", raw):
                if tok.isdigit():
                    i = int(tok) - 1
                    if 0 <= i < len(catalog):
                        aid = catalog[i]["id"]
                        selected.discard(aid) if aid in selected else selected.add(aid)


def print_sys_banner(si: dict[str, Any]) -> None:
    ram = f"{si['ram_gb']} GiB" if si["ram_gb"] is not None else "unknown"
    found_tools = [k for k, v in si["tools"].items() if v]
    print(f"=== Facet++ Universal Installer (v{VERSION}) ===")
    print(f"  OS:        {si['os_id']} ({si['system']} {si['release']}, {si['arch']})")
    print(f"  CPU:       {si['cpu_model']} ({si['cpu_cores']} threads)")
    print(f"  RAM:       {ram}")
    print(f"  GPU:       {si['gpu']}")
    print(f"  Python:    {si['python']}")
    print(f"  Workspace: {si['workspace']}")
    print(f"  Install:   {si['gem_home']}")
    print(f"  Tools:     {', '.join(found_tools) if found_tools else 'none detected'}")


def main() -> int:
    ap = argparse.ArgumentParser(prog="setup.py", description="Facet++ Universal Cross-Platform Installer & AI App Detector")
    ap.add_argument("--workspace", default=os.getcwd(), help="Project workspace for repo-local rule files (default: cwd)")
    ap.add_argument("--detect", action="store_true", help="Print detected OS, hardware, and AI apps as JSON and exit")
    ap.add_argument("--list-apps", action="store_true", help="List all supported AI coding app IDs and exit")
    ap.add_argument("--apps", default="", help="Comma-separated app IDs to install")
    ap.add_argument("--all-detected", action="store_true", help="Install into all automatically detected AI apps")
    ap.add_argument("--manual-app", action="append", default=[], help="Add custom app: Name:rules_path[:mcp_json]")
    ap.add_argument("--yes", "-y", action="store_true", help="Accept prompts automatically")
    ap.add_argument("--no-deps", action="store_true", help="Do not attempt to install missing Rust toolchain")
    ap.add_argument("--from-source", action="store_true", help="Force compiling from source instead of downloading prebuilt binaries")
    ap.add_argument("--skip-build", action="store_true", help="Skip cargo build (use prebuilt target/release)")
    ap.add_argument("--dry-run", action="store_true", help="Print planned actions without modifying files")
    ap.add_argument("--uninstall", action="store_true", help="Remove FACETPP_HOME directory")
    args = ap.parse_args()

    if args.uninstall:
        if GEM_HOME.is_symlink():
            print(f"[!] Refusing to uninstall through symlink: {GEM_HOME}", file=sys.stderr)
            return 1
        if GEM_HOME.exists():
            resolved = GEM_HOME.resolve()
            if resolved == HOME.resolve() or len(resolved.parts) < 3 or (
                resolved.name not in (".facet++", ".gem++", "facetpp") and not (resolved / "bin" / ("facetc.exe" if os.name == "nt" else "facetc")).exists()
            ):
                print(f"[!] Refusing to remove unexpected directory: {resolved}", file=sys.stderr)
                return 1
            if args.dry_run:
                print(f"[dry-run] rm -rf {GEM_HOME}")
            else:
                shutil.rmtree(GEM_HOME)
                print(f"Removed {GEM_HOME}. (Remove any Facet++ blocks from AI app configs manually if desired.)")
        else:
            print(f"Nothing to remove at {GEM_HOME}.")
        return 0

    ws = Path(args.workspace).resolve()
    si = detect_system(ws)
    catalog = _app_catalog(ws)

    if args.list_apps:
        for a in catalog:
            print(f"{a['id']:14s} {a['name']}")
        return 0

    if args.detect:
        detected = [{"id": a["id"], "name": a["name"]} for a in catalog if a["detect"]()]
        print(json.dumps({"system": si, "detected_apps": detected, "total_supported": len(catalog)}, indent=2))
        return 0

    print_sys_banner(si)

    prebuilt_ok = False
    if not args.from_source and not args.skip_build:
        prebuilt_ok = try_install_prebuilt(si, args.dry_run)

    if not prebuilt_ok and not args.skip_build and not ensure_rust_toolchain(si, args.yes, args.no_deps, args.dry_run):
        if not args.dry_run:
            print("\n[!] Cannot build without cargo/rustc. Re-run after installing Rust.", file=sys.stderr)
            return 1

    if not build_and_install_core(args.skip_build, args.dry_run, prebuilt_installed=prebuilt_ok):
        return 1

    if not (si["tools"]["cc"] or si["tools"]["clang"] or si["tools"]["gcc"] or si["tools"]["cl"]):
        print(f"\n[i] Optional tip (for native C11 binary emission): {dep_hint(si['os_id'], 'cc')}")

    # Register any --manual-app entries first
    manual_selected: list[dict[str, Any]] = []
    for spec in args.manual_app:
        try:
            entry = _parse_manual_spec(spec)
        except ValueError as e:
            print(f"[!] Invalid --manual-app '{spec}': {e}", file=sys.stderr)
            return 1
        _save_custom_app(entry, args.dry_run)
        rp = Path(os.path.expanduser(entry["rules_path"]))
        mp = Path(os.path.expanduser(entry["mcp_path"])) if entry["mcp_path"] else None
        new_app = {
            "id": entry["id"],
            "name": f"{entry['name']} (custom)",
            "detect": lambda: True,
            "skills": [rp] if entry["is_skill_dir"] else [],
            "rules": [(rp, "")] if not entry["is_skill_dir"] else [],
            "mcp": (mp, "mcpServers", {"command": _mcp_bin_path(), "args": []}) if mp else None,
        }
        catalog.append(new_app)
        manual_selected.append(new_app)

    chosen: list[dict[str, Any]] = []
    if args.apps:
        want = {x.strip().lower() for x in args.apps.split(",") if x.strip()}
        known = {a["id"] for a in catalog}
        unknown = sorted(want - known)
        if unknown:
            print(f"[!] Warning: unknown app ID(s) ignored: {', '.join(unknown)}", file=sys.stderr)
        chosen = [a for a in catalog if a["id"] in want]
    elif args.all_detected:
        chosen = [a for a in catalog if a["detect"]()]
    elif args.yes and manual_selected:
        chosen = []
    elif sys.stdin.isatty() and not args.yes:
        chosen = interactive_select(catalog, args.dry_run)
    else:
        chosen = [a for a in catalog if a["detect"]()]

    seen_ids = {a["id"] for a in chosen}
    for m in manual_selected:
        if m["id"] not in seen_ids:
            chosen.append(m)

    if chosen:
        print("\n=== Configuring AI Coding Apps & LLM Adapters ===")
        for app in chosen:
            print(f"\n-> {app['name']}")
            for msg in install_app(app, args.dry_run):
                print(f"   {msg}")
    else:
        print("\n[i] No AI apps selected. You can re-run `python3 setup.py` anytime to wire them.")

    print("\n=== Done! ===")
    if os.name == "nt":
        print(f"  Add to PATH (PowerShell):  [Environment]::SetEnvironmentVariable('Path', $env:Path + ';{GEM_BIN}', 'User')")
        print(f"  Verify:                    \"{GEM_BIN / 'facet-doctor.cmd'}\" --deep")
    else:
        print(f"  Add to PATH:  export PATH=\"{GEM_BIN}:$PATH\"")
        print(f"  Verify:       facet-doctor --deep")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
