//! HYUUMANOIDO core.
//!
//! Everything that decides what a character *is* lives here, so the live preview
//! (this crate compiled to WASM) and the exporters (this crate compiled natively)
//! can never disagree.
//!
//! The one way to get a character the rest of the program will accept is
//! [`spec::CharacterSpec::validate`], which returns a [`constraints::ValidatedSpec`].
//! Validation rejects bad input and then applies the hard constraints (see
//! [`constraints`]), such as the rule that privates only exist on adult bodies.

pub mod assets;
pub mod beard;
pub mod catalog;
pub mod clothing;
pub mod color;
pub mod constraints;
pub mod decals;
pub mod dress;
pub mod fabric;
pub mod fantasy;
pub mod garment;
pub mod library;
pub mod measure;
pub mod mesh;
pub mod morph;
pub mod parts;
pub mod rig;
pub mod posture;
pub mod preset;
pub mod procedural;
pub mod random;
pub mod spec;
pub mod style;
pub mod surface;
pub mod units;
pub(crate) mod vecmath;
pub mod wings;

pub use constraints::{Adjustment, ValidatedSpec};
pub use spec::{CharacterSpec, SpecError};

/// Files saved by some Windows editors start with a UTF-8 byte-order mark,
/// which JSON parsers reject.
pub(crate) fn strip_bom(s: &str) -> &str {
    s.strip_prefix('\u{feff}').unwrap_or(s)
}

/// The JSON Schemas for every file format, as `(file name, pretty JSON)`.
/// Written to `schemas/` by the `gen-schemas` binary.
pub fn schemas() -> Vec<(&'static str, String)> {
    let pretty = |s: schemars::Schema| serde_json::to_string_pretty(&s).expect("schema serializes") + "\n";
    vec![
        ("character.schema.json", pretty(schemars::schema_for!(spec::CharacterSpec))),
        ("preset.schema.json", pretty(schemars::schema_for!(preset::Preset))),
        ("pack.schema.json", pretty(schemars::schema_for!(preset::PackManifest))),
        ("garment.schema.json", pretty(schemars::schema_for!(garment::GarmentFile))),
    ]
}

#[cfg(test)]
mod tests {
    /// The committed schemas must match the Rust types.
    #[test]
    fn committed_schemas_are_up_to_date() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas");
        for (file, json) in super::schemas() {
            let on_disk = std::fs::read_to_string(dir.join(file)).unwrap_or_default().replace("\r\n", "\n");
            assert!(
                on_disk == json,
                "schemas/{file} is out of date; run: cargo run -p hyuu-core --bin gen-schemas"
            );
        }
    }
}
