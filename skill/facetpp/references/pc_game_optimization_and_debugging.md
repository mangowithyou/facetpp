# Universal Bug Fixing & Performance Diagnostics (`facet-game-opt`)

Works strictly on local configs, logs, capture CSVs, single-player mod folders, and read-only system telemetry. **Never** bypasses anti-cheat/DRM or injects into online memory. Always creates `.bak` backups before modifying config files and preserves UTF-16LE / UTF-8-SIG / UTF-8 encodings atomically.

## Workflow
1. **System & Driver Baseline:** `facet-game-opt sysinfo`, `facet-game-opt gamemode`, `facet-game-opt thermals`, `facet-game-opt mem-tune`, `facet-game-opt shader-cache`.
2. **Discover & Optimize Configs:** `facet-game-opt find-configs` deduplicates symlinked Steam prefixes and detects supported XML, JSON, and INI configs (including UTF-16LE game configs). Patch safely with:
   ```bash
   facet-game-opt config /path/to/config --profile balanced|max_fps --write-optimized /path/to/out
   ```
3. **Log & Crash Triage (`PROTON_LOG=1` or `dmesg -T`):** `facet-game-opt log <file>` counts true match totals and flags VRAM OOM, GPU hangs/resets, `Failed to DMA remap`, kernel OOM kills, missing DLLs, Wwise CPU-affinity failures (`taskset`), bubblewrap namespace errors, split-lock penalties, shader compilation stalls, audio underruns, and Wine `fixme:` storms.
4. **Frame-Pacing Analysis:** `facet-game-opt csv MangoHud.csv` filters `NaN`/`inf`/loading pauses (`>=5000 ms`) and computes average FPS, `1%`/`0.1%` lows, `stutter_pct`, `recommended_cap_fps`, CPU vs GPU bottleneck, and VRAM/RAM climb trends.
5. **Memory, Swap & Storage Tuning (`mem-tune`):** read-only audit of `vm.swappiness`, `vm.page-cluster`, watermarks, `vfs_cache_pressure`, `compaction_proactiveness`, dirty ratios, `kernel.split_lock_mitigate`, `sched_itmt_enabled`, MGLRU `min_ttl_ms`, and NVMe queue scheduler/read-ahead settings.
6. **Mod & Legacy Audits:** `facet-game-opt mods <dir>` (UTF-16-safe XML checks, Linux case-sensitivity collisions, >16 MB assets, `Update`/`FixedUpdate`/`LateUpdate` bloat) and `facet-game-opt legacy <dir>`.
7. **Visual Parity & Shareable Reports:** `facet-game-opt compare before.png after.png` (PSNR, Laplacian sharpness ratio, shadow crush, highlight clipping) and `facet-game-opt html-report -o report.html --game <id> --config <path>`.
