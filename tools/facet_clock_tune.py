#!/usr/bin/env python3
"""facet-clock-tune — Cross-Platform AC/Battery CPU & GPU Power/Clock Tuner.

Supports:
  - Linux: Intel (`intel_pstate` + DRM iGPU), AMD (`amd-pstate` + `amdgpu`), generic `cpufreq`, dual-RAPL PL1/PL2 caps, thermal hysteresis, systemd/udev export.
  - macOS: read-only `pmset` / `sysctl` telemetry + `pmset` Low Power Mode AC/Battery recommendations.
  - Windows: read-only `powercfg` / CIM battery & CPU telemetry + AC/Battery power-plan commands (Balanced / Power Saver / High Performance).
  - FreeBSD / OpenBSD / NetBSD: read-only `sysctl` (`hw.acpi.acline`, `hw.acpi.battery.*`, `hw.perfpolicy`, `dev.cpu.0.freq`) + `powerd`/`apm` guidance.

Safety: AC-only overdrive, read-only by default on non-Linux OSes, never modifies voltages/MSRs or bypasses OS permissions.
"""
from __future__ import annotations

import argparse
import collections
import dataclasses
import datetime
import glob
import json
import math
import os
import platform
import re
import shlex
import shutil
import signal
import subprocess
import sys
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Optional


def _os_id() -> str:
    s = platform.system().lower()
    if s in ("linux", "darwin", "windows", "freebsd", "openbsd", "netbsd", "dragonfly", "sunos"):
        return "macos" if s == "darwin" else s
    return s or "unknown"


def _cmd_out(cmd: list[str], timeout: int = 5) -> str:
    try:
        p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, timeout=timeout)
        return p.stdout.strip() if p.returncode == 0 else ""
    except Exception:
        return ""


def _non_linux_status(os_id: str) -> dict:
    pwr: dict = {"ac_online": None, "battery_pct": None, "power_mode": "UNKNOWN", "source": os_id}
    cpu: dict = {"model": platform.processor() or platform.machine(), "cores": os.cpu_count() or 1}
    cmds: list[str] = []
    findings: list[dict] = []

    if os_id == "macos":
        cpu["model"] = _cmd_out(["sysctl", "-n", "machdep.cpu.brand_string"]) or _cmd_out(["sysctl", "-n", "hw.model"]) or cpu["model"]
        batt = _cmd_out(["pmset", "-g", "batt"])
        if batt:
            pwr["ac_online"] = "AC Power" in batt
            pwr["power_mode"] = "AC" if pwr["ac_online"] else "BATTERY"
            m = re.search(r"(\d+)%", batt)
            if m:
                pwr["battery_pct"] = int(m.group(1))
        therm = _cmd_out(["pmset", "-g", "therm"])
        settings = _cmd_out(["pmset", "-g", "custom"])
        low_pm = bool(re.search(r"\blowpowermode\s+1\b", settings, re.I))
        cpu["low_power_mode_active"] = low_pm
        if therm and "CPU_Speed_Limit" in therm:
            m = re.search(r"CPU_Speed_Limit\s*=\s*(\d+)", therm)
            if m and int(m.group(1)) < 100:
                findings.append({"sev": "P0", "area": "thermal", "issue": f"macOS CPU_Speed_Limit={m.group(1)}% (thermal throttling).", "fix": "Improve cooling/airflow and close heavy background tasks."})
        cmds = [
            "AC balanced/perf: sudo pmset -c lowpowermode 0",
            "Battery eco:      sudo pmset -b lowpowermode 1",
            "Live telemetry:   sudo powermetrics --samplers cpu_power,gpu_power -n 1",
        ]
    elif os_id == "windows":
        scheme = _cmd_out(["powercfg", "/getactivescheme"])
        cpu["active_power_scheme"] = scheme or "unknown"
        bat_json = _cmd_out(["powershell", "-NoProfile", "-Command", "Get-CimInstance Win32_Battery | Select-Object -First 1 BatteryStatus,EstimatedChargeRemaining | ConvertTo-Json -Compress"], timeout=8)
        if bat_json:
            try:
                bj = json.loads(bat_json)
                if isinstance(bj, dict):
                    pwr["battery_pct"] = bj.get("EstimatedChargeRemaining")
                    bs = bj.get("BatteryStatus")
                    pwr["ac_online"] = bs in (2, 6, 7, 8, 9) if bs is not None else None
                    if pwr["ac_online"] is not None:
                        pwr["power_mode"] = "AC" if pwr["ac_online"] else "BATTERY"
            except Exception:
                pass
        cmds = [
            "List schemes:     powercfg /list",
            "Balanced (stock): powercfg /setactive SCHEME_BALANCED",
            "Battery saver:    powercfg /setactive SCHEME_MAX",
            "AC performance:   powercfg /setactive SCHEME_MIN",
            "Battery report:   powercfg /batteryreport",
        ]
    elif os_id in ("openbsd", "freebsd", "netbsd", "dragonfly"):
        cpu["model"] = _cmd_out(["sysctl", "-n", "hw.model"]) or cpu["model"]
        ac = _cmd_out(["sysctl", "-n", "hw.acpi.acline"])
        if ac in ("0", "1"):
            pwr["ac_online"] = (ac == "1")
            pwr["power_mode"] = "AC" if pwr["ac_online"] else "BATTERY"
        bl = _cmd_out(["sysctl", "-n", "hw.acpi.battery.life"])
        if bl.isdigit():
            pwr["battery_pct"] = int(bl)
        if os_id == "openbsd":
            cpu["perfpolicy"] = _cmd_out(["sysctl", "-n", "hw.perfpolicy"]) or "unknown"
            cmds = [
                "AC high perf:   doas apm -H",
                "Auto scaling:   doas apm -A",
                "Battery low:    doas apm -L",
            ]
        elif os_id in ("freebsd", "dragonfly"):
            cpu["freq_mhz"] = _cmd_out(["sysctl", "-n", "dev.cpu.0.freq"]) or "unknown"
            cpu["freq_levels"] = _cmd_out(["sysctl", "-n", "dev.cpu.0.freq_levels"]) or "unknown"
            cpu["temp"] = _cmd_out(["sysctl", "-n", "dev.cpu.0.temperature"]) or "unknown"
            cmds = [
                "Adaptive AC/BAT daemon: sysrc powerd_enable=YES powerd_flags='-a hiadaptive -b adaptive'",
                "Start powerd:           service powerd start",
            ]
        else:
            cmds = ["Inspect cpufreq/estd: sysctl -a | grep -iE 'cpu|freq|temp|acpi'"]

    if pwr["ac_online"] is False:
        rec = "bat_balanced"
    elif pwr["ac_online"] is True:
        rec = "ac_performance"
    else:
        rec = "balanced"
    return {
        "ok": True,
        "platform": os_id,
        "mode": "cross_platform_advisory",
        "power": pwr,
        "cpu": cpu,
        "recommended_profile": rec,
        "commands": cmds,
        "finding_count": len(findings),
        "findings": findings,
        "note": "Read-only inspection on non-Linux OSes. Run the listed OS-native commands explicitly if you want to switch power modes.",
    }


