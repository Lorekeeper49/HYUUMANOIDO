import { createContext, useContext } from "react";
import type { CharacterSpec, LibraryEntry, PresetCategory } from "./types";

export type Side = "left" | "right" | "both";

/** Shared editor state and actions, so panels don't need long prop chains. */
export interface Editor {
  spec: CharacterSpec;
  update: (change: (draft: CharacterSpec) => void) => void;
  library: LibraryEntry[];
  applyPreset: (entry: LibraryEntry, side: Side) => void;
  /** Opens the "save preset" dialog for a category (desktop app only). */
  requestSavePreset: (category: PresetCategory, side: Side, label: string) => void;
  canSave: boolean;
}

export const EditorContext = createContext<Editor | null>(null);

export function useEditor(): Editor {
  const e = useContext(EditorContext);
  if (!e) throw new Error("useEditor outside EditorContext");
  return e;
}
