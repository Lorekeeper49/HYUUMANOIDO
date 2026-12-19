import { ADULT_AGE_YEARS, catalog, type HeightUnit } from "../core";
import { useEditor } from "../editor";
import { HeightInput, Section, Slider } from "./controls";
import { PresetPicker } from "./PresetPicker";

interface Props {
  heightUnit: HeightUnit;
  setHeightUnit: (u: HeightUnit) => void;
}

const pct = (v: number) => `${Math.round(v * 100)}%`;
const signed = (v: number) => (v > 0 ? "+" : "") + Math.round(v * 100);
const title = (k: string) => k.replace(/_/g, " ").replace(/^./, (c) => c.toUpperCase());

export function OptionsPanel({ heightUnit, setHeightUnit }: Props) {
  const { spec, update } = useEditor();
  const g = spec.global;
  const adult = g.age_years >= ADULT_AGE_YEARS;
  const privates = catalog().privates;

  return (
    <div className="options">
      <Section title="Body">
        <PresetPicker category="global" saveLabel="Body" />
        <Slider label="Body sex" value={g.sex} min={0} max={1} ends={["Female", "Male"]} format={pct} onChange={(v) => update((d) => void (d.global.sex = v))} />
        <Slider
          label="Age"
          value={g.age_years}
          min={1}
          max={120}
          step={1}
          format={(v) => `${Math.round(v)} years`}
          onChange={(v) => update((d) => void (d.global.age_years = v))}
        />
        <HeightInput cm={g.height_cm} unit={heightUnit} onUnitChange={setHeightUnit} onChange={(cm) => update((d) => void (d.global.height_cm = cm))} />
        <Slider label="Body fat" value={g.body_fat} min={0} max={1} format={pct} onChange={(v) => update((d) => void (d.global.body_fat = v))} />
        <Slider label="Muscles" value={g.muscle} min={0} max={1} format={pct} onChange={(v) => update((d) => void (d.global.muscle = v))} />
        <Slider label="Bust size" value={g.bust_size} min={0} max={1} format={pct} onChange={(v) => update((d) => void (d.global.bust_size = v))} />
        <Slider label="Asymmetry" value={g.asymmetry} min={0} max={1} format={pct} onChange={(v) => update((d) => void (d.global.asymmetry = v))} />
      </Section>

      <Section title="Ancestry" defaultOpen={false}>
        {(["african", "asian", "european"] as const).map((k) => (
          <Slider
            key={k}
            label={title(k)}
            value={g.ancestry[k] ?? 0}
            min={0}
            max={1}
            format={pct}
            onChange={(v) =>
              update((d) => {
                // Move one weight and rescale the others so they keep summing to 100%.
                const others = Object.keys(d.global.ancestry).filter((o) => o !== k);
                const rest = others.reduce((s, o) => s + d.global.ancestry[o], 0);
                d.global.ancestry[k] = v;
                for (const o of others) d.global.ancestry[o] = rest > 0 ? (d.global.ancestry[o] / rest) * (1 - v) : (1 - v) / others.length;
              })
            }
          />
        ))}
        <p className="hint">Blend freely; the weights always add up to 100%.</p>
      </Section>

      <Section title="Proportions" defaultOpen={false}>
        {(["head_size", "torso_length", "arm_length", "leg_length"] as const).map((k) => (
          <Slider key={k} label={title(k)} value={g.proportions[k]} min={-1} max={1} format={signed} onChange={(v) => update((d) => void (d.global.proportions[k] = v))} />
        ))}
        <p className="hint">Proportions change the body's shape; the height stays exactly what you entered.</p>
      </Section>

      <Section title="Skeletal frame" defaultOpen={false}>
        <PresetPicker category="frame" saveLabel="Frame" />
        {(["neck_length", "neck_thickness", "shoulder_width", "hip_width", "glutes", "posture"] as const).map((k) => (
          <Slider key={k} label={title(k)} value={spec.frame[k]} min={-1} max={1} format={signed} onChange={(v) => update((d) => void (d.frame[k] = v))} />
        ))}
        <p className="hint">Posture takes effect once the skeleton is added (phase 5).</p>
      </Section>

      <Section title="Skin" defaultOpen={false}>
        <PresetPicker category="skin" saveLabel="Skin" />
        <Slider label="Melanin" value={spec.surface.skin.melanin} min={0} max={1} ends={["Light", "Dark"]} format={pct} onChange={(v) => update((d) => void (d.surface.skin.melanin = v))} />
        <Slider label="Redness" value={spec.surface.skin.hemoglobin} min={0} max={1} format={pct} onChange={(v) => update((d) => void (d.surface.skin.hemoglobin = v))} />
        <label className="check">
          <input
            type="checkbox"
            checked={spec.surface.skin.custom_color !== null}
            onChange={(e) => update((d) => void (d.surface.skin.custom_color = e.target.checked ? "#5B7F4A" : null))}
          />
          Custom skin colour
          {spec.surface.skin.custom_color !== null && (
            <input type="color" value={spec.surface.skin.custom_color} onChange={(e) => update((d) => void (d.surface.skin.custom_color = e.target.value))} />
          )}
        </label>
      </Section>

      <Section title="Privates" defaultOpen={false}>
        <label className={`check ${adult ? "" : "disabled"}`}>
          <input type="checkbox" disabled={!adult} checked={spec.privates.enabled} onChange={(e) => update((d) => void (d.privates.enabled = e.target.checked))} />
          Include privates
        </label>
        {!adult && <p className="hint">Only available for adult bodies (age {ADULT_AGE_YEARS} or older).</p>}
        {adult && spec.privates.enabled && (
          <p className="hint">
            Saved with the character. The geometry is a separate attached mesh, added with eyes, teeth and hair in phase 4, so it isn't shown
            yet{privates.groups.length ? " and its shape controls appear then" : ""}.
          </p>
        )}
        {adult && !spec.privates.enabled && <p className="hint">Off by default.</p>}
      </Section>
    </div>
  );
}
