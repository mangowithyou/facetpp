# Unity Zero-Bloat Game Architecture, Shooting Physics & Optimization

Always run `facet-perf-audit <unity_project_dir>` after generating or modifying C# scripts and scenes.

## Core Render & Performance Rules
- **Render Pipeline:** Use **URP** (never HDRP on iGPU/laptop/mobile). Enable **SRP Batcher**, **GPU Instancing** on repeated props/foliage, and cap `pixelLightCount=2–4`. Keep real-time shadows ON for **1 Directional Light**; bake static Point/Spot lights.
- **Anti-Aliasing:** Disable 4×/8× MSAA on integrated/mobile GPUs; use FXAA/SMAA or URP Render Scale (`0.75–0.85`) + FSR/STP sharpening.
- **Zero Hot-Loop Allocations:** Never call `GetComponent<>()`, `GameObject.Find()`, `Camera.main`, `Instantiate()`, or `new Material()` inside `Update()` / `FixedUpdate()` / `LateUpdate()`. Cache references in `Awake()`, use `MaterialPropertyBlock`, and pool bullets/debris/particles.
- **Colliders:** Never slap non-convex `MeshCollider` on dynamic props — use `BoxCollider` / `CapsuleCollider` / compound primitives (convex only when strictly necessary).
- **Textures & Audio:** Compress textures with **BC7/DXT** (PC) or **ASTC** (Android); cap minor props at 512–1024px; import SFX as **48 kHz stereo Vorbis/PCM** routed through an `AudioMixer` (`SFX` + `Ambience` + Reverb + Limiter).
- **Android APK Export:** Use **IL2CPP** + **ARM64 (`arm64-v8a`)**, Managed Stripping `Medium`/`High`, ASTC 6×6, and audit the output APK with `facet-android apk build.apk`!

## Shooting Games Checklist
- Combine `Physics.Raycast` (or fast pooled projectiles) with **hitbox tags** (`Head`, `Body`, `Limb`) + surface impact sparks/decals.
- Attach `Rigidbody` (`sleepThreshold = 0.08f`) + `scripts/templates/BreakableProp.cs` to crates, bottles, glass, barricade planks, and explosive red barrels so everything reacts physically when shot!
- Convert C# gameplay loops to SoA ECS Facet++ prototypes with `facet-lift script.cs -o out.gpp`.
