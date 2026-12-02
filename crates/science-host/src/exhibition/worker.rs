//! Fixed shipped Rust child. Aggregate output is published only as a whole cohort.
use serde_json::{json, Value};
use std::io::{Read, Write};
use tournamentai_exhibition_v1::{canonical, fingerprint, originals, score, shape};
pub fn child_main() -> std::io::Result<()> {
    let result = (|| -> Result<Value, &'static str> {
        let mut header = [0u8; 4];
        std::io::stdin()
            .read_exact(&mut header)
            .map_err(|_| "evaluation_worker_input")?;
        let n = u32::from_be_bytes(header) as usize;
        if n == 0 || n > 128 * 1024 * 1024 {
            return Err("evaluation_input_limit");
        }
        let mut bytes = vec![0; n];
        std::io::stdin()
            .read_exact(&mut bytes)
            .map_err(|_| "evaluation_worker_input")?;
        let v: Value = serde_json::from_slice(&bytes).map_err(|_| "evaluation_worker_input")?;
        if v["protocol"] != 1 || fingerprint(&v["definition"]) != v["evaluationId"] {
            return Err("evaluation_definition_integrity");
        }
        let balls = v["balls"].as_array().ok_or("evaluation_ball")?;
        let mut ids = std::collections::BTreeSet::new();
        let mut values = Vec::with_capacity(balls.len());
        for b in balls {
            if b["stage"] != "exhibition" || !ids.insert(b["id"].as_str().ok_or("evaluation_ball")?)
            {
                return Err("evaluation_stage");
            }
            let a: Vec<f64> =
                serde_json::from_value(b["values"].clone()).map_err(|_| "evaluation_ball")?;
            if a.len() != 100 || a.iter().any(|n| !n.is_finite()) {
                return Err("evaluation_ball");
            }
            values.push(a);
        }
        if balls.len() as u64
            != v["definition"]["exhibition"]["count"]
                .as_u64()
                .ok_or("evaluation_stage")?
            || balls.is_empty()
        {
            return Err("evaluation_stage_integrity");
        }
        let cs = v["candidates"].as_array().ok_or("evaluation_candidate")?;
        let definitions = v["definition"]["candidates"]
            .as_array()
            .ok_or("evaluation_candidate")?;
        if cs.len() != definitions.len() || cs.is_empty() || cs.len() > 64 {
            return Err("evaluation_candidate");
        }
        let mut candidates = Vec::new();
        for (c, d) in cs.iter().zip(definitions) {
            if c["championId"] != d["championId"]
                || c["birth"] != d["controls"]["birth"]
                || c["seed"] != d["controls"]["seed"]
                || c["shape"] != d["controls"]["shape"]
            {
                return Err("evaluation_candidate_integrity");
            }
            let s = shape(&c["shape"])?;
            let champion = tournamentai_gen0_v2::player_from_value(&c["champion"], s)
                .map_err(|_| "evaluation_player")?;
            let before = tournamentai_gen0_v2::canonical_player(&champion);
            if tournamentai_gen0_v2::sha256(&before) != d["championFingerprint"] {
                return Err("evaluation_champion_integrity");
            }
            let controls = originals(s, &c["birth"], c["seed"].as_str().ok_or("evaluation_seed")?)?;
            let result = score(&champion, &controls, s, &values)?;
            if before != tournamentai_gen0_v2::canonical_player(&champion) {
                return Err("evaluation_champion_changed");
            }
            let mut summary = serde_json::to_value(result).map_err(|_| "evaluation_encoding")?;
            summary["kind"] = json!("archived-champion");
            summary["championId"] = c["championId"].clone();
            summary["championFingerprint"] = d["championFingerprint"].clone();
            summary["controlsSpecificationHash"] = d["controlsSpecificationHash"].clone();
            summary["originalFingerprints"] = json!(controls
                .iter()
                .map(tournamentai_gen0_v2::player_fingerprint)
                .collect::<Vec<_>>());
            candidates.push(summary);
        }
        Ok(
            json!({"version":super::VERSION,"baselineVersion":super::BASELINE_VERSION,"metricVersion":super::METRIC_VERSION,"comparisonVersion":super::COMPARISON_VERSION,"evaluationId":v["evaluationId"],"totalBalls":balls.len(),"candidates":candidates,"interpretation":"Descriptive paired comparisons. Negative paired error difference favors the candidate; no independence, significance or predictive-superiority claim. Exposure is supplied separately from the authoritative archive."}),
        )
    })();
    let output = match result {
        Ok(v) => json!({"ok":true,"result":v}),
        Err(e) => json!({"ok":false,"error":e,"class":"scientific"}),
    };
    let bytes = canonical(&output).into_bytes();
    if bytes.len() as u64 > super::RESULT_LIMIT {
        return Err(std::io::Error::other("evaluation_result_limit"));
    }
    std::io::stdout().write_all(&(bytes.len() as u32).to_be_bytes())?;
    std::io::stdout().write_all(&bytes)?;
    std::io::stdout().flush()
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
pub fn execute(
    a: &std::sync::Arc<crate::archive::Archive>,
    job: &super::Job,
    cancel: &std::sync::atomic::AtomicBool,
    slot: usize,
) -> Result<(Value, Value), Failure> {
    use crate::preparation::worker::windows::Process;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};
    let started = Instant::now();
    let request = a.evaluation_request(job)?;
    let bytes = canonical(&request).into_bytes();
    if bytes.len() as u64 > job.policy.max_input_bytes {
        return Err("evaluation_input_limit".into());
    }
    let executable = std::env::current_exe().map_err(|_| "evaluation_executable")?;
    use std::os::windows::fs::OpenOptionsExt;
    let _lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&executable)
        .map_err(|_| "evaluation_executable_lock")?;
    let memory = crate::preparation::worker::physical_memory()["availablePhysicalBytes"]
        .as_u64()
        .ok_or("evaluation_memory_measurement")?;
    if job.policy.memory_mib * 1024 * 1024 > memory * 3 / 4 {
        return Err("insufficient_available_memory".into());
    }
    let args = format!("\"{}\" --exhibition-worker", executable.display());
    let mut child = Process::spawn_command(&executable, &args, job.policy.memory_mib, slot)?;
    let mut input = child
        .input
        .try_clone()
        .map_err(|_| "evaluation_worker_input")?;
    let writer = std::thread::spawn(move || {
        input
            .write_all(&(bytes.len() as u32).to_be_bytes())
            .and_then(|_| input.write_all(&bytes))
    });
    let mut output = child.output.take().unwrap();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        let r = (|| {
            let mut h = [0u8; 4];
            output
                .read_exact(&mut h)
                .map_err(|_| "evaluation_worker_terminated")?;
            let n = u32::from_be_bytes(h) as usize;
            if n == 0 || n as u64 > super::RESULT_LIMIT {
                return Err("evaluation_worker_frame_limit");
            }
            let mut b = vec![0; n];
            output
                .read_exact(&mut b)
                .map_err(|_| "evaluation_worker_terminated")?;
            serde_json::from_slice::<Value>(&b).map_err(|_| "evaluation_worker_frame")
        })();
        let _ = tx.send(r);
    });
    let mut diagnostic = child.diagnostic.take().unwrap();
    let stderr = std::thread::spawn(move || {
        let mut buf = [0; 4096];
        let mut count = 0u64;
        while let Ok(n) = diagnostic.read(&mut buf) {
            if n == 0 {
                break;
            }
            count += n as u64;
        }
        count
    });
    let mut checkpoint = Instant::now();
    let mut failure = None;
    let mut answer = None;
    loop {
        let sample = child.sample();
        if sample["childCpu100ns"].is_null() {
            failure = Some("evaluation_cpu_measurement_unavailable");
            break;
        }
        if cancel.load(Ordering::Acquire) {
            failure = Some("cancelled");
            break;
        }
        if sample["childCpu100ns"]
            .as_u64()
            .is_some_and(|n| n > job.policy.cpu_seconds * 10_000_000)
        {
            failure = Some("evaluation_cpu_limit");
            break;
        }
        if started.elapsed().as_secs() >= job.policy.wall_seconds {
            failure = Some("evaluation_duration_limit");
            break;
        }
        if checkpoint.elapsed() >= Duration::from_secs(5) {
            let mut v = sample.clone();
            v["scope"]=json!("one native Rust evaluation child; CPU includes user/kernel, excludes runtime and clients");
            v["configuredCommittedBytes"] = json!(job.policy.memory_mib * 1024 * 1024);
            v["elapsedMs"] = json!(started.elapsed().as_millis() as u64);
            v["final"] = json!(false);
            v["crashTail"] = json!("Consumption after this checkpoint is unknown.");
            a.evaluation_measurement(&job.id, &v)?;
            checkpoint = Instant::now();
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(v)) => {
                answer = Some(v);
                break;
            }
            Ok(Err(e)) => {
                failure = Some(e);
                break;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => {
                failure = Some("evaluation_worker_terminated");
                break;
            }
        }
    }
    // A scientific response is not successful process termination. Allow the
    // fixed child to exit, then validate final resource accounting as well.
    if failure.is_none() {
        let finishing = Instant::now();
        while !child.exited() && finishing.elapsed() < Duration::from_millis(250) {
            std::thread::sleep(Duration::from_millis(5));
        }
        if !child.exited() {
            failure = Some("evaluation_worker_linger");
        }
    }
    if failure.is_some() {
        child.kill();
    }
    let _ = writer.join();
    let _ = reader.join();
    let stderr_bytes = stderr.join().unwrap_or(0);
    let mut measurement = child.sample();
    measurement["scope"] = json!(
        "one native Rust evaluation child; CPU includes user/kernel, excludes runtime and clients"
    );
    measurement["elapsedMs"] = json!(started.elapsed().as_millis() as u64);
    measurement["final"] = json!(true);
    measurement["stderrBytes"] = json!(stderr_bytes);
    measurement["cpuPollMs"] = json!(50);
    measurement["configuredCommittedBytes"] = json!(job.policy.memory_mib * 1024 * 1024);
    if failure.is_none() {
        if measurement["childCpu100ns"]
            .as_u64()
            .is_some_and(|n| n > job.policy.cpu_seconds * 10_000_000)
        {
            failure = Some("evaluation_cpu_limit");
        } else if started.elapsed().as_secs() >= job.policy.wall_seconds {
            failure = Some("evaluation_duration_limit");
        } else if measurement["exitCode"] != 0 {
            failure = Some("evaluation_worker_terminated");
        }
    }
    if let Some(code) = failure {
        return Err(Failure {
            code,
            class: "operational",
            measurement,
        });
    }
    let answer = answer.ok_or("evaluation_worker_terminated")?;
    if answer["ok"] != true {
        return Err(Failure {
            code: "evaluation_scientific_failure",
            class: "scientific",
            measurement,
        });
    }
    Ok((answer["result"].clone(), measurement))
}
