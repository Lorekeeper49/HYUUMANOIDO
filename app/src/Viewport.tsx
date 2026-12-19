import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { buildPlaceholderBody } from "./placeholderBody";
import { formatHeight, loadBodyModel, type BodyModel, type HeightUnit } from "./core";
import type { CharacterSpec } from "./types";

interface Props {
  spec: CharacterSpec;
  heightUnit: HeightUnit;
}

/** Skin colour for the preview from melanin / hemoglobin (rough until the phase 4 compositor). */
function skinColor(spec: CharacterSpec): THREE.Color {
  const s = spec.surface.skin;
  if (s.custom_color) return new THREE.Color(s.custom_color);
  const light = new THREE.Color("#F3D2BE");
  const dark = new THREE.Color("#3B2219");
  const c = light.clone().lerp(dark, s.melanin);
  return c.lerp(new THREE.Color("#C8705A"), 0.15 * s.hemoglobin);
}

type ModelState = { kind: "loading" } | { kind: "ready"; model: BodyModel } | { kind: "missing"; reason: string };

export function Viewport({ spec, heightUnit }: Props) {
  const host = useRef<HTMLDivElement>(null);
  const world = useRef<{
    scene: THREE.Scene;
    camera: THREE.PerspectiveCamera;
    controls: OrbitControls;
    material: THREE.MeshStandardMaterial;
    placeholder?: THREE.Group;
    body?: THREE.Mesh;
    ruler: THREE.Group;
  } | null>(null);
  const lastHeight = useRef<number | null>(null);
  const [model, setModel] = useState<ModelState>({ kind: "loading" });
  const [buildMs, setBuildMs] = useState<number | null>(null);

  // Load the asset pack once.
  useEffect(() => {
    let alive = true;
    loadBodyModel()
      .then((m) => alive && setModel({ kind: "ready", model: m }))
      .catch((e) => alive && setModel({ kind: "missing", reason: String(e?.message ?? e) }));
    return () => {
      alive = false;
    };
  }, []);

  // One-time scene setup.
  useEffect(() => {
    const el = host.current!;
    const renderer = new THREE.WebGLRenderer({ antialias: true });
    renderer.setPixelRatio(window.devicePixelRatio);
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    el.appendChild(renderer.domElement);

    const scene = new THREE.Scene();
    scene.background = new THREE.Color("#1b1d22");
    scene.add(new THREE.HemisphereLight("#dfe8ff", "#2a2520", 1.3));
    const key = new THREE.DirectionalLight("#fff4ea", 2.4);
    key.position.set(2, 4, 3);
    scene.add(key);
    const fill = new THREE.DirectionalLight("#cfe0ff", 0.7);
    fill.position.set(-3, 1.5, 2);
    scene.add(fill);
    const rim = new THREE.DirectionalLight("#9fb8ff", 1.2);
    rim.position.set(-2, 3, -3);
    scene.add(rim);

    scene.add(new THREE.GridHelper(4, 40, "#4a4f5a", "#2c3038")); // 10 cm squares

    const camera = new THREE.PerspectiveCamera(35, 1, 0.01, 100);
    camera.position.set(0, 1.1, 4.2);
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.target.set(0, 0.9, 0);
    controls.enableDamping = true;

    const material = new THREE.MeshStandardMaterial({ roughness: 0.62, metalness: 0 });
    const ruler = new THREE.Group();
    scene.add(ruler);
    world.current = { scene, camera, controls, material, ruler };

    const resize = () => {
      const { clientWidth: w, clientHeight: h } = el;
      renderer.setSize(w, h);
      camera.aspect = w / Math.max(h, 1);
      camera.updateProjectionMatrix();
    };
    const ro = new ResizeObserver(resize);
    ro.observe(el);
    resize();

    let frame = 0;
    const loop = () => {
      controls.update();
      renderer.render(scene, camera);
      frame = requestAnimationFrame(loop);
    };
    loop();

    return () => {
      cancelAnimationFrame(frame);
      ro.disconnect();
      controls.dispose();
      renderer.dispose();
      el.removeChild(renderer.domElement);
      world.current = null;
    };
  }, []);

  // Create the body mesh once the model is loaded.
  useEffect(() => {
    const w = world.current;
    if (!w || model.kind !== "ready") return;
    const m = model.model;
    const geo = new THREE.BufferGeometry();
    geo.setAttribute("position", new THREE.BufferAttribute(new Float32Array(m.vertexCount * 3), 3));
    geo.setAttribute("normal", new THREE.BufferAttribute(new Float32Array(m.vertexCount * 3), 3));
    geo.setAttribute("uv", new THREE.BufferAttribute(m.uvs, 2));
    geo.setIndex(new THREE.BufferAttribute(m.bodyIndices, 1));
    const mesh = new THREE.Mesh(geo, w.material);
    w.body = mesh;
    w.scene.add(mesh);
    return () => {
      w.scene.remove(mesh);
      geo.dispose();
      w.body = undefined;
    };
  }, [model]);

  // Rebuild the body whenever the spec changes.
  useEffect(() => {
    const w = world.current;
    if (!w) return;
    w.material.color = skinColor(spec);

    if (w.placeholder) {
      w.scene.remove(w.placeholder);
      w.placeholder.traverse((o) => (o as THREE.Mesh).geometry?.dispose());
      w.placeholder = undefined;
    }
    if (model.kind === "ready" && w.body) {
      const geo = w.body.geometry;
      const pos = geo.getAttribute("position") as THREE.BufferAttribute;
      const nrm = geo.getAttribute("normal") as THREE.BufferAttribute;
      const t0 = performance.now();
      model.model.evaluate(spec, pos.array as Float32Array, nrm.array as Float32Array);
      setBuildMs(performance.now() - t0);
      pos.needsUpdate = true;
      nrm.needsUpdate = true;
      geo.computeBoundingSphere();
      geo.computeBoundingBox();
    } else if (model.kind === "missing") {
      w.placeholder = buildPlaceholderBody(spec, w.material);
      w.scene.add(w.placeholder);
    }

    // Height ruler: a pole from the floor to the top of the head, with 10 cm ticks.
    const h = spec.global.height_cm / 100;
    w.ruler.clear();
    const lineMat = new THREE.LineBasicMaterial({ color: "#f2b84b" });
    const pts: THREE.Vector3[] = [new THREE.Vector3(0, 0, 0), new THREE.Vector3(0, h, 0)];
    for (let y = 0.1; y < h; y += 0.1) pts.push(new THREE.Vector3(0, y, 0), new THREE.Vector3(0.03, y, 0));
    pts.push(new THREE.Vector3(-0.12, h, 0), new THREE.Vector3(0.12, h, 0));
    w.ruler.add(new THREE.LineSegments(new THREE.BufferGeometry().setFromPoints(pts), lineMat));
    w.ruler.position.set(-(0.55 * h + 0.15), 0, 0);

    // Re-frame the camera when the height changes a lot.
    if (lastHeight.current === null || Math.abs(lastHeight.current - h) > 0.25) {
      w.controls.target.set(0, h * 0.53, 0);
      w.camera.position.set(0, h * 0.62, Math.max(h * 2.6, 0.8));
      lastHeight.current = h;
    }
  }, [spec, model]);

  return (
    <div className="viewport" ref={host}>
      <div className="viewport-badge">
        <strong>{formatHeight(spec.global.height_cm, heightUnit)}</strong>
        <span>{formatHeight(spec.global.height_cm, heightUnit === "cm" ? "ft_in" : "cm")}</span>
      </div>
      <div className="viewport-note">
        {model.kind === "loading" && "Loading base mesh…"}
        {model.kind === "missing" && `Placeholder body: ${model.reason}`}
        {model.kind === "ready" && (
          <>
            Base mesh: MakeHuman hm08 (CC0) · built in {buildMs === null ? "…" : `${buildMs.toFixed(1)} ms`}
            {(spec.generator === "procedural" || spec.art_style === "anime") && " · procedural and anime arrive in later phases"}
          </>
        )}
      </div>
    </div>
  );
}
