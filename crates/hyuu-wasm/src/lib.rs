//! WebAssembly bindings used by the app's UI and live preview.
//!
//! Everything crosses the boundary as JSON strings, so the UI never holds a
//! character that hasn't been through `hyuu-core` validation.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use hyuu_core::dress::{self, Dressed, GarmentMaps};
use hyuu_core::garment::{self, GarmentFile};
use hyuu_core::parts;
use hyuu_core::preset::{apply_preset, Preset, Side};
use hyuu_core::surface::{EyeBaker, SkinBaker};
use hyuu_core::units::{self, HeightUnit};
use hyuu_core::{Adjustment, CharacterSpec};
use serde::Serialize;
use wasm_bindgen::prelude::*;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Outcome<'a> {
    ok: bool,
    /// The validated spec (when `ok`).
    #[serde(skip_serializing_if = "Option::is_none")]
    spec: Option<&'a CharacterSpec>,
    /// What validation changed, in words for the UI.
    notes: Vec<String>,
    /// Why it was refused (when not `ok`).
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn outcome(result: Result<(hyuu_core::ValidatedSpec, Vec<Adjustment>), String>) -> String {
    match result {
        Ok((v, adj)) => serde_json::to_string(&Outcome {
            ok: true,
            spec: Some(v.spec()),
            notes: adj.iter().map(Adjustment::message).collect(),
            error: None,
        }),
        Err(e) => serde_json::to_string(&Outcome { ok: false, spec: None, notes: vec![], error: Some(e) }),
    }
    .expect("outcome serializes")
}

/// The region catalog (every body-part control), as JSON:
/// `{ regions: Region[], privates: Region }`.
#[wasm_bindgen]
pub fn catalog() -> String {
    serde_json::json!({ "regions": hyuu_core::catalog::REGIONS, "privates": &hyuu_core::catalog::PRIVATES }).to_string()
}

/// Built-in presets as library entries (JSON array).
#[wasm_bindgen(js_name = builtinPresets)]
pub fn builtin_presets() -> String {
    serde_json::to_string(&hyuu_core::library::builtin_entries()).expect("entries serialize")
}

/// Garment kinds with their settings and usual values (JSON array).
#[wasm_bindgen(js_name = garmentKinds)]
pub fn garment_kinds() -> String {
    hyuu_core::clothing::kinds_json().to_string()
}

/// Built-in scars, birthmarks and tattoos (JSON array of
/// `{ id, name, kind, aspect }`).
#[wasm_bindgen(js_name = builtinDecals)]
pub fn builtin_decals() -> String {
    serde_json::to_string(hyuu_core::decals::BUILTIN).expect("decals serialize")
}

/// PNG picture of a built-in decal, for the picker.
#[wasm_bindgen(js_name = decalThumbnail)]
pub fn decal_thumbnail(id: &str, size: u32) -> Vec<u8> {
    hyuu_core::decals::thumbnail(id, size.clamp(8, 256)).unwrap_or_default()
}

/// A default character, as JSON.
#[wasm_bindgen(js_name = defaultSpec)]
pub fn default_spec() -> String {
    serde_json::to_string(&CharacterSpec::default()).expect("spec serializes")
}

/// Validates a character (JSON) and applies the constraints.
/// Returns `{ ok, spec?, notes, error? }` as JSON.
#[wasm_bindgen(js_name = validateSpec)]
pub fn validate_spec(json: &str) -> String {
    outcome(CharacterSpec::from_json(json).map_err(|e| e.to_string()))
}

/// Applies a preset (JSON) to a character (JSON). `side` is `left`, `right` or `both`.
#[wasm_bindgen(js_name = applyPreset)]
pub fn apply_preset_json(spec_json: &str, preset_json: &str, side: &str) -> String {
    let side = match side {
        "left" => Side::Left,
        "right" => Side::Right,
        _ => Side::Both,
    };
    outcome((|| {
        let (base, _) = CharacterSpec::from_json(spec_json).map_err(|e| e.to_string())?;
        let preset = Preset::from_json(preset_json).map_err(|e| e.to_string())?;
        apply_preset(&base, &preset, side).map_err(|e| e.to_string())
    })())
}

