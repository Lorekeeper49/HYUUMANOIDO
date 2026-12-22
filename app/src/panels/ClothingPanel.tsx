import { useEffect, useRef, useState } from "react";
import { garmentKinds, loadBodyModel, type PartInfo } from "../core";
import { useEditor } from "../editor";
import { addGarmentFile, deleteGarment, importGarment, listGarments, onGarmentsChanged, pickGarment, shareGarment, type GarmentSource, type OwnGarment } from "../garments";
import { inTauri } from "../library";
import { Modal } from "../Modal";
import type { DesignValues, FabricKind, FabricPattern, Garment, GarmentKindInfo, GarmentLayer } from "../types";
import { Section, Slider } from "./controls";
import { pictureToDataUri } from "./DecalsSection";
import { PresetPicker } from "./PresetPicker";

const pct = (v: number) => `${Math.round(v * 100)}%`;
const mm = (v: number) => `${v.toFixed(1)} mm`;
const cm = (v: number) => `${v.toFixed(1)} cm`;

const LAYERS: [GarmentLayer, string][] = [
  ["underwear", "Underwear"],
  ["base", "Base"],
  ["outer", "Outer"],
  ["coat", "Coat"],
  ["accessory", "Shoes, gloves, hats"],
];
const FABRICS: [FabricKind, string][] = [
  ["cotton", "Cotton"],
  ["denim", "Denim"],
  ["knit", "Knit"],
  ["wool", "Wool"],
  ["leather", "Leather"],
  ["silk", "Silk / satin"],
  ["latex", "Latex"],
  ["metal", "Metal plate"],
  ["chain_mail", "Chain mail"],
];
const PATTERNS: [FabricPattern, string][] = [
  ["solid", "Plain"],
  ["stripes", "Stripes"],
  ["vertical_stripes", "Vertical stripes"],
  ["checks", "Checks"],
  ["plaid", "Plaid"],
  ["polka_dots", "Polka dots"],
  ["picture", "Your picture"],
];

type NumberSetting = Exclude<keyof DesignValues, "hood" | "straps">;
interface SettingInfo {
  label: string;
  max?: number;
  min?: number;
  step?: number;
  limits?: [number, number];
  format?: (v: number) => string;
  ends?: [string, string];
}
const SETTINGS: Record<NumberSetting, SettingInfo> = {
  length: { label: "Length", ends: ["Short", "Long"] },
  sleeve_length: { label: "Sleeve length", ends: ["Sleeveless", "Wrist"] },
  sleeve_flare: { label: "Sleeve flare" },
  neckline: { label: "Neckline depth", ends: ["High", "Deep"] },
  neck_width: { label: "Neckline width", ends: ["Close", "Off shoulder"] },
  v_neck: { label: "Neckline shape", ends: ["Round", "V"] },
  waist: { label: "Waistband", ends: ["Low", "High"] },
  fit: { label: "Fit", ends: ["Skin-tight", "Loose"] },
  thickness_mm: { label: "Thickness", min: 0.3, max: 10, step: 0.1, limits: [0.05, 200], format: mm },
  flare: { label: "Flare" },
  slit: { label: "Side slit" },
  open_front: { label: "Open front", ends: ["Closed", "Wide open"] },
  cuffs: { label: "Ribbed cuffs" },
  sole_cm: { label: "Sole thickness", max: 12, step: 0.1, limits: [0, 40], format: cm },
};

const newGarment = (kind: string, asset?: string): Garment => ({
  kind,
  ...(asset ? { asset } : {}),
  design: {},
  fabric: { pattern: "solid", pattern_color: "#222222", pattern_scale_cm: 6 },
  hide_body: true,
});

interface Props {
  onNote: (...n: string[]) => void;
  onError: (e: unknown) => void;
  canConvertFbx: boolean;
}

