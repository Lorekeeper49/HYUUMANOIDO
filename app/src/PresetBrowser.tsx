import { useEffect, useMemo, useRef, useState } from "react";
import { ADULT_AGE_YEARS } from "./core";
import { useEditor, type Side } from "./editor";
import { presetThumbnail } from "./library";
import { CATEGORIES, categoryLabel } from "./presetCategories";
import type { CharacterSpec, LibraryEntry, PresetCategory } from "./types";

const FACETS = 16;
const SIDED: PresetCategory[] = ["arm", "hand", "leg", "foot"];

function sourceLabel(e: LibraryEntry): string {
  return e.source.kind === "builtin" ? "Built-in" : e.source.kind === "user" ? "My presets" : e.source.name;
}

/** The picture of a preset, loaded when it scrolls into view; its name's first letter when it has none. */
function Thumbnail({ entry }: { entry: LibraryEntry }) {
  const box = useRef<HTMLSpanElement>(null);
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setSrc(null);
    const seen = new IntersectionObserver(
      ([v]) => {
        if (!v.isIntersecting) return;
        seen.disconnect();
        presetThumbnail(entry).then((s) => live && setSrc(s), () => {});
      },
      { rootMargin: "200px" },
    );
    if (box.current) seen.observe(box.current);
    return () => {
      live = false;
      seen.disconnect();
    };
  }, [entry]);
  return (
    <span className="thumb" ref={box}>
      {src ? <img src={src} alt="" draggable={false} onError={() => setSrc(null)} /> : <span className="letter">{entry.preset.name.slice(0, 1)}</span>}
    </span>
  );
}

/** The drawer beside the sidebar: every preset of a category (or all of them) with pictures, search and tags. */
export function PresetBrowser({ category, side }: { category: PresetCategory | null; side: Side }) {
  const { spec, library, applyPreset, browse, restore } = useEditor();
  const [search, setSearch] = useState("");
  const [tags, setTags] = useState<string[]>([]);
  const [source, setSource] = useState("");
  const [applied, setApplied] = useState<string | null>(null);
  // The character as it was before the first click, to go back to.
  const [before, setBefore] = useState<CharacterSpec | null>(null);
  const list = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setTags([]);
    setApplied(null);
    setBefore(null);
    list.current?.scrollTo(0, 0);
  }, [category, side]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && browse(null);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [browse]);

  const adult = spec.global.age_years >= ADULT_AGE_YEARS;
  const inCategory = useMemo(
    () => library.filter((e) => (category ? e.preset.category === category : true) && (adult || e.preset.category !== "privates")),
    [library, category, adult],
  );
  const sources = useMemo(() => [...new Set(inCategory.map(sourceLabel))], [inCategory]);
  const found = useMemo(() => {
    const words = search.toLowerCase().split(/\s+/).filter(Boolean);
    return inCategory.filter((e) => {
      const p = e.preset;
      if (sources.includes(source) && sourceLabel(e) !== source) return false;
      if (!tags.every((t) => p.tags?.includes(t))) return false;
      const text = [p.name, p.description, categoryLabel(p.category), p.author, ...(p.tags ?? [])].join(" ").toLowerCase();
      return words.every((w) => text.includes(w));
    });
  }, [inCategory, sources, source, tags, search]);
  // The most common tags of what is shown; the chosen ones stay.
  const facets = useMemo(() => {
    const n = new Map<string, number>();
    for (const e of found) for (const t of e.preset.tags ?? []) n.set(t, (n.get(t) ?? 0) + 1);
    const useful = [...n].filter(([t, k]) => !tags.includes(t) && k < found.length).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
    return [...tags, ...useful.slice(0, FACETS - tags.length).map(([t]) => t)];
  }, [found, tags]);

  const apply = (e: LibraryEntry) => {
    setBefore((b) => b ?? spec);
    if (applyPreset(e, side)) setApplied(e.preset.id);
  };

  return (
    <section className="browser" aria-label="Preset browser">
      <div className="browser-head">
        <select value={category ?? ""} aria-label="Category" onChange={(e) => browse({ category: (e.target.value || null) as PresetCategory | null, side: "both" })}>
          <option value="">All presets</option>
          {CATEGORIES.filter((c) => adult || c !== "privates").map((c) => (
            <option key={c} value={c}>
              {categoryLabel(c)}
            </option>
          ))}
        </select>
        <button className="small ghost" onClick={() => browse(null)} aria-label="Close the preset browser" title="Close (Esc)">
          ✕
        </button>
      </div>
      <input className="search" type="search" placeholder="Search by name, look or tag" value={search} onChange={(e) => setSearch(e.target.value)} />
      {sources.length > 1 && (
        <select value={sources.includes(source) ? source : ""} aria-label="Source" onChange={(e) => setSource(e.target.value)}>
          <option value="">From everywhere</option>
          {sources.map((s) => (
            <option key={s}>{s}</option>
          ))}
        </select>
      )}
      {facets.length > 0 && (
        <div className="chips" role="group" aria-label="Tags">
          {facets.map((t) => (
            <button key={t} className={tags.includes(t) ? "on" : ""} aria-pressed={tags.includes(t)} onClick={() => setTags(tags.includes(t) ? tags.filter((x) => x !== t) : [...tags, t])}>
              {t.replace(/_/g, " ")}
            </button>
          ))}
        </div>
      )}
      <div className="browser-status">
        <span className="muted">
          {found.length} of {inCategory.length}
          {category && SIDED.includes(category) && side !== "both" ? ` · ${side} side only` : ""}
        </span>
        <span className="spacer" />
        <button
          className="small ghost"
          disabled={!before}
          title="Go back to the character as it was before you clicked any preset here"
          onClick={() => {
            if (before) restore(before);
            setBefore(null);
            setApplied(null);
          }}
        >
          Put back
        </button>
      </div>
      <div className="preset-grid" ref={list}>
        {found.map((e) => (
          <button
            key={`${sourceLabel(e)}/${e.preset.id}`}
            className={`tile ${applied === e.preset.id ? "on" : ""}`}
            aria-pressed={applied === e.preset.id}
            title={[e.preset.description, e.source.kind === "pack" ? `From ${e.source.name}` : null].filter(Boolean).join("\n")}
            onClick={() => apply(e)}
          >
            <Thumbnail entry={e} />
            <span className="tile-name">{e.preset.name}</span>
            {!category && <span className="muted">{categoryLabel(e.preset.category)}</span>}
          </button>
        ))}
        {found.length === 0 && <p className="hint">Nothing matches. Try fewer words or tags.</p>}
      </div>
    </section>
  );
}
