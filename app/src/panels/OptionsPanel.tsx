import { ADULT_AGE_YEARS, type HeightUnit } from "../core";
import type { CharacterSpec } from "../types";
import { HeightInput, Section, Slider } from "./controls";

interface Props {
  spec: CharacterSpec;
  update: (change: (draft: CharacterSpec) => void) => void;
  heightUnit: HeightUnit;
  setHeightUnit: (u: HeightUnit) => void;
}

const pct = (v: number) => `${Math.round(v * 100)}%`;
const signed = (v: number) => (v > 0 ? "+" : "") + Math.round(v * 100);

export function OptionsPanel({ spec, update, heightUnit, setHeightUnit }: Props) {
  const g = spec.global;
  const adult = g.age_years >= ADULT_AGE_YEARS;

  return (
    <div className="options">
      <Section title="Body">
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

      <Section title="Proportions">
        {(["head_size", "torso_length", "arm_length", "leg_length"] as const).map((k) => (
          <Slider
            key={k}
            label={k.replace("_", " ").replace(/^./, (c) => c.toUpperCase())}
            value={g.proportions[k]}
            min={-1}
            max={1}
            format={signed}
            onChange={(v) => update((d) => void (d.global.proportions[k] = v))}
          />
        ))}
        <p className="hint">Proportions change the body's shape; the height stays exactly what you entered.</p>
      </Section>

      <Section title="Skeletal frame" defaultOpen={false}>
        {(["neck_length", "neck_thickness", "shoulder_width", "hip_width", "glutes", "posture"] as const).map((k) => (
          <Slider
            key={k}
            label={k.replace("_", " ").replace(/^./, (c) => c.toUpperCase())}
            value={spec.frame[k]}
            min={-1}
            max={1}
            format={signed}
            onChange={(v) => update((d) => void (d.frame[k] = v))}
          />
        ))}
      </Section>

      <Section title="Skin" defaultOpen={false}>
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
        <p className="hint">{adult ? "Off by default. Types arrive with the region options (phase 3)." : `Only available for adult bodies (age ${ADULT_AGE_YEARS} or older).`}</p>
      </Section>
    </div>
  );
}
