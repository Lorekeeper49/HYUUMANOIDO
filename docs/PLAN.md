# HYUUMANOIDO — Humanoid Generator: Implementation Plan

## Context
A new project, built from scratch in an empty folder (`C:\local\other\HYUUMANOIDO`). HYUUMANOIDO is a desktop program that builds a 3D humanoid from user-chosen options and exports it ready to use: textured, rigged and with materials set up, for Blender and Unreal Engine. Each option has built-in presets and full manual control. Users can save their own presets as separate files and share them.

Decisions made with the user:
- **Platform:** standalone desktop app with a live 3D preview.
- **Output:** full body rig mapped to UE's mannequin, facial blendshapes (ARKit-style) and LODs.
- **Art styles are not limited to a fixed list.** A style is an option group like any other: built-in presets (Realistic and Anime ship first) plus full manual control, and users make their own styles and share them as files (see "Art styles").
- **Base mesh:** MakeHuman CC0 assets (base mesh, morph targets, skeleton). **Procedural generation** is also offered as an alternative way to build bodies.
- **"Race"** covers both real-world ancestry (blendable sliders, not fixed categories) and fantasy races (presets that can add structure such as ears, horns, tails or skin).
- **Hard rule:** privates are only allowed on adult bodies. The core engine enforces this on every load and export, not only in the UI.
- **Extra options added on top of the user's list:** age and proportions, skeletal frame, face detail and nails, skin detail and asymmetry.

## Tech stack
- **Tauri 2** desktop shell (Windows/macOS/Linux) with a **React + TypeScript** UI.
- **Three.js** viewport for the live preview (PBR and toon shading).
- **Rust core** (`hyuu-core`). It is the single source of truth for character evaluation, constraints, procedural generation, texture compositing and export. It compiles natively for export and to **WASM** for live preview in the webview, so the preview and the exported files can never disagree.
- Key crates: `gltf`/`gltf-json` (glTF writing), `meshopt` (LOD simplification), `image` (texture compositing), `serde` + `jsonschema` (spec and preset files).

## Repository layout
```
HYUUMANOIDO/
  app/                    Tauri app: src-tauri/ (Rust commands) + src/ (React UI, Three.js viewport)
  crates/hyuu-core/       spec model, constraints, morph engine, procedural, skin/texture, rig
  crates/hyuu-export/     GLB/glTF, OBJ+MTL, USD (usda), VRM 1.0, Blender bridge (FBX/.blend)
  crates/hyuu-vision/     characters from pictures: reading, fitting, training samples
  crates/hyuu-wasm/       wasm-bindgen wrapper of hyuu-core for the preview
  assets/
    base/realistic/       converted MakeHuman hm08 mesh, targets, skeleton, weights
    parts/                hair, brows, lashes, eyes, teeth, tongue, nails, fantasy parts
    presets/              built-in presets (same file format users get)
    reader/               the trained picture reader (ONNX) and its description
    LICENSES.md           provenance + licence for every asset
  schemas/                character.schema.json, preset.schema.json, pack.schema.json
  tools/import-makehuman/ converts MakeHuman .obj/.target/.mhskel/.weights into our binary format
  tools/render-thumbnails/ draws the pictures of the built-in presets
  tools/render-training/  draws the pictures the reader learns from
  tools/train-image-reader/ trains the reader (PyTorch) and writes assets/reader
  docs/
```

## Core data model
- **Character file** (`.hyuu`, JSON, versioned): the complete set of option values plus the chosen generator (morph or procedural), the random seed and the output settings.
- **Preset file** (`.hyuupreset`, JSON): one category (for example "Left hand") and the values for it. A preset can reference custom assets (morph targets, textures, hair meshes) stored next to it. Presets are **data only, never scripts**.
- **Preset pack** (`.hyuupack`, zip + `manifest.json`): name, author, version, licence and a list of presets and assets. Packs are loaded from a user folder (`%APPDATA%/HYUUMANOIDO/packs`) and the built-in set, and appear in each category's preset picker grouped by pack.
- Every file is checked against its JSON Schema on load. Unknown or invalid values are rejected with a clear message.

