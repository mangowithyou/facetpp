#!/usr/bin/env python3
"""facet-game-opt — Universal PC Game Optimizer, Stutter Analyzer & Stubborn Bug Triager.
Works across RDR2 (system.xml), Unreal (GameUserSettings.ini / Engine.ini), Unity, Source,
DXVK (dxvk.conf), Proton/Wine/VKD3D/crash logs, MangoHud/PresentMon CSVs, Feral GameMode,
legacy Windows games, single-player mod conflicts, and screenshot parity checks.
Read-only by default; --write-optimized always creates a .bak backup first.
Never touches anti-cheat, DRM, or online game files.
"""
import argparse
import csv
import glob
import json
import math
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET


def _run(cmd: list[str], timeout: int = 6) -> tuple[int, str]:
    try:
        p = subprocess.run(cmd, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=timeout)
        return p.returncode, p.stdout.strip()
    except FileNotFoundError:
        return 127, "not_installed"
    except Exception as e:
        return 1, str(e)


def detect_sysinfo() -> dict:
    sys_name = platform.system()
    info = {
        "ok": True,
        "os": f"{sys_name} {platform.release()}",
        "cpu": platform.processor() or platform.machine() or "unknown",
        "cpu_cores": os.cpu_count() or 1,
        "ram_total_mb": 0,
        "ram_avail_mb": 0,
        "gpu": "unknown",
        "integrated_gpu": False,
        "vram_hint_mb": 0,
        "governor": "unknown",
        "vulkan_summary": [],
        "tools": {},
    }
    if sys_name == "Linux":
        try:
            with open("/proc/cpuinfo", encoding="utf-8", errors="replace") as f:
                for line in f:
                    if line.startswith("model name"):
                        info["cpu"] = line.split(":", 1)[1].strip()
                        break
            with open("/proc/meminfo", encoding="utf-8", errors="replace") as f:
                for line in f:
                    if line.startswith("MemTotal:"):
                        info["ram_total_mb"] = int(line.split()[1]) // 1024
                    elif line.startswith("MemAvailable:"):
                        info["ram_avail_mb"] = int(line.split()[1]) // 1024
        except OSError:
            pass
        gov_p = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"
        if os.path.exists(gov_p):
            try:
                with open(gov_p, encoding="utf-8", errors="ignore") as f:
                    info["governor"] = f.read().strip()
            except OSError:
                pass
        rc, lspci = _run(["lspci"])
        if rc == 0:
            g_lines = [l.strip() for l in lspci.splitlines() if re.search(r"VGA|3D|Display", l, re.I)]
            info["gpu"] = " | ".join(g_lines) or "unknown"
    elif sys_name == "Darwin":
        rc, m = _run(["sysctl", "-n", "machdep.cpu.brand_string"])
        if rc == 0 and m:
            info["cpu"] = m
        rc, mem = _run(["sysctl", "-n", "hw.memsize"])
        if rc == 0 and mem.isdigit():
            info["ram_total_mb"] = int(mem) // (1024 * 1024)
        rc, sp = _run(["system_profiler", "SPDisplaysDataType"], timeout=8)
        if rc == 0:
            for l in sp.splitlines():
                if "Chipset Model:" in l:
                    info["gpu"] = l.split(":", 1)[1].strip()
                    break
    elif sys_name == "Windows":
        info["cpu"] = os.environ.get("PROCESSOR_IDENTIFIER") or info["cpu"]
        rc, gpu = _run(["powershell", "-NoProfile", "-Command", "(Get-CimInstance Win32_VideoController | Select-Object -First 1 -ExpandProperty Name)"], timeout=8)
        if rc == 0 and gpu:
            info["gpu"] = gpu.splitlines()[0].strip()
        rc, mem = _run(["powershell", "-NoProfile", "-Command", "[int]((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory/1MB)"], timeout=8)
        if rc == 0 and mem.strip().isdigit():
            info["ram_total_mb"] = int(mem.strip())
    elif sys_name in ("FreeBSD", "OpenBSD", "NetBSD", "DragonFly"):
        rc, m = _run(["sysctl", "-n", "hw.model"])
        if rc == 0 and m:
            info["cpu"] = m
        rc, mem = _run(["sysctl", "-n", "hw.physmem"])
        if rc == 0 and mem.isdigit():
            info["ram_total_mb"] = int(mem) // (1024 * 1024)
        if sys_name in ("FreeBSD", "DragonFly"):
            rc, pc = _run(["pciconf", "-lv"])
            if rc == 0 and "vgapci" in pc:
                info["gpu"] = "PCI VGA device (pciconf)"
    txt = info["gpu"]
    has_dgpu = bool(re.search(r"RTX|GTX|Radeon RX|Arc A[0-9]|Arc B[0-9]", txt, re.I))
    has_igpu = bool(re.search(r"Intel|Iris|UHD|HD Graphics|Vega [0-9]|Radeon Graphics|Apple M", txt, re.I))
    info["integrated_gpu"] = has_igpu and not has_dgpu
    if info["integrated_gpu"] and info["ram_total_mb"] > 0:
        info["vram_hint_mb"] = min(4096, info["ram_total_mb"] // 3)
    for t in ("gamemoded", "gamemoderun", "mangohud", "gamescope", "vulkaninfo", "steam", "wine", "winetricks"):
        info["tools"][t] = shutil.which(t) is not None
    if info["tools"]["vulkaninfo"]:
        rc, vk = _run(["vulkaninfo", "--summary"], timeout=8)
        if rc == 0:
            for l in vk.splitlines():
                if any(k in l for k in ("deviceName", "driverName", "driverInfo", "apiVersion", "deviceType")):
                    info["vulkan_summary"].append(l.strip())
    return info


def diagnose_gamemode() -> dict:
    findings = []
    gm_bin = shutil.which("gamemoded")
    gm_run = shutil.which("gamemoderun")
    rc_s, status_out = _run(["gamemoded", "-s"]) if gm_bin else (127, "missing")
    rc_u, unit_out = _run(["systemctl", "--user", "is-active", "gamemoded"]) if shutil.which("systemctl") else (127, "missing")
    rc_env, ld_out = _run(["ldconfig", "-p"])
    has_64 = "libgamemodeauto.so.0" in ld_out if rc_env == 0 else False
    has_32 = bool(re.search(r"libgamemodeauto\.so\.0.*\(libc6(?!,x86-64)", ld_out)) if rc_env == 0 else False
    ini_paths = [p for p in ("/etc/gamemode.ini", os.path.expanduser("~/.config/gamemode.ini")) if os.path.exists(p)]
    gov = "unknown"
    try:
        with open("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor", encoding="utf-8", errors="ignore") as f:
            gov = f.read().strip()
    except OSError:
        pass
    groups = ""
    _, groups = _run(["id", "-Gn"])
    in_gm_group = "gamemode" in groups.split()

    if not gm_bin or not gm_run:
        findings.append({"sev": "P0", "issue": "gamemoded or gamemoderun is missing", "fix": "Install gamemode (and lib32-gamemode for 32-bit/Wine/Proton games)."})
    if rc_s != 0 and gm_bin:
        findings.append({"sev": "P1", "issue": f"gamemoded -s failed: {status_out}", "fix": "Start/enable daemon: systemctl --user enable --now gamemoded, or check journalctl --user -u gamemoded."})
    if gm_bin and "inactive" in status_out.lower():
        findings.append({"sev": "INFO", "issue": "gamemoded is idle right now (normal when no game is running).", "fix": "Verify while game runs using `gamemoderun %command%` in Steam launch options, then re-run `gamemoded -s`."})
    if rc_env == 0 and not has_64:
        findings.append({"sev": "P1", "issue": "libgamemodeauto.so.0 (64-bit) not found in ldconfig cache", "fix": "Reinstall gamemode package and run sudo ldconfig."})
    if rc_env == 0 and not has_32:
        findings.append({"sev": "P2", "issue": "32-bit libgamemodeauto.so.0 missing (breaks older 32-bit Proton/Wine games)", "fix": "Install lib32-gamemode (Arch) or gamemode:i386 (Debian/Ubuntu)."})
    if not ini_paths:
        findings.append({"sev": "P2", "issue": "No ~/.config/gamemode.ini or /etc/gamemode.ini found", "fix": "Optional: create ~/.config/gamemode.ini with desiredgov=performance, renice=10, inhibit_screensaver=1."})
    group_txt = ""
    try:
        with open("/etc/group", encoding="utf-8", errors="replace") as gf:
            group_txt = gf.read()
    except OSError:
        pass
    if not in_gm_group and "gamemode" in group_txt:
        findings.append({"sev": "P2", "issue": "Current user is not in the 'gamemode' group (renice/ioprio may fail with polkit errors)", "fix": "Run: sudo usermod -aG gamemode $USER (then re-login)."})
    if gov in ("powersave", "ondemand"):
        findings.append({"sev": "INFO", "issue": f"CPU governor is currently '{gov}' (expected on laptops when idle or using intel_pstate).", "fix": "Check GameMode switches EPP/governor while running; on intel_pstate EPP, check energy_performance_preference."})

    # Also check journal for recent gamemoded errors (read-only)
    j_errs = []
    if shutil.which("journalctl"):
        rc_j, j_out = _run(["journalctl", "--user", "-u", "gamemoded", "-n", "25", "--no-pager"], timeout=4)
        if rc_j == 0:
            for l in j_out.splitlines():
                if re.search(r"error|fail|denied|polkit|could not|renice", l, re.I):
                    j_errs.append(l.strip())
    if j_errs:
        findings.append({"sev": "P1", "issue": f"Recent gamemoded journal errors ({len(j_errs)})", "fix": "Inspect details below; usually polkit/renice group or missing intel_pstate permission.", "samples": j_errs[:5]})

    return {
        "ok": True,
        "installed": bool(gm_bin and gm_run),
        "status_cmd": status_out,
        "systemd_user": unit_out,
        "lib64": has_64,
        "lib32": has_32,
        "in_gamemode_group": in_gm_group,
        "governor": gov,
        "ini_files": ini_paths,
        "steam_launch_hint": "gamemoderun mangohud %command%",
        "findings": findings,
    }


RDR2_RULES = {
    "treeTessellation": ("false", "P0", "Tree tessellation tanks FPS up to 25-40% with tiny visual difference."),
    "waterPhysicsQuality": ("1", "P0", "Water physics above 1-2 kills CPU/GPU near rivers & rain for minimal gain."),
    "waterQuality": ("kSettingLevel_Medium", "P1", "Water Ultra is very heavy; Medium keeps solid reflections and cuts frame cost."),
    "volumetricQuality": ("kSettingLevel_Medium", "P1", "Volumetrics are one of RDR2's largest GPU consumers; Medium preserves fog mood."),
    "nearVolumetricQuality": ("kSettingLevel_Low", "P1", "Near volumetrics hit frame times hard in towns/forests."),
    "farVolumetricQuality": ("kSettingLevel_Medium", "P2", "Medium keeps horizon haze clean at much lower cost."),
    "volumetricRaymarchResolutionUnres": ("false", "P1", "Unresolved volumetric raymarch destroys GPU fillrate, especially on iGPU."),
    "reflectionQuality": ("kSettingLevel_Medium", "P1", "Ultra/High reflections cause big drops in Saint Denis & rain."),
    "reflectionMSAA": ("0", "P0", "Reflection MSAA multiplies memory bandwidth; keep 0."),
    "msaa": ("0", "P0", "Forward MSAA in RDR2 breaks grass/hair & ruins FPS; use TAA Medium or FSR2."),
    "lightingQuality": ("kSettingLevel_Medium", "P1", "High/Ultra lighting heavily penalizes night town scenes."),
    "grassLod": ("0.400000", "P1", "High grass LOD tanks performance in fields; 0.35-0.50 keeps lush look."),
    "shadowSoftShadows": ("kSettingLevel_Medium", "P2", "Soft shadows Ultra hurts fillrate; Medium looks natural."),
    "particleLightingQuality": ("kSettingLevel_Medium", "P2", "Lower particle lighting reduces explosion/smoke dips."),
    "asyncComputeEnabled": ("true", "P1", "Async compute generally improves Vulkan frame pacing on modern GPUs (test if driver stalls)."),
    "API": ("kSettingAPI_Vulkan", "P1", "Vulkan typically beats DX12 on Linux/Proton and avoids stutter spikes."),
    "taa": ("kSettingLevel_Medium", "P2", "TAA Medium balances shimmer vs blur (pair with sharpening ~0.3-0.5)."),
}

INI_RULES = {
    "r.VolumetricFog": ("0", "P1", "Unreal volumetric fog heavily hits iGPU/mid-range VRAM bandwidth."),
    "r.MotionBlurQuality": ("0", "P2", "Disabling motion blur boosts clarity and slightly trims post-FX cost."),
    "r.DepthOfFieldQuality": ("0", "P2", "Disabling DoF sharpens distant targets with minor FPS gain."),
    "sg.ShadowQuality": ("1", "P1", "Drop shadows from Ultra/Epic (3-4) to Medium (1) for big gains with clean contact."),
    "sg.GlobalIlluminationQuality": ("1", "P1", "Lumen/High GI destroys frame rate on iGPU/older GPUs."),
    "sg.ReflectionQuality": ("1", "P1", "Lower SSR/ray reflections to reduce wet-surface frame drops."),
    "sg.AntiAliasingQuality": ("2", "P2", "Keep TAA/TSR moderate instead of heavy supersampling."),
    "dxvk.enableAsync": ("True", "P2", "Reduces shader-compile stutter in older DX9/11 titles (note: DXVK-GPLAsync / single-player only)."),
    "dxvk.maxFrameRate": ("60", "P2", "Cap erratic FPS to flat 40/45/60 Hz for dramatically smoother frame pacing."),
}

ELDEN_RING_RULES = {
    "RaytracingQuality": ("DISABLE", "P0", "Ray Tracing in Elden Ring tanks FPS 40-65% and spikes VRAM/crashes on iGPUs & 8GB laptops."),
    "VolumetricEffectQuality": ("LOW", "P0", "Volumetrics are one of the heaviest DX12/VKD3D passes in Limgrave/Liurnia fog."),
    "GrassQuality": ("MEDIUM", "P1", "High/Maximum grass density heavily burdens CPU+fillrate in open fields."),
    "ShadowQuality": ("MEDIUM", "P1", "Medium preserves grounded character contact shadows at much lower cost."),
    "LightingQuality": ("MEDIUM", "P1", "Avoid High/Max point-light overhead in dungeons and boss arenas."),
    "GlobalIlluminationQuality": ("MEDIUM", "P1", "Medium GI keeps warm bounce lighting while cutting frame-time spikes."),
    "ReflectionQuality": ("LOW", "P1", "Reflections hit hard near water/rain; Low cuts bandwidth cleanly."),
    "SSAO": ("MEDIUM", "P2", "Medium SSAO keeps crevice depth without Ultra shader cost."),
    "DepthOfField": ("DISABLE", "P2", "Sharper distant bosses/horizons + slight fillrate gain."),
    "MotionBlur": ("DISABLE", "P2", "Cleaner dodge/parry readability + minor post-FX savings."),
    "EffectsQuality": ("MEDIUM", "P1", "Reduces particle overdraw drops during dragon breath / magic spam."),
    "ShaderQuality": ("MEDIUM", "P2", "Balances material fidelity with VKD3D shader cost on iGPU."),
    "WaterSurfaceQuality": ("LOW", "P2", "Lowers ocean/swamp pixel shader load."),
    "Antialiasing": ("HIGH", "P2", "Keep TAA/AA clean (LOW aliases grass harshly); pair with Gamescope FSR if needed."),
}

CYBERPUNK_RULES = {
    "RayTracing": ("false", "P0", "Path/Ray Tracing destroys iGPU/mid-range frame rates."),
    "RayTracedReflections": ("false", "P0", "Huge VRAM + RT core hit."),
    "RayTracedLighting": ("Off", "P0", "Heavy RT lighting pass."),
    "VolumetricFogResolution": ("Low", "P1", "Major Night City GPU bottleneck."),
    "VolumetricCloudsQuality": ("Medium", "P1", "Cuts sky raymarch overhead."),
    "ScreenSpaceReflectionsQuality": ("Low", "P1", "Wet streets spike hard above Low/Medium."),
    "AmbientOcclusion": ("Low", "P2", "Keeps contact grounding cheaply."),
    "CrowdDensity": ("Low", "P1", "Big CPU boost on U-suffix laptops in dense districts."),
    "ContactShadows": ("true", "P2", "Keep cheap contact shadows for crisp grounding."),
    "CascadedShadowsResolution": ("Medium", "P1", "Big GPU win with clean shadows."),
}

WITCHER3_RULES = {
    "HairWorksLevel": ("0", "P0", "NVIDIA HairWorks tanks FPS heavily on iGPU/non-RTX GPUs (0=Off)."),
    "HairWorksAALevel": ("0", "P1", "Eliminates HairWorks MSAA bandwidth spike."),
    "AllowMotionBlur": ("false", "P2", "Sharper combat readability."),
    "AllowBlur": ("false", "P2", "Removes soft fullscreen blur pass."),
    "AllowDOF": ("false", "P2", "Sharper distant views + minor GPU win."),
    "CascadeShadowQuality": ("1", "P1", "Lowers cascade shadow cost while keeping crisp contact shadows."),
    "FoliageDistanceScale": ("1.0", "P1", "High/Ultra foliage distance hits CPU+GPU hard in Velen/Skellige."),
    "GrassDensity": ("1200", "P1", "Cuts dense field overdraw without bare ground."),
    "SSAOEnabled": ("1", "P2", "Use cheaper SSAO rather than HBAO+ on integrated GPUs."),
}

KNOWN_STEAM_APPS = {
    "1245620": ("eldenring", "drive_c/users/steamuser/AppData/Roaming/EldenRing/GraphicsConfig.xml"),
    "1174180": ("rdr2", "drive_c/users/steamuser/Documents/Rockstar Games/Red Dead Redemption 2/Settings/system.xml"),
    "1091500": ("cyberpunk", "drive_c/users/steamuser/AppData/Local/CD Projekt Red/Cyberpunk 2077/UserSettings.json"),
    "374320": ("ds3", "drive_c/users/steamuser/AppData/Roaming/DarkSoulsIII/GraphicsConfig.xml"),
    "292030": ("witcher3", "drive_c/users/steamuser/Documents/The Witcher 3/user.settings"),
}


def analyze_config(path: str, game: str = "auto", write_out: str | None = None, profile: str = "balanced") -> dict:
    if not os.path.isfile(path):
        return {"ok": False, "err": f"file not found: {path}"}
    try:
        if os.path.getsize(path) > 32 * 1024 * 1024:
            return {"ok": False, "err": f"config file exceeds 32 MiB limit: {path}"}
        with open(path, "rb") as f:
            raw = f.read()
    except OSError as e:
        return {"ok": False, "err": f"cannot read config: {e}"}
    orig_enc = "utf-8"
    if raw.startswith((b"\xff\xfe", b"\xfe\xff")) or (b"\x00" in raw[:120] and len(raw) > 8):
        orig_enc = "utf-16"
    elif raw.startswith(b"\xef\xbb\xbf"):
        orig_enc = "utf-8-sig"
    txt = raw.decode(orig_enc, errors="replace")
    ext = os.path.splitext(path)[1].lower()
    sysinfo = detect_sysinfo()
    findings = []

    if game == "auto":
        tl = txt.lower()
        if "rage__fwui" in tl or "treetessellation" in tl or "ksettingapi_vulkan" in tl:
            game = "rdr2"
        elif "raytracingquality" in tl or ("volumetriceffectquality" in tl and ext == ".xml"):
            game = "eldenring"
        elif "darksoulsiii" in path.lower() or ("volumetriceffectquality" not in txt.lower() and "ssao" in txt.lower() and "depthoffield" in txt.lower() and ext == ".xml"):
            game = "ds3"
        elif ext == ".json" and ("RayTracedReflections" in txt or "VolumetricFogResolution" in txt):
            game = "cyberpunk"
        elif "HairWorksLevel" in txt or "FoliageDistanceScale" in txt or os.path.basename(path).lower() == "user.settings":
            game = "witcher3"
        elif ext == ".ini" and ("ScalabilityGroups" in txt or "sg." in txt or "r." in txt):
            game = "unreal"
        elif "dxvk" in os.path.basename(path).lower():
            game = "dxvk"
        elif ext == ".xml":
            game = "xml_generic"
        else:
            game = "ini_generic"

    changed = txt
    if ext == ".xml" or "<rage__fwuiSystemSettingsCollection>" in txt:
        if "<!ENTITY" in txt.upper():
            return {"ok": False, "err": "rejected XML containing <!ENTITY declaration (entity-expansion protection)", "file": path}
        try:
            root = ET.fromstring(txt)
        except ET.ParseError as e:
            return {"ok": False, "err": f"invalid XML: {e}", "file": path}
        base_rules = dict(RDR2_RULES) if game == "rdr2" else (dict(ELDEN_RING_RULES) if game in ("eldenring", "ds3") else {})
        if game in ("eldenring", "ds3") and profile == "max_fps":
            for k in ("GrassQuality", "ShadowQuality", "LightingQuality", "GlobalIlluminationQuality", "SSAO", "EffectsQuality", "ShaderQuality"):
                if k in base_rules:
                    base_rules[k] = ("LOW", base_rules[k][1], base_rules[k][2])
        rules = base_rules
        for elem in root.iter():
            tag = elem.tag.split("}")[-1]
            if tag in rules:
                target_val, sev, why = rules[tag]
                cur = elem.attrib.get("value", (elem.text or "").strip())
                if cur != "" and cur != target_val:
                    # Only flag heavy settings going higher/worse than recommended
                    skip = False
                    if tag in ("waterPhysicsQuality", "msaa", "reflectionMSAA"):
                        try:
                            skip = float(cur) <= float(target_val)
                        except ValueError:
                            pass
                    if tag == "grassLod":
                        try:
                            skip = float(cur) <= float(target_val) + 0.05
                        except ValueError:
                            pass
                    if tag in ("waterQuality", "volumetricQuality", "nearVolumetricQuality", "farVolumetricQuality",
                               "reflectionQuality", "lightingQuality", "shadowSoftShadows", "particleLightingQuality"):
                        order = {"kSettingLevel_Low": 0, "kSettingLevel_Medium": 1, "kSettingLevel_High": 2, "kSettingLevel_Ultra": 3}
                        if cur in order and target_val in order and order[cur] <= order[target_val]:
                            skip = True
                    if game in ("eldenring", "ds3"):
                        er_order = {"DISABLE": 0, "OFF": 0, "LOW": 1, "MEDIUM": 2, "HIGH": 3, "MAX": 4, "MAXIMUM": 4}
                        cu, tu = cur.upper(), target_val.upper()
                        if tag != "Antialiasing" and cu in er_order and tu in er_order and er_order[cu] <= er_order[tu]:
                            skip = True
                        if tag == "Antialiasing" and cu in er_order and tu in er_order and er_order[cu] == er_order[tu]:
                            skip = True
                    if not skip:
                        findings.append({"sev": sev, "key": tag, "current": cur, "recommended": target_val, "why": why})
                        if write_out:
                            if "value" in elem.attrib:
                                elem.attrib["value"] = target_val
                            else:
                                elem.text = target_val
            # Generic XML texture/shadow/msaa bloat checks
            if game == "xml_generic" and re.search(r"msaa|shadow|volumetric|ssao|raytrac", tag, re.I):
                cur = elem.attrib.get("value", (elem.text or "").strip())
                if cur.lower() in ("ultra", "4", "8", "true") and sysinfo["integrated_gpu"]:
                    findings.append({"sev": "P1", "key": tag, "current": cur, "recommended": "medium/off", "why": "Heavy GPU setting detected on integrated GPU."})
        # Check resolution vs iGPU
        if game == "rdr2" and sysinfo["integrated_gpu"]:
            w_el = root.find(".//screenWidth")
            h_el = root.find(".//screenHeight")
            if w_el is not None and h_el is not None:
                try:
                    w, h = int(w_el.attrib.get("value", "0")), int(h_el.attrib.get("value", "0"))
                    if w >= 1920 and h >= 1080:
                        findings.append({"sev": "P0", "key": "screenWidth/Height", "current": f"{w}x{h}", "recommended": "1280x720 or FSR2 Quality", "why": "Native 1080p in RDR2 is bandwidth-bound on integrated GPU; FSR2 Quality or 720p+CAS keeps sharp UI and doubles FPS."})
                except ValueError:
                    pass
        if game == "eldenring" and sysinfo["integrated_gpu"]:
            for w_tag, h_tag in (("Resolution-WindowScreenWidth", "Resolution-WindowScreenHeight"), ("Resolution-FullScreenWidth", "Resolution-FullScreenHeight")):
                wel, hel = root.find(f".//{w_tag}"), root.find(f".//{h_tag}")
                if wel is not None and hel is not None:
                    try:
                        w, h = int((wel.text or wel.attrib.get("value", "0")).strip()), int((hel.text or hel.attrib.get("value", "0")).strip())
                        if w >= 1920 and h >= 1080:
                            findings.append({"sev": "P0", "key": w_tag, "current": f"{w}x{h}", "recommended": "1280x720 + gamescope FSR", "why": "Native 1080p Elden Ring is fillrate/bandwidth bound on integrated Iris Xe; 720p upscaled via gamescope FSR dramatically boosts FPS & frame pacing."})
                            break
                    except ValueError:
                        pass
        if write_out:
            out_bytes = ET.tostring(root, encoding=orig_enc, xml_declaration=True)
            changed = out_bytes
        else:
            changed = b""
    elif ext == ".json" and game == "cyberpunk":
        try:
            data = json.loads(txt)
        except json.JSONDecodeError as e:
            return {"ok": False, "err": f"invalid JSON: {e}", "file": path}
        def walk_json(node):
            if isinstance(node, dict):
                if "name" in node and "value" in node and node["name"] in CYBERPUNK_RULES:
                    k = node["name"]
                    rec, sev, why = CYBERPUNK_RULES[k]
                    cur_s = str(node["value"]).lower() if isinstance(node["value"], bool) else str(node["value"])
                    if cur_s != rec:
                        findings.append({"sev": sev, "key": k, "current": node["value"], "recommended": rec, "why": why})
                        if write_out:
                            node["value"] = (rec == "true") if isinstance(node["value"], bool) else rec
                for v in node.values():
                    walk_json(v)
            elif isinstance(node, list):
                for v in node:
                    walk_json(v)
        walk_json(data)
        if write_out:
            changed = json.dumps(data, indent=2) + "\n"
    else:
        lines = txt.splitlines()
        new_lines = []
        seen_keys = set()
        active_rules = WITCHER3_RULES if game == "witcher3" else INI_RULES
        for line in lines:
            m = re.match(r"^\s*([A-Za-z0-9_.\-]+)\s*=\s*(.+?)\s*$", line)
            if m:
                k, v = m.group(1), m.group(2)
                seen_keys.add(k)
                if k in active_rules:
                    rec, sev, why = active_rules[k]
                    skip_ini = False
                    if game == "witcher3" and k in ("HairWorksLevel", "HairWorksAALevel", "CascadeShadowQuality", "FoliageDistanceScale", "GrassDensity"):
                        try:
                            skip_ini = float(v) <= float(rec)
                        except ValueError:
                            pass
                    if v != rec and not skip_ini:
                        findings.append({"sev": sev, "key": k, "current": v, "recommended": rec, "why": why})
                        new_lines.append(f"{k}={rec}")
                        continue
                if re.search(r"msaa|ssao|rtx|raytrac|shadowres|volumetric", k, re.I) and v.lower() in ("4", "8", "4096", "ultra", "true"):
                    findings.append({"sev": "P1", "key": k, "current": v, "recommended": "lower/medium", "why": "Heavy bandwidth/shadow setting detected."})
            new_lines.append(line)
        changed = "\n".join(new_lines) + "\n"

    wrote = None
    backup = None
    if write_out:
        out_abs = os.path.abspath(write_out)
        if os.path.isdir(out_abs):
            return {"ok": False, "err": f"output path is a directory: {out_abs}"}
        os.makedirs(os.path.dirname(out_abs) or ".", exist_ok=True)
        if os.path.exists(out_abs):
            backup = out_abs + ".bak"
            if not os.path.exists(backup):
                shutil.copy2(out_abs, backup)
        fd, tmp_abs = tempfile.mkstemp(dir=os.path.dirname(out_abs) or ".", prefix=".facet_cfg_")
        try:
            if isinstance(changed, bytes):
                with os.fdopen(fd, "wb") as f:
                    f.write(changed)
            else:
                with os.fdopen(fd, "w", encoding=orig_enc) as f:
                    f.write(changed)
            os.replace(tmp_abs, out_abs)
        except Exception:
            try:
                os.unlink(tmp_abs)
            except OSError:
                pass
            raise
        wrote = out_abs

    return {
        "ok": True,
        "file": path,
        "encoding": orig_enc,
        "profile": profile,
        "game": game,
        "integrated_gpu": sysinfo["integrated_gpu"],
        "gpu": sysinfo["gpu"],
        "finding_count": len(findings),
        "findings": findings,
        "wrote": wrote,
        "backup": backup,
    }


LOG_PATTERNS = [
    ("P0", "dma_remap_fail", r"Failed to DMA remap \d+ pages", "i915 IOMMU DMA remap stall (256 MiB host-visible heap). Add no_upload_hvv,no_gpu_upload_heap to VKD3D_CONFIG + vm.swappiness=80 + vm.compaction_proactiveness=20."),
    ("P0", "oom_kill", r"oom-killer|Out of memory: Killed process", "OOM kill detected. On memory-constrained Intel ANV systems, lower ANV_SYS_MEM_LIMIT (e.g., 34) and keep MGLRU min_ttl_ms=0."),
    ("P0", "wwise_affinity", r"MoWwiseMan\.cpp|SetThreadAffinityMask.*retval=0", "Wwise AK::IOThread crashed under CPU affinity masking — remove taskset and keep the unmodified game executable."),
    ("P0", "bwrap_ns", r"bwrap: No permissions to create a new namespace", "Bubblewrap lacks user-namespace permission. Ensure a setuid or properly configured bwrap binary precedes unprivileged builds in PATH / FLATPAK_BWRAP."),
    ("P0", "regulation_crash", r"0x6ffff73dcef9", "regulation.bin packing NULL-write fault. Repack with ZSTD level=15, window_log=16 (wdesc=0x30), write_content_size=False, and PKCS#7 padding."),
    ("P0", "vram_oom", r"VK_ERROR_OUT_OF_DEVICE_MEMORY|DXGI_ERROR_DEVICE_REMOVED|out of video memory", "VRAM exhausted. Lower texture/shadow/volumetric quality or set ANV_SYS_MEM_LIMIT=34 on low-RAM Intel Iris Xe systems."),
    ("P0", "gpu_hang", r"VK_ERROR_DEVICE_LOST|GPU hang|ERR_GFX_STATE|device lost|i915.*Resetting", "GPU driver hang/reset. Check dmesg -T, keep VKD3D_CONFIG='nodxr,no_descriptor_heap,single_queue,no_upload_hvv,no_gpu_upload_heap', or clear pipeline cache."),
    ("P0", "missing_dll", r"err:module:import_dll Library ([^\s]+)\s+not found|Module not found", "Missing Windows runtime DLL. Install matching vcrun/d3dx9/d3dcompiler_47/physx/xact via protontricks/winetricks."),
    ("P0", "vulkan_icd", r"err:vulkan:.*failed|Failed to create Vulkan instance|no Vulkan device", "Vulkan ICD/driver broken or missing 32-bit vulkan-intel/mesa-vulkan drivers."),
    ("P1", "split_lock", r"split lock detection", "Kernel split-lock penalty hurts FPS heavily — set kernel.split_lock_mitigate=0 during gameplay."),
    ("P1", "gamemode_preload", r"ERROR: ld\.so: object 'libgamemodeauto\.so\.0'.*cannot be preloaded", "32-bit or 64-bit libgamemodeauto.so.0 missing/wrong arch — install lib32-gamemode or drop LD_PRELOAD."),
    ("P1", "case_path", r"cannot open.*No such file|FileNotFoundException|err:file:.*not found", "Possible missing file or Linux case-sensitivity path mismatch in mod/old game."),
    ("P1", "audio_err", r"ALSA lib.*underrun|XAudio2.*fail|OpenAL.*fail|PULSE.*error", "Audio buffer underrun or missing xact/openal runtime. Try PULSE_LATENCY_MSEC=60."),
    ("P1", "crash_sig", r"Unhandled exception|Segmentation fault|SIGSEGV|STATUS_ACCESS_VIOLATION|Fatal error|ANR in", "Process crash / memory fault. Inspect stack frame right above/below; check LAA (>2GB RAM) for 32-bit old games or bad mods."),
    ("P1", "shader_stall", r"Compiling shader|pipeline cache.*miss|Stall.*shader|vkCreateGraphicsPipelines", "Shader compilation stutter detected. Enable Steam Shader Pre-Caching or wait for initial cache warm-up."),
    ("P2", "sync_mode", r"esync: up and running|fsync: up and running|ntsync", "Informational sync primitive status (fsync/ntsync generally lowers CPU overhead vs wineserver)."),
    ("P2", "vkd3d_dxvk", r"vkd3d-proton|DXVK version|d3d12_.*version", "Informational DX12/DX11 translation layer version detected."),
    ("INFO", "eac_notice", r"EasyAntiCheat|start_protected_game\.exe|EAC.*fail", "Anti-cheat detected (never bypass or inject into online sessions; inspect config/drivers/Proton runtime only)."),
    ("P2", "fixme_spam", r"fixme:", "Repeated Wine fixme lines (counted below; high counts often point to unimplemented MediaFoundation/DX/COM calls)."),
]


def analyze_log(path: str) -> dict:
    if not os.path.isfile(path):
        return {"ok": False, "err": f"log not found: {path}"}
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            lines = f.read().splitlines()
    except OSError as e:
        return {"ok": False, "err": f"cannot read log: {e}"}
    hits = []
    for sev, key, pat, fix in LOG_PATTERNS:
        rx = re.compile(pat, re.I)
        matches = []
        total_count = 0
        for idx, line in enumerate(lines, 1):
            if rx.search(line):
                total_count += 1
                cap = 3 if key == "fixme_spam" else 4
                if len(matches) < cap:
                    matches.append(f"L{idx}: {line[:180]}")
        if matches:
            if key == "fixme_spam" and total_count < 25:
                continue
            hits.append({"sev": sev, "kind": key, "count": total_count, "samples": matches, "fix": fix})
    return {"ok": True, "file": path, "total_lines": len(lines), "finding_count": len(hits), "findings": hits}


def _pct(vals: list[float], p: float) -> float:
    if not vals:
        return 0.0
    s = sorted(vals)
    i = min(len(s) - 1, max(0, int(round((p / 100.0) * (len(s) - 1)))))
    return s[i]


def analyze_csv(path: str) -> dict:
    if not os.path.isfile(path):
        return {"ok": False, "err": f"csv not found: {path}"}
    fts = []
    vrams = []
    rams = []
    cpus = []
    gpus = []
    try:
        f_ctx = open(path, encoding="utf-8", errors="replace")
    except OSError as e:
        return {"ok": False, "err": f"cannot read csv: {e}"}
    with f_ctx as f:
        # Skip MangoHud metadata preamble lines (os,cpu,gpu...) if present
        pos = f.tell()
        first = f.readline()
        if "os," in first.lower() and "fps" not in first.lower():
            _ = f.readline()  # metadata values line
        else:
            f.seek(pos)
        reader = csv.DictReader(f)
        for row in reader:
            kl = {k.strip().lower(): (v.strip() if v else "") for k, v in row.items() if k}
            ft_val = None
            for col in ("frametime", "msbetweenpresents", "frame_time_ms"):
                if col in kl and kl[col]:
                    try:
                        ft_val = float(kl[col])
                        break
                    except ValueError:
                        pass
            if ft_val is None and "fps" in kl and kl["fps"]:
                try:
                    fv = float(kl["fps"])
                    if math.isfinite(fv) and fv > 0.1:
                        ft_val = 1000.0 / fv
                except ValueError:
                    pass
            if ft_val is not None and math.isfinite(ft_val) and 0.0 < ft_val < 5000.0:
                fts.append(ft_val)
            for col, dst in (("vram", vrams), ("ram", rams), ("cpu", cpus), ("gpu", gpus)):
                if col in kl and kl[col]:
                    try:
                        val = float(kl[col])
                        if math.isfinite(val):
                            dst.append(val)
                    except ValueError:
                        pass
    if not fts:
        return {"ok": False, "err": "no frametime or fps columns parsed from CSV"}
    avg_ft = sum(fts) / len(fts)
    med = _pct(fts, 50)
    p95 = _pct(fts, 95)
    p99 = _pct(fts, 99)
    p999 = _pct(fts, 99.9)
    max_ft = max(fts)
    spikes = [i for i, v in enumerate(fts) if v > max(med * 2.0, 25.0)]
    stutter_pct = round(100.0 * len(spikes) / len(fts), 2)
    p95_fps = 1000.0 / max(p95, 1.0)
    rec_cap = next((c for c in (120, 90, 60, 45, 40, 30) if p95_fps >= c * 0.96), 30)
    bottleneck = "unknown"
    if gpus and cpus:
        ga = sum(gpus) / len(gpus)
        ca = sum(cpus) / len(cpus)
        if ga >= 90.0:
            bottleneck = "gpu_bound"
        elif ca >= 80.0 and ga < 80.0:
            bottleneck = "cpu_bound"
        else:
            bottleneck = "balanced_or_capped"
    ram_delta = round(rams[-1] - rams[0], 2) if len(rams) >= 20 else 0.0
    vram_delta = round(vrams[-1] - vrams[0], 2) if len(vrams) >= 20 else 0.0
    advice = []
    if p99 > avg_ft * 1.8:
        advice.append("Severe frame-time spikes (1% low far below average): cap FPS near median/p95 and check shader cache or VRAM spikes.")
    if vram_delta > 0.5:
        advice.append(f"VRAM climbed +{vram_delta} over capture — possible texture/VRAM leak or high streaming budget.")
    if ram_delta > 1.0:
        advice.append(f"RAM climbed +{ram_delta} over capture — inspect mods or streaming leaks.")
    if bottleneck == "gpu_bound":
        advice.append("GPU-bound: lower volumetrics, shadows, reflection/water quality, or enable FSR2/resolution scaling.")
    elif bottleneck == "cpu_bound":
        advice.append("CPU-bound: lower crowd/grass density, physics quality, draw distance, or close background processes / enable GameMode.")
    return {
        "ok": True,
        "samples": len(fts),
        "avg_fps": round(1000.0 / avg_ft, 2),
        "fps_1pct_low": round(1000.0 / p99, 2),
        "fps_0_1pct_low": round(1000.0 / p999, 2),
        "frametime_ms": {"p50": round(med, 2), "p95": round(p95, 2), "p99": round(p99, 2), "max": round(max_ft, 2)},
        "stutter_spikes": len(spikes),
        "stutter_pct": stutter_pct,
        "recommended_cap_fps": rec_cap,
        "bottleneck": bottleneck,
        "ram_delta": ram_delta,
        "vram_delta": vram_delta,
        "advice": advice,
    }


def scan_mods(mod_dir: str) -> dict:
    if not os.path.isdir(mod_dir):
        return {"ok": False, "err": f"directory not found: {mod_dir}"}
    by_lower: dict[str, list[str]] = {}
    bad_xml = []
    big_assets = []
    script_bloat = []
    file_count = 0
    for root, _, files in os.walk(mod_dir):
        for fn in files:
            file_count += 1
            fp = os.path.join(root, fn)
            rel = os.path.relpath(fp, mod_dir)
            key = rel.lower()
            by_lower.setdefault(key, []).append(rel)
            try:
                sz_mb = os.path.getsize(fp) / (1024 * 1024)
            except OSError:
                sz_mb = 0.0
            ext = os.path.splitext(fn)[1].lower()
            if ext in (".ytd", ".dds", ".png", ".tga", ".bmp", ".wav") and sz_mb >= 16.0:
                big_assets.append({"file": rel, "mb": round(sz_mb, 2)})
            if ext == ".xml":
                try:
                    with open(fp, "rb") as xf:
                        raw_x = xf.read()
                    if raw_x.startswith((b"\xff\xfe", b"\xfe\xff")) or (b"\x00" in raw_x[:120] and len(raw_x) > 8):
                        xtxt = raw_x.decode("utf-16", errors="replace")
                    elif raw_x.startswith(b"\xef\xbb\xbf"):
                        xtxt = raw_x.decode("utf-8-sig", errors="replace")
                    else:
                        xtxt = raw_x.decode("utf-8", errors="replace")
                    if "<!ENTITY" in xtxt.upper():
                        bad_xml.append({"file": rel, "err": "rejected <!ENTITY declaration (entity-expansion protection)"})
                    else:
                        ET.fromstring(xtxt)
                except (ET.ParseError, OSError) as e:
                    bad_xml.append({"file": rel, "err": str(e)})
            if ext in (".lua", ".js", ".cs"):
                try:
                    with open(fp, encoding="utf-8", errors="replace") as sf:
                        txt = sf.read()
                except OSError:
                    continue
                if re.search(r"Citizen\.Wait\(\s*0\s*\)|while\s+true\s+do[\s\S]{0,120}Wait\(0\)|(?:Update|FixedUpdate|LateUpdate)\(\)[\s\S]{0,160}GetComponent", txt):
                    script_bloat.append({"file": rel, "issue": "Tight 0ms/per-frame loop or uncached GetComponent in mod script"})
    case_collisions = [v for v in by_lower.values() if len(v) > 1]
    return {
        "ok": True,
        "mod_dir": mod_dir,
        "files_scanned": file_count,
        "case_collisions_linux": case_collisions,
        "bad_xml": bad_xml,
        "oversized_assets_mb16": big_assets,
        "script_bloat": script_bloat,
    }


def scan_legacy(path: str) -> dict:
    if not os.path.exists(path):
        return {"ok": False, "err": f"path not found: {path}"}
    entries = []
    if os.path.isdir(path):
        for root, _, files in os.walk(path):
            for fn in files:
                entries.append(fn.lower())
    else:
        entries.append(os.path.basename(path).lower())
    joined = set(entries)
    hints = []
    if any(x.startswith("d3dx9") or x == "d3d9.dll" for x in joined):
        hints.append({"issue": "Direct3D 9 / D3DX9 title", "fix": "Use DXVK (default in Proton) or install d3dx9 via winetricks; try d3d8/ddraw -> dgVoodoo2 if older."})
    if any("physx" in x for x in joined):
        hints.append({"issue": "Legacy PhysX DLLs", "fix": "Install physx runtime via winetricks/protontricks or disable hardware PhysX if frame drops occur."})
    if any("xaudio" in x or "xact" in x for x in joined):
        hints.append({"issue": "XAudio2 / XACT audio", "fix": "Install xact/faudio override; add PULSE_LATENCY_MSEC=60 if audio crackles."})
    if any("binkw32" in x or "wmv" in x for x in joined):
        hints.append({"issue": "Legacy FMV/cutscene codec (Bink/WMV)", "fix": "Use Proton-GE if intro videos show black screen/crash (MediaFoundation codecs)."})
    if any("openal" in x for x in joined):
        hints.append({"issue": "OpenAL audio", "fix": "Check openal32 DLL override or pipewire-alsa/openal-soft."})
    if not hints:
        hints.append({"issue": "No legacy DX9/PhysX/XACT DLL markers in scanned names", "fix": "Run with PROTON_LOG=1 %command% and pass the generated steam-*.log to `facet-game-opt log`."})
    hints.append({"issue": "Common 32-bit/old-game fixes", "fix": "Cap FPS to 60 (physics often breaks >60), check 4GB/LAA patch (single-player offline), or test `gamescope -W 1280 -H 720 -r 60 --` for fullscreen/scaling bugs."})
    return {"ok": True, "target": path, "files_seen": len(entries), "recommendations": hints}


def compare_screenshots(before_path: str, after_path: str) -> dict:
    try:
        import numpy as np
        from PIL import Image
    except ImportError:
        return {"ok": False, "err": "PIL + numpy required for PNG/JPG comparison"}
    try:
        with Image.open(before_path) as im_a:
            a = np.asarray(im_a.convert("RGB"), dtype=np.float32) / 255.0
        with Image.open(after_path) as im_b:
            b_im = im_b.convert("RGB")
            if b_im.size != (a.shape[1], a.shape[0]):
                b_im = b_im.resize((a.shape[1], a.shape[0]), Image.Resampling.BILINEAR)
            b = np.asarray(b_im, dtype=np.float32) / 255.0
    except (OSError, ValueError, SyntaxError) as e:
        return {"ok": False, "err": f"failed to open image: {e}"}
    mse = float(np.mean((a - b) ** 2))
    psnr = 99.0 if mse < 1e-10 else round(10.0 * math.log10(1.0 / mse), 2)
    la = 0.2126 * a[..., 0] + 0.7152 * a[..., 1] + 0.0722 * a[..., 2]
    lb = 0.2126 * b[..., 0] + 0.7152 * b[..., 1] + 0.0722 * b[..., 2]

    def lap_var(lum):
        if lum.shape[0] < 3 or lum.shape[1] < 3:
            return 0.0
        c = lum[1:-1, 1:-1]
        lap = -4 * c + lum[:-2, 1:-1] + lum[2:, 1:-1] + lum[1:-1, :-2] + lum[1:-1, 2:]
        return float(np.var(lap))

    sh_a = lap_var(la)
    sh_b = lap_var(lb)
    sharp_ratio = round(sh_b / max(sh_a, 1e-8), 3)
    diff_mask = np.max(np.abs(a - b), axis=2) > 0.04
    changed_pct = round(float(np.mean(diff_mask) * 100.0), 2)
    verdict = "near_identical" if psnr >= 35 and sharp_ratio >= 0.90 else ("noticeably_softer" if sharp_ratio < 0.85 else "visible_change")
    return {
        "ok": True,
        "before": before_path,
        "after": after_path,
        "mse": round(mse, 6),
        "psnr_db": psnr,
        "changed_pct": changed_pct,
        "sharpness_before": round(sh_a, 6),
        "sharpness_after": round(sh_b, 6),
        "sharpness_ratio": sharp_ratio,
        "shadow_crush_after_pct": round(float(np.mean(lb < 0.02) * 100.0), 2),
        "highlight_clip_after_pct": round(float(np.mean(lb > 0.98) * 100.0), 2),
        "verdict": verdict,
    }


def find_configs() -> dict:
    roots = [
        os.path.expanduser("~/.steam/steam/steamapps/compatdata"),
        os.path.expanduser("~/.local/share/Steam/steamapps/compatdata"),
        os.path.expanduser("~/.var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/compatdata"),
    ]
    found = []
    seen = set()
    for r in roots:
        if not os.path.isdir(r):
            continue
        for appid, (game, rel) in KNOWN_STEAM_APPS.items():
            cand = os.path.join(r, appid, "pfx", rel)
            real = os.path.realpath(cand)
            if os.path.exists(cand) and real not in seen:
                seen.add(real)
                found.append({"appid": appid, "game": game, "path": cand, "size_bytes": os.path.getsize(cand)})
    # Native Windows & macOS config locations
    direct = []
    if platform.system() == "Windows":
        up = os.path.expanduser("~")
        direct = [
            ("eldenring", os.path.join(os.environ.get("APPDATA", ""), "EldenRing", "GraphicsConfig.xml")),
            ("ds3", os.path.join(os.environ.get("APPDATA", ""), "DarkSoulsIII", "GraphicsConfig.xml")),
            ("rdr2", os.path.join(up, "Documents", "Rockstar Games", "Red Dead Redemption 2", "Settings", "system.xml")),
            ("cyberpunk", os.path.join(os.environ.get("LOCALAPPDATA", ""), "CD Projekt Red", "Cyberpunk 2077", "UserSettings.json")),
            ("witcher3", os.path.join(up, "Documents", "The Witcher 3", "user.settings")),
        ]
    elif platform.system() == "Darwin":
        direct = [
            ("witcher3", os.path.expanduser("~/Library/Application Support/The Witcher 3/user.settings")),
        ]
    for game, cand in direct:
        if cand and os.path.exists(cand):
            real = os.path.realpath(cand)
            if real not in seen:
                seen.add(real)
                found.append({"appid": "native", "game": game, "path": cand, "size_bytes": os.path.getsize(cand)})
    return {"ok": True, "searched_roots": [r for r in roots if os.path.isdir(r)], "found": found}


def build_launch_opts(game: str = "generic", target_fps: int = 60, fsr: bool = False) -> dict:
    si = detect_sysinfo()
    env = []
    wrappers = []
    notes = []
    if si["tools"]["gamemoderun"]:
        wrappers.append("gamemoderun")
    if si["tools"]["mangohud"]:
        env.append("MANGOHUD=1")
    if si["integrated_gpu"] and "intel" in si["gpu"].lower():
        if game in ("eldenring", "ds3"):
            env += [
                f"VKD3D_FRAME_RATE={max(1, min(60, target_fps))}",
                "VKD3D_FEATURE_LEVEL=12_0",
                'VKD3D_CONFIG="nodxr,no_descriptor_heap,single_queue,no_upload_hvv,no_gpu_upload_heap"',
                "VKD3D_SWAPCHAIN_LATENCY_FRAMES=2",
                "MESA_SHADER_CACHE_DISABLE=false",
                "MESA_SHADER_CACHE_MAX_SIZE=2G",
                "PROTON_USE_XALIA=0",
            ]
            notes.append("Intel ANV + VKD3D-Proton: no_descriptor_heap,single_queue prevents distant vertex stretching; no_upload_hvv,no_gpu_upload_heap avoids IOMMU DMA remap stalls.")
            notes.append("On 8 GB integrated-GPU laptops, test ANV_SYS_MEM_LIMIT=34 to prevent OOM kills under heavy DX12 scenes.")
            notes.append("Avoid CPU affinity masking (taskset) on titles using Wwise audio middleware.")
        else:
            env.append("ANV_QUEUE_THREAD_DISABLE=0")
            notes.append("Integrated GPUs share system RAM — consider 720p + FSR upscaling if memory-bandwidth bound.")
    elif "amd" in si["gpu"].lower() or "radeon" in si["gpu"].lower():
        env.append("RADV_PERFTEST=gpl")
        notes.append("AMD RADV: Graphics Pipeline Library (gpl) reduces shader compilation stutter.")
    if game == "rdr2":
        notes.append("RDR2: prefer Vulkan (kSettingAPI_Vulkan), msaa=0, treeTessellation=false, waterPhysicsQuality=1.")
    if game == "eldenring":
        notes.append(f"Elden Ring uses a 60 FPS cap; lock to stable {max(1, min(60, target_fps))} FPS (or 30/40 FPS) for even frame pacing.")
    if game == "dx9":
        env.append("DXVK_HUD=compiler")
        notes.append("Legacy DX9: use DXVK (Proton default); install d3dx9 via winetricks/protontricks only if missing DLLs appear.")
    if fsr and si["tools"]["gamescope"]:
        wrappers.append(f"gamescope -W 1280 -H 720 -r {target_fps} -F fsr --sharpness 4 -f --")
    line = " ".join(env + wrappers + ["%command%"])
    return {
        "ok": True,
        "game": game,
        "integrated_gpu": si["integrated_gpu"],
        "gpu": si["gpu"],
        "steam_launch_options": line,
        "safety_note": "Read-only env vars & wrappers only — never bypasses anti-cheat or modifies online memory.",
        "notes": notes,
    }


def audit_mem_tune() -> dict:
    def _rd(p: str) -> str | None:
        try:
            with open(p, encoding="utf-8", errors="ignore") as f:
                return f.read().strip()
        except OSError:
            return None

    targets = [
        ("vm.swappiness", "/proc/sys/vm/swappiness", "80", "P1", "On compressed zram swap, higher swappiness lets cold anon pages compress instead of evicting hot game asset caches."),
        ("vm.page-cluster", "/proc/sys/vm/page-cluster", "0", "P1", "Single-page swap-in for low-latency zram devices."),
        ("vm.watermark_scale_factor", "/proc/sys/vm/watermark_scale_factor", "150", "P2", "Proactive reclaim avoids direct-reclaim stalls."),
        ("vm.watermark_boost_factor", "/proc/sys/vm/watermark_boost_factor", "0", "P2", "Prevents unnecessary burst kswapd wakeups."),
        ("vm.vfs_cache_pressure", "/proc/sys/vm/vfs_cache_pressure", "150", "P2", "Reclaims dentry/inode cache faster on memory-constrained laptops."),
        ("vm.compaction_proactiveness", "/proc/sys/vm/compaction_proactiveness", "20", "P1", "Setting 0 can trigger IOMMU/DMA remap stalls on fragmented memory; keep ~20."),
        ("vm.dirty_ratio", "/proc/sys/vm/dirty_ratio", "10", "P2", "Reduces writeback stutter."),
        ("vm.dirty_background_ratio", "/proc/sys/vm/dirty_background_ratio", "5", "P2", "Starts background flush sooner."),
        ("kernel.split_lock_mitigate", "/proc/sys/kernel/split_lock_mitigate", "0", "P1", "Avoids heavy kernel split-lock throttling in Windows games."),
        ("kernel.sched_itmt_enabled", "/proc/sys/kernel/sched_itmt_enabled", "1", "P2", "Prefers fastest Intel P-cores."),
        ("mglru.min_ttl_ms", "/sys/kernel/mm/lru_gen/min_ttl_ms", "0", "P0", "High min_ttl_ms combined with large ANV_SYS_MEM_LIMIT can trigger OOM kills on 8 GB systems; keep 0."),
    ]
    current = {}
    findings = []
    for name, path, want, sev, why in targets:
        val = _rd(path)
        current[name] = val
        if val is not None and val != want:
            findings.append({"sev": sev, "key": name, "current": val, "recommended": want, "why": why})

    nvme = {}
    for d in sorted(glob.glob("/sys/block/nvme*n*")):
        dev = os.path.basename(d)
        sched = _rd(os.path.join(d, "queue/scheduler"))
        ra = _rd(os.path.join(d, "queue/read_ahead_kb"))
        nvme[dev] = {"scheduler": sched, "read_ahead_kb": ra}
        if sched and "[bfq]" in sched:
            findings.append({"sev": "P2", "key": f"{dev}/scheduler", "current": sched, "recommended": "none (read_ahead_kb=256 during play; restore bfq/128 on exit)", "why": "The BFQ I/O scheduler adds overhead on NVMe drives during game asset streaming."})
    return {"ok": True, "sysctl": current, "nvme": nvme, "finding_count": len(findings), "findings": findings}


def scan_shader_caches() -> dict:
    cands = [
        ("mesa_shader_cache", os.path.expanduser("~/.cache/mesa_shader_cache")),
        ("mesa_shader_cache_db", os.path.expanduser("~/.cache/mesa_shader_cache_db")),
        ("steam_shadercache", os.path.expanduser("~/.steam/steam/steamapps/shadercache")),
        ("nvidia_glcache", os.path.expanduser("~/.cache/nvidia/GLCache")),
        ("radv_fossilize", os.path.expanduser("~/.cache/radv_builtin_shaders")),
    ]
    if platform.system() == "Windows":
        la = os.environ.get("LOCALAPPDATA", "")
        cands += [
            ("d3d_cache", os.path.join(la, "D3DSCache")),
            ("nvidia_dxcache", os.path.join(la, "NVIDIA", "DXCache")),
            ("amd_dxcache", os.path.join(la, "AMD", "DxCache")),
            ("intel_shadercache", os.path.join(la, "Intel", "ShaderCache")),
        ]
    elif platform.system() == "Darwin":
        cands += [("macos_caches", os.path.expanduser("~/Library/Caches"))]
    rows = []
    total_mb = 0.0
    for label, path in cands:
        if os.path.isdir(path):
            sz = 0
            files = 0
            for root, _, fs in os.walk(path):
                for f in fs:
                    files += 1
                    try:
                        sz += os.path.getsize(os.path.join(root, f))
                    except OSError:
                        pass
            mb = round(sz / (1024 * 1024), 2)
            total_mb += mb
            rows.append({"name": label, "path": path, "files": files, "size_mb": mb})
    return {"ok": True, "total_mb": round(total_mb, 2), "caches": rows, "note": "Read-only scan — nothing deleted."}


def check_thermals() -> dict:
    if platform.system() != "Linux":
        return {
            "ok": True,
            "ac_online": None,
            "governor": "unknown",
            "peak_cpu_c": None,
            "zones_c": {},
            "findings": [{"sev": "INFO", "issue": f"Thermal/power sysfs check is Linux-only ({platform.system()} detected).", "fix": "Use `facet-clock-tune status` for OS-native power/thermal guidance."}],
        }

    def _rd(p: str) -> str | None:
        try:
            with open(p, encoding="utf-8", errors="ignore") as f:
                return f.read().strip()
        except OSError:
            return None

    zones = {}
    max_c: float | None = None
    for tz in sorted(glob.glob("/sys/class/thermal/thermal_zone*")):
        tt = _rd(os.path.join(tz, "type"))
        raw_t = _rd(os.path.join(tz, "temp"))
        if not tt or not raw_t:
            continue
        try:
            tv = int(raw_t) / 1000.0
            if 0 < tv < 130:
                zones[tt] = round(tv, 1)
                if any(k in tt.lower() for k in ("x86_pkg", "tcpu", "tctl", "core", "k10temp")):
                    max_c = max(max_c or 0.0, tv)
        except ValueError:
            pass
    for hw in sorted(glob.glob("/sys/class/hwmon/hwmon*")):
        hname = (_rd(os.path.join(hw, "name")) or "").lower()
        if not any(k in hname for k in ("coretemp", "k10temp", "zenpower", "cpu_thermal", "acpitz", "amdgpu")):
            continue
        for tinp in sorted(glob.glob(f"{hw}/temp*_input")):
            raw_t = _rd(tinp)
            if not raw_t:
                continue
            try:
                tv = int(raw_t) / 1000.0
                if not (0 < tv < 130):
                    continue
                lbl = _rd(tinp.replace("_input", "_label")) or os.path.basename(tinp).replace("_input", "")
                zones[f"{hname}:{lbl}"] = round(tv, 1)
                if any(k in hname for k in ("coretemp", "k10temp", "zenpower", "cpu_thermal")):
                    if any(k in lbl.lower() for k in ("package", "tctl", "tdie", "temp1")) or max_c is None:
                        max_c = max(max_c or 0.0, tv)
            except ValueError:
                pass
    online_files = glob.glob("/sys/class/power_supply/*/online")
    ac = any((_rd(p) == "1") for p in online_files) if online_files else None
    gov = _rd("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor") or "unknown"
    findings = []
    if max_c is not None and max_c >= 88:
        findings.append({"sev": "P0", "issue": f"CPU thermal throttling zone ({max_c:.1f}°C)!", "fix": "Cap FPS, lower PL1/volumetrics, elevate laptop or clean vents."})
    elif max_c is not None and max_c >= 78:
        findings.append({"sev": "P1", "issue": f"CPU running warm ({max_c:.1f}°C).", "fix": "Use ac_balanced in facet-clock-tune or cap FPS cleanly."})
    if not ac:
        findings.append({"sev": "INFO", "issue": "Running on battery (clocks/boosts may be throttled).", "fix": "Plug in AC/USB-PD for sustained gaming clocks."})
    return {"ok": True, "ac_online": ac, "governor": gov, "peak_cpu_c": round(max_c, 1) if max_c is not None else None, "zones_c": zones, "findings": findings}


def generate_html_report(out_path: str, config_file: str | None = None, game: str = "eldenring") -> dict:
    import html as _h
    si = detect_sysinfo()
    gm = diagnose_gamemode()
    th = check_thermals()
    sc = scan_shader_caches()
    fc = find_configs()
    lo = build_launch_opts(game=game, target_fps=60 if game != "eldenring" else 45, fsr=si["integrated_gpu"])
    cfg_res = analyze_config(config_file, game=game) if config_file and os.path.exists(config_file) else None

    def _rows(items: list[dict]) -> str:
        if not items:
            return "<tr><td colspan='3' style='color:#2ed573'>Clean — no issues found</td></tr>"
        out = []
        for it in items:
            sev = _h.escape(str(it.get("sev", "INFO")))
            col = "#ff4757" if sev in ("P0", "CRITICAL") else ("#f59e0b" if sev in ("P1", "HIGH") else "#38bdf8")
            what = _h.escape(str(it.get("issue") or it.get("key") or ""))
            if "current" in it and "recommended" in it:
                what += f" ({_h.escape(str(it['current']))} → {_h.escape(str(it['recommended']))})"
            fix = _h.escape(str(it.get("fix") or it.get("why") or ""))
            out.append(f"<tr><td><span style='color:{col};font-weight:700'>{sev}</span></td><td>{what}</td><td style='color:#9ea4b3'>{fix}</td></tr>")
        return "\n".join(out)

    cfg_html = ""
    if cfg_res and cfg_res.get("ok"):
        cfg_html = f"<div class='card'><h2>Config Audit ({_h.escape(cfg_res['game'])} · {_h.escape(cfg_res['encoding'])})</h2><table><tr><th>Sev</th><th>Setting</th><th>Why</th></tr>{_rows(cfg_res['findings'])}</table></div>"

    temp_val = th["peak_cpu_c"]
    temp_str = f"{temp_val} °C" if temp_val is not None else "N/A"
    temp_col = "#93a1b6" if temp_val is None else ("#ff4757" if temp_val >= 85 else "#2ed573")
    pwr_str = "AC" if th["ac_online"] is True else ("BAT" if th["ac_online"] is False else "N/A")
    doc = f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Facet++ Game Optimization Report</title>
<style>
body{{margin:0;padding:28px;background:#0a0d12;color:#f4f7fc;font-family:Inter,system-ui,sans-serif}}
h1{{margin:0 0 6px;font-size:22px}} .sub{{color:#93a1b6;margin-bottom:20px;font-size:13px}}
.grid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(210px,1fr));gap:14px;margin-bottom:18px}}
.kpi{{background:#131a24;border:1px solid #253142;border-radius:12px;padding:14px}}
.kpi .l{{color:#93a1b6;font-size:11px;text-transform:uppercase}} .kpi .v{{font-size:20px;font-weight:700;margin-top:6px;color:#38bdf8}}
.card{{background:#131a24;border:1px solid #253142;border-radius:12px;padding:16px;margin-bottom:14px}}
h2{{margin:0 0 10px;font-size:15px}} table{{width:100%;border-collapse:collapse;font-size:13px}}
td,th{{text-align:left;padding:8px 10px;border-bottom:1px solid #1f2937}} code{{display:block;background:#0b1220;padding:10px;border-radius:8px;color:#2ed573;overflow-x:auto}}
</style></head><body>
<h1>Facet++ PC Game Optimization Report</h1>
<div class="sub">{_h.escape(si['cpu'])} · {_h.escape(si['gpu'])}</div>
<div class="grid">
  <div class="kpi"><div class="l">RAM</div><div class="v">{si['ram_avail_mb']} / {si['ram_total_mb']} MB</div></div>
  <div class="kpi"><div class="l">CPU Temp</div><div class="v" style="color:{temp_col}">{temp_str}</div></div>
  <div class="kpi"><div class="l">Power / Gov</div><div class="v">{pwr_str} · {_h.escape(th['governor'])}</div></div>
  <div class="kpi"><div class="l">Shader Cache</div><div class="v">{sc['total_mb']} MB</div></div>
</div>
<div class="card"><h2>Recommended Steam Launch Options ({_h.escape(game)})</h2><code>{_h.escape(lo['steam_launch_options'])}</code></div>
{cfg_html}
<div class="card"><h2>Thermal Findings</h2><table><tr><th>Sev</th><th>Issue</th><th>Fix</th></tr>{_rows(th['findings'])}</table></div>
<div class="card"><h2>GameMode Findings</h2><table><tr><th>Sev</th><th>Issue</th><th>Fix</th></tr>{_rows(gm['findings'])}</table></div>
<div class="card"><h2>Discovered Steam Configs ({len(fc['found'])})</h2><pre style="color:#cbd5e1;font-size:12px">{_h.escape(json.dumps(fc['found'], indent=2))}</pre></div>
</body></html>"""
    os.makedirs(os.path.dirname(os.path.abspath(out_path)), exist_ok=True)
    with open(out_path, "w", encoding="utf-8") as f:
        f.write(doc)
    return {"ok": True, "html": os.path.abspath(out_path), "bytes": len(doc.encode("utf-8"))}


def main():
    ap = argparse.ArgumentParser(prog="facet-game-opt", description="Universal PC Game Optimizer & Bug Triager v2.0")
    sp = ap.add_subparsers(dest="cmd", required=True)
    sp.add_parser("sysinfo")
    sp.add_parser("gamemode")
    sp.add_parser("find-configs")
    sp.add_parser("shader-cache")
    sp.add_parser("thermals")
    sp.add_parser("mem-tune")
    p_lo = sp.add_parser("launch-opts")
    p_lo.add_argument("--game", default="generic", choices=["generic", "eldenring", "rdr2", "cyberpunk", "ds3", "witcher3", "dx9"])
    p_lo.add_argument("--fps", type=int, default=60)
    p_lo.add_argument("--fsr", action="store_true")
    p_cfg = sp.add_parser("config")
    p_cfg.add_argument("file")
    p_cfg.add_argument("--game", default="auto")
    p_cfg.add_argument("--profile", default="balanced", choices=["balanced", "max_fps", "quality"])
    p_cfg.add_argument("--write-optimized", default=None)
    p_log = sp.add_parser("log")
    p_log.add_argument("file")
    p_csv = sp.add_parser("csv")
    p_csv.add_argument("file")
    p_mods = sp.add_parser("mods")
    p_mods.add_argument("dir")
    p_leg = sp.add_parser("legacy")
    p_leg.add_argument("path")
    p_cmp = sp.add_parser("compare")
    p_cmp.add_argument("before")
    p_cmp.add_argument("after")
    p_aud = sp.add_parser("audit")
    p_aud.add_argument("config_file", nargs="?")
    p_aud.add_argument("--csv", dest="csv_file")
    p_aud.add_argument("--log", dest="log_file")
    p_aud.add_argument("--mods", dest="mod_dir")
    p_hr = sp.add_parser("html-report")
    p_hr.add_argument("-o", "--out", required=True)
    p_hr.add_argument("--config", default=None)
    p_hr.add_argument("--game", default="eldenring")

    a = ap.parse_args()
    if a.cmd == "sysinfo":
        res = detect_sysinfo()
    elif a.cmd == "gamemode":
        res = diagnose_gamemode()
    elif a.cmd == "find-configs":
        res = find_configs()
    elif a.cmd == "shader-cache":
        res = scan_shader_caches()
    elif a.cmd == "thermals":
        res = check_thermals()
    elif a.cmd == "mem-tune":
        res = audit_mem_tune()
    elif a.cmd == "launch-opts":
        res = build_launch_opts(a.game, a.fps, a.fsr)
    elif a.cmd == "config":
        res = analyze_config(a.file, a.game, a.write_optimized, a.profile)
    elif a.cmd == "log":
        res = analyze_log(a.file)
    elif a.cmd == "csv":
        res = analyze_csv(a.file)
    elif a.cmd == "mods":
        res = scan_mods(a.dir)
    elif a.cmd == "legacy":
        res = scan_legacy(a.path)
    elif a.cmd == "compare":
        res = compare_screenshots(a.before, a.after)
    elif a.cmd == "html-report":
        res = generate_html_report(a.out, a.config, a.game)
    else:
        res = {"ok": True, "sysinfo": detect_sysinfo(), "gamemode": diagnose_gamemode(), "thermals": check_thermals(), "shader_cache": scan_shader_caches()}
        if a.config_file:
            res["config"] = analyze_config(a.config_file)
        if a.csv_file:
            res["frametime"] = analyze_csv(a.csv_file)
        if a.log_file:
            res["log"] = analyze_log(a.log_file)
        if a.mod_dir:
            res["mods"] = scan_mods(a.mod_dir)
    print(json.dumps(res, indent=2))
    if not res.get("ok", True):
        sys.exit(1)


if __name__ == "__main__":
    main()