/// Takes the fantasy race off a character (JSON), putting back what it replaced.
#[wasm_bindgen(js_name = removeRace)]
pub fn remove_race(spec_json: &str) -> String {
    outcome((|| {
        let (base, _) = CharacterSpec::from_json(spec_json).map_err(|e| e.to_string())?;
        hyuu_core::preset::remove_race(&base).map_err(|e| e.to_string())
    })())
}

fn unit_of(s: &str) -> HeightUnit {
    if s == "ft_in" {
        HeightUnit::FtIn
    } else {
        HeightUnit::Cm
    }
}

/// Parses a typed height. Returns `{ "cm": number }` or `{ "error": string }` as JSON.
#[wasm_bindgen(js_name = parseHeight)]
pub fn parse_height(input: &str, default_unit: &str) -> String {
    match units::parse_height(input, unit_of(default_unit)) {
        Ok(cm) => format!("{{\"cm\":{cm}}}"),
        Err(e) => serde_json::json!({ "error": e.to_string() }).to_string(),
    }
}

/// Formats a height in cm as `175.3 cm` or `5 ft 9 in`.
#[wasm_bindgen(js_name = formatHeight)]
pub fn format_height(cm: f64, unit: &str) -> String {
    units::format_height(cm, unit_of(unit))
}

#[wasm_bindgen(js_name = minHeightCm)]
pub fn min_height_cm() -> f64 {
    units::MIN_HEIGHT_CM
}

#[wasm_bindgen(js_name = maxHeightCm)]
pub fn max_height_cm() -> f64 {
    units::MAX_HEIGHT_CM
}

#[wasm_bindgen(js_name = sliderMinHeightCm)]
pub fn slider_min_height_cm() -> f64 {
    units::SLIDER_MIN_HEIGHT_CM
}

#[wasm_bindgen(js_name = sliderMaxHeightCm)]
pub fn slider_max_height_cm() -> f64 {
    units::SLIDER_MAX_HEIGHT_CM
}

/// Largest size of a slider-style value (0..1 or -1..1 on its slider) that
/// can be typed in; see `hyuu_core::spec::VALUE_LIMIT`.
#[wasm_bindgen(js_name = valueLimit)]
pub fn value_limit() -> f64 {
    hyuu_core::spec::VALUE_LIMIT as f64
}

/// The spec's art-style look at its strength (JSON `ResolvedLook`), for the viewport.
#[wasm_bindgen(js_name = styleLook)]
pub fn style_look(spec_json: &str) -> Result<String, JsError> {
    let (v, _) = CharacterSpec::from_json(spec_json).map_err(|e| JsError::new(&e.to_string()))?;
    Ok(serde_json::to_string(&hyuu_core::style::look(v.spec())).expect("look serializes"))
}

/// Cup letter (US sizing) for a bust-underbust difference in cm.
#[wasm_bindgen(js_name = cupForDifference)]
pub fn cup_for_difference(diff_cm: f32) -> String {
    hyuu_core::measure::cup_for_difference(diff_cm)
}

/// Bust-underbust difference in cm for a cup ("D", "dd", "34G", "Q+2"); undefined if not a cup.
#[wasm_bindgen(js_name = differenceForCup)]
pub fn difference_for_cup(cup: &str) -> Option<f32> {
    // "34DD" is a bra size: the band number is the underbust, the letters the cup.
    let letters = cup.trim().trim_start_matches(|c: char| c.is_ascii_digit() || c.is_whitespace());
    hyuu_core::measure::difference_for_cup(letters)
}

/// The live preview model: a loaded asset pack that turns a character into
/// vertex positions and normals for the viewport.
#[wasm_bindgen]
pub struct Preview {
    model: hyuu_core::morph::MorphModel,
    /// Base-mesh positions from the last `evaluate`, for fitting parts.
    last: RefCell<Vec<[f32; 3]>>,
    skin: OnceCell<Result<SkinBaker, String>>,
    eyes: OnceCell<Result<EyeBaker, String>>,
    /// Fantasy parts from the last `fantasyBuild`.
    fantasy: RefCell<hyuu_core::fantasy::FantasyBuild>,
    /// Garments from the last `evaluate`.
    dressed: RefCell<Dressed>,
    /// Imported garments by id (the part after `user:`).
    garments: RefCell<HashMap<String, Arc<GarmentFile>>>,
    /// The last baked garment textures: `(key@size, maps)`.
    maps: RefCell<Option<(String, GarmentMaps)>>,
}

