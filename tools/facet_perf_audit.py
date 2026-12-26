#!/usr/bin/env python3
"""facet-perf-audit v0.2 — Static GPU, Audio, Asset & Shooting-Physics Auditor.
Auto-detects Godot 4 (project.godot) AND Unity (Assets/ + ProjectSettings/).
Also checks shooting games for real physics (shootable, movable, breakable RigidBody props).
"""
import json
import os
import re
import subprocess
import sys


def detect_gpu() -> dict:
    try:
        out = subprocess.check_output(["lspci"], text=True, stderr=subprocess.DEVNULL)
        lines = [l.strip() for l in out.splitlines() if re.search(r"VGA|3D|Display", l, re.I)]
        txt = " | ".join(lines)
        is_igpu = bool(re.search(r"Intel|Iris|UHD|HD Graphics|Vega [0-9]|Radeon Graphics", txt, re.I)) and not bool(
            re.search(r"RTX|GTX|Radeon RX|Arc A[0-9]|Arc B[0-9]", txt, re.I)
        )
        return {"gpu": txt or "unknown", "integrated": is_igpu}
    except Exception:
        return {"gpu": "unknown", "integrated": False}


def dir_size_mb(path: str) -> float:
    total = 0
    for root, _, files in os.walk(path):
        for fn in files:
            try:
                total += os.path.getsize(os.path.join(root, fn))
            except OSError:
                pass
    return round(total / (1024 * 1024), 2)


def _rd_text(path: str) -> str:
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:
        return ""


def _brace_delta(line: str) -> tuple[int, bool]:
    """Count net '{' - '}' ignoring double-quoted strings and // comments."""
    no_str = re.sub(r'"(?:\\.|[^"\\])*"', "", line)
    code = no_str.split("//", 1)[0]
    return code.count("{") - code.count("}"), ("}" in code)


