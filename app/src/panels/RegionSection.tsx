import { useState } from "react";
import { useEditor } from "../editor";
import type { CatalogRegion, CharacterSpec, PartKey, PresetCategory } from "../types";
import { Section, Slider } from "./controls";
import { PresetPicker } from "./PresetPicker";

const MIRROR_KEY: Record<string, keyof CharacterSpec["regions"]["mirror"]> = { arm: "arms", hand: "hands", leg: "legs", foot: "feet" };
const fmt = (v: number) => (v > 0 ? "+" : "") + Math.round(v * 100);

/** One body part: preset picker, left/right handling and every catalog control as a slider. */
export function RegionSection({ region }: { region: CatalogRegion }) {
  const { spec, update } = useEditor();
  const [side, setSide] = useState<"l" | "r">("l");

  const sided = region.sidedness === "left_right";
  const mirrorKey = MIRROR_KEY[region.key];
  const mirrored = sided && spec.regions.mirror[mirrorKey];
  const activeSide = mirrored ? "l" : side;
  const partKey = (sided ? `${region.key}_${activeSide}` : region.key) as PartKey;
  const part = spec.regions[partKey];
  const changed = Object.keys(part.values).length > 0 || part.preset !== null;
  const presetSide = !sided || mirrored ? "both" : activeSide === "l" ? "left" : "right";

  const setValue = (key: string, v: number) =>
    update((d) => {
      const values = d.regions[partKey].values;
      if (Math.abs(v) < 1e-6) delete values[key];
      else values[key] = v;
    });

  return (
    <Section title={region.label + (changed ? " •" : "")} defaultOpen={false}>
      <PresetPicker category={region.key as PresetCategory} side={presetSide} saveLabel={region.label} />
      {part.preset && <p className="hint">Started from preset {part.preset}</p>}

      {sided && (
        <div className="side-row">
          <label className="check">
            <input type="checkbox" checked={mirrored} onChange={(e) => update((d) => void (d.regions.mirror[mirrorKey] = e.target.checked))} />
            Mirror left and right
          </label>
          {!mirrored && (
            <span className="unit-toggle" role="group" aria-label="Side">
              <button className={side === "l" ? "on" : ""} onClick={() => setSide("l")}>
                Left
              </button>
              <button className={side === "r" ? "on" : ""} onClick={() => setSide("r")}>
                Right
              </button>
            </span>
          )}
        </div>
      )}
      {region.matures && <p className="hint">Takes effect gradually from age 10, fully from 18.</p>}
      {region.sidedness === "paired" && <p className="hint">Applies to both sides; use Asymmetry for natural differences.</p>}

      {region.groups.map((g) => (
        <div className="control-group" key={g.label}>
          {region.groups.length > 1 && <h4>{g.label}</h4>}
          {g.controls.map((c) => (
            <Slider
              key={c.key}
              label={c.label}
              value={part.values[c.key] ?? 0}
              min={c.min}
              max={1}
              format={fmt}
              onChange={(v) => setValue(c.key, v)}
            />
          ))}
        </div>
      ))}

      <button
        className="small ghost"
        disabled={!changed}
        onClick={() =>
          update((d) => {
            d.regions[partKey].values = {};
            d.regions[partKey].preset = null;
          })
        }
      >
        Reset {sided && !mirrored ? (activeSide === "l" ? "left " : "right ") : ""}
        {region.label.toLowerCase()}
      </button>
    </Section>
  );
}
