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

/** The live preview model, built from the asset pack in public/assets. */
export interface BodyModel {
  vertexCount: number;
  uvs: Float32Array;
  bodyIndices: Uint32Array;
  provenance: string;
  /** Builds the body for `spec` into the arrays (3 floats per vertex). Returns the height scale. */
  evaluate(spec: CharacterSpec, positions: Float32Array, normals: Float32Array): number;
}

export async function loadBodyModel(url = "/assets/realistic.hyab"): Promise<BodyModel> {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`asset pack not found at ${url} (build it with: cargo run --release -p import-makehuman -- --fetch)`);
  const preview = new wasm.Preview(new Uint8Array(await res.arrayBuffer()));
  return {
    vertexCount: preview.vertexCount(),
    uvs: preview.uvs(),
    bodyIndices: preview.groupIndices("body"),
    provenance: preview.provenance(),
    evaluate: (spec, positions, normals) => preview.evaluate(JSON.stringify(spec), positions, normals),
  };
}

export const MIN_HEIGHT_CM = () => wasm.minHeightCm();
export const MAX_HEIGHT_CM = () => wasm.maxHeightCm();
export const ADULT_AGE_YEARS = 18;
