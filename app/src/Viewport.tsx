import { useEffect, useMemo, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import { buildPlaceholderBody } from "./placeholderBody";
import { formatHeight, loadBodyModel, styleLook, type BodyModel, type GarmentMeshData, type HeightUnit, type PartInfo } from "./core";
import { ensureGarments, onGarmentsChanged } from "./garments";
import type { Placing } from "./editor";
import type { CharacterSpec } from "./types";

interface Props {
  spec: CharacterSpec;
  heightUnit: HeightUnit;
  /** A decal waiting for a click on the body. */
  placing?: Placing | null;
  onPlace?: (uv: [number, number]) => void;
  onCancelPlacing?: () => void;
}

const DECAL_NOUN = { scars: "scar", birthmarks: "birthmark", tattoos: "tattoo" } as const;

/** Flat skin colour for the placeholder body (when the asset pack is missing). */
function skinColor(spec: CharacterSpec): THREE.Color {
  const s = spec.surface.skin;
  if (s.custom_color) return new THREE.Color(s.custom_color);
  const light = new THREE.Color("#F3D2BE");
  const dark = new THREE.Color("#3B2219");
  return light.clone().lerp(dark, s.melanin);
}

/** What the skin texture depends on: rebake only when one of these changes. */
function skinKey(s: CharacterSpec): string {
  return JSON.stringify([s.surface.skin, s.surface.details, s.surface.hair_color, s.hair.facial, s.hair.body, s.hair.scalp, s.global.age_years, s.global.sex, s.seed, s.style.look, s.style.strength]);
}

function eyeKey(s: CharacterSpec): string {
  return JSON.stringify([s.surface.eye_color, s.surface.eye_color_right, s.style.look, s.style.strength]);
}

/** Light and shadow steps for cel shading: the shadow tone below the edge, full light above it. */
function toonGradient(tone: number, softness: number): THREE.DataTexture {
  const n = 64;
  const data = new Uint8Array(n * 4);
  const edge = 0.45;
  const half = Math.max(0.5 / n, softness * 0.25);
  for (let i = 0; i < n; i++) {
    const x = (i + 0.5) / n;
    const t = Math.min(1, Math.max(0, (x - (edge - half)) / (2 * half)));
    const k = t * t * (3 - 2 * t);
    const v = Math.round(255 * (tone + (1 - tone) * k));
    data.set([v, v, v, 255], i * 4);
  }
  const t = new THREE.DataTexture(data, n, 1, THREE.RGBAFormat);
  t.minFilter = THREE.NearestFilter;
  t.magFilter = THREE.NearestFilter;
  t.generateMipmaps = false;
  t.needsUpdate = true;
  return t;
}

/** Back faces pushed out along the normals and drawn flat: an ink outline. */
function outlineMaterial(): THREE.MeshBasicMaterial {
  const mat = new THREE.MeshBasicMaterial({ color: "#3a2622", side: THREE.BackSide });
  const width = { value: 0.0016 };
  mat.userData.width = width;
  mat.onBeforeCompile = (shader) => {
    shader.uniforms.outlineWidth = width;
    shader.vertexShader = "uniform float outlineWidth;\n" + shader.vertexShader.replace("#include <begin_vertex>", "vec3 transformed = vec3(position) + normalize(normal) * outlineWidth;");
  };
  return mat;
}

interface HairUniforms {
  hairDetail: { value: number };
  hairMean: { value: number };
}

/** Hair detail: the strand texture flattened toward its mean (0 = one flat tone), like the core's `stylize_hair`. */
function stylizeHair(mat: THREE.Material, u: HairUniforms) {
  mat.onBeforeCompile = (shader) => {
    shader.uniforms.hairDetail = u.hairDetail;
    shader.uniforms.hairMean = u.hairMean;
    shader.fragmentShader = "uniform float hairDetail;\nuniform float hairMean;\n" + shader.fragmentShader.replace(
      "#include <map_fragment>",
      "#ifdef USE_MAP\n vec4 sampledDiffuseColor = texture2D(map, vMapUv);\n sampledDiffuseColor.rgb = mix(vec3(hairMean), sampledDiffuseColor.rgb, hairDetail);\n diffuseColor *= sampledDiffuseColor;\n#endif",
    );
  };
  mat.customProgramCacheKey = () => "hyuu-hair";
}

const srgbToLinear = (c: number) => (c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4));