## Option categories (each one: presets + full custom)
- **Global:** body sex (a blend, not a switch), age, **exact height** (see below), overall proportions (head-to-body ratio, limb ratios), ancestry blend sliders, fantasy race, body color, body fat, muscles, asymmetry, randomize (seeded).
- **Art style:** a style preset (Realistic, Anime or any user or pack style) plus a strength, and full control of the style's shape offsets and look (see "Art styles").
- **Exact height input:** a typed field with a unit toggle, either **cm** or **ft + in** (for example 5 ft 9 in, which shows as 175.3 cm). A slider stays next to it. The value is stored in cm in the `.hyuu` file; the unit choice is a UI preference. The value is the standing height from sole to the top of the head, not counting hair, horns or crests. After every morph, art-style and procedural step, the core uniformly scales the body so this measurement matches exactly. Proportion and age sliders change body shape, never the final height. Exports use real-world units (glTF in meters, FBX for UE in cm), so the model comes into Blender and UE at its true size. The viewport shows a height ruler.
- **Skeletal frame:** neck length/thickness, shoulder width, hip/pelvis width, glutes, posture/spine curve.
- **Regions, left and right independent:** head, face (eyes: shape, color, iris; ears; nose; lips; jaw/chin; cheekbones), torso, bust, abdomen, arms, hands (fingernails), legs, feet (toenails). A "mirror L↔R" toggle per pair.
- **Surface:** skin tone (melanin/hemoglobin model plus a custom color), freckles, moles, wrinkles (driven by age), scars, birthmarks, vitiligo, tattoos (user image decals), skin texture/pores, eye color, hair color.
- **Hair:** scalp hairstyles, facial hair (real hair with its own length; only stubble is drawn on the skin), eyebrows, eyelashes, body hair (density maps plus optional hair cards).
- **Privates:** off by default; types are customizable. **Locked off unless the body is adult.** The constraint lives in `hyuu-core::constraints` and runs on every evaluation, preset load, randomize and export.
- **Clothing:** naked (the default) or dressed in layered garments: built-in, designed in the program, or the user's own (see "Clothing").
- **Output:** rig on/off, blendshapes, LOD count, texture resolution (1K–4K), formats.

## How bodies are built
1. **Morph generator (default):** the MakeHuman hm08 base mesh plus weighted morph targets. MakeHuman's macro targets cover sex, age, weight, muscle, height, proportions and ancestry. Region-level targets cover the parts. Left and right sides use vertex-group-masked targets.
2. **Procedural generator (option):** builds the body from its skeleton. Every segment (head, neck, chest, waist, hips, upper arm, forearm, hand, thigh, shin, foot) is a volume around its bone with its own length and thickness. Each template vertex is expressed in the coordinates of the segments it belongs to (along the bone and out from it) and rebuilt around the resized segments, blended by the rig weights, so joints stay smooth and the chain stays connected. Because the hm08 template is reshaped rather than replaced, procedural bodies keep the same topology, UVs, rig weights and blendshapes and stay export-ready, while lengths and thicknesses go far past what the MakeHuman targets reach (each value is a factor: +1 = 1.6×, −1 = 1/1.6). Every other option (morphs, regions, style) still applies underneath, and the exact height is applied last. (An earlier idea, implicit shapes meshed with surface nets and shrink-wrapped back onto the template, was dropped: it lost detail such as fingers and the face for no gain.)
3. **Fantasy parts (any generator):** horns (straight, curved, ram, antlers), animal ears (cat, fox, wolf, rabbit), tails (cat, fox, reptile, demon with a spade tip), fins (back, forearms, calves, head), crests (spikes, ridge, feathers), tusks and wings (feathered, bat, butterfly, dragonfly). Each is generated from its settings (size, length, thickness, curve, spread, tilt, placement...) as a mesh swept along a centre line and placed on the finished body, so it fits any head or body. Colours are automatic (horn, ivory, hair or skin colour) or chosen. Every vertex follows a body vertex for skinning; a tail gets its own chain of bones (`tail_01`..`tail_05`, under the pelvis). Like hair, parts don't count towards the height. Fantasy race presets can add them (orc tusks, demonkin horns and tail...).
4. **Seeded randomizer:** a new character from a seed, for the parts the user picks (body, face, skin and eyes, hair, fantasy parts), keeping sex, age or height if asked, with a variety amount. The same seed and choices always give the same character. Random ages are adults; privates are never touched, and the result is validated like any edit.
5. **Art style layer:** the character's style adds its shape offsets on top of the user's own values (same hm08 topology, so the rig, blendshapes and exact height still work) and sets the look of skin, eyes, hair and shading.

