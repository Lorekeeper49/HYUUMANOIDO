import { useEditor, type Side } from "../editor";
import type { PresetCategory } from "../types";

/** Opens the preset browser for one category, plus a button to save the current values as a preset. */
export function PresetPicker({ category, side = "both", saveLabel, disabled = false }: { category: PresetCategory; side?: Side; saveLabel: string; disabled?: boolean }) {
  const { library, browsing, browse, requestSavePreset, canSave } = useEditor();
  const count = library.filter((e) => e.preset.category === category).length;
  const open = browsing?.category === category && browsing.side === side;

  return (
    <div className="preset-picker">
      <button className={`small browse ${open ? "on" : ""}`} disabled={disabled || count === 0} aria-expanded={open} aria-label={`${saveLabel} presets`} onClick={() => browse(open ? null : { category, side })}>
        <span>{count ? "Presets" : "No presets yet"}</span>
        {count > 0 && <span className="muted">{count} ›</span>}
      </button>
      <button
        className="small"
        disabled={!canSave || disabled}
        title={canSave ? `Save the current ${saveLabel.toLowerCase()} as a preset` : "Saving presets needs the desktop app"}
        onClick={() => requestSavePreset(category, side, saveLabel)}
      >
        Save…
      </button>
    </div>
  );
}
