//! Finds a Blender install for the FBX/.blend bridge.

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlenderInstall {
    pub exe: PathBuf,
    /// For example `4.5.1`.
    pub version: String,
}

/// Looks for Blender: `HYUU_BLENDER` env var, then `PATH`, then the usual
/// install folders. Returns the newest one found that runs.
pub fn find_blender() -> Option<BlenderInstall> {
    candidates().into_iter().filter_map(|exe| probe(&exe)).max_by(|a, b| cmp_versions(&a.version, &b.version))
}

fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("HYUU_BLENDER") {
        out.push(PathBuf::from(p));
    }
    let exe_name = if cfg!(windows) { "blender.exe" } else { "blender" };
    if let Some(path) = std::env::var_os("PATH") {
        out.extend(std::env::split_paths(&path).map(|d| d.join(exe_name)));
    }
    if cfg!(windows) {
        for root in [std::env::var_os("ProgramFiles"), std::env::var_os("ProgramFiles(x86)")].into_iter().flatten() {
            let foundation = Path::new(&root).join("Blender Foundation");
            if let Ok(entries) = std::fs::read_dir(&foundation) {
                out.extend(entries.flatten().map(|e| e.path().join("blender.exe")));
            }
        }
        // Steam installs.
        if let Some(pf86) = std::env::var_os("ProgramFiles(x86)") {
            out.push(Path::new(&pf86).join("Steam/steamapps/common/Blender/blender.exe"));
        }
    } else if cfg!(target_os = "macos") {
        out.push(PathBuf::from("/Applications/Blender.app/Contents/MacOS/Blender"));
    } else {
        out.extend(["/usr/bin/blender", "/snap/bin/blender", "/usr/local/bin/blender"].map(PathBuf::from));
    }
    out.retain(|p| p.is_file());
    out.dedup();
    out
}

fn probe(exe: &Path) -> Option<BlenderInstall> {
    let out = Command::new(exe).args(["--background", "--factory-startup", "--version"]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let version = parse_version(&text)?;
    Some(BlenderInstall { exe: exe.to_path_buf(), version })
}

/// Pulls `4.5.1` out of Blender's `--version` output (`Blender 4.5.1 LTS ...`).
pub fn parse_version(output: &str) -> Option<String> {
    output.lines().find_map(|l| {
        let rest = l.trim().strip_prefix("Blender ")?;
        let v = rest.split_whitespace().next()?;
        v.chars().next()?.is_ascii_digit().then(|| v.to_string())
    })
}

/// One conversion for the bridge: a GLB in, an FBX or .blend out.
#[derive(Debug, Clone, serde::Serialize)]
pub struct BridgeJob {
    pub glb: PathBuf,
    pub out: PathBuf,
    /// `fbx` or `blend`.
    pub format: &'static str,
    /// DirectX-convention normal maps by material name (FBX for Unreal).
    pub normal_dx: std::collections::BTreeMap<String, PathBuf>,
    /// Toon styles: how to set up cel shading and the outline.
    pub toon: Option<ToonSettings>,
}

/// Toon shading for the bridge (from the character's style look).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ToonSettings {
    /// Brightness of the shadow step, 0..1.
    pub shadow_tone: f32,
    /// Softness of the light/shadow edge, 0..1.
    pub shadow_softness: f32,
    /// Outline width in metres (0 = none).
    pub outline_m: f32,
    /// Linear RGB.
    pub outline_color: [f32; 3],
}

impl ToonSettings {
    /// `None` unless the look is toon.
    pub fn from_look(look: &hyuu_core::style::ResolvedLook, height_m: f32) -> Option<ToonSettings> {
        look.toon.then(|| ToonSettings {
            shadow_tone: look.shadow_tone,
            shadow_softness: look.shadow_softness,
            outline_m: look.outline_mm / 1000.0 * (height_m / 1.7),
            outline_color: look.outline_color.map(hyuu_core::surface::srgb_to_linear),
        })
    }
}

const BRIDGE_SCRIPT: &str = include_str!("blender_bridge.py");

/// Runs Blender headless on the jobs (and re-imports `check` files, for
/// tests). Returns the script's per-file report.
pub fn run_bridge(blender: &BlenderInstall, jobs: &[BridgeJob], check: &[PathBuf], work: &Path) -> Result<Vec<serde_json::Value>, String> {
    run_script(blender, serde_json::json!({ "jobs": jobs, "check": check }), work)
}

/// Converts an FBX model to GLB bytes (for importing garments).
pub fn fbx_to_glb(blender: &BlenderInstall, fbx: &Path) -> Result<Vec<u8>, String> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let work = std::env::temp_dir().join(format!("hyuumanoido-import-{}-{n}", std::process::id()));
    let out = work.join("garment.glb");
    let result = run_script(blender, serde_json::json!({ "convert": [{ "src": fbx, "out": out }] }), &work).and_then(|r| match r.first() {
        Some(r) if r["ok"] == true => std::fs::read(&out).map_err(|e| e.to_string()),
        Some(r) => Err(format!("Blender couldn't read this FBX: {}", r["error"].as_str().unwrap_or("unknown problem"))),
        None => Err("Blender gave no result".into()),
    });
    let _ = std::fs::remove_dir_all(&work);
    result
}

fn run_script(blender: &BlenderInstall, job: serde_json::Value, work: &Path) -> Result<Vec<serde_json::Value>, String> {
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let script = work.join("hyuu_blender_bridge.py");
    std::fs::write(&script, BRIDGE_SCRIPT).map_err(|e| e.to_string())?;
    let job_file = work.join("hyuu_blender_job.json");
    std::fs::write(&job_file, serde_json::to_vec(&job).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let out = Command::new(&blender.exe)
        .args(["--background", "--factory-startup", "--python"])
        .arg(&script)
        .arg("--")
        .arg(&job_file)
        .output()
        .map_err(|e| format!("could not start Blender: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = stdout.lines().find_map(|l| l.strip_prefix("HYUU_RESULT ")).ok_or_else(|| {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = err.lines().chain(stdout.lines()).rev().take(12).collect();
        format!("Blender didn't finish the conversion:\n{}", tail.into_iter().rev().collect::<Vec<_>>().join("\n"))
    })?;
    serde_json::from_str(line).map_err(|e| format!("bad report from Blender: {e}"))
}

fn cmp_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let nums = |s: &str| s.split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    nums(a).cmp(&nums(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_version_lines() {
        assert_eq!(parse_version("Blender 4.5.1 LTS\n\tbuild date: ...").as_deref(), Some("4.5.1"));
        assert_eq!(parse_version("Read prefs...\nBlender 5.0.0\n").as_deref(), Some("5.0.0"));
        assert_eq!(parse_version("nothing here"), None);
        assert_eq!(cmp_versions("4.10.0", "4.9.2"), std::cmp::Ordering::Greater);
    }

    /// Checks this machine's Blender install. Ignored by default because it
    /// needs Blender; run with: cargo test -p hyuu-export -- --ignored --nocapture
    #[test]
    #[ignore]
    fn finds_installed_blender() {
        let b = find_blender().expect("Blender not found");
        println!("found Blender {} at {}", b.version, b.exe.display());
    }
}
