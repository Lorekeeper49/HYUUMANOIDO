//! Writes the JSON Schemas for `.hyuu`, `.hyuupreset`, `.hyuugarment` and pack manifests into
//! `schemas/`. Pack authors can point their editor at these for autocomplete.
//!
//! Run after changing the spec types:  cargo run -p hyuu-core --bin gen-schemas

use std::path::Path;

fn main() {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas");
    std::fs::create_dir_all(&out).expect("create schemas dir");
    for (file, json) in hyuu_core::schemas() {
        let path = out.join(file);
        std::fs::write(&path, json).expect("write schema");
        println!("wrote {}", path.display());
    }
}
