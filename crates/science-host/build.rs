fn main() {
    for key in ["PROFILE", "OPT_LEVEL"] {
        println!("cargo:rustc-env=HOST_{key}={}", std::env::var(key).unwrap());
    }
    // Compile an explicit source allowlist into the runtime. Never walk the user
    // workspace, environment, fixtures directory, credentials or build outputs.
    use std::{fmt::Write, path::Path, process::Command};
    let here = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = here.parent().unwrap().parent().unwrap();
    fn walk(root: &Path, dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for item in std::fs::read_dir(dir).unwrap() {
            let path = item.unwrap().path();
            if path.is_symlink() {
                panic!("implementation source must not be a symlink");
            }
            if path.is_dir() {
                walk(root, &path, out);
            } else if matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("rs" | "sql")
            ) {
                assert!(path.starts_with(root));
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    for name in [
        "science-host",
        "file-acquisition",
        "execution-control",
        "exhibition-v1",
        "micro-league-v2",
        "felt-v1",
        "random-v1",
        "weights-v1",
        "initialization-v1",
        "gen0-v2",
        "tennis-v8",
        "tennis-v9",
        "reproduction-v2",
    ] {
        let dir = root.join("crates").join(name);
        walk(root, &dir.join("src"), &mut files);
        for name in ["Cargo.toml", "Cargo.lock", "build.rs"] {
            let path = dir.join(name);
            if path.is_file() {
                files.push(path);
            }
        }
    }
    // These public synthetic files are production include_str! inputs, never
    // the private natural-rally fixture or arbitrary test data.
    for name in [
        "micro-v2-1-cycle.json",
        "micro-v2-3-cycles.json",
        "micro-v2-diverse-3-cycles.json",
    ] {
        files.push(root.join("tests/reference-fixtures").join(name));
    }
    files.sort();
    files.dedup();
    let mut generated = String::from("pub const SOURCES: &[(&str, &[u8])] = &[\n");
    for path in files {
        println!("cargo:rerun-if-changed={}", path.display());
        writeln!(
            generated,
            "({:?}, include_bytes!({:?})),",
            path.strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/"),
            path.to_str().unwrap()
        )
        .unwrap();
    }
    generated.push_str("];\n");
    let prep = root.join("target/preparation/manifest.json");
    println!("cargo:rerun-if-changed={}", prep.display());
    let prep_manifest = std::fs::read_to_string(&prep).unwrap_or_else(|_| "null".into());
    writeln!(
        generated,
        "pub const PREPARATION_MANIFEST: &str = {:?};",
        prep_manifest
    )
    .unwrap();
    let rustc = Command::new(std::env::var_os("RUSTC").unwrap())
        .arg("-Vv")
        .output()
        .unwrap();
    writeln!(
        generated,
        "pub const RUSTC: &str = {:?};",
        String::from_utf8(rustc.stdout).unwrap()
    )
    .unwrap();
    writeln!(
        generated,
        "pub const TARGET: &str = {:?};",
        std::env::var("TARGET").unwrap()
    )
    .unwrap();
    println!("cargo:rerun-if-env-changed=TOURNAMENTAI_SOURCE_REVISION");
    let revision = std::env::var("TOURNAMENTAI_SOURCE_REVISION")
        .ok()
        .or_else(|| {
            Command::new("git")
                .args(["rev-parse", "HEAD"])
                .current_dir(root)
                .output()
                .ok()
                .filter(|r| r.status.success())
                .map(|r| String::from_utf8_lossy(&r.stdout).trim().to_string())
        });
    writeln!(
        generated,
        "pub const SOURCE_REVISION: Option<&str> = {:?};",
        revision.as_deref()
    )
    .unwrap();
    std::fs::write(
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap())
            .join("implementation_sources.rs"),
        generated,
    )
    .unwrap();
}