def audit_godot(proj_dir: str, gpu_info: dict) -> dict:
    findings = []
    pg = os.path.join(proj_dir, "project.godot")
    renderer = "unknown"
    msaa = 0
    if os.path.exists(pg):
        txt = _rd_text(pg)
        m_r = re.search(r'renderer/rendering_method="([^"]+)"', txt)
        if m_r:
            renderer = m_r.group(1)
        m_m = re.search(r"anti_aliasing/quality/msaa_3d=(\d+)", txt)
        if m_m:
            msaa = int(m_m.group(1))
        if gpu_info["integrated"] and renderer == "forward_plus" and msaa >= 2:
            findings.append({
                "sev": "CRITICAL", "area": "gpu", "file": "project.godot",
                "issue": f"forward_plus + msaa_3d={msaa} (4x MSAA) on integrated GPU ({gpu_info['gpu']})",
                "fix": "Set msaa_3d=0 (or 1), scaling_3d/scale=0.80, or switch renderer to gl_compatibility / mobile.",
            })
        elif msaa >= 2:
            findings.append({
                "sev": "WARN", "area": "gpu", "file": "project.godot",
                "issue": f"msaa_3d={msaa} (4x MSAA) adds heavy bandwidth overhead.",
                "fix": "Drop to msaa_3d=0 or 1 and use FXAA/TAA or resolution scaling.",
            })

    omni_new = shadow_true = trimesh_calls = uncompressed_imports = 0
    shadow_sources = []
    heavy_fx = []
    audio_issues = []
    proc_prints = []
    has_shooting = False
    has_rigidbody = False
    has_breakable = False

    for root, dirs, files in os.walk(proj_dir):
        dirs[:] = [d for d in dirs if d != ".godot"]
        for fn in files:
            if fn.endswith(".import"):
                iraw = _rd_text(os.path.join(root, fn))
                if "importer=\"texture\"" in iraw and re.search(r"compress/mode\s*=\s*0\b", iraw):
                    uncompressed_imports += 1
                continue
            if fn.endswith(".tscn"):
                fp = os.path.join(root, fn)
                rel = os.path.relpath(fp, proj_dir)
                t_raw = _rd_text(fp)
                for i, line in enumerate(t_raw.splitlines(), 1):
                    s = line.strip()
                    if re.search(r"^shadow_enabled\s*=\s*true", s):
                        shadow_true += 1
                        shadow_sources.append(f"{rel}:{i}")
                    for tok in ("ssao_enabled = true", "ssil_enabled = true", "sdfgi_enabled = true", "volumetric_fog_enabled = true", "glow_enabled = true"):
                        if tok in s:
                            heavy_fx.append(f"{rel}:{i} ({tok})")
                continue
            if not fn.endswith(".gd"):
                continue
            fp = os.path.join(root, fn)
            rel = os.path.relpath(fp, proj_dir)
            raw = _rd_text(fp)
            if re.search(r"\b(shoot|fire|bullet|raycast|ammo|muzzle|gun|weapon)\b", raw, re.I):
                has_shooting = True
            if re.search(r"RigidBody3D|apply_impulse|apply_central_impulse", raw):
                has_rigidbody = True
            if re.search(r"shatter|break_prop|breakable|fracture|debris|explode", raw, re.I):
                has_breakable = True
            lines = raw.splitlines()
            in_proc = False
            proc_name = ""
            for i, line in enumerate(lines, 1):
                s = line.strip()
                if s.startswith("#"):
                    continue
                if s.startswith("func _process(") or s.startswith("func _physics_process("):
                    in_proc = True
                    proc_name = s.split("(")[0].replace("func ", "")
                elif s.startswith("func ") or s.startswith("static func "):
                    in_proc = False
                if in_proc and re.search(r"\bprint\s*\(", s):
                    proc_prints.append(f"{rel}:{i}")
                if "OmniLight3D.new()" in s or "SpotLight3D.new()" in s:
                    omni_new += 1
                if re.search(r"shadow_enabled\s*=\s*true", s):
                    shadow_true += 1
                    shadow_sources.append(f"{rel}:{i}")
                if "create_trimesh_collision()" in s:
                    trimesh_calls += 1
                for tok in ("ssao_enabled = true", "ssil_enabled = true", "sdfgi_enabled = true", "volumetric_fog_enabled = true", "glow_enabled = true"):
                    if tok in s:
                        heavy_fx.append(f"{rel}:{i} ({tok})")
                if in_proc and ".new()" in s and ("Material" in s or "Mesh" in s or "Texture" in s):
                    findings.append({
                        "sev": "HIGH", "area": "cpu_gc", "file": f"{rel}:{i}",
                        "issue": f"Per-frame resource allocation inside {proc_name}: {s}",
                        "fix": "Cache Material/Mesh once in _ready() and reuse/pool nodes.",
                    })
                m_sr = re.search(r"const\s+SR\s*:=\s*(\d+)", s)
                if m_sr and int(m_sr.group(1)) < 44100:
                    audio_issues.append(f"{rel}:{i} low sample rate {m_sr.group(1)} Hz (use 48000 Hz stereo)")
                if "wav.stereo = false" in s:
                    audio_issues.append(f"{rel}:{i} mono WAV output (prefer stereo + AudioStreamPlayer3D)")
                if 'bus = "Master"' in s and "AudioStreamPlayer" in "\n".join(lines[max(0, i - 4):i]):
                    audio_issues.append(f"{rel}:{i} audio routed to Master bus (add SFX/Ambience buses with Reverb & Limiter)")

    if shadow_true >= 3:
        findings.append({
            "sev": "CRITICAL", "area": "lighting", "file": ", ".join(shadow_sources[:4]) or "scripts/*.gd",
            "issue": f"{shadow_true} shadow_enabled=true lights detected (each OmniLight = 6 cubemap shadow passes/frame!).",
            "fix": "Keep shadows ON only for 1 key DirectionalLight3D; disable OmniLight3D shadows or bake LightmapGI.",
        })
    if omni_new >= 8:
        findings.append({
            "sev": "HIGH", "area": "lighting", "file": "scripts/*.gd",
            "issue": f"{omni_new} dynamic OmniLight3D/SpotLight3D spawns (overlapping ranges hurt fragment perf).",
            "fix": "Use 3-5 pooled local lights, tighten omni_range, or bake static lights.",
        })
    if heavy_fx:
        findings.append({
            "sev": "HIGH" if gpu_info["integrated"] else "WARN", "area": "post_fx", "file": ", ".join(heavy_fx[:4]),
            "issue": f"Heavy post-FX enabled ({len(heavy_fx)} flags): {', '.join(heavy_fx)}",
            "fix": "Disable SSAO/SSIL/SDFGI/volumetric fog on iGPU; keep Fog+ACES tonemap for mood.",
        })
    if trimesh_calls > 0:
        findings.append({
            "sev": "WARN", "area": "physics", "file": "scripts/*.gd",
            "issue": f"{trimesh_calls} create_trimesh_collision() call(s) (heavy vs BoxShape3D).",
            "fix": "Use primitive BoxShape3D/CapsuleShape3D colliders whenever possible.",
        })
    if proc_prints:
        findings.append({
            "sev": "WARN", "area": "cpu_gc", "file": proc_prints[0],
            "issue": f"{len(proc_prints)} print() call(s) inside _process/_physics_process ({', '.join(proc_prints[:4])}).",
            "fix": "Remove per-frame print() spam or gate behind a debug timer.",
        })
    if uncompressed_imports > 0:
        findings.append({
            "sev": "WARN", "area": "memory", "file": "*.import",
            "issue": f"{uncompressed_imports} texture .import file(s) using compress/mode=0 (uncompressed Lossless VRAM).",
            "fix": "Switch to VRAM Compressed (compress/mode=2, S3TC/BPTC/ETC2) for 3D albedo/normal/ORM textures.",
        })
    if has_shooting and (not has_rigidbody or not has_breakable):
        findings.append({
            "sev": "WARN", "area": "gameplay_physics", "file": "scripts/*.gd",
            "issue": f"Shooting cues detected (rigidbody={has_rigidbody}, breakable={has_breakable}) — props look static/unreactive!",
            "fix": "Add RigidBody3D movable/shootable props, apply_impulse() knockback, and destructible planks/crates/barrels (see scripts/templates/breakable_prop.gd).",
        })
    for ai in sorted(set(audio_issues)):
        findings.append({
            "sev": "WARN", "area": "audio", "file": ai.split(" ")[0], "issue": ai,
            "fix": "Generate 48kHz stereo SFX via facet-sfx-gen and use AudioStreamPlayer3D + SFX/Ambience buses.",
        })

    models_mb = dir_size_mb(os.path.join(proj_dir, "assets", "models")) if os.path.isdir(os.path.join(proj_dir, "assets", "models")) else 0.0
    if models_mb > 25.0:
        findings.append({
            "sev": "WARN", "area": "assets", "file": "assets/models/",
            "issue": f"assets/models/ is {models_mb} MB (large uncompressed textures stall iGPU VRAM).",
            "fix": "Enable VRAM Compressed (S3TC/BPTC) imports and cap prop textures at 512-1024px.",
        })

    return {
        "ok": True, "engine": "godot4", "project": proj_dir, "gpu": gpu_info,
        "renderer": renderer, "msaa_3d": msaa, "omni_spot_spawns": omni_new,
        "shadow_lights": shadow_true, "models_mb": models_mb,
        "shooting_physics": {"has_shooting": has_shooting, "has_rigidbody": has_rigidbody, "has_breakable": has_breakable},
        "finding_count": len(findings), "findings": findings,
    }


