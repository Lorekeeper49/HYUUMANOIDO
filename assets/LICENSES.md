# Asset provenance and licences

Every asset HYUUMANOIDO ships or generates from must be listed here.

## MakeHuman base mesh and morph targets

- **What:** base mesh `hm08` (`3dobjs/base.obj`) and all 1,280 morph targets (`targets/**/*.target`).
- **Where from:** https://github.com/makehumancommunity/makehuman, commit `a8bc2d54ff0ac92e78ff71431b1023eda42bf482` (pinned in `tools/import-makehuman`).
- **Licence:** CC0 1.0 Universal. MakeHuman's `LICENSE.md` (section C) states that the bundled assets, including "the base mesh and proxies" and "targets and modifiers", are released under CC0, and that the program's output is the user's own. Each target file's header also states it "was explicitly released as CC0 in september 2020". The importer refuses to run if it can't find the CC0 statement in the checkout.
- **Not used:** MakeHuman's program code (AGPL). The importer and morph engine are our own, written from the data file layout.
- **Generated file:** `app/public/assets/realistic.hyab` (not committed; build with `cargo run --release -p import-makehuman -- --fetch`).

## MakeHuman skeleton, skin weights and face poses

- **What:** `rigs/default.mhskel` (163 bones, each joint the mean of listed base-mesh vertices), `rigs/default_weights.mhw` and `poseunits/face-poseunits.bvh` + `.json` (59 face pose units), from the same pinned commit as the base mesh.
- **Licence:** CC0 1.0 Universal (MakeHuman `LICENSE.md`, section C, and each file's own `"license": "CC0"` field; the importer refuses to run without it).
- **How they are changed:** the joints are fitted to every generated body; the bones are merged and renamed to the Unreal 5 mannequin layout; the weights are merged into those bones and kept to 4 per vertex; the face pose units are combined into the ARKit 52 blendshapes and baked per character.

## Built-in decals

The built-in scars, birthmarks and tattoos are drawn by our own code (`crates/hyuu-core/src/decals.rs`); no image files are used. Pictures users add are stored inside their own character files.

## MakeHuman system assets (eyes, teeth, tongue, eyebrows, eyelashes, hair, skin)

- **What:** from `makehuman_system_assets_cc0.zip`: the high-poly eyes and their iris textures, `teeth_base`, `tongue01`, eyelashes 01-04, eyebrows 001-012, hair `short01`-`short04`, `bob01`, `bob02`, `long01`, `ponytail01`, `braid01`, `afro01` (meshes, `.mhclo` fitting data and textures), and the four young/old female/male caucasian skin textures at 1024 px.
- **Where from:** https://files.makehumancommunity.org/asset_packs/makehuman_system_assets/makehuman_system_assets_cc0.zip (267 MB), SHA-256 `b542127a8e25547c7c29c19f2d1d2adb9a664c80396ecd694095dbc8028a0107` (pinned in `tools/import-makehuman/src/system.rs`). Listed at https://static.makehumancommunity.org/assets/assetpacks/makehuman_system_assets.html.
- **Licence:** CC0 1.0 Universal. The importer checks the SHA-256, the pack manifest's licence field ("CC0") and the CC0 line in every `.mhclo` and `.mhmat` it uses, and refuses to run if any is missing.
- **How they are changed:** part meshes are refitted to the body with our own fitting code. Hair, eyebrow and eyelash textures are turned into grey + alpha so any hair colour can be applied. The iris textures are turned grey so any eye colour can be applied. The skin textures are reduced to detail maps (each texel divided by a blurred copy), which keeps lips, nipples, nails and pores but removes the original skin tone; the tone comes from the skin options.

## Built-in presets and their thumbnails

`assets/presets/**` and `app/public/thumbnails/**`: written and drawn for HYUUMANOIDO, released under CC0 1.0 Universal, so they can be changed and shared freely. The fantasy races, outfits and characters are our own designs. The thumbnails show only the CC0 assets listed above.

## Picture reader

- **What:** `assets/reader/reader.onnx` and `reader.json`, the network that reads pictures.
- **Where from:** trained from nothing for HYUUMANOIDO (`tools/train-image-reader`), only on pictures drawn by the program itself (`tools/render-training`) from random characters and the CC0 assets above. No outside pictures or pretrained weights were used.
- **Licence:** the project's own.
- **Runs on:** ONNX Runtime (Microsoft, MIT licence), built into the desktop app through the `ort` crate (MIT or Apache-2.0).
- **Pose models users add** are not part of the program; each keeps its own licence, which is stored next to it.
