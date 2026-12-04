//! Fixed shipped executable and byte-framed child boundary. Windows is verified first.
use crate::{archive::Archive, preparation::Job};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
#[allow(dead_code)]
mod embedded {
    include!(concat!(env!("OUT_DIR"), "/implementation_sources.rs"));
}
pub fn identity() -> Value {
    serde_json::from_str(embedded::PREPARATION_MANIFEST).unwrap_or(Value::Null)
}
pub fn files() -> Result<Vec<(String, PathBuf)>, &'static str> {
    let exe = std::env::current_exe().map_err(|_| "preparation_package")?;
    let root = exe
        .parent()
        .ok_or("preparation_package")?
        .join("preparation");
    #[cfg(test)]
    let root = if root.exists() {
        root
    } else {
        std::fs::canonicalize(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/preparation"),
        )
        .map_err(|_| "preparation_package_missing")?
    };
    let pin = identity();
    if pin["nodeSha256"] != crate::preparation::NODE_SHA {
        return Err("preparation_package_not_built");
    }
    let manifest =
        std::fs::read(root.join("manifest.json")).map_err(|_| "preparation_package_missing")?;
    let parsed: Value = serde_json::from_slice(&manifest).map_err(|_| "preparation_package")?;
    if parsed != pin {
        return Err("preparation_package_identity");
    }
    let mut out = vec![("manifest.json".into(), root.join("manifest.json"))];
    for entry in pin["files"].as_array().ok_or("preparation_package")? {
        let name = entry["path"].as_str().ok_or("preparation_package")?;
        if !["node.exe", "worker.cjs", "sources.json", "NODE-LICENSE"].contains(&name) {
            return Err("preparation_package");
        }
        let path = root.join(name);
        crate::archive_platform::checked(&path).map_err(|_| "preparation_package_path")?;
        let mut f = std::fs::File::open(&path).map_err(|_| "preparation_package_missing")?;
        if f.metadata().map_err(|_| "preparation_package")?.len()
            != entry["bytes"].as_u64().ok_or("preparation_package")?
        {
            return Err("preparation_package_identity");
        }
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        let mut buf = [0; 65536];
        loop {
            let n = f.read(&mut buf).map_err(|_| "preparation_package")?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        if entry["sha256"] != format!("{:x}", hash.finalize()) {
            return Err("preparation_package_identity");
        }
        out.push((name.into(), path));
    }
    Ok(out)
}
#[derive(Debug)]
pub struct Failure {
    pub code: &'static str,
    pub class: &'static str,
    pub measurement: Value,
}
impl From<&'static str> for Failure {
    fn from(code: &'static str) -> Self {
        Self {
            code,
            class: "operational",
            measurement: Value::Null,
        }
    }
}
#[cfg(windows)]
pub(crate) mod windows {
    use super::*;
    use std::{
        fs::File,
        os::windows::io::{FromRawHandle, RawHandle},
        ptr,
    };
    use windows_sys::Win32::{
        Foundation::*,
        Security::SECURITY_ATTRIBUTES,
        System::{JobObjects::*, Pipes::CreatePipe, SystemInformation::*, Threading::*},
    };
    struct Handle(HANDLE);
    unsafe impl Send for Handle {}
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    pub struct Process {
        process: Handle,
        job: Handle,
        pub input: File,
        pub output: Option<File>,
        pub diagnostic: Option<File>,
    }
    fn pipe() -> Result<(Handle, Handle), &'static str> {
        let mut r = ptr::null_mut();
        let mut w = ptr::null_mut();
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: ptr::null_mut(),
            bInheritHandle: 1,
        };
        if unsafe { CreatePipe(&mut r, &mut w, &sa, 0) } == 0 {
            return Err("worker_pipe");
        }
        Ok((Handle(r), Handle(w)))
    }
    fn file(h: Handle) -> File {
        let raw = h.0;
        std::mem::forget(h);
        unsafe { File::from_raw_handle(raw as RawHandle) }
    }
    pub fn memory() -> Result<(u64, u64), &'static str> {
        let mut m = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
            return Err("memory_measurement_unavailable");
        }
        Ok((m.ullTotalPhys, m.ullAvailPhys))
    }
    impl Process {
        pub fn spawn(
            node: &std::path::Path,
            bundle: &std::path::Path,
            source: &std::path::Path,
            memory: u64,
            slot: usize,
        ) -> Result<Self, &'static str> {
            let args=format!("\"{}\" --permission --no-addons --disable-proto=throw --max-old-space-size={} --allow-fs-read=\"{}\" --allow-fs-read=\"{}\" \"{}\"",node.display(),memory/2,bundle.display(),source.display(),bundle.display());
            Self::spawn_command(node, &args, memory, slot)
        }
        pub fn spawn_command(
            node: &std::path::Path,
            args: &str,
            memory: u64,
            slot: usize,
        ) -> Result<Self, &'static str> {
            Self::spawn_with_native_system_directory(node, args, memory, slot, false)
        }
        pub fn spawn_native_command(
            node: &std::path::Path,
            args: &str,
            memory: u64,
            slot: usize,
        ) -> Result<Self, &'static str> {
            Self::spawn_with_native_system_directory(node, args, memory, slot, true)
        }
        fn spawn_with_native_system_directory(
            node: &std::path::Path,
            args: &str,
            memory: u64,
            slot: usize,
            native: bool,
        ) -> Result<Self, &'static str> {
            // Fixed shipped executable, fixed flags, exactly three inherited handles.
            let (child_in, parent_in) = pipe()?;
            let (parent_out, child_out) = pipe()?;
            let (parent_err, child_err) = pipe()?;
            for h in [&parent_in, &parent_out, &parent_err] {
                if unsafe { SetHandleInformation(h.0, HANDLE_FLAG_INHERIT, 0) } == 0 {
                    return Err("worker_handles");
                }
            }

            if args.contains(['\r', '\n']) {
                return Err("worker_path");
            }
            let mut command: Vec<u16> = args.encode_utf16().chain(Some(0)).collect();
            let application: Vec<u16> = node
                .as_os_str()
                .to_string_lossy()
                .encode_utf16()
                .chain(Some(0))
                .collect();
            // Job limits and ownership exist before the child. Windows attaches
            // the job atomically with creation, including the suspended interval.
            let job = Handle(unsafe { CreateJobObjectW(ptr::null(), ptr::null()) });
            if job.0.is_null() {
                return Err("worker_job");
            }
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY
                | JOB_OBJECT_LIMIT_JOB_MEMORY
                | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
            limits.BasicLimitInformation.ActiveProcessLimit = 1;
            limits.ProcessMemoryLimit = memory as usize * 1024 * 1024;
            limits.JobMemoryLimit = limits.ProcessMemoryLimit;
            if unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of_val(&limits) as u32,
                )
            } == 0
            {
                return Err("worker_containment_unavailable");
            }
            let jobs = [job.0];
            let handles = [child_in.0, child_out.0, child_err.0];
            let mut size = 0;
            unsafe {
                InitializeProcThreadAttributeList(ptr::null_mut(), 2, 0, &mut size);
            }
            let mut attributes = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
            let attr = attributes.as_mut_ptr().cast();
            if unsafe { InitializeProcThreadAttributeList(attr, 2, 0, &mut size) } == 0 {
                return Err("worker_handles");
            }
            struct Attr(LPPROC_THREAD_ATTRIBUTE_LIST);
            impl Drop for Attr {
                fn drop(&mut self) {
                    unsafe {
                        DeleteProcThreadAttributeList(self.0);
                    }
                }
            }
            let _attr = Attr(attr);
            if unsafe {
                UpdateProcThreadAttribute(
                    attr,
                    0,
                    PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                    handles.as_ptr().cast(),
                    std::mem::size_of_val(&handles),
                    ptr::null_mut(),
                    ptr::null(),
                )
            } == 0
            {
                return Err("worker_handles");
            }
            if unsafe {
                UpdateProcThreadAttribute(
                    attr,
                    0,
                    PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
                    jobs.as_ptr().cast(),
                    std::mem::size_of_val(&jobs),
                    ptr::null_mut(),
                    ptr::null(),
                )
            } == 0
            {
                return Err("worker_containment_unavailable");
            }
            let mut start: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
            start.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            start.StartupInfo.hStdInput = child_in.0;
            start.StartupInfo.hStdOutput = child_out.0;
            start.StartupInfo.hStdError = child_err.0;
            start.lpAttributeList = attr;
            let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
            let environment = if native {
                let mut directory = [0u16; 32768];
                let n = unsafe {
                    windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW(
                        directory.as_mut_ptr(),
                        directory.len() as u32,
                    )
                } as usize;
                if n == 0 || n >= directory.len() {
                    return Err("worker_system_directory");
                }
                let root =
                    String::from_utf16(&directory[..n]).map_err(|_| "worker_system_directory")?;
                format!("SystemRoot={root}\0TZ=UTC\0UV_THREADPOOL_SIZE=1\0\0")
            } else {
                "TZ=UTC\0UV_THREADPOOL_SIZE=1\0\0".into()
            };
            let env: Vec<u16> = environment.encode_utf16().collect();
            if unsafe {
                CreateProcessW(
                    application.as_ptr(),
                    command.as_mut_ptr(),
                    ptr::null(),
                    ptr::null(),
                    1,
                    CREATE_SUSPENDED
                        | CREATE_NO_WINDOW
                        | CREATE_UNICODE_ENVIRONMENT
                        | EXTENDED_STARTUPINFO_PRESENT,
                    env.as_ptr().cast(),
                    ptr::null(),
                    &start.StartupInfo,
                    &mut info,
                )
            } == 0
            {
                return Err("worker_spawn");
            }
            let process = Handle(info.hProcess);
            let thread = Handle(info.hThread);
            let contain = (|| {
                let mut allowed = 0;
                let mut system = 0;
                if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut allowed, &mut system) }
                    == 0
                    || allowed == 0
                {
                    return Err("worker_affinity");
                }
                let masks: Vec<_> = (0..usize::BITS)
                    .filter(|i| allowed & (1usize << i) != 0)
                    .map(|i| 1usize << i)
                    .collect();
                if unsafe { SetProcessAffinityMask(process.0, masks[slot % masks.len()]) } == 0 {
                    return Err("worker_affinity");
                }
                if unsafe { ResumeThread(thread.0) } == u32::MAX {
                    return Err("worker_resume");
                }
                Ok(())
            })();
            if let Err(e) = contain {
                unsafe {
                    TerminateProcess(process.0, 1);
                }
                return Err(e);
            }
            drop(child_in);
            drop(child_out);
            drop(child_err);
            drop(thread);
            Ok(Self {
                process,
                job,
                input: file(parent_in),
                output: Some(file(parent_out)),
                diagnostic: Some(file(parent_err)),
            })
        }
        pub fn kill(&self) {
            unsafe {
                TerminateJobObject(self.job.0, 1);
            }
        }
        pub fn sample(&self) -> Value {
            let mut a = FILETIME::default();
            let mut b = FILETIME::default();
            let mut k = FILETIME::default();
            let mut u = FILETIME::default();
            let cpu =
                unsafe { GetProcessTimes(self.process.0, &mut a, &mut b, &mut k, &mut u) } != 0;
            let ticks =
                |t: FILETIME| u64::from(t.dwLowDateTime) | (u64::from(t.dwHighDateTime) << 32);
            let mut m: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            let mem = unsafe {
                QueryInformationJobObject(
                    self.job.0,
                    JobObjectExtendedLimitInformation,
                    (&mut m as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of_val(&m) as u32,
                    ptr::null_mut(),
                )
            } != 0;
            use windows_sys::Win32::System::ProcessStatus::{
                GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
            };
            let mut working: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
            working.cb = std::mem::size_of_val(&working) as u32;
            let measured_working = unsafe {
                GetProcessMemoryInfo(
                    self.process.0,
                    (&mut working as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                    working.cb,
                )
            } != 0;
            let mut exit = 0;
            let measured_exit = unsafe { GetExitCodeProcess(self.process.0, &mut exit) } != 0;
            json!({"childCpu100ns":if cpu{Some(ticks(k)+ticks(u))}else{None},"peakCommittedBytes":if mem{Some(m.PeakJobMemoryUsed)}else{None},"peakWorkingSetBytes":if measured_working{Some(working.PeakWorkingSetSize)}else{None},"exitCode":if measured_exit{Some(exit)}else{None},"scope":"one preparation worker job; CPU user plus kernel, excludes runtime; committed memory is not working set"})
        }
        pub fn exited(&self) -> bool {
            (unsafe { WaitForSingleObject(self.process.0, 0) }) == WAIT_OBJECT_0
        }
    }
    impl Drop for Process {
        fn drop(&mut self) {
            self.kill();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::io::Read;
        #[test]
        #[ignore = "explicit normal candidate via TOURNAMENTAI_HOST_EXE"]
        fn native_worker_entry_points_are_contained_while_waiting_for_input() {
            let executable = PathBuf::from(
                std::env::var_os("TOURNAMENTAI_HOST_EXE").expect("normal host candidate"),
            );
            for native in [false, true] {
                let mode = if native {
                    "--acquisition-worker"
                } else {
                    "--exhibition-worker"
                };
                let args = format!("\"{}\" {mode}", executable.display());
                let p = if native {
                    Process::spawn_native_command(&executable, &args, 256, 0)
                } else {
                    Process::spawn_command(&executable, &args, 256, 0)
                }
                .unwrap();
                // Both real entry points wait on their bounded input frame. No URL,
                // dataset or externally supplied executable is needed for this check.
                assert_eq!(
                    unsafe { WaitForSingleObject(p.process.0, 100) },
                    WAIT_TIMEOUT
                );
                let mut allowed = 0;
                let mut system = 0;
                assert_ne!(
                    unsafe { GetProcessAffinityMask(p.process.0, &mut allowed, &mut system) },
                    0
                );
                assert_eq!(allowed.count_ones(), 1);
                let mut duplicate = ptr::null_mut();
                assert_ne!(
                    unsafe {
                        DuplicateHandle(
                            GetCurrentProcess(),
                            p.process.0,
                            GetCurrentProcess(),
                            &mut duplicate,
                            0,
                            0,
                            DUPLICATE_SAME_ACCESS,
                        )
                    },
                    0
                );
                let survivor = Handle(duplicate);
                let start = Instant::now();
                drop(p);
                assert_eq!(
                    unsafe { WaitForSingleObject(survivor.0, 5000) },
                    WAIT_OBJECT_0
                );
                assert!(start.elapsed() < Duration::from_secs(5));
                println!(
                    "{mode}: contained input-waiting child exited in {:?}",
                    start.elapsed()
                );
            }
        }
        #[test]
        fn shipped_node_permissions_job_memory_and_parent_drop() {
            let package = super::super::files().unwrap();
            let node = &package.iter().find(|(n, _)| n == "node.exe").unwrap().1;
            let dir = std::env::temp_dir()
                .join(format!("TournamentAI-containment-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let script = dir.join("worker.cjs");
            let input = dir.join("input");
            std::fs::write(&input, b"allowed").unwrap();
            std::fs::write(&script,r#"
const fs=require('node:fs');let denied=0;
for(const fn of [()=>fs.readFileSync(__dirname+'/absent'),()=>fs.writeFileSync(__dirname+'/forbidden','x'),()=>require('node:child_process').spawnSync('cmd.exe'),()=>new (require('node:worker_threads').Worker)('1',{eval:true})]){try{fn();}catch(e){if(e.code==='ERR_ACCESS_DENIED')denied++;}}
try{require('node:net').connect(9,'127.0.0.1').on('error',e=>{if(e.code==='ERR_ACCESS_DENIED')denied++;console.log(denied);});}catch(e){if(e.code==='ERR_ACCESS_DENIED')denied++;console.log(denied);}
"#).unwrap();
            let mut p = Process::spawn(node, &script, &input, 256, 0).unwrap();
            let mut text = String::new();
            p.output.take().unwrap().read_to_string(&mut text).unwrap();
            assert_eq!(text.trim(), "5", "permission boundaries: {text}");
            assert!(!dir.join("forbidden").exists());
            drop(p);
            std::fs::write(&script, "setInterval(()=>{},1000)").unwrap();
            let p = Process::spawn(node, &script, &input, 256, 0).unwrap();
            let handle = p.process.0;
            let mut duplicate = ptr::null_mut();
            use windows_sys::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS};
            assert_ne!(
                unsafe {
                    DuplicateHandle(
                        GetCurrentProcess(),
                        handle,
                        GetCurrentProcess(),
                        &mut duplicate,
                        0,
                        0,
                        DUPLICATE_SAME_ACCESS,
                    )
                },
                0
            );
            let survivor = Handle(duplicate);
            drop(p);
            assert_eq!(
                unsafe { WaitForSingleObject(survivor.0, 5000) },
                WAIT_OBJECT_0,
                "job close must kill child"
            );
            drop(survivor);
            std::fs::write(
                &script,
                "const a=[];for(;;)a.push(Buffer.alloc(32*1024*1024,1));",
            )
            .unwrap();
            let p = Process::spawn(node, &script, &input, 256, 0).unwrap();
            let began = std::time::Instant::now();
            while !p.exited() && began.elapsed().as_secs() < 15 {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            assert!(p.exited(), "memory pressure must stop worker");
            assert!(p.sample()["peakCommittedBytes"].as_u64().unwrap() <= 256 * 1024 * 1024);
            drop(p);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
#[cfg(windows)]
pub fn physical_memory() -> Value {
    match windows::memory() {
        Ok((total, available)) => {
            json!({"totalPhysicalBytes":total,"availablePhysicalBytes":available})
        }
        Err(_) => Value::Null,
    }
}
#[cfg(not(windows))]
pub fn physical_memory() -> Value {
    Value::Null
}

#[cfg(windows)]
pub fn execute(
    a: &Arc<Archive>,
    job: &Job,
    cancel: &AtomicBool,
    slot: usize,
) -> Result<(Value, Value), Failure> {
    let started = Instant::now();
    use base64::Engine;
    let package = files()?;
    // Keep the verified shipped package immutable through execution on Windows.
    // Read sharing permits Node to load it, while writes/deletes are denied.
    use std::os::windows::fs::OpenOptionsExt;
    let _package_locks = package
        .iter()
        .map(|(_, p)| {
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(p)
                .map_err(|_| "preparation_package_lock")
        })
        .collect::<Result<Vec<_>, _>>()?;
    files()?;
    let get = |name: &str| package.iter().find(|(n, _)| n == name).unwrap().1.clone();
    let per_memory = job.limits.memory_mib / job.limits.concurrency as u64;
    let (_, available) = windows::memory()?;
    if per_memory * 1024 * 1024 > available * 3 / 4 {
        return Err("insufficient_available_memory".into());
    }
    let source = a
        .root
        .join("staging")
        .join(format!("prep-input-{}", job.id));
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _source = Cleanup(source.clone());
    let info = a.preparation_materialize(
        job.arguments["snapshotId"].as_str().ok_or("raw_manifest")?,
        &source,
        job.limits.max_input_bytes,
        cancel,
    )?;
    let request = json!({"protocol":1,"task":job.task,"input":source,"filename":info["filename"],"publicFileFormat":info["publicFileFormat"],"sha256":info["sha256"],"limits":job.limits.worker_limits(),"partition":job.arguments["partition"],"plan":job.arguments["plan"],"stride":job.arguments["options"]["stride"].as_u64().unwrap_or(1),"hopperId":job.arguments["hopperId"],"createdAt":job.arguments["createdAt"],"timeColumn":job.arguments["options"]["timeColumn"],"observationIdentities":true});
    let mut request = request;
    request.as_object_mut().unwrap().retain(|_, v| !v.is_null());
    let mut child = windows::Process::spawn(
        &get("node.exe"),
        &get("worker.cjs"),
        &source,
        per_memory,
        slot,
    )?;
    let bytes = serde_json::to_vec(&request).map_err(|_| "worker_request")?;
    if bytes.len() > 65536 {
        return Err("worker_request_limit".into());
    }
    child
        .input
        .write_all(&(bytes.len() as u32).to_be_bytes())
        .and_then(|_| child.input.write_all(&bytes))
        .map_err(|_| "worker_request")?;
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut output = child.output.take().unwrap();
    let reader = std::thread::spawn(move || loop {
        let mut h = [0; 4];
        if output.read_exact(&mut h).is_err() {
            break;
        }
        let n = u32::from_be_bytes(h) as usize;
        if n == 0 || n > 65536 {
            let _ = tx.send(Err("worker_frame_limit"));
            break;
        }
        let mut b = vec![0; n];
        if output.read_exact(&mut b).is_err() {
            break;
        }
        let v = serde_json::from_slice::<Value>(&b).map_err(|_| "worker_frame_schema");
        if tx.send(v).is_err() {
            break;
        }
    });
    let mut diagnostic = child.diagnostic.take().unwrap();
    let diagnostics = std::thread::spawn(move || {
        let mut buf = [0; 4096];
        let mut count = 0u64;
        let mut oom = false;
        let mut tail = String::new();
        while let Ok(n) = diagnostic.read(&mut buf) {
            if n == 0 {
                break;
            }
            count += n as u64;
            let text = tail + &String::from_utf8_lossy(&buf[..n]);
            oom |= text.contains("heap out of memory") || text.contains("Allocation failed");
            tail = text
                .chars()
                .rev()
                .take(64)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
        }
        (count, oom)
    });
    let mut result = serde_json::Map::new();
    let mut current: Option<(String, u64, String, Vec<u8>)> = None;
    let mut complete = false;
    let mut failure: Option<Failure> = None;
    let mut last_sample = Instant::now() - Duration::from_secs(1);
    let mut last_checkpoint = Instant::now();
    let mut last_progress = Instant::now();
    let mut last_cpu = 0;
    loop {
        if last_sample.elapsed() >= Duration::from_millis(100) {
            let measurement = child.sample();
            if measurement["childCpu100ns"]
                .as_u64()
                .is_some_and(|n| n > last_cpu)
            {
                last_cpu = measurement["childCpu100ns"].as_u64().unwrap();
                last_progress = Instant::now();
            }
            if last_progress.elapsed() > Duration::from_secs(90) {
                failure = Some("worker_stalled".into());
                break;
            }
            last_sample = Instant::now();
            if measurement["childCpu100ns"].is_null() {
                failure = Some("worker_cpu_measurement_unavailable".into());
                break;
            }
            if last_checkpoint.elapsed() >= Duration::from_secs(5) {
                let mut sample = measurement.clone();
                sample["elapsedMs"] = json!(started.elapsed().as_millis() as u64);
                sample["final"] = json!(false);
                sample["crashTail"] = json!("consumption after this checkpoint is unknown");
                if a.preparation_measurement(&job.id, &sample).is_err() {
                    failure = Some("preparation_measurement_persistence".into());
                    break;
                }
                last_checkpoint = Instant::now();
            }
        }
        if cancel.load(Ordering::Acquire) {
            failure = Some("cancelled".into());
            break;
        }

        let event = match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(v) => v,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => {
                if !complete {
                    failure = Some("worker_terminated".into());
                }
                break;
            }
        };
        let v = match event {
            Ok(v) => v,
            Err(e) => {
                failure = Some(e.into());
                break;
            }
        };
        last_progress = Instant::now();
        let handled = (|| -> Result<(), &'static str> {
            match v["type"].as_str() {
                Some("artifact") => {
                    if current.is_some() || result.len() >= 16 {
                        return Err("worker_output_order");
                    }
                    let name = v["name"].as_str().ok_or("worker_artifact")?;
                    if ![
                        "structure",
                        "identities",
                        "partition",
                        "profile",
                        "reconciliation",
                        "dataset",
                        "practice-dataset",
                        "championship-dataset",
                        "exhibition-dataset",
                        "practice-reconciliation",
                        "championship-reconciliation",
                        "exhibition-reconciliation",
                        "practice",
                        "championship",
                        "exhibition",
                        "hopper",
                    ]
                    .contains(&name)
                        || result.contains_key(name)
                    {
                        return Err("worker_artifact");
                    }
                    let n = v["bytes"].as_u64().ok_or("worker_artifact")?;
                    if n > job.limits.max_artifact_bytes
                        || n + info["bytes"].as_u64().unwrap() > job.limits.temporary_bytes
                    {
                        return Err("preparation_temporary_limit");
                    }
                    let hash = v["sha256"]
                        .as_str()
                        .filter(|s| crate::package::valid_digest(s))
                        .ok_or("worker_artifact")?;
                    current = Some((name.into(), n, hash.into(), Vec::new()));
                }
                Some("chunk") => {
                    let (name, n, _, bytes) = current.as_mut().ok_or("worker_output_order")?;
                    if v["name"] != *name {
                        return Err("worker_output_order");
                    }
                    let b = base64::engine::general_purpose::STANDARD
                        .decode(v["content"].as_str().ok_or("worker_chunk")?)
                        .map_err(|_| "worker_chunk")?;
                    if bytes.len() as u64 + b.len() as u64 > *n {
                        return Err("worker_output_limit");
                    }
                    bytes.extend_from_slice(&b);
                }
                Some("end") => {
                    let (name, n, hash, bytes) = current.take().ok_or("worker_output_order")?;
                    if v["name"] != name || bytes.len() as u64 != n || crate::digest(&bytes) != hash
                    {
                        return Err("worker_output_integrity");
                    }
                    // Structural validation, not a second implementation of numerical preparation.
                    let parsed: Value =
                        serde_json::from_slice(&bytes).map_err(|_| "worker_output_schema")?;
                    if ["practice", "championship", "exhibition"].contains(&name.as_str()) {
                        let balls = parsed.as_array().ok_or("worker_stage_schema")?;
                        if balls.is_empty()
                            || balls.len() as u64 > job.limits.max_balls
                            || balls.iter().any(|b| {
                                b["stage"] != name
                                    || !b["id"].is_string()
                                    || b["values"].as_array().is_none_or(|a| {
                                        a.len() != 100
                                            || a.iter()
                                                .any(|x| x.as_f64().is_none_or(|n| !n.is_finite()))
                                    })
                            })
                        {
                            return Err("worker_stage_schema");
                        }
                    }
                    let id = a.preparation_artifact(job, &bytes, &name)?;
                    result.insert(name, json!(id));
                }
                Some("complete") => {
                    if current.is_some() || v["protocol"] != 1 {
                        return Err("worker_output_order");
                    }
                    complete = true;
                }
                Some("error") => {
                    let code = match v["code"].as_str() {
                        Some("materialized_input_limit_snapshot_preserved") => {
                            "materialized_input_limit_snapshot_preserved"
                        }
                        Some("preparation_shape_limit") => "preparation_shape_limit",
                        Some("preparation_expansion_limit") => "preparation_expansion_limit",
                        Some("preparation_period_limit") => "preparation_period_limit",
                        Some("preparation_generated_row_limit") => {
                            "preparation_generated_row_limit"
                        }
                        Some("series_limit") => "series_limit",
                        Some("hopper_ball_limit") => "hopper_ball_limit",
                        Some("cell_byte_limit") => "cell_byte_limit",
                        Some("preparation_artifact_limit") => "preparation_artifact_limit",
                        Some("materialized_runtime_capacity") => "materialized_runtime_capacity",
                        Some("preparation_worker_io_failure") => "preparation_worker_io_failure",
                        Some("json_depth_limit") => "json_depth_limit",
                        Some("sealed_validation_failed") => "sealed_validation_failed",
                        _ => "preparation_validation_failed",
                    };
                    failure = Some(Failure {
                        code,
                        class: if v["class"] == "operational" {
                            "operational"
                        } else {
                            "scientific"
                        },
                        measurement: Value::Null,
                    });
                }
                _ => return Err("worker_frame_schema"),
            }
            Ok(())
        })();
        if let Err(e) = handled {
            failure = Some(e.into());
            break;
        }
        if failure.is_some() {
            break;
        }
    }
    if failure.is_some() {
        child.kill();
    }
    // Closing the receiver unblocks a producer on protocol rejection.
    drop(rx);
    let _ = reader.join();
    let (diagnostic_bytes, heap_oom) = diagnostics.join().unwrap_or((0, false));
    let mut measurement = child.sample();
    measurement["elapsedMs"] = json!(started.elapsed().as_millis() as u64);
    measurement["diagnosticBytes"] = json!(diagnostic_bytes);
    measurement["diagnosticsRetained"] = json!(false);
    measurement["configuredCommittedBytes"] = json!(per_memory * 1024 * 1024);
    measurement["final"] = json!(true);
    if heap_oom {
        if let Some(e) = failure.as_mut() {
            if e.code == "worker_terminated" {
                e.code = "worker_heap_limit";
            }
        }
    }
    if failure.is_none() {
        let required: &[&str] = match job.task.as_str() {
            "structure" => &["structure"],
            "partition" => &["partition"],
            "profile" => &["partition", "profile"],
            "practice" => &["partition", "profile", "dataset", "reconciliation"],
            "finalize" => &[
                "partition",
                "profile",
                "hopper",
                "practice",
                "championship",
                "exhibition",
                "practice-dataset",
                "championship-dataset",
                "exhibition-dataset",
                "practice-reconciliation",
                "championship-reconciliation",
                "exhibition-reconciliation",
            ],
            _ => &[],
        };
        let identities = usize::from(job.task != "structure");
        if result.len() != required.len() + identities
            || (identities > 0 && !result.contains_key("identities"))
            || required.iter().any(|n| !result.contains_key(*n))
        {
            failure = Some("worker_output_incomplete".into());
        }
    }
    if let Some(mut e) = failure {
        e.measurement = measurement;
        return Err(e);
    }
    if !child.exited() {
        child.kill();
    }
    Ok((Value::Object(result), measurement))
}
#[cfg(not(windows))]
pub fn execute(
    _: &Arc<Archive>,
    _: &Job,
    _: &AtomicBool,
    _: usize,
) -> Result<(Value, Value), Failure> {
    Err("preparation_windows_only".into())
}
