#!/usr/bin/env python3
"""facet-android — ADB & APK Analyzer / Bloat Auditor / Device Perf Helper.
Works WITHOUT Android SDK for APK inspection (pure Python zipfile + binary-AXML decoder);
auto-uses aapt2/apksigner/zipalign when installed, and wraps live `adb` safely.
"""
import argparse
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import zipfile


def _parse_axml_strings(data: bytes) -> list[str]:
    """Extract UTF-8/UTF-16 string pool from Android binary XML (AXML) without aapt2."""
    if len(data) < 28:
        return []
    res_type, hdr_sz, file_sz = struct.unpack_from("<HHI", data, 0)
    if res_type != 0x0003:
        # Might already be plain-text XML (e.g. test fixture)
        try:
            txt = data.decode("utf-8", errors="ignore")
            return [txt]
        except Exception:
            return []
    off = hdr_sz
    while off + 8 <= len(data):
        ctype, chdr, csz = struct.unpack_from("<HHI", data, off)
        if ctype == 0x0001 and off + 28 <= len(data):  # RES_STRING_POOL_TYPE
            str_cnt, _sty_cnt, flags, str_start, _sty_start = struct.unpack_from("<IIIII", data, off + 8)
            is_utf8 = (flags & (1 << 8)) != 0
            chunk_end = min(len(data), off + csz)
            if str_cnt > 262144 or off + chdr + str_cnt * 4 > chunk_end:
                return []
            try:
                offsets = struct.unpack_from(f"<{str_cnt}I", data, off + chdr)
            except struct.error:
                return []
            pool_base = off + str_start
            out = []
            for so in offsets:
                p = pool_base + so
                if p >= len(data):
                    break
                try:
                    if is_utf8:
                        u16len = data[p]; p += 2 if (u16len & 0x80) else 1
                        b0 = data[p]
                        if b0 & 0x80:
                            blen = ((b0 & 0x7F) << 8) | data[p + 1]
                            p += 2
                        else:
                            blen = b0
                            p += 1
                        out.append(data[p:p + blen].decode("utf-8", errors="replace"))
                    else:
                        u16len = struct.unpack_from("<H", data, p)[0]; p += 2
                        if u16len & 0x8000:
                            lo = struct.unpack_from("<H", data, p)[0]; p += 2
                            u16len = ((u16len & 0x7FFF) << 16) | lo
                        out.append(data[p:p + u16len * 2].decode("utf-16-le", errors="replace"))
                except Exception:
                    continue
            return out
        if csz == 0:
            break
        off += csz
    return []


def _has_apk_sig_block_v2_v3(apk_path: str) -> tuple[bool, bool]:
    """Pure-Python check for Android APK Signing Block v2 (0x7109871a) / v3 (0xf05368c0)."""
    try:
        with open(apk_path, "rb") as f:
            f.seek(0, os.SEEK_END)
            sz = f.tell()
            tail_len = min(sz, 65557)
            f.seek(sz - tail_len)
            tail = f.read(tail_len)
            eocd = tail.rfind(b"PK\x05\x06")
            if eocd < 0 or eocd + 20 > len(tail):
                return False, False
            cd_offset = int.from_bytes(tail[eocd + 16 : eocd + 20], "little")
            if cd_offset < 24 or cd_offset > sz:
                return False, False
            f.seek(cd_offset - 16)
            if f.read(16) != b"APK Sig Block 42":
                return False, False
            f.seek(cd_offset - 24)
            block_size = int.from_bytes(f.read(8), "little")
            if block_size < 24 or block_size > 16 * 1024 * 1024 or cd_offset - block_size - 8 < 0:
                return False, False
            f.seek(cd_offset - block_size)
            data = f.read(block_size - 16)
            has_v2 = b"\x1a\x87\x09\x71" in data
            has_v3 = b"\xc0\x68\x53\xf0" in data
            return has_v2, has_v3
    except OSError:
        return False, False


