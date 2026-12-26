# Unreal Engine 4 & 5 Guide (Zero-Download Workflow)

Facet++ supports **UE4 (`4.27`)** and **UE5 (`5.x`)** purely via file generation, config tuning, `.usf`/HLSL shaders, and static auditing — **Unreal Engine does not need to be installed** to author, audit, or scaffold projects.

## Commands
- `facet-unreal scaffold MyGame -o ./MyGame --ue 5 --engine-ver 5.4 --profile zero-bloat` (or `--ue 4 --engine-ver 4.27`)
- `facet-unreal cvars --ue 5 --profile zero-bloat|balanced|high`
- `facet-unreal audit <project_dir>` (also supported via `facet-perf-audit <project_dir>`)
- `facet-unreal shader outline_toon -o ./Shaders` (or `facet-shader gen <preset> --engine unreal -o <dir>`)

## Zero-Bloat Hygiene
- **UE5 (`DefaultEngine.ini`):** Disable Lumen (`r.DynamicGlobalIlluminationMethod=0`), Virtual Shadow Maps (`r.Shadow.Virtual.Enable=0`), and Ray Tracing (`r.RayTracing=False`) for integrated or mid-range GPUs. Keep `r.CreateShadersOnLoad=1` and `r.ShaderPipelineCache.Enabled=1` to avoid runtime shader hitches.
- **UE4 (`DefaultEngine.ini`):** Keep `r.SSR.Quality=0`, `r.Shadow.CSM.MaxCascades=2`, `r.MotionBlurQuality=0`, and `r.Streaming.PoolSize=1024`–`2048` on constrained VRAM.
- **C++ `Tick()` hygiene:** Leave `PrimaryActorTick.bCanEverTick = false` on static/event-driven actors. Never call `UE_LOG`, `AddOnScreenDebugMessage`, or uncached `Cast<>` inside `::Tick()`.
- **Shooting & Physics:** Use `scripts/templates/BreakableProp.{h,cpp}` (`SetSimulatePhysics(true)`, `AddImpulseAtLocation`, event-driven health/shatter).
- **Important Honesty Check:** When asked to compile, cook, or run a `.uproject` locally, verify whether `UnrealEditor` / `Build.bat` / `RunUAT.sh` is actually installed. If it is not, state clearly that you generated and statically audited the source/config files and could not compile/cook inside Unreal locally.
