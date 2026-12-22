import { useEffect, useState } from "react";
import { loadBodyModel, type BodyModel, type RandomizeOptions } from "../core";
import { useEditor } from "../editor";
import type { AnimalEars, CharacterSpec, Crest, FantasyParts, Fins, Horns, ProceduralShape, Tail, Tusks, Wings } from "../types";
import { Section, Slider } from "./controls";
import { PresetPicker } from "./PresetPicker";

const pct = (v: number) => `${Math.round(v * 100)}%`;
const signed = (v: number) => (v > 0 ? "+" : "") + Math.round(v * 100);
const times = (v: number) => `×${Math.pow(1.6, v).toFixed(2)}`;
/** "×1.5", "1.5x" or "1.5" → the offset giving that factor. */
const parseTimes = (t: string): number | null => {
  const n = parseFloat(t.replace(/[×x*\s]/gi, ""));
  return Number.isFinite(n) && n > 0 ? Math.log(n) / Math.log(1.6) : null;
};
const title = (k: string) => k.replace(/_/g, " ").replace(/^./, (c) => c.toUpperCase());

const DEFAULTS: { [K in keyof FantasyParts]: NonNullable<FantasyParts[K]> } = {
  horns: { style: "curved", size: 1, length: 1, thickness: 1, curve: 0.5, spread: 0.3, tilt: 0, placement: 0.3, color: null },
  ears: { style: "cat", size: 1, length: 1, spread: 0.3, droop: 0, placement: 0.3, color: null },
  tail: { style: "cat", length: 1, thickness: 1, curl: 0.5, lift: 0, color: null },
  fins: { back: 1, forearms: 0, calves: 0, head: 0, color: null },
  crest: { style: "spikes", height: 1, count: 7, extent: 0.6, color: null },
  tusks: { length: 1, thickness: 1, curve: 0.3, spread: 0, color: null },
  wings: { style: "feathered", size: 1, length: 1, width: 1, spread: 0.7, lift: 0.2, placement: 0.6, color: null },
};

const LABEL: Record<keyof FantasyParts, string> = {
  horns: "Horns",
  ears: "Animal ears",
  tail: "Tail",
  fins: "Fins",
  crest: "Crest",
  tusks: "Tusks",
  wings: "Wings",
};

const AUTO_COLOR: Record<keyof FantasyParts, string> = {
  horns: "horn",
  ears: "hair colour",
  tail: "hair or skin colour",
  fins: "skin colour",
  crest: "matches the style",
  tusks: "ivory",
  wings: "matches the style",
};

function Choice<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: readonly T[]; onChange: (v: T) => void }) {
  return (
    <div className="field-row">
      <span>{label}</span>
      <span className="unit-toggle" role="group" aria-label={label}>
        {options.map((o) => (
          <button key={o} className={value === o ? "on" : ""} onClick={() => onChange(o)}>
            {title(o)}
          </button>
        ))}
      </span>
    </div>
  );
}

/** One fantasy part: on/off, then its settings. */
function PartSection<K extends keyof FantasyParts>({ part, children }: { part: K; children: (p: NonNullable<FantasyParts[K]>, set: <F extends keyof NonNullable<FantasyParts[K]>>(f: F, v: NonNullable<FantasyParts[K]>[F]) => void) => React.ReactNode }) {
  const { spec, update } = useEditor();
  const value = spec.fantasy[part] as NonNullable<FantasyParts[K]> | null;
  const set = <F extends keyof NonNullable<FantasyParts[K]>>(f: F, v: NonNullable<FantasyParts[K]>[F]) =>
    update((d) => {
      const p = d.fantasy[part] as unknown as Record<string, unknown> | null;
      if (p) p[f as string] = v;
    });
  const color = value ? (value as { color: string | null }).color : null;
  return (
    <Section title={LABEL[part] + (value ? " •" : "")} defaultOpen={!!value}>
      <label className="field-row">
        <span>Show</span>
        <input
          type="checkbox"
          checked={!!value}
          onChange={(e) => update((d) => void ((d.fantasy as unknown as Record<string, unknown>)[part] = e.target.checked ? structuredClone(DEFAULTS[part]) : null))}
        />
      </label>
      {value && (
        <>
          {children(value, set)}
          <div className="field-row">
            <span>Colour</span>
            <span>
              <label className="inline">
                <input
                  type="checkbox"
                  checked={color === null}
                  onChange={(e) => set("color" as keyof NonNullable<FantasyParts[K]>, (e.target.checked ? null : "#7A6A58") as never)}
                />{" "}
                auto ({AUTO_COLOR[part]})
              </label>{" "}
              {color !== null && <input type="color" value={color} onChange={(e) => set("color" as keyof NonNullable<FantasyParts[K]>, e.target.value.toUpperCase() as never)} />}
            </span>
          </div>
        </>
      )}
    </Section>
  );
}