type ModelState = { kind: "loading" } | { kind: "ready"; model: BodyModel } | { kind: "missing"; reason: string };

interface PartMesh {
  mesh: THREE.Mesh;
  /** Blended pass for soft hair edges (child of `mesh`). */
  edge?: THREE.Mesh;
  info: PartInfo;
  /** Realistic material, and the toon one (made when first needed). */
  real: THREE.MeshPhysicalMaterial;
  toon?: THREE.Material;
  /** Hair detail uniforms (hair parts only), shared by both materials. */
  hair?: HairUniforms;
}

interface GarmentMaterials {
  real: THREE.MeshPhysicalMaterial;
  toon: THREE.MeshToonMaterial;
  textures: THREE.Texture[];
  disposed: boolean;
}

interface World {
  scene: THREE.Scene;
  camera: THREE.PerspectiveCamera;
  controls: OrbitControls;
  renderer: THREE.WebGLRenderer;
  material: THREE.MeshPhysicalMaterial;
  /** Toon skin: cel shading (plus an outline mesh for any style with one). */
  toonSkin: THREE.MeshToonMaterial;
  gradient: THREE.DataTexture;
  gradientKey: string;
  outline?: THREE.Mesh;
  placeholder?: THREE.Group;
  body?: THREE.Mesh;
  bodyGroupsKey?: string;
  parts: Map<number, PartMesh>;
  /** Fantasy parts (horns, tail...), rebuilt with the body. */
  fantasy: THREE.Group;
  fantasyMats: Map<string, { real: THREE.MeshPhysicalMaterial; toon: THREE.MeshToonMaterial; hair?: HairUniforms }>;
  /** Garments, rebuilt with the body; materials are kept per look. */
  clothing: THREE.Group;
  /** Reflections for metal and shiny cloth. */
  reflections: THREE.Texture;
  clothingMats: Map<string, GarmentMaterials>;
  textures: Map<string, Promise<THREE.Texture>>;
  skin?: THREE.DataTexture;
  eyes?: THREE.DataTexture;
  ruler: THREE.Group;
}

async function pngTexture(bytes: Uint8Array): Promise<THREE.Texture> {
  const bitmap = await createImageBitmap(new Blob([bytes as BlobPart], { type: "image/png" }), { imageOrientation: "flipY" });
  const t = new THREE.Texture(bitmap);
  t.flipY = false;
  t.colorSpace = THREE.SRGBColorSpace;
  t.anisotropy = 4;
  t.needsUpdate = true;
  return t;
}

/** Fabric texture size in the preview. */
const FABRIC_SIZE = 512;

/** Materials for one garment look; its textures arrive a moment later. */
function garmentMaterials(g: GarmentMeshData, index: number, model: BodyModel, gradient: THREE.Texture, reflections: THREE.Texture): GarmentMaterials {
  const side = g.double_sided ? THREE.DoubleSide : THREE.FrontSide;
  const m: GarmentMaterials = {
    real: new THREE.MeshPhysicalMaterial({ side, roughness: g.roughness, metalness: g.metalness, sheen: g.sheen, sheenRoughness: 0.6, alphaTest: g.cutout ? 0.5 : 0 }),
    toon: new THREE.MeshToonMaterial({ side, gradientMap: gradient, alphaTest: g.cutout ? 0.5 : 0 }),
    textures: [],
    disposed: false,
  };
  if (g.metalness > 0 || g.roughness < 0.4) {
    m.real.envMap = reflections;
    m.real.envMapIntensity = g.metalness > 0 ? 0.9 : 0.35;
  }
  const load = (which: "color" | "normal" | "orm", use: (t: THREE.Texture) => void) => {
    const png = model.clothingMap(index, which, FABRIC_SIZE);
    if (!png) return;
    pngTexture(png).then((t) => {
      if (m.disposed) return t.dispose();
      t.wrapS = t.wrapT = THREE.RepeatWrapping;
      if (which !== "color") t.colorSpace = THREE.NoColorSpace;
      t.anisotropy = 8;
      m.textures.push(t);
      use(t);
      m.real.needsUpdate = m.toon.needsUpdate = true;
    });
  };
  load("color", (t) => void (m.real.map = m.toon.map = t));
  load("normal", (t) => void (m.real.normalMap = t));
  load("orm", (t) => {
    // The texture holds the final roughness and metalness.
    m.real.roughnessMap = m.real.metalnessMap = m.real.aoMap = t;
    m.real.roughness = 1;
    m.real.metalness = 1;
  });
  return m;
}