def _read_text(path: Path | str) -> Optional[str]:
    try:
        return Path(path).read_text(encoding="utf-8", errors="ignore").strip()
    except OSError:
        return None


def _read_int(path: Path | str) -> Optional[int]:
    t = _read_text(path)
    if t is None:
        return None
    try:
        return int(t)
    except ValueError:
        return None


def _write_sysfs(path: str, val: str, dry_run: bool) -> dict:
    p = Path(path)
    if not p.exists():
        return {"path": path, "value": val, "status": "missing"}
    if dry_run:
        return {"path": path, "value": val, "status": "dry_run", "writable": os.access(path, os.W_OK)}
    if not os.access(path, os.W_OK):
        return {"path": path, "value": val, "status": "permission_denied"}
    try:
        p.write_text(str(val) + "\n", encoding="utf-8")
        return {"path": path, "value": val, "status": "applied"}
    except OSError as e:
        return {"path": path, "value": val, "status": f"error:{e.errno}"}


@dataclass
class ProfileSpec:
    name: str
    mode: str  # "ac" or "bat"
    label: str
    description: str
    governor: str
    epp: str
    turbo_on: bool
    hwp_dynamic_boost: int
    min_perf_pct: int
    max_perf_pct: int
    core_max_pct: int
    gpu_max_ratio: float
    gpu_dpm_level: str  # AMDGPU: "auto" | "high" | "low"
    pl1_ratio: Optional[float]  # multiplier of detected base PL1 (e.g. 1.0 stock, 1.35 boost, 0.75 eco)
    pl2_cap_ratio: Optional[float]  # fraction of detected PL2 (e.g. 0.65 prevents thermal yo-yo)
    perf_bias: Optional[int]
    slpc_ignore_eff_freq: Optional[int]


PROFILES: dict[str, ProfileSpec] = {
    "ac_performance": ProfileSpec(
        name="ac_performance",
        mode="ac",
        label="AC Performance (Thermally Balanced)",
        description="Charging only: balanced-performance EPP, moderate PL1 uplift, capped PL2 burst ceiling to reduce thermal throttling, full GPU boost.",
        governor="powersave",
        epp="balance_performance",
        turbo_on=True,
        hwp_dynamic_boost=1,
        min_perf_pct=15,
        max_perf_pct=100,
        core_max_pct=100,
        gpu_max_ratio=1.0,
        gpu_dpm_level="high",
        pl1_ratio=1.35,
        pl2_cap_ratio=0.65,
        perf_bias=4,
        slpc_ignore_eff_freq=1,
    ),
    "ac_turbo": ProfileSpec(
        name="ac_turbo",
        mode="ac",
        label="AC Turbo (Max Sustained)",
        description="Charging only: performance governor/EPP with thermal hysteresis fallback and optional PL2 cap.",
        governor="performance",
        epp="performance",
        turbo_on=True,
        hwp_dynamic_boost=1,
        min_perf_pct=25,
        max_perf_pct=100,
        core_max_pct=100,
        gpu_max_ratio=1.0,
        gpu_dpm_level="high",
        pl1_ratio=1.50,
        pl2_cap_ratio=0.75,
        perf_bias=2,
        slpc_ignore_eff_freq=1,
    ),
    "ac_balanced": ProfileSpec(
        name="ac_balanced",
        mode="ac",
        label="AC Balanced (Cool / Fallback)",
        description="Charging or thermal-stepdown target: stock power limits, balanced EPP, full adaptive clocks.",
        governor="powersave",
        epp="balance_performance",
        turbo_on=True,
        hwp_dynamic_boost=1,
        min_perf_pct=10,
        max_perf_pct=100,
        core_max_pct=100,
        gpu_max_ratio=1.0,
        gpu_dpm_level="auto",
        pl1_ratio=1.0,
        pl2_cap_ratio=0.75,
        perf_bias=6,
        slpc_ignore_eff_freq=0,
    ),
    "bat_balanced": ProfileSpec(
        name="bat_balanced",
        mode="bat",
        label="Battery Balanced (Stock)",
        description="Unplugged: stock PL1/PL2 limits, balance_power EPP, adaptive CPU & GPU clocks.",
        governor="powersave",
        epp="balance_power",
        turbo_on=True,
        hwp_dynamic_boost=0,
        min_perf_pct=10,
        max_perf_pct=90,
        core_max_pct=90,
        gpu_max_ratio=0.80,
        gpu_dpm_level="auto",
        pl1_ratio=1.0,
        pl2_cap_ratio=1.0,
        perf_bias=7,
        slpc_ignore_eff_freq=0,
    ),
    "bat_eco": ProfileSpec(
        name="bat_eco",
        mode="bat",
        label="Battery Eco (Max Runtime)",
        description="Unplugged max runtime: power EPP, turbo disabled where supported, lowered PL1 & GPU ceiling.",
        governor="powersave",
        epp="power",
        turbo_on=False,
        hwp_dynamic_boost=0,
        min_perf_pct=10,
        max_perf_pct=65,
        core_max_pct=65,
        gpu_max_ratio=0.55,
        gpu_dpm_level="low",
        pl1_ratio=0.70,
        pl2_cap_ratio=1.0,
        perf_bias=15,
        slpc_ignore_eff_freq=0,
    ),
}


