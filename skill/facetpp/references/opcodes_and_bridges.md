# Facet++ v0.2 Opcodes & DCC Bridge Reference

## 3D Procedural Mesh Kinds (`gm <mid> <kind> <aid> <p0> <p1> <p2>`)
- `0` box | `1` terrain slab | `2` closed cylinder | `3` closed UV sphere
- `4` city tower | `5` vehicle hull | `6` NPC capsule proxy | `7` Gemini cursor shard
- `8` torus | `9` closed cone | `10` watertight multi-part mascot base (head + ears + torso + limbs)

## 2D Vector Drawing Opcodes
- `cv <w> <h> <bg_hex>` — init SVG canvas (`none` for transparent)
- `el <cx> <cy> <rx> <ry> <fill_hex> <stroke_hex> <sw>` — ellipse
- `rc <x> <y> <w> <h> <r> <fill_hex> <stroke_hex> <sw>` — rounded rect
- `ln <x0> <y0> <x1> <y1> <stroke_hex> <sw>` — line segment
- `bz <x0> <y0> <cx> <cy> <x1> <y1> <fill_hex> <stroke_hex> <sw>` — quadratic Bezier
- `pg <fill_hex> <stroke_hex> <sw> <n> <x0> <y0> ...` — polygon / polyline
- `ar <cx> <cy> <r> <start_deg> <sweep_deg> <stroke> <sw>` — circular arc / gauge ring
- `tx <x> <y> <size> <color> <anchor> <str_id|tok>` — XML-escaped SVG text label
- `lg <x0> <y0> <x1> <y1> <c0> <c1>` — linear gradient backdrop fill
- `sv <str_id>` — save SVG + rasterize PNG (via Inkscape)

## Native-Compiled Compute & Sorting Opcodes (C11 `-O3`)
- `lr <dst> <ptr> <idx_reg>` | `lw <ptr> <idx_reg> <val_reg>` | `sw <ptr> <ia_reg> <ib_reg>`
- `shl` `shr` `xor` `ban` `bor` | `ic <dst> <reg> <imm>` | `dc <dst> <reg> <imm>`
- `lp <idx> <cnt> ... nl` | `wl <cond> ... nw` | `if <cond> ... en` | `L J B C R rv pr`

## Headless Engine Verification Commands
- Blender:  `blender --background --python script.py`
- Godot 4:  `godot --headless --path <proj_dir> --quit`
- Inkscape: `inkscape in.svg --export-type=png --export-filename=out.png`
- Facet++:    `facetc check <file.fpp>` / `facetc outline <file.fpp>` / `facetc fmt <file.fpp> --check` / `facetc disasm <file.fpp>` / `facetc test examples` / `facet-doctor --deep`
