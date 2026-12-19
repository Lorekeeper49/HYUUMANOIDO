//! WebAssembly bindings used by the app's UI and live preview.
//!
//! Everything crosses the boundary as JSON strings, so the UI never holds a
//! character that hasn't been through `hyuu-core` validation.

use hyuu_core::preset::{apply_preset, Preset, Side};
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

/// The live preview model: a loaded asset pack that turns a character into
/// vertex positions and normals for the viewport.
#[wasm_bindgen]
pub struct Preview {
    model: hyuu_core::morph::MorphModel,
}

#[wasm_bindgen]
impl Preview {
    /// Loads an asset pack (`.hyab` bytes).
    #[wasm_bindgen(constructor)]
    pub fn new(pack: &[u8]) -> Result<Preview, JsError> {
        let model = hyuu_core::morph::MorphModel::from_bytes(pack).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(Preview { model })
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
    /// Returns the height scale used.
    pub fn evaluate(&self, spec_json: &str, positions: &mut [f32], normals: &mut [f32]) -> Result<f64, JsError> {
        let (spec, _) = CharacterSpec::from_json(spec_json).map_err(|e| JsError::new(&e.to_string()))?;
        let n = self.vertex_count() * 3;
        if positions.len() != n || normals.len() != n {
            return Err(JsError::new("positions and normals must hold 3 floats per render vertex"));
        }
        let e = self.model.evaluate(&spec);
        self.model.render_positions(&e.positions, positions);
        self.model.render_normals(&e.positions, normals);
        Ok(e.height_scale)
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

        let out: serde_json::Value = serde_json::from_str(&validate_spec(r#"{ "global": { "height_cm": 1 } }"#)).unwrap();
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