def audit_unity(proj_dir: str, gpu_info: dict) -> dict:
    findings = []
    cs_files = 0
    update_bad = []
    shadow_lights = 0
    mesh_colliders = 0
    resources_load = 0
    has_shooting = False
    has_rigidbody = False
    has_breakable = False

    qs = os.path.join(proj_dir, "ProjectSettings", "QualitySettings.asset")
    if os.path.exists(qs):
        qtxt = _rd_text(qs)
        m_aa = re.search(r"antiAliasing:\s*(\d+)", qtxt)
        if m_aa and int(m_aa.group(1)) >= 4 and gpu_info["integrated"]:
            findings.append({
                "sev": "HIGH", "area": "gpu", "file": "ProjectSettings/QualitySettings.asset",
                "issue": f"Unity MSAA={m_aa.group(1)}x on integrated GPU.",
                "fix": "Drop MSAA to 0 or 2x in URP Asset and use STP/FXAA/upscaling.",
            })
        m_plc = re.search(r"pixelLightCount:\s*(\d+)", qtxt)
        if m_plc and int(m_plc.group(1)) >= 6:
            findings.append({
                "sev": "WARN", "area": "lighting", "file": "ProjectSettings/QualitySettings.asset",
                "issue": f"pixelLightCount={m_plc.group(1)} multiplies forward shader passes.",
                "fix": "Set pixelLightCount=2-4 (or bake static lighting with Mixed/Baked lights).",
            })
        m_sc = re.search(r"shadowCascades:\s*(\d+)", qtxt)
        if m_sc and int(m_sc.group(1)) >= 4 and gpu_info["integrated"]:
            findings.append({
                "sev": "WARN", "area": "lighting", "file": "ProjectSettings/QualitySettings.asset",
                "issue": f"shadowCascades={m_sc.group(1)} on integrated GPU.",
                "fix": "Use 2 shadow cascades on iGPU/mobile for major shadow-map savings.",
            })
        if re.search(r"realtimeReflectionProbes:\s*1", qtxt) and gpu_info["integrated"]:
            findings.append({
                "sev": "HIGH", "area": "lighting", "file": "ProjectSettings/QualitySettings.asset",
                "issue": "realtimeReflectionProbes=1 renders cubemaps dynamically on integrated GPU.",
                "fix": "Disable realtime reflection probes and bake static ReflectionProbes.",
            })

    readable_tex = 0
    oversized_tex = 0

    for root, dirs, files in os.walk(proj_dir):
        dirs[:] = [d for d in dirs if d not in ("Library", "Temp", "Logs", "obj", ".git")]
        for fn in files:
            fp = os.path.join(root, fn)
            rel = os.path.relpath(fp, proj_dir)
            if fn.endswith(".cs"):
                cs_files += 1
                raw = _rd_text(fp)
                if re.search(r"\b(shoot\w*|fire\w*|bullet\w*|raycast\w*|ammo|weapon\w*|gun\w*|rifle|pistol|shotgun|smg|recoil)\b", raw, re.I):
                    has_shooting = True
                if re.search(r"\bRigidbody\b|AddForce|AddExplosionForce", raw):
                    has_rigidbody = True
                if re.search(r"Breakable|Fracture|Shatter|Debris|Explode", raw, re.I):
                    has_breakable = True
                if "Resources.Load" in raw:
                    resources_load += len(re.findall(r"Resources\.Load", raw))
                # Track Update / FixedUpdate / LateUpdate bodies conservatively by brace depth
                lines = raw.splitlines()
                in_upd = False
                depth = 0
                bad_pats = (
                    (r"GetComponent\s*<", "GetComponent<>() inside Update"),
                    (r"GameObject\.Find|FindObjectOfType|FindFirstObjectByType", "Scene Find inside Update"),
                    (r"Camera\.main", "Camera.main lookup inside Update (cache in Awake)"),
                    (r"\bInstantiate\s*\(", "Unpooled Instantiate() inside Update"),
                    (r"new\s+Material\s*\(", "Per-frame Material allocation inside Update"),
                    (r"\bDebug\.Log\s*\(", "Debug.Log() inside Update (GC + I/O stutter)"),
                )
                for i, l in enumerate(lines, 1):
                    s = l.strip()
                    if s.startswith("//"):
                        continue
                    if re.search(r"\b(void\s+Update|void\s+FixedUpdate|void\s+LateUpdate)\s*\(", s):
                        in_upd = True
                        depth, saw_close = _brace_delta(s)
                        if "{" in s:
                            body = s.split("{", 1)[1]
                            for bad, msg in bad_pats:
                                if re.search(bad, body):
                                    update_bad.append(f"{rel}:{i} {msg}")
                            if depth <= 0 and saw_close:
                                in_upd = False
                        continue
                    if in_upd:
                        dd, saw_close = _brace_delta(s)
                        depth += dd
                        for bad, msg in bad_pats:
                            if re.search(bad, s):
                                update_bad.append(f"{rel}:{i} {msg}")
                        if depth <= 0 and saw_close:
                            in_upd = False
            elif fn.endswith((".unity", ".prefab")):
                raw = _rd_text(fp)
                shadow_lights += len(re.findall(r"m_Shadows:[\s\S]{0,80}m_Type:\s*[12]", raw))
                mesh_colliders += len(re.findall(r"MeshCollider:[\s\S]{0,200}m_Convex:\s*0", raw))
            elif fn.endswith(".meta"):
                mraw = _rd_text(fp)
                if "TextureImporter:" in mraw:
                    if re.search(r"isReadable:\s*1", mraw):
                        readable_tex += 1
                    m_sz = re.search(r"maxTextureSize:\s*(\d+)", mraw)
                    if m_sz and int(m_sz.group(1)) >= 4096:
                        oversized_tex += 1

    if update_bad:
        findings.append({
            "sev": "CRITICAL", "area": "cpu_gc", "file": update_bad[0].split(" ")[0],
            "issue": f"{len(update_bad)} hot-loop C# anti-pattern(s): " + "; ".join(update_bad[:6]),
            "fix": "Cache components/Camera.main in Awake(), use object pools instead of Instantiate(), and reuse MaterialPropertyBlock.",
        })
    if shadow_lights >= 3:
        findings.append({
            "sev": "HIGH", "area": "lighting", "file": "*.unity/*.prefab",
            "issue": f"{shadow_lights} shadow-casting lights detected.",
            "fix": "Keep real-time shadows on 1 Directional Light; bake static Point/Spot lights.",
        })
    if mesh_colliders >= 4:
        findings.append({
            "sev": "WARN", "area": "physics", "file": "*.unity/*.prefab",
            "issue": f"{mesh_colliders} non-convex MeshCollider(s) found.",
            "fix": "Replace simple prop MeshColliders with BoxCollider/CapsuleCollider; enable Convex only on dynamic props.",
        })
    if resources_load > 0:
        findings.append({
            "sev": "WARN", "area": "assets", "file": "*.cs",
            "issue": f"{resources_load} Resources.Load call(s) (increases startup RAM & APK bloat).",
            "fix": "Prefer direct prefab references or Addressables.",
        })
    if readable_tex > 0:
        findings.append({
            "sev": "WARN", "area": "memory", "file": "*.meta",
            "issue": f"{readable_tex} texture(s) with isReadable=1 (duplicates full texture in CPU RAM!).",
            "fix": "Disable Read/Write Enabled unless CPU pixel access is strictly required.",
        })
    if oversized_tex > 0:
        findings.append({
            "sev": "WARN", "area": "memory", "file": "*.meta",
            "issue": f"{oversized_tex} texture(s) with maxTextureSize >= 4096.",
            "fix": "Cap prop textures to 1024-2048px with BC7/ASTC compression on iGPU/mobile.",
        })
    if has_shooting and (not has_rigidbody or not has_breakable):
        findings.append({
            "sev": "WARN", "area": "gameplay_physics", "file": "Assets/**/*.cs",
            "issue": f"Shooting cues detected (rigidbody={has_rigidbody}, breakable={has_breakable}) — props look static/frozen!",
            "fix": "Attach Rigidbody + BreakableProp.cs to crates, bottles, glass, planks & barrels for shootable/movable/breakable reactions.",
        })

    assets_mb = dir_size_mb(os.path.join(proj_dir, "Assets")) if os.path.isdir(os.path.join(proj_dir, "Assets")) else 0.0
    if assets_mb > 150.0:
        findings.append({
            "sev": "WARN", "area": "assets", "file": "Assets/",
            "issue": f"Assets/ is {assets_mb} MB — check uncompressed PNG/WAV bloat before PC/APK builds.",
            "fix": "Use BC7/ASTC texture compression and Vorbis/OGG audio.",
        })

    return {
        "ok": True, "engine": "unity", "project": proj_dir, "gpu": gpu_info,
        "cs_files": cs_files, "shadow_lights": shadow_lights, "non_convex_mesh_colliders": mesh_colliders,
        "assets_mb": assets_mb,
        "shooting_physics": {"has_shooting": has_shooting, "has_rigidbody": has_rigidbody, "has_breakable": has_breakable},
        "finding_count": len(findings), "findings": findings,
    }


