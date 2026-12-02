//! Owner operational intent. Never scientific authority, identity or archive data.
use crate::archive_platform as platform;
use serde::{Deserialize, Deserializer, Serialize};
use std::{fs::File, io::Write, path::PathBuf};

pub const VERSION: u32 = 1;
// JSON exact integer and native index representation, not a computational ceiling.
pub const MAX_WORKER_VALUE: usize = if usize::BITS > 32 {
    9_007_199_254_740_991u64 as usize
} else {
    usize::MAX
};
pub const MAX_PREFERENCE_BYTES: u64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub version: u32,
    pub revision: u64,
    pub computational_workers: usize,
    pub preferred_acquisition_bytes: Option<u64>,
}
fn required_preference<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    Option::<u64>::deserialize(d)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Update {
    pub expected_revision: u64,
    pub computational_workers: usize,
    #[serde(deserialize_with = "required_preference")]
    pub preferred_acquisition_bytes: Option<u64>,
}
impl Settings {
    pub fn initial(workers: usize) -> Self {
        Self {
            version: VERSION,
            revision: 1,
            computational_workers: workers,
            preferred_acquisition_bytes: None,
        }
    }
    pub fn validate(&self, maximum: usize) -> Result<(), &'static str> {
        if self.version != VERSION
            || self.revision == 0
            || self.revision > MAX_PREFERENCE_BYTES
            || self.computational_workers == 0
            || self.computational_workers > maximum
            || self
                .preferred_acquisition_bytes
                .is_some_and(|n| n == 0 || n > MAX_PREFERENCE_BYTES)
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
}
impl Store {
    /// Ordinary clients share the machine-owner profile. Explicit isolated
    /// runtime namespaces get isolated temp profiles, including across restarts.
    pub fn for_endpoint(endpoint: &str, maximum: usize) -> std::io::Result<(Self, Settings)> {
        let (root, scope) = if endpoint.ends_with(".Test.desktop-synthetic-v1") {
            (
                PathBuf::from(
                    std::env::var_os("LOCALAPPDATA")
                        .ok_or_else(|| std::io::Error::other("owner_settings_local_appdata"))?,
                )
                .join("com.tournamentai.runtime/owner-settings-v1"),
                "machine-owner",
            )
        } else {
            (
                std::env::temp_dir()
                    .join("TournamentAI-owner-settings-tests-v1")
                    .join(crate::digest(endpoint.as_bytes())),
                "isolated-runtime",
            )
        };
        Self::open(root, scope, maximum)
    }
    pub fn open(
        root: PathBuf,
        scope: &'static str,
        maximum: usize,
    ) -> std::io::Result<(Self, Settings)> {
        let lock = platform::owner_lock(&root)
            .map_err(|_| std::io::Error::other("owner_settings_owned_or_unavailable"))?;
        let store = Self {
            root,
            _lock: lock,
            scope,
        };
        let file = store.root.join("settings.json");
        platform::checked(&file)?;
        let settings = match std::fs::metadata(&file) {
            Ok(meta) => {
                if meta.len() > 4096 {
                    return Err(std::io::Error::other("owner_settings_content"));
                }
                let value: Settings = serde_json::from_slice(&std::fs::read(&file)?)
                    .map_err(|_| std::io::Error::other("owner_settings_content"))?;
                value
                    .validate(MAX_WORKER_VALUE)
                    .map_err(std::io::Error::other)?;
                value
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let value = Settings::initial(maximum.min(2));
                store.persist(&value)?;
                value
            }
            Err(e) => return Err(e),
        };
        Ok((store, settings))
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn update_requires_explicit_preference_and_rejects_unrepresentable_sizes() {
        assert!(serde_json::from_str::<Update>(
            r#"{"expectedRevision":1,"computationalWorkers":3}"#
        )
        .is_err());
        let u: Update = serde_json::from_str(
            r#"{"expectedRevision":1,"computationalWorkers":3,"preferredAcquisitionBytes":null}"#,
        )
        .unwrap();
        assert_eq!(u.preferred_acquisition_bytes, None);
        for n in [0, MAX_PREFERENCE_BYTES + 1] {
            let mut s = Settings::initial(3);
            s.preferred_acquisition_bytes = Some(n);
            assert!(s.validate(8).is_err());
        }
    }
    #[cfg(windows)]
    #[test]
    fn atomic_profile_survives_reopen_and_refuses_concurrent_ownership_or_bad_content() {
        let root = std::env::temp_dir().join(format!(
            "TournamentAI-owner-settings-unit-{}",
            crate::nonce().unwrap()
        ));
        let (store, mut s) = Store::open(root.clone(), "test", 8).unwrap();
        assert!(Store::open(root.clone(), "test", 8).is_err());
        s.computational_workers = 7;
        s.preferred_acquisition_bytes = Some(1);
        s.revision = 2;
        store.persist(&s).unwrap();
        drop(store);
        let (store, s) = Store::open(root.clone(), "test", 3).unwrap();
        assert_eq!(s.computational_workers, 7);
        assert_eq!(s.revision, 2);
        assert_eq!(s.preferred_acquisition_bytes, Some(1));
        drop(store);
        std::fs::write(root.join("settings.json"), b"invalid").unwrap();
        assert!(Store::open(root, "test", 8).is_err());
    }
}
