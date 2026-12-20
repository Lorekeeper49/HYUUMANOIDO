import { catalog } from "../core";
import { useEditor } from "../editor";
import type { CatalogRegion, FrameValues, Proportions, StyleLookOptions } from "../types";
import { Section, Slider } from "./controls";
import { PresetPicker } from "./PresetPicker";

const pct = (v: number) => `${Math.round(v * 100)}%`;
const signed = (v: number) => (v > 0 ? "+" : "") + Math.round(v * 100);
const title = (k: string) => k.replace(/_/g, " ").replace(/^./, (c) => c.toUpperCase());
const PROPORTIONS: (keyof Proportions)[] = ["head_size", "torso_length", "arm_length", "leg_length"];
const FRAME: (keyof FrameValues)[] = ["neck_length", "neck_thickness", "shoulder_width", "hip_width", "glutes", "posture"];

/** The style's name: its preset's, if it came from one. */
export function useStyleName(): string {
  const { spec, library } = useEditor();
  const id = spec.style.preset;
  if (!id) return "Realistic";
  return library.find((e) => e.preset.id === id)?.preset.name ?? id;
}

/** A compact style switch for the top bar: every style preset, grouped by source. */
export function StyleSwitch() {
  const { spec, library, applyPreset } = useEditor();
  // Realistic first, then the rest as the library lists them.
  const styles = library
    .filter((e) => e.preset.category === "style")
    .sort((a, b) => Number(b.preset.id === "builtin:style_realistic") - Number(a.preset.id === "builtin:style_realistic"));
  const current = spec.style.preset ?? "builtin:style_realistic";
  return (
    <select
      className="style-switch"
      aria-label="Art style"
      title="Art style (edit it in the Style tab)"
      value={styles.some((e) => e.preset.id === current) ? current : ""}
      onChange={(ev) => {
        const entry = styles.find((e) => e.preset.id === ev.target.value);
        if (entry) applyPreset(entry, "both");
      }}
    >
      {!styles.some((e) => e.preset.id === current) && <option value="">{current}</option>}
      {styles.map((e) => (
        <option key={e.preset.id} value={e.preset.id}>
          {e.source.kind === "builtin" ? e.preset.name : `${e.preset.name} (${e.source.kind === "user" ? "mine" : e.source.name})`}
        </option>
      ))}
    </select>
  );
}

/** One region's style offsets, built from the catalog like the region panels. */
function RegionOffsets({ region }: { region: CatalogRegion }) {
  const { spec, update } = useEditor();
  const values = spec.style.shape.regions[region.key] ?? {};
  const changed = Object.values(values).some((v) => v !== 0);
  const set = (key: string, v: number) =>
    update((d) => {
      const r = (d.style.shape.regions[region.key] ??= {});
      if (Math.abs(v) < 1e-6) delete r[key];
      else r[key] = v;
      if (Object.keys(r).length === 0) delete d.style.shape.regions[region.key];
    });
  return (
    <Section title={region.label + (changed ? " •" : "")} defaultOpen={false}>
      {region.sidedness === "left_right" && <p className="hint">Applies to both sides.</p>}
      {region.groups.map((g) => (
        <div className="control-group" key={g.label}>
          {region.groups.length > 1 && <h4>{g.label}</h4>}
          {g.controls.map((c) => (
            <Slider key={c.key} label={c.label} value={values[c.key] ?? 0} min={-1} max={1} format={signed} onChange={(v) => set(c.key, v)} />
          ))}
        </div>
      ))}
    </Section>
  );
}

/**
 * The art style: pick or save a style preset, set its strength, and edit its
 * look and its shape offsets (added on top of the character's own values).
 */
