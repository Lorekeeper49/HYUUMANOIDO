// Thin typed wrapper over hyuu-core compiled to WebAssembly (crates/hyuu-wasm).
// The UI never keeps a character that hasn't been through core validation.

import init, * as wasm from "./wasm/pkg/hyuu_wasm";
import type { Catalog, CharacterSpec, LibraryEntry } from "./types";

export async function initCore(): Promise<void> {
  await init();
}

export type HeightUnit = "cm" | "ft_in";

export interface Outcome {
  ok: boolean;
  spec?: CharacterSpec;
  /** What validation changed, in words for the user. */
  notes: string[];
  error?: string;
}

let catalogCache: Catalog | null = null;
export function catalog(): Catalog {
  return (catalogCache ??= JSON.parse(wasm.catalog()));
}

export function builtinPresets(): LibraryEntry[] {
  return JSON.parse(wasm.builtinPresets());
}

export function defaultSpec(): CharacterSpec {
  return JSON.parse(wasm.defaultSpec());
}

export function validate(spec: CharacterSpec): Outcome {
  return JSON.parse(wasm.validateSpec(JSON.stringify(spec)));
}

export function applyPreset(spec: CharacterSpec, presetJson: string, side: "left" | "right" | "both" = "both"): Outcome {
  return JSON.parse(wasm.applyPreset(JSON.stringify(spec), presetJson, side));
}

export function parseHeight(input: string, defaultUnit: HeightUnit): { cm: number } | { error: string } {
  return JSON.parse(wasm.parseHeight(input, defaultUnit));
}

export function formatHeight(cm: number, unit: HeightUnit): string {
  return wasm.formatHeight(cm, unit);
}

export type PartKind = "Eyes" | "Eyebrows" | "Eyelashes" | "Teeth" | "Tongue" | "Hair";

export interface PartInfo {
  kind: PartKind;
  id: string;
  name: string;
  tags: string[];
  vertexCount: number;
  material: {
    texture: string | null;
    normal_texture: string | null;
    tint: "None" | "Hair" | "Eye";
    tint_mean: number;
    alpha: "Opaque" | "Clip" | "Blend";
    double_sided: boolean;
    roughness: number;
    z_depth: number;
  };
}

export interface StyleOption {
  id: string;
  name: string;
  /** Drawn into the skin texture; density and length apply. */
  painted: boolean;
  tags: string[];
}

export interface FantasyMeshData {
  name: string;
  /** sRGB 0..1. */
  color: [number, number, number];
  roughness: number;
  positions: Float32Array;
  normals: Float32Array;
  uvs: Float32Array;
  indices: Uint32Array;
}

/** What the randomizer changes (see hyuu_core::random). */
export interface RandomizeOptions {
  seed: number;
  body: boolean;
  face: boolean;
  skin: boolean;
  hair: boolean;
  fantasy: boolean;
  keep_sex: boolean;
  keep_age: boolean;
  keep_height: boolean;
  amount: number;
}

export type HairSlot = "scalp" | "facial" | "eyebrows" | "eyelashes" | "body";

/** The live preview model, built from the asset pack in public/assets. */
export interface BodyModel {
  vertexCount: number;
  uvs: Float32Array;
  provenance: string;
  parts: PartInfo[];
  styleOptions: Record<HairSlot, StyleOption[]>;
  skinSize: number;
  eyeSize: [number, number];
  /** Triangle indices for the base-mesh face groups this character shows. */
  bodyGroups(spec: CharacterSpec): string[];
  groupIndices(groups: string[]): Uint32Array;
  /** Builds the body for `spec` into the arrays (3 floats per vertex). Returns the height scale. */
  evaluate(spec: CharacterSpec, positions: Float32Array, normals: Float32Array): number;
  selectedParts(spec: CharacterSpec): number[];
  missingStyles(spec: CharacterSpec): string[];
  partUvs(index: number): Float32Array;
  partIndices(index: number): Uint32Array;
  /** Fits a part onto the last evaluated body. */
  fitPart(index: number, positions: Float32Array, normals: Float32Array): void;
  texturePng(name: string): Uint8Array;
  /** RGBA rows bottom-up, skinSize² × 4 bytes. */
  bakeSkin(spec: CharacterSpec, out: Uint8Array): void;
  bakeEyes(spec: CharacterSpec, out: Uint8Array): void;
  /** Linear RGB multiplier for hair-tinted parts. */
  hairTint(spec: CharacterSpec, tintMean: number, eyelashes: boolean): [number, number, number];
  /** Builds the fantasy parts on the last evaluated body. */
  fantasyBuild(spec: CharacterSpec): FantasyMeshData[];
  /** A randomized character (validated). */
  randomize(spec: CharacterSpec, options: RandomizeOptions): CharacterSpec;
  /** Tape measurements of the bust in cm, or null. */
  measureBust(spec: CharacterSpec): { bust: number; underbust: number } | null;
  /** The bust size value reaching a cup (bust-underbust difference, cm) or a bust circumference (cm), or null. */
  bustSizeFor(spec: CharacterSpec, kind: "cup" | "bust", cm: number): number | null;
}