## Materials and textures
- A layered skin compositor in Rust: tone base, then detail layers (freckles, moles, scars, birthmarks, vitiligo masks, tattoo decals), then age-driven wrinkle normals. Output is a PBR set: base color, normal, roughness, AO and a subsurface mask.
- Toon styles output flat or ramp colors plus MToon parameters.
- Eyes, teeth, tongue and nails get their own materials.

## Rig, blendshapes, LODs
- The MakeHuman game-engine skeleton, renamed and oriented to match **UE5's mannequin** so animations retarget directly. Blender gets the same armature.
- Facial blendshapes: the ARKit 52-shape set plus visemes, first baked from MakeHuman face-rig poses, then refined by hand in Blender (an art task, tracked separately).
- LODs are generated with `meshopt`, with skin weights and blendshapes carried over.

## Export
- **GLB/glTF 2.0 (primary):** imports natively into Blender and UE5 (Interchange). Embedded PBR textures, skeleton, morphs, LODs.
- **OBJ + MTL:** static mesh with textures.
- **USD (.usda).**
- **VRM 1.0:** for VTuber/VRChat-style use, any style (toon styles get MToon materials).
- **FBX and .blend:** through an optional **Blender bridge**. If Blender is installed, the app runs it headless with a bundled script that imports the GLB and saves FBX (UE-compatible settings) or .blend with node-based materials. If Blender isn't found, the option shows a "Blender not found" note.

## Art styles
A style is not a separate base mesh or a hard-coded mode: it is data on top of the shared body, so any number of styles can exist side by side.

**What a style holds:**
- **Shape offsets:** values for the same controls the editor already has (proportions such as head size and leg length, the skeletal frame, and every face and body region control: eye size and spacing, nose, mouth, jaw, cheeks and so on). They are added on top of the character's own values, so every slider keeps working inside the style. Privates are never part of a style.
- **Look:** shading (realistic PBR or toon), toon shadow tone and softness, outline width and colour, skin detail (full pores and wrinkles down to flat colour), blush and lip tint, eye style (realistic or drawn anime iris, with iris size and highlights) and hair detail (full strands down to flat colour with crisp cut-out edges).
- **Strength:** each character sets how strongly its style applies (0 looks realistic). Typed values may go past the slider like everywhere else.

**Presets and files:** styles use the preset system (category `style`): Realistic and Anime ship as built-in style presets, users save their own from the editor, and styles travel in `.hyuupreset` files and preset packs like every other preset. A `.hyuu` file stores the full style values, so a character opens the same way on a machine that doesn't have the style's preset file.

**Editor:** a Style section with the style picker, strength, the look settings and the shape offsets (the same sliders as the region panels, grouped by region).

**Rules:** a style passes through validation like any preset (known controls only, values within the limits) and can't change the exact height, which is applied after it.

## Image to character
Drop in or paste a picture of a humanoid (concept art, a full-body drawing, a turnaround sheet, a render or a photo) and the program sets the options to recreate it as closely as it can. The result is an ordinary character: every value stays on its slider, and anything can be adjusted afterwards.