@dataclass
class Topology:
    cpu_model: str = "unknown"
    vendor: str = "generic"  # "intel" | "amd" | "generic"
    driver: str = "unknown"
    avail_govs: list[str] = field(default_factory=list)
    avail_epps: list[str] = field(default_factory=list)
    pcore_ids: list[int] = field(default_factory=list)
    ecore_ids: list[int] = field(default_factory=list)
    pcore_hw_min_khz: int = 400000
    pcore_hw_max_khz: int = 3500000
    ecore_hw_min_khz: int = 400000
    ecore_hw_max_khz: int = 2500000
    gpu_vendor: str = "none"  # "intel" | "amd" | "none"
    drm_card: Optional[str] = None
    igpu_rpn: int = 100
    igpu_rp1: int = 300
    igpu_rp0: int = 1000
    has_intel_pstate: bool = False
    has_amd_boost: bool = False
    rapl_paths: list[str] = field(default_factory=list)
    rapl_pl1_w: float = 0.0
    rapl_pl2_w: float = 0.0
    is_root: bool = False


def detect_topology() -> Topology:
    topo = Topology(is_root=(os.geteuid() == 0))
    cpuinfo = _read_text("/proc/cpuinfo") or ""
    for line in cpuinfo.splitlines():
        if line.startswith("model name"):
            topo.cpu_model = line.split(":", 1)[1].strip()
            break
    low = topo.cpu_model.lower()
    if "intel" in low:
        topo.vendor = "intel"
    elif "amd" in low or "ryzen" in low:
        topo.vendor = "amd"

    topo.driver = _read_text("/sys/devices/system/cpu/cpu0/cpufreq/scaling_driver") or "unknown"
    topo.avail_govs = (_read_text("/sys/devices/system/cpu/cpu0/cpufreq/scaling_available_governors") or "").split()
    topo.avail_epps = (_read_text("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_available_preferences") or "").split()
    topo.has_intel_pstate = Path("/sys/devices/system/cpu/intel_pstate").is_dir()
    topo.has_amd_boost = Path("/sys/devices/system/cpu/cpufreq/boost").exists()

    cpu_max: list[tuple[int, int, int]] = []
    for p in glob.glob("/sys/devices/system/cpu/cpu[0-9]*/cpufreq/cpuinfo_max_freq"):
        m = re.search(r"cpu(\d+)", p)
        if not m:
            continue
        cid = int(m.group(1))
        mx = _read_int(p) or 0
        mn = _read_int(p.replace("cpuinfo_max_freq", "cpuinfo_min_freq")) or 400000
        cpu_max.append((cid, mn, mx))
    cpu_max.sort()
    if cpu_max:
        hi = max(x[2] for x in cpu_max)
        lo = min(x[2] for x in cpu_max)
        if hi > lo + 200_000:
            topo.pcore_ids = [c for c, _, mx in cpu_max if mx >= hi - 150_000]
            topo.ecore_ids = [c for c, _, mx in cpu_max if mx < hi - 150_000]
            topo.pcore_hw_min_khz = min(mn for c, mn, _ in cpu_max if c in topo.pcore_ids)
            topo.pcore_hw_max_khz = max(mx for c, _, mx in cpu_max if c in topo.pcore_ids)
            topo.ecore_hw_min_khz = min(mn for c, mn, _ in cpu_max if c in topo.ecore_ids)
            topo.ecore_hw_max_khz = max(mx for c, _, mx in cpu_max if c in topo.ecore_ids)
        else:
            topo.pcore_ids = [c for c, _, _ in cpu_max]
            topo.pcore_hw_min_khz = min(mn for _, mn, _ in cpu_max)
            topo.pcore_hw_max_khz = hi
            topo.ecore_hw_min_khz = topo.pcore_hw_min_khz
            topo.ecore_hw_max_khz = hi

    for card in sorted(glob.glob("/sys/class/drm/card[0-9]*")):
        if "-" in os.path.basename(card):
            continue
        if Path(card, "gt_RP0_freq_mhz").exists() or Path(card, "gt/gt0/rps_RP0_freq_mhz").exists():
            topo.gpu_vendor = "intel"
            topo.drm_card = card
            topo.igpu_rpn = _read_int(Path(card, "gt_RPn_freq_mhz")) or _read_int(Path(card, "gt/gt0/rps_RPn_freq_mhz")) or 100
            topo.igpu_rp1 = _read_int(Path(card, "gt_RP1_freq_mhz")) or _read_int(Path(card, "gt/gt0/rps_RP1_freq_mhz")) or 300
            topo.igpu_rp0 = _read_int(Path(card, "gt_RP0_freq_mhz")) or _read_int(Path(card, "gt/gt0/rps_RP0_freq_mhz")) or 1000
            break
        if Path(card, "device/power_dpm_force_performance_level").exists():
            topo.gpu_vendor = "amd"
            topo.drm_card = card
            break

    for rp in ("/sys/class/powercap/intel-rapl:0", "/sys/class/powercap/intel-rapl-mmio:0"):
        if Path(rp, "constraint_0_power_limit_uw").exists():
            topo.rapl_paths.append(rp)
    if topo.rapl_paths:
        rp0 = Path(topo.rapl_paths[0])
        topo.rapl_pl1_w = round((_read_int(rp0 / "constraint_0_power_limit_uw") or 0) / 1e6, 1)
        topo.rapl_pl2_w = round((_read_int(rp0 / "constraint_1_power_limit_uw") or 0) / 1e6, 1)
    return topo


