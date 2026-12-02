//! Windows artifact selection isolated from both UI and scientific/application rules.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
pub fn migrate_workspace(host: &Path, workspace: &Path) -> Result<serde_json::Value, String> {
    use std::os::windows::process::CommandExt;
    let output = std::process::Command::new(host)
        .args(["--migrate-workspace", "--workspace"])
        .arg(workspace)
        .creation_flags(0x08000000)
        .output()
        .map_err(|_| "Migration runtime launch failed.")?;
    if !output.status.success() {
        return Err("Migration refused. Ensure the runtime is stopped, schema is supported and the workspace is exclusively owned; original backups are retained.".into());
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "Invalid migration receipt.".into())
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Release,
    Debug,
}
impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::Debug => "debug",
        }
    }
}
pub fn development_host(mode: Mode) -> Result<PathBuf, String> {
    resolve_at(Path::new("unused"), mode, true, &workspace())
}
pub fn resolve(mode: Mode) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|_| "Application executable unavailable.")?;
    resolve_at(&exe, mode, cfg!(debug_assertions), &workspace())
}
fn workspace() -> PathBuf {
    let current = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    current
        .ancestors()
        .find(|p| p.join("src-tauri/Cargo.toml").is_file() && p.join("package.json").is_file())
        .unwrap_or(&current)
        .join("src-tauri")
}
pub fn resolve_at(
    exe: &Path,
    mode: Mode,
    development: bool,
    workspace: &Path,
) -> Result<PathBuf, String> {
    if development {
        let root = workspace
            .parent()
            .ok_or("Invalid development workspace")?
            .join("target/release-package");
        let manifest = std::fs::read(root.join(format!("{}.json", mode.name()))).map_err(|_| {
            format!(
                "{} host unavailable. Rebuild its immutable artifact.",
                mode.name()
            )
        })?;
        let v: serde_json::Value =
            serde_json::from_slice(&manifest).map_err(|_| "Invalid host artifact manifest.")?;
        let hash = v["identities"]["tournamentai-science-host.exe"]
            .as_str()
            .filter(|s| tournamentai_science_host::package::valid_digest(s))
            .ok_or("Invalid host artifact identity.")?;
        if v["profile"] != mode.name() {
            return Err("Host artifact profile mismatch".into());
        }
        let path = PathBuf::from(
            v["directory"]
                .as_str()
                .ok_or("Host artifact directory unavailable")?,
        )
        .join("tournamentai-science-host.exe");
        crate::paths::no_reparse(&path).map_err(|_| "Unsafe host artifact location.")?;
        if tournamentai_science_host::digest(
            &std::fs::read(&path).map_err(|_| "Host artifact unavailable.")?,
        ) != hash
        {
            return Err("Host artifact checksum failed. Rebuild it.".into());
        }
        Ok(path)
    } else {
        let path = exe.with_file_name(if mode == Mode::Release {
            "tournamentai-science-host.exe"
        } else {
            "tournamentai-science-host-debug.exe"
        });
        if !path.is_file() {
            return Err(if mode == Mode::Debug {
                "Debug host is optional and is not included in normal packages."
            } else {
                "Optimized scientific sidecar is missing. Rebuild or repair the desktop package."
            }
            .into());
        }
        Ok(path)
    }
}