/** What the character wears: outfits, designed garments and modelled ones. */
export function ClothingPanel({ onNote, onError, canConvertFbx }: Props) {
  const { spec, update } = useEditor();
  const kinds = garmentKinds();
  const garments = spec.clothing.garments;
  const [modelled, setModelled] = useState<PartInfo[]>([]);
  const [own, setOwn] = useState<OwnGarment[]>([]);
  const [open, setOpen] = useState<number | null>(null);
  const [source, setSource] = useState<GarmentSource | null>(null);
  const file = useRef<HTMLInputElement>(null);

  useEffect(() => {
    let alive = true;
    const refresh = () => listGarments().then((l) => alive && setOwn(l)).catch(onError);
    loadBodyModel().then((m) => alive && setModelled(m.parts.filter((p) => p.kind === "Clothing")), () => {});
    void refresh();
    const off = onGarmentsChanged(refresh);
    return () => {
      alive = false;
      off();
    };
  }, [onError]);

  const add = (g: Garment) => {
    setOpen(garments.length);
    update((d) => void d.clothing.garments.push(g));
  };
  const nameOf = (g: Garment): string => {
    if (g.name) return g.name;
    if (g.kind !== "asset") return kinds.find((k) => k.kind === g.kind)?.label ?? g.kind;
    const id = g.asset ?? "";
    if (id.startsWith("builtin:")) return modelled.find((m) => m.id === id.slice(8))?.name ?? id;
    return own.find((o) => o.id === id.slice(5))?.name ?? id;
  };
  const take = (src: GarmentSource) => {
    if (src.ext !== "hyuugarment") return setSource(src);
    addGarmentFile(src)
      .then((g) => g && (add(newGarment("asset", `user:${g.id}`)), onNote(`Added "${g.name}" to your garments.`)))
      .catch(onError);
  };

  const groups = new Map<string, GarmentKindInfo[]>();
  for (const k of kinds) groups.set(k.group, [...(groups.get(k.group) ?? []), k]);

  return (
    <div className="options">
      <Section title="Outfit">
        <PresetPicker category="outfit" saveLabel="Outfit" />
        <div className="field-row">
          <select
            value=""
            aria-label="Add a garment"
            onChange={(e) => {
              const v = e.target.value;
              if (v) add(v.includes(":") ? newGarment("asset", v) : newGarment(v));
            }}
          >
            <option value="">Add a garment…</option>
            {[...groups].map(([label, list]) => (
              <optgroup key={label} label={label}>
                {list.map((k) => (
                  <option key={k.kind} value={k.kind}>
                    {k.label}
                  </option>
                ))}
              </optgroup>
            ))}
            {modelled.length > 0 && (
              <optgroup label="Modelled (MakeHuman)">
                {modelled.map((m) => (
                  <option key={m.id} value={`builtin:${m.id}`}>
                    {m.name}
                  </option>
                ))}
              </optgroup>
            )}
            {own.length > 0 && (
              <optgroup label="My garments">
                {own.map((g) => (
                  <option key={g.id} value={`user:${g.id}`}>
                    {g.name}
                  </option>
                ))}
              </optgroup>
            )}
          </select>
          <button className="small ghost" disabled={!garments.length} onClick={() => update((d) => void (d.clothing.garments = []))}>
            Undress
          </button>
        </div>
        <p className="hint">
          {garments.length ? "Garments fit this body and follow every slider. Lower layers go on first, whatever the order here." : "Naked. Apply an outfit or add garments one by one."}
        </p>
      </Section>

      {garments.map((g, i) => (
        <GarmentSection
          key={`${i}:${g.kind}:${g.asset ?? ""}`}
          garment={g}
          title={nameOf(g)}
          info={kinds.find((k) => k.kind === g.kind)}
          open={open === i}
          onChange={(f) => update((d) => f(d.clothing.garments[i]))}
          onRemove={() => {
            setOpen(null);
            update((d) => void d.clothing.garments.splice(i, 1));
          }}
          onDuplicate={() => add(structuredClone(g))}
        />
      ))}

      <Section title="My garments" defaultOpen={own.length > 0}>
        <p className="hint">
          Model clothes around this body (export it first), then import them as OBJ or GLB{canConvertFbx ? " or FBX" : " (FBX needs the desktop app and Blender)"}. They are fitted to the body on
          screen and then follow any other body.
        </p>
        <button
          className="small"
          onClick={() => {
            if (inTauri) pickGarment().then((s) => s && take(s)).catch(onError);
            else file.current?.click();
          }}
        >
          Import a garment…
        </button>
        <input
          ref={file}
          type="file"
          accept=".obj,.glb,.hyuugarment"
          hidden
          onChange={async (e) => {
            const f = e.target.files?.[0];
            e.target.value = "";
            if (f) take({ fileName: f.name, ext: f.name.split(".").pop()!.toLowerCase(), bytes: new Uint8Array(await f.arrayBuffer()) });
          }}
        />
        {!inTauri && own.length > 0 && <p className="hint">In the browser preview, imported garments last until the page is closed.</p>}
        {own.map((g) => (
          <div className="decal-item-head" key={g.id}>
            <span className="decal-name">{g.name}</span>
            <button className="small ghost" onClick={() => add(newGarment("asset", `user:${g.id}`))}>
              Wear
            </button>
            {inTauri && (
              <button className="small ghost" title="Save a copy as a .hyuugarment file to share" onClick={() => shareGarment(g).then((p) => p && onNote(`Saved to ${p}`)).catch(onError)}>
                Share…
              </button>
            )}
            <button className="small ghost" onClick={() => deleteGarment(g).catch(onError)}>
              Delete
            </button>
          </div>
        ))}
      </Section>

      {source && (
        <ImportModal
          source={source}
          onClose={() => setSource(null)}
          onImport={async (name, layer, footwear) => {
            try {
              const out = await importGarment(source, name, layer, footwear);
              if (out) {
                add(newGarment("asset", `user:${out.garment.id}`));
                onNote(`Imported "${out.garment.name}".`, ...out.notes);
              }
              setSource(null);
            } catch (e) {
              setSource(null);
              onError(e instanceof Error ? e.message : e);
            }
          }}
        />
      )}
    </div>
  );
}