def read_power_state() -> dict:
    ac_online = False
    usb_pd_v = 0.0
    bat_cap = 100
    bat_status = "Unknown"
    bat_watts = 0.0
    ps_root = Path("/sys/class/power_supply")
    if ps_root.is_dir():
        for p in sorted(ps_root.iterdir()):
            ptype = (_read_text(p / "type") or "").lower()
            status = _read_text(p / "status") or ""
            online = _read_int(p / "online") == 1
            if ptype == "mains" and online:
                ac_online = True
            if ptype == "usb" and (online or status.lower() == "charging"):
                ac_online = True
                v = (_read_int(p / "voltage_now") or 0) / 1e6
                usb_pd_v = max(usb_pd_v, round(v, 2))
            if ptype == "battery":
                c = _read_int(p / "capacity")
                if c is not None:
                    bat_cap = c
                bat_status = status or bat_status
                pw = abs(_read_int(p / "power_now") or 0)
                bv = abs(_read_int(p / "voltage_now") or 0)
                ci = abs(_read_int(p / "current_now") or 0)
                bat_watts = round(pw / 1e6, 1) if pw else round((bv * ci) / 1e12, 1)
    return {
        "ac_online": ac_online,
        "charging": ac_online and (bat_status.lower() == "charging" or bat_cap < 100),
        "battery_pct": bat_cap,
        "battery_status": bat_status,
        "battery_watts": bat_watts,
        "charger_v": usb_pd_v,
        "power_mode": "AC" if ac_online else "BATTERY",
    }


def read_live_clocks(topo: Topology) -> dict:
    p_cur = [_read_int(f"/sys/devices/system/cpu/cpu{c}/cpufreq/scaling_cur_freq") or 0 for c in topo.pcore_ids]
    e_cur = [_read_int(f"/sys/devices/system/cpu/cpu{c}/cpufreq/scaling_cur_freq") or 0 for c in topo.ecore_ids]
    cpu = {
        "governor": _read_text("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor") or "unknown",
        "epp": _read_text("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference") or "unknown",
        "no_turbo": _read_int("/sys/devices/system/cpu/intel_pstate/no_turbo") if topo.has_intel_pstate else None,
        "amd_boost": _read_int("/sys/devices/system/cpu/cpufreq/boost") if topo.has_amd_boost else None,
        "pcore_avg_mhz": round(sum(p_cur) / max(1, len(p_cur)) / 1000.0) if p_cur else 0,
        "pcore_peak_mhz": round(max(p_cur) / 1000.0) if p_cur else 0,
        "ecore_avg_mhz": round(sum(e_cur) / max(1, len(e_cur)) / 1000.0) if e_cur else 0,
    }
    gpu = {}
    if topo.gpu_vendor == "intel" and topo.drm_card:
        c = topo.drm_card
        gpu = {
            "vendor": "intel",
            "card": os.path.basename(c),
            "min_mhz": _read_int(Path(c, "gt_min_freq_mhz")) or _read_int(Path(c, "gt/gt0/rps_min_freq_mhz")),
            "max_mhz": _read_int(Path(c, "gt_max_freq_mhz")) or _read_int(Path(c, "gt/gt0/rps_max_freq_mhz")),
            "cur_mhz": _read_int(Path(c, "gt_cur_freq_mhz")) or _read_int(Path(c, "gt/gt0/rps_cur_freq_mhz")),
            "act_mhz": _read_int(Path(c, "gt_act_freq_mhz")) or _read_int(Path(c, "gt/gt0/rps_act_freq_mhz")),
            "rp0_mhz": topo.igpu_rp0,
            "rpn_mhz": topo.igpu_rpn,
        }
    elif topo.gpu_vendor == "amd" and topo.drm_card:
        c = topo.drm_card
        gpu = {
            "vendor": "amd",
            "card": os.path.basename(c),
            "dpm_level": _read_text(Path(c, "device/power_dpm_force_performance_level")),
            "sclk": _read_text(Path(c, "device/pp_dpm_sclk")),
        }

    rapl = {}
    if topo.rapl_paths:
        rp = Path(topo.rapl_paths[0])
        rapl = {
            "pl1_w": round((_read_int(rp / "constraint_0_power_limit_uw") or 0) / 1e6, 1),
            "pl2_w": round((_read_int(rp / "constraint_1_power_limit_uw") or 0) / 1e6, 1),
        }

    temps = {}
    pkg_temp = None
    for tz in sorted(glob.glob("/sys/class/thermal/thermal_zone*")):
        tt = _read_text(Path(tz, "type")) or os.path.basename(tz)
        tv = _read_int(Path(tz, "temp"))
        if tv is not None and 0 < tv < 130_000:
            tc = round(tv / 1000.0, 1)
            temps[tt] = tc
            if any(k in tt.lower() for k in ("x86_pkg", "tcpu", "tctl", "k10temp")):
                pkg_temp = max(pkg_temp or 0.0, tc)
    # Fallback to hwmon (coretemp, k10temp, zenpower, amdgpu, cpu_thermal) when thermal_zone lacks CPU package label.
    for hw in sorted(glob.glob("/sys/class/hwmon/hwmon*")):
        hname = (_read_text(Path(hw, "name")) or "").lower()
        if not any(k in hname for k in ("coretemp", "k10temp", "zenpower", "cpu_thermal", "acpitz", "amdgpu")):
            continue
        for tinp in sorted(glob.glob(f"{hw}/temp*_input")):
            tv = _read_int(tinp)
            if tv is None or not (0 < tv < 130_000):
                continue
            tc = round(tv / 1000.0, 1)
            lbl_path = tinp.replace("_input", "_label")
            lbl = _read_text(lbl_path) or os.path.basename(tinp).replace("_input", "")
            temps[f"{hname}:{lbl}"] = tc
            if pkg_temp is None and any(k in hname for k in ("coretemp", "k10temp", "zenpower", "cpu_thermal")):
                if any(k in lbl.lower() for k in ("package", "tctl", "tdie", "temp1")):
                    pkg_temp = max(pkg_temp or 0.0, tc)
            elif any(k in hname for k in ("coretemp", "k10temp", "zenpower")) and any(k in lbl.lower() for k in ("package", "tctl", "tdie")):
                pkg_temp = max(pkg_temp or 0.0, tc)
    return {"cpu": cpu, "gpu": gpu, "rapl": rapl, "temps_c": temps, "pkg_temp_c": pkg_temp}


