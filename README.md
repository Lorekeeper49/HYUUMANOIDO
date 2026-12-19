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

## Commands

First time only: download MakeHuman's CC0 base mesh and targets and build the asset pack (`app/public/assets/realistic.hyab`, about 20 MB, not committed):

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

Add `"$schema": "<path>/schemas/preset.schema.json"` to a preset to get autocomplete and checking in editors such as VS Code.

## Hard rules

Privates are only allowed on adult bodies (18+). This is enforced in `hyuu-core` on every load, preset, edit, randomize and export, not only in the UI.
