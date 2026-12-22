import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { useEditor } from "./editor";
import { inTauri } from "./library";
import { Modal } from "./Modal";
import type { CharacterSpec } from "./types";

type Format = CharacterSpec["output"]["formats"][number];

const FORMATS: { id: Format; label: string; note: string; blender?: boolean }[] = [
  { id: "glb", label: "GLB", note: "One file: mesh, rig, face shapes, textures. Blender, Unreal, Unity, Godot, web." },
  { id: "gltf", label: "glTF", note: "Same as GLB, as .gltf + .bin + PNG textures." },
  { id: "fbx", label: "FBX", note: "Set up for Unreal Engine (centimetres, mannequin bone names).", blender: true },
  { id: "blend", label: "Blender (.blend)", note: "Ready to open, textures packed, skin subsurface on.", blender: true },
  { id: "usd", label: "USD (.usda)", note: "UsdSkel rig and blendshapes, UsdPreviewSurface materials." },
  { id: "vrm", label: "VRM 1.0", note: "VTuber and VR avatars: T-pose humanoid, expressions, toon (MToon) materials for toon styles." },
  { id: "obj", label: "OBJ", note: "Static mesh and textures only (no rig)." },
];

interface Report {
  files: string[];
  notes: string[];
}

interface Props {
  spec: CharacterSpec;
  update: (change: (draft: CharacterSpec) => void) => void;
  blender: { found: boolean; version: string | null } | null;
  onClose: () => void;
  onDone: (notes: string[]) => void;
}

export function ExportModal({ spec, update, blender, onClose, onDone }: Props) {
  const { library, applyPreset, requestSavePreset, canSave } = useEditor();
  const out = spec.output;
  const [name, setName] = useState(spec.name || "character");
  const [folder, setFolder] = useState(() => localStorage.getItem("exportFolder") ?? "");
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<Report | null>(null);
  const [error, setError] = useState<string | null>(null);
  const noBlender = !blender?.found;

  const toggle = (f: Format, on: boolean) =>
    update((d) => {
      const set = new Set(d.output.formats.filter((x) => x !== f));
      if (on) set.add(f);
      d.output.formats = FORMATS.map((x) => x.id).filter((x) => set.has(x));
    });

  const chooseFolder = async () => {
    const dir = await open({ directory: true, title: "Export into folder", defaultPath: folder || undefined });
    if (typeof dir === "string") {
      setFolder(dir);
      localStorage.setItem("exportFolder", dir);
    }
  };

  const run = async () => {
    setBusy(true);
    setError(null);
    setReport(null);
    try {
      const r = await invoke<Report>("export_character", { specJson: JSON.stringify(spec), folder, name });
      setReport(r);
      onDone([`Exported ${r.files.length} file${r.files.length === 1 ? "" : "s"} to ${folder}`]);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const chosen = out.formats.filter((f) => FORMATS.some((x) => x.id === f && !(x.blender && noBlender)));

  return (
    <Modal title="Export model" onClose={busy ? () => {} : onClose}>
      {!inTauri && <p className="field-error">Exporting needs the desktop app; the browser preview can only show the model.</p>}
      <div className="export-grid">
        <label className="field">
          <span>File name</span>
          <input value={name} maxLength={80} onChange={(e) => setName(e.target.value)} />
        </label>
        <div className="field">
          <span>Folder</span>
          <div className="folder-row">
            <input readOnly value={folder} placeholder="Choose a folder…" title={folder} />
            <button className="small ghost" onClick={chooseFolder} disabled={!inTauri}>
              Choose…
            </button>
          </div>
        </div>
      </div>

      <div className="field">
        <span>Set up for</span>
        <div className="chips">
          {library
            .filter((e) => e.preset.category === "output")
            .map((e) => (
              <button key={e.preset.id} title={e.preset.description ?? undefined} onClick={() => applyPreset(e, "both")}>
                {e.preset.name}
              </button>
            ))}
          {canSave && (
            <button title="Save these export settings as a preset" onClick={() => requestSavePreset("output", "both", "Export settings")}>
              Save…
            </button>
          )}
        </div>
      </div>

      <fieldset className="formats">
        <legend>Formats</legend>
        {FORMATS.map((f) => {
          const off = f.blender && noBlender;
          return (
            <label key={f.id} className={`format ${off ? "off" : ""}`} title={f.note}>
              <input type="checkbox" disabled={off} checked={!off && out.formats.includes(f.id)} onChange={(e) => toggle(f.id, e.target.checked)} />
              <span>
                <strong>{f.label}</strong>
                <small>{off ? (inTauri ? "Needs Blender 4.2+ (not found)" : "Desktop app with Blender") : f.note}</small>
              </span>
            </label>
          );
        })}
      </fieldset>

      <div className="export-grid">
        <label className="check">
          <input type="checkbox" checked={out.rig} onChange={(e) => update((d) => void (d.output.rig = e.target.checked))} />
          Skeleton (Unreal mannequin names)
        </label>
        <label className="check">
          <input type="checkbox" checked={out.face_blendshapes} onChange={(e) => update((d) => void (d.output.face_blendshapes = e.target.checked))} />
          Face blendshapes (ARKit 52)
        </label>
        <label className="field">
          <span>Lower-detail versions (LODs)</span>
          <select value={out.lod_count} onChange={(e) => update((d) => void (d.output.lod_count = Number(e.target.value)))}>
            {[0, 1, 2, 3, 4].map((n) => (
              <option key={n} value={n}>
                {n === 0 ? "None" : `${n} (down to ${100 / 2 ** n}% of the triangles)`}
              </option>
            ))}
          </select>
        </label>
        {out.formats.includes("vrm") && (
          <label className="field">
            <span>Author (VRM)</span>
            <input value={out.author} maxLength={200} placeholder="Your name" onChange={(e) => update((d) => void (d.output.author = e.target.value))} />
          </label>
        )}
        <label className="field">
          <span>Texture size</span>
          <select value={out.texture_resolution} onChange={(e) => update((d) => void (d.output.texture_resolution = e.target.value as typeof out.texture_resolution))}>
            <option value="1k">1024 × 1024</option>
            <option value="2k">2048 × 2048</option>
            <option value="4k">4096 × 4096 (slow)</option>
          </select>
        </label>
      </div>

      {error && <p className="field-error">{error}</p>}
      {report && (
        <div className="export-report">
          <strong>Done: {report.files.length} files written.</strong>
          <ul>
            {report.files.slice(0, 8).map((f) => (
              <li key={f}>{f.split(/[\\/]/).pop()}</li>
            ))}
            {report.files.length > 8 && <li>…and {report.files.length - 8} more</li>}
          </ul>
          {report.notes.map((n) => (
            <p className="hint" key={n}>
              {n}
            </p>
          ))}
        </div>
      )}

      <div className="modal-actions">
        <button className="ghost" onClick={onClose} disabled={busy}>
          {report ? "Close" : "Cancel"}
        </button>
        <button onClick={run} disabled={!inTauri || busy || !folder || !name.trim() || chosen.length === 0}>
          {busy ? "Exporting…" : "Export"}
        </button>
      </div>
    </Modal>
  );
}