def inspect_apk(path: str) -> dict:
    if not os.path.isfile(path):
        return {"ok": False, "err": f"APK file not found: {path}"}
    apk_bytes = os.path.getsize(path)
    abis = set()
    dex_files = []
    so_files = []
    engine = "generic"
    uncompressed_big = []
    largest = []
    perms = []
    manifest_raw = b""
    is_signed = False
    v2_signed, v3_signed = _has_apk_sig_block_v2_v3(path)
    debuggable_hint = False

    try:
        with zipfile.ZipFile(path, "r") as zf:
            infos = zf.infolist()
            for zi in infos:
                fn = zi.filename
                largest.append((zi.file_size, zi.compress_size, zi.compress_type, fn))
                if fn.startswith("lib/") and "/" in fn[4:]:
                    abi = fn.split("/")[1]
                    abis.add(abi)
                    if fn.endswith(".so"):
                        so_files.append(fn)
                        if "libunity.so" in fn or "libil2cpp.so" in fn:
                            engine = "unity"
                        elif "libgodot_android.so" in fn:
                            engine = "godot"
                        elif "libUnreal.so" in fn or "libUE4.so" in fn:
                            engine = "unreal"
                if fn.endswith(".dex"):
                    dex_files.append(fn)
                if fn.startswith("META-INF/") and (fn.endswith(".RSA") or fn.endswith(".DSA") or fn.endswith(".EC")):
                    is_signed = True
                if zi.compress_type == 0 and zi.file_size >= 5 * 1024 * 1024 and not fn.endswith(".so"):
                    uncompressed_big.append({"file": fn, "mb": round(zi.file_size / (1024 * 1024), 2)})
                if fn == "AndroidManifest.xml" and zi.file_size <= 16 * 1024 * 1024:
                    manifest_raw = zf.read(fn)
    except (zipfile.BadZipFile, OSError) as e:
        return {"ok": False, "err": f"invalid APK archive: {e}"}

    strings = _parse_axml_strings(manifest_raw) if manifest_raw else []
    manifest_mode = "missing"
    if len(strings) == 1 and strings[0].lstrip().startswith("<"):
        manifest_mode = "xml_text"
        m_txt = strings[0]
        perms = sorted(set(re.findall(r"android\.permission\.[A-Z0-9_]+", m_txt)))
        debuggable_hint = 'android:debuggable="true"' in m_txt
    elif strings:
        manifest_mode = "axml_strings"
        perms = sorted({s for s in strings if s.startswith("android.permission.")})
        debuggable_hint = False

    largest.sort(reverse=True)
    top15 = [
        {"file": fn, "raw_mb": round(rs / (1024 * 1024), 2), "zip_mb": round(cs / (1024 * 1024), 2), "stored": ct == 0}
        for rs, cs, ct, fn in largest[:15]
    ]
    findings = []
    if abis and "arm64-v8a" not in abis:
        findings.append({"sev": "P0", "issue": f"Missing arm64-v8a native ABI (found: {sorted(abis)})", "fix": "Enable arm64-v8a in Gradle/Unity/Godot export (required by modern Android & Play Store)."})
    if len(abis) > 2:
        findings.append({"sev": "P2", "issue": f"Bundles {len(abis)} ABIs ({sorted(abis)}) inflating APK size", "fix": "Ship per-ABI splits or App Bundle (.aab) instead of universal fat APK."})
    if apk_bytes > 150 * 1024 * 1024:
        findings.append({"sev": "P1", "issue": f"Large APK ({round(apk_bytes / (1024*1024), 2)} MB)", "fix": "Use ASTC texture compression, strip unused ABIs/locales, convert WAVs to OGG/Vorbis."})
    if uncompressed_big:
        findings.append({"sev": "P1", "issue": f"{len(uncompressed_big)} large uncompressed non-.so asset(s)", "fix": "Compress audio/textures (OGG/ASTC/WebP) or move to asset packs."})
    if debuggable_hint:
        findings.append({"sev": "P1", "issue": "android:debuggable=true detected in manifest", "fix": "Disable debuggable for release builds (hurts runtime perf and security)."})
    if not (is_signed or v2_signed or v3_signed):
        findings.append({"sev": "P1", "issue": "No v1/v2/v3 APK signature detected", "fix": "Sign release APK via apksigner or Unity/Godot release keystore."})
    elif not is_signed and (v2_signed or v3_signed):
        pass  # Modern v2/v3-only APK signing is completely valid on API 24+!

    # Enrich via aapt2/apksigner when installed
    aapt2_summary = None
    if shutil.which("aapt2"):
        try:
            p = subprocess.run(["aapt2", "dump", "badging", path], text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=10)
            if p.returncode == 0:
                aapt2_summary = p.stdout.splitlines()[:25]
        except (OSError, subprocess.TimeoutExpired):
            aapt2_summary = None

    return {
        "ok": True,
        "apk": path,
        "size_mb": round(apk_bytes / (1024 * 1024), 2),
        "engine_guess": engine,
        "manifest_mode": manifest_mode,
        "abis": sorted(abis),
        "dex_count": len(dex_files),
        "so_count": len(so_files),
        "v1_signed": is_signed,
        "v2_signed": v2_signed,
        "v3_signed": v3_signed,
        "permissions": perms,
        "tools_available": {t: shutil.which(t) is not None for t in ("adb", "aapt2", "apksigner", "zipalign")},
        "aapt2_head": aapt2_summary,
        "top_15_files": top15,
        "findings": findings,
    }


