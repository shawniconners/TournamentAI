#![cfg(windows)]
use serde_json::json;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tournamentai_science_host::{
    archive::{Archive, SCHEMA},
    core::{Host, Phase},
    nonce, resources,
};

fn location() -> PathBuf {
    std::env::temp_dir().join(format!("TournamentAI-phase5a-{}", nonce().unwrap()))
}
fn assert_owner_dacl(path: &std::path::Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{
                ConvertSecurityDescriptorToStringSecurityDescriptorW, GetNamedSecurityInfoW,
                SE_FILE_OBJECT,
            },
            DACL_SECURITY_INFORMATION,
        },
    };
    let mut name: Vec<u16> = std::fs::canonicalize(path)
        .unwrap()
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    unsafe {
        let mut sd = std::ptr::null_mut();
        assert_eq!(
            GetNamedSecurityInfoW(
                name.as_mut_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut sd
            ),
            0
        );
        let mut text = std::ptr::null_mut();
        assert_ne!(
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                sd,
                1,
                DACL_SECURITY_INFORMATION,
                &mut text,
                std::ptr::null_mut()
            ),
            0
        );
        let mut n = 0;
        while *text.add(n) != 0 {
            n += 1;
        }
        let sddl = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        LocalFree(text.cast());
        LocalFree(sd);
        let endpoint = tournamentai_science_host::windows::Endpoint::current_user().unwrap();
        let sid = endpoint.name.rsplit(".v1.").next().unwrap();
        assert_eq!(sddl, format!("D:P(A;OICI;FA;;;{sid})"));
    }
}

#[test]
fn resident_does_not_expire_and_owner_shutdown_refuses_work() {
    for resident in [false, true] {
        let host = Host::with_residency(None, resident).unwrap();
        for phase in [
            Phase::Idle,
            Phase::Ready,
            Phase::Stopped,
            Phase::Failed,
            Phase::Completed,
        ] {
            {
                let mut s = host.state.lock().unwrap();
                s.phase = phase;
                s.since = Instant::now() - Duration::from_secs(1860);
                s.terminal = Some(s.since);
            }
            assert_eq!(host.expired(), !resident);
        }
    }
    let host = Host::with_residency(None, true).unwrap();
    assert_eq!(host.owner_shutdown("wrong"), Err("instance_mismatch"));
    {
        let mut s = host.state.lock().unwrap();
        s.phase = Phase::Ready;
    }
    assert_eq!(host.owner_shutdown(&host.instance), Err("runtime_busy"));
    {
        let mut s = host.state.lock().unwrap();
        s.phase = Phase::Idle;
    }
    host.owner_shutdown(&host.instance).unwrap();
    assert!(host.reserve("late", 1, &"a".repeat(64)).is_err());
}

#[test]
fn process_measurement_has_correct_units_and_no_progress_inference() {
    let before = resources::process_cpu().unwrap();
    let started = Instant::now();
    let mut value = 1u64;
    while started.elapsed() < Duration::from_millis(150) {
        value = std::hint::black_box(value.wrapping_mul(1664525).wrapping_add(1013904223));
    }
    let sample = resources::measurement(150);
    let after = resources::process_cpu().unwrap();
    let measured = sample["cpuTotal100ns"].as_u64().unwrap();
    assert!(measured >= before.0 + before.1 && measured <= after.0 + after.1);
    assert!(after.0 + after.1 > before.0 + before.1);
    assert_eq!(sample["cpuAccountingUnitNanoseconds"], 100);
    assert_eq!(sample["strictScientificCpuLimit"], false);
    assert_eq!(sample["perAttemptCpuAvailable"], false);
}

