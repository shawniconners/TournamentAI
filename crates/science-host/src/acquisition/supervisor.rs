//! Contained fixed child; parent publishes only verified complete snapshots.
use super::*;
use crate::{archive::Archive, preparation::worker::windows::Process};
use std::{
    io::{BufRead, BufReader, Read, Write},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
fn read_line(reader: &mut impl BufRead) -> std::result::Result<Option<Value>, &'static str> {
    let mut bytes = Vec::new();
    loop {
        let available = reader.fill_buf().map_err(|_| "acquisition_worker_output")?;
        if available.is_empty() {
            return if bytes.is_empty() {
                Ok(None)
            } else {
                Err("acquisition_worker_frame")
            };
        }
        let n = available
            .iter()
            .position(|b| *b == b'\n')
            .map_or(available.len(), |n| n + 1);
        if bytes.len() + n > 8192 {
            return Err("acquisition_worker_frame_limit");
        }
        let end = available[n - 1] == b'\n';
        bytes.extend_from_slice(&available[..n]);
        reader.consume(n);
        if end {
            return serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|_| "acquisition_worker_frame");
        }
    }
}
fn disk_bytes(path: &std::path::Path) -> std::result::Result<u64, &'static str> {
    let mut total = 0u64;
    for e in std::fs::read_dir(path).map_err(|_| "acquisition_staging_storage")? {
        let e = e.map_err(|_| "acquisition_staging_storage")?;
        if !e
            .file_type()
            .map_err(|_| "acquisition_staging_storage")?
            .is_file()
        {
            return Err("acquisition_staging_file");
        }
        total = total.saturating_add(
            e.metadata()
                .map_err(|_| "acquisition_staging_storage")?
                .len(),
        );
    }
    Ok(total)
}
pub fn execute(
    a: &Arc<Archive>,
    job: &Job,
    cancel: &AtomicBool,
    slot: usize,
) -> (Option<Value>, Value, Option<&'static str>) {
    let started = Instant::now();
    let mut measurement = Value::Null;
    let result = (|| -> std::result::Result<Option<Value>, &'static str> {
        if let Some(prior) = &job.retry_of {
            a.acquisition_archive_interrupted(prior)?;
        }
        let directory = a.acquisition_stage(&job.id)?;
        std::fs::create_dir(&directory).map_err(|_| "acquisition_staging_storage")?;
        let input = tournamentai_acquisition_v1::worker::Input {
            protocol: 1,
            definition: job.definition.clone(),
            grant: job.grant.clone(),
            directory: directory.clone(),
            credential: a.acquisition_secret(job)?,
        };
        let mut bytes = serde_json::to_vec(&input).map_err(|_| "acquisition_worker_input")?;
        drop(input);
        if bytes.len() > 65536 {
            return Err("acquisition_worker_input_limit");
        }
        let available = crate::preparation::worker::physical_memory()["availablePhysicalBytes"]
            .as_u64()
            .ok_or("acquisition_memory_measurement")?;
        if job.grant.limits.memory_mib * 1024 * 1024 > available * 3 / 4 {
            return Err("insufficient_available_memory");
        }
        let executable = std::env::current_exe().map_err(|_| "acquisition_executable")?;
        use std::os::windows::fs::OpenOptionsExt;
        let _lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&executable)
            .map_err(|_| "acquisition_executable_lock")?;
        let args = format!("\"{}\" --acquisition-worker", executable.display());
        let mut child =
            Process::spawn_native_command(&executable, &args, job.grant.limits.memory_mib, slot)?;
        let mut pipe = child
            .input
            .try_clone()
            .map_err(|_| "acquisition_worker_input")?;
        let writer = std::thread::spawn(move || {
            let result = pipe
                .write_all(&(bytes.len() as u32).to_be_bytes())
                .and_then(|_| pipe.write_all(&bytes));
            bytes.fill(0);
            result
        });
        let output = child.output.take().ok_or("acquisition_worker_output")?;
        let (tx, rx) = mpsc::sync_channel(128);
        let reader = std::thread::spawn(move || {
            let mut output = BufReader::new(output);
            loop {
                match read_line(&mut output) {
                    Ok(Some(v)) => {
                        if tx.send(Ok(v)).is_err() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(code) => {
                        let _ = tx.send(Err(code));
                        break;
                    }
                }
            }
        });
        let mut diagnostic = child.diagnostic.take().ok_or("acquisition_worker_output")?;
        let stderr = std::thread::spawn(move || {
            let mut buf = [0; 4096];
            let mut n = 0u64;
            while let Ok(k) = diagnostic.read(&mut buf) {
                if k == 0 {
                    break;
                }
                n += k as u64;
            }
            n
        });
        let mut progress = json!({});
        let mut checkpoint = Instant::now();
        let mut finished = None;
        let mut failure = None;
        loop {
            let sample = child.sample();
            if cancel.load(Ordering::Acquire) {
                failure = Some("cancelled");
                break;
            }
            if sample["childCpu100ns"].as_u64().is_none() {
                failure = Some("acquisition_cpu_measurement_unavailable");
                break;
            }
            if sample["childCpu100ns"]
                .as_u64()
                .is_some_and(|n| n > job.grant.limits.cpu_seconds * 10_000_000)
            {
                failure = Some("acquisition_cpu_limit");
                break;
            }
            if started.elapsed().as_secs() >= job.grant.limits.wall_seconds {
                failure = Some("acquisition_elapsed_limit");
                break;
            }
            if checkpoint.elapsed() >= Duration::from_secs(5) {
                let mut m = sample.clone();
                m["scope"] =
                    json!("one native Rust acquisition child; excludes runtime and clients");
                m["elapsedMs"] = json!(started.elapsed().as_millis() as u64);
                m["final"] = json!(false);
                m["crashTail"] = json!("Consumption after checkpoint unknown");
                if let Err(code) = a.acquisition_measure(&job.id, &m, &progress) {
                    failure = Some(code);
                    break;
                }
                let used = match disk_bytes(&directory) {
                    Ok(v) => v,
                    Err(code) => {
                        failure = Some(code);
                        break;
                    }
                };
                if used
                    > job
                        .grant
                        .limits
                        .max_bytes_per_attempt
                        .saturating_add(job.grant.limits.max_snapshot_bytes)
                        .saturating_add(20 * 1024 * 1024)
                {
                    failure = Some("acquisition_staging_byte_limit");
                    break;
                }
                match crate::archive_platform::free(&a.root) {
                    Ok(free) if free >= job.grant.limits.physical_headroom_bytes => {}
                    Ok(_) => {
                        failure = Some("insufficient_storage");
                        break;
                    }
                    Err(_) => {
                        failure = Some("acquisition_storage_measurement");
                        break;
                    }
                }
                checkpoint = Instant::now();
            }
            let first = rx.recv_timeout(Duration::from_millis(50));
            let mut values = Vec::new();
            match first {
                Ok(v) => values.push(v),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => {
                    if finished.is_none() {
                        failure = Some("acquisition_worker_terminated");
                    }
                    break;
                }
            }
            values.extend(rx.try_iter());
            for value in values {
                match value {
                    Err(code) => {
                        failure = Some(code);
                        break;
                    }
                    Ok(v) => match v["event"].as_str() {
                        Some("progress") => {
                            let c = &v["counts"];
                            if serde_json::from_value::<tournamentai_acquisition_v1::worker::Counts>(c.clone()).is_err(){failure=Some("acquisition_worker_measurement");break;}
                            if c["requests"]
                                .as_u64()
                                .is_none_or(|n| n > job.grant.limits.max_requests_per_attempt)
                                || c["receivedBytes"].as_u64().is_none_or(|n| {
                                    n > job.grant.limits.max_bytes_per_attempt.saturating_add(65536)
                                })
                            {
                                failure = Some("acquisition_worker_measurement");
                                break;
                            }
                            progress = c.clone();
                        }
                        Some("finished") => {
                            finished = Some(v);
                        }
                        _ => {
                            failure = Some("acquisition_worker_frame");
                            break;
                        }
                    },
                }
            }
            if failure.is_some() || finished.is_some() {
                break;
            }
        }
        if failure.is_none() {
            let end = Instant::now();
            while !child.exited() && end.elapsed() < Duration::from_secs(1) {
                std::thread::sleep(Duration::from_millis(5));
            }
            if !child.exited() {
                failure = Some("acquisition_worker_linger");
            }
        }
        if failure.is_some() {
            child.kill();
        }
        drop(rx);
        let _ = writer.join();
        let _ = reader.join();
        let stderr_bytes = stderr.join().unwrap_or(0);
        measurement = child.sample();
        measurement["scope"] = json!(
            "one native Rust acquisition child; CPU user/kernel, excludes runtime and clients"
        );
        measurement["elapsedMs"] = json!(started.elapsed().as_millis() as u64);
        measurement["configuredCommittedBytes"] = json!(job.grant.limits.memory_mib * 1024 * 1024);
        measurement["cpuPollMs"] = json!(50);
        measurement["stderrBytes"] = json!(stderr_bytes);
        measurement["final"] = json!(true);
        measurement["observedProgress"] = progress;
        measurement["stagedBytes"] = json!(disk_bytes(&directory).ok());
        if failure.is_none() && measurement["exitCode"] != 0 {
            failure = Some("acquisition_worker_exit");
        }
        if failure.is_none()
            && measurement["childCpu100ns"]
                .as_u64()
                .is_some_and(|n| n > job.grant.limits.cpu_seconds * 10_000_000)
        {
            failure = Some("acquisition_cpu_limit");
        }
        if let Some(code) = failure {
            return Err(code);
        }
        if finished.as_ref().is_some_and(|v| v["error"].is_string()) {
            return Err("acquisition_worker_input_refused");
        }
        let path = directory.join("manifest.json");
        crate::archive_platform::checked(&path).map_err(|_| "acquisition_worker_manifest")?;
        let size = std::fs::metadata(&path)
            .map_err(|_| "acquisition_worker_manifest")?
            .len();
        if size > 20 * 1024 * 1024 {
            return Err("acquisition_manifest_format_limit");
        }
        let manifest: Value = serde_json::from_reader(
            std::fs::File::open(path).map_err(|_| "acquisition_worker_manifest")?,
        )
        .map_err(|_| "acquisition_worker_manifest")?;
        if manifest["version"] != VERSION {
            return Err("acquisition_worker_manifest");
        }
        Ok(Some(manifest))
    })();
    match result {
        Ok(v) => (v, measurement, None),
        Err(code) => (None, measurement, Some(code)),
    }
}
