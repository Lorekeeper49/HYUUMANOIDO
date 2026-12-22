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
  | "full_body" | "global" | "fantasy_race" | "frame" | "procedural" | "fantasy_parts" | "outfit"
  | "head" | "eyes" | "ears" | "nose" | "mouth" | "jaw" | "cheeks" | "torso" | "chest" | "abdomen"
  | "arm" | "hand" | "leg" | "foot"
  | "skin" | "skin_details" | "scalp_hair" | "facial_hair" | "eyebrows" | "eyelashes" | "body_hair"
  | "privates" | "style" | "output";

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

export type Proportions = { head_size: number; torso_length: number; arm_length: number; leg_length: number };
export type FrameValues = { neck_length: number; neck_thickness: number; shoulder_width: number; hip_width: number; glutes: number; posture: number };

/** An art style: shape offsets on top of the character's values, plus a look. */
export interface StyleOptions {
  preset: string | null;
  strength: number;
  shape: {
    proportions: Proportions;
    frame: FrameValues;
    /** Catalog region key (`eyes`, `arm`...) -> control key -> offset. */
    regions: Record<string, Record<string, number>>;
  };
  look: StyleLookOptions;
}

export interface StyleLookOptions {
  shading: "realistic" | "toon";
  shadow_tone: number;
  shadow_softness: number;
  outline_mm: number;
  outline_color: string;
  skin_detail: number;
  blush: number;
  lip_tint: number;
  eyes: "realistic" | "anime";
  iris_size: number;
  eye_highlights: number;
  hair_detail: number;
}

/** Segment offsets for the procedural generator: 0 = as the morph body, +1 = 1.6×, -1 = 1/1.6. */
export interface ProceduralShape {
  head_size: number;
  neck_length: number;
  neck_thickness: number;
  torso_length: number;
  chest_size: number;
  waist_size: number;
  hip_size: number;
  upper_arm_length: number;
  upper_arm_thickness: number;
  forearm_length: number;
  forearm_thickness: number;
  hand_size: number;
  thigh_length: number;
  thigh_thickness: number;
  shin_length: number;
  shin_thickness: number;
  foot_size: number;
}

export interface Horns {
  style: "straight" | "curved" | "ram" | "antlers";
  size: number;
  length: number;
  thickness: number;
  curve: number;
  spread: number;
  tilt: number;
  placement: number;
  color: string | null;
}
export interface AnimalEars {
  style: "cat" | "fox" | "wolf" | "rabbit";
  size: number;
  length: number;
  spread: number;
  droop: number;
  placement: number;
  color: string | null;
}
export interface Tail {
  style: "cat" | "fox" | "reptile" | "demon";
  length: number;
  thickness: number;
  curl: number;
  lift: number;
  color: string | null;
}
export interface Fins {
  back: number;
  forearms: number;
  calves: number;
  head: number;
  color: string | null;
}
export interface Crest {
  style: "spikes" | "ridge" | "feathers";
  height: number;
  count: number;
  extent: number;
  color: string | null;
}
export interface Tusks {
  length: number;
  thickness: number;
  curve: number;
  spread: number;
  color: string | null;
}
export interface Wings {
  style: "feathered" | "bat" | "butterfly" | "dragonfly";
  size: number;
  length: number;
  width: number;
  spread: number;
  lift: number;
  placement: number;
  color: string | null;
}
export interface FantasyParts {
  horns: Horns | null;
  ears: AnimalEars | null;
  tail: Tail | null;
  fins: Fins | null;
  crest: Crest | null;
  tusks: Tusks | null;
  wings: Wings | null;
}

export type GarmentLayer = "underwear" | "base" | "outer" | "coat" | "accessory";
export type FabricKind = "cotton" | "denim" | "knit" | "wool" | "leather" | "silk" | "latex" | "metal" | "chain_mail";
export type FabricPattern = "solid" | "stripes" | "vertical_stripes" | "checks" | "plaid" | "polka_dots" | "picture";

export interface DesignValues {
  length: number;
  sleeve_length: number;
  sleeve_flare: number;
  neckline: number;
  neck_width: number;
  v_neck: number;
  waist: number;
  fit: number;
  thickness_mm: number;
  flare: number;
  slit: number;
  open_front: number;
  cuffs: number;
  sole_cm: number;
  hood: boolean;
  straps: boolean;
}

export interface Garment {
  kind: string;
  /** For kind "asset": "builtin:<id>" or "user:<id>". */
  asset?: string;
  name?: string;
  layer?: GarmentLayer;
  /** Only the values that differ from the kind's usual ones. */
  design: Partial<DesignValues>;
  fabric: {
    material?: FabricKind;
    color?: Rgb;
    pattern: FabricPattern;
    pattern_color: Rgb;
    pattern_scale_cm: number;
    picture?: string;
    roughness?: number;
    sheen?: number;
  };
  hide_body: boolean;
}

/** A kind of designed garment, with its settings and usual values. */
export interface GarmentKindInfo {
  kind: string;
  label: string;
  group: string;
  layer: GarmentLayer;
  settings: (keyof DesignValues)[];
  design: DesignValues;
  material: FabricKind;
  color: Rgb;
}

export interface CharacterSpec {
  $schema?: string;
  format_version: number;
  name: string;
  generator: "morph" | "procedural";
  procedural: ProceduralShape;
  fantasy: FantasyParts;
  clothing: { garments: Garment[] };
  style: StyleOptions;
  seed: number;
  global: {
    sex: number;
    age_years: number;
    height_cm: number;
    proportions: { head_size: number; torso_length: number; arm_length: number; leg_length: number };
    ancestry: Record<string, number>;
    fantasy_race: { preset: string; strength: number; before?: unknown } | null;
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
    /** Written into formats that record an author (VRM). */
    author: string;
  };
}
