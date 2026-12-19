# HYUUMANOIDO — Humanoid Generator: Implementation Plan

## Context
A new project, built from scratch in an empty folder (`C:\local\other\HYUUMANOIDO`). HYUUMANOIDO is a desktop program that builds a 3D humanoid from user-chosen options and exports it ready to use: textured, rigged and with materials set up, for Blender and Unreal Engine. Each option has built-in presets and full manual control. Users can save their own presets as separate files and share them.

Decisions made with the user:
- **Platform:** standalone desktop app with a live 3D preview.
- **Output:** full body rig mapped to UE's mannequin, facial blendshapes (ARKit-style) and LODs.
- **Art styles at launch:** realistic + anime, with the system built so more styles can be added later.
- **Base mesh:** MakeHuman CC0 assets (base mesh, morph targets, skeleton). **Procedural generation** is also offered as an alternative way to build bodies.
- **"Race"** covers both real-world ancestry (blendable sliders, not fixed categories) and fantasy races (presets that can add structure such as ears, horns, tails or skin).
- **Hard rule:** privates are only allowed on adult bodies. The core engine enforces this on every load and export, not only in the UI.
- **Extra options added on top of the user's list:** age and proportions, skeletal frame, face detail and nails, skin detail and asymmetry.

## Tech stack
- **Tauri 2** desktop shell (Windows/macOS/Linux) with a **React + TypeScript** UI.
- **Three.js** viewport for the live preview (PBR and toon shading).
- **Rust core** (`hyuu-core`). It is the single source of truth for character evaluation, constraints, procedural generation, texture compositing and export. It compiles natively for export and to **WASM** for live preview in the webview, so the preview and the exported files can never disagree.
- Key crates: `gltf`/`gltf-json` (glTF writing), `meshopt` (LOD simplification), `fast-surface-nets` (procedural meshing), `image` (texture compositing), `serde` + `jsonschema` (spec and preset files).

## Repository layout
```
HYUUMANOIDO/
  app/                    Tauri app: src-tauri/ (Rust commands) + src/ (React UI, Three.js viewport)
  crates/hyuu-core/       spec model, constraints, morph engine, procedural, skin/texture, rig
  crates/hyuu-export/     GLB/glTF, OBJ+MTL, USD (usda), VRM 1.0, Blender bridge (FBX/.blend)
  crates/hyuu-wasm/       wasm-bindgen wrapper of hyuu-core for the preview
  assets/
    base/realistic/       converted MakeHuman hm08 mesh, targets, skeleton, weights
    base/anime/           anime style morph set + toon materials (same topology)
    parts/                hair, brows, lashes, eyes, teeth, tongue, nails, fantasy parts
    presets/              built-in presets (same file format users get)
    LICENSES.md           provenance + licence for every asset
  schemas/                character.schema.json, preset.schema.json, pack.schema.json
  tools/import-makehuman/ converts MakeHuman .obj/.target/.mhskel/.weights into our binary format
  docs/
```

## Core data model
- **Character file** (`.hyuu`, JSON, versioned): the complete set of option values plus the chosen generator (morph or procedural), the random seed and the output settings.
- **Preset file** (`.hyuupreset`, JSON): one category (for example "Left hand") and the values for it. A preset can reference custom assets (morph targets, textures, hair meshes) stored next to it. Presets are **data only, never scripts**.
- **Preset pack** (`.hyuupack`, zip + `manifest.json`): name, author, version, licence and a list of presets and assets. Packs are loaded from a user folder (`%APPDATA%/HYUUMANOIDO/packs`) and the built-in set, and appear in each category's preset picker grouped by pack.
- Every file is checked against its JSON Schema on load. Unknown or invalid values are rejected with a clear message.

