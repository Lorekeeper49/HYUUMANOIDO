//! Exporters. Phase 1 holds only the format list and Blender detection; the
//! writers arrive in phase 5 (see docs/PLAN.md).

pub mod blender;

use hyuu_core::spec::ExportFormat;

/// File extension for each format.
pub fn extension(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Glb => "glb",
        ExportFormat::Gltf => "gltf",
        ExportFormat::Obj => "obj",
        ExportFormat::Usd => "usda",
        ExportFormat::Vrm => "vrm",
        ExportFormat::Fbx => "fbx",
        ExportFormat::Blend => "blend",
    }
}

/// Formats written through the headless Blender bridge.
pub fn needs_blender(format: ExportFormat) -> bool {
    matches!(format, ExportFormat::Fbx | ExportFormat::Blend)
}
