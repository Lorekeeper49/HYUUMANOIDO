import { useRef } from "react";
import { builtinDecals, decalThumbnail } from "../core";
import { useEditor, type DecalList } from "../editor";
import type { Decal } from "../types";
import { Section, Slider } from "./controls";

const LISTS: { list: DecalList; title: string; kind: "scar" | "birthmark" | "tattoo"; size: number }[] = [
  { list: "scars", title: "Scars", kind: "scar", size: 0.08 },
  { list: "birthmarks", title: "Birthmarks", kind: "birthmark", size: 0.06 },
  { list: "tattoos", title: "Tattoos", kind: "tattoo", size: 0.1 },
];

const MAX_SIDE = 1024;

/** Reads a picture, shrinks it to at most 1024 px and returns it as a PNG data URI. */
export async function pictureToDataUri(file: File): Promise<string> {
  const bmp = await createImageBitmap(file);
  const k = Math.min(1, MAX_SIDE / Math.max(bmp.width, bmp.height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(bmp.width * k));
  canvas.height = Math.max(1, Math.round(bmp.height * k));
  canvas.getContext("2d")!.drawImage(bmp, 0, 0, canvas.width, canvas.height);
  bmp.close();
  return canvas.toDataURL("image/png");
}

function picture(image: string): string | null {
  if (image.startsWith("data:image/png;base64,")) return image;
  if (image.startsWith("builtin:")) return decalThumbnail(image);
  return null;
}

function label(image: string): string {
  if (image.startsWith("builtin:")) return builtinDecals().find((b) => b.id === image)?.name ?? image;
  if (image.startsWith("data:")) return "Your picture";
  return image;
}

export function DecalsSection() {
  const { spec, update, placing, startPlacing } = useEditor();
  const builtins = builtinDecals();
  const file = useRef<HTMLInputElement>(null);
  const fileFor = useRef<DecalList>("tattoos");
  const details = spec.surface.details;
  const total = details.scars.length + details.birthmarks.length + details.tattoos.length;

  const add = (list: DecalList, image: string, size: number) =>
    startPlacing({ list, index: null, decal: { image, uv_center: [0.5, 0.5], scale: size, rotation_deg: 0, opacity: 1 } });

  const edit = (list: DecalList, i: number, change: (d: Decal) => void) => update((x) => change(x.surface.details[list][i]));

  return (
    <Section title={`Scars, birthmarks & tattoos${total ? ` (${total})` : ""}`} defaultOpen={false}>
      <p className="hint">Pick one, then click on the body to place it. Drag to turn the view first if you need to.</p>
      <input
        ref={file}
        type="file"
        accept="image/png,image/jpeg,image/webp"
        hidden
        onChange={async (e) => {
          const f = e.target.files?.[0];
          e.target.value = "";
          if (!f) return;
          const entry = LISTS.find((l) => l.list === fileFor.current)!;
          add(entry.list, await pictureToDataUri(f), entry.size);
        }}
      />
      {LISTS.map(({ list, title, kind, size }) => (
        <div className="decal-group" key={list}>
          <div className="decal-group-head">{title}</div>
          <div className="decal-picker" role="group" aria-label={`Add a ${kind}`}>
            {builtins
              .filter((b) => b.kind === kind)
              .map((b) => (
                <button
                  key={b.id}
                  className={`decal-thumb ${placing?.index === null && placing.list === list && placing.decal.image === b.id ? "on" : ""}`}
                  title={`Add: ${b.name}`}
                  aria-label={`Add ${b.name}`}
                  onClick={() => add(list, b.id, size)}
                >
                  <img src={decalThumbnail(b.id)} alt="" />
                </button>
              ))}
            <button
              className="decal-thumb upload"
              title="Use your own picture (PNG with transparency, or on white)"
              onClick={() => {
                fileFor.current = list;
                file.current?.click();
              }}
            >
              +
            </button>
          </div>
          {details[list].map((d, i) => {
            const pic = picture(d.image);
            const moving = placing?.list === list && placing.index === i;
            return (
              <div className="decal-item" key={i}>
                <div className="decal-item-head">
                  {pic && <img src={pic} alt="" className="decal-mini" />}
                  <span className="decal-name">{label(d.image)}</span>
                  <button className={`small ghost ${moving ? "on" : ""}`} onClick={() => startPlacing(moving ? null : { list, index: i, decal: d })}>
                    {moving ? "Click body…" : "Move"}
                  </button>
                  <button className="small ghost" aria-label={`Remove ${label(d.image)}`} onClick={() => update((x) => void x.surface.details[list].splice(i, 1))}>
                    Remove
                  </button>
                </div>
                <Slider label="Size" value={d.scale * 100} min={1} max={60} step={0.5} limits={[0.01, 10000]} format={(v) => `${v.toFixed(1)} cm`} onChange={(v) => edit(list, i, (x) => void (x.scale = v / 100))} />
                <Slider label="Rotation" value={d.rotation_deg} min={-180} max={180} step={1} limits={[-100000, 100000]} format={(v) => `${Math.round(v)}°`} onChange={(v) => edit(list, i, (x) => void (x.rotation_deg = v))} />
                <Slider
                  label={kind === "tattoo" ? "Ink strength" : "Strength"}
                  value={d.opacity}
                  min={0.05}
                  max={1}
                  format={(v) => `${Math.round(v * 100)}%`}
                  onChange={(v) => edit(list, i, (x) => void (x.opacity = v))}
                />
              </div>
            );
          })}
        </div>
      ))}
    </Section>
  );
}
