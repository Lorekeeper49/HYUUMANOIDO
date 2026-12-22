import { useRef, useState, type PointerEvent } from "react";
import { LINES, POINTS, pointLabel, type View } from "./pictures";

export type Tool = "points" | "outline" | "reference";

interface Props {
  view: View;
  tool: Tool;
  onChange: (v: View) => void;
  reference: [number, number][];
  onReference: (p: [number, number][]) => void;
}

/** The picture with the key points, the outline and the reference on top, all draggable. */
export function PictureStage({ view, tool, onChange, reference, onReference }: Props) {
  const svg = useRef<SVGSVGElement>(null);
  const [drag, setDrag] = useState<number | null>(null);
  const [over, setOver] = useState<number | null>(null);
  const r = Math.max(view.width, view.height) / 130;
  const points = view.reading?.points ?? [];

  const at = (e: PointerEvent): [number, number] => {
    const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(svg.current!.getScreenCTM()!.inverse());
    return [Math.min(view.width, Math.max(0, p.x)), Math.min(view.height, Math.max(0, p.y))];
  };
  const movePoint = (i: number, change: Partial<(typeof points)[number]>) =>
    view.reading && onChange({ ...view, reading: { ...view.reading, points: points.map((p, j) => (j === i ? { ...p, ...change } : p)) } });
  const setOutline = (outline: [number, number][]) => onChange({ ...view, outline, outlineEdited: true });

  const move = (e: PointerEvent) => {
    if (drag === null) return;
    const [x, y] = at(e);
    if (tool === "points") movePoint(drag, { x, y, spread: r, seen: 1 });
    else if (tool === "outline") setOutline(view.outline.map((p, i) => (i === drag ? [x, y] : p)));
    else onReference(reference.map((p, i) => (i === drag ? [x, y] : p)));
  };
  const grab = (i: number) => (e: PointerEvent) => {
    e.stopPropagation();
    svg.current!.setPointerCapture(e.pointerId);
    setDrag(i);
  };
  const down = (e: PointerEvent) => {
    if (tool !== "reference") return;
    const p = at(e);
    svg.current!.setPointerCapture(e.pointerId);
    // The first drag draws the line; after that its ends are dragged.
    onReference([p, p]);
    setDrag(1);
  };

  const hidden = (i: number) => points[i].seen < 0.35;
  return (
    <svg
      ref={svg}
      className={`picture-svg ${tool}`}
      viewBox={`0 0 ${view.width} ${view.height}`}
      onPointerMove={move}
      onPointerDown={down}
      onPointerUp={() => setDrag(null)}
      onPointerCancel={() => setDrag(null)}
    >
      <image href={view.png} width={view.width} height={view.height} />
      {view.outline.length > 2 && <polygon className="outline" points={view.outline.map((p) => p.join(",")).join(" ")} strokeWidth={r / 4} />}
      {tool === "outline" &&
        view.outline.map((p, i) => {
          const q = view.outline[(i + 1) % view.outline.length];
          const mid: [number, number] = [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2];
          return (
            <g key={i}>
              <circle
                className="add"
                cx={mid[0]}
                cy={mid[1]}
                r={r * 0.45}
                onPointerDown={(e) => {
                  setOutline([...view.outline.slice(0, i + 1), mid, ...view.outline.slice(i + 1)]);
                  grab(i + 1)(e);
                }}
              >
                <title>Drag to add a corner</title>
              </circle>
              <circle
                className="corner"
                cx={p[0]}
                cy={p[1]}
                r={r * 0.7}
                onPointerDown={grab(i)}
                onDoubleClick={() => view.outline.length > 4 && setOutline(view.outline.filter((_, j) => j !== i))}
              >
                <title>Drag to move, double-click to remove</title>
              </circle>
            </g>
          );
        })}
      {tool === "points" && points.length > 0 && (
        <>
          {LINES.map(([a, b]) => {
            const [i, j] = [POINTS.indexOf(a), POINTS.indexOf(b)];
            if (hidden(i) || hidden(j)) return null;
            return <line key={a + b} className={`bone ${b.endsWith("_l") ? "left" : b.endsWith("_r") ? "right" : ""}`} x1={points[i].x} y1={points[i].y} x2={points[j].x} y2={points[j].y} strokeWidth={r / 3} />;
          })}
          {points.map((p, i) => (
            <circle
              key={i}
              className={`joint ${hidden(i) ? "hidden" : ""} ${POINTS[i].endsWith("_l") ? "left" : POINTS[i].endsWith("_r") ? "right" : ""}`}
              cx={Math.min(view.width, Math.max(0, p.x))}
              cy={Math.min(view.height, Math.max(0, p.y))}
              r={r * (over === i ? 1.3 : 0.9)}
              strokeWidth={r / 4}
              onPointerDown={grab(i)}
              onPointerEnter={() => setOver(i)}
              onPointerLeave={() => setOver(null)}
              onDoubleClick={() => movePoint(i, { seen: hidden(i) ? 1 : 0 })}
            >
              <title>{pointLabel(i)}{hidden(i) ? " (not in the picture)" : ""}. Drag to move; double-click if it isn't in the picture.</title>
            </circle>
          ))}
        </>
      )}
      {reference.length === 2 && (
        <g>
          <line className="reference" x1={reference[0][0]} y1={reference[0][1]} x2={reference[1][0]} y2={reference[1][1]} strokeWidth={r / 2.5} />
          {reference.map((p, i) => (
            <circle key={i} className="corner" cx={p[0]} cy={p[1]} r={r * 0.8} onPointerDown={tool === "reference" ? grab(i) : undefined} />
          ))}
        </g>
      )}
    </svg>
  );
}