def build_status() -> dict:
    topo = detect_topology()
    power = read_power_state()
    live = read_live_clocks(topo)
    writable = {
        "governor": os.access("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor", os.W_OK),
        "epp": os.access("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference", os.W_OK),
        "rapl": bool(topo.rapl_paths and os.access(Path(topo.rapl_paths[0], "constraint_0_power_limit_uw"), os.W_OK)),
    }
    rec = "bat_balanced"
    if power["ac_online"]:
        t = live.get("pkg_temp_c")
        rec = "ac_balanced" if (t is not None and t >= 88.0) else "ac_performance"
    return {
        "ok": True,
        "topology": dataclasses.asdict(topo),
        "power": power,
        "live": live,
        "writable": writable,
        "recommended_profile": rec,
    }


def audit_clocks() -> dict:
    st = build_status()
    pwr, cpu, rapl, temp = st["power"], st["live"]["cpu"], st["live"]["rapl"], st["live"]["pkg_temp_c"]
    findings = []
    if pwr["ac_online"] and cpu["epp"] == "power":
        findings.append({"sev": "P1", "area": "cpu_ac", "issue": "AC online while EPP is set to 'power'.", "fix": "Use ac_performance while plugged in."})
    if not pwr["ac_online"] and cpu["governor"] == "performance":
        findings.append({"sev": "P1", "area": "cpu_bat", "issue": "On battery while governor is pinned to 'performance'.", "fix": "Switch to bat_balanced or bat_eco."})
    if temp is not None and temp >= 86.0:
        findings.append({"sev": "P0", "area": "thermal", "issue": f"High CPU package temp ({temp} C).", "fix": "Cap PL2 or switch to ac_balanced; check airflow."})
        try:
            out = subprocess.run(["ps", "-eo", "pid,pcpu,pmem,comm", "--sort=-pcpu"], text=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=3).stdout.splitlines()[1:6]
            st["top_cpu_procs"] = [ln.strip() for ln in out if ln.strip()]
        except Exception:
            st["top_cpu_procs"] = []
    if rapl and pwr["ac_online"] and rapl["pl2_w"] >= 50.0 and temp is not None and temp >= 80.0:
        findings.append({"sev": "P1", "area": "rapl_pl2", "issue": f"High uncapped PL2 ({rapl['pl2_w']}W) under load can cause thermal throttling cycles.", "fix": "Try ac_performance with PL2 cap ratio (~0.65x stock) and thermal hysteresis."})
    if not any(st["writable"].values()):
        findings.append({"sev": "INFO", "area": "permissions", "issue": "Sysfs clock nodes are read-only for current user (standard Linux security).", "fix": "Run apply/daemon via sudo, or export reviewable systemd/udev rules via export-rules."})
    st["findings"] = findings
    st["finding_count"] = len(findings)
    return st


