// Characters from pictures. The reading and fitting is in crates/hyuu-vision,
// called through src-tauri/src/pictures.rs, so it needs the desktop app.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { CharacterSpec } from "../types";

export interface Point {
  x: number;
  y: number;
  spread: number;
  /** How sure it is in the picture, 0..1. */
  seen: number;
}

export interface Area {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** What was read from a picture; only the points are looked at here. */
export interface Reading {
  points: Point[];
  numbers: unknown[];
  [other: string]: unknown;
}

export type Group = "style" | "body" | "face" | "skin" | "hair" | "clothes" | "fantasy";

export interface Found {
  key: string;
  label: string;
  group: Group;
  value: string;
  confidence: number;
  low: boolean;
  used: boolean;
}

export type Height = { from: "keep" } | { from: "typical" } | { from: "reference"; view: number; a: [number, number]; b: [number, number]; cm: number };

export interface Options {
  take: Group[];
  locked: string[];
  refine: boolean;
  procedural: boolean;
  height: Height;
}

export interface Imported {
  spec: CharacterSpec;
  notes: string[];
  found: Found[];
  overlays: string[];
  overlaps: number[];
}

export interface PoseInfo {
  id: string;
  name: string;
  license: string;
  source: string;
}

/** The order of `KEYPOINTS` in crates/hyuu-vision/src/labels.rs. */
export const POINTS = [
  "head_top", "chin", "neck", "eye_l", "eye_r", "chest", "pelvis",
  "shoulder_l", "shoulder_r", "elbow_l", "elbow_r", "wrist_l", "wrist_r", "knuckles_l", "knuckles_r",
  "hip_l", "hip_r", "knee_l", "knee_r", "ankle_l", "ankle_r", "toes_l", "toes_r",
] as const;

export type PointName = (typeof POINTS)[number];

export const LINES: [PointName, PointName][] = [
  ["head_top", "chin"], ["chin", "neck"], ["neck", "chest"], ["chest", "pelvis"],
  ["neck", "shoulder_l"], ["shoulder_l", "elbow_l"], ["elbow_l", "wrist_l"], ["wrist_l", "knuckles_l"],
  ["neck", "shoulder_r"], ["shoulder_r", "elbow_r"], ["elbow_r", "wrist_r"], ["wrist_r", "knuckles_r"],
  ["pelvis", "hip_l"], ["hip_l", "knee_l"], ["knee_l", "ankle_l"], ["ankle_l", "toes_l"],
  ["pelvis", "hip_r"], ["hip_r", "knee_r"], ["knee_r", "ankle_r"], ["ankle_r", "toes_r"],
];

/** A point's name for people. Left and right are the figure's own. */
export function pointLabel(i: number): string {
  const n = POINTS[i];
  const side = n.endsWith("_l") ? "Left " : n.endsWith("_r") ? "Right " : "";
  const words = n.replace(/_[lr]$/, "").replace("_", " ").replace("head top", "top of the head");
  return side ? side + words : words[0].toUpperCase() + words.slice(1);
}

/** One picture of the figure. */
export interface View {
  id: number;
  name: string;
  /** PNG data URI, scaled down to `MAX_SIDE`. */
  png: string;
  width: number;
  height: number;
  reading: Reading | null;
  outline: [number, number][];
  outlineEdited: boolean;
  error: string | null;
}

const MAX_SIDE = 1600;
let nextId = 1;

function drawn(source: CanvasImageSource, area: Area, name: string): View {
  const k = Math.min(1, MAX_SIDE / Math.max(area.w, area.h));
  const c = document.createElement("canvas");
  c.width = Math.max(1, Math.round(area.w * k));
  c.height = Math.max(1, Math.round(area.h * k));
  const g = c.getContext("2d")!;
  g.imageSmoothingQuality = "high";
  g.drawImage(source, area.x, area.y, area.w, area.h, 0, 0, c.width, c.height);
  return { id: nextId++, name, png: c.toDataURL("image/png"), width: c.width, height: c.height, reading: null, outline: [], outlineEdited: false, error: null };
}

/** Opens a picture; a sheet with several views becomes one picture per view. */
export async function openPicture(file: Blob, name: string): Promise<View[]> {
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file);
  } catch {
    throw new Error(`${name} isn't a picture that can be opened`);
  }
  try {
    const whole = { x: 0, y: 0, w: bitmap.width, h: bitmap.height };
    const first = drawn(bitmap, whole, name);
    const areas = await invoke<Area[]>("find_figures", { png: first.png });
    if (areas.length < 2) return [first];
    const k = bitmap.width / first.width;
    return areas.map((a, i) => {
      // Some of the paper around it, without reaching into the next view.
      const m = 0.06 * a.h;
      const left = Math.max(0, a.x - Math.min(m, i ? (a.x - areas[i - 1].x - areas[i - 1].w) / 2 : a.x));
      const right = Math.min(first.width, a.x + a.w + Math.min(m, i + 1 < areas.length ? (areas[i + 1].x - a.x - a.w) / 2 : m));
      const top = Math.max(0, a.y - m);
      const bottom = Math.min(first.height, a.y + a.h + m);
      return drawn(bitmap, { x: left * k, y: top * k, w: (right - left) * k, h: (bottom - top) * k }, `${name}, view ${i + 1}`);
    });
  } finally {
    bitmap.close();
  }
}

type Read = { reading: Reading; outline: [number, number][] };

export const readPicture = (v: View, poseModel: string | null) => invoke<Read>("read_picture", { png: v.png, area: null, poseModel });

export const byHand = (v: View) => invoke<Read>("picture_by_hand", { png: v.png, area: null });

export async function importPictures(spec: CharacterSpec, views: View[], options: Options, progress: (p: number) => void): Promise<Imported> {
  const off = await listen<number>("import-progress", (e) => progress(e.payload));
  try {
    return await invoke<Imported>("import_pictures", {
      specJson: JSON.stringify(spec),
      views: views.map((v) => ({ png: v.png, reading: v.reading, outline: v.outlineEdited ? v.outline : null })),
      options,
    });
  } finally {
    off();
  }
}

export const stopImport = () => invoke<void>("stop_import");

export const listPoseModels = () => invoke<PoseInfo[]>("list_pose_models");
export const addPoseModel = (path: string, name: string, license: string) => invoke<PoseInfo>("add_pose_model", { path, name, license });
export const removePoseModel = (id: string) => invoke<void>("remove_pose_model", { id });
export const fetchLicense = (url: string) => invoke<string>("fetch_license", { url });
export const downloadPoseModel = (url: string, name: string, license: string) => invoke<PoseInfo>("download_pose_model", { url, name, license });
