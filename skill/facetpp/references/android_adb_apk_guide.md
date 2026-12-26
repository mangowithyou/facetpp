# Android, ADB & APK Optimization Guide (`facet-android`)

`facet-android` inspects APKs **without** requiring `aapt2`/Android Studio (uses pure Python `zipfile` + built-in binary-AXML string pool decoder) and automatically enriches with `aapt2`/`apksigner`/`zipalign` when installed.

## Commands
```bash
# Full APK bloat, ABI, engine (Unity/Godot/Unreal), permission & manifest audit
facet-android apk app-release.apk

# Real ADB device check, perf snapshot (gfxinfo/meminfo/battery) & filtered logcat
facet-android devices
facet-android perf --pkg com.example.game
facet-android logcat --filter crash   # crash | unity | godot | vulkan | all
facet-android install app-release.apk
```

## APK Size & Mobile FPS Rules
1. **ABI Split / ARM64 Required:** Always include `arm64-v8a`; avoid shipping 4 ABIs in a single fat APK (use `.aab` or per-ABI splits).
2. **Texture & Audio Compression:** Use **ASTC** (`6x6` albedo, `4x4` normals) and OGG/Vorbis audio; raw PNG/WAVs inside APKs blow up RAM and install size.
3. **Mobile GPU Thermal Headroom:** Target flat 30/60 FPS with `Frame Pacing`, minimal full-screen post-FX, 1 shadowed directional light, and check jank percentiles (`90th`/`95th`/`99th`) via `facet-android perf --pkg <pkg>`.
4. **Release Hygiene:** Verify `android:debuggable` is `false` and APK is signed (`v1` + `v2`/`v3`) before sharing/publishing.
