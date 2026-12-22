import { useEffect, useState } from "react";
import { loadBodyModel, type HairSlot, type StyleOption } from "../core";
import { useEditor } from "../editor";
import type { CharacterSpec, PresetCategory } from "../types";
import { Section, Slider } from "./controls";
import { DecalsSection } from "./DecalsSection";
import { PresetPicker } from "./PresetPicker";

const pct = (v: number) => `${Math.round(v * 100)}%`;

const EYE_SWATCHES: [string, string][] = [
  ["Dark brown", "#3B2414"],
  ["Brown", "#5A3B22"],
  ["Hazel", "#7A6030"],
  ["Amber", "#A0702A"],
  ["Green", "#4E7A3A"],
  ["Grey", "#7D8A92"],
  ["Blue", "#3E6FB0"],
  ["Light blue", "#7FA8D8"],
];

const HAIR_SWATCHES: [string, string][] = [
  ["Black", "#151210"],
  ["Dark brown", "#3B2A1E"],
  ["Brown", "#6A4A30"],
  ["Auburn", "#7A3520"],
  ["Ginger", "#B5582A"],
  ["Dark blond", "#9A7A4A"],
  ["Blond", "#D6B676"],
  ["Platinum", "#E8DCC2"],
  ["Grey", "#8E8C88"],
  ["White", "#EDEDEA"],
];

function useStyleOptions(): Record<HairSlot, StyleOption[]> | null {
  const [opts, setOpts] = useState<Record<HairSlot, StyleOption[]> | null>(null);
  useEffect(() => {
    let alive = true;
    loadBodyModel()
      .then((m) => alive && setOpts(m.styleOptions))
      .catch(() => alive && setOpts(null));
    return () => {
      alive = false;
    };
  }, []);
  return opts;
}

function Swatches({ value, list, onPick, label }: { value: string; list: [string, string][]; onPick: (c: string) => void; label: string }) {
  return (
    <div className="swatches" role="group" aria-label={label}>
      {list.map(([name, c]) => (
        <button
          key={c}
          className={`swatch ${value.toUpperCase() === c ? "on" : ""}`}
          style={{ background: c }}
          title={name}
          aria-label={name}
          onClick={() => onPick(c)}
        />
      ))}
      <input type="color" value={value} onChange={(e) => onPick(e.target.value.toUpperCase())} title="Custom colour" aria-label={`Custom ${label.toLowerCase()}`} />
    </div>
  );
}

const SLOT_CATEGORY: Record<HairSlot, PresetCategory> = {
  scalp: "scalp_hair",
  facial: "facial_hair",
  eyebrows: "eyebrows",
  eyelashes: "eyelashes",
  body: "body_hair",
};

function HairSlotControls({ slot, title, options, allowNone, hint }: { slot: HairSlot; title: string; options: StyleOption[]; allowNone: boolean; hint?: string }) {
  const { spec, update } = useEditor();
  const part = spec.hair[slot];
  const current = options.find((o) => o.id === part.style);
  const meshes = options.filter((o) => !o.painted);
  const painted = options.filter((o) => o.painted);
  const set = (f: (h: CharacterSpec["hair"][HairSlot]) => void) => update((d) => f(d.hair[slot]));
  return (
    <Section title={title} defaultOpen={slot === "scalp"}>
      <PresetPicker category={SLOT_CATEGORY[slot]} saveLabel={title} />
      <label className="field">
        <span>Style</span>
        <select value={part.style ?? ""} onChange={(e) => set((h) => void (h.style = e.target.value || null))}>
          {allowNone && <option value="">None</option>}
          {part.style && !current && <option value={part.style}>{part.style} (not installed)</option>}
          {meshes.length > 0 && (
            <optgroup label={slot === "facial" ? "Hair" : "Hair mesh"}>
              {meshes.map((o) => (
                <option key={o.id} value={o.id}>
                  {o.name}
                </option>
              ))}
            </optgroup>
          )}
          {painted.length > 0 && (
            <optgroup label="Painted on the skin">
              {painted.map((o) => (
                <option key={o.id} value={o.id}>
                  {o.name}
                </option>
              ))}
            </optgroup>
          )}
        </select>
      </label>
      {current && (current.painted || slot === "facial") && (
        <>
          <Slider label="Density" value={part.density} min={0} max={1} format={pct} onChange={(v) => set((h) => void (h.density = v))} />
          <Slider label="Length" value={part.length} min={0} max={1} format={pct} onChange={(v) => set((h) => void (h.length = v))} />
        </>
      )}
      {hint && <p className="hint">{hint}</p>}
    </Section>
  );
}