## Option categories (each one: presets + full custom)
- **Global:** body sex (a blend, not a switch), age, **exact height** (see below), overall proportions (head-to-body ratio, limb ratios), ancestry blend sliders, fantasy race, body color, body fat, muscles, art style, asymmetry, randomize (seeded).
- **Exact height input:** a typed field with a unit toggle, either **cm** or **ft + in** (for example 5 ft 9 in, which shows as 175.3 cm). A slider stays next to it. The value is stored in cm in the `.hyuu` file; the unit choice is a UI preference. The value is the standing height from sole to the top of the head, not counting hair, horns or crests. After every morph, art-style and procedural step, the core uniformly scales the body so this measurement matches exactly. Proportion and age sliders change body shape, never the final height. Exports use real-world units (glTF in meters, FBX for UE in cm), so the model comes into Blender and UE at its true size. The viewport shows a height ruler.
- **Skeletal frame:** neck length/thickness, shoulder width, hip/pelvis width, glutes, posture/spine curve.
- **Regions, left and right independent:** head, face (eyes: shape, color, iris; ears; nose; lips; jaw/chin; cheekbones), torso, bust, abdomen, arms, hands (fingernails), legs, feet (toenails). A "mirror L↔R" toggle per pair.
- **Surface:** skin tone (melanin/hemoglobin model plus a custom color), freckles, moles, wrinkles (driven by age), scars, birthmarks, vitiligo, tattoos (user image decals), skin texture/pores, eye color, hair color.
- **Hair:** scalp hairstyles, facial hair, eyebrows, eyelashes, body hair (density maps plus optional hair cards).
- **Privates:** off by default; types are customizable. **Locked off unless the body is adult.** The constraint lives in `hyuu-core::constraints` and runs on every evaluation, preset load, randomize and export.
- **Output:** rig on/off, blendshapes, LOD count, texture resolution (1K–4K), formats.

## How bodies are built
1. **Morph generator (default):** the MakeHuman hm08 base mesh plus weighted morph targets. MakeHuman's macro targets cover sex, age, weight, muscle, height, proportions and ancestry. Region-level targets cover the parts. Left and right sides use vertex-group-masked targets.
2. **Procedural generator (option):** builds the body from the skeleton. Each bone gets implicit shapes (capsules/ellipsoids, smooth-unioned per region and driven by the same option values), which are meshed with surface nets. The result is then **shrink-wrapped onto the hm08 template**. That way procedural bodies keep the same topology, UVs, rig weights and blendshapes, and stay export-ready. Procedural mode also generates fantasy parts (horns, tails, pointed or animal ears, fins, crests) as separate meshes, plus shapes beyond what the MakeHuman targets can reach.
3. **Art style layer:** anime is a style morph set on the same hm08 topology (larger eyes, simplified nose and mouth, stylized proportions), plus an anime eye module, hair cards and toon (MToon) materials. Future styles plug in the same way.

## Materials and textures
- A layered skin compositor in Rust: tone base, then detail layers (freckles, moles, scars, birthmarks, vitiligo masks, tattoo decals), then age-driven wrinkle normals. Output is a PBR set: base color, normal, roughness, AO and a subsurface mask.
- The anime style outputs flat or ramp colors plus MToon parameters.
- Eyes, teeth, tongue and nails get their own materials.

## Rig, blendshapes, LODs
- The MakeHuman game-engine skeleton, renamed and oriented to match **UE5's mannequin** so animations retarget directly. Blender gets the same armature.
- Facial blendshapes: the ARKit 52-shape set plus visemes, first baked from MakeHuman face-rig poses, then refined by hand in Blender (an art task, tracked separately).
- LODs are generated with `meshopt`, with skin weights and blendshapes carried over.

## Export
- **GLB/glTF 2.0 (primary):** imports natively into Blender and UE5 (Interchange). Embedded PBR textures, skeleton, morphs, LODs.
- **OBJ + MTL:** static mesh with textures.
- **USD (.usda).**
- **VRM 1.0:** for the anime style (VTuber/VRChat-style use).
- **FBX and .blend:** through an optional **Blender bridge**. If Blender is installed, the app runs it headless with a bundled script that imports the GLB and saves FBX (UE-compatible settings) or .blend with node-based materials. If Blender isn't found, the option shows a "Blender not found" note.

## Image to character
Drop in or paste a picture of a humanoid (concept art, a full-body drawing, a turnaround sheet, a render or a photo) and the program sets the options to recreate it as closely as it can. The result is an ordinary character: every value stays on its slider, and anything can be adjusted afterwards.

