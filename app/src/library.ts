// The preset library and file operations. In the desktop app these go to the
// Rust side (src-tauri/src/library.rs); in a plain browser only the built-in
// presets are available and nothing is saved.

import { invoke } from "@tauri-apps/api/core";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { builtinPresets } from "./core";
import type { CharacterSpec, LibraryEntry, PackInfo, Preset, PresetCategory } from "./types";

export const inTauri = "__TAURI_INTERNALS__" in window;

export interface Listing {
  entries: LibraryEntry[];
  packs: PackInfo[];
  errors: string[];
  user_dir?: string;
  packs_dir?: string;
}

export async function listLibrary(): Promise<Listing> {
  if (!inTauri) return { entries: builtinPresets(), packs: [], errors: [] };
  return invoke<Listing>("list_presets");
}

/** Errors from the Rust side that start with "EXISTS:" mean "already there; ask to overwrite". */
function isExists(e: unknown): e is string {
  return typeof e === "string" && e.startsWith("EXISTS:");
}

export async function saveUserPreset(
  spec: CharacterSpec,
  category: PresetCategory,
  side: "left" | "right" | "both",
  name: string,
  description: string,
): Promise<Preset | null> {
  const args = { specJson: JSON.stringify(spec), category, side, name, author: null, description: description || null };
  try {
    return await invoke<Preset>("save_user_preset", { ...args, overwrite: false });
  } catch (e) {
    if (!isExists(e)) throw e;
    if (!(await ask(`${e.slice(7)}. Replace it?`, { title: "Save preset", kind: "warning" }))) return null;
    return invoke<Preset>("save_user_preset", { ...args, overwrite: true });
  }
}

const NO_PICTURE: PresetCategory[] = ["privates", "output"];
const drawn = new Map<string, Promise<string | null>>();

/** Address of a preset's picture. Built-in ones ship with the program; the desktop app draws the others. */
export function presetThumbnail({ preset, source }: LibraryEntry): Promise<string | null> {
  if (NO_PICTURE.includes(preset.category)) return Promise.resolve(null);
  if (source.kind === "builtin") return Promise.resolve(`/thumbnails/${preset.id.replace(/^[^:]*:/, "")}.jpg`);
  if (!inTauri) return Promise.resolve(null);
  const json = JSON.stringify(preset);
  let p = drawn.get(json);
  if (!p) drawn.set(json, (p = invoke<string | null>("preset_thumbnail", { presetJson: json })));
  return p;
}

export async function deleteUserPreset(preset: Preset): Promise<boolean> {
  if (!(await ask(`Delete your preset "${preset.name}"? This can't be undone.`, { title: "Delete preset", kind: "warning" }))) return false;
  await invoke("delete_user_preset", { id: preset.id });
  return true;
}

export async function importPack(): Promise<PackInfo | null> {
  const path = await open({ title: "Install preset pack", filters: [{ name: "HYUUMANOIDO preset pack", extensions: ["hyuupack"] }] });
  if (typeof path !== "string") return null;
  try {
    return await invoke<PackInfo>("import_pack", { path, replace: false });
  } catch (e) {
    if (!isExists(e)) throw e;
    if (!(await ask(`${e.slice(7)}. Replace it with this file?`, { title: "Install pack", kind: "warning" }))) return null;
    return invoke<PackInfo>("import_pack", { path, replace: true });
  }
}

export async function removePack(pack: PackInfo): Promise<boolean> {
  if (!(await ask(`Remove the pack "${pack.name}"? Its presets will no longer be available.`, { title: "Remove pack", kind: "warning" }))) return false;
  await invoke("remove_pack", { id: pack.id });
  return true;
}

export interface PackDetails {
  id: string;
  name: string;
  author: string;
  version: string;
  license: string;
  description: string;
}

export async function exportPack(details: PackDetails, presetIds: string[]): Promise<string | null> {
  const path = await save({
    title: "Save preset pack",
    defaultPath: `${details.id}.hyuupack`,
    filters: [{ name: "HYUUMANOIDO preset pack", extensions: ["hyuupack"] }],
  });
  if (!path) return null;
  const manifest = { format_version: 1, ...details, description: details.description || null, presets: [] };
  return invoke<string>("export_pack", { path, manifestJson: JSON.stringify(manifest), presetIds });
}

export async function saveCharacter(spec: CharacterSpec): Promise<string | null> {
  const path = await save({
    title: "Save character",
    defaultPath: `${spec.name || "character"}.hyuu`,
    filters: [{ name: "HYUUMANOIDO character", extensions: ["hyuu"] }],
  });
  if (!path) return null;
  await invoke("save_character", { path, specJson: JSON.stringify(spec) });
  return path;
}

export async function openCharacter(): Promise<{ spec: CharacterSpec; notes: string[] } | null> {
  const path = await open({ title: "Open character", filters: [{ name: "HYUUMANOIDO character", extensions: ["hyuu"] }] });
  if (typeof path !== "string") return null;
  return invoke<{ spec: CharacterSpec; notes: string[] }>("open_character", { path });
}
