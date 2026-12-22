import type { PresetCategory } from "./types";

/** Preset categories in the order the browser lists them. */
export const CATEGORIES: PresetCategory[] = [
  "full_body", "fantasy_race", "outfit", "style",
  "global", "frame", "procedural", "fantasy_parts",
  "head", "eyes", "ears", "nose", "mouth", "jaw", "cheeks",
  "torso", "chest", "abdomen", "arm", "hand", "leg", "foot",
  "skin", "skin_details", "scalp_hair", "facial_hair", "eyebrows", "eyelashes", "body_hair",
  "privates", "output",
];

const LABEL: Partial<Record<PresetCategory, string>> = {
  full_body: "Whole characters",
  fantasy_race: "Fantasy races",
  outfit: "Outfits",
  style: "Art styles",
  global: "Body",
  frame: "Frame and posture",
  procedural: "Procedural shapes",
  scalp_hair: "Hairstyles",
  skin: "Skin tones",
  output: "Export settings",
};

export function categoryLabel(c: PresetCategory): string {
  return LABEL[c] ?? c.replace(/_/g, " ").replace(/^./, (x) => x.toUpperCase());
}