function disposeGarment(m: GarmentMaterials) {
  m.disposed = true;
  m.textures.forEach((t) => t.dispose());
  m.real.dispose();
  m.toon.dispose();
}

/** The toon version of a part's material, sharing its texture. */
function toonPartMaterial(p: PartMesh, w: World): THREE.Material {
  const real = p.real;
  if (p.info.kind === "Eyes") {
    // Toon eyes are drawn flat, not shaded.
    return new THREE.MeshBasicMaterial({ map: w.eyes ?? null, transparent: real.transparent, alphaTest: real.alphaTest, depthWrite: real.depthWrite });
  }
  const mat = new THREE.MeshToonMaterial({ gradientMap: w.gradient, side: real.side, alphaTest: real.alphaTest, transparent: real.transparent, depthWrite: real.depthWrite });
  mat.polygonOffset = real.polygonOffset;
  mat.polygonOffsetFactor = real.polygonOffsetFactor;
  mat.polygonOffsetUnits = real.polygonOffsetUnits;
  mat.color.copy(real.color);
  if (p.hair) {
    mat.alphaTest = 0.5;
    mat.transparent = false;
    mat.depthWrite = true;
    stylizeHair(mat, p.hair);
  }
  // The texture may still be loading; pick it up when it arrives.
  const sync = () => {
    if (real.map && mat.map !== real.map) {
      mat.map = real.map;
      mat.needsUpdate = true;
    }
  };
  sync();
  mat.onBeforeRender = sync;
  return mat;
}

function partMaterial(info: PartInfo, w: World, model: BodyModel): THREE.MeshPhysicalMaterial {
  const m = info.material;
  const mat = new THREE.MeshPhysicalMaterial({
    roughness: m.roughness,
    metalness: 0,
    side: m.double_sided ? THREE.DoubleSide : THREE.FrontSide,
  });
  if (m.alpha === "Clip") {
    mat.alphaTest = 0.5;
    mat.alphaToCoverage = true;
  } else if (m.alpha === "Blend") {
    mat.transparent = true;
    mat.depthWrite = false;
  }
  if (info.kind === "Eyebrows" || info.kind === "Eyelashes") {
    // These sit almost on the skin; keep them in front of it.
    mat.polygonOffset = true;
    mat.polygonOffsetFactor = -2;
    mat.polygonOffsetUnits = -2;
  }
  if (info.kind === "Eyes") {
    mat.clearcoat = 1;
    mat.clearcoatRoughness = 0.05;
    if (w.eyes) mat.map = w.eyes;
  } else if (m.texture) {
    const name = m.texture;
    let tex = w.textures.get(name);
    if (!tex) {
      tex = pngTexture(model.texturePng(name));
      w.textures.set(name, tex);
    }
    tex.then((t) => {
      mat.map = t;
      mat.needsUpdate = true;
    });
  }
  return mat;
}

