//! Owner operational intent. Never scientific authority, identity or archive data.
use crate::archive_platform as platform;
use serde::{Deserialize, Serialize};
use std::{fs::File, io::Write, path::PathBuf};

pub const VERSION: u32 = 2;
// JSON exact integer and native index representation, not a computational ceiling.
pub const MAX_WORKER_VALUE: usize = if usize::BITS > 32 {
    9_007_199_254_740_991u64 as usize
} else {
    usize::MAX
};
pub const MAX_REVISION: u64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub version: u32,
    pub revision: u64,
    pub computational_workers: usize,
    pub paused: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn root() -> PathBuf {
        std::env::temp_dir().join(format!("TournamentAI-8d-owner-{}", crate::nonce().unwrap()))
    }
    #[test]
    fn phase8d_pause_survives_clean_and_unclean_restarts() {
        let root = root();
        let (store, mut settings) = Store::open(root.clone(), "test", 8).unwrap();
        assert!(settings.paused);
        settings.paused = false;
        store.persist(&settings).unwrap();
        store.clean_exit().unwrap();
        drop(store);
        let (store, settings) = Store::open(root.clone(), "test", 8).unwrap();
        assert!(!settings.paused);
        drop(store);
        let (store, settings) = Store::open(root.clone(), "test", 8).unwrap();
        assert!(settings.paused);
        assert_eq!(store.recovery, Some("unclean_exit"));
        store.clean_exit().unwrap();
        drop(store);
        let (store, settings) = Store::open(root, "test", 8).unwrap();
        assert!(settings.paused);
        store.clean_exit().unwrap();
    }
    #[test]
    fn phase8d_bad_current_settings_are_preserved_and_start_paused() {
        let root = root();
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("settings.json"), b"broken settings").unwrap();
        let (store, settings) = Store::open(root.clone(), "test", 4).unwrap();
        assert!(settings.paused);
        assert_eq!(store.recovery, Some("settings_recovered"));
        assert!(std::fs::read_dir(&root).unwrap().flatten().any(|p| p
            .file_name()
            .to_string_lossy()
            .starts_with("unreadable-settings-")
            && std::fs::read(p.path()).unwrap() == b"broken settings"));
        store.clean_exit().unwrap();
        assert!(serde_json::from_str::<Update>(
            r#"{"expectedRevision":1,"computationalWorkers":2,"preferredAcquisitionBytes":null}"#
        )
        .is_err());
    }
    #[test]
    fn phase8d_external_pause_intent_is_durable_without_runtime_acknowledgement() {
        let endpoint = format!("desktop-test-{}", crate::nonce().unwrap());
        let (store, mut s) = Store::for_endpoint(&endpoint, 4).unwrap();
        s.paused = false;
        store.persist(&s).unwrap();
        Store::request_pause(&endpoint).unwrap();
        store.clean_exit().unwrap();
        drop(store);
        let (store, s) = Store::for_endpoint(&endpoint, 4).unwrap();
        assert!(s.paused);
        store.clear_pause_request().unwrap();
        store.clean_exit().unwrap();
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Update {
    pub expected_revision: u64,
    pub computational_workers: usize,
}
impl Settings {
    pub fn initial(workers: usize) -> Self {
        Self {
            version: VERSION,
            revision: 1,
            computational_workers: workers,
            paused: true,
        }
    }
    pub fn validate(&self, maximum: usize) -> Result<(), &'static str> {
        if self.version != VERSION
            || self.revision == 0
            || self.revision > MAX_REVISION
            || self.computational_workers == 0
            || self.computational_workers > maximum
        {
            return Err("owner_settings_invalid");
        }
        Ok(())
    }
}

