import { useState } from "react";
import { useEditor } from "../editor";
import type { Listing, PackDetails } from "../library";
import type { LibraryEntry, PackInfo } from "../types";
import { Modal } from "../Modal";
import { Section } from "./controls";
import { PresetPicker } from "./PresetPicker";

interface Props {
  listing: Listing;
  onImportPack: () => void;
  onRemovePack: (p: PackInfo) => void;
  onDeletePreset: (e: LibraryEntry) => void;
  onExportPack: (details: PackDetails, ids: string[]) => Promise<boolean>;
}

const CATEGORY_LABEL: Record<string, string> = {
  full_body: "Whole body",
  fantasy_race: "Fantasy race",
  global: "Body",
  frame: "Frame",
  skin: "Skin",
  procedural: "Procedural shape",
  fantasy_parts: "Fantasy parts",
};
const categoryLabel = (c: string) => CATEGORY_LABEL[c] ?? c.replace(/_/g, " ").replace(/^./, (x) => x.toUpperCase());

export function PresetsTab({ listing, onImportPack, onRemovePack, onDeletePreset, onExportPack }: Props) {
  const { spec, update, canSave } = useEditor();
  const mine = listing.entries.filter((e) => e.source.kind === "user");
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [exporting, setExporting] = useState(false);

  return (
    <div className="options">
      <Section title="Whole body">
        <PresetPicker category="full_body" saveLabel="Character" />
        <p className="hint">A whole-body preset replaces every option it contains.</p>
      </Section>

      <Section title="Fantasy race">
        <PresetPicker category="fantasy_race" saveLabel="Race" />
        <p className="hint">
          {spec.global.fantasy_race ? (
            <>
              Current race: <strong>{spec.global.fantasy_race.preset}</strong>{" "}
              <button className="link" onClick={() => update((d) => void (d.global.fantasy_race = null))}>
                forget
              </button>
            </>
          ) : (
            "No race applied. Applying one adds its traits on top of the current body."
          )}
        </p>
      </Section>

      <Section title={`My presets (${mine.length})`}>
        {!canSave && <p className="hint">Saving your own presets needs the desktop app.</p>}
        {canSave && mine.length === 0 && <p className="hint">Use "Save…" next to any preset menu to save your own.</p>}
        {mine.length > 0 && (
          <ul className="preset-list">
            {mine.map((e) => (
              <li key={e.preset.id}>
                <label className="check">
                  <input
                    type="checkbox"
                    checked={selected.has(e.preset.id)}
                    onChange={(ev) => {
                      const s = new Set(selected);
                      if (ev.target.checked) s.add(e.preset.id);
                      else s.delete(e.preset.id);
                      setSelected(s);
                    }}
                  />
                  <span className="grow">
                    {e.preset.name} <span className="muted">· {categoryLabel(e.preset.category)}</span>
                  </span>
                </label>
                <button className="small ghost" onClick={() => onDeletePreset(e)} title="Delete this preset">
                  Delete
                </button>
              </li>
            ))}
          </ul>
        )}
        {mine.length > 0 && (
          <button className="small" disabled={selected.size === 0} onClick={() => setExporting(true)}>
            Export {selected.size || ""} selected as a pack…
          </button>
        )}
      </Section>

      <Section title={`Installed packs (${listing.packs.length})`}>
        <button className="small" disabled={!canSave} onClick={onImportPack}>
          Install a pack…
        </button>
        {listing.packs.map((p) => (
          <div className="pack" key={p.id}>
            <div className="pack-head">
              <strong>{p.name}</strong> <span className="muted">v{p.version}</span>
              <span className="spacer" />
              <button className="small ghost" onClick={() => onRemovePack(p)}>
                Remove
              </button>
            </div>
            <div className="muted">
              by {p.author} · {p.license} · {p.preset_count} presets
            </div>
            {p.description && <div>{p.description}</div>}
            {p.warnings.map((w) => (
              <div className="field-error" key={w}>
                {w}
              </div>
            ))}
          </div>
        ))}
        {listing.errors.map((e) => (
          <div className="field-error" key={e}>
            {e}
          </div>
        ))}
        {listing.packs_dir && <p className="hint">Packs folder: {listing.packs_dir}</p>}
      </Section>

      {exporting && (
        <ExportPackModal
          count={selected.size}
          onClose={() => setExporting(false)}
          onExport={async (d) => {
            if (await onExportPack(d, [...selected])) setExporting(false);
          }}
        />
      )}
    </div>
  );
}

function ExportPackModal({ count, onClose, onExport }: { count: number; onClose: () => void; onExport: (d: PackDetails) => void }) {
  const [d, setD] = useState<PackDetails>({ id: "", name: "", author: "", version: "1.0.0", license: "CC-BY-4.0", description: "" });
  const idOk = /^[a-z0-9_-]{1,64}$/.test(d.id) && d.id !== "builtin" && d.id !== "user";
  const ok = idOk && d.name.trim() && d.author.trim() && d.version.trim() && d.license.trim();
  const field = (k: keyof PackDetails, label: string, hint?: string) => (
    <label className="field">
      <span>{label}</span>
      <input value={d[k]} onChange={(e) => setD({ ...d, [k]: e.target.value })} />
      {hint && <span className="hint">{hint}</span>}
    </label>
  );
  return (
    <Modal title={`Export ${count} preset${count === 1 ? "" : "s"} as a pack`} onClose={onClose}>
      {field("name", "Pack name")}
      {field("id", "Pack id", idOk || !d.id ? "Lowercase letters, digits, _ and -. Presets become id:name." : "Use lowercase letters, digits, _ and - only.")}
      {field("author", "Author")}
      {field("version", "Version")}
      {field("license", "Licence", "For example CC0-1.0 (public domain) or CC-BY-4.0 (credit required).")}
      {field("description", "Description (optional)")}
      <div className="modal-actions">
        <button className="ghost" onClick={onClose}>
          Cancel
        </button>
        <button disabled={!ok} onClick={() => onExport(d)}>
          Save pack…
        </button>
      </div>
    </Modal>
  );
}
