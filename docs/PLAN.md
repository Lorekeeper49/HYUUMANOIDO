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

## Build phases
1. **Scaffold:** git init, Cargo workspace, Tauri + React app, schemas, `hyuu-core` spec and constraints module, with unit tests (including the privates age lock).
2. **MakeHuman import + morph engine:** import tool, binary asset format, morph evaluation in WASM, viewport with global sliders.
3. **Regions + presets:** all region options, L/R + mirror, preset save/load, packs, preset browser UI.
4. **Surface:** skin compositor, eyes/teeth/nails, hair, facial and body hair.
5. **Rig + export:** skeleton/weights, GLB, OBJ, USD, Blender bridge (FBX/.blend), LODs, facial blendshapes.
6. **Anime style:** style morph set, anime eyes and hair, toon/MToon materials, VRM export.
7. **Procedural:** implicit-body generator, shrink-wrap to template, fantasy parts, seeded randomizer.

## Verification
- `cargo test`: constraint tests (privates can never be enabled for a non-adult body through the UI, a preset, a pack, randomize or a hand-edited `.hyuu` file); schema round-trips; height tests (the measured height of the evaluated mesh matches the entered value within 1 mm for both generators and both art styles; ft/in ↔ cm conversion round-trips; the height read back from an exported GLB in Blender and UE is correct); golden tests (a fixed spec gives a fixed vertex hash and texture hash).
- Export checks: the Khronos `gltf-validator` on every GLB; a headless Blender script that imports GLB and FBX and checks bone count, morph count, materials and textures; a VRM validator.
- Manual checks: run the app (`npm run tauri dev`), drive the sliders and presets, then export and import the result into Blender and UE5. For UE, check that a mannequin animation retargets.
- Performance target: preview updates within one frame (<16 ms) while a slider is being dragged.

## Prerequisites to check before starting
Rust (stable) + `wasm-pack`, Node 20+, the Tauri 2 CLI, and optionally Blender 4.x for the bridge and test scripts. Also: download the MakeHuman 1.1 asset sources and confirm the CC0 licence on each asset folder before importing (recorded in `assets/LICENSES.md`).
