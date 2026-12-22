import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { applyPreset as coreApplyPreset, catalog, defaultSpec, removeRace as coreRemoveRace, validate, type HeightUnit } from "./core";
import { EditorContext, type Browsing, type Editor, type Placing, type Side } from "./editor";
import { ExportModal } from "./ExportModal";
import {
  deleteUserPreset,
  exportPack,
  importPack,
  inTauri,
  listLibrary,
  openCharacter,
  removePack,
  saveCharacter,
  saveUserPreset,
  type Listing,
} from "./library";
import { Modal } from "./Modal";
import { PresetBrowser } from "./PresetBrowser";
import { OptionsPanel } from "./panels/OptionsPanel";
import { PresetsTab } from "./panels/PresetsTab";
import { StylePanel, StyleSwitch } from "./panels/StylePanel";
import { ClothingPanel } from "./panels/ClothingPanel";
import { FantasyPanel, GeneratePanel } from "./panels/FantasyPanel";
import { RegionSection } from "./panels/RegionSection";
import { SurfacePanel } from "./panels/SurfacePanel";
import { PictureModal } from "./picture/PictureModal";
import { Viewport } from "./Viewport";
import type { CharacterSpec, PresetCategory } from "./types";

interface BlenderStatus {
  found: boolean;
  path: string | null;
  version: string | null;
}

type Tab = "body" | "face" | "limbs" | "surface" | "clothing" | "fantasy" | "style" | "generate" | "presets";
const FACE = ["head", "eyes", "ears", "nose", "mouth", "jaw", "cheeks"];
const LIMBS = ["torso", "chest", "abdomen", "arm", "hand", "leg", "foot"];

