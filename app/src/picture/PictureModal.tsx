import { useCallback, useEffect, useRef, useState } from "react";
import { parseHeight, type HeightUnit } from "../core";
import { inTauri } from "../library";
import type { CharacterSpec } from "../types";
import { PictureStage, type Tool } from "./PictureStage";
import {
  byHand,
  importPictures,
  listPoseModels,
  openPicture,
  readPicture,
  stopImport,
  type Found,
  type Group,
  type Imported,
  type PoseInfo,
  type View,
} from "./pictures";
import { Readers } from "./Readers";

const GROUPS: [Group, string][] = [
  ["style", "Art style"],
  ["body", "Body"],
  ["face", "Face"],
  ["skin", "Skin and eyes"],
  ["hair", "Hair and beard"],
  ["clothes", "Clothes"],
  ["fantasy", "Fantasy parts"],
];
const MOST_VIEWS = 8;

interface Props {
  spec: CharacterSpec;
  heightUnit: HeightUnit;
  /** Pictures dropped or pasted onto the program. */
  files: File[];
  onUse: (spec: CharacterSpec, notes: string[]) => void;
  onClose: () => void;
}

export function PictureModal({ spec, heightUnit, files, onUse, onClose }: Props) {
  const [views, setViews] = useState<View[]>([]);
  const [current, setCurrent] = useState(0);
  const [tool, setTool] = useState<Tool>("points");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [progress, setProgress] = useState(0);
  const [take, setTake] = useState<Group[]>(GROUPS.map((g) => g[0]));
  const [locked, setLocked] = useState<string[]>([]);
  const [refine, setRefine] = useState(true);
  const [procedural, setProcedural] = useState(false);
  const [height, setHeight] = useState<"typical" | "keep" | "reference">("typical");
  const [reference, setReference] = useState<{ view: number; ends: [number, number][] } | null>(null);
  const [known, setKnown] = useState("");
  const [result, setResult] = useState<Imported | null>(null);
  const [split, setSplit] = useState(50);
  const [mode, setMode] = useState<"side" | "overlay">("side");
  const [models, setModels] = useState<PoseInfo[]>([]);
  const [poseModel, setPoseModel] = useState<string | null>(() => localStorage.getItem("poseModel"));
  const [readers, setReaders] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  // Results of a picture that was removed meanwhile are dropped.
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => void (open.current = false);
  }, []);

  const refreshModels = useCallback(() => {
    if (inTauri) listPoseModels().then(setModels).catch(() => setModels([]));
  }, []);
  useEffect(refreshModels, [refreshModels]);
  useEffect(() => (poseModel ? localStorage.setItem("poseModel", poseModel) : localStorage.removeItem("poseModel")), [poseModel]);
  const model = models.some((m) => m.id === poseModel) ? poseModel : null;

  const change = useCallback((v: View) => setViews((all) => all.map((x) => (x.id === v.id ? v : x))), []);

  const read = useCallback(
    async (v: View) => {
      try {
        const r = await readPicture(v, model);
        change({ ...v, ...r, outlineEdited: false, error: null });
      } catch (e) {
        change({ ...v, error: String(e) });
      }
    },
    [change, model],
  );

  const add = useCallback(
    async (list: File[]) => {
      if (!inTauri || !list.length) return;
      setError(null);
      setResult(null);
      setBusy("Reading the picture…");
      try {
        for (const f of list) {
          const found = await openPicture(f, f.name || "Pasted picture");
          if (!open.current) return;
          setViews((all) => {
            setCurrent(Math.min(all.length, MOST_VIEWS - 1));
            return [...all, ...found].slice(0, MOST_VIEWS);
          });
          for (const v of found) await read(v);
        }
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      } finally {
        setBusy(null);
      }
    },
    [read],
  );

  // Pictures handed over by the program window, and ones pasted or dropped here.
  const taken = useRef<File[]>([]);
  useEffect(() => {
    if (taken.current === files) return;
    taken.current = files;
    add(files);
  }, [files, add]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !busy && !readers && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [busy, readers, onClose]);

  const view = views[Math.min(current, views.length - 1)];
  const index = view ? views.indexOf(view) : 0;
  const ready = views.filter((v) => v.reading);
  const cm = known.trim() ? parseHeight(known, heightUnit) : null;
  const measured = height === "reference" && reference && views[reference.view]?.reading && cm && "cm" in cm;

  const make = async () => {
    setError(null);
    setBusy("Making the character…");
    setProgress(0);
    try {
      const out = await importPictures(
        spec,
        ready,
        {
          take,
          locked,
          refine,
          procedural,
          height:
            height === "reference"
              ? { from: "reference", view: ready.indexOf(views[reference!.view]), a: reference!.ends[0], b: reference!.ends[1], cm: (cm as { cm: number }).cm }
              : { from: height },
        },
        setProgress,
      );
      setResult(out);
    } catch (e) {
      if (String(e) !== "stopped") setError(String(e));
    } finally {
      setBusy(null);
    }
  };

  const remove = (i: number) => {
    setViews((all) => all.filter((_, j) => j !== i));
    setCurrent((c) => Math.max(0, c > i ? c - 1 : c));
    setReference((r) => (!r || r.view === i ? null : { ...r, view: r.view > i ? r.view - 1 : r.view }));
    setResult(null);
  };

  const toggle = (key: string) => setLocked((l) => (l.includes(key) ? l.filter((k) => k !== key) : [...l, key]));
  const shown = view && result ? ready.indexOf(view) : -1;
  const overlay = shown >= 0 ? result!.overlays[shown] : undefined;

  return (
    <div className="modal-backdrop">
      <div
        className="modal picture-modal"
        role="dialog"
        aria-modal="true"
        aria-label="Character from a picture"
        onDragOver={(e) => e.preventDefault()}
        onDrop={(e) => {
          e.preventDefault();
          e.stopPropagation();
          if (!busy) add([...e.dataTransfer.files]);
        }}
      >
        <h2>Character from a picture</h2>
        {!inTauri && <p className="field-error">This needs the desktop app; the browser preview can't read pictures.</p>}
        <div className="picture-body">
          <section className="picture-left">
            <div className="picture-tabs">
              {views.map((v, i) => (
                <span key={v.id} className={i === index ? "on" : ""}>
                  <button className="small ghost" onClick={() => setCurrent(i)} title={v.name}>
                    <img src={v.png} alt="" />
                    {i + 1}
                  </button>
                  <button className="small ghost" aria-label={`Remove picture ${i + 1}`} disabled={!!busy} onClick={() => remove(i)}>
                    ×
                  </button>
                </span>
              ))}
              <button className="small" disabled={!inTauri || !!busy || views.length >= MOST_VIEWS} onClick={() => picker.current?.click()}>
                {views.length ? "Add another view…" : "Choose a picture…"}
              </button>
              <input
                ref={picker}
                type="file"
                accept="image/*"
                multiple
                hidden
                onChange={(e) => {
                  add([...(e.target.files ?? [])]);
                  e.target.value = "";
                }}
              />
            </div>

            {view && !result && (
              <div className="segmented" role="group" aria-label="What to correct">
                {(
                  [
                    ["points", "Key points"],
                    ["outline", "Outline"],
                    ["reference", "Known length"],
                  ] as const
                ).map(([id, label]) => (
                  <button
                    key={id}
                    className={tool === id ? "on" : ""}
                    onClick={() => {
                      setTool(id);
                      if (id === "reference") setHeight("reference");
                    }}
                  >
                    {label}
                  </button>
                ))}
              </div>
            )}

            <div className={`picture-stage ${result ? mode : ""}`}>
              {!view && (
                <div className="picture-empty">
                  <p>Drop a picture of one figure here, paste it with Ctrl+V, or choose a file.</p>
                  <p className="hint">Whole figures from the front work best. Sheets with a front, side and back view are split up by themselves. Pictures stay on this computer.</p>
                </div>
              )}
              {view && !result && (
                <PictureStage
                  view={view}
                  tool={tool}
                  onChange={change}
                  reference={reference?.view === index ? reference.ends : []}
                  onReference={(ends) => setReference({ view: index, ends })}
                />
              )}
              {view && result && mode === "side" && (
                <>
                  <img src={view.png} alt="Your picture" />
                  <div className="model-shot" style={{ aspectRatio: `${view.width} / ${view.height}` }}>
                    {overlay ? <img src={overlay} alt="The character in the same pose" /> : <p className="hint">This view wasn't used.</p>}
                  </div>
                </>
              )}
              {view && result && mode === "overlay" && (
                <div className="overlay-shot" style={{ aspectRatio: `${view.width} / ${view.height}` }}>
                  <img src={view.png} alt="Your picture" />
                  {overlay && <img src={overlay} alt="The character on top" style={{ clipPath: `inset(0 0 0 ${split}%)` }} />}
                  <span className="divider" style={{ left: `${split}%` }} />
                </div>
              )}
            </div>

            {view && !result && (
              <p className="hint">
                {view.error
                  ? null
                  : tool === "points"
                    ? "Blue is the figure's left side, orange its right. Drag points that are off; double-click one that isn't in the picture."
                    : tool === "outline"
                      ? "Drag the corners onto the figure's edge. Drag a small dot to add a corner; double-click a corner to remove it."
                      : "Draw a line along something whose length you know, such as the figure itself, a door or a sword."}
              </p>
            )}
            {view?.error && !result && <p className="field-error">{view.error}. You can place the points and the outline by hand instead.</p>}
            {result && (
              <div className="compare-row">
                <div className="segmented" role="group" aria-label="Comparison">
                  <button className={mode === "side" ? "on" : ""} onClick={() => setMode("side")}>
                    Side by side
                  </button>
                  <button className={mode === "overlay" ? "on" : ""} onClick={() => setMode("overlay")}>
                    On top
                  </button>
                </div>
                {mode === "overlay" && <input type="range" aria-label="How much of the picture shows" min={0} max={100} value={split} onChange={(e) => setSplit(Number(e.target.value))} />}
                {shown >= 0 && <span className="hint">Outlines overlap {Math.round(result.overlaps[shown] * 100)}%</span>}
              </div>
            )}
          </section>

          <section className="picture-right">
            {!result && (
              <>
                <fieldset className="take">
                  <legend>Take from the picture</legend>
                  {GROUPS.map(([id, label]) => (
                    <label className="check" key={id}>
                      <input type="checkbox" checked={take.includes(id)} onChange={(e) => setTake((t) => (e.target.checked ? [...t, id] : t.filter((x) => x !== id)))} />
                      {label}
                    </label>
                  ))}
                </fieldset>
                <label className="field">
                  <span>Height</span>
                  <select value={height} onChange={(e) => (setHeight(e.target.value as typeof height), e.target.value === "reference" && setTool("reference"))}>
                    <option value="typical">Usual for the age and sex</option>
                    <option value="keep">Keep the current height</option>
                    <option value="reference">Measure from a known length</option>
                  </select>
                </label>
                {height === "reference" && (
                  <label className="field">
                    <span>Length of the line you drew</span>
                    <input value={known} placeholder={heightUnit === "cm" ? "200 cm" : `6'8"`} onChange={(e) => setKnown(e.target.value)} />
                    {cm && "error" in cm && <span className="field-error">{cm.error}</span>}
                    {!reference && <span className="hint">Draw the line on the picture first.</span>}
                  </label>
                )}
                <label className="check">
                  <input type="checkbox" checked={refine} disabled={!take.includes("body")} onChange={(e) => setRefine(e.target.checked)} />
                  Line the body up with the outline
                </label>
                <label className="check" title="Reaches shapes the normal sliders can't, such as very large heads or short limbs. Switches the character to the procedural generator.">
                  <input type="checkbox" checked={procedural} disabled={!refine || !take.includes("body")} onChange={(e) => setProcedural(e.target.checked)} />
                  Very stylised proportions (procedural)
                </label>
                <label className="field">
                  <span>Key points from</span>
                  <div className="folder-row">
                    <select value={model ?? ""} onChange={(e) => setPoseModel(e.target.value || null)}>
                      <option value="">Built-in reader</option>
                      {models.map((m) => (
                        <option key={m.id} value={m.id}>
                          {m.name}
                        </option>
                      ))}
                    </select>
                    <button className="small ghost" disabled={!inTauri} onClick={() => setReaders(true)}>
                      Readers…
                    </button>
                  </div>
                </label>
                {view && (
                  <div className="chips">
                    <button disabled={!!busy} onClick={() => (setBusy("Reading the picture…"), read(view).finally(() => setBusy(null)))}>
                      Read this picture again
                    </button>
                    <button
                      disabled={!!busy}
                      onClick={() =>
                        byHand(view)
                          .then((r) => change({ ...view, ...r, outlineEdited: false, error: null }))
                          .catch((e) => setError(String(e)))
                      }
                    >
                      Place everything by hand
                    </button>
                  </div>
                )}
                {locked.length > 0 && (
                  <p className="hint">
                    {locked.length} locked {locked.length === 1 ? "value stays" : "values stay"} as on the current character.{" "}
                    <button className="small ghost" onClick={() => setLocked([])}>
                      Unlock all
                    </button>
                  </p>
                )}
              </>
            )}
            {result && <FoundList found={result.found} locked={locked} toggle={toggle} />}
            {result?.notes.map((n) => (
              <p className="hint" key={n}>
                {n}
              </p>
            ))}
          </section>
        </div>

        {error && <p className="field-error">{error}</p>}
        <div className="modal-actions">
          {busy && (
            <span className="busy">
              {busy} {busy.startsWith("Making") && <progress value={progress} max={1} />}
            </span>
          )}
          {busy?.startsWith("Making") ? (
            <button className="ghost" onClick={() => stopImport()}>
              Stop
            </button>
          ) : (
            <button className="ghost" onClick={onClose}>
              Cancel
            </button>
          )}
          {result ? (
            <>
              <button className="ghost" disabled={!!busy} onClick={() => setResult(null)}>
                Correct the picture
              </button>
              {locked.length > 0 && (
                <button className="ghost" disabled={!!busy} onClick={make}>
                  Make again
                </button>
              )}
              <button disabled={!!busy} onClick={() => onUse(result.spec, ["Character made from the picture.", ...result.notes])}>
                Use this character
              </button>
            </>
          ) : (
            <button disabled={!!busy || !ready.length || (height === "reference" && !measured)} onClick={make}>
              Make the character
            </button>
          )}
        </div>
      </div>
      {readers && <Readers models={models} onChange={refreshModels} onClose={() => setReaders(false)} />}
    </div>
  );
}

function FoundList({ found, locked, toggle }: { found: Found[]; locked: string[]; toggle: (key: string) => void }) {
  const [all, setAll] = useState(false);
  const low = found.filter((f) => f.low && f.used).length;
  return (
    <div className="found">
      <p className="hint">
        What was read, and how sure it is. Lock a value to keep the current character's own, then make the character again.
        {low > 0 && ` ${low} are marked as uncertain.`}
      </p>
      {GROUPS.map(([id, label]) => {
        const list = found.filter((f) => f.group === id);
        // The long lists start with what matters.
        const some = all ? list : list.filter((f) => f.used || locked.includes(f.key)).slice(0, 9);
        if (!list.length) return null;
        return (
          <div key={id}>
            <h3>{label}</h3>
            {some.map((f) => (
              <label key={f.key} className={`found-row ${f.low ? "low" : ""} ${f.used ? "" : "unused"}`}>
                <input type="checkbox" checked={locked.includes(f.key)} onChange={() => toggle(f.key)} aria-label={`Lock ${f.label}`} title="Lock" />
                <span>{f.label}</span>
                <span className="found-value">
                  {/^#[0-9a-f]{6}$/i.test(f.value) && <i style={{ background: f.value }} />}
                  {f.value}
                </span>
                <meter min={0} max={1} value={f.confidence} title={`${Math.round(f.confidence * 100)}% sure`} />
              </label>
            ))}
          </div>
        );
      })}
      <button className="small ghost" onClick={() => setAll((a) => !a)}>
        {all ? "Show less" : `Show all ${found.length}`}
      </button>
    </div>
  );
}