export function SurfacePanel() {
  const { spec, update } = useEditor();
  const s = spec.surface;
  const d = s.details;
  const options = useStyleOptions();
  const young = spec.global.age_years < 20;

  return (
    <div className="options">
      <Section title="Skin">
        <PresetPicker category="skin" saveLabel="Skin" />
        <Slider label="Melanin" value={s.skin.melanin} min={0} max={1} ends={["Light", "Dark"]} format={pct} onChange={(v) => update((x) => void (x.surface.skin.melanin = v))} />
        <Slider label="Redness" value={s.skin.hemoglobin} min={0} max={1} format={pct} onChange={(v) => update((x) => void (x.surface.skin.hemoglobin = v))} />
        <label className="check">
          <input
            type="checkbox"
            checked={s.skin.custom_color !== null}
            onChange={(e) => update((x) => void (x.surface.skin.custom_color = e.target.checked ? "#5B7F4A" : null))}
          />
          Custom skin colour
          {s.skin.custom_color !== null && (
            <input type="color" value={s.skin.custom_color} onChange={(e) => update((x) => void (x.surface.skin.custom_color = e.target.value.toUpperCase()))} />
          )}
        </label>
      </Section>

      <Section title="Skin details" defaultOpen={false}>
        <PresetPicker category="skin_details" saveLabel="Skin details" />
        <Slider label="Freckles" value={d.freckles} min={0} max={1} format={pct} onChange={(v) => update((x) => void (x.surface.details.freckles = v))} />
        <Slider label="Moles" value={d.moles} min={0} max={1} format={pct} onChange={(v) => update((x) => void (x.surface.details.moles = v))} />
        <Slider label="Pores" value={d.pores} min={0} max={1} format={pct} onChange={(v) => update((x) => void (x.surface.details.pores = v))} />
        <Slider label="Extra wrinkles" value={d.wrinkles} min={0} max={1} format={pct} onChange={(v) => update((x) => void (x.surface.details.wrinkles = v))} />
        <Slider label="Vitiligo" value={d.vitiligo} min={0} max={1} format={pct} onChange={(v) => update((x) => void (x.surface.details.vitiligo = v))} />
        <p className="hint">Wrinkles and age spots also come with age. Freckles gather on the face, shoulders and forearms. The pattern changes with the seed.</p>
        <Slider label="Seed" value={spec.seed} min={0} max={9999} step={1} limits={[0, 4294967295]} format={(v) => String(Math.round(v))} onChange={(v) => update((x) => void (x.seed = Math.round(v)))} />
      </Section>

      <DecalsSection />

      <Section title="Eyes" defaultOpen={false}>
        <Swatches value={s.eye_color} list={EYE_SWATCHES} label="Eye colour" onPick={(c) => update((x) => void (x.surface.eye_color = c))} />
        <label className="check">
          <input
            type="checkbox"
            checked={s.eye_color_right !== null}
            onChange={(e) => update((x) => void (x.surface.eye_color_right = e.target.checked ? "#3E6FB0" : null))}
          />
          Different colour for the right eye
        </label>
        {s.eye_color_right !== null && (
          <Swatches value={s.eye_color_right} list={EYE_SWATCHES} label="Right eye colour" onPick={(c) => update((x) => void (x.surface.eye_color_right = c))} />
        )}
      </Section>

      <Section title="Hair colour">
        <Swatches value={s.hair_color} list={HAIR_SWATCHES} label="Hair colour" onPick={(c) => update((x) => void (x.surface.hair_color = c))} />
        <p className="hint">Used for scalp, facial and body hair, eyebrows and (darker) eyelashes.</p>
      </Section>

      {options === null ? (
        <p className="hint">Hair styles appear once the base mesh has loaded.</p>
      ) : (
        <>
          <HairSlotControls slot="scalp" title="Scalp hair" options={options.scalp} allowNone />
          <HairSlotControls slot="eyebrows" title="Eyebrows" options={options.eyebrows} allowNone />
          <HairSlotControls slot="eyelashes" title="Eyelashes" options={options.eyelashes} allowNone />
          <HairSlotControls
            slot="facial"
            title="Facial hair"
            options={options.facial}
            allowNone
            hint={young ? "Facial hair grows in between ages 12 and 20, so it shows faintly or not at all at this age." : "Beards and moustaches are real hair: past 60% length they hang down over the chest. Stubble is drawn on the skin."}
          />
          <HairSlotControls
            slot="body"
            title="Body hair"
            options={options.body}
            allowNone
            hint={`Arms and legs for everyone; chest and belly hair follow body sex.${young ? " Body hair grows in between ages 12 and 20." : ""}`}
          />
        </>
      )}
    </div>
  );
}
