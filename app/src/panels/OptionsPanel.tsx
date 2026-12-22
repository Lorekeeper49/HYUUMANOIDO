import { useEffect, useState } from "react";
import { ADULT_AGE_YEARS, catalog, cupForDifference, differenceForCup, loadBodyModel, type BodyModel, type HeightUnit } from "../core";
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

type BustUnit = "cup" | "pct";

/**
 * Bust size, read out as a tape measure would give it: the cup (US sizing,
 * from bust minus underbust) and the bust circumference, or the bust as a
 * percentage of height. Type a cup ("DD", "34G"), a circumference ("96 cm",
 * "38 in") or a percentage of height ("55%") and the size is found for it,
 * with no cap: the slider only covers the usual range.
 */
function BustSlider({ heightUnit }: { heightUnit: HeightUnit }) {
  const { spec, update } = useEditor();
  const [model, setModel] = useState<BodyModel | null>(null);
  const [measure, setMeasure] = useState<{ bust: number; underbust: number } | null>(null);
  const [unit, setUnit] = useState<BustUnit>(() => (localStorage.getItem("bustUnit") as BustUnit) || "cup");
  useEffect(() => localStorage.setItem("bustUnit", unit), [unit]);
  useEffect(() => {
    loadBodyModel().then(setModel, () => setModel(null));
  }, []);
  useEffect(() => {
    if (!model) return;
    const t = setTimeout(() => setMeasure(model.measureBust(spec)), 120);
    return () => clearTimeout(t);
  }, [model, spec]);

  const height = spec.global.height_cm;
  const inches = heightUnit === "ft_in";
  const girth = (cm: number) => (inches ? `${(cm / 2.54).toFixed(1)} in` : `${Math.round(cm)} cm`);
  const display = !measure
    ? `${Math.round(spec.global.bust_size * 100)}%`
    : unit === "pct"
      ? `${((measure.bust / height) * 100).toFixed(1)}%`
      : `${cupForDifference(measure.bust - measure.underbust)} · ${girth(measure.bust)}`;

  const parse = (text: string): number | null => {
    if (!model) return null;
    const t = text.trim().toLowerCase().replace(",", ".");
    const num = t.match(/^(\d*\.?\d+)\s*(%|cm|in|"|inch|inches)?$/);
    if (num) {
      const n = Number(num[1]);
      const u = num[2] ?? (unit === "pct" ? "%" : inches ? "in" : "cm");
      const cm = u === "%" ? (n / 100) * height : u === "cm" ? n : n * 2.54;
      return model.bustSizeFor(spec, "bust", cm);
    }
    const diff = differenceForCup(t.replace(/\s*cup$/, ""));
    return diff === null ? null : model.bustSizeFor(spec, "cup", diff);
  };

  return (
    <Slider
      label="Bust"
      labelExtra={
        <span className="unit-toggle" role="group" aria-label="Bust readout">
          <button className={unit === "cup" ? "on" : ""} title="Cup size and bust measurement" onClick={() => setUnit("cup")}>
            cup
          </button>
          <button className={unit === "pct" ? "on" : ""} title="Bust measurement as a percentage of height" onClick={() => setUnit("pct")}>
            % height
          </button>
        </span>
      }
      value={spec.global.bust_size}
      min={0}
      max={1.5}
      display={display}
      parse={parse}
      onChange={(v) => update((d) => void (d.global.bust_size = v))}
    />
  );
}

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
          limits={[0, 100000]}
          format={(v) => `${Math.round(v)} years`}
          onChange={(v) => update((d) => void (d.global.age_years = v))}
        />
        <HeightInput cm={g.height_cm} unit={heightUnit} onUnitChange={setHeightUnit} onChange={(cm) => update((d) => void (d.global.height_cm = cm))} />
        <Slider label="Body fat" value={g.body_fat} min={0} max={1} format={pct} onChange={(v) => update((d) => void (d.global.body_fat = v))} />
        <Slider label="Muscles" value={g.muscle} min={0} max={1} format={pct} onChange={(v) => update((d) => void (d.global.muscle = v))} />
        <BustSlider heightUnit={heightUnit} />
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
            limits={[0, 1]}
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
        <p className="hint">Posture: + hunches the back, - stands very upright. The height stays exact either way.</p>
      </Section>

      <Section title="Privates" defaultOpen={false}>
        <label className={`check ${adult ? "" : "disabled"}`}>
          <input type="checkbox" disabled={!adult} checked={spec.privates.enabled} onChange={(e) => update((d) => void (d.privates.enabled = e.target.checked))} />
          Include privates
        </label>
        {!adult && <p className="hint">Only available for adult bodies (age {ADULT_AGE_YEARS} or older).</p>}
        {adult && <PresetPicker category="privates" saveLabel="Privates" />}
        {adult &&
          spec.privates.enabled &&
          privates.groups.flatMap((g) => g.controls).map((c) => (
            <Slider
              key={c.key}
              label={c.label}
              value={spec.privates.values[c.key] ?? 0}
              min={c.min}
              max={1}
              format={signed}
              onChange={(v) =>
                update((d) => {
                  if (Math.abs(v) < 1e-6) delete d.privates.values[c.key];
                  else d.privates.values[c.key] = v;
                })
              }
            />
          ))}
        {adult && !spec.privates.enabled && <p className="hint">Off by default.</p>}
      </Section>
    </div>
  );
}
