// TypeScript view of a `.hyuu` character (see schemas/character.schema.json,
// generated from crates/hyuu-core/src/spec.rs, which is the source of truth).

export type Rgb = string; // "#RRGGBB"

export interface PartSettings {
  preset: string | null;
  values: Record<string, number>;
}

export interface HairPart {
  style: string | null;
  density: number;
  length: number;
}

export interface Decal {
  image: string;
  uv_center: [number, number];
  scale: number;
  rotation_deg: number;
  opacity: number;
}

export type PartKey = keyof Omit<CharacterSpec["regions"], "mirror">;

/** Region catalog (crates/hyuu-core/src/catalog.rs). */
export interface CatalogControl {
  key: string;
  label: string;
  min: number;
}
export interface CatalogRegion {
  key: string;
  label: string;
  sidedness: "center" | "paired" | "left_right";
  matures: boolean;
  groups: { label: string; controls: CatalogControl[] }[];
}
export interface Catalog {
  regions: CatalogRegion[];
  privates: CatalogRegion;
}

export type PresetCategory =
  | "full_body" | "global" | "fantasy_race" | "frame"
  | "head" | "eyes" | "ears" | "nose" | "mouth" | "jaw" | "cheeks" | "torso" | "chest" | "abdomen"
  | "arm" | "hand" | "leg" | "foot"
  | "skin" | "skin_details" | "scalp_hair" | "facial_hair" | "eyebrows" | "eyelashes" | "body_hair"
  | "privates" | "output";

export interface Preset {
  id: string;
  name: string;
  category: PresetCategory;
  author?: string | null;
  description?: string | null;
  tags?: string[];
  format_version: number;
  values: unknown;
}

export type PresetSource = { kind: "builtin" } | { kind: "user" } | { kind: "pack"; id: string; name: string };

export interface LibraryEntry {
  preset: Preset;
  source: PresetSource;
}

export interface PackInfo {
  id: string;
  name: string;
  author: string;
  version: string;
  license: string;
  description: string | null;
  preset_count: number;
  warnings: string[];
}

export interface CharacterSpec {
  $schema?: string;
  format_version: number;
  name: string;
  generator: "morph" | "procedural";
  art_style: "realistic" | "anime";
  seed: number;
  global: {
    sex: number;
    age_years: number;
    height_cm: number;
    proportions: { head_size: number; torso_length: number; arm_length: number; leg_length: number };
    ancestry: Record<string, number>;
    fantasy_race: { preset: string; strength: number } | null;
    body_fat: number;
    muscle: number;
    bust_size: number;
    asymmetry: number;
  };
  frame: {
    neck_length: number;
    neck_thickness: number;
    shoulder_width: number;
    hip_width: number;
    glutes: number;
    posture: number;
  };
  regions: Record<
    | "head" | "eyes" | "ears" | "nose" | "mouth" | "jaw" | "cheeks" | "torso" | "chest" | "abdomen"
    | "arm_l" | "arm_r" | "hand_l" | "hand_r" | "leg_l" | "leg_r" | "foot_l" | "foot_r",
    PartSettings
  > & { mirror: { arms: boolean; hands: boolean; legs: boolean; feet: boolean } };
  surface: {
    skin: { melanin: number; hemoglobin: number; custom_color: Rgb | null };
    eye_color: Rgb;
    eye_color_right: Rgb | null;
    hair_color: Rgb;
    details: {
      freckles: number;
      moles: number;
      wrinkles: number;
      pores: number;
      vitiligo: number;
      scars: Decal[];
      birthmarks: Decal[];
      tattoos: Decal[];
    };
  };
  hair: Record<"scalp" | "facial" | "eyebrows" | "eyelashes" | "body", HairPart>;
  privates: { enabled: boolean; kind: string | null; values: Record<string, number> };
  output: {
    rig: boolean;
    face_blendshapes: boolean;
    lod_count: number;
    texture_resolution: "1k" | "2k" | "4k";
    formats: Array<"glb" | "gltf" | "obj" | "usd" | "vrm" | "fbx" | "blend">;
  };
}
