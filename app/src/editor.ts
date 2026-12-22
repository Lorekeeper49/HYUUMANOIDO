import { createContext, useContext } from "react";
import type { CharacterSpec, Decal, LibraryEntry, PresetCategory } from "./types";

export type Side = "left" | "right" | "both";

export type DecalList = "scars" | "birthmarks" | "tattoos";

/** A decal waiting for a click on the body: a new one, or one being moved. */
export interface Placing {
  list: DecalList;
  /** Index into the list, or null for a new decal. */
  index: number | null;
  decal: Decal;
}

/** What the preset browser shows (category null = everything). */
export interface Browsing {
  category: PresetCategory | null;
  side: Side;
}

/** Shared editor state and actions, so panels don't need long prop chains. */
export interface Editor {
  spec: CharacterSpec;
  update: (change: (draft: CharacterSpec) => void) => void;
  library: LibraryEntry[];
  /** Returns whether it could be applied. */
  applyPreset: (entry: LibraryEntry, side: Side) => boolean;
  /** Takes the fantasy race off and puts back what it changed. */
  removeRace: () => void;
  /** Puts an earlier version of the character back. */
  restore: (spec: CharacterSpec) => void;
  /** The open preset browser, or null. */
  browsing: Browsing | null;
  browse: (b: Browsing | null) => void;
  /** Opens the "save preset" dialog for a category (desktop app only). */
  requestSavePreset: (category: PresetCategory, side: Side, label: string) => void;
  canSave: boolean;
  placing: Placing | null;
  /** Starts (or, with null, cancels) placing a decal by clicking the body. */
  startPlacing: (p: Placing | null) => void;
}

export const EditorContext = createContext<Editor | null>(null);

export function useEditor(): Editor {
  const e = useContext(EditorContext);
  if (!e) throw new Error("useEditor outside EditorContext");
  return e;
}