async function createBodyModel(url: string): Promise<BodyModel> {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`asset pack not found at ${url} (build it with: cargo run --release -p import-makehuman -- --fetch)`);
  const preview = new wasm.Preview(new Uint8Array(await res.arrayBuffer()));
  const json = (s: CharacterSpec) => JSON.stringify(s);
  const eye = preview.eyeSize();
  return {
    vertexCount: preview.vertexCount(),
    uvs: preview.uvs(),
    provenance: preview.provenance(),
    parts: JSON.parse(preview.parts()),
    styleOptions: JSON.parse(preview.styleOptions()),
    skinSize: preview.skinSize(),
    eyeSize: [eye[0], eye[1]],
    bodyGroups: (spec) => JSON.parse(preview.bodyGroups(json(spec))),
    groupIndices: (groups) => {
      const lists = groups.map((g) => preview.groupIndices(g));
      const out = new Uint32Array(lists.reduce((n, l) => n + l.length, 0));
      let o = 0;
      for (const l of lists) {
        out.set(l, o);
        o += l.length;
      }
      return out;
    },
    evaluate: (spec, positions, normals) => preview.evaluate(json(spec), positions, normals),
    selectedParts: (spec) => Array.from(preview.selectedParts(json(spec))),
    missingStyles: (spec) => JSON.parse(preview.missingStyles(json(spec))),
    partUvs: (i) => preview.partUvs(i),
    partIndices: (i) => preview.partIndices(i),
    fitPart: (i, positions, normals) => preview.fitPart(i, positions, normals),
    texturePng: (name) => preview.texturePng(name),
    bakeSkin: (spec, out) => preview.bakeSkin(json(spec), out),
    bakeEyes: (spec, out) => preview.bakeEyes(json(spec), out),
    hairTint: (spec, mean, lashes) => {
      const t = preview.hairTint(json(spec), mean, lashes);
      return [t[0], t[1], t[2]];
    },
    fantasyBuild: (spec) => {
      const list: { name: string; color: [number, number, number]; roughness: number }[] = JSON.parse(preview.fantasyBuild(json(spec)));
      return list.map((m, i) => ({
        ...m,
        positions: preview.fantasyPositions(i),
        normals: preview.fantasyNormals(i),
        uvs: preview.fantasyUvs(i),
        indices: preview.fantasyIndices(i),
      }));
    },
    randomize: (spec, options) => JSON.parse(preview.randomize(json(spec), JSON.stringify(options))),
    measureBust: (spec) => {
      const m = preview.measureBust(json(spec));
      return m.length === 2 ? { bust: m[0], underbust: m[1] } : null;
    },
    bustSizeFor: (spec, kind, cm) => preview.bustSizeFor(json(spec), kind, cm) ?? null,
  };
}

let modelPromise: Promise<BodyModel> | null = null;

/** The shared preview model (loaded once). */
export function loadBodyModel(url = "/assets/realistic.hyab"): Promise<BodyModel> {
  return (modelPromise ??= createBodyModel(url));
}

export interface BuiltinDecal {
  id: string;
  name: string;
  kind: "scar" | "birthmark" | "tattoo";
  /** Height divided by width. */
  aspect: number;
}

let decalCache: BuiltinDecal[] | null = null;
export function builtinDecals(): BuiltinDecal[] {
  return (decalCache ??= JSON.parse(wasm.builtinDecals()));
}

const thumbCache = new Map<string, string>();
/** Object URL of a small picture of a built-in decal. */
export function decalThumbnail(id: string): string {
  let url = thumbCache.get(id);
  if (!url) {
    url = URL.createObjectURL(new Blob([wasm.decalThumbnail(id, 64) as BlobPart], { type: "image/png" }));
    thumbCache.set(id, url);
  }
  return url;
}

export const MIN_HEIGHT_CM = () => wasm.minHeightCm();
export const MAX_HEIGHT_CM = () => wasm.maxHeightCm();
export const SLIDER_MIN_HEIGHT_CM = () => wasm.sliderMinHeightCm();
export const SLIDER_MAX_HEIGHT_CM = () => wasm.sliderMaxHeightCm();
/** How far past 0..1 / -1..1 a slider value may be typed (either way). */
export const VALUE_LIMIT = () => wasm.valueLimit();
/** The art style's look at its strength, as the core resolves it. */
export interface StyleLook {
  toon: boolean;
  shadow_tone: number;
  shadow_softness: number;
  outline_mm: number;
  /** sRGB 0..1 */
  outline_color: [number, number, number];
  skin_detail: number;
  blush: number;
  lip_tint: number;
  anime_eyes: number;
  iris_size: number;
  eye_highlights: number;
  hair_detail: number;
}
export const styleLook = (spec: CharacterSpec): StyleLook => JSON.parse(wasm.styleLook(JSON.stringify(spec)));
export const cupForDifference = (cm: number): string => wasm.cupForDifference(cm);
export const differenceForCup = (cup: string): number | null => wasm.differenceForCup(cup) ?? null;
export const ADULT_AGE_YEARS = 18;