/// Skin texture size used by the live preview.
const PREVIEW_SKIN_SIZE: u32 = 1024;

fn parse(spec_json: &str) -> Result<hyuu_core::ValidatedSpec, JsError> {
    CharacterSpec::from_json(spec_json).map(|(s, _)| s).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
impl Preview {
    /// Loads an asset pack (`.hyab` bytes).
    #[wasm_bindgen(constructor)]
    pub fn new(pack: &[u8]) -> Result<Preview, JsError> {
        let model = hyuu_core::morph::MorphModel::from_bytes(pack).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(Preview { model, last: RefCell::new(Vec::new()), skin: OnceCell::new(), eyes: OnceCell::new(), fantasy: RefCell::default(), dressed: RefCell::default(), garments: RefCell::default(), maps: RefCell::default() })
    }

    /// Number of render vertices (positions/normals arrays hold 3 floats each).
    #[wasm_bindgen(js_name = vertexCount)]
    pub fn vertex_count(&self) -> usize {
        self.model.pack().render.source_vertex.len()
    }

    /// UVs, 2 floats per render vertex.
    pub fn uvs(&self) -> Vec<f32> {
        self.model.pack().render.uvs.iter().flatten().copied().collect()
    }

    /// Triangle indices of one face group (for example `body`); empty if unknown.
    #[wasm_bindgen(js_name = groupIndices)]
    pub fn group_indices(&self, group: &str) -> Vec<u32> {
        self.model.group_indices(group).map(<[u32]>::to_vec).unwrap_or_default()
    }

    /// Where the base-mesh data came from and its licence.
    pub fn provenance(&self) -> String {
        self.model.pack().provenance.clone()
    }

    /// Builds the body for a validated character (JSON) and writes positions
    /// and normals into the given arrays (3 floats per render vertex).
    /// Also dresses it: shoe soles lift everything (see `clothingLift`).
    /// Returns the height scale used.
    pub fn evaluate(&self, spec_json: &str, positions: &mut [f32], normals: &mut [f32]) -> Result<f64, JsError> {
        let (spec, _) = CharacterSpec::from_json(spec_json).map_err(|e| JsError::new(&e.to_string()))?;
        let n = self.vertex_count() * 3;
        if positions.len() != n || normals.len() != n {
            return Err(JsError::new("positions and normals must hold 3 floats per render vertex"));
        }
        let mut e = self.model.evaluate(&spec);
        let garments = self.garments.borrow();
        let dressed = dress::dress(&self.model, spec.spec(), &e.positions, &|id| garments.get(id).cloned());
        dressed.lift_body(&mut e.positions);
        *self.dressed.borrow_mut() = dressed;
        self.model.render_positions(&e.positions, positions);
        self.model.render_normals(&e.positions, normals);
        *self.last.borrow_mut() = e.positions;
        Ok(e.height_scale)
    }

    /// Triangle indices of the skin left visible by the clothes from the last `evaluate`.
    #[wasm_bindgen(js_name = visibleIndices)]
    pub fn visible_indices(&self, spec_json: &str) -> Result<Vec<u32>, JsError> {
        let spec = parse(spec_json)?;
        let all: Vec<u32> = parts::body_groups(&spec).into_iter().filter_map(|g| self.model.group_indices(g)).flatten().copied().collect();
        Ok(self.dressed.borrow().visible(&all, &self.model.pack().render.source_vertex))
    }

    /// Garments built by the last `evaluate`, innermost first (JSON:
    /// `{ lift, missing, garments: [{name, layer, key, tint, roughness, sheen, metalness, cutout, double_sided}] }`).
    pub fn clothing(&self) -> String {
        let d = self.dressed.borrow();
        let list: Vec<serde_json::Value> = d
            .garments
            .iter()
            .map(|g| {
                let l = &g.look;
                serde_json::json!({ "name": g.name, "layer": g.layer, "key": l.key, "tint": l.tint, "roughness": l.roughness, "sheen": l.sheen, "metalness": l.metalness, "cutout": l.cutout, "double_sided": l.double_sided })
            })
            .collect();
        serde_json::json!({ "lift": d.lift, "missing": d.missing, "garments": list }).to_string()
    }

    #[wasm_bindgen(js_name = clothingPositions)]
    pub fn clothing_positions(&self, i: usize) -> Vec<f32> {
        self.dressed.borrow().garments.get(i).map(|m| m.positions.iter().flatten().copied().collect()).unwrap_or_default()
    }

    #[wasm_bindgen(js_name = clothingNormals)]
    pub fn clothing_normals(&self, i: usize) -> Vec<f32> {
        self.dressed.borrow().garments.get(i).map(|m| m.normals.iter().flatten().copied().collect()).unwrap_or_default()
    }

    #[wasm_bindgen(js_name = clothingUvs)]
    pub fn clothing_uvs(&self, i: usize) -> Vec<f32> {
        self.dressed.borrow().garments.get(i).map(|m| m.uvs.iter().flatten().copied().collect()).unwrap_or_default()
    }

    #[wasm_bindgen(js_name = clothingIndices)]
    pub fn clothing_indices(&self, i: usize) -> Vec<u32> {
        self.dressed.borrow().garments.get(i).map(|m| m.indices.clone()).unwrap_or_default()
    }

    /// PNG of one of a garment's textures (`which`: color, normal or orm); empty if it has none.
    #[wasm_bindgen(js_name = clothingMap)]
    pub fn clothing_map(&self, i: usize, which: &str, size: u32) -> Vec<u8> {
        let d = self.dressed.borrow();
        let Some(g) = d.garments.get(i) else { return Vec::new() };
        let size = size.clamp(16, 2048);
        let key = format!("{}@{size}", g.look.key);
        let mut cache = self.maps.borrow_mut();
        if cache.as_ref().is_none_or(|(k, _)| *k != key) {
            *cache = Some((key, dress::garment_maps(self.model.pack(), &g.look, size)));
        }
        let m = &cache.as_ref().unwrap().1;
        match which {
            "color" => &m.color,
            "normal" => &m.normal,
            _ => &m.orm,
        }
        .clone()
        .unwrap_or_default()
    }

    /// Makes an imported garment (`.hyuugarment` JSON) available as `user:<id>`. Returns its id.
    #[wasm_bindgen(js_name = registerGarment)]
    pub fn register_garment(&self, json: &str) -> Result<String, JsError> {
        let g = GarmentFile::from_json(json).map_err(|e| JsError::new(&e.to_string()))?;
        g.check(self.model.pack().positions.len()).map_err(|e| JsError::new(&e.to_string()))?;
        let id = g.id.clone();
        self.garments.borrow_mut().insert(id.clone(), Arc::new(g));
        Ok(id)
    }

    #[wasm_bindgen(js_name = forgetGarment)]
    pub fn forget_garment(&self, id: &str) {
        self.garments.borrow_mut().remove(id);
    }

    /// Binds a garment modelled around the current body (OBJ or GLB bytes).
    /// Returns JSON `{ garment, notes }`; `garment` is the `.hyuugarment` text.
    #[wasm_bindgen(js_name = bindGarment)]
    pub fn bind_garment(&self, bytes: &[u8], ext: &str, name: &str, layer: &str, footwear: bool) -> Result<String, JsError> {
        let layer = serde_json::from_value(serde_json::Value::String(layer.into())).map_err(|e| JsError::new(&e.to_string()))?;
        let mut body = self.last.borrow().clone();
        if body.is_empty() {
            return Err(JsError::new("call evaluate first"));
        }
        // Garments are modelled around the barefoot body.
        let lift = self.dressed.borrow().lift;
        for p in &mut body {
            p[1] -= lift;
        }
        let (file, notes) = garment::import(&self.model, &body, bytes, ext, name, layer, footwear).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(serde_json::json!({ "garment": file.to_json(), "notes": notes }).to_string())
    }

    /// Bust and underbust in cm, `[bust, underbust]`; empty if they can't be measured.
    #[wasm_bindgen(js_name = measureBust)]
    pub fn measure_bust(&self, spec_json: &str) -> Result<Vec<f32>, JsError> {
        let spec = parse(spec_json)?;
        let body = self.model.evaluate(&spec);
        Ok(self.model.measure_bust(&spec, &body.positions).map_or(Vec::new(), |m| vec![m.bust_cm, m.underbust_cm]))
    }

    /// The bust size value reaching a cup (`kind` "cup", value = bust-underbust
    /// difference in cm) or a bust circumference (`kind` "bust", cm).
    #[wasm_bindgen(js_name = bustSizeFor)]
    pub fn bust_size_for(&self, spec_json: &str, kind: &str, value: f32) -> Result<Option<f32>, JsError> {
        let spec = parse(spec_json)?;
        let target = match kind {
            "cup" => hyuu_core::morph::BustTarget::DifferenceCm(value),
            "bust" => hyuu_core::morph::BustTarget::BustCm(value),
            _ => return Err(JsError::new("kind must be \"cup\" or \"bust\"")),
        };
        Ok(self.model.bust_size_for(&spec, target))
    }

    /// Base-mesh face groups to draw (JSON array of names).
    #[wasm_bindgen(js_name = bodyGroups)]
    pub fn body_groups(&self, spec_json: &str) -> Result<String, JsError> {
        Ok(serde_json::to_string(&parts::body_groups(&parse(spec_json)?)).unwrap())
    }

    /// Every part in the pack (JSON array): kind, id, name, tags, material.
    pub fn parts(&self) -> String {
        let list: Vec<serde_json::Value> = self
            .model
            .pack()
            .parts
            .iter()
            .map(|p| serde_json::json!({ "kind": p.kind, "id": p.id, "name": p.name, "tags": p.tags, "vertexCount": p.render.source_vertex.len(), "material": p.material }))
            .collect();
        serde_json::to_string(&list).unwrap()
    }

    #[wasm_bindgen(js_name = partUvs)]
    pub fn part_uvs(&self, index: usize) -> Vec<f32> {
        self.model.pack().parts.get(index).map(|p| p.render.uvs.iter().flatten().copied().collect()).unwrap_or_default()
    }

    #[wasm_bindgen(js_name = partIndices)]
    pub fn part_indices(&self, index: usize) -> Vec<u32> {
        self.model.pack().parts.get(index).map(|p| p.render.indices.clone()).unwrap_or_default()
    }

    /// Indices (into `parts()`) of the parts this character shows, in drawing order.
    #[wasm_bindgen(js_name = selectedParts)]
    pub fn selected_parts(&self, spec_json: &str) -> Result<Vec<u32>, JsError> {
        let spec = parse(spec_json)?;
        let pack = self.model.pack();
        Ok(parts::selected_parts(pack, spec.spec())
            .into_iter()
            .filter_map(|p| pack.parts.iter().position(|q| std::ptr::eq(q, p)).map(|i| i as u32))
            .collect())
    }

    /// Style ids the character uses that the pack doesn't have (JSON array).
    #[wasm_bindgen(js_name = missingStyles)]
    pub fn missing_styles(&self, spec_json: &str) -> Result<String, JsError> {
        Ok(serde_json::to_string(&parts::missing_styles(self.model.pack(), parse(spec_json)?.spec())).unwrap())
    }

    /// Hair style choices per slot (JSON object: slot -> options).
    #[wasm_bindgen(js_name = styleOptions)]
    pub fn style_options(&self) -> String {
        let map: serde_json::Map<String, serde_json::Value> =
            parts::style_options(self.model.pack()).into_iter().map(|(slot, opts)| (slot.to_string(), serde_json::to_value(opts).unwrap())).collect();
        serde_json::Value::Object(map).to_string()
    }

    /// Fits a part onto the body from the last `evaluate` and writes its render positions and normals.
    #[wasm_bindgen(js_name = fitPart)]
    pub fn fit_part(&self, index: usize, positions: &mut [f32], normals: &mut [f32]) -> Result<(), JsError> {
        let part = self.model.pack().parts.get(index).ok_or_else(|| JsError::new("no such part"))?;
        let n = part.render.source_vertex.len() * 3;
        if positions.len() != n || normals.len() != n {
            return Err(JsError::new("arrays must hold 3 floats per part render vertex"));
        }
        let last = self.last.borrow();
        if last.is_empty() {
            return Err(JsError::new("call evaluate first"));
        }
        let mut fitted = parts::fit_part(part, &last);
        if part.kind == hyuu_core::assets::PartKind::Hair {
            self.dressed.borrow().tuck_hair(&mut fitted);
        }
        parts::render_positions(part, &fitted, positions);
        parts::render_normals(part, &fitted, normals);
        Ok(())
    }

    /// A texture's PNG bytes.
    #[wasm_bindgen(js_name = texturePng)]
    pub fn texture_png(&self, name: &str) -> Vec<u8> {
        self.model.pack().texture(name).map(|t| t.png.clone()).unwrap_or_default()
    }

    #[wasm_bindgen(js_name = skinSize)]
    pub fn skin_size(&self) -> u32 {
        PREVIEW_SKIN_SIZE
    }

    /// Builds the skin texture (RGBA, rows bottom-up) into `out` (skinSize² × 4 bytes).
    #[wasm_bindgen(js_name = bakeSkin)]
    pub fn bake_skin(&self, spec_json: &str, out: &mut [u8]) -> Result<(), JsError> {
        let spec = parse(spec_json)?;
        let baker = self.skin.get_or_init(|| SkinBaker::new(self.model.pack(), PREVIEW_SKIN_SIZE)).as_ref().map_err(|e| JsError::new(e))?;
        let img = baker.bake(spec.spec());
        if out.len() != img.rgba.len() {
            return Err(JsError::new("output buffer has the wrong size"));
        }
        img.write_bottom_up(out);
        Ok(())
    }

    /// Eye texture size `[width, height]`.
    #[wasm_bindgen(js_name = eyeSize)]
    pub fn eye_size(&self) -> Result<Vec<u32>, JsError> {
        let baker = self.eyes.get_or_init(|| EyeBaker::new(self.model.pack())).as_ref().map_err(|e| JsError::new(e))?;
        let img = baker.bake(&CharacterSpec::default());
        Ok(vec![img.width, img.height])
    }

    /// Builds the eye texture (RGBA, rows bottom-up) into `out`.
    #[wasm_bindgen(js_name = bakeEyes)]
    pub fn bake_eyes(&self, spec_json: &str, out: &mut [u8]) -> Result<(), JsError> {
        let spec = parse(spec_json)?;
        let baker = self.eyes.get_or_init(|| EyeBaker::new(self.model.pack())).as_ref().map_err(|e| JsError::new(e))?;
        let img = baker.bake(spec.spec());
        if out.len() != img.rgba.len() {
            return Err(JsError::new("output buffer has the wrong size"));
        }
        img.write_bottom_up(out);
        Ok(())
    }

    /// Builds the character's fantasy parts on the body from the last
    /// `evaluate`, and the beard. Returns a JSON array: `{name, color (sRGB),
    /// roughness, alpha, double_sided, texture: {key, mean, hair} | null}` per mesh; read each mesh with `fantasyPositions` and friends.
    #[wasm_bindgen(js_name = fantasyBuild)]
    pub fn fantasy_build(&self, spec_json: &str) -> Result<String, JsError> {
        let spec = parse(spec_json)?;
        let last = self.last.borrow();
        if last.is_empty() {
            return Err(JsError::new("call evaluate first"));
        }
        let b = hyuu_core::fantasy::build(&self.model, spec.spec(), &last);
        let list: Vec<serde_json::Value> =
            b.meshes.iter().map(|m| serde_json::json!({
                "name": m.name, "color": m.color, "roughness": m.roughness, "alpha": m.alpha, "double_sided": m.double_sided,
                "texture": m.texture.as_ref().map(|t| serde_json::json!({ "key": t.key, "mean": t.mean, "hair": t.hair })) })).collect();
        *self.fantasy.borrow_mut() = b;
        Ok(serde_json::to_string(&list).unwrap())
    }

    #[wasm_bindgen(js_name = fantasyPositions)]
    pub fn fantasy_positions(&self, i: usize) -> Vec<f32> {
        self.fantasy.borrow().meshes.get(i).map(|m| m.positions.iter().flatten().copied().collect()).unwrap_or_default()
    }

    #[wasm_bindgen(js_name = fantasyNormals)]
    pub fn fantasy_normals(&self, i: usize) -> Vec<f32> {
        self.fantasy.borrow().meshes.get(i).map(|m| m.normals.iter().flatten().copied().collect()).unwrap_or_default()
    }

    #[wasm_bindgen(js_name = fantasyUvs)]
    pub fn fantasy_uvs(&self, i: usize) -> Vec<f32> {
        self.fantasy.borrow().meshes.get(i).map(|m| m.uvs.iter().flatten().copied().collect()).unwrap_or_default()
    }

    #[wasm_bindgen(js_name = fantasyIndices)]
    pub fn fantasy_indices(&self, i: usize) -> Vec<u32> {
        self.fantasy.borrow().meshes.get(i).map(|m| m.indices.clone()).unwrap_or_default()
    }

    /// PNG (grey + alpha) multiplied with the part's colour; empty if it has none.
    #[wasm_bindgen(js_name = fantasyTexture)]
    pub fn fantasy_texture(&self, i: usize) -> Vec<u8> {
        let b = self.fantasy.borrow();
        b.meshes.get(i).and_then(|m| m.texture.as_ref()).map(|t| hyuu_core::surface::encode_png(&t.image, true)).unwrap_or_default()
    }

    /// A randomized character (validated JSON) from a character and
    /// randomize options (JSON, see `hyuu_core::random::RandomizeOptions`).
    /// `presets_json`: the user's and packs' presets to draw from as well (JSON array).
    pub fn randomize(&self, spec_json: &str, options_json: &str, presets_json: &str) -> Result<String, JsError> {
        let spec = parse(spec_json)?;
        let opts: hyuu_core::random::RandomizeOptions = serde_json::from_str(options_json).map_err(|e| JsError::new(&e.to_string()))?;
        let mut presets = hyuu_core::library::builtin_presets();
        presets.extend(serde_json::from_str::<Vec<Preset>>(presets_json).map_err(|e| JsError::new(&e.to_string()))?);
        let out = hyuu_core::random::randomize(spec.spec(), &opts, Some(self.model.pack()), &presets);
        let (v, _) = out.validate().map_err(|e| JsError::new(&e.to_string()))?;
        Ok(serde_json::to_string(v.spec()).unwrap())
    }

    /// Linear RGB multiplier for a hair-tinted material.
    #[wasm_bindgen(js_name = hairTint)]
    pub fn hair_tint(&self, spec_json: &str, tint_mean: f32, eyelashes: bool) -> Result<Vec<f32>, JsError> {
        Ok(hyuu_core::surface::hair_tint(parse(spec_json)?.spec(), tint_mean, eyelashes).to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_reports_notes_and_errors() {
        let out: serde_json::Value =
            serde_json::from_str(&validate_spec(r#"{ "global": { "age_years": 10 }, "privates": { "enabled": true } }"#)).unwrap();
        assert_eq!(out["ok"], true);
        assert_eq!(out["spec"]["privates"]["enabled"], false);
        assert!(out["notes"][0].as_str().unwrap().contains("adult"));

        let out: serde_json::Value = serde_json::from_str(&validate_spec(r#"{ "global": { "height_cm": 0.5 } }"#)).unwrap();
        assert_eq!(out["ok"], false);
        assert!(out["error"].as_str().unwrap().contains("height_cm"));
    }

    #[test]
    fn height_helpers() {
        assert_eq!(parse_height("5'9\"", "cm"), "{\"cm\":175.26}");
        assert!(parse_height("abc", "cm").contains("error"));
        assert_eq!(format_height(175.26, "ft_in"), "5 ft 9 in");
    }
}