def audit_unreal(proj_dir: str, uproj_file: str, gpu_info: dict) -> dict:
    findings = []
    engine_ver = "5"
    try:
        meta = json.loads(_rd_text(uproj_file))
        assoc = str(meta.get("EngineAssociation", "5"))
        engine_ver = "4" if assoc.startswith("4") else "5"
    except Exception:
        assoc = "unknown"

    cfg_dir = os.path.join(proj_dir, "Config")
    ini_files = []
    if os.path.isdir(cfg_dir):
        for fn in ("DefaultEngine.ini", "DefaultScalability.ini", "DefaultGameUserSettings.ini"):
            p = os.path.join(cfg_dir, fn)
            if os.path.exists(p):
                ini_files.append(p)
    ini_blob = "\n".join(_rd_text(p) for p in ini_files)

    ue_checks = [
        (r"r\.DynamicGlobalIlluminationMethod\s*=\s*1", "WARN", "gpu", "Lumen dynamic GI enabled (r.DynamicGlobalIlluminationMethod=1).", "Set 0 (None) or baked lightmaps on iGPU/low-end hardware."),
        (r"r\.Shadow\.Virtual\.Enable\s*=\s*1", "WARN", "gpu", "Virtual Shadow Maps enabled (heavy VRAM & GPU cost).", "Set r.Shadow.Virtual.Enable=0 and use classic CSM shadows for lean builds."),
        (r"r\.RayTracing\s*=\s*True", "CRITICAL", "gpu", "Hardware Ray Tracing enabled in DefaultEngine.ini.", "Disable r.RayTracing=False unless targeting RTX/RDNA3+ GPUs."),
        (r"r\.MotionBlurQuality\s*=\s*[2-9]", "INFO", "gpu", "High motion blur quality adds post-process cost.", "Consider r.MotionBlurQuality=0."),
        (r"r\.DepthOfFieldQuality\s*=\s*[2-9]", "INFO", "gpu", "High depth-of-field quality adds bokeh pass cost.", "Consider r.DepthOfFieldQuality=0 or 1."),
    ]
    for pat, sev, area, issue, fix in ue_checks:
        if re.search(pat, ini_blob, re.I):
            findings.append({"sev": sev, "area": area, "file": "Config/DefaultEngine.ini", "issue": issue, "fix": fix})
    if engine_ver == "5" and not re.search(r"r\.CreateShadersOnLoad\s*=\s*1", ini_blob, re.I):
        findings.append({"sev": "INFO", "area": "stutter", "file": "Config/DefaultEngine.ini", "issue": "r.CreateShadersOnLoad=1 not set (may cause runtime shader hitching).", "fix": "Add r.CreateShadersOnLoad=1 and r.ShaderPipelineCache.Enabled=1 under [/Script/Engine.RendererSettings]."})

    cpp_files = tick_enabled = tick_logs = tick_casts = 0
    has_shooting = has_physics = has_breakable = False
    src_dir = os.path.join(proj_dir, "Source")
    if os.path.isdir(src_dir):
        for root, _, files in os.walk(src_dir):
            for fn in files:
                if not fn.endswith((".cpp", ".h", ".hpp")):
                    continue
                cpp_files += 1
                raw = _rd_text(os.path.join(root, fn))
                if re.search(r"\b(Fire|Shoot|Bullet|LineTraceSingle|Ammo|Weapon|Muzzle)\b", raw):
                    has_shooting = True
                if re.search(r"SetSimulatePhysics\s*\(\s*true\s*\)|AddImpulse|AddRadialImpulse", raw):
                    has_physics = True
                if re.search(r"Breakable|Fracture|Debris|RadialDamage|UGeometryCollection", raw):
                    has_breakable = True
                in_tick = False
                tick_depth = 0
                for line in raw.splitlines():
                    s = line.strip()
                    if s.startswith("//"):
                        continue
                    if "PrimaryActorTick.bCanEverTick = true" in s:
                        tick_enabled += 1
                    if re.search(r"::Tick\s*\(", s) and not s.endswith(";"):
                        in_tick = True
                        tick_depth, _ = _brace_delta(s)
                        continue
                    if in_tick:
                        if "UE_LOG(" in s or "AddOnScreenDebugMessage" in s:
                            tick_logs += 1
                        if re.search(r"\bCast<", s):
                            tick_casts += 1
                        dd, saw_close = _brace_delta(s)
                        tick_depth += dd
                        if tick_depth <= 0 and saw_close:
                            in_tick = False
    if tick_enabled > 12:
        findings.append({"sev": "WARN", "area": "cpu", "file": "Source/**/*.cpp", "issue": f"{tick_enabled} actor(s) enable bCanEverTick = true.", "fix": "Disable Tick on static/event-driven actors or use timers/delegates."})
    if tick_logs > 0:
        findings.append({"sev": "WARN", "area": "cpu", "file": "Source/**/*.cpp", "issue": f"{tick_logs} log/on-screen debug call(s) inside ::Tick().", "fix": "Remove per-frame logging from Tick() before shipping."})
    if tick_casts > 0:
        findings.append({"sev": "INFO", "area": "cpu", "file": "Source/**/*.cpp", "issue": f"{tick_casts} dynamic Cast<> call(s) inside ::Tick().", "fix": "Cache typed pointers in BeginPlay()."})
    if has_shooting and (not has_physics or not has_breakable):
        findings.append({"sev": "WARN", "area": "gameplay_physics", "file": "Source/**/*", "issue": f"Shooter cues detected (physics={has_physics}, breakable={has_breakable}).", "fix": "Add SetSimulatePhysics(true) + AddImpulseAtLocation / BreakableProp.h template for reactive props."})

    content_dir = os.path.join(proj_dir, "Content")
    content_mb = dir_size_mb(content_dir) if os.path.isdir(content_dir) else 0.0
    return {
        "ok": True,
        "engine": f"unreal_ue{engine_ver}",
        "engine_association": assoc,
        "project": proj_dir,
        "uproject": os.path.basename(uproj_file),
        "gpu": gpu_info,
        "cpp_files": cpp_files,
        "ini_files": [os.path.basename(p) for p in ini_files],
        "content_mb": content_mb,
        "shooting_physics": {"has_shooting": has_shooting, "has_physics": has_physics, "has_breakable": has_breakable},
        "finding_count": len(findings),
        "findings": findings,
    }


