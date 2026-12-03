//! Trusted current-process preservation only. No execution of archived binaries.
use super::*;
use sha2::{Digest, Sha256};
#[allow(dead_code)]
mod embedded {
    include!(concat!(env!("OUT_DIR"), "/implementation_sources.rs"));
}
const CHUNK: usize = 4 * 1024 * 1024;
const MAX_EXECUTABLE: u64 = 256 * 1024 * 1024;

impl Archive {
    pub(super) fn preserve_hybrid(&self, db: &Connection) -> Result<String> {
        let host = self.preserve_current(db)?;
        let current = parse(&self.read_hash(&host)?)?;
        let mut files = current["files"]
            .as_array()
            .ok_or("implementation_manifest")?
            .clone();
        for (name, path) in crate::preparation::worker::files()? {
            let mut file = io(File::open(&path))?;
            let length = io(file.metadata())?.len();
            let mut all = Sha256::new();
            let mut chunks = Vec::new();
            let mut buf = vec![0; CHUNK];
            let mut total = 0u64;
            loop {
                let mut n = 0;
                while n < buf.len() {
                    let r = io(file.read(&mut buf[n..]))?;
                    if r == 0 {
                        break;
                    }
                    n += r;
                }
                if n == 0 {
                    break;
                }
                all.update(&buf[..n]);
                total += n as u64;
                let hash = self.put(db, &buf[..n], "implementation-file-v2")?;
                chunks.push(json!({"hash":hash,"offset":0,"bytes":n}));
            }
            if total != length {
                return Err("implementation_executable_changed");
            }
            files.push(json!({"path":format!("runtime/preparation/{name}"),"bytes":total,"sha256":format!("{:x}",all.finalize()),"chunks":chunks}));
        }
        let descriptor = json!({"format":"tournamentai-implementation-v2","hostImplementationId":host,"build":self.build,"preparation":crate::preparation::worker::identity(),"sourceBytesAreAuthoritative":true,"preparationDependencySourcesIncluded":true,"runtimeDependencySourcesIncluded":false,"historicalExecutionAutomatic":false,"assurance":"exact hybrid identity verified; scientific parity is separate evidence; independent full toolchain rebuilding not promised"});
        let id = self.put(
            db,
            &encoded(&json!({"descriptor":descriptor,"files":files}))?,
            "implementation-manifest-v2",
        )?;
        sql(db.execute(
            "INSERT OR IGNORE INTO implementations(id,executable_hash,descriptor) VALUES(?1,?2,?3)",
            params![
                id,
                self.build["executableSha256"].as_str(),
                descriptor.to_string()
            ],
        ))?;
        Ok(id)
    }
    pub(super) fn preserve_current(&self, db: &Connection) -> Result<String> {
        let mut cached = self.implementation.lock().unwrap();
        if let Some(id) = cached.as_ref() {
            // Application immutability is not a substitute for checking missing
            // or externally damaged files before accepting more research.
            let manifest = parse(&self.read_hash(id)?)?;
            let mut checked = std::collections::BTreeSet::new();
            for file in manifest["files"]
                .as_array()
                .ok_or("implementation_manifest")?
            {
                for chunk in file["chunks"].as_array().ok_or("implementation_manifest")? {
                    let hash = chunk["hash"].as_str().ok_or("implementation_manifest")?;
                    if checked.insert(hash) {
                        self.read_hash(hash)?;
                    }
                }
            }
            return Ok(id.clone());
        }
        let path = std::env::current_exe().map_err(|_| "implementation_executable")?;
        io(platform::checked(&path))?;
        let mut exe = io(File::open(&path))?;
        let length = io(exe.metadata())?.len();
        if length == 0 || length > MAX_EXECUTABLE {
            return Err("implementation_executable_limit");
        }
        let mut buffer = vec![0u8; CHUNK];
        let mut chunks = Vec::new();
        let mut hasher = Sha256::new();
        let mut total = 0u64;
        loop {
            // read_exact-like filling makes chunk identities independent of short reads.
            let mut n = 0;
            while n < buffer.len() {
                let read = io(exe.read(&mut buffer[n..]))?;
                if read == 0 {
                    break;
                }
                n += read;
            }
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > MAX_EXECUTABLE {
                return Err("implementation_executable_limit");
            }
            hasher.update(&buffer[..n]);
            let hash = self.put(db, &buffer[..n], "implementation-file-v1")?;
            chunks.push(json!({"hash":hash,"offset":0,"bytes":n}));
        }
        if total != length {
            return Err("implementation_executable_changed");
        }
        let executable_hash = format!("{:x}", hasher.finalize());
        if self.build["executableSha256"] != executable_hash {
            return Err("implementation_executable_changed");
        }
        let mut files = vec![
            json!({"path":"runtime/tournamentai-science-host.exe","bytes":total,"sha256":executable_hash,"chunks":chunks}),
        ];
        let mut source_pack = Vec::new();
        for (_, bytes) in embedded::SOURCES {
            source_pack.extend_from_slice(bytes);
        }
        let pack_hash = self.put(db, &source_pack, "implementation-file-v1")?;
        let mut offset = 0;
        for (name, bytes) in embedded::SOURCES {
            let hash = digest(bytes);
            files.push(json!({"path":format!("source/{name}"),"bytes":bytes.len(),"sha256":hash,"chunks":[{"hash":pack_hash,"offset":offset,"bytes":bytes.len()}]}));
            offset += bytes.len();
        }
        let descriptor = json!({"format":"tournamentai-implementation-v1","build":self.build,
            "scientificVersions":{"micro":"micro-league-v2","engine":"tai-engine-v8","tennis":"tai-tennis-v9","felt":"felt-v1"},
            "compiler":embedded::RUSTC,"target":embedded::TARGET,"sourceRevisionHint":embedded::SOURCE_REVISION,
            "sourceBytesAreAuthoritative":true,"revisionHintProvesCleanCheckout":false,
            "thirdPartyDependencySourcesIncluded":false,"dependencyLocksIncluded":true,
            "features":{"alloc-count":cfg!(feature="alloc-count"),"durability-test":cfg!(feature="durability-test")},
            "externalBuildRequirements":"Rust toolchain, target linker/SDK, and locked external crates; offline rebuilding is not promised",
            "buildCommand":"cargo build --locked --manifest-path crates/science-host/Cargo.toml --bin tournamentai-science-host (matching profile)",
            "assurance":"identity verified; scientific replay and independent rebuild not performed"});
        let manifest = json!({"descriptor":descriptor,"files":files});
        let id = self.put(db, &encoded(&manifest)?, "implementation-manifest-v1")?;
        sql(db.execute(
            "INSERT OR IGNORE INTO implementations(id,executable_hash,descriptor) VALUES(?1,?2,?3)",
            params![id, executable_hash, descriptor.to_string()],
        ))?;
        *cached = Some(id.clone());
        Ok(id)
    }
    pub fn implementations(&self, after: &str, limit: usize) -> Result<Value> {
        if limit == 0 || limit > 25 || (!after.is_empty() && !package::valid_digest(after)) {
            return Err("implementation_page");
        }
        let db = self.db.lock().unwrap();
        let mut stmt = sql(db.prepare("SELECT id,executable_hash,created_at FROM implementations WHERE id>?1 ORDER BY id LIMIT ?2"))?;
        let rows = sql(stmt.query_map(params![after,limit as i64], |r|Ok(json!({"implementationId":r.get::<_,String>(0)?,"executableSha256":r.get::<_,String>(1)?,"createdAt":r.get::<_,String>(2)?}))))?;
        let items = rows.map(sql).collect::<Result<Vec<_>>>()?;
        Ok(
            json!({"items":items,"nextAfter":items.last().map(|i|&i["implementationId"]),"assurance":"identity verification is not scientific replay"}),
        )
    }
    pub fn implementation(&self, id: &str) -> Result<Value> {
        if !package::valid_digest(id) {
            return Err("implementation_identity");
        }
        let exists: bool = sql(self.db.lock().unwrap().query_row(
            "SELECT EXISTS(SELECT 1 FROM implementations WHERE id=?1)",
            [id],
            |r| r.get(0),
        ))?;
        if !exists {
            return Err("unknown_implementation");
        }
        parse(&self.read_hash(id)?)
    }
    pub fn preserve_implementation(&self) -> Result<Value> {
        let db = self.db.lock().unwrap();
        let id = self.preserve_current(&db)?;
        Ok(
            json!({"implementationId":id,"assurance":"identity verified; scientific replay not performed"}),
        )
    }
    /// Owner-only export. An incomplete directory is never reported as complete.
    pub fn export_implementation(
        &self,
        request: &str,
        id: &str,
        destination: &Path,
    ) -> Result<Value> {
        validate_workspace_layout(destination)?;
        if !crate::manager::valid_id(request)
            || inside(destination, &self.root)
            || inside(&self.root, destination)
        {
            return Err("implementation_export_path");
        }
        let manifest = self.implementation(id)?;
        let key = format!("implementation-export:{request}");
        let commitment = digest(&encoded(
            &json!({"implementation":id,"destination":location_key(destination)}),
        )?);
        let db = self.db.lock().unwrap();
        if let Some(old) = Self::lookup(&db, &key, &commitment)? {
            return if old["complete"] == true {
                Ok(old)
            } else {
                Err("maintenance_interrupted_use_new_request")
            };
        }
        if destination.exists() {
            return Err("implementation_export_destination_exists");
        }
        sql(db.execute(
            "INSERT INTO operations(id,kind,commitment,state,outcome) VALUES(?1,'implementation-export',?2,'working','{}')",
            params![key, commitment],
        ))?;
        let outcome = (|| {
            let _owner = platform::owner_lock(destination)
                .map_err(|_| "implementation_export_destination")?;
            let marker = destination.join(".incomplete");
            let mut file = io(platform::create(&marker))?;
            io(file.write_all(b"implementation export incomplete"))?;
            io(file.sync_all())?;
            drop(file);
            for entry in manifest["files"]
                .as_array()
                .ok_or("implementation_manifest")?
            {
                let name = entry["path"].as_str().ok_or("implementation_manifest")?;
                if !(name.starts_with("source/")
                    || name == "runtime/tournamentai-science-host.exe"
                    || (manifest["descriptor"]["format"] == "tournamentai-implementation-v2"
                        && [
                            "runtime/preparation/node.exe",
                            "runtime/preparation/worker.cjs",
                            "runtime/preparation/manifest.json",
                            "runtime/preparation/sources.json",
                            "runtime/preparation/NODE-LICENSE",
                        ]
                        .contains(&name)))
                    || name
                        .split('/')
                        .any(|p| p.is_empty() || p == "." || p == "..")
                    || name.contains(['\\', ':'])
                {
                    return Err("implementation_manifest");
                }
                let path = destination.join(name);
                io(platform::checked(&path))?;
                io(std::fs::create_dir_all(path.parent().unwrap()))?;
                let mut file = io(platform::create(&path))?;
                let mut hash = Sha256::new();
                let mut count = 0u64;
                for chunk in entry["chunks"]
                    .as_array()
                    .ok_or("implementation_manifest")?
                {
                    let bytes =
                        self.read_hash(chunk["hash"].as_str().ok_or("implementation_manifest")?)?;
                    let start = chunk["offset"].as_u64().ok_or("implementation_manifest")? as usize;
                    let length = chunk["bytes"].as_u64().ok_or("implementation_manifest")? as usize;
                    let slice = bytes
                        .get(start..start.checked_add(length).ok_or("implementation_manifest")?)
                        .ok_or("implementation_manifest")?;
                    io(file.write_all(slice))?;
                    hash.update(slice);
                    count += slice.len() as u64;
                }
                io(file.sync_all())?;
                if entry["bytes"] != count || entry["sha256"] != format!("{:x}", hash.finalize()) {
                    return Err("implementation_content_corrupt");
                }
            }
            let mut file = io(platform::create(&destination.join("implementation.json")))?;
            io(file.write_all(&self.read_hash(id)?))?;
            io(file.sync_all())?;
            drop(file);
            io(std::fs::remove_file(marker))?;
            Ok(
                json!({"implementationId":id,"destination":destination,"complete":true,"executed":false}),
            )
        })();
        let (state, value) = match &outcome {
            Ok(v) => ("completed", v.clone()),
            Err(e) => ("failed", json!({"error":e})),
        };
        sql(db.execute(
            "UPDATE operations SET state=?2,outcome=?3 WHERE id=?1",
            params![key, state, value.to_string()],
        ))?;
        outcome
    }
}