function ImportModal({ source, onClose, onImport }: { source: GarmentSource; onClose: () => void; onImport: (name: string, layer: GarmentLayer, footwear: boolean) => Promise<void> }) {
  const [name, setName] = useState(source.fileName.replace(/\.[^.]+$/, ""));
  const [layer, setLayer] = useState<GarmentLayer>("base");
  const [footwear, setFootwear] = useState(false);
  const [busy, setBusy] = useState(false);
  return (
    <Modal title="Import a garment" onClose={onClose}>
      <label className="field">
        <span>Name</span>
        <input autoFocus value={name} maxLength={80} onChange={(e) => setName(e.target.value)} />
      </label>
      <label className="field">
        <span>Layer</span>
        <select value={layer} onChange={(e) => setLayer(e.target.value as GarmentLayer)}>
          {LAYERS.map(([id, label]) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </select>
      </label>
      <label className="inline">
        <input type="checkbox" checked={footwear} onChange={(e) => setFootwear(e.target.checked)} /> Shoes (soles stand on the ground)
      </label>
      <p className="hint">The garment is pinned to the body on screen, so it should have been made around this character, standing barefoot.</p>
      <div className="modal-actions">
        <button className="ghost" onClick={onClose}>
          Cancel
        </button>
        <button
          disabled={!name.trim() || busy}
          onClick={() => {
            setBusy(true);
            // Let the button repaint first: fitting a big mesh takes a moment.
            setTimeout(() => void onImport(name.trim(), layer, footwear), 30);
          }}
        >
          {busy ? "Fitting…" : "Import"}
        </button>
      </div>
    </Modal>
  );
}

interface GarmentSectionProps {
  garment: Garment;
  title: string;
  /** Missing for modelled garments. */
  info?: GarmentKindInfo;
  open: boolean;
  onChange: (f: (g: Garment) => void) => void;
  onRemove: () => void;
  onDuplicate: () => void;
}

function GarmentSection({ garment: g, title, info, open, onChange, onRemove, onDuplicate }: GarmentSectionProps) {
  const picture = useRef<HTMLInputElement>(null);
  const f = g.fabric;
  const designed = !!info;
  const color = f.color ?? info?.color ?? "#FFFFFF";
  const changed = Object.keys(g.design).length > 0;
  return (
    <Section title={title} defaultOpen={open}>
      {info?.settings.map((key) => {
        if (key === "hood" || key === "straps") {
          return (
            <label className="field-row" key={key}>
              <span>{key === "hood" ? "Hood up" : "Shoulder straps"}</span>
              <input type="checkbox" checked={g.design[key] ?? info.design[key]} onChange={(e) => onChange((x) => void (x.design[key] = e.target.checked))} />
            </label>
          );
        }
        const s = SETTINGS[key];
        return (
          <Slider
            key={key}
            label={s.label}
            value={g.design[key] ?? info.design[key]}
            min={s.min ?? 0}
            max={s.max ?? 1}
            step={s.step}
            limits={s.limits}
            ends={s.ends}
            format={s.format ?? pct}
            onChange={(v) => onChange((x) => void (x.design[key] = v))}
          />
        );
      })}

      <div className="field-row">
        <span>Fabric</span>
        <select value={f.material ?? ""} aria-label="Fabric" onChange={(e) => onChange((x) => void (x.fabric.material = (e.target.value || undefined) as FabricKind | undefined))}>
          <option value="">{designed ? `Usual (${FABRICS.find(([id]) => id === info.material)?.[1]})` : "As modelled"}</option>
          {FABRICS.map(([id, label]) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </select>
      </div>
      <div className="field-row">
        <span>{designed ? "Colour" : "Tint"}</span>
        <span>
          {f.color && (
            <button className="link" onClick={() => onChange((x) => void delete x.fabric.color)}>
              reset
            </button>
          )}{" "}
          <input type="color" aria-label={designed ? "Colour" : "Tint"} value={color} onChange={(e) => onChange((x) => void (x.fabric.color = e.target.value.toUpperCase()))} />
        </span>
      </div>
      {designed && (
        <>
          <div className="field-row">
            <span>Pattern</span>
            <select
              value={f.pattern}
              aria-label="Pattern"
              onChange={(e) => {
                const p = e.target.value as FabricPattern;
                if (p === "picture" && !f.picture) picture.current?.click();
                else onChange((x) => void (x.fabric.pattern = p));
              }}
            >
              {PATTERNS.map(([id, label]) => (
                <option key={id} value={id}>
                  {label}
                </option>
              ))}
            </select>
          </div>
          <input
            ref={picture}
            type="file"
            accept="image/png,image/jpeg,image/webp"
            hidden
            onChange={async (e) => {
              const file = e.target.files?.[0];
              e.target.value = "";
              if (!file) return;
              const uri = await pictureToDataUri(file);
              onChange((x) => {
                x.fabric.picture = uri;
                x.fabric.pattern = "picture";
              });
            }}
          />
          {f.pattern === "picture" && (
            <button className="small ghost" onClick={() => picture.current?.click()}>
              Change picture…
            </button>
          )}
          {f.pattern !== "solid" && (
            <>
              {f.pattern !== "picture" && (
                <div className="field-row">
                  <span>Pattern colour</span>
                  <input type="color" aria-label="Pattern colour" value={f.pattern_color} onChange={(e) => onChange((x) => void (x.fabric.pattern_color = e.target.value.toUpperCase()))} />
                </div>
              )}
              <Slider label="Pattern size" value={f.pattern_scale_cm} min={1} max={40} step={0.5} limits={[0.2, 1000]} format={cm} onChange={(v) => onChange((x) => void (x.fabric.pattern_scale_cm = v))} />
            </>
          )}
        </>
      )}

      <div className="field-row">
        <span>Layer</span>
        <select value={g.layer ?? ""} aria-label="Layer" onChange={(e) => onChange((x) => void (x.layer = (e.target.value || undefined) as GarmentLayer | undefined))}>
          <option value="">{info ? `Usual (${LAYERS.find(([id]) => id === info.layer)?.[1]})` : "Usual (Base)"}</option>
          {LAYERS.map(([id, label]) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </select>
      </div>
      <label className="field-row">
        <span>Hide skin underneath</span>
        <input type="checkbox" checked={g.hide_body} onChange={(e) => onChange((x) => void (x.hide_body = e.target.checked))} />
      </label>
      <div className="garment-actions">
        <button className="small ghost" onClick={onRemove}>
          Remove
        </button>
        <button className="small ghost" onClick={onDuplicate}>
          Duplicate
        </button>
        {changed && (
          <button className="small ghost" onClick={() => onChange((x) => void (x.design = {}))}>
            Reset shape
          </button>
        )}
      </div>
    </Section>
  );
}