export function Viewport({ spec: character, heightUnit, placing = null, onPlace, onCancelPlacing }: Props) {
  const [showClothes, setShowClothes] = useState(true);
  const [lift, setLift] = useState(0);
  // Bumped when an imported garment has been loaded, to dress the character again.
  const [garmentsVersion, setGarmentsVersion] = useState(0);
  const dressed = character.clothing.garments.length > 0;
  // Clothes come off in the preview while placing something on the skin.
  const undressed = dressed && (!showClothes || !!placing);
  const spec = useMemo(() => (undressed ? { ...character, clothing: { garments: [] } } : character), [character, undressed]);
  const host = useRef<HTMLDivElement>(null);
  const placeRef = useRef<((uv: [number, number]) => void) | null>(null);
  placeRef.current = placing && onPlace ? onPlace : null;
  const world = useRef<World | null>(null);
  const lastHeight = useRef<number | null>(null);
  const [model, setModel] = useState<ModelState>({ kind: "loading" });
  const [buildMs, setBuildMs] = useState<number | null>(null);
  const [skinMs, setSkinMs] = useState<number | null>(null);
  const [missing, setMissing] = useState<string[]>([]);
  const pendingSkin = useRef<{ spec: CharacterSpec; key: string } | null>(null);
  const bakedSkinKey = useRef<string | null>(null);
  const bakedEyeKey = useRef<string | null>(null);

  useEffect(() => onGarmentsChanged(() => setGarmentsVersion((v) => v + 1)), []);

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

    // Skin: a soft sheen stands in for subsurface scattering in the preview.
    const material = new THREE.MeshPhysicalMaterial({
      roughness: 0.55,
      metalness: 0,
      sheen: 0.35,
      sheenRoughness: 0.8,
      sheenColor: new THREE.Color("#ff9a80"),
    });
    const gradient = toonGradient(0.72, 0.1);
    const toonSkin = new THREE.MeshToonMaterial({ gradientMap: gradient });
    const ruler = new THREE.Group();
    scene.add(ruler);
    const fantasy = new THREE.Group();
    scene.add(fantasy);
    const clothing = new THREE.Group();
    scene.add(clothing);
    const pmrem = new THREE.PMREMGenerator(renderer);
    const reflections = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
    pmrem.dispose();
    world.current = { scene, camera, controls, renderer, material, toonSkin, gradient, gradientKey: "", ruler, parts: new Map(), fantasy, fantasyMats: new Map(), clothing, reflections, clothingMats: new Map(), textures: new Map() };

    const resize = () => {
      const { clientWidth: w, clientHeight: h } = el;
      renderer.setSize(w, h);
      camera.aspect = w / Math.max(h, 1);
      camera.updateProjectionMatrix();
    };
    const ro = new ResizeObserver(resize);
    ro.observe(el);
    resize();

    // Clicking (not dragging) the body while placing a decal picks its centre.
    const raycaster = new THREE.Raycaster();
    let down: [number, number] | null = null;
    const onDown = (e: PointerEvent) => void (down = e.button === 0 ? [e.clientX, e.clientY] : null);
    const onUp = (e: PointerEvent) => {
      const place = placeRef.current;
      const body = world.current?.body;
      if (!down || !place || !body || Math.hypot(e.clientX - down[0], e.clientY - down[1]) > 5) return;
      const r = renderer.domElement.getBoundingClientRect();
      const ndc = new THREE.Vector2(((e.clientX - r.left) / r.width) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1);
      raycaster.setFromCamera(ndc, camera);
      const hit = raycaster.intersectObject(body, false)[0];
      if (hit?.uv) place([hit.uv.x, hit.uv.y]);
    };
    renderer.domElement.addEventListener("pointerdown", onDown);
    renderer.domElement.addEventListener("pointerup", onUp);

    let frame = 0;
    const loop = () => {
      controls.update();
      renderer.render(scene, camera);
      frame = requestAnimationFrame(loop);
    };
    loop();

    return () => {
      cancelAnimationFrame(frame);
      renderer.domElement.removeEventListener("pointerdown", onDown);
      renderer.domElement.removeEventListener("pointerup", onUp);
      ro.disconnect();
      controls.dispose();
      renderer.dispose();
      el.removeChild(renderer.domElement);
      world.current = null;
    };
  }, []);

  // Create the body mesh and textures once the model is loaded.
  useEffect(() => {
    const w = world.current;
    if (!w || model.kind !== "ready") return;
    const m = model.model;
    const geo = new THREE.BufferGeometry();
    geo.setAttribute("position", new THREE.BufferAttribute(new Float32Array(m.vertexCount * 3), 3));
    geo.setAttribute("normal", new THREE.BufferAttribute(new Float32Array(m.vertexCount * 3), 3));
    geo.setAttribute("uv", new THREE.BufferAttribute(m.uvs, 2));
    const mesh = new THREE.Mesh(geo, w.material);
    w.body = mesh;
    w.scene.add(mesh);
    const outline = new THREE.Mesh(geo, outlineMaterial());
    outline.visible = false;
    mesh.add(outline);
    w.outline = outline;

    const skin = new THREE.DataTexture(new Uint8Array(m.skinSize * m.skinSize * 4), m.skinSize, m.skinSize, THREE.RGBAFormat);
    skin.colorSpace = THREE.SRGBColorSpace;
    skin.generateMipmaps = true;
    skin.minFilter = THREE.LinearMipmapLinearFilter;
    skin.magFilter = THREE.LinearFilter;
    skin.anisotropy = w.renderer.capabilities.getMaxAnisotropy();
    w.skin = skin;
    w.material.map = skin;
    w.toonSkin.map = skin;
    w.toonSkin.needsUpdate = true;
    w.material.color.set("#ffffff");
    w.material.needsUpdate = true;

    const [ew, eh] = m.eyeSize;
    const eyes = new THREE.DataTexture(new Uint8Array(ew * eh * 4), ew, eh, THREE.RGBAFormat);
    eyes.colorSpace = THREE.SRGBColorSpace;
    eyes.generateMipmaps = true;
    eyes.minFilter = THREE.LinearMipmapLinearFilter;
    w.eyes = eyes;

    return () => {
      w.scene.remove(mesh);
      geo.dispose();
      (outline.material as THREE.Material).dispose();
      w.body = undefined;
      w.outline = undefined;
      for (const p of w.parts.values()) {
        w.scene.remove(p.mesh);
        p.mesh.geometry.dispose();
        p.real.dispose();
        p.toon?.dispose();
      }
      w.parts.clear();
      skin.dispose();
      eyes.dispose();
      w.material.map = null;
    };
  }, [model]);

  // Rebuild the body and parts whenever the spec changes.
  useEffect(() => {
    const w = world.current;
    if (!w) return;

    if (w.placeholder) {
      w.scene.remove(w.placeholder);
      w.placeholder.traverse((o) => (o as THREE.Mesh).geometry?.dispose());
      w.placeholder = undefined;
    }
    if (model.kind === "ready" && w.body) {
      const m = model.model;
      const geo = w.body.geometry;

      // Art style: realistic PBR or cel shading, an optional ink outline, hair detail.
      const look = styleLook(spec);
      const toon = look.toon;
      const gk = `${look.shadow_tone}/${look.shadow_softness}`;
      if (gk !== w.gradientKey) {
        const old = w.gradient;
        w.gradient = toonGradient(look.shadow_tone, look.shadow_softness);
        w.gradientKey = gk;
        for (const mat of [w.toonSkin, ...[...w.parts.values()].map((p) => p.toon), ...[...w.fantasyMats.values(), ...w.clothingMats.values()].map((f) => f.toon)]) {
          if (mat instanceof THREE.MeshToonMaterial) mat.gradientMap = w.gradient;
        }
        old.dispose();
      }
      w.body.material = toon ? w.toonSkin : w.material;
      if (w.outline) {
        const om = w.outline.material as THREE.MeshBasicMaterial;
        w.outline.visible = look.outline_mm > 0;
        om.userData.width.value = (look.outline_mm / 1000) * (spec.global.height_cm / 170);
        om.color.setRGB(...look.outline_color, THREE.SRGBColorSpace);
      }
      const cut = look.hair_detail < 0.5;

      const pos = geo.getAttribute("position") as THREE.BufferAttribute;
      const nrm = geo.getAttribute("normal") as THREE.BufferAttribute;
      const t0 = performance.now();
      m.evaluate(spec, pos.array as Float32Array, nrm.array as Float32Array);
      const worn = m.clothing();

      // Skin under clothes isn't drawn.
      const groupsKey = JSON.stringify([m.bodyGroups(spec), garmentsVersion, spec.clothing.garments.map((g) => [g.kind, g.asset, g.design, g.hide_body])]);
      if (groupsKey !== w.bodyGroupsKey) {
        geo.setIndex(new THREE.BufferAttribute(m.visibleIndices(spec), 1));
        w.bodyGroupsKey = groupsKey;
      }

      // Parts: add the newly chosen ones, drop the others, refit all of them.
      const selected = m.selectedParts(spec);
      for (const [i, p] of w.parts) {
        if (!selected.includes(i)) {
          w.scene.remove(p.mesh);
          p.mesh.geometry.dispose();
          p.real.dispose();
          p.toon?.dispose();
          w.parts.delete(i);
        }
      }
      selected.forEach((i, order) => {
        let p = w.parts.get(i);
        if (!p) {
          const info = m.parts[i];
          const g = new THREE.BufferGeometry();
          g.setAttribute("position", new THREE.BufferAttribute(new Float32Array(info.vertexCount * 3), 3));
          g.setAttribute("normal", new THREE.BufferAttribute(new Float32Array(info.vertexCount * 3), 3));
          g.setAttribute("uv", new THREE.BufferAttribute(m.partUvs(i), 2));
          g.setIndex(new THREE.BufferAttribute(m.partIndices(i), 1));
          const mat = partMaterial(info, w, m);
          const mesh = new THREE.Mesh(g, mat);
          p = { mesh, info, real: mat };
          if (info.material.tint === "Hair" && info.kind !== "Eyes") {
            p.hair = { hairDetail: { value: 1 }, hairMean: { value: srgbToLinear(info.material.tint_mean) } };
            stylizeHair(mat, p.hair);
            mat.userData.clip = { alphaTest: mat.alphaTest, transparent: mat.transparent, depthWrite: mat.depthWrite, a2c: mat.alphaToCoverage };
          }
          if (info.material.alpha === "Clip" && info.kind !== "Eyes") {
            // Soft strand tips: a second, blended pass over the cut-out edges.
            const soft = mat.clone();
            soft.alphaTest = 0.02;
            soft.alphaToCoverage = false;
            soft.transparent = true;
            soft.depthWrite = false;
            mat.addEventListener("dispose", () => soft.dispose());
            // `map` arrives asynchronously; keep the clone in step.
            const sync = () => {
              if (mat.map && soft.map !== mat.map) {
                soft.map = mat.map;
                soft.needsUpdate = true;
              }
              soft.color.copy(mat.color);
            };
            soft.onBeforeRender = sync;
            if (p.hair) stylizeHair(soft, p.hair);
            p.edge = new THREE.Mesh(g, soft);
            mesh.add(p.edge);
          }
          w.parts.set(i, p);
          w.scene.add(mesh);
        }
        p.mesh.renderOrder = 1 + order;
        if (p.edge) p.edge.renderOrder = 100 + order;
        if (toon) p.toon ??= toonPartMaterial(p, w);
        p.mesh.material = toon && p.toon ? p.toon : p.real;
        if (p.edge) p.edge.visible = !toon && !cut;
        if (p.hair) {
          p.hair.hairDetail.value = look.hair_detail;
          // Low detail: crisp cut-out edges on the realistic material too.
          const clip = p.real.userData.clip;
          if (clip && p.real.alphaToCoverage !== (cut ? false : clip.a2c)) {
            p.real.alphaToCoverage = cut ? false : clip.a2c;
            p.real.alphaTest = cut ? 0.5 : clip.alphaTest;
            p.real.needsUpdate = true;
          }
        }
        const g = p.mesh.geometry;
        const pp = g.getAttribute("position") as THREE.BufferAttribute;
        const pn = g.getAttribute("normal") as THREE.BufferAttribute;
        m.fitPart(i, pp.array as Float32Array, pn.array as Float32Array);
        pp.needsUpdate = true;
        pn.needsUpdate = true;
        g.computeBoundingSphere();
        if (p.info.material.tint === "Hair") {
          const [r, gg, b] = m.hairTint(spec, p.info.material.tint_mean, p.info.kind === "Eyelashes");
          p.real.color.setRGB(r, gg, b, THREE.LinearSRGBColorSpace);
          if (p.toon instanceof THREE.MeshToonMaterial) p.toon.color.copy(p.real.color);
        }
      });
      // Fantasy parts: generated for this body, so rebuilt every time.
      for (const c of [...w.fantasy.children]) {
        (c as THREE.Mesh).geometry.dispose();
        w.fantasy.remove(c);
      }
      m.fantasyBuild(spec).forEach((f, fi) => {
        const g = new THREE.BufferGeometry();
        g.setAttribute("position", new THREE.BufferAttribute(f.positions, 3));
        g.setAttribute("normal", new THREE.BufferAttribute(f.normals, 3));
        g.setAttribute("uv", new THREE.BufferAttribute(f.uvs, 2));
        g.setIndex(new THREE.BufferAttribute(f.indices, 1));
        // A part's look depends on its texture (wing styles share a mesh name).
        const key = `${f.name}/${f.texture?.key ?? ""}`;
        let mats = w.fantasyMats.get(key);
        if (!mats) {
          const shared = {
            side: f.double_sided ? THREE.DoubleSide : THREE.FrontSide,
            alphaTest: f.alpha === "Clip" ? 0.5 : 0,
            transparent: f.alpha === "Blend",
          };
          const made = { real: new THREE.MeshPhysicalMaterial({ metalness: 0, ...shared }), toon: new THREE.MeshToonMaterial({ gradientMap: w.gradient, ...shared }) } as { real: THREE.MeshPhysicalMaterial; toon: THREE.MeshToonMaterial; hair?: HairUniforms };
          if (f.alpha === "Clip") made.real.alphaToCoverage = true;
          if (f.texture?.hair) {
            made.hair = { hairDetail: { value: 1 }, hairMean: { value: srgbToLinear(f.texture.mean) } };
            stylizeHair(made.real, made.hair);
            stylizeHair(made.toon, made.hair);
          }
          if (f.texture) {
            // Hidden until its picture is there, or it would flash as plain strips.
            made.real.visible = made.toon.visible = false;
            pngTexture(m.fantasyTexture(fi)).then((t) => {
              made.real.map = made.toon.map = t;
              made.real.visible = made.toon.visible = true;
              made.real.needsUpdate = made.toon.needsUpdate = true;
            });
          }
          w.fantasyMats.set(key, made);
          mats = made;
        }
        mats.real.color.setRGB(f.color[0], f.color[1], f.color[2], THREE.SRGBColorSpace);
        if (f.texture?.hair) mats.real.color.multiplyScalar(1 / srgbToLinear(f.texture.mean));
        if (mats.hair) mats.hair.hairDetail.value = look.hair_detail;
        mats.real.roughness = f.roughness;
        mats.real.sheen = f.roughness > 0.8 ? 0.6 : 0;
        mats.toon.color.copy(mats.real.color);
        const mesh = new THREE.Mesh(g, toon ? mats.toon : mats.real);
        mesh.name = f.name;
        if (toon && w.outline && look.outline_mm > 0 && !f.double_sided) mesh.add(new THREE.Mesh(g, w.outline.material));
        w.fantasy.add(mesh);
      });
      // Garments: built with the body; a look's materials are kept while it is worn.
      for (const c of [...w.clothing.children]) {
        (c as THREE.Mesh).geometry.dispose();
        w.clothing.remove(c);
      }
      const looks = new Set<string>();
      worn.garments.forEach((info, i) => {
        const d = m.clothingMesh(i);
        const g = new THREE.BufferGeometry();
        g.setAttribute("position", new THREE.BufferAttribute(d.positions, 3));
        g.setAttribute("normal", new THREE.BufferAttribute(d.normals, 3));
        g.setAttribute("uv", new THREE.BufferAttribute(d.uvs, 2));
        g.setIndex(new THREE.BufferAttribute(d.indices, 1));
        const key = JSON.stringify([info.key, info.tint, info.roughness, info.sheen, info.metalness]);
        looks.add(key);
        let mats = w.clothingMats.get(key);
        if (!mats) {
          mats = garmentMaterials(info, i, m, w.gradient, w.reflections);
          mats.real.color.setRGB(...info.tint, THREE.SRGBColorSpace);
          mats.toon.color.copy(mats.real.color);
          mats.real.sheenColor.set("#ffffff").multiplyScalar(0.35);
          w.clothingMats.set(key, mats);
        }
        const mesh = new THREE.Mesh(g, toon ? mats.toon : mats.real);
        mesh.name = info.name;
        if (toon && w.outline && look.outline_mm > 0) mesh.add(new THREE.Mesh(g, w.outline.material));
        w.clothing.add(mesh);
      });
      for (const [k, mats] of w.clothingMats) {
        if (!looks.has(k)) {
          disposeGarment(mats);
          w.clothingMats.delete(k);
        }
      }
      setLift(worn.lift);
      if (worn.missing.length) void ensureGarments(worn.missing);

      setBuildMs(performance.now() - t0);
      setMissing([...m.missingStyles(spec), ...worn.missing]);
      pos.needsUpdate = true;
      nrm.needsUpdate = true;
      geo.computeBoundingSphere();
      geo.computeBoundingBox();

      // Eye texture: cheap, rebuild directly when the eye colours change.
      const ek = eyeKey(spec);
      if (w.eyes && ek !== bakedEyeKey.current) {
        m.bakeEyes(spec, w.eyes.image.data as Uint8Array);
        w.eyes.needsUpdate = true;
        bakedEyeKey.current = ek;
      }

      // Skin texture: rebuild at most once per frame while sliders move.
      const sk = skinKey(spec);
      if (sk !== bakedSkinKey.current) {
        const first = pendingSkin.current === null;
        pendingSkin.current = { spec, key: sk };
        if (first) {
          requestAnimationFrame(() => {
            const job = pendingSkin.current;
            pendingSkin.current = null;
            const ww = world.current;
            if (!job || !ww?.skin) return;
            const t = performance.now();
            m.bakeSkin(job.spec, ww.skin.image.data as Uint8Array);
            ww.skin.needsUpdate = true;
            bakedSkinKey.current = job.key;
            setSkinMs(performance.now() - t);
          });
        }
      }
    } else if (model.kind === "missing") {
      w.material.map = null;
      w.material.color = skinColor(spec);
      w.placeholder = buildPlaceholderBody(spec, w.material);
      w.scene.add(w.placeholder);
    }

    // Height ruler: a pole from the floor to the top of the head, with ticks.
    const h = spec.global.height_cm / 100;
    for (const c of [...w.ruler.children] as THREE.LineSegments[]) {
      c.geometry.dispose();
      (c.material as THREE.Material).dispose();
      w.ruler.remove(c);
    }
    const lineMat = new THREE.LineBasicMaterial({ color: "#f2b84b" });
    const pts: THREE.Vector3[] = [new THREE.Vector3(0, 0, 0), new THREE.Vector3(0, h, 0)];
    // A tick per 10 cm for people, per metre for giants, per mm for the tiniest.
    const tick = 10 ** Math.floor(Math.log10(h) + 1e-9) / 10;
    for (let y = tick; y < h; y += tick) pts.push(new THREE.Vector3(0, y, 0), new THREE.Vector3(0.018 * h, y, 0));
    pts.push(new THREE.Vector3(-0.07 * h, h, 0), new THREE.Vector3(0.07 * h, h, 0));
    w.ruler.add(new THREE.LineSegments(new THREE.BufferGeometry().setFromPoints(pts), lineMat));
    // Heights are measured barefoot, so the pole stands on the sole of the foot.
    w.ruler.position.set(-0.64 * h, w.body && model.kind === "ready" ? model.model.clothing().lift : 0, 0);

    // What the camera can see grows with the character (1 cm to 1 km).
    w.camera.near = h * 0.006;
    w.camera.far = Math.max(h * 60, 10);
    w.camera.updateProjectionMatrix();
    // Re-frame the camera when the height changes a lot.
    const last = lastHeight.current;
    if (last === null || Math.abs(last - h) > 0.25 || Math.abs(Math.log(h / last)) > 0.3) {
      w.controls.target.set(0, h * 0.53, 0);
      w.camera.position.set(0, h * 0.62, h * 2.6);
      lastHeight.current = h;
    }
  }, [spec, model, garmentsVersion]);

  const focus = (part: "body" | "face") => {
    const w = world.current;
    if (!w) return;
    const h = spec.global.height_cm / 100;
    if (part === "face") {
      const y = h * 0.93;
      w.controls.target.set(0, y, 0);
      w.camera.position.set(0, y + h * 0.01, h * 0.42);
    } else {
      w.controls.target.set(0, h * 0.53, 0);
      w.camera.position.set(0, h * 0.62, h * 2.6);
    }
  };

  return (
    <div className={`viewport ${placing ? "placing" : ""}`} ref={host}>
      {placing && (
        <div className="viewport-banner">
          Click on the body to place the {DECAL_NOUN[placing.list]} · drag to turn the view
          <button className="small ghost" onClick={onCancelPlacing}>
            Cancel
          </button>
        </div>
      )}
      <div className="viewport-badge">
        <strong>{formatHeight(spec.global.height_cm, heightUnit)}</strong>
        <span>{formatHeight(spec.global.height_cm, heightUnit === "cm" ? "ft_in" : "cm")}</span>
        {lift > 0.004 && <span>In shoes: {formatHeight(spec.global.height_cm + lift * 100, heightUnit)}</span>}
      </div>
      <div className="viewport-tools">
        <button className="small" onClick={() => focus("body")}>
          Full body
        </button>
        <button className="small" onClick={() => focus("face")}>
          Face
        </button>
        {dressed && (
          <button className="small" aria-pressed={!showClothes} title="Only changes the preview; exports keep the clothes" onClick={() => setShowClothes((v) => !v)}>
            {showClothes ? "Hide clothes" : "Show clothes"}
          </button>
        )}
      </div>
      <div className="viewport-note">
        {model.kind === "loading" && "Loading base mesh…"}
        {model.kind === "missing" && `Placeholder body: ${model.reason}`}
        {model.kind === "ready" && (
          <>
            Base mesh: MakeHuman hm08 (CC0) · shape {buildMs === null ? "…" : `${buildMs.toFixed(1)} ms`} · skin{" "}
            {skinMs === null ? "…" : `${skinMs.toFixed(0)} ms`}
            {missing.length > 0 && ` · not in this asset pack: ${missing.join(", ")}`}
          </>
        )}
      </div>
    </div>
  );
}