/** Wings, horns, animal ears, tails, fins, crests and tusks. */
export function FantasyPanel() {
  return (
    <div className="options">
      <Section title="Fantasy parts presets">
        <PresetPicker category="fantasy_parts" saveLabel="Fantasy parts" />
        <p className="hint">Parts are generated to fit this body and follow every slider. Like hair, they don't count towards the height.</p>
      </Section>
      <PartSection part="wings">
        {(w: Wings, set) => (
          <>
            <Choice label="Style" value={w.style} options={["feathered", "bat", "butterfly", "dragonfly"] as const} onChange={(v) => set("style", v)} />
            <Slider label="Size" value={w.size} min={0.3} max={2} limits={[0, 100]} format={pct} onChange={(v) => set("size", v)} />
            <Slider label="Length" value={w.length} min={0.3} max={2} limits={[0, 100]} format={pct} onChange={(v) => set("length", v)} />
            <Slider label="Width" value={w.width} min={0.3} max={2} limits={[0, 100]} format={pct} onChange={(v) => set("width", v)} />
            <Slider label="Spread" value={w.spread} min={0} max={1} ends={["Folded", "Open"]} format={pct} onChange={(v) => set("spread", v)} />
            <Slider label="Lift" value={w.lift} min={-1} max={1} ends={["Lowered", "Raised"]} format={signed} onChange={(v) => set("lift", v)} />
            <Slider label="Placement" value={w.placement} min={0} max={1} limits={[0, 1]} ends={["Mid-back", "Shoulders"]} format={pct} onChange={(v) => set("placement", v)} />
            <p className="hint">Exports give wings their own bones (wing_01_l, wing_01_r and so on), so they can flap.</p>
          </>
        )}
      </PartSection>
      <PartSection part="horns">
        {(h: Horns, set) => (
          <>
            <Choice label="Style" value={h.style} options={["straight", "curved", "ram", "antlers"] as const} onChange={(v) => set("style", v)} />
            <Slider label="Size" value={h.size} min={0.3} max={2} limits={[0, 100]} format={pct} onChange={(v) => set("size", v)} />
            <Slider label="Length" value={h.length} min={0.3} max={2.5} limits={[0, 100]} format={pct} onChange={(v) => set("length", v)} />
            <Slider label="Thickness" value={h.thickness} min={0.3} max={2} limits={[0, 100]} format={pct} onChange={(v) => set("thickness", v)} />
            <Slider label="Curve" value={h.curve} min={-1} max={1.5} format={signed} onChange={(v) => set("curve", v)} />
            <Slider label="Spread" value={h.spread} min={-1} max={1} ends={["Inward", "Outward"]} format={signed} onChange={(v) => set("spread", v)} />
            <Slider label="Tilt" value={h.tilt} min={-1} max={1} ends={["Back", "Forward"]} format={signed} onChange={(v) => set("tilt", v)} />
            <Slider label="Placement" value={h.placement} min={0} max={1} limits={[0, 1]} ends={["Forehead", "Back"]} format={pct} onChange={(v) => set("placement", v)} />
          </>
        )}
      </PartSection>
      <PartSection part="ears">
        {(e: AnimalEars, set) => (
          <>
            <Choice label="Style" value={e.style} options={["cat", "fox", "wolf", "rabbit"] as const} onChange={(v) => set("style", v)} />
            <Slider label="Size" value={e.size} min={0.3} max={2} limits={[0, 100]} format={pct} onChange={(v) => set("size", v)} />
            <Slider label="Length" value={e.length} min={0.3} max={2} limits={[0, 100]} format={pct} onChange={(v) => set("length", v)} />
            <Slider label="Spread" value={e.spread} min={-1} max={1} ends={["Upright", "Outward"]} format={signed} onChange={(v) => set("spread", v)} />
            <Slider label="Droop" value={e.droop} min={-1} max={1} ends={["Back", "Forward"]} format={signed} onChange={(v) => set("droop", v)} />
            <Slider label="Placement" value={e.placement} min={0} max={1} limits={[0, 1]} ends={["Top", "Sides"]} format={pct} onChange={(v) => set("placement", v)} />
          </>
        )}
      </PartSection>
      <PartSection part="tail">
        {(t: Tail, set) => (
          <>
            <Choice label="Style" value={t.style} options={["cat", "fox", "reptile", "demon"] as const} onChange={(v) => set("style", v)} />
            <Slider label="Length" value={t.length} min={0.2} max={2.5} limits={[0, 100]} format={pct} onChange={(v) => set("length", v)} />
            <Slider label="Thickness" value={t.thickness} min={0.3} max={2.5} limits={[0, 100]} format={pct} onChange={(v) => set("thickness", v)} />
            <Slider label="Curl" value={t.curl} min={-1} max={1.5} ends={["Down", "Up"]} format={signed} onChange={(v) => set("curl", v)} />
            <Slider label="Lift" value={t.lift} min={-1} max={1} ends={["Low", "Raised"]} format={signed} onChange={(v) => set("lift", v)} />
            <p className="hint">Exports give the tail its own bones (tail_01 to tail_05).</p>
          </>
        )}
      </PartSection>
      <PartSection part="fins">
        {(f: Fins, set) => (
          <>
            <Slider label="Back" value={f.back} min={0} max={2} limits={[0, 100]} format={(v) => (v === 0 ? "none" : pct(v))} onChange={(v) => set("back", v)} />
            <Slider label="Forearms" value={f.forearms} min={0} max={2} limits={[0, 100]} format={(v) => (v === 0 ? "none" : pct(v))} onChange={(v) => set("forearms", v)} />
            <Slider label="Calves" value={f.calves} min={0} max={2} limits={[0, 100]} format={(v) => (v === 0 ? "none" : pct(v))} onChange={(v) => set("calves", v)} />
            <Slider label="Head" value={f.head} min={0} max={2} limits={[0, 100]} format={(v) => (v === 0 ? "none" : pct(v))} onChange={(v) => set("head", v)} />
          </>
        )}
      </PartSection>
      <PartSection part="crest">
        {(c: Crest, set) => (
          <>
            <Choice label="Style" value={c.style} options={["spikes", "ridge", "feathers"] as const} onChange={(v) => set("style", v)} />
            <Slider label="Height" value={c.height} min={0.2} max={2.5} limits={[0, 100]} format={pct} onChange={(v) => set("height", v)} />
            {c.style !== "ridge" && (
              <Slider label="Count" value={c.count} min={1} max={20} step={1} limits={[1, 64]} format={(v) => String(Math.round(v))} onChange={(v) => set("count", Math.round(v))} />
            )}
            <Slider label="Extent" value={c.extent} min={0} max={1} limits={[0, 1]} ends={["Top only", "To the neck"]} format={pct} onChange={(v) => set("extent", v)} />
          </>
        )}
      </PartSection>
      <PartSection part="tusks">
        {(t: Tusks, set) => (
          <>
            <Slider label="Length" value={t.length} min={0.3} max={2.5} limits={[0, 100]} format={pct} onChange={(v) => set("length", v)} />
            <Slider label="Thickness" value={t.thickness} min={0.3} max={2} limits={[0, 100]} format={pct} onChange={(v) => set("thickness", v)} />
            <Slider label="Curve" value={t.curve} min={-1} max={1.5} format={signed} onChange={(v) => set("curve", v)} />
            <Slider label="Spread" value={t.spread} min={-1} max={1} ends={["Inward", "Outward"]} format={signed} onChange={(v) => set("spread", v)} />
          </>
        )}
      </PartSection>
    </div>
  );
}