def compute_writes(
    topo: Topology,
    spec: ProfileSpec,
    pl1_override: Optional[float] = None,
    pl2_override: Optional[float] = None,
    gpu_min_override: Optional[int] = None,
    preserve_gpu_min: bool = True,
) -> list[tuple[str, str]]:
    writes: list[tuple[str, str]] = []
    gov = spec.governor if (not topo.avail_govs or spec.governor in topo.avail_govs) else topo.avail_govs[0]
    epp = spec.epp if (not topo.avail_epps or spec.epp in topo.avail_epps) else ""
    p_cap = max(topo.pcore_hw_min_khz, int(topo.pcore_hw_max_khz * (spec.core_max_pct / 100.0)))
    e_cap = max(topo.ecore_hw_min_khz, int(topo.ecore_hw_max_khz * (spec.core_max_pct / 100.0)))

    for c in topo.pcore_ids:
        writes.append((f"/sys/devices/system/cpu/cpu{c}/cpufreq/scaling_governor", gov))
        if epp:
            writes.append((f"/sys/devices/system/cpu/cpu{c}/cpufreq/energy_performance_preference", epp))
        writes.append((f"/sys/devices/system/cpu/cpu{c}/cpufreq/scaling_max_freq", str(p_cap)))
    for c in topo.ecore_ids:
        writes.append((f"/sys/devices/system/cpu/cpu{c}/cpufreq/scaling_governor", gov))
        if epp:
            writes.append((f"/sys/devices/system/cpu/cpu{c}/cpufreq/energy_performance_preference", epp))
        writes.append((f"/sys/devices/system/cpu/cpu{c}/cpufreq/scaling_max_freq", str(e_cap)))

    if topo.has_intel_pstate:
        writes.append(("/sys/devices/system/cpu/intel_pstate/no_turbo", "0" if spec.turbo_on else "1"))
        writes.append(("/sys/devices/system/cpu/intel_pstate/hwp_dynamic_boost", str(spec.hwp_dynamic_boost)))
        writes.append(("/sys/devices/system/cpu/intel_pstate/min_perf_pct", str(spec.min_perf_pct)))
        writes.append(("/sys/devices/system/cpu/intel_pstate/max_perf_pct", str(spec.max_perf_pct)))
    elif topo.has_amd_boost:
        writes.append(("/sys/devices/system/cpu/cpufreq/boost", "1" if spec.turbo_on else "0"))

    if topo.gpu_vendor == "intel" and topo.drm_card:
        c = topo.drm_card
        g_max = max(topo.igpu_rpn, min(topo.igpu_rp0, int(round(topo.igpu_rp0 * spec.gpu_max_ratio / 50.0) * 50)))
        writes.append((f"{c}/gt_max_freq_mhz", str(g_max)))
        writes.append((f"{c}/gt_boost_freq_mhz", str(g_max)))
        if gpu_min_override is not None or not preserve_gpu_min:
            raw_min = gpu_min_override if gpu_min_override is not None else topo.igpu_rpn
            g_min = max(topo.igpu_rpn, min(g_max, int(raw_min)))
            writes.append((f"{c}/gt_min_freq_mhz", str(g_min)))
        rps = Path(c, "gt/gt0")
        if rps.is_dir():
            writes.append((f"{rps}/rps_max_freq_mhz", str(g_max)))
            writes.append((f"{rps}/rps_boost_freq_mhz", str(g_max)))
            if gpu_min_override is not None or not preserve_gpu_min:
                raw_min = gpu_min_override if gpu_min_override is not None else topo.igpu_rpn
                g_min = max(topo.igpu_rpn, min(g_max, int(raw_min)))
                writes.append((f"{rps}/rps_min_freq_mhz", str(g_min)))
            if spec.slpc_ignore_eff_freq is not None and (rps / "slpc_ignore_eff_freq").exists():
                writes.append((str(rps / "slpc_ignore_eff_freq"), str(spec.slpc_ignore_eff_freq)))
    elif topo.gpu_vendor == "amd" and topo.drm_card:
        dpm = Path(topo.drm_card, "device/power_dpm_force_performance_level")
        if dpm.exists():
            writes.append((str(dpm), spec.gpu_dpm_level))

    if topo.rapl_paths:
        base_pl1 = topo.rapl_pl1_w if topo.rapl_pl1_w > 0 else 15.0
        base_pl2 = topo.rapl_pl2_w if topo.rapl_pl2_w > 0 else max(base_pl1 * 1.5, 30.0)
        pl1_w = pl1_override if pl1_override is not None else (base_pl1 * spec.pl1_ratio if spec.pl1_ratio else None)
        pl2_w = pl2_override if pl2_override is not None else (base_pl2 * spec.pl2_cap_ratio if spec.pl2_cap_ratio else None)
        for rp in topo.rapl_paths:
            if pl1_w is not None and math.isfinite(pl1_w):
                c1 = max(8.0, min(base_pl2, pl1_w))
                writes.append((f"{rp}/constraint_0_power_limit_uw", str(int(round(c1 * 1e6)))))
            if pl2_w is not None and math.isfinite(pl2_w):
                c2 = max(12.0, min(max(base_pl2, 15.0), pl2_w))
                writes.append((f"{rp}/constraint_1_power_limit_uw", str(int(round(c2 * 1e6)))))

    if spec.perf_bias is not None:
        for c in topo.pcore_ids + topo.ecore_ids:
            epb = f"/sys/devices/system/cpu/cpu{c}/power/energy_perf_bias"
            if Path(epb).exists():
                writes.append((epb, str(spec.perf_bias)))
    return writes


def _systemd_quote(val: str) -> str:
    if any(ch.isspace() or ch in ('"', "\\", "$", "%") for ch in val):
        escaped = val.replace("\\", "\\\\").replace('"', '\\"').replace("%", "%%").replace("$", "$$")
        return f'"{escaped}"'
    return val


def _sh_dq(val: str) -> str:
    return '"' + val.replace("\\", "\\\\").replace('"', '\\"').replace("$", "\\$").replace("`", "\\`") + '"'


def _udev_run(script_path: Path, arg: str) -> str:
    p = str(script_path)
    if any(ch in p or ch in arg for ch in ("\n", "\r", "\x00")):
        raise ValueError("udev RUN path/arg must not contain newline or NUL bytes")
    if re.fullmatch(r"[A-Za-z0-9_+./:-]+", p) and re.fullmatch(r"[A-Za-z0-9_+./:-]+", arg):
        return f'RUN+="{p} {arg}"'
    sh_cmd = f"{_sh_dq(p)} {_sh_dq(arg)}"
    # Step 2 (udev extract_first_word) double-quoted argv[2]
    b_arg = '"' + sh_cmd.replace("\\", "\\\\").replace('"', '\\"') + '"'
    # Step 1 (udev rules parser) double-quoted RUN+="..."
    a_str = f"/bin/sh -c {b_arg}".replace("\\", "\\\\").replace('"', '\\"')
    return f'RUN+="{a_str}"'


