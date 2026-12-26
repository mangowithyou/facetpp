# Hardware-Aware Linux CPU & GPU Power Tuning (`facet-clock-tune`)

Supports Intel (`intel_pstate`, hybrid P/E-cores or classic + Intel DRM iGPUs), AMD (`amd-pstate` / `acpi-cpufreq` + `amdgpu` DRM), and generic `cpufreq` Linux laptops.

## Safety Principles
- **AC-only boost:** AC profiles automatically fall back to `bat_balanced` when unplugged unless `--allow-ac-on-battery` is passed.
- **Thermal hysteresis:** steps down to `ac_balanced` at `--thermal-limit` (default `88°C`) and recovers once temperature drops `6°C` below the limit.
- **Dual RAPL + PL2 burst capping:** writes both `intel-rapl:0` and `intel-rapl-mmio:0` when present, capping short-term PL2 to reduce thermal throttling cycles on thin-and-light laptops.
- **Non-invasive GPU min frequency:** preserves existing Intel `gt_min_freq_mhz` by default (pass `--set-gpu-min` or `--gpu-min <MHz>` only when you explicitly want to change it).
- **No voltage/MSR tampering:** standard read-only telemetry as non-root; apply/daemon require normal Linux privileges (`sudo`) or exported `systemd`/`udev` rules.
- **Reversible:** daemon exit and battery transitions restore stock limits (`bat_balanced`).

## Profiles
| Profile | Mode | Description |
|---|---|---|
| `ac_performance` | AC | Balanced-performance EPP, moderate PL1 uplift, capped PL2 burst ceiling, full GPU boost. |
| `ac_turbo` | AC | Performance governor/EPP with thermal hysteresis fallback. |
| `ac_balanced` | AC / Fallback | Stock power limits with adaptive clocks. |
| `bat_balanced` | Battery | Stock PL1/PL2 limits, `balance_power` EPP, adaptive GPU. |
| `bat_eco` | Battery | `power` EPP, turbo disabled where supported, lowered PL1 & GPU ceiling. |

## Usage
```bash
facet-clock-tune status
facet-clock-tune audit
facet-clock-tune apply ac_performance --dry-run --thermal-limit 88
sudo facet-clock-tune daemon --ac-profile ac_performance --bat-profile bat_balanced --thermal-limit 88
facet-clock-tune export-rules -o ~/.facet++/clock-rules
facet-clock-tune gui
```