pub struct Store {
    root: PathBuf,
    _lock: File,
    pub scope: &'static str,
    pub recovery: Option<&'static str>,
}
impl Store {
    /// Ordinary clients share the machine-owner profile. Explicit isolated
    /// runtime namespaces get isolated temp profiles, including across restarts.
    pub fn for_endpoint(endpoint: &str, maximum: usize) -> std::io::Result<(Self, Settings)> {
        let (root, scope) = Self::location(endpoint)?;
        Self::open(root, scope, maximum)
    }
    fn location(endpoint: &str) -> std::io::Result<(PathBuf, &'static str)> {
        let (root, scope) = if endpoint.ends_with(".Test.desktop-synthetic-v1") {
            (
                PathBuf::from(
                    std::env::var_os("LOCALAPPDATA")
                        .ok_or_else(|| std::io::Error::other("owner_settings_local_appdata"))?,
                )
                .join("com.tournamentai.runtime/owner-settings-v2"),
                "machine-owner",
            )
        } else {
            (
                std::env::temp_dir()
                    .join("TournamentAI-owner-settings-tests-v2")
                    .join(crate::digest(endpoint.as_bytes())),
                "isolated-runtime",
            )
        };
        Ok((root, scope))
    }
    pub fn request_pause(endpoint: &str) -> std::io::Result<()> {
        let (root, _) = Self::location(endpoint)?;
        platform::checked(&root)?;
        std::fs::create_dir_all(&root)?;
        let marker = root.join("pause-request");
        platform::checked(&marker)?;
        match platform::create(&marker) {
            Ok(f) => f.sync_all(),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(e),
        }
    }
    pub fn open(
        root: PathBuf,
        scope: &'static str,
        maximum: usize,
    ) -> std::io::Result<(Self, Settings)> {
        let lock = platform::owner_lock(&root)
            .map_err(|_| std::io::Error::other("owner_settings_owned_or_unavailable"))?;
        let mut store = Self {
            root,
            _lock: lock,
            scope,
            recovery: None,
        };
        let file = store.root.join("settings.json");
        platform::checked(&file)?;
        let mut settings = match std::fs::metadata(&file) {
            Ok(meta) => {
                let parsed = if meta.len() <= 4096 {
                    std::fs::read(&file)
                        .ok()
                        .and_then(|v| serde_json::from_slice::<Settings>(&v).ok())
                } else {
                    None
                };
                match parsed.filter(|s| s.validate(MAX_WORKER_VALUE).is_ok()) {
                    Some(value) => value,
                    None => {
                        // Preserve the bad file; this is current-format fault recovery, not migration.
                        let preserved = store
                            .root
                            .join(format!("unreadable-settings-{}.json", crate::nonce()?));
                        std::fs::rename(&file, &preserved)?;
                        store.recovery = Some("settings_recovered");
                        Settings::initial(maximum.min(2))
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                store.recovery = Some("first_start");
                Settings::initial(maximum.min(2))
            }
            Err(e) => return Err(e),
        };
        if store.root.join("running").exists() {
            settings.paused = true;
            store.recovery = Some("unclean_exit");
        }
        if store.root.join("pause-request").exists() {
            settings.paused = true;
        }
        store.persist(&settings)?;
        let marker = store.root.join("running");
        platform::checked(&marker)?;
        if !marker.exists() {
            let f = platform::create(&marker)?;
            f.sync_all()?;
        }
        Ok((store, settings))
    }
    pub fn clean_exit(&self) -> std::io::Result<()> {
        std::fs::remove_file(self.root.join("running"))
    }
    pub fn clear_pause_request(&self) -> std::io::Result<()> {
        match std::fs::remove_file(self.root.join("pause-request")) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }
    pub fn persist(&self, settings: &Settings) -> std::io::Result<()> {
        settings
            .validate(MAX_WORKER_VALUE)
            .map_err(std::io::Error::other)?;
        let staged = self.root.join(format!("settings-{}.tmp", crate::nonce()?));
        let result = (|| {
            let mut f = platform::create(&staged)?;
            f.write_all(&serde_json::to_vec(settings)?)?;
            f.sync_all()?;
            drop(f);
            platform::replace_metadata(&staged, &self.root.join("settings.json"))
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&staged);
        }
        result
    }
}