export function App() {
  const [spec, setSpec] = useState<CharacterSpec>(defaultSpec);
  const [notes, setNotes] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [heightUnit, setHeightUnit] = useState<HeightUnit>(() => (localStorage.getItem("heightUnit") as HeightUnit) || "cm");
  const [blender, setBlender] = useState<BlenderStatus | null>(null);
  const [tab, setTab] = useState<Tab>("body");
  const [listing, setListing] = useState<Listing>({ entries: [], packs: [], errors: [] });
  const [saving, setSaving] = useState<{ category: PresetCategory; side: Side; label: string } | null>(null);
  const [placing, setPlacing] = useState<Placing | null>(null);
  const [exporting, setExporting] = useState(false);
  const [pictures, setPictures] = useState<File[] | null>(null);
  const [browsing, setBrowsing] = useState<Browsing | null>(null);

  useEffect(() => localStorage.setItem("heightUnit", heightUnit), [heightUnit]);
  useEffect(() => {
    if (inTauri) invoke<BlenderStatus>("blender_status").then(setBlender).catch(() => setBlender(null));
  }, []);

  const note = useCallback((...n: string[]) => n.length && setNotes((all) => [...new Set([...n, ...all])].slice(0, 5)), []);
  const fail = useCallback((e: unknown) => setError(String(e)), []);

  const refreshLibrary = useCallback(() => listLibrary().then(setListing).catch(fail), [fail]);
  useEffect(() => void refreshLibrary(), [refreshLibrary]);

  // Every change goes through hyuu-core: the candidate is validated, the
  // constraints are applied, and only the validated result is kept.
  const specRef = useRef(spec);
  const accept = useCallback((next: CharacterSpec, newNotes: string[]) => {
    setError(null);
    note(...newNotes);
    specRef.current = next;
    setSpec(next);
  }, [note]);

  const update = useCallback(
    (change: (draft: CharacterSpec) => void) => {
      const draft: CharacterSpec = structuredClone(specRef.current);
      change(draft);
      const out = validate(draft);
      if (!out.ok || !out.spec) return setError(out.error ?? "Invalid change");
      accept(out.spec, out.notes);
    },
    [accept],
  );

  const editor: Editor = useMemo(
    () => ({
      spec,
      update,
      library: listing.entries,
      canSave: inTauri,
      applyPreset: (entry, side) => {
        const out = coreApplyPreset(specRef.current, JSON.stringify(entry.preset), side);
        if (!out.ok || !out.spec) {
          setError(out.error ?? "Could not apply preset");
          return false;
        }
        accept(out.spec, out.notes);
        return true;
      },
      removeRace: () => {
        const out = coreRemoveRace(specRef.current);
        if (!out.ok || !out.spec) return setError(out.error ?? "Could not remove the race");
        accept(out.spec, ["Fantasy race removed.", ...out.notes]);
      },
      restore: (s) => accept(s, []),
      browsing,
      browse: setBrowsing,
      requestSavePreset: (category, side, label) => setSaving({ category, side, label }),
      placing,
      startPlacing: setPlacing,
    }),
    [spec, update, listing.entries, accept, placing, browsing],
  );

  const regions = catalog().regions;

  // Pictures can be dropped or pasted anywhere. Text fields keep their own paste.
  useEffect(() => {
    const images = (list: FileList | undefined | null) => [...(list ?? [])].filter((f) => f.type.startsWith("image/"));
    const onPaste = (e: ClipboardEvent) => {
      const found = images(e.clipboardData?.files);
      if (found.length) {
        e.preventDefault();
        setPictures(found);
      }
    };
    const onDragOver = (e: DragEvent) => e.dataTransfer?.types.includes("Files") && e.preventDefault();
    const onDrop = (e: DragEvent) => {
      if (!e.dataTransfer?.types.includes("Files")) return;
      e.preventDefault();
      const found = images(e.dataTransfer.files);
      if (found.length) setPictures(found);
    };
    window.addEventListener("paste", onPaste);
    window.addEventListener("dragover", onDragOver);
    window.addEventListener("drop", onDrop);
    return () => {
      window.removeEventListener("paste", onPaste);
      window.removeEventListener("dragover", onDragOver);
      window.removeEventListener("drop", onDrop);
    };
  }, []);

  // Decal placement: Escape cancels; a click on the body sets the centre.
  useEffect(() => {
    if (!placing) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setPlacing(null);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [placing]);
  const place = useCallback(
    (uv: [number, number]) => {
      const p = placing;
      if (!p) return;
      setPlacing(null);
      update((d) => {
        const list = d.surface.details[p.list];
        if (p.index === null) list.push({ ...p.decal, uv_center: uv });
        else if (list[p.index]) list[p.index].uv_center = uv;
      });
    },
    [placing, update],
  );

  return (
    <EditorContext.Provider value={editor}>
      <div className="app">
        <header className="topbar">
          <span className="logo">HYUUMANOIDO</span>
          <div className="file-buttons">
            <button
              className="small ghost"
              onClick={() => {
                const out = validate(defaultSpec());
                if (out.spec) accept(out.spec, ["New character."]);
              }}
            >
              New
            </button>
            <button
              className="small ghost"
              disabled={!inTauri}
              onClick={() =>
                openCharacter()
                  .then((r) => r && accept(r.spec, ["Character opened.", ...r.notes]))
                  .catch(fail)
              }
            >
              Open…
            </button>
            <button
              className="small ghost"
              disabled={!inTauri}
              onClick={() =>
                saveCharacter(specRef.current)
                  .then((p) => p && note(`Saved to ${p}`))
                  .catch(fail)
              }
            >
              Save…
            </button>
            <button className="small ghost" onClick={() => setPictures([])} title="Make a character from a picture">
              From picture…
            </button>
            <button className="small" onClick={() => setExporting(true)} title={inTauri ? "Export the model" : "Exporting needs the desktop app"}>
              Export…
            </button>
          </div>
          <StyleSwitch />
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
          <nav className="tabs" role="tablist">
            {(
              [
                ["body", "Body"],
                ["face", "Face"],
                ["limbs", "Torso & limbs"],
                ["surface", "Skin & hair"],
                ["clothing", "Clothing"],
                ["fantasy", "Fantasy"],
                ["style", "Style"],
                ["generate", "Generate"],
                ["presets", "Presets"],
              ] as const
            ).map(([id, label]) => (
              <button key={id} role="tab" aria-selected={tab === id} className={tab === id ? "on" : ""} onClick={() => (setTab(id), setBrowsing(null))}>
                {label}
              </button>
            ))}
          </nav>
          <div className="tab-body">
            {tab === "body" && <OptionsPanel heightUnit={heightUnit} setHeightUnit={setHeightUnit} />}
            {tab === "face" && (
              <div className="options">
                {regions.filter((r) => FACE.includes(r.key)).map((r) => <RegionSection key={r.key} region={r} />)}
              </div>
            )}
            {tab === "limbs" && (
              <div className="options">
                {regions.filter((r) => LIMBS.includes(r.key)).map((r) => <RegionSection key={r.key} region={r} />)}
              </div>
            )}
            {tab === "surface" && <SurfacePanel />}
            {tab === "style" && <StylePanel />}
            {tab === "clothing" && <ClothingPanel onNote={note} onError={fail} canConvertFbx={!!blender?.found} />}
            {tab === "fantasy" && <FantasyPanel />}
            {tab === "generate" && <GeneratePanel />}
            {tab === "presets" && (
              <PresetsTab
                listing={listing}
                onImportPack={() =>
                  importPack()
                    .then((p) => p && (note(`Installed pack "${p.name}" (${p.preset_count} presets).`), refreshLibrary()))
                    .catch(fail)
                }
                onRemovePack={(p) =>
                  removePack(p)
                    .then((ok) => {
                      if (ok) {
                        note(`Removed pack "${p.name}".`);
                        refreshLibrary();
                      }
                    })
                    .catch(fail)
                }
                onDeletePreset={(e) =>
                  deleteUserPreset(e.preset)
                    .then((ok) => {
                      if (ok) refreshLibrary();
                    })
                    .catch(fail)
                }
                onExportPack={async (details, ids) => {
                  try {
                    const path = await exportPack(details, ids);
                    if (path) note(`Pack saved to ${path}`);
                    return !!path;
                  } catch (e) {
                    fail(e);
                    return false;
                  }
                }}
              />
            )}
          </div>
        </aside>

        <div className="stage-with-browser">
        {browsing && <PresetBrowser category={browsing.category} side={browsing.side} />}
        <main className="stage">
          <Viewport spec={spec} heightUnit={heightUnit} placing={placing} onPlace={place} onCancelPlacing={() => setPlacing(null)} />
          <div className="messages" aria-live="polite">
            {error && (
              <div className="msg error" onClick={() => setError(null)}>
                {error}
              </div>
            )}
            {notes.map((n, i) => (
              <div className="msg note" key={i} onClick={() => setNotes((all) => all.filter((_, j) => j !== i))}>
                {n}
              </div>
            ))}
          </div>
        </main>
        </div>

        {exporting && <ExportModal spec={spec} update={update} blender={blender} onClose={() => setExporting(false)} onDone={(n) => note(...n)} />}

        {pictures && (
          <PictureModal
            spec={spec}
            heightUnit={heightUnit}
            files={pictures}
            onClose={() => setPictures(null)}
            onUse={(s, n) => {
              const out = validate(s);
              if (!out.ok || !out.spec) return setError(out.error ?? "Could not use the character");
              accept(out.spec, [...n, ...out.notes]);
              setPictures(null);
            }}
          />
        )}

        {saving && (
          <SavePresetModal
            label={saving.label}
            onClose={() => setSaving(null)}
            onSave={async (name, description) => {
              try {
                const p = await saveUserPreset(specRef.current, saving.category, saving.side, name, description);
                if (p) {
                  note(`Saved preset "${p.name}".`);
                  setSaving(null);
                  refreshLibrary();
                }
              } catch (e) {
                fail(e);
              }
            }}
          />
        )}
      </div>
    </EditorContext.Provider>
  );
}

function SavePresetModal({ label, onClose, onSave }: { label: string; onClose: () => void; onSave: (name: string, description: string) => void }) {
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  return (
    <Modal title={`Save ${label.toLowerCase()} as a preset`} onClose={onClose}>
      <label className="field">
        <span>Name</span>
        <input autoFocus value={name} maxLength={100} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && name.trim() && onSave(name, description)} />
      </label>
      <label className="field">
        <span>Description (optional)</span>
        <input value={description} onChange={(e) => setDescription(e.target.value)} />
      </label>
      <p className="hint">Saved to your presets folder as its own file, so you can share it or put it in a pack.</p>
      <div className="modal-actions">
        <button className="ghost" onClick={onClose}>
          Cancel
        </button>
        <button disabled={!name.trim()} onClick={() => onSave(name, description)}>
          Save
        </button>
      </div>
    </Modal>
  );
}