def apply_profile(
    profile_name: str,
    dry_run: bool = False,
    allow_ac_on_battery: bool = False,
    pl1_override: Optional[float] = None,
    pl2_override: Optional[float] = None,
    gpu_min_override: Optional[int] = None,
    preserve_gpu_min: bool = True,
    thermal_limit_c: float = 88.0,
) -> dict:
    spec = PROFILES[profile_name]
    topo = detect_topology()
    pwr = read_power_state()
    live = read_live_clocks(topo)

    effective_name = profile_name
    guard_reason = None
    if spec.mode == "ac" and not pwr["ac_online"] and not allow_ac_on_battery:
        effective_name = "bat_balanced"
        guard_reason = "on_battery_guard"
        spec = PROFILES[effective_name]
    pkg_t = live.get("pkg_temp_c")
    if pkg_t is not None and thermal_limit_c > 0 and pkg_t >= thermal_limit_c and effective_name in ("ac_performance", "ac_turbo"):
        effective_name = "ac_balanced"
        guard_reason = f"thermal_guard_{pkg_t}C>=limit_{thermal_limit_c}C"
        spec = PROFILES[effective_name]

    writes = compute_writes(topo, spec, pl1_override, pl2_override, gpu_min_override, preserve_gpu_min)
    results = [_write_sysfs(p, v, dry_run=dry_run) for p, v in writes]
    counts: dict[str, int] = {}
    for r in results:
        counts[r["status"]] = counts.get(r["status"], 0) + 1
    sudo_hint = f"sudo {shlex.quote(sys.executable)} {shlex.quote(os.path.abspath(__file__))} apply {profile_name}" if counts.get("permission_denied", 0) > 0 else None
    return {
        "ok": counts.get("permission_denied", 0) == 0 or dry_run,
        "requested_profile": profile_name,
        "effective_profile": effective_name,
        "guard_reason": guard_reason,
        "power_mode": pwr["power_mode"],
        "pkg_temp_c": pkg_t,
        "dry_run": dry_run,
        "summary": counts,
        "sudo_command": sudo_hint,
        "writes": results,
    }


def run_daemon(args: argparse.Namespace) -> int:
    stop = False

    def _sig(_n, _f):
        nonlocal stop
        stop = True

    signal.signal(signal.SIGINT, _sig)
    signal.signal(signal.SIGTERM, _sig)
    topo = detect_topology()
    throttled = False
    last_profile = None
    print(json.dumps({"ok": True, "mode": "daemon", "cpu": topo.cpu_model, "ac_profile": args.ac_profile, "bat_profile": args.bat_profile, "thermal_limit_c": args.thermal_limit, "dry_run": args.dry_run}), flush=True)
    try:
        while not stop:
            pwr = read_power_state()
            pkg_t = read_live_clocks(topo).get("pkg_temp_c")
            if args.thermal_limit > 0 and pkg_t is not None:
                if pkg_t >= args.thermal_limit:
                    throttled = True
                elif throttled and pkg_t <= (args.thermal_limit - 6.0):
                    throttled = False
            target = ("ac_balanced" if throttled else args.ac_profile) if pwr["ac_online"] else args.bat_profile
            if target != last_profile:
                res = apply_profile(target, dry_run=args.dry_run, pl1_override=args.pl1_w if pwr["ac_online"] and not throttled else None, pl2_override=args.pl2_w if pwr["ac_online"] else None, gpu_min_override=args.gpu_min, preserve_gpu_min=not args.set_gpu_min, thermal_limit_c=args.thermal_limit)
                print(json.dumps({"ts": datetime.datetime.now().isoformat(timespec="seconds"), "event": "switch", "power": pwr["power_mode"], "battery_pct": pwr["battery_pct"], "temp_c": pkg_t, "thermal_throttled": throttled, "profile": res["effective_profile"], "summary": res["summary"]}), flush=True)
                last_profile = target
            time.sleep(max(0.5, args.poll if math.isfinite(args.poll) else 2.0))
    finally:
        if not args.dry_run and topo.is_root and last_profile is not None:
            apply_profile("bat_balanced", dry_run=False, allow_ac_on_battery=True)
    return 0