def audit(proj_dir: str) -> dict:
    proj_dir = os.path.abspath(proj_dir)
    gpu_info = detect_gpu()
    try:
        uprojs = [fn for fn in os.listdir(proj_dir) if fn.endswith(".uproject")] if os.path.isdir(proj_dir) else []
    except OSError as e:
        return {"ok": False, "err": f"cannot read project directory '{proj_dir}': {e}"}
    if uprojs:
        return audit_unreal(proj_dir, os.path.join(proj_dir, uprojs[0]), gpu_info)
    if os.path.exists(os.path.join(proj_dir, "project.godot")):
        return audit_godot(proj_dir, gpu_info)
    if os.path.isdir(os.path.join(proj_dir, "Assets")) and (
        os.path.isdir(os.path.join(proj_dir, "ProjectSettings"))
        or any(fn.endswith(".cs") for _, _, fs in os.walk(os.path.join(proj_dir, "Assets")) for fn in fs)
    ):
        return audit_unity(proj_dir, gpu_info)
    return {"ok": False, "err": f"No Godot (project.godot), Unity (Assets/), or Unreal (.uproject) project detected at {proj_dir}"}


def main():
    if len(sys.argv) < 2:
        print("usage: facet-perf-audit <godot_unity_or_unreal_project_dir>", file=sys.stderr)
        sys.exit(2)
    res = audit(sys.argv[1])
    print(json.dumps(res, indent=2))
    if not res.get("ok"):
        sys.exit(1)


if __name__ == "__main__":
    main()