**Built-in reader (default, ships with the app, works offline).** Our own model, trained only on images the program renders itself:
- **Training data comes from the generator.** Random characters (random specs and the built-in presets, poses from the rig, cameras, lighting, hair, skin) are rendered in many looks: realistic, anime/toon, flat colour, line art, pencil sketch, painterly filters, random backgrounds. Each render's exact option values are known, so there is no hand labelling and no third-party data. Everything the model learns from is ours, so it can ship under the project's licence.
- **Network:** a small vision backbone with several outputs: 2D keypoints (the rig's joints), a silhouette and part mask (skin, hair, clothing, background), and the option values with a confidence for each one. Trained in PyTorch (`tools/train-image-reader/`), exported to ONNX and run inside the desktop app with ONNX Runtime (CPU, or GPU when there is one). It is a few tens of MB.
- **Refinement (analysis by synthesis):** the rough guess is then refined in `hyuu-core`. The model is posed to the found keypoints, its silhouette and part masks are rendered, and the option values are adjusted until they line up with the picture (derivative-free optimiser, priors keep values plausible). This step needs no AI at all. It also works with keypoints and an outline the user drags into place by hand, for pictures the reader gets wrong.
- **Colours** are sampled from the masked regions: skin tone is converted back to melanin/hemoglobin (or the custom colour for fantasy skin), plus hair colour and, when visible, eye colour. Hair, eyebrow and facial hair styles are picked as the closest installed style.

**What comes back.** The values go into the editor like a preset, through the same validation and constraints. A side-by-side view (picture | model, with an overlay slider) shows how well they match. Each option gets a confidence; low-confidence ones are flagged (for example the body under loose clothing, or the hidden back of the head). Values the user locks (for example a typed height) are kept fixed while it fits. A height can't be read from a single picture, so it is taken from the typed value or a reference the user marks (for example "this figure is 180 cm"). Several views (front/side/back sheets) can be used together for a better fit. Stylised art is matched with the anime style and, past what the morphs can reach, with the procedural generator and fantasy parts.

**Safety rules hold.** Import never turns privates on; it keeps the user's current setting, and the adult-only constraint applies as everywhere else (a figure read as under 18 has privates locked off).

**Downloaded readers (optional).** A settings page can add a third-party model the user downloads on request (for example a pose-keypoint or body-shape estimator in ONNX form). Its licence is shown before the download, and none is bundled. Many body-shape estimators are built on SMPL/SMPL-X, whose licences forbid commercial use, so those stay user-supplied only. Whatever model is used, it only feeds the same refinement step, so results stay consistent.

**Accuracy is measured, not assumed:** a held-out set of synthetic renders, plus a small hand-checked set of real concept art (used only for testing), with per-option error reported in the test suite.

## Built-in preset library
The app ships with a full set of premade presets, so every category's picker is useful on first launch. They use the same `.hyuupreset` format users get, live in `assets/presets/<category>/`, are compiled into the program and show up as the "Built-in" pack. Each phase adds a few presets for the options it brings; one phase is set aside to fill out the whole library.

**What ships (target sizes):**
- **Full body (about 30 starting characters):** a spread of body sex, age, build (slim, average, athletic, bodybuilder, heavy, petite, tall, stocky) and height, plus elderly and child/teen bodies, fantasy characters and anime characters. Each one is a complete, good-looking character to start from.
- **Global and proportions:** realistic (7.5 heads tall), heroic (8 heads), stylised/chibi, child proportions.
- **Fantasy races (about 15):** elf, dark elf, orc, goblin, dwarf, halfling, giant, ogre, troll, horned demonkin, cat/wolf/fox beastfolk, lizardfolk, merfolk, fairy, ghoul. Generic names and our own designs only; nothing taken from a specific game or franchise.
- **Frame:** slender, average, broad, stocky, lanky, hunched/old.
- **Face regions (6–10 each):** head, eyes, ears, nose, mouth, jaw, cheeks (for example hooded eyes, almond eyes, button nose, Roman nose, full lips, square jaw, high cheekbones).
- **Body regions (4–8 each):** torso, chest, abdomen, arm, hand, leg, foot (for example toned abs, soft belly, muscular arms, long fingers).
- **Skin:** tones across the whole real-world range (light to deep, with warm/neutral/cool undertones) plus fantasy tones (green, grey, blue, red, pale undead); skin details such as clear, freckled, weathered, aged, battle-scarred and tattooed.
- **Hair:** hairstyle + colour combinations, facial hair (stubble, short beard, full beard, goatee, moustache), eyebrows, eyelashes, body hair levels.
- **Privates:** a few adult-only presets. The core refuses them on bodies under 18, as everywhere else.
- **Output:** Unreal Engine, Blender, Unity/Godot, web/three.js (small textures, LODs), static mesh (OBJ).

**Rules for every built-in preset:**
- Named and tagged by what it looks like ("Broad nose", "Hooded eyes"), never by ethnicity or nationality. Ancestry stays on the blend sliders, so presets can't turn into stereotypes.
- Has a name, a description, tags and a thumbnail. Thumbnails are rendered by a build tool from the preset applied to a neutral character, so they always match the current build.
- Released as CC0, so users can copy, change and republish them in their own packs (recorded in `assets/LICENSES.md`).
- Checked by tests: every preset passes schema validation and the constraints, applies cleanly to several different characters, actually changes something, has a unique id and thumbnail, and every category meets its minimum count.

**Preset browser upgrade:** pickers show the thumbnails, with search and tag filters (build, age, style, fantasy), and the randomizer can draw from presets as well as from sliders.

## Build phases
1. **Scaffold:** git init, Cargo workspace, Tauri + React app, schemas, `hyuu-core` spec and constraints module, with unit tests (including the privates age lock).
2. **MakeHuman import + morph engine:** import tool, binary asset format, morph evaluation in WASM, viewport with global sliders.
3. **Regions + presets:** all region options, L/R + mirror, preset save/load, packs, preset browser UI.
4. **Surface:** skin compositor, eyes/teeth/nails, hair, facial and body hair.
5. **Rig + export:** skeleton/weights, GLB, OBJ, USD, Blender bridge (FBX/.blend), LODs, facial blendshapes, skin normal/roughness maps, decals (scars, birthmarks, tattoos, placed by clicking on the model).
6. **Anime style:** style morph set, anime eyes and hair, toon/MToon materials, VRM export.
7. **Procedural:** implicit-body generator, shrink-wrap to template, fantasy parts, seeded randomizer.
8. **Built-in preset library:** fill every category to its target size (see "Built-in preset library"), thumbnail renderer, preset browser with thumbnails, search and tags, preset tests, randomizer drawing from presets. Comes after anime and procedural so anime and fantasy presets can use those features.
9. **Image to character:** synthetic training-data renderer, built-in image reader (train, export to ONNX, run in the app), analysis-by-synthesis refinement and manual keypoint mode, colour sampling, multi-view sheets, side-by-side compare UI, optional downloaded readers, accuracy test set.

## Verification
- `cargo test`: constraint tests (privates can never be enabled for a non-adult body through the UI, a preset, a pack, randomize or a hand-edited `.hyuu` file); schema round-trips; height tests (the measured height of the evaluated mesh matches the entered value within 1 mm for both generators and both art styles; ft/in ↔ cm conversion round-trips; the height read back from an exported GLB in Blender and UE is correct); golden tests (a fixed spec gives a fixed vertex hash and texture hash).
- Export checks: the Khronos `gltf-validator` on every GLB; a headless Blender script that imports GLB and FBX and checks bone count, morph count, materials and textures; a VRM validator.
- Manual checks: run the app (`npm run tauri dev`), drive the sliders and presets, then export and import the result into Blender and UE5. For UE, check that a mannequin animation retargets.
- Performance target: preview updates within one frame (<16 ms) while a slider is being dragged.

## Prerequisites to check before starting
Rust (stable) + `wasm-pack`, Node 20+, the Tauri 2 CLI, and optionally Blender 4.x for the bridge and test scripts. Also: download the MakeHuman 1.1 asset sources and confirm the CC0 licence on each asset folder before importing (recorded in `assets/LICENSES.md`).

For Phase 9 only (development, not needed by users): Python 3 + PyTorch with CUDA to train the image reader. This PC has an RTX 3060 Laptop GPU (6 GB) and 16 GB RAM, enough to train a compact model at moderate resolution in roughly a day of GPU time; the finished model ships inside the app and runs on any user's machine, GPU or not.
