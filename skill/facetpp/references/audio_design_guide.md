# Audio Design & Synthesis Guide (No More Tinny Beeps!)

Why AI-generated game audio usually sounds bad: `22,050 Hz` mono, raw un-filtered `sin()` chimes, un-filtered white noise + `tanh()` clipping, zero spatial attenuation, and routing everything straight to `Master`.

## Mandatory Standards
1. **48 kHz, 16-bit Stereo WAV/OGG** (never 22,050 Hz mono for hero weapons/ambience!).
2. **Use `scripts/facet_sfx_gen.py -o <proj>/assets/audio` (or real CC0 samples)** to generate a layered stereo pack:
   - **Layer 1 (Transient):** high-pass noise snap (`>1.2 kHz`, fast 10–25 ms decay) for mechanical click/crack.
   - **Layer 2 (Body):** swept low-mid sine (`180→45 Hz` with soft saturation) for chest punch.
   - **Layer 3 (Tail):** band-pass filtered noise (`350–700 Hz`) + stereo room reverb (Haas/comb taps, low-passed at ~3.4 kHz).
   - **Creatures/Voices:** Dual formant bandpass filters (`~340 Hz` + `~780 Hz`) over raspy breath + pitch vibrato — never a single saw wave!
   - **Stingers/Round Horns:** Low detuned brass/bell chords (`73/110/174 Hz`) filtered `<1 kHz` with hall reverb — never harsh high-pitched pure sine beeps!
3. **Round-Robin Variations + Jitter:** Ship 2–3 slight variations per gun/groan and randomize `pitch_scale` (`0.94–1.06`) and `volume_db` (`-1.5..+1.0`).
4. **3D Spatial Audio & Bus Layout (`default_bus_layout.tres`):**
   - `Master`: `AudioEffectLimiter` (`ceiling_db = -0.8`) so simultaneous gunshots + groans never clip.
   - `SFX`: subtle `AudioEffectReverb` (small room/bunker, `wet = 0.14`) + `AudioStreamPlayer3D` for zombies, doors, Mystery Box, power switch.
   - `Ambience`: low-pass stereo seamless loop (`volume_db = -14..-18`).
   - Throttle zombie groans with per-entity cooldowns (`4–9 s`) and a max concurrent voice cap (`3`).
