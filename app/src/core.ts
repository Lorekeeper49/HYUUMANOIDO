// Thin typed wrapper over hyuu-core compiled to WebAssembly (crates/hyuu-wasm).
// The UI never keeps a character that hasn't been through core validation.

import init, * as wasm from "./wasm/pkg/hyuu_wasm";
import type { CharacterSpec } from "./types";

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

export const MIN_HEIGHT_CM = () => wasm.minHeightCm();
export const MAX_HEIGHT_CM = () => wasm.maxHeightCm();
export const ADULT_AGE_YEARS = 18;
