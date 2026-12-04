//! One contained public file worker. No credentials or scientific spending policy.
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
pub fn execute(
    a: &Arc<Archive>,
    job: &Job,
    cancel: &AtomicBool,
    slot: usize,
    activity: &crate::observation::Operation,
) -> (Option<Value>, Value, Option<&'static str>) {
    let started = Instant::now();
    let mut measurement = Value::Null;
    let run = (|| -> std::result::Result<Value, &'static str> {
        let directory = a.acquisition_stage(&job.id)?;
        std::fs::create_dir_all(&directory).map_err(|_| "acquisition_storage")?;
        let available = crate::preparation::worker::physical_memory()["availablePhysicalBytes"]
            .as_u64()
            .ok_or("memory_measurement")?;
        if available < 512 * 1024 * 1024 {
            return Err("insufficient_available_memory");
        }
        let exe = std::env::current_exe().map_err(|_| "acquisition_executable")?;
        let mut child = Process::spawn_native_command(
            &exe,
            &format!("\"{}\" --acquisition-worker", exe.display()),
            256,
            slot,
        )?;
        let input = serde_json::to_vec(&tournamentai_file_acquisition::Input {
            definition: job.definition.clone(),
            directory: directory.clone(),
        })
        .map_err(|_| "acquisition_input")?;
        child
            .input
            .write_all(&(input.len() as u32).to_be_bytes())
            .and_then(|_| child.input.write_all(&input))
            .map_err(|_| "acquisition_input")?;
        let (tx, rx) = mpsc::sync_channel(8);
        let output = child.output.take().ok_or("acquisition_output")?;
        let reader = std::thread::spawn(move || {
            let mut r = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                let n = r.by_ref().take(8193).read_until(b'\n', &mut line);
                match n {
                    Ok(0) | Err(_) => break,
                    Ok(_) if line.len() > 8192 => {
                        let _ = tx.send(Err("acquisition_frame_limit"));
                        break;
                    }
                    Ok(_) => {
                        let value =
                            serde_json::from_slice::<Value>(&line).map_err(|_| "acquisition_frame");
                        if tx.send(value).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        let diagnostic = child.diagnostic.take().ok_or("acquisition_diagnostic")?;
        let stderr = std::thread::spawn(move || {
            let mut r = diagnostic;
            let mut b = [0; 4096];
            while r.read(&mut b).is_ok_and(|n| n > 0) {}
        });
        let mut failure = None;
        let mut finished = false;
        let mut progress = 0;
        let mut checkpoint = Instant::now();
        while failure.is_none() && !finished {
            if cancel.load(Ordering::Acquire) {
                failure = Some("cancelled");
                break;
            }
            if checkpoint.elapsed() > Duration::from_secs(90) {
                failure = Some("acquisition_worker_stalled");
                break;
            }
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(Ok(v)) if v["event"] == "finished" => finished = true,
                Ok(Ok(v)) if v["event"] == "progress" => {
                    if let Some(n) = v["receivedBytes"].as_u64().filter(|n| *n >= progress) {
                        progress = n;
                        activity.progress(json!({"receivedBytes":n}));
                        checkpoint = Instant::now();
                        if a.acquisition_progress(&job.id, n, &child.sample()).is_err() {
                            failure = Some("insufficient_storage");
                        }
                    } else {
                        failure = Some("acquisition_frame");
                    }
                }
                Ok(Err(e)) => failure = Some(e),
                Ok(_) => failure = Some("acquisition_frame"),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if child.exited() {
                        failure = Some("acquisition_worker_exit");
                    }
                }
                Err(_) => failure = Some("acquisition_worker_exit"),
            }
        }
        if failure.is_none() {
            let wait = Instant::now();
            while !child.exited() && wait.elapsed() < Duration::from_secs(1) {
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
        let _ = reader.join();
        let _ = stderr.join();
        measurement = child.sample();
        measurement["elapsedMs"] = json!(started.elapsed().as_millis() as u64);
        measurement["receivedBytes"] = json!(progress);
        if let Some(e) = failure {
            return Err(e);
        }
        if measurement["exitCode"] != 0 {
            return Err("acquisition_worker_exit");
        }
        let file = directory.join("manifest.json");
        crate::archive_platform::checked(&file).map_err(|_| "acquisition_manifest")?;
        if std::fs::metadata(&file)
            .map_err(|_| "acquisition_manifest")?
            .len()
            > 131072
        {
            return Err("acquisition_manifest_limit");
        }
        let value: Value =
            serde_json::from_reader(std::fs::File::open(file).map_err(|_| "acquisition_manifest")?)
                .map_err(|_| "acquisition_manifest")?;
        Ok(value)
    })();
    match run {
        Ok(v) => {
            let error = if v["complete"] == true {
                None
            } else {
                Some(match v["error"].as_str() {
                    Some("acquisition_dns_failed") => "acquisition_dns_failed",
                    Some("acquisition_destination_blocked") => "acquisition_destination_blocked",
                    Some("acquisition_network_or_tls_failed") => {
                        "acquisition_network_or_tls_failed"
                    }
                    Some("acquisition_complete_response_required") => {
                        "acquisition_complete_response_required"
                    }
                    Some("acquisition_content_encoding_unsupported") => {
                        "acquisition_content_encoding_unsupported"
                    }
                    Some("acquisition_checksum_mismatch") => "acquisition_checksum_mismatch",
                    Some("acquisition_utf8_required") => "acquisition_utf8_required",
                    Some("acquisition_body_interrupted") => "acquisition_body_interrupted",
                    _ => "acquisition_transfer_failed",
                })
            };
            (Some(v), measurement, error)
        }
        Err(e) => (None, measurement, Some(e)),
    }
}