export function StylePanel() {
  const { spec, update } = useEditor();
  const st = spec.style;
  const l = st.look;
  const name = useStyleName();
  const setLook = <K extends keyof StyleLookOptions>(k: K, v: StyleLookOptions[K]) => update((d) => void (d.style.look[k] = v));
  const toon = l.shading === "toon";
  const anime = l.eyes === "anime";

  return (
    <div className="options">
      <Section title="Style">
        <PresetPicker category="style" saveLabel="Style" />
        <p className="hint">
          {st.preset ? `Started from ${name}.` : "No style preset."} Change anything below to make your own, then save it to reuse and share it.
        </p>
        <Slider label="Strength" value={st.strength} min={0} max={1} format={pct} onChange={(v) => update((d) => void (d.style.strength = v))} />
        <p className="hint">0% looks realistic. The exact height always stays what you entered.</p>
      </Section>

      <Section title="Look">
        <div className="field-row">
          <span>Shading</span>
          <span className="unit-toggle" role="group" aria-label="Shading">
            <button className={!toon ? "on" : ""} onClick={() => setLook("shading", "realistic")}>
              Realistic
            </button>
            <button className={toon ? "on" : ""} onClick={() => setLook("shading", "toon")}>
              Toon
            </button>
          </span>
        </div>
        {toon && (
          <>
            <Slider label="Shadow tone" value={l.shadow_tone} min={0} max={1} limits={[0, 1]} format={pct} onChange={(v) => setLook("shadow_tone", v)} />
            <Slider label="Shadow softness" value={l.shadow_softness} min={0} max={1} limits={[0, 1]} format={pct} onChange={(v) => setLook("shadow_softness", v)} />
          </>
        )}
        <Slider
          label="Outline"
          value={l.outline_mm}
          min={0}
          max={5}
          step={0.1}
          limits={[0, 1000]}
          format={(v) => (v === 0 ? "none" : `${v.toFixed(1)} mm`)}
          parse={(t) => (/^\s*none\s*$/i.test(t) ? 0 : Number.isFinite(parseFloat(t)) ? parseFloat(t) : null)}
          onChange={(v) => setLook("outline_mm", v)}
        />
        {l.outline_mm > 0 && (
          <label className="field-row">
            <span>Outline colour</span>
            <input type="color" value={l.outline_color} onChange={(e) => setLook("outline_color", e.target.value.toUpperCase())} />
          </label>
        )}
        <Slider label="Skin detail" value={l.skin_detail} min={0} max={1} limits={[0, 100]} ends={["Flat", "Full"]} format={pct} onChange={(v) => setLook("skin_detail", v)} />
        <Slider label="Blush" value={l.blush} min={0} max={1} limits={[0, 100]} format={pct} onChange={(v) => setLook("blush", v)} />
        <Slider label="Lip tint" value={l.lip_tint} min={0} max={1} limits={[0, 100]} format={pct} onChange={(v) => setLook("lip_tint", v)} />
        <div className="field-row">
          <span>Eyes</span>
          <span className="unit-toggle" role="group" aria-label="Eye style">
            <button className={!anime ? "on" : ""} onClick={() => setLook("eyes", "realistic")}>
              Realistic
            </button>
            <button className={anime ? "on" : ""} onClick={() => setLook("eyes", "anime")}>
              Drawn
            </button>
          </span>
        </div>
        {anime && (
          <>
            <Slider label="Iris size" value={l.iris_size} min={0.5} max={1.5} limits={[0.05, 100]} format={pct} onChange={(v) => setLook("iris_size", v)} />
            <Slider label="Highlights" value={l.eye_highlights} min={0} max={1} limits={[0, 100]} format={pct} onChange={(v) => setLook("eye_highlights", v)} />
          </>
        )}
        <Slider label="Hair detail" value={l.hair_detail} min={0} max={1} limits={[0, 100]} ends={["Flat", "Strands"]} format={pct} onChange={(v) => setLook("hair_detail", v)} />
      </Section>

      <Section title="Shape: proportions and frame" defaultOpen={false}>
        <p className="hint">Offsets added to the character's own values.</p>
        {PROPORTIONS.map((k) => (
          <Slider key={k} label={title(k)} value={st.shape.proportions[k]} min={-1} max={1} format={signed} onChange={(v) => update((d) => void (d.style.shape.proportions[k] = v))} />
        ))}
        {FRAME.map((k) => (
          <Slider key={k} label={title(k)} value={st.shape.frame[k]} min={-1} max={1} format={signed} onChange={(v) => update((d) => void (d.style.shape.frame[k] = v))} />
        ))}
      </Section>

      <h3 className="panel-heading">Shape: face and body</h3>
      {catalog().regions.map((r) => (
        <RegionOffsets key={r.key} region={r} />
      ))}
    </div>
  );
}
