import { useEditor, type Side } from "../editor";
import type { LibraryEntry, PresetCategory } from "../types";

function groupLabel(e: LibraryEntry): string {
  switch (e.source.kind) {
    case "builtin":
      return "Built-in";
    case "user":
      return "My presets";
    case "pack":
      return `Pack: ${e.source.name}`;
  }
}

/** A dropdown of presets for one category, plus a button to save the current values as a preset. */
export function PresetPicker({ category, side = "both", saveLabel }: { category: PresetCategory; side?: Side; saveLabel: string }) {
  const { library, applyPreset, requestSavePreset, canSave } = useEditor();
  const entries = library.filter((e) => e.preset.category === category);
  const groups = new Map<string, LibraryEntry[]>();
  for (const e of entries) {
    const g = groupLabel(e);
    groups.set(g, [...(groups.get(g) ?? []), e]);
  }

  return (
    <div className="preset-picker">
      <select
        value=""
        disabled={entries.length === 0}
        onChange={(ev) => {
          const entry = entries.find((e) => e.preset.id === ev.target.value);
          if (entry) applyPreset(entry, side);
        }}
        aria-label={`${saveLabel} presets`}
      >
        <option value="">{entries.length ? "Apply a preset…" : "No presets yet"}</option>
        {[...groups].map(([label, list]) => (
          <optgroup key={label} label={label}>
            {list.map((e) => (
              <option key={e.preset.id} value={e.preset.id} title={e.preset.description ?? undefined}>
                {e.preset.name}
              </option>
            ))}
          </optgroup>
        ))}
      </select>
      <button
        className="small"
        disabled={!canSave}
        title={canSave ? `Save the current ${saveLabel.toLowerCase()} as a preset` : "Saving presets needs the desktop app"}
        onClick={() => requestSavePreset(category, side, saveLabel)}
      >
        Save…
      </button>
    </div>
  );
}
