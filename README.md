# HYUUMANOIDO

A desktop program for building humanoid 3D models from presets and fully custom options, exported ready to use (textured, rigged, with materials) for Blender and Unreal Engine.

See [docs/PLAN.md](docs/PLAN.md) for the full design and build phases.

Art styles aren't a fixed list: a style is a shareable preset (category `style`) holding shape offsets and a look (shading, outline, skin, eyes, hair). Realistic and Anime ship built in; make your own in the Style tab and save or share it like any preset.

Bodies come from the MakeHuman morph base or the **procedural generator**, which rebuilds the body segment by segment around its skeleton (head, neck, chest, waist, hips, arms, hands, legs, feet: each with its own length and thickness), going far past what the morphs reach while keeping the rig, blendshapes and exact height. **Fantasy parts** (horns, animal ears, tails with their own bones, fins, crests, tusks, wings) are generated to fit any body and export rigged in every format. The **randomizer** builds a new character from a seed for the parts you pick (Generate tab).

Characters can be **dressed** (Clothing tab). Garments are designed in the program (24 kinds, from T-shirts and coats to boots, gloves and hats, each with its own sliders), picked from MakeHuman's modelled CC0 clothes, or imported (OBJ, GLB, or FBX through Blender) and fitted to the body automatically. They come in nine fabrics with patterns or your own picture, stack in layers, follow every body slider, and export rigged with materials in every format. Shoe soles raise the character, but the height you type stays barefoot. Outfits are presets; imported garments are `.hyuugarment` files you can share.