#[test]
fn long_local_workspace_preserves_verifies_exports_and_restores_implementations() {
    let area = location();
    let root = area
        .join("研究-data-".to_string() + &"x".repeat(90))
        .join("y".repeat(100))
        .join("research");
    assert!(root.to_string_lossy().len() > 260);
    let archive = Archive::open(root.clone()).unwrap_or_else(|error| {
        let diagnostics = rusqlite::Connection::open_with_flags_and_vfs(
            root.join("catalog.sqlite"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_CREATE,
            "win32-longpath",
        );
        panic!(
            "{error}; long-path SQLite diagnostics: {:?}",
            diagnostics.err()
        );
    });
    let preserved = archive.preserve_implementation().unwrap();
    assert_owner_dacl(&root);
    let id = preserved["implementationId"].as_str().unwrap();
    assert_eq!(archive.preserve_implementation().unwrap(), preserved);
    let manifest = archive.implementation(id).unwrap();
    assert_eq!(
        manifest["descriptor"]["thirdPartyDependencySourcesIncluded"],
        false
    );
    assert!(manifest["files"].as_array().unwrap().iter().all(|f| {
        let p = f["path"].as_str().unwrap();
        p.starts_with("source/crates/")
            || p.starts_with("source/tests/reference-fixtures/micro-v2-")
            || p == "runtime/tournamentai-science-host.exe"
    }));
    let destination = area.join("export");
    let exported = archive
        .export_implementation("export", id, &destination)
        .unwrap();
    assert_eq!(
        archive
            .export_implementation("export", id, &destination)
            .unwrap(),
        exported
    );
    assert_eq!(exported["executed"], false);
    assert!(!destination.join(".incomplete").exists());
    assert_eq!(
        tournamentai_science_host::digest(
            &std::fs::read(destination.join("runtime/tournamentai-science-host.exe")).unwrap()
        ),
        manifest["files"][0]["sha256"]
    );
    assert!(destination
        .join("source/crates/science-host/Cargo.lock")
        .is_file());
    assert_eq!(archive.verify().unwrap()["complete"], true);
    let backup = area.join("backup");
    archive.backup("backup", &backup).unwrap();
    let restored = area.join("restored");
    archive.restore("restore", &backup, &restored).unwrap();
    drop(archive);
    let archive = Archive::open(restored).unwrap();
    assert_eq!(archive.implementation(id).unwrap(), manifest);
    assert_eq!(archive.verify().unwrap()["complete"], true);
}

#[test]
fn unsupported_layout_is_rejected_before_creation() {
    let area = location();
    let root = area.join("x".repeat(201)).join("research");
    assert!(matches!(Archive::open(root),Err(e) if e.starts_with("workspace_layout_unsupported")));
    assert!(!area.exists());
    assert!(Archive::open(PathBuf::from(r"\\server\share\research")).is_err());
}
#[test]
fn workspace_root_budget_is_supported_at_boundary_and_refused_beyond_it() {
    let mut root = location();
    while root.to_string_lossy().encode_utf16().count() < 700 {
        root = root.join("a".repeat(90));
    }
    let remaining = 800 - root.to_string_lossy().encode_utf16().count() - 1;
    root = root.join("b".repeat(remaining));
    assert_eq!(root.to_string_lossy().encode_utf16().count(), 800);
    let archive = Archive::open(root.clone()).unwrap();
    assert_eq!(archive.info()["catalogSchema"], SCHEMA);
    drop(archive);
    let too_long = root.join("c");
    assert!(
        matches!(Archive::open(too_long.clone()),Err(e) if e.starts_with("workspace_layout_unsupported"))
    );
    assert!(!too_long.exists());
}
#[test]
fn damaged_implementation_refuses_reuse_and_failed_export_is_durable() {
    let root = location();
    let archive = Archive::open(root.clone()).unwrap();
    let receipt = archive.preserve_implementation().unwrap();
    let id = receipt["implementationId"].as_str().unwrap();
    let manifest = archive.implementation(id).unwrap();
    let hash = manifest["files"][0]["chunks"][0]["hash"].as_str().unwrap();
    let path = root.join("artifacts").join(&hash[..2]).join(hash);
    let original = std::fs::read(&path).unwrap();
    std::fs::write(&path, b"damaged").unwrap();
    assert_eq!(archive.preserve_implementation(), Err("artifact_corrupt"));
    let partial = location();
    assert_eq!(
        archive.export_implementation("failed-export", id, &partial),
        Err("artifact_corrupt")
    );
    assert!(partial.join(".incomplete").is_file());
    assert_eq!(
        archive
            .operation("implementation-export:failed-export")
            .unwrap()["state"],
        "failed"
    );
    std::fs::write(path, original).unwrap();
    assert_eq!(
        archive.export_implementation("failed-export", id, &partial),
        Err("maintenance_interrupted_use_new_request")
    );
    assert_eq!(
        archive
            .export_implementation("explicit-retry", id, &location())
            .unwrap()["complete"],
        true
    );
}

fn old_catalog(schema: u32) -> PathBuf {
    let root = location();
    std::fs::create_dir_all(&root).unwrap();
    let db = rusqlite::Connection::open(root.join("catalog.sqlite")).unwrap();
    db.execute_batch(include_str!("../src/archive/schema.sql"))
        .unwrap();
    if schema == 2 {
        db.execute_batch(include_str!("../src/archive/schema2.sql"))
            .unwrap();
    }
    let id = nonce().unwrap();
    db.execute("INSERT INTO workspace VALUES(?1,0)", [&id])
        .unwrap();
    drop(db);
    std::fs::write(
        root.join("workspace.json"),
        serde_json::to_vec(
            &json!({"workspaceFormat":1,"artifactFormat":1,"catalogSchema":schema,"id":id}),
        )
        .unwrap(),
    )
    .unwrap();
    root
}
#[test]
fn explicit_schema1_and_schema2_migrations_backup_and_recover() {
    for schema in [1, 2] {
        let root = old_catalog(schema);
        let old = std::fs::read(root.join("workspace.json")).unwrap();
        assert!(matches!(
            Archive::open(root.clone()),
            Err("storage_migration_required")
        ));
        let receipt = Archive::migrate(root.clone()).unwrap();
        assert_eq!(receipt["migratedFrom"], schema);
        assert_eq!(receipt["catalogSchema"], SCHEMA);
        let backup = PathBuf::from(receipt["backup"].as_str().unwrap());
        assert_eq!(std::fs::read(backup.join("workspace.json")).unwrap(), old);
        std::fs::write(root.join("workspace.json"), old).unwrap();
        let archive = Archive::open(root.clone()).unwrap();
        assert_eq!(archive.info()["catalogSchema"], SCHEMA);
        drop(archive);
        assert_eq!(Archive::migrate(root).unwrap()["alreadyCurrent"], true);
    }
}

#[test]
#[cfg(feature = "durability-test")]
fn migration_failure_rolls_back_or_recovers_committed_catalog() {
    for point in ["before_commit", "after_commit"] {
        let root = old_catalog(2);
        std::fs::write(root.join("schema3-migration.json"), b"{torn").unwrap();
        let header = std::fs::read(root.join("workspace.json")).unwrap();
        assert_eq!(
            Archive::migrate_with_fault(root.clone(), Some(point)),
            Err("injected_migration_failure")
        );
        assert_eq!(std::fs::read(root.join("workspace.json")).unwrap(), header);
        let db = rusqlite::Connection::open(root.join("catalog.sqlite")).unwrap();
        let schema: u32 = db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        drop(db);
        assert_eq!(schema, if point == "before_commit" { 2 } else { SCHEMA });
        Archive::migrate(root).unwrap();
    }
}