**Built-in reader (default, ships with the app, works offline).** Our own model, trained only on images the program renders itself:
- **Training data comes from the generator.** Random characters (random specs and the built-in presets, poses from the rig, cameras, lighting, hair, skin) are rendered in many looks: realistic, anime/toon, flat colour, line art, pencil sketch, painterly filters, random backgrounds. Each render's exact option values are known, so there is no hand labelling and no third-party data. Everything the model learns from is ours, so it can ship under the project's licence.
- **Network:** a small vision backbone with several outputs: 2D keypoints (the rig's joints), a silhouette and part mask (skin, hair, clothing, background), and the option values with a confidence for each one. Trained in PyTorch (`tools/train-image-reader/`), exported to ONNX and run inside the desktop app with ONNX Runtime (CPU, or GPU when there is one). It is a few tens of MB.
- **Refinement (analysis by synthesis):** the rough guess is then refined in `hyuu-core`. The model is posed to the found keypoints, its silhouette and part masks are rendered, and the option values are adjusted until they line up with the picture (derivative-free optimiser, priors keep values plausible). This step needs no AI at all. It also works with keypoints and an outline the user drags into place by hand, for pictures the reader gets wrong.
- **Colours** are sampled from the masked regions: skin tone is converted back to melanin/hemoglobin (or the custom colour for fantasy skin), plus hair colour and, when visible, eye colour. Hair, eyebrow and facial hair styles are picked as the closest installed style, and visible clothing as the closest garments (designer garments are adjusted to match).

**What comes back.** The values go into the editor like a preset, through the same validation and constraints. A side-by-side view (picture | model, with an overlay slider) shows how well they match. Each option gets a confidence; low-confidence ones are flagged (for example the body under loose clothing, or the hidden back of the head). Values the user locks (for example a typed height) are kept fixed while it fits. A height can't be read from a single picture, so it is taken from the typed value or a reference the user marks (for example "this figure is 180 cm"). Several views (front/side/back sheets) can be used together for a better fit. Stylised art is matched with the anime style and, past what the morphs can reach, with the procedural generator and fantasy parts.

**Safety rules hold.** Import never turns privates on; it keeps the user's current setting, and the adult-only constraint applies as everywhere else (a figure read as under 18 has privates locked off).

**Downloaded readers (optional).** A settings page can add a third-party model the user downloads on request (for example a pose-keypoint or body-shape estimator in ONNX form). Its licence is shown before the download, and none is bundled. Many body-shape estimators are built on SMPL/SMPL-X, whose licences forbid commercial use, so those stay user-supplied only. Whatever model is used, it only feeds the same refinement step, so results stay consistent.

**Accuracy is measured, not assumed:** a held-out set of synthetic renders, plus a small hand-checked set of real concept art (used only for testing), with per-option error reported in the test suite.

**As built (phase 10):** `hyuu-vision` (reading, fitting, importing), `tools/render-training`, `tools/train-image-reader`, and the "From picture…" window. The reader is 20 MB, runs on the processor and was trained for 8 passes over 80,000 views (whole and close-up) of 20,000 random dressed characters.
- *Measured on characters it never saw* (`crates/hyuu-vision/tests/accuracy.rs`, 60 front views): joints 0.35% of the picture off, facing 2° off; art style 58, hairstyle 52, bottoms 56 and tops 47 of 60 right. Share of the differences between characters it explains: skin tone 80%, hair colour 45%, sex 40%, age 23%, head size 20%, shoulders 19%, hips 17%.
- *Parts few characters have* (4,000 harder pictures; noticed in the whole picture / in the close-up of the head): wings 90/67%, horns 56/80%, animal ears 41/71%, tails 41/51%, beards 29/68%, tusks 15/65%, crests 17/48%, fins 5/9%. It says one is there when it isn't in under 1%.
- *Not readable:* body fat, muscle, bust size and most face values stay close to a guess. From no fat to the most, the waist only goes from 17% to 19% of the height, a few pixels at 256 x 256 and under clothes, and even exact joints and outlines don't tell them apart. The reader can't tell eye colour either, so it is taken from the picture's own pixels when the eyes are large enough (about a third less error). Unusual skin (red, blue...) is also taken straight from the picture. A second training run with a larger body part of the network did no better and was dropped.
- *A picture into a character:* over 30 pictures the error in fat, proportions, shoulders and hips together fell from 1.76 (default character) to 1.60 (read) and 1.54 (fitted).
- *Not done:* matching the built-in suits and other ready-made clothes (a suit becomes a bodysuit in its colour), patterns on clothes, the hand-checked set of real concept art, so results on outside pictures aren't measured; running on the graphics card; body-shape models as downloaded readers (pose models only).

## Clothing
Characters can be dressed instead of naked. Clothing is an optional layer: none (naked, the default), or one or more garments worn in layers. Every garment follows the body through every morph, every art style and the procedural generator, and exports rigged with the body.

**Where garments come from:**
- **Built-in garments** from the MakeHuman CC0 assets (casual and work suits, shirts, trousers, shoes, hats...), converted by the import tool the same way hair is.
- **Garment designer (made in the program):** parametric clothes built on the body surface: tops (t-shirt, shirt, tank top, hoodie, jacket, coat), bottoms (trousers, shorts, skirt), dresses, underwear and swimwear, socks, shoes and boots, gloves, hats. Each has sliders such as sleeve length, neckline, hem length, fit (skin-tight to loose), thickness, cuffs and slits. Because they are generated from the body, they fit any body, fantasy ones included.
- **Your own clothes:** import a garment modelled around the neutral base body (OBJ or glTF/GLB, FBX through the Blender bridge). The program binds it to the body automatically (each vertex pinned to the nearest body triangles, like MakeHuman's `.mhclo`), so it then fits every character. The skin it covers closely is hidden automatically (a switch per garment turns that off).
- Imported garments are saved as `.hyuugarment` files (mesh, binding, texture) that can be shared as they are; designed garments are only settings, so they travel inside characters and outfit presets.

**Materials:** a colour per garment, fabric presets (cotton, denim, knit, leather, silk/satin, latex, metal and chain mail for armour), patterns or a picture of the user's own (stripes, plaid, logos), roughness and sheen, and toon/MToon versions for toon styles.

**Fitting rules:**
- Layers (underwear, base, outer, coat, accessories): each layer is pushed just outside the ones under it, so nothing pokes through.
- Body areas fully covered by tight clothes are hidden, which also saves triangles in exports.
- Shoes don't change the entered height (it is still measured barefoot); the ruler can also show the height in shoes.
- Clothing never changes the privates rule: privates stay locked off on bodies under 18 whether clothed or not.

**Export:** each garment is its own mesh, skinned to the same skeleton (weights taken from the body under it), with the body's blendshapes carried over where they move it, plus LODs and materials. VRM gets MToon garments. Skirts and long coats follow the thighs; spring bones that make them swing are not done yet.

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
- **Outfits (about 20; the first 14 came with phase 8):** casual, formal, work, athletic, swimwear, sleepwear, plus fantasy adventurer, armour and robes, and anime school/idol-style looks (our own designs).
- **Art styles:** Realistic, Anime, plus a few more (for example semi-realistic, chibi, western cartoon, painterly toon).
- **Output:** Unreal Engine, Blender, Unity/Godot, web/three.js (small textures, LODs), static mesh (OBJ).

**Rules for every built-in preset:**
- Named and tagged by what it looks like ("Broad nose", "Hooded eyes"), never by ethnicity or nationality. Ancestry stays on the blend sliders, so presets can't turn into stereotypes.
- Has a name, a description, tags and a thumbnail. Thumbnails are rendered by a build tool from the preset applied to a neutral character, so they always match the current build.
- Released as CC0, so users can copy, change and republish them in their own packs (recorded in `assets/LICENSES.md`).
- Checked by tests: every preset passes schema validation and the constraints, applies cleanly to several different characters, actually changes something, has a unique id and thumbnail, and every category meets its minimum count.

**Preset browser upgrade:** pickers show the thumbnails, with search and tag filters (build, age, style, fantasy), and the randomizer can draw from presets as well as from sliders.

**As built (phase 9):** 304 presets in 31 categories; the minimum per category is in `crates/hyuu-core/tests/preset_library.rs`.
- *Applying:* a preset replaces its own section, so trying one after another never piles up. A whole-body preset starts a new character (the name and export settings stay, and the art style unless the preset has one). A fantasy race remembers what it changed, so removing it puts that back.
- *Thumbnails:* drawn in software by `crates/hyuu-export/src/thumbnail.rs` on a neutral adult who is always clothed. `cargo run --release -p render-thumbnails` redraws them into `app/public/thumbnails` (about 50 s, 2.4 MB). Presets of the user and of packs are drawn by the desktop app when first shown, and cached. Privates and export settings have no picture.
- *Browser:* a drawer beside the options, so the character stays in view; search, tags, source, "Put back" to undo what was tried.
- *Randomizer:* can start from presets (built-in, own and packs) and pick an outfit. Old seeds give the same characters when both are off.
- *Also done on the way:* the posture slider now bends the spine; hair goes under hats and hoods; dresses hang over leggings; giants and tiny characters get clothes in proportion; loose tops hang from the chest instead of following it, and skin can't show through.
- *Added later (before phase 10):* wings as a fantasy part (the fairy has them now), and beards made of hair instead of painted skin, with long beard, chin curtain, handlebar and mutton chop presets.

## Build phases
1. **Scaffold:** git init, Cargo workspace, Tauri + React app, schemas, `hyuu-core` spec and constraints module, with unit tests (including the privates age lock).
2. **MakeHuman import + morph engine:** import tool, binary asset format, morph evaluation in WASM, viewport with global sliders.
3. **Regions + presets:** all region options, L/R + mirror, preset save/load, packs, preset browser UI.
4. **Surface:** skin compositor, eyes/teeth/nails, hair, facial and body hair.
5. **Rig + export:** skeleton/weights, GLB, OBJ, USD, Blender bridge (FBX/.blend), LODs, facial blendshapes, skin normal/roughness maps, decals (scars, birthmarks, tattoos, placed by clicking on the model).
6. **Art styles:** the style system (shape offsets + look, style presets, strength, Style section in the editor), built-in Realistic and Anime styles, anime eyes and hair, toon shading with outlines in the viewport, toon/MToon materials, VRM export.
7. **Procedural:** segment-based procedural generator on the template (lengths and thicknesses per segment), fantasy parts (horns, animal ears, tails with bones, fins, crests, tusks) in the preview and every export, seeded randomizer, procedural-shape and fantasy-parts preset categories with built-in presets, more fantasy races.
8. **Clothing:** garment file format and body binding, MakeHuman clothes in the import tool, garment designer (parametric tops, bottoms, dresses, underwear, shoes, gloves, hats), importing the user's own garments with automatic binding, layering and body hiding, fabric materials (PBR and toon), clothed export in every format, outfit presets.
9. **Built-in preset library:** fill every category to its target size (see "Built-in preset library"), thumbnail renderer, preset browser with thumbnails, search and tags, preset tests, randomizer drawing from presets. Comes after anime, procedural and clothing so presets can use those features.
10. **Image to character:** synthetic training-data renderer, built-in image reader (train, export to ONNX, run in the app), analysis-by-synthesis refinement and manual keypoint mode, colour sampling, multi-view sheets, side-by-side compare UI, optional downloaded readers, accuracy test set.

## Verification
- `cargo test`: constraint tests (privates can never be enabled for a non-adult body through the UI, a preset, a pack, randomize or a hand-edited `.hyuu` file); schema round-trips; height tests (the measured height of the evaluated mesh matches the entered value within 1 mm for both generators and every built-in art style; ft/in ↔ cm conversion round-trips; the height read back from an exported GLB in Blender and UE is correct); golden tests (a fixed spec gives a fixed vertex hash and texture hash).
- Export checks: the Khronos `gltf-validator` on every GLB; a headless Blender script that imports GLB and FBX and checks bone count, morph count, materials and textures; a VRM validator.
- Manual checks: run the app (`npm run tauri dev`), drive the sliders and presets, then export and import the result into Blender and UE5. For UE, check that a mannequin animation retargets.
- Performance target: preview updates within one frame (<16 ms) while a slider is being dragged.

## Prerequisites to check before starting
Rust (stable) + `wasm-pack`, Node 20+, the Tauri 2 CLI, and optionally Blender 4.x for the bridge and test scripts. Also: download the MakeHuman 1.1 asset sources and confirm the CC0 licence on each asset folder before importing (recorded in `assets/LICENSES.md`).

For Phase 10 only (development, not needed by users): Python 3 + PyTorch with CUDA to train the image reader. This PC has an RTX 3060 Laptop GPU (6 GB) and 16 GB RAM, enough to train a compact model at moderate resolution in roughly a day of GPU time; the finished model ships inside the app and runs on any user's machine, GPU or not.
