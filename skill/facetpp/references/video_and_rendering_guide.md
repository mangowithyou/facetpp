# 3D Video Creation, Animation Review & Path-Traced Rendering Guide

Facet++ supports **both** instant software-rasterized preview videos (piped directly into `ffmpeg`) AND full **Blender Cycles/EEVEE** path-traced animation exports.

## Mandatory 3–5 FPS Contact-Sheet ("Spreadsheet") Rule
Whenever generating or reviewing **animations, gameplay clips, cutscenes, or videos**:
- **If the AI model supports native video input directly** (can watch `.mp4`/`.webm` without converting frames to pictures), pass the video directly.
- **Otherwise** (all image-only / frame-based vision models), build **3–5 FPS timestamped contact sheets** and inspect every sheet sequentially:
  ```sh
  facet-video-sheet preview.mp4 -o sheets --fps 4 --vision    # 3=slow/calm, 4=standard, 5=fast action; adds facet-vision stats
  facet-video-sheet frames_dir/ -o sheets --fps 5 --src-fps 24 --cols 4 --rows 4 --vision
  ```
  Inspect sheets for teleporting, clipping, animation pops, T-poses, frozen frames, broken timing, and HUD flicker. Do **not** rely on 1–2 isolated stills for motion checks.

## Facet++ Video & Timeline Opcodes
- `an <fps> <frames> <w> <h> <codec> <str_id>` — `codec`: `0`=H.264 `.mp4`, `1`=VP9 `.webm`, `2`=`.gif`.
- `kf <track> <frame> <px> <py> <pz> <tx> <ty> <tz>` — smoothstep-eased (`3t²-2t³`) camera/target keyframe.
- `rt <samples> <bounces> <denoise>` — Blender Cycles samples, max light bounces, and denoising (`1`=on).
- `au <track> <start_frame> <str_id>` — attach WAV audio track (muxed via `ffmpeg -c:a aac -shortest`).

## Fast Preview vs Final Render Workflow
1. **Blockout Preview (seconds):**
   ```sh
   facetc render scene.fpp -o build/preview.mp4 --fps 24 --frames 72 --w 480 --h 270 --audio build/sfx.wav --blender-py build/cycles_cam.py
   ```
   Explicit output extensions (`.mp4`, `.webm`, `.gif`, `.mov`, `.mkv`) override the `an` opcode codec ID. Legacy `.gpp` inputs are also accepted.
   Verify with `ffprobe` (duration, resolution, `yuv420p`, audio stream) and inspect via native video input OR `facet-video-sheet --fps 4`.
2. **Hero Cycles / EEVEE Final Render (Blender):**
   Run `--blender-py` inside Blender (`blender --background hero.blend --python build/cycles_cam.py`) with denoising ON (`use_denoising=True`), `samples=32–128`, `max_bounces=4–6`.
3. **Camera Choreography Tips:** Hold establishing shots ≥1.5s, ease into/out of cuts, keep horizon level unless deliberate Dutch angle, orbit smoothly around hero silhouette (`radius = 2.5–3.5×` object extent), and use subtle rim lighting for background separation.
