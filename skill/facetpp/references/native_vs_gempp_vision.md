# Native Vision vs Facet++ Vision — Decision Matrix

Always pick the cheapest, sharpest tool for the question you are asking — and combine them for characters and hero 3D assets.

| Question | Best Inspector | Why |
|---|---|---|
| Exact hex colors & palette % from references | **Facet++ (`facet-ref`)** | Deterministic median-cut RGB→hex quantization; zero color guessing. |
| Bounding box framing & width/height aspect ratio | **Facet++ (`facet-ref`)** | Exact pixel coordinates (`fg_bbox`, `subject_aspect_wh`). |
| Left/right symmetry score of a face or model | **Facet++ (`facet-ref`)** | Computes exact flipped luminance MSE (`0.0–1.0`). |
| Black/blown exposure or NaN shader pixels | **Facet++ (`facet-vision image`)** | Exact 16-bin luminance histogram & `nan_pixels` counter in <1 ms (accepts `.ppm`, `.png`, `.jpg`, `.jpeg`, `.webp`, `.bmp`, `.tga`). |
| Watertightness, non-manifold edges, flipped normals | **Facet++ (`facet-vision mesh`)** | Topological edge-count & signed-volume check; humans/VLMs miss single flipped tris. |
| Pairwise AABB clipping / z-fighting | **Facet++ (`facetc inspect`)** | Exact penetration depth `d` across every entity pair. |
| Frame-to-frame motion diff | **Facet++ (`facet-vision diff`)** | Exact MSE, PSNR, SSIM-lite, and changed-region AABB (accepts `.ppm`, `.png`, `.jpg`, `.jpeg`, `.webp`, `.bmp`, `.tga`). |
| "Does this match the target likeness and style?" | **Native (`read_file` PNG)** | Multimodal vision understands facial charm, likeness, and style. |
| "Are the lighting mood and silhouette appealing?" | **Native (`read_file` PNG)** | Holistic aesthetic judgment across a contact sheet. |
| "Are there tiny visual artifacts / ear-mask notches?" | **Native (`read_file` PNG)** | Catches subtle contour overlaps that global edge stats miss. |
| Animations, gameplay clips, cutscenes & videos | **Native video** (if supported) else **`facet-video-sheet --fps 3\|4\|5`** | Use 3–5 FPS timestamped spreadsheets when the AI cannot watch video directly (`3`=slow, `4`=standard, `5`=fast action). |

## Recommended Hybrid Reference Budget
1. Run `facet-ref fetch "<query>" --count 6 --slug <slug>` → saves **one** `contact_sheet.png` + `manifest.json`.
2. Read the compact JSON numbers first (palette hexes, `subject_aspect_wh`, `symmetry`, `edge_density`).
3. Call `read_file` **once** on `contact_sheet.png` (instead of 6 separate image calls!).
4. Build blockout → render/export → `facet-vision` gate → `read_file` compare → polish → `facet-ref clean <slug>`.
