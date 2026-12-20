import { useState, type ReactNode } from "react";
import { formatHeight, parseHeight, SLIDER_MAX_HEIGHT_CM, SLIDER_MIN_HEIGHT_CM, VALUE_LIMIT, type HeightUnit } from "../core";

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
  /** The slider's ends. Typed values may go past them (see `limits`). */
  min: number;
  max: number;
  step?: number;
  onChange: (v: number) => void;
  /** Labels for the two ends, e.g. ["Female", "Male"]. */
  ends?: [string, string];
  format?: (v: number) => string;
  /** What a typed value may reach, in value units. Default: ±VALUE_LIMIT, for 0..1 and -1..1 sliders. */
  limits?: [number, number];
  /** Text shown in place of `format(value)`, for a readout that isn't a function of the value alone. */
  display?: string;
  /** Turns typed text into a value (null = not understood). Default: a number in the units shown. */
  parse?: (text: string) => number | null;
  /** Shown after the label, for example a unit switch. */
  labelExtra?: ReactNode;
}

/** The number in a displayed value ("35%", "+12", "8.0 cm", "-90°"). */
function shownNumber(text: string): number | null {
  const m = text.replace(",", ".").match(/[-+]?\d*\.?\d+/);
  return m ? Number(m[0]) : null;
}

/** A text box that shows `shown` and hands typed text to `commit` on Enter or blur; Escape cancels. */
function ValueInput({
  label,
  shown,
  commit,
  invalid,
  beyond,
}: {
  label: string;
  shown: string;
  commit: (text: string) => void;
  invalid?: boolean;
  beyond?: boolean;
}) {
  const [text, setText] = useState<string | null>(null);
  const cls = "slider-value" + (invalid ? " invalid" : "") + (beyond ? " beyond" : "");
  return (
    <input
      className={cls}
      aria-label={`${label} (type a value)`}
      aria-invalid={invalid}
      title={beyond ? "Past the slider's range (typed in)" : "Type a value"}
      value={text ?? shown}
      size={Math.max(4, (text ?? shown).length + 1)}
      onFocus={(e) => {
        setText(shown);
        requestAnimationFrame(() => e.target.select());
      }}
      onChange={(e) => setText(e.target.value)}
      onBlur={() => {
        if (text === null) return;
        setText(null);
        if (text.trim() !== shown) commit(text);
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          setText(null);
          requestAnimationFrame(() => (e.target as HTMLInputElement).blur());
        }
      }}
    />
  );
}

export function Slider({ label, value, min, max, step = 0.01, onChange, ends, format, limits, display, parse, labelExtra }: SliderProps) {
  const show = (v: number) => (format ? format(v) : v.toFixed(2));
  const [lo, hi] = limits ?? [-VALUE_LIMIT(), VALUE_LIMIT()];

  // Typed numbers are in the units shown (35 means 35% on a percent slider):
  // the display is linear in the value, so map it back through the two ends.
  const fromShown = (text: string): number | null => {
    const n = shownNumber(text);
    const a = shownNumber(show(min));
    const b = shownNumber(show(max));
    if (n === null || a === null || b === null || a === b) return null;
    return min + ((n - a) / (b - a)) * (max - min);
  };

  const commit = (text: string) => {
    let v = (parse ?? fromShown)(text);
    if (v === null || !Number.isFinite(v)) return;
    if (step >= 1) v = Math.round(v);
    v = Math.min(hi, Math.max(lo, v));
    if (v !== value) onChange(v);
  };

  return (
    <div className="slider">
      <span className="slider-head">
        {labelExtra ? (
          <span className="height-label">
            {label}
            {labelExtra}
          </span>
        ) : (
          <span>{label}</span>
        )}
        <ValueInput label={label} shown={display ?? show(value)} commit={commit} beyond={value < min || value > max} />
      </span>
      <input type="range" aria-label={label} min={min} max={max} step={step} value={value} onChange={(e) => onChange(Number(e.target.value))} />
      {ends && (
        <span className="slider-ends">
          <span>{ends[0]}</span>
          <span>{ends[1]}</span>
        </span>
      )}
    </div>
  );
}

/** Height in cm or feet + inches: type it (any unit) or drag the slider. */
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
  const [error, setError] = useState<string | null>(null);
  const smin = SLIDER_MIN_HEIGHT_CM();
  const smax = SLIDER_MAX_HEIGHT_CM();

  const commit = (text: string) => {
    const r = parseHeight(text, unit);
    if ("error" in r) {
      setError(r.error);
      return;
    }
    setError(null);
    onChange(Math.round(r.cm * 100) / 100);
  };

  return (
    <div className="height-input">
      <span className="slider-head">
        <span className="height-label">
          Height
          <span className="unit-toggle" role="group" aria-label="Height unit">
            <button className={unit === "cm" ? "on" : ""} onClick={() => onUnitChange("cm")}>
              cm
            </button>
            <button className={unit === "ft_in" ? "on" : ""} onClick={() => onUnitChange("ft_in")}>
              ft
            </button>
          </span>
        </span>
        <span title={'Sole to top of head; hair and horns not counted. Accepts 175, 5\'9", 1.75 m, 69 in.'}>
          <ValueInput label="Height" shown={formatHeight(cm, unit)} commit={commit} invalid={!!error} beyond={cm < smin || cm > smax} />
        </span>
      </span>
      <input
        type="range"
        aria-label="Height"
        min={smin}
        max={smax}
        step={0.5}
        value={cm}
        onChange={(e) => {
          setError(null);
          onChange(Number(e.target.value));
        }}
      />
      {error && <div className="field-error">{error}</div>}
    </div>
  );
}
