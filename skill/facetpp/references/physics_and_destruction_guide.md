# Physics & Destruction Guide — Shootable, Movable & Breakable Worlds

**Mandatory Rule:** Any game with **guns, projectiles, melee swings, or explosions** MUST give its environment real physical reactivity — never leave every crate, barrel, glass pane, light, or barricade as a dead static box!

## The 3 Pillars of Tactile Shooting Physics
1. **Shootable:** Hitscan raycasts or fast projectiles check surface/hitbox layers:
   - Separate damage multipliers (`head = 2.5x`, `torso = 1.0x`, `limb = 0.7x`).
   - Surface-specific feedback: wood splinters, metal sparks + ricochet, concrete dust puffs, flesh hitstop + audio pitch jitter.
   - Always pass `(damage, hit_pos, hit_dir, impulse)` to `on_bullet_hit` / `OnBulletHit`.
2. **Movable:** Give props (crates, chairs, bottles, tin cans, traffic cones, hinges/doors, dead debris) real `RigidBody3D` (Godot) or `Rigidbody` (Unity) bodies:
   - Enable sleeping (`can_sleep = true` / `sleepThreshold = 0.08f`) so 50+ resting props cost near-zero CPU!
   - Use **primitive colliders** (`BoxShape3D`/`BoxCollider`, `CapsuleShape3D`) — NEVER heavy trimesh/non-convex MeshColliders on moving props.
   - Tune masses realistically (bottle `0.4 kg`, plank `2 kg`, crate `12 kg`, barrel `30 kg`).
3. **Breakable / Destructible:**
   - **Wooden barricades:** Use `hk.make_wooden_barricade()` so EACH plank is a separate mesh that flies off individually when shot or torn by zombies!
   - **Crates & cover:** Use `hk.make_breakable_crate()` (`*_Intact` + hidden `*_Chunk_XX` children) paired with `scripts/templates/breakable_prop.gd` or `BreakableProp.cs`.
   - **Explosive red barrels:** Radial overlap query (`5.5 m` radius) applying falloff impulse + chain damage to neighbors & enemies, plus camera shake + 48 kHz boom SFX!
   - **Performance safety:** Always assign a **TTL (4–6 s)** or ring-buffer pool (max 30–50 active debris pieces) on debris chunks, put debris on its own collision layer (collides with floor/world, NOT with player/bullets) so FPS stays rock-solid even on integrated GPUs.
