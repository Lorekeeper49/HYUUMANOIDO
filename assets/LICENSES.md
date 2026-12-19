# Asset provenance and licences

Every asset HYUUMANOIDO ships or generates from must be listed here.

## MakeHuman base mesh and morph targets

- **What:** base mesh `hm08` (`3dobjs/base.obj`) and all 1,280 morph targets (`targets/**/*.target`).
- **Where from:** https://github.com/makehumancommunity/makehuman, commit `a8bc2d54ff0ac92e78ff71431b1023eda42bf482` (pinned in `tools/import-makehuman`).
- **Licence:** CC0 1.0 Universal. MakeHuman's `LICENSE.md` (section C) states that the bundled assets, including "the base mesh and proxies" and "targets and modifiers", are released under CC0, and that the program's output is the user's own. Each target file's header also states it "was explicitly released as CC0 in september 2020". The importer refuses to run if it can't find the CC0 statement in the checkout.
- **Not used:** MakeHuman's program code (AGPL). The importer and morph engine are our own, written from the data file layout.
- **Generated file:** `app/public/assets/realistic.hyab` (not committed; build with `cargo run --release -p import-makehuman -- --fetch`).

## Built-in presets

`assets/presets/**`: written for HYUUMANOIDO, same licence as the project.
