// The user's own garments (.hyuugarment). In the desktop app they live in the
// garments folder (src-tauri/src/library.rs); in a plain browser they last for
// the session only.

import { invoke } from "@tauri-apps/api/core";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { loadBodyModel } from "./core";
import { inTauri } from "./library";
import type { GarmentLayer } from "./types";

export interface OwnGarment {
  id: string;
  name: string;
}

const session = new Map<string, string>();
const registered = new Set<string>();
const failed = new Set<string>();
const listeners = new Set<() => void>();
const changed = () => listeners.forEach((l) => l());

/** Calls back when garments are added, loaded or removed. */
export function onGarmentsChanged(l: () => void): () => void {
  listeners.add(l);
  return () => void listeners.delete(l);
}

export async function listGarments(): Promise<OwnGarment[]> {
  if (inTauri) return invoke<OwnGarment[]>("list_garments");
  return [...session].map(([id, text]) => ({ id, name: JSON.parse(text).name as string }));
}

/** Loads the `user:` garments a character needs but the preview doesn't have yet. */
export async function ensureGarments(assets: string[]): Promise<void> {
  const ids = assets.filter((a) => a.startsWith("user:")).map((a) => a.slice(5)).filter((id) => !registered.has(id) && !failed.has(id));
  if (!ids.length || !inTauri) return;
  const model = await loadBodyModel();
  let any = false;
  for (const id of ids) {
    try {
      model.registerGarment(await invoke<string>("load_garment", { id }));
      registered.add(id);
      any = true;
    } catch {
      failed.add(id); // Shown as missing by the viewport.
    }
  }
  if (any) changed();
}

async function keep(text: string): Promise<OwnGarment | null> {
  const model = await loadBodyModel();
  const id = model.registerGarment(text); // Checks the file.
  if (inTauri) {
    try {
      await invoke("save_garment", { json: text, overwrite: false });
    } catch (e) {
      if (typeof e !== "string" || !e.startsWith("EXISTS:")) throw e;
      if (!(await ask(`${e.slice(7)}. Replace it?`, { title: "Import garment", kind: "warning" }))) {
        // Back to the saved one.
        model.registerGarment(await invoke<string>("load_garment", { id }));
        return null;
      }
      await invoke("save_garment", { json: text, overwrite: true });
    }
  } else {
    session.set(id, text);
  }
  registered.add(id);
  failed.delete(id);
  changed();
  return { id, name: JSON.parse(text).name };
}

export interface GarmentSource {
  fileName: string;
  ext: string;
  bytes: Uint8Array;
}

/** Lets the user pick a garment file (desktop app; the browser uses a file input). */
export async function pickGarment(): Promise<GarmentSource | null> {
  const path = await open({ title: "Import a garment", filters: [{ name: "Garment", extensions: ["hyuugarment", "glb", "obj", "fbx"] }] });
  if (typeof path !== "string") return null;
  const fileName = path.split(/[\\/]/).pop()!;
  const bytes = new Uint8Array(await invoke<ArrayBuffer>("read_garment_source", { path }));
  const ext = fileName.split(".").pop()!.toLowerCase();
  // FBX comes back as GLB, converted by Blender.
  return { fileName, ext: ext === "fbx" ? "glb" : ext, bytes };
}

/** Adds a ready-made .hyuugarment file to the user's garments. */
export const addGarmentFile = (src: GarmentSource) => keep(new TextDecoder().decode(src.bytes));

/** Fits a model to the body on screen and keeps it as a garment. */
export async function importGarment(src: GarmentSource, name: string, layer: GarmentLayer, footwear: boolean): Promise<{ garment: OwnGarment; notes: string[] } | null> {
  const model = await loadBodyModel();
  const out = model.bindGarment(src.bytes, src.ext, name, layer, footwear);
  const garment = await keep(out.garment);
  return garment && { garment, notes: out.notes };
}

export async function deleteGarment(g: OwnGarment): Promise<boolean> {
  if (inTauri) {
    if (!(await ask(`Delete your garment "${g.name}"? Characters wearing it will lose it. This can't be undone.`, { title: "Delete garment", kind: "warning" }))) return false;
    await invoke("delete_garment", { id: g.id });
  }
  session.delete(g.id);
  registered.delete(g.id);
  (await loadBodyModel()).forgetGarment(g.id);
  changed();
  return true;
}

/** Saves a copy of the user's garment, to share it. */
export async function shareGarment(g: OwnGarment): Promise<string | null> {
  const path = await save({ title: "Save garment file", defaultPath: `${g.id}.hyuugarment`, filters: [{ name: "HYUUMANOIDO garment", extensions: ["hyuugarment"] }] });
  if (!path) return null;
  await invoke("copy_garment", { id: g.id, path });
  return path;
}