**From picture…** in the top bar (or dropping or pasting a picture anywhere) makes a character from a drawing, render or photo of a figure. See [Characters from pictures](#characters-from-pictures).

## Layout

| Path | What |
|---|---|
| `crates/hyuu-core` | Character spec, constraints, presets, units, mesh helpers. The single source of truth. |
| `crates/hyuu-wasm` | `hyuu-core` compiled to WebAssembly for the live preview. |
| `crates/hyuu-export` | Exporters (GLB/glTF, OBJ, USD, VRM; FBX/.blend through Blender). |
| `crates/hyuu-vision` | Characters from pictures: the reader, fitting, colours, and the random characters the reader learns from. |
| `app/` | Tauri 2 desktop app: React + Three.js UI in `src/`, Rust shell in `src-tauri/`. |
| `tools/import-makehuman` | Converts MakeHuman's CC0 base mesh and targets into the `.hyab` asset pack. |
| `tools/render-thumbnails` | Draws the pictures of the built-in presets. |
| `tools/render-training`, `tools/train-image-reader` | Draw the training pictures and train the picture reader (only needed to change it). |
| `assets/reader/` | The trained picture reader. |
| `schemas/` | JSON Schemas for `.hyuu`, `.hyuupreset` and pack manifests (generated). |
| `assets/presets/` | Built-in presets, in the same format users share. |

## Requirements

Rust (stable) with the `wasm32-unknown-unknown` target, `wasm-pack`, Node 20+. Blender 4.2+ is optional and enables FBX/.blend export (found on PATH, in `Program Files\Blender Foundation`, in Steam, or through the `HYUU_BLENDER` environment variable).

## Quick start (Windows)

Double-click either file in the project folder. Each one checks the prerequisites (installing `wasm-pack` and the WASM target if missing) and builds the base mesh asset pack on first use.

- **`run-desktop.bat`**: runs the desktop app in development mode, with live reload of the UI.
- **`build-dist.bat`**: runs the tests, then builds release installers into `target\release\bundle\` (`msi\` and `nsis\`) and opens that folder. The installers show the disk space needed and available on their first page.

## Commands

First time only: download MakeHuman's CC0 base mesh, targets and system assets (eyes, teeth, hair, eyebrows, eyelashes, skin detail textures; about 410 MB of downloads in all) and build the asset pack (`app/public/assets/realistic.hyab`, about 34 MB, not committed). Add `--if-stale` to skip the build when the pack is already in the current format; the batch files do this.

```powershell
cargo run --release -p import-makehuman -- --fetch
```

Run the desktop app (builds the WASM core first):

```powershell
cd app; npm install; npm run tauri dev
```

UI only, in a browser:

```powershell
cd app; npm run dev
```

Tests:

```powershell
cargo test --workspace
```

The FBX/.blend round trip through Blender is skipped by default; run it with:

```powershell
cargo test -p hyuu-export --test real_export -- --ignored
```

After changing types in `crates/hyuu-core/src/spec.rs` or `preset.rs`, regenerate the schemas (a test fails until you do):

```powershell
cargo run -p hyuu-core --bin gen-schemas
```

## File formats

- **`.hyuu`**: a character. JSON; every option has a default, so a file only needs what it changes.
- **`.hyuupreset`**: one category of options (a nose, a fantasy race, a whole body). Data only, never scripts.
- **`.hyuupack`**: a zip of presets with a `manifest.json` (id, name, author, version, licence).

Built-in presets live in `assets/presets/` and are compiled into the program. In the desktop app, presets you save go to `%APPDATA%\com.hyuumanoido.app\presets\` (ids start with `user:`). Packs you install are copied to `%APPDATA%\com.hyuumanoido.app\packs\`. To share presets, tick them on the Presets tab and choose "Export selected as a pack"; their ids are renamed into the pack's own namespace (`packid:name`). A pack can only contain presets in its own namespace, so it can never replace a built-in preset or another pack's.

The program comes with about 300 of them. Every section has a **Presets** button that opens the preset browser: pictures, search and tags, with the character in view; "Put back" undoes what you tried. The Presets tab can browse all of them at once, and the randomizer (Generate tab) can build characters from presets, yours included.

After adding or changing a built-in preset, redraw the pictures (a test fails if one is missing):

```powershell
cargo run --release -p render-thumbnails
```

Add category names or ids at the end (`-- nose outfit`) to redraw only those.

## Export

**Export…** in the top bar writes the model into a folder you choose (desktop app only). Every format gets the same character:

| Format | Holds | Notes |
| --- | --- | --- |
| GLB | mesh, skeleton, 52 face blendshapes, PBR textures | One file. Imports into Blender, Unreal (Interchange), Unity, Godot, three.js. |
| glTF | the same | `.gltf` + `.bin` + PNG textures. |
| FBX | the same | Through Blender. Set up for Unreal: centimetres, armature named `Armature` (no extra root bone), textures embedded, DirectX normal map. |
| .blend | the same | Through Blender. Textures packed, skin subsurface on. |
| USD (`.usda`) | the same | UsdSkel skeleton and blendshapes, UsdPreviewSurface materials, PNG textures next to it. |
| OBJ | mesh and textures | No skeleton or blendshapes. |

- **Skeleton:** Unreal 5 mannequin bone names (`root`, `pelvis`, `spine_01`…`spine_05`, `clavicle_l`, `upperarm_l`, `thumb_01_l`…, `thigh_l`, `ball_l`, plus the `ik_*` bones), fitted to the body's own joints, so Unreal's IK Retargeter maps mannequin animations onto it automatically. Bones point along their own Y axis (Blender's convention), not Unreal's X, so retarget rather than share the mannequin skeleton asset. Weights come from MakeHuman's rig, at most 4 bones per vertex.
- **Face:** the ARKit 52 blendshapes (`jawOpen`, `eyeBlinkLeft`, `mouthSmileRight`…), baked from MakeHuman's face pose units. Eyes, teeth, tongue, eyebrows and eyelashes carry the shapes that move them. A few (`mouthClose`, `cheekPuff`, `mouthRoll*`) are approximations; there are no viseme shapes yet.
- **Textures:** skin colour, normal map (from pores, wrinkles and raised scars) and ORM (ambient occlusion from skin creases, roughness, metal 0), at 1K, 2K or 4K. Eyes, hair, eyebrows, eyelashes, teeth and tongue have their own materials.
- **LODs:** up to 4 lower-detail versions, each half the triangles of the one before, saved as separate files (`name_LOD1.glb`…). They keep the skeleton and blendshapes and share the full model's textures.
- The character file is stored inside every glTF/GLB (scene extras, `hyuumanoido_character`), so a model can be traced back to its settings.

## Characters from pictures

**From picture…** needs the desktop app. Everything runs on your computer; pictures are not sent anywhere.

1. Add a picture of one figure. Whole figures seen from the front work best. A sheet with several views on plain paper is split into its views, and up to 8 views can be used together.
2. The reader marks the joints and the outline. Drag any that are off. If it gets a picture wrong, **Place everything by hand** gives you points and an outline to put in place yourself.
3. Choose what to take (body, face, skin, hair, clothes, fantasy parts, art style) and where the height comes from: usual for the age, unchanged, or measured from something of known length that you mark.
4. **Make the character**: the program sets the options, poses the character like the picture and adjusts the body until the outlines line up. Compare the two side by side or on top of each other. The list shows every value with how sure the reader is; uncertain ones are marked. Lock values to keep your own and make it again.

The result is an ordinary character. Privates are never turned on by a picture, and are turned off if the figure looks under 18.

Hidden things are guesses: the body under loose clothes, the back of the head, the height. Expect a close starting point, not a copy. What to expect, measured on characters the program drew itself:

- **Reliable:** joints, which way the figure faces, art style, skin colour, wings, and the hairstyle and hat when the head is clear.
- **Often right, worth a look:** kind and length of clothes, sex, hair colour, horns, beards, animal ears, tails.
- **Rough or not read, set these yourself:** age and proportions (rough); body fat, muscle, bust size, face shape and features, eyebrows, fins (close to guesses).

How well it reads drawings and photos made elsewhere hasn't been measured.

**Readers…** adds a pose model of your own (ONNX, 17 COCO joints: MoveNet, HRNet, ViTPose, SimpleBaseline or RTMPose) for finding the joints. None come with the program; you see and accept its licence before a download.

To retrain the reader (after changing options, hairstyles or garments; NVIDIA card with 6 GB, about 50 GB of disk):

```powershell
cargo run --release -p render-training -- --out tools/train-image-reader/data/val --characters 500 --seed 7000000
cargo run --release -p render-training -- --out tools/train-image-reader/data/train --characters 20000 --seed 1000000
cd tools/train-image-reader; python -m venv .venv; .venv/Scripts/pip install -r requirements.txt --extra-index-url https://download.pytorch.org/whl/cu130
.venv/Scripts/python train.py; .venv/Scripts/python export.py
cargo test --release -p hyuu-vision --features onnx -- --nocapture
```

The last command also prints how well every option is read on characters the reader never saw. A test fails when the options no longer match the reader.

## Scars, birthmarks and tattoos

In **Skin & hair → Scars, birthmarks & tattoos**, pick a built-in one or your own picture (PNG with transparency, or on white; shrunk to 1024 px and stored inside the character file), then click on the body to place it. Size, rotation and strength are sliders; **Move** places it again. Decals are projected onto the skin in 3D, so they cross texture seams cleanly. Scars are also raised in the normal map and change the skin's roughness.

Add `"$schema": "<path>/schemas/preset.schema.json"` to a preset to get autocomplete and checking in editors such as VS Code.

## Hard rules

Privates are only allowed on adult bodies (18+). This is enforced in `hyuu-core` on every load, preset, edit, randomize and export, not only in the UI.
