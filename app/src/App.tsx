import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { defaultSpec, validate, type HeightUnit } from "./core";
import { OptionsPanel } from "./panels/OptionsPanel";
import { Viewport } from "./Viewport";
import type { CharacterSpec } from "./types";

interface BlenderStatus {
  found: boolean;
  path: string | null;
  version: string | null;
}

const inTauri = "__TAURI_INTERNALS__" in window;

export function App() {
  const [spec, setSpec] = useState<CharacterSpec>(defaultSpec);
  const [notes, setNotes] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [heightUnit, setHeightUnit] = useState<HeightUnit>(() => (localStorage.getItem("heightUnit") as HeightUnit) || "cm");
  const [blender, setBlender] = useState<BlenderStatus | null>(null);

  useEffect(() => localStorage.setItem("heightUnit", heightUnit), [heightUnit]);

  useEffect(() => {
    if (inTauri) invoke<BlenderStatus>("blender_status").then(setBlender).catch(() => setBlender(null));
  }, []);

  // Every change goes through hyuu-core: the candidate is validated, the
  // constraints are applied, and only the validated result is kept.
  const specRef = useRef(spec);
  const update = useCallback((change: (draft: CharacterSpec) => void) => {
    const draft: CharacterSpec = structuredClone(specRef.current);
    change(draft);
    const out = validate(draft);
    if (!out.ok || !out.spec) {
      setError(out.error ?? "Invalid change");
      return;
    }
    setError(null);
    if (out.notes.length) setNotes((n) => [...out.notes, ...n].slice(0, 5));
    specRef.current = out.spec;
    setSpec(out.spec);
  }, []);

  return (
    <div className="app">
      <header className="topbar">
        <span className="logo">HYUUMANOIDO</span>
        <div className="segmented" role="group" aria-label="Art style">
          {(["realistic", "anime"] as const).map((s) => (
            <button key={s} className={spec.art_style === s ? "on" : ""} onClick={() => update((d) => void (d.art_style = s))}>
              {s === "realistic" ? "Realistic" : "Anime"}
            </button>
          ))}
        </div>
        <div className="segmented" role="group" aria-label="Generator">
          {(["morph", "procedural"] as const).map((s) => (
            <button key={s} className={spec.generator === s ? "on" : ""} onClick={() => update((d) => void (d.generator = s))}>
              {s === "morph" ? "Morph base" : "Procedural"}
            </button>
          ))}
        </div>
        <span className="spacer" />
        <span className={`badge ${blender?.found ? "ok" : ""}`} title={blender?.path ?? undefined}>
          {!inTauri ? "Browser preview" : blender === null ? "Checking Blender…" : blender.found ? `Blender ${blender.version}` : "Blender not found (FBX/.blend off)"}
        </span>
      </header>

      <aside className="sidebar">
        <OptionsPanel spec={spec} update={update} heightUnit={heightUnit} setHeightUnit={setHeightUnit} />
      </aside>

      <main className="stage">
        <Viewport spec={spec} heightUnit={heightUnit} />
        <div className="messages" aria-live="polite">
          {error && <div className="msg error">{error}</div>}
          {notes.map((n, i) => (
            <div className="msg note" key={i} onClick={() => setNotes((all) => all.filter((_, j) => j !== i))}>
              {n}
            </div>
          ))}
        </div>
      </main>
    </div>
  );
}
