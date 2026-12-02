//! Read-only compatibility with exact existing immutable cached stage pairs.
use super::{
    contract::{hex, StageMeta, MAX_STAGE},
    Error, Result,
};
use crate::paths as security;
use serde::{
    de::{self, SeqAccess, Visitor},
    Deserialize, Serialize,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fmt,
    fs::{self, File, OpenOptions},
    io::{BufReader, Read, Seek, SeekFrom},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use tournamentai_science_host::digest as sha256;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub schema: String,
    pub hopper_id: String,
    pub name: String,
    pub created_at: String,
    pub total_balls: Option<u64>,
    pub exhibition_balls: Option<u64>,
    pub practice_profile: Value,
    pub source_sha256: String,
    pub practice: StageMeta,
    pub championship: StageMeta,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub snapshot_id: String,
    pub hopper_id: String,
    pub name: String,
    pub practice: StageMeta,
    pub championship: StageMeta,
    pub practice_p95_absolute: f64,
    pub verified_now: bool,
    pub reused: bool,
}
fn dto(id: &str, m: &Manifest, verified_now: bool, reused: bool) -> Result<Saved> {
    Ok(Saved {
        snapshot_id: id.into(),
        hopper_id: m.hopper_id.clone(),
        name: m.name.chars().take(120).collect(),
        practice: m.practice.clone(),
        championship: m.championship.clone(),
        practice_p95_absolute: m.practice_profile["scale"]["valueP95Absolute"]
            .as_f64()
            .ok_or(Error::Metadata)?,
        verified_now,
        reused,
    })
}
pub struct Store {
    root: PathBuf,
}
/// Exact committed source bytes; native-only, never serialized to the webview.
pub struct ExecutionBytes {
    pub manifest: Vec<u8>,
    pub practice: Vec<u8>,
    pub championship: Vec<u8>,
}
fn read_file(path: &Path) -> Result<File> {
    security::no_reparse(path).map_err(|_| Error::Storage)?;
    let f = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| Error::Storage)?;
    let m = f.metadata().map_err(|_| Error::Storage)?;
    if !m.is_file() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(Error::Storage);
    }
    Ok(f)
}
impl Store {
    /// Export exact verified bytes to a new local directory. Never alters cache.
    pub fn export(&self, id: &str, destination: &Path) -> Result<()> {
        security::no_reparse(destination).map_err(|_| Error::Storage)?;
        if destination.exists() {
            return Err(Error::Storage);
        }
        self.verify(id)?;
        let bytes = self.execution_bytes(id)?;
        let parent = destination.parent().ok_or(Error::Storage)?;
        let temp = parent.join(format!(
            ".cached-input-export-{}",
            tournamentai_science_host::nonce().map_err(|_| Error::Storage)?
        ));
        fs::create_dir(&temp).map_err(|_| Error::Storage)?;
        let result = (|| {
            use std::io::Write;
            for (name, data) in [
                ("manifest.json", bytes.manifest),
                ("practice.json", bytes.practice),
                ("championship.json", bytes.championship),
            ] {
                security::no_reparse(&temp).map_err(|_| Error::Storage)?;
                let mut file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .share_mode(0)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                    .open(temp.join(name))
                    .map_err(|_| Error::Storage)?;
                file.write_all(&data).map_err(|_| Error::Storage)?;
                file.sync_all().map_err(|_| Error::Storage)?;
            }
            security::no_reparse(destination).map_err(|_| Error::Storage)?;
            fs::rename(&temp, destination).map_err(|_| Error::Storage)
        })();
        if result.is_err() && security::no_reparse(&temp).is_ok() {
            for name in ["manifest.json", "practice.json", "championship.json"] {
                let _ = fs::remove_file(temp.join(name));
            }
            let _ = fs::remove_dir(temp);
        }
        result
    }
    pub fn new(root: PathBuf) -> Result<Self> {
        security::no_reparse(&root).map_err(|_| Error::Storage)?;
        Ok(Self { root })
    }
    fn manifest(&self, id: &str) -> Result<Manifest> {
        if !hex(id) {
            return Err(Error::CacheTampered);
        }
        let path = self
            .root
            .join(format!("snapshot-{id}"))
            .join("manifest.json");
        let mut f = read_file(&path)?;
        if f.metadata().map_err(|_| Error::Storage)?.len() > 2 * 1024 * 1024 {
            return Err(Error::CacheTampered);
        }
        let mut b = Vec::new();
        f.read_to_end(&mut b).map_err(|_| Error::Storage)?;
        if sha256(&b) != id {
            return Err(Error::CacheTampered);
        }
        let m: Manifest = serde_json::from_slice(&b).map_err(|_| Error::CacheTampered)?;
        if m.schema != "tournamentai-local-stage-pair-v1"
            || !super::contract::uuid(&m.hopper_id)
            || !hex(&m.source_sha256)
            || [&m.practice, &m.championship]
                .iter()
                .any(|s| !hex(&s.sha256) || s.bytes == 0 || s.bytes > MAX_STAGE || s.count == 0)
            || super::contract::project_profile(&m.practice_profile).is_err()
        {
            return Err(Error::CacheTampered);
        }
        Ok(m)
    }
    pub fn execution_bytes(&self, id: &str) -> Result<ExecutionBytes> {
        let m = self.manifest(id)?;
        if m.practice
            .bytes
            .checked_add(m.championship.bytes)
            .is_none_or(|n| n > 16 * 1024 * 1024)
        {
            return Err(Error::Limit);
        }
        let base = self.root.join(format!("snapshot-{id}"));
        // Keep all handles open with read sharing only until all bytes are captured.
        let mut mf = read_file(&base.join("manifest.json"))?;
        let mut pf = read_file(&base.join("practice.json"))?;
        let mut cf = read_file(&base.join("championship.json"))?;
        if mf.metadata().map_err(|_| Error::Storage)?.len() > 2 * 1024 * 1024
            || pf.metadata().map_err(|_| Error::Storage)?.len() != m.practice.bytes
            || cf.metadata().map_err(|_| Error::Storage)?.len() != m.championship.bytes
        {
            return Err(Error::CacheTampered);
        }
        let mut out = ExecutionBytes {
            manifest: Vec::new(),
            practice: Vec::new(),
            championship: Vec::new(),
        };
        mf.read_to_end(&mut out.manifest)
            .map_err(|_| Error::Storage)?;
        pf.read_to_end(&mut out.practice)
            .map_err(|_| Error::Storage)?;
        cf.read_to_end(&mut out.championship)
            .map_err(|_| Error::Storage)?;
        if sha256(&out.manifest) != id
            || sha256(&out.practice) != m.practice.sha256
            || sha256(&out.championship) != m.championship.sha256
        {
            return Err(Error::CacheTampered);
        }
        Ok(out)
    }
    pub fn verify(&self, id: &str) -> Result<Saved> {
        let m = self.manifest(id)?;
        let base = self.root.join(format!("snapshot-{id}"));
        verify_stage(&base.join("practice.json"), "practice", &m.practice)
            .map_err(|_| Error::CacheTampered)?;
        verify_stage(
            &base.join("championship.json"),
            "championship",
            &m.championship,
        )
        .map_err(|_| Error::CacheTampered)?;
        dto(id, &m, true, false)
    }
    pub fn list(&self) -> Result<Vec<Saved>> {
        security::no_reparse(&self.root).map_err(|_| Error::Storage)?;
        if !self.root.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for e in fs::read_dir(&self.root)
            .map_err(|_| Error::Storage)?
            .take(10000)
        {
            let e = e.map_err(|_| Error::Storage)?;
            if let Some(id) = e
                .file_name()
                .to_str()
                .and_then(|s| s.strip_prefix("snapshot-"))
                .map(str::to_owned)
            {
                let m = self.manifest(&id)?;
                out.push(dto(&id, &m, false, false)?);
                if out.len() == 50 {
                    break;
                }
            }
        }
        Ok(out)
    }
}
fn verify_stage(path: &Path, stage: &str, meta: &StageMeta) -> Result<()> {
    let mut file = read_file(path)?;
    if file.metadata().map_err(|_| Error::Storage)?.len() != meta.bytes {
        return Err(Error::Integrity);
    }
    let mut hash = Sha256::new();
    let mut b = [0u8; 64 * 1024 + 4];
    let mut tail = 0;
    loop {
        let n = file.read(&mut b[tail..]).map_err(|_| Error::Storage)?;
        if n == 0 {
            if tail != 0 {
                return Err(Error::Encoding);
            }
            break;
        }
        hash.update(&b[tail..tail + n]);
        let total = tail + n;
        tail = match std::str::from_utf8(&b[..total]) {
            Ok(_) => 0,
            Err(e) if e.error_len().is_none() => {
                let from = e.valid_up_to();
                let left = total - from;
                if left > 3 {
                    return Err(Error::Encoding);
                }
                b.copy_within(from..total, 0);
                left
            }
            Err(_) => return Err(Error::Encoding),
        };
    }
    if format!("{:x}", hash.finalize()) != meta.sha256 {
        return Err(Error::Integrity);
    }
    file.seek(SeekFrom::Start(0)).map_err(|_| Error::Storage)?;
    let mut de = serde_json::Deserializer::from_reader(BufReader::new(file));
    let mut check = StageVisitor { stage, count: 0 };
    de::Deserializer::deserialize_seq(&mut de, &mut check).map_err(|_| Error::Stage)?;
    de.end().map_err(|_| Error::Stage)?;
    if check.count != meta.count || check.count == 0 {
        return Err(Error::Stage);
    }
    Ok(())
}
struct Values;
impl<'de> Deserialize<'de> for Values {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Values;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("100 finite numbers")
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut a: A,
            ) -> std::result::Result<Values, A::Error> {
                let mut n = 0;
                while let Some(v) = a.next_element::<f64>()? {
                    n += 1;
                    if !v.is_finite() || n > 100 {
                        return Err(de::Error::custom("numeric shape"));
                    }
                }
                if n != 100 {
                    return Err(de::Error::custom("numeric shape"));
                }
                Ok(Values)
            }
        }
        d.deserialize_seq(V)
    }
}
#[derive(Deserialize)]
struct Ball {
    id: String,
    stage: String,
    values: Values,
}
struct StageVisitor<'a> {
    stage: &'a str,
    count: u64,
}
impl<'de> Visitor<'de> for &mut StageVisitor<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an original stage array")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> std::result::Result<(), A::Error> {
        while let Some(b) = a.next_element::<Ball>()? {
            if b.stage != self.stage {
                return Err(de::Error::custom("stage identity"));
            }
            let _ = (b.id, b.values);
            self.count += 1;
        }
        Ok(())
    }
}