const SEGMENTS: [string, (keyof ProceduralShape)[]][] = [
  ["Head and neck", ["head_size", "neck_length", "neck_thickness"]],
  ["Torso", ["torso_length", "chest_size", "waist_size", "hip_size"]],
  ["Arms", ["upper_arm_length", "upper_arm_thickness", "forearm_length", "forearm_thickness", "hand_size"]],
  ["Legs", ["thigh_length", "thigh_thickness", "shin_length", "shin_thickness", "foot_size"]],
];

const RANDOM_GROUPS: [keyof RandomizeOptions, string][] = [
  ["body", "Body"],
  ["face", "Face"],
  ["skin", "Skin & eyes"],
  ["hair", "Hair"],
  ["fantasy", "Fantasy parts"],
  ["outfit", "Outfit"],
];
const KEEPS: [keyof RandomizeOptions, string][] = [
  ["keep_sex", "Sex"],
  ["keep_age", "Age"],
  ["keep_height", "Height"],
];

/** The procedural generator's segments, and the seeded randomizer. */
export function GeneratePanel() {
  const { spec, update, library } = useEditor();
  const procedural = spec.generator === "procedural";
  const [model, setModel] = useState<BodyModel | null>(null);
  useEffect(() => void loadBodyModel().then(setModel, () => setModel(null)), []);
  const [opts, setOpts] = useState<RandomizeOptions>({
    seed: spec.seed,
    body: true,
    face: true,
    skin: true,
    hair: true,
    fantasy: false,
    outfit: false,
    from_presets: true,
    keep_sex: false,
    keep_age: false,
    keep_height: false,
    amount: 1,
  });
  const run = (seed: number) => {
    if (!model) return;
    const o = { ...opts, seed };
    const extra = library.filter((e) => e.source.kind !== "builtin").map((e) => e.preset);
    setOpts(o);
    update((d) => {
      const next: CharacterSpec = model.randomize(d, o, extra);
      for (const k of Object.keys(d)) delete (d as unknown as Record<string, unknown>)[k];
      Object.assign(d, next);
    });
  };

  return (
    <div className="options">
      <Section title="Randomize">
        <div className="field-row">
          <span>Seed</span>
          <span>
            <input
              type="number"
              className="seed"
              min={0}
              max={4294967295}
              value={opts.seed}
              onChange={(e) => setOpts({ ...opts, seed: Math.max(0, Math.min(4294967295, Math.floor(Number(e.target.value) || 0))) })}
            />{" "}
            <button className="small" disabled={!model} onClick={() => run(opts.seed)} title="The same seed and choices always give the same character">
              Use seed
            </button>{" "}
            <button className="small" disabled={!model} onClick={() => run(Math.floor(Math.random() * 4294967295))}>
              🎲 New
            </button>
          </span>
        </div>
        <div className="checks">
          {RANDOM_GROUPS.map(([k, label]) => (
            <label key={k} className="inline">
              <input type="checkbox" checked={!!opts[k]} onChange={(e) => setOpts({ ...opts, [k]: e.target.checked })} /> {label}
            </label>
          ))}
        </div>
        <div className="checks">
          <span className="hint">Keep:</span>
          {KEEPS.map(([k, label]) => (
            <label key={k} className="inline">
              <input type="checkbox" checked={!!opts[k]} onChange={(e) => setOpts({ ...opts, [k]: e.target.checked })} /> {label}
            </label>
          ))}
        </div>
        <label className="inline" title="Off: every slider gets its own random value">
          <input type="checkbox" checked={opts.from_presets} onChange={(e) => setOpts({ ...opts, from_presets: e.target.checked })} /> Build from presets, yours included
        </label>
        <Slider label="Variety" value={opts.amount} min={0} max={2} limits={[0, 100]} ends={["Average", "Wild"]} format={pct} onChange={(v) => setOpts({ ...opts, amount: v })} />
        <p className="hint">Random ages are adults. Privates are never changed, and the adult-only rule still applies.</p>
      </Section>

      <Section title="Procedural generator">
        <div className="field-row">
          <span>Generator</span>
          <span className="unit-toggle" role="group" aria-label="Generator">
            <button className={!procedural ? "on" : ""} onClick={() => update((d) => void (d.generator = "morph"))}>
              Morph
            </button>
            <button className={procedural ? "on" : ""} onClick={() => update((d) => void (d.generator = "procedural"))}>
              Procedural
            </button>
          </span>
        </div>
        <p className="hint">
          Procedural rebuilds the body segment by segment around its skeleton, so lengths and thicknesses go far past what the morphs reach. Every other option still applies, and the
          height stays exact.
        </p>
        <PresetPicker category="procedural" saveLabel="Procedural shape" />
      </Section>
      {SEGMENTS.map(([label, keys]) => (
        <Section key={label} title={label + (keys.some((k) => spec.procedural[k] !== 0) ? " •" : "")} defaultOpen={procedural}>
          {!procedural && <p className="hint">Used when the generator is Procedural.</p>}
          {keys.map((k) => (
            <Slider key={k} label={title(k)} value={spec.procedural[k]} min={-1.5} max={1.5} format={times} parse={parseTimes} onChange={(v) => update((d) => void (d.procedural[k] = v))} />
          ))}
        </Section>
      ))}
    </div>
  );
}