def export_rules(out_dir: str, ac_profile: str, bat_profile: str, thermal_limit: float) -> dict:
    out = Path(out_dir).resolve()
    out.mkdir(parents=True, exist_ok=True)
    script_abs = os.path.abspath(__file__)
    py_abs = sys.executable
    p_sh, p_svc, p_udev, p_un = out / "facet-clock-switch.sh", out / "facet-clock-tune.service", out / "99-facet-clock-tune.rules", out / "uninstall.sh"
    helper_sh = f"""#!/usr/bin/env bash
set -euo pipefail
MODE="${{1:-auto}}"
if [[ "$MODE" == "auto" ]]; then
  ONLINE=0
  for f in /sys/class/power_supply/*/online; do
    if [[ -f "$f" ]] && grep -q '^1$' "$f"; then ONLINE=1; break; fi
  done
  [[ "$ONLINE" == "1" ]] && MODE="{ac_profile}" || MODE="{bat_profile}"
fi
exec {shlex.quote(py_abs)} {shlex.quote(script_abs)} apply "$MODE" --thermal-limit {thermal_limit}
"""
    sd_py = _systemd_quote(py_abs)
    sd_sc = _systemd_quote(script_abs)
    unit_svc = f"""[Unit]
Description=Facet++ Universal AC/Battery CPU & GPU Power Tuner
After=multi-user.target

[Service]
Type=simple
ExecStart={sd_py} {sd_sc} daemon --ac-profile {ac_profile} --bat-profile {bat_profile} --thermal-limit {thermal_limit} --poll 2.0
ExecStopPost={sd_py} {sd_sc} apply bat_balanced --allow-ac-on-battery
Restart=on-failure
RestartSec=3

[Install]
WantedBy=multi-user.target
"""
    udev_rule = f"""SUBSYSTEM=="power_supply", ENV{{POWER_SUPPLY_ONLINE}}=="1", {_udev_run(p_sh, ac_profile)}
SUBSYSTEM=="power_supply", ENV{{POWER_SUPPLY_ONLINE}}=="0", {_udev_run(p_sh, bat_profile)}
"""
    un_sh = """#!/usr/bin/env bash
set -euo pipefail
rm -f /etc/systemd/system/facet-clock-tune.service /etc/udev/rules.d/99-facet-clock-tune.rules
systemctl daemon-reload 2>/dev/null || true
udevadm control --reload-rules 2>/dev/null || true
echo "Removed facet-clock-tune rules."
"""
    p_sh.write_text(helper_sh, encoding="utf-8"); p_sh.chmod(0o755)
    p_svc.write_text(unit_svc, encoding="utf-8")
    p_udev.write_text(udev_rule, encoding="utf-8")
    p_un.write_text(un_sh, encoding="utf-8"); p_un.chmod(0o755)
    return {"ok": True, "out_dir": str(out), "files": {"switch_script": str(p_sh), "systemd_service": str(p_svc), "udev_rules": str(p_udev), "uninstall_script": str(p_un)}}


def main() -> int:
    ap = argparse.ArgumentParser(prog="facet-clock-tune", description="Cross-Platform AC/Battery CPU & GPU Power Tuner")
    sp = ap.add_subparsers(dest="cmd", required=True)
    sp.add_parser("status"); sp.add_parser("audit"); sp.add_parser("profiles")
    pa = sp.add_parser("apply")
    pa.add_argument("profile", choices=sorted(PROFILES))
    pa.add_argument("--dry-run", action="store_true")
    pa.add_argument("--allow-ac-on-battery", action="store_true")
    pa.add_argument("--pl1-w", type=float, default=None)
    pa.add_argument("--pl2-w", type=float, default=None)
    pa.add_argument("--gpu-min", type=int, default=None)
    pa.add_argument("--set-gpu-min", action="store_true", help="Allow modifying Intel gt_min_freq_mhz")
    pa.add_argument("--thermal-limit", type=float, default=88.0)
    pd = sp.add_parser("daemon")
    pd.add_argument("--ac-profile", choices=sorted(PROFILES), default="ac_performance")
    pd.add_argument("--bat-profile", choices=sorted(PROFILES), default="bat_balanced")
    pd.add_argument("--pl1-w", type=float, default=None)
    pd.add_argument("--pl2-w", type=float, default=None)
    pd.add_argument("--gpu-min", type=int, default=None)
    pd.add_argument("--set-gpu-min", action="store_true")
    pd.add_argument("--thermal-limit", type=float, default=88.0)
    pd.add_argument("--poll", type=float, default=2.0)
    pd.add_argument("--dry-run", action="store_true")
    pe = sp.add_parser("export-rules")
    pe.add_argument("-o", "--out-dir", required=True)
    pe.add_argument("--ac-profile", choices=sorted(PROFILES), default="ac_performance")
    pe.add_argument("--bat-profile", choices=sorted(PROFILES), default="bat_balanced")
    pe.add_argument("--thermal-limit", type=float, default=88.0)
    a = ap.parse_args()
    for fname in ("pl1_w", "pl2_w", "thermal_limit", "poll"):
        fv = getattr(a, fname, None)
        if fv is not None and not math.isfinite(fv):
            print(json.dumps({"ok": False, "err": f"non-finite --{fname.replace('_', '-')}: {fv}"}), file=sys.stderr)
            return 2
    os_id = _os_id()
    if a.cmd == "profiles":
        print(json.dumps({k: dataclasses.asdict(v) for k, v in PROFILES.items()}, indent=2)); return 0
    if os_id != "linux":
        st = _non_linux_status(os_id)
        if a.cmd in ("status", "audit"):
            print(json.dumps(st, indent=2)); return 0
        if a.cmd == "apply":
            st["requested_profile"] = a.profile
            st["dry_run"] = True
            print(json.dumps(st, indent=2)); return 0
        print(json.dumps({"ok": False, "platform": os_id, "err": f"'{a.cmd}' is Linux sysfs/systemd-only; use status/audit on {os_id}.", "commands": st["commands"]}, indent=2))
        return 1
    if a.cmd == "status": print(json.dumps(build_status(), indent=2)); return 0
    if a.cmd == "audit": print(json.dumps(audit_clocks(), indent=2)); return 0
    if a.cmd == "apply":
        res = apply_profile(a.profile, a.dry_run, a.allow_ac_on_battery, a.pl1_w, a.pl2_w, a.gpu_min, not a.set_gpu_min, a.thermal_limit)
        print(json.dumps(res, indent=2)); return 0 if res["ok"] else 1
    if a.cmd == "daemon": return run_daemon(a)
    if a.cmd == "export-rules": print(json.dumps(export_rules(a.out_dir, a.ac_profile, a.bat_profile, a.thermal_limit), indent=2)); return 0
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