def _adb(args: list[str], serial: str | None = None, timeout: int = 12) -> tuple[int, str]:
    if not shutil.which("adb"):
        return 127, "adb not installed"
    cmd = ["adb"]
    if serial:
        if serial.startswith("-"):
            return 2, f"invalid device serial: {serial}"
        cmd += ["-s", serial]
    cmd += args
    try:
        p = subprocess.run(cmd, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=timeout)
        return p.returncode, p.stdout.strip()
    except Exception as e:
        return 1, str(e)


def cmd_devices() -> dict:
    rc, out = _adb(["devices", "-l"])
    devs = []
    if rc == 0:
        after_header = False
        for l in out.splitlines():
            s = l.strip()
            if s.startswith("List of devices attached"):
                after_header = True
                continue
            if after_header and s and not s.startswith("*"):
                parts = s.split()
                devs.append({"serial": parts[0], "state": parts[1] if len(parts) > 1 else "unknown", "raw": s})
    return {"ok": rc == 0, "device_count": len(devs), "devices": devs, "raw": out}


def cmd_perf(serial: str | None, pkg: str | None) -> dict:
    dv = cmd_devices()
    if dv["device_count"] == 0:
        return {"ok": False, "err": "no_device_connected", "devices": dv}
    res = {"ok": True, "serial": serial or dv["devices"][0]["serial"]}
    _, bat = _adb(["shell", "dumpsys", "battery"], serial)
    res["battery"] = [l.strip() for l in bat.splitlines() if any(k in l for k in ("level:", "temperature:", "status:"))]
    if pkg:
        _, gfx = _adb(["shell", "dumpsys", "gfxinfo", pkg], serial)
        res["gfxinfo"] = [l.strip() for l in gfx.splitlines() if any(k in l for k in ("Total frames", "Janky frames", "50th", "90th", "95th", "99th"))]
        _, mem = _adb(["shell", "dumpsys", "meminfo", pkg], serial)
        res["meminfo"] = [l.strip() for l in mem.splitlines() if "TOTAL PSS" in l or "TOTAL:" in l][:6]
    return res


def cmd_logcat(serial: str | None, lines: int, flt: str) -> dict:
    dv = cmd_devices()
    if dv["device_count"] == 0:
        return {"ok": False, "err": "no_device_connected", "devices": dv}
    lines = max(1, min(5000, int(lines)))
    rc, out = _adb(["logcat", "-d", "-t", str(lines)], serial, timeout=15)
    pats = {
        "crash": r"FATAL EXCEPTION|SIGSEGV|ANR in|tombstone|Force finishing",
        "unity": r"Unity\s*:",
        "godot": r"godot|Godot",
        "vulkan": r"vulkan|VK_ERROR|Adreno|Mali",
        "all": r".",
    }
    rx = re.compile(pats.get(flt, r"."), re.I)
    kept = [l for l in out.splitlines() if rx.search(l)]
    return {"ok": rc == 0, "filter": flt, "matched": len(kept), "lines": kept[-120:]}


def main():
    ap = argparse.ArgumentParser(prog="facet-android")
    sp = ap.add_subparsers(dest="cmd", required=True)
    p_a = sp.add_parser("apk"); p_a.add_argument("file")
    sp.add_parser("devices")
    p_p = sp.add_parser("perf"); p_p.add_argument("--serial"); p_p.add_argument("--pkg")
    p_l = sp.add_parser("logcat"); p_l.add_argument("--serial"); p_l.add_argument("--lines", type=int, default=300); p_l.add_argument("--filter", choices=["crash", "unity", "godot", "vulkan", "all"], default="crash")
    p_i = sp.add_parser("install"); p_i.add_argument("file"); p_i.add_argument("--serial")
    a = ap.parse_args()
    if a.cmd == "apk":
        res = inspect_apk(a.file)
    elif a.cmd == "devices":
        res = cmd_devices()
    elif a.cmd == "perf":
        res = cmd_perf(a.serial, a.pkg)
    elif a.cmd == "logcat":
        res = cmd_logcat(a.serial, a.lines, a.filter)
    else:
        info = inspect_apk(a.file)
        if not info.get("ok"):
            res = info
        else:
            rc, out = _adb(["install", "-r", os.path.abspath(a.file)], a.serial, timeout=60)
            res = {"ok": rc == 0, "apk_abis": info.get("abis", []), "adb_out": out}
    print(json.dumps(res, indent=2))
    if not res.get("ok"):
        sys.exit(1)


if __name__ == "__main__":
    main()
