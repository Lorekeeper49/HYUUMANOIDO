# HYUUMANOIDO

A desktop program for building humanoid 3D models from presets and fully custom options, exported ready to use (textured, rigged, with materials) for Blender and Unreal Engine.

See [docs/PLAN.md](docs/PLAN.md) for the full design and build phases.

## Layout

| Path | What |
|---|---|
| `crates/hyuu-core` | Character spec, constraints, presets, units, mesh helpers. The single source of truth. |
| `crates/hyuu-wasm` | `hyuu-core` compiled to WebAssembly for the live preview. |
| `crates/hyuu-export` | Exporters (GLB/glTF, OBJ, USD, VRM; FBX/.blend through Blender). |
| `app/` | Tauri 2 desktop app: React + Three.js UI in `src/`, Rust shell in `src-tauri/`. |
| `tools/import-makehuman` | Converts MakeHuman's CC0 base mesh and targets into the `.hyab` asset pack. |
| `schemas/` | JSON Schemas for `.hyuu`, `.hyuupreset` and pack manifests (generated). |
| `assets/presets/` | Built-in presets, in the same format users share. |

## Requirements

Rust (stable) with the `wasm32-unknown-unknown` target, `wasm-pack`, Node 20+. Blender 4+ is optional and enables FBX/.blend export.

## Quick start (Windows)

Double-click either file in the project folder. Each one checks the prerequisites (installing `wasm-pack` and the WASM target if missing) and builds the base mesh asset pack on first use.

- **`run-desktop.bat`**: runs the desktop app in development mode, with live reload of the UI.
- **`build-dist.bat`**: runs the tests, then builds release installers into `target\release\bundle\` (`msi\` and `nsis\`) and opens that folder.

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

After changing types in `crates/hyuu-core/src/spec.rs` or `preset.rs`, regenerate the schemas (a test fails until you do):

```powershell
cargo run -p hyuu-core --bin gen-schemas
```

## File formats

- **`.hyuu`**: a character. JSON; every option has a default, so a file only needs what it changes.
- **`.hyuupreset`**: one category of options (a nose, a fantasy race, a whole body). Data only, never scripts.
- **`.hyuupack`**: a zip of presets with a `manifest.json` (id, name, author, version, licence).

Built-in presets live in `assets/presets/` and are compiled into the program. In the desktop app, presets you save go to `%APPDATA%\com.hyuumanoido.app\presets\` (ids start with `user:`). Packs you install are copied to `%APPDATA%\com.hyuumanoido.app\packs\`. To share presets, tick them on the Presets tab and choose "Export selected as a pack"; their ids are renamed into the pack's own namespace (`packid:name`). A pack can only contain presets in its own namespace, so it can never replace a built-in preset or another pack's.

Add `"$schema": "<path>/schemas/preset.schema.json"` to a preset to get autocomplete and checking in editors such as VS Code.

## Hard rules

Privates are only allowed on adult bodies (18+). This is enforced in `hyuu-core` on every load, preset, edit, randomize and export, not only in the UI.
