import { useEffect, useState, type ReactNode } from "react";
import { formatHeight, MAX_HEIGHT_CM, MIN_HEIGHT_CM, parseHeight, type HeightUnit } from "../core";

export function Section({ title, children, defaultOpen = true }: { title: string; children: ReactNode; defaultOpen?: boolean }) {
  return (
    <details className="section" open={defaultOpen}>
      <summary>{title}</summary>
      <div className="section-body">{children}</div>
    </details>
  );
}

interface SliderProps {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  onChange: (v: number) => void;
  /** Labels for the two ends, e.g. ["Female", "Male"]. */
  ends?: [string, string];
  format?: (v: number) => string;
}

export function Slider({ label, value, min, max, step = 0.01, onChange, ends, format }: SliderProps) {
  return (
    <label className="slider">
      <span className="slider-head">
        <span>{label}</span>
        <span className="slider-value">{format ? format(value) : value.toFixed(2)}</span>
      </span>
      <input type="range" min={min} max={max} step={step} value={value} onChange={(e) => onChange(Number(e.target.value))} />
      {ends && (
        <span className="slider-ends">
          <span>{ends[0]}</span>
          <span>{ends[1]}</span>
        </span>
      )}
    </label>
  );
}

/** Exact height: type it in cm or feet + inches, or drag the slider. */
export function HeightInput({
  cm,
  unit,
  onChange,
  onUnitChange,
}: {
  cm: number;
  unit: HeightUnit;
  onChange: (cm: number) => void;
  onUnitChange: (u: HeightUnit) => void;
}) {
  const [text, setText] = useState(() => formatHeight(cm, unit));
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);

  useEffect(() => {
    if (!editing) setText(formatHeight(cm, unit));
  }, [cm, unit, editing]);

  const commit = () => {
    setEditing(false);
    const r = parseHeight(text, unit);
    if ("error" in r) {
      setError(r.error);
      return;
    }
    setError(null);
    onChange(Math.round(r.cm * 100) / 100);
    setText(formatHeight(r.cm, unit));
  };

  return (
    <div className="height-input">
      <div className="slider-head">
        <span>Exact height</span>
        <span className="unit-toggle" role="group" aria-label="Height unit">
          <button className={unit === "cm" ? "on" : ""} onClick={() => onUnitChange("cm")}>
            cm
          </button>
          <button className={unit === "ft_in" ? "on" : ""} onClick={() => onUnitChange("ft_in")}>
            ft + in
          </button>
        </span>
      </div>
      <input
        type="text"
        className={error ? "invalid" : ""}
        value={text}
        placeholder={unit === "cm" ? "175 cm" : "5 ft 9 in"}
        onFocus={() => setEditing(true)}
        onChange={(e) => setText(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") (e.target as HTMLInputElement).blur();
          if (e.key === "Escape") {
            setText(formatHeight(cm, unit));
            setError(null);
            setEditing(false);
          }
        }}
        aria-invalid={!!error}
      />
      <input
        type="range"
        min={MIN_HEIGHT_CM()}
        max={MAX_HEIGHT_CM()}
        step={0.5}
        value={cm}
        onChange={(e) => {
          setError(null);
          onChange(Number(e.target.value));
        }}
      />
      {error ? (
        <div className="field-error">{error}</div>
      ) : (
        <div className="field-hint">Sole to top of head; hair and horns not counted. Also accepts 5'9", 1.75 m, 69 in.</div>
      )}
    </div>
  );
}
