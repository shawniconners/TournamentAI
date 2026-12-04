#[cfg(feature = "verification-fixtures")]
use crate::package::MAX_PACKAGE;
use crate::{
    core::{Host, Phase, Shared},
    digest, nonce, package,
    protocol::{self, BulkHeader, Offer, Request},
    windows::Endpoint,
};
use serde_json::{json, Value};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer},
    sync::Semaphore,
};

mod archive_api;
async fn connect(name: &str) -> io::Result<NamedPipeClient> {
    for _ in 0..150 {
        match ClientOptions::new().open(name) {
            Ok(c) => return Ok(c),
            Err(e) if e.raw_os_error() == Some(231) || e.kind() == io::ErrorKind::NotFound => {
                tokio::time::sleep(Duration::from_millis(20)).await
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("connect_timeout"))
}
pub async fn request(endpoint: &Endpoint, request: &Request) -> io::Result<Value> {
    request_timeout(endpoint, request, Duration::from_secs(5)).await
}
pub async fn request_timeout(
    endpoint: &Endpoint,
    request: &Request,
    duration: Duration,
) -> io::Result<Value> {
    tokio::time::timeout(duration, async {
        let mut pipe = connect(endpoint.pipe_name()).await?;
        protocol::write(&mut pipe, request).await?;
        protocol::read(&mut pipe).await
    })
    .await
    .map_err(|_| io::Error::other("request_timeout"))?
}
/// u64 total, then bounded u32-length chunks, followed by a zero terminator.
pub async fn send_body(
    s: &mut (impl tokio::io::AsyncWrite + Unpin),
    body: &[u8],
) -> io::Result<()> {
    s.write_u64(body.len() as u64).await?;
    for c in body.chunks(64 * 1024) {
        s.write_u32(c.len() as u32).await?;
        s.write_all(c).await?;
    }
    s.write_u32(0).await?;
    s.flush().await
}
pub async fn receive_body(
    s: &mut (impl tokio::io::AsyncRead + Unpin),
    length: usize,
    cap: usize,
) -> io::Result<Vec<u8>> {
    if length == 0 || length > cap || s.read_u64().await? != length as u64 {
        return Err(io::Error::other("bulk_length"));
    }
    let mut body = Vec::with_capacity(length);
    loop {
        let n = s.read_u32().await? as usize;
        if n == 0 {
            break;
        }
        if n > 64 * 1024 || body.len().checked_add(n).is_none_or(|n| n > length) {
            return Err(io::Error::other("bulk_chunk"));
        }
        let offset = body.len();
        body.resize(offset + n, 0);
        s.read_exact(&mut body[offset..]).await?;
    }
    if body.len() != length {
        return Err(io::Error::other("bulk_truncated"));
    }
    Ok(body)
}
pub async fn upload(offer: &Offer, body: &[u8]) -> io::Result<Value> {
    tokio::time::timeout(Duration::from_secs(25), async {
        let mut s = connect(&offer.pipe).await?;
        protocol::write(
            &mut s,
            &BulkHeader {
                protocol: protocol::VERSION,
                token: offer.token.clone(),
            },
        )
        .await?;
        send_body(&mut s, body).await?;
        protocol::read(&mut s).await
    })
    .await
    .map_err(|_| io::Error::other("upload_timeout"))?
}
pub async fn download(offer: &Offer) -> io::Result<Vec<u8>> {
    tokio::time::timeout(Duration::from_secs(20), async {
        let mut s = connect(&offer.pipe).await?;
        protocol::write(
            &mut s,
            &BulkHeader {
                protocol: protocol::VERSION,
                token: offer.token.clone(),
            },
        )
        .await?;
        let b = receive_body(&mut s, offer.length, package::MAX_RESULT).await?;
        if digest(&b) != offer.sha256 {
            return Err(io::Error::other("result_digest"));
        }
        Ok(b)
    })
    .await
    .map_err(|_| io::Error::other("download_timeout"))?
}
async fn accept_bulk(pipe: &NamedPipeServer, cancel: &AtomicBool) -> io::Result<()> {
    let connect = pipe.connect();
    tokio::pin!(connect);
    loop {
        tokio::select! {r=&mut connect=>return r,_=tokio::time::sleep(Duration::from_millis(50))=>{if cancel.load(Ordering::Acquire){return Err(io::Error::other("cancelled"));}}}
    }
}
async fn header(pipe: &mut NamedPipeServer, token: &str) -> io::Result<()> {
    let h: BulkHeader = protocol::read(pipe).await?;
    if h.protocol != protocol::VERSION || h.token != token {
        return Err(io::Error::other("bulk_identity"));
    }
    Ok(())
}
fn offer(
    endpoint: &Endpoint,
    length: usize,
    sha256: String,
) -> io::Result<(Offer, NamedPipeServer)> {
    let token = nonce()?;
    let ep = endpoint.bulk(&nonce()?);
    let pipe = ep.listen(true)?;
    Ok((
        Offer {
            pipe: ep.name,
            token,
            length,
            sha256,
        },
        pipe,
    ))
}
#[cfg(feature = "verification-fixtures")]
async fn preparation(host: Shared, mut pipe: NamedPipeServer, offer: Offer) {
    let cancel = host.state.lock().unwrap().cancel.clone();
    let transfer = async {
        accept_bulk(&pipe, &cancel).await?;
        header(&mut pipe, &offer.token).await?;
        let body = receive_body(&mut pipe, offer.length, MAX_PACKAGE).await?;
        if digest(&body) != offer.sha256 {
            return Err(io::Error::other("package_digest"));
        }
        Ok::<_, io::Error>(body)
    };
    let received = tokio::select! {
        r=tokio::time::timeout(Duration::from_secs(10),transfer)=>r.map_err(|_|()).and_then(|r|r.map_err(|_|())),
        _=async {while !cancel.load(Ordering::Acquire){tokio::time::sleep(Duration::from_millis(20)).await;}}=>Err(())
    };
    let result = match received {
        Ok(body) => tokio::task::spawn_blocking(move || {
            package::admit_job(&body).map(|prepared| (prepared, body))
        })
        .await
        .unwrap_or(Err("preparation_panic")),
        Err(()) => {
            // Close the unclaimed/partial endpoint before publishing a terminal
            // state. Never leave an expired offer connectable for an ack timeout.
            drop(pipe);
            host.prepared(Err("transfer_rejected_or_interrupted"));
            return;
        }
    };
    if result.is_err() || cancel.load(Ordering::Acquire) {
        drop(pipe);
        host.prepared_job(result.map(|(prepared, _)| prepared));
        return;
    }
    let (prepared, body) = result.unwrap();
    host.prepared_package(Ok(prepared), Some(body));
    let _ = tokio::time::timeout(
        Duration::from_secs(1),
        protocol::write(&mut pipe, &json!({"ok":true,"status":host.snapshot()})),
    )
    .await;
}
fn error(code: &str) -> Value {
    json!({"ok":false,"error":code})
}
#[cfg(feature = "verification-fixtures")]
async fn batch_preparation(
    host: Shared,
    mut pipe: NamedPipeServer,
    o: Offer,
    batch: String,
    cancel: Arc<AtomicBool>,
) {
    let transfer = async {
        accept_bulk(&pipe, &cancel).await?;
        header(&mut pipe, &o.token).await?;
        let bytes = receive_body(&mut pipe, o.length, MAX_PACKAGE).await?;
        if digest(&bytes) != o.sha256 {
            return Err(io::Error::other("package_digest"));
        }
        Ok(bytes)
    };
    let received = tokio::select! {
        r=tokio::time::timeout(Duration::from_secs(10),transfer)=>r.map_err(|_|"transfer_interrupted").and_then(|v|v.map_err(|_|"transfer_rejected")),
        _=async {while !cancel.load(Ordering::Acquire){tokio::time::sleep(Duration::from_millis(20)).await;}}=>Err("cancelled")
    };
    let admitted = match received {
        Ok(bytes) => {
            let id = batch.clone();
            tokio::task::spawn_blocking(move || {
                crate::manager::admit(&bytes, &id).and_then(|(spec, prepared)| {
                    Ok((spec, prepared, crate::manager::payload(&bytes)?.to_vec()))
                })
            })
            .await
            .unwrap_or(Err("preparation_panic"))
        }
        Err(e) => Err(e),
    };
    let h = host.clone();
    let result = tokio::task::spawn_blocking(move || {
        let mut pending = h.batch_upload.lock().unwrap();
        let result = if cancel.load(Ordering::Acquire) {
            Err("cancelled")
        } else {
            admitted.and_then(|(spec, prepared, package)| {
                let p = pending.as_ref().ok_or("transfer_interrupted")?;
                h.manager
                    .submit_package(spec, prepared, &p.commitment, p.workers, &package)
            })
        };
        *h.batch_error.lock().unwrap() = result.err();
        *pending = None;
        result
    })
    .await
    .unwrap_or(Err("preparation_panic"));
    let response = match result {
        Ok(()) => json!({"ok":true,"manager":host.manager.snapshot()}),
        Err(e) => error(e),
    };
    let _ = tokio::time::timeout(
        Duration::from_secs(1),
        protocol::write(&mut pipe, &response),
    )
    .await;
}
#[cfg(feature = "verification-fixtures")]
fn batch_prepare(
    host: &Shared,
    endpoint: &Endpoint,
    batch: String,
    length: usize,
    sha: String,
    context: Option<(String, usize)>,
) -> Value {
    if context
        .as_ref()
        .is_some_and(|(instance, _)| instance != &host.instance)
    {
        return error("instance_mismatch");
    }
    let workers = context.map(|(_, workers)| workers);
    if workers.is_some_and(|n| !crate::application::valid_workers(n, host.manager.cpu_limit)) {
        return error("worker_limit");
    }
    let commitment = workers.map_or_else(
        || sha.clone(),
        |n| crate::application::batch_commitment(&sha, n),
    );
    if let Some(archive) = &host.archive {
        match archive.request(&format!("batch:{batch}"), &commitment) {
            Ok(Some(outcome)) => return json!({"ok":true,"submitted":true,"archive":outcome}),
            Ok(None) => {}
            Err(error_code) => return error(error_code),
        }
    }
    if !crate::manager::valid_id(&batch)
        || length == 0
        || length > MAX_PACKAGE
        || !package::valid_digest(&sha)
    {
        return error("invalid_prepare");
    }
    // Same lock order as legacy admission/shutdown: state -> pending -> manager.
    let state = host.state.lock().unwrap();
    if let Some(archive) = &host.archive {
        if let Err(e) = archive.check_available() {
            return error(e);
        }
    }
    if host.shutting_down.load(Ordering::Acquire) {
        return error("shutting_down");
    }
    if state.active
        || matches!(
            state.phase,
            Phase::Preparing
                | Phase::Ready
                | Phase::Running
                | Phase::StopRequested
                | Phase::Completed
        )
        || host.exporting.load(Ordering::Acquire)
    {
        return error("single_league_busy");
    }
    let mut pending = host.batch_upload.lock().unwrap();
    if let Some(p) = pending.as_ref() {
        return if p.batch == batch && p.length == length && p.commitment == commitment {
            if workers.is_some() {
                json!({"ok":true,"pending":true})
            } else {
                json!({"ok":true,"upload":p.offer})
            }
        } else if p.batch == batch {
            error("request_conflict")
        } else {
            error("transfer_busy")
        };
    }
    // Fail early for retained IDs; exact duplicate commitments are idempotent.
    if let Some((old, retained)) = host.manager.request(&batch) {
        return if old == commitment {
            if retained {
                json!({"ok":true,"submitted":true})
            } else {
                error("request_released")
            }
        } else {
            error("request_conflict")
        };
    }
    let (o, pipe) = match offer(endpoint, length, sha.clone()) {
        Ok(v) => v,
        Err(_) => return error("bulk_endpoint"),
    };
    let cancel = Arc::new(AtomicBool::new(false));
    *pending = Some(crate::core::BatchUpload {
        batch: batch.clone(),
        length,
        sha,
        offer: Some(o.clone()),
        cancel: cancel.clone(),
        workers,
        commitment,
    });
    *host.batch_error.lock().unwrap() = None;
    tokio::spawn(batch_preparation(
        host.clone(),
        pipe,
        o.clone(),
        batch,
        cancel,
    ));
    json!({"ok":true,"upload":o})
}
fn action(r: Result<(), &'static str>) -> Value {
    match r {
        Ok(()) => json!({"ok":true}),
        Err(e) => error(e),
    }
}
#[cfg(feature = "verification-fixtures")]
fn prepare(
    host: &Shared,
    endpoint: &Endpoint,
    job: String,
    length: usize,
    sha: String,
    expected: Option<(&str, &str, bool)>,
) -> Value {
    let reserved = match expected {
        Some(expected) => host.reserve_checked(&job, length, &sha, expected),
        None => host.reserve(&job, length, &sha),
    };
    let created = matches!(reserved, Ok(true));
    match reserved {
        Err(e) => return error(e),
        Ok(false) => {}
        Ok(true) => match offer(endpoint, length, sha) {
            Ok((o, pipe)) => {
                host.state.lock().unwrap().offer = Some(o.clone());
                tokio::spawn(preparation(host.clone(), pipe, o));
            }
            Err(_) => {
                host.prepared(Err("bulk_endpoint"));
                return error("bulk_endpoint");
            }
        },
    }
    let o = if expected.is_none() || created {
        host.state.lock().unwrap().offer.clone()
    } else {
        None
    };
    json!({"ok":true,"status":host.snapshot(),"upload":o})
}
fn inventory_export(host: &Shared, endpoint: &Endpoint) -> Value {
    if host.inventory_exporting.swap(true, Ordering::AcqRel) {
        return error("transfer_busy");
    }
    let body = serde_json::to_vec(&host.application_snapshot()).unwrap();
    if body.len() > crate::application::MAX_SNAPSHOT {
        host.inventory_exporting.store(false, Ordering::Release);
        return error("snapshot_limit");
    }
    match offer(endpoint, body.len(), digest(&body)) {
        Ok((o, mut pipe)) => {
            let offered = o.clone();
            let h = host.clone();
            tokio::spawn(async move {
                let transfer = async {
                    accept_bulk(&pipe, &AtomicBool::new(false)).await?;
                    header(&mut pipe, &offered.token).await?;
                    send_body(&mut pipe, &body).await
                };
                let _ = tokio::time::timeout(Duration::from_secs(10), transfer).await;
                h.inventory_exporting.store(false, Ordering::Release);
            });
            json!({"ok":true,"download":o})
        }
        Err(_) => {
            host.inventory_exporting.store(false, Ordering::Release);
            error("bulk_endpoint")
        }
    }
}
fn export(host: &Shared, endpoint: &Endpoint, body: Arc<Vec<u8>>, sha: String) -> Value {
    if host.exporting.swap(true, Ordering::AcqRel) {
        return error("transfer_busy");
    }
    match offer(endpoint, body.len(), sha) {
        Ok((o, mut pipe)) => {
            let offered = o.clone();
            let h = host.clone();
            tokio::spawn(async move {
                let transfer = async {
                    accept_bulk(&pipe, &AtomicBool::new(false)).await?;
                    header(&mut pipe, &offered.token).await?;
                    send_body(&mut pipe, &body).await
                };
                let _ = tokio::time::timeout(Duration::from_secs(10), transfer).await;
                drop(pipe);
                drop(body);
                h.exporting.store(false, Ordering::Release);
            });
            json!({"ok":true,"download":o})
        }
        Err(_) => {
            host.exporting.store(false, Ordering::Release);
            error("bulk_endpoint")
        }
    }
}
fn shutdown_deadline(shutdown: &AtomicBool) {
    if !shutdown.swap(true, Ordering::AcqRel) {
        // This is an owner-requested termination deadline, not a science limit or
        // a background service. It survives the requesting window/client closing.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(10));
            unsafe {
                windows_sys::Win32::System::Threading::TerminateProcess(
                    windows_sys::Win32::System::Threading::GetCurrentProcess(),
                    1,
                );
            }
        });
    }
}
async fn dispatch(
    host: &Shared,
    endpoint: &Endpoint,
    shutdown: &AtomicBool,
    req: Request,
) -> Value {
    if (shutdown.load(Ordering::Acquire) || host.shutting_down.load(Ordering::Acquire))
        && !matches!(
            req,
            Request::Status | Request::Shutdown | Request::MonitorObserve { .. }
        )
    {
        return error("shutting_down");
    }
    match req {
        Request::MonitorDetail {
            instance,
            workspace_id,
            view,
            id,
        } => {
            if instance != host.instance {
                return error("instance_mismatch");
            }
            let Some(a) = host
                .archive
                .as_ref()
                .filter(|a| a.id == workspace_id)
                .cloned()
            else {
                return error("workspace_mismatch");
            };
            match tokio::task::spawn_blocking(move || match view.as_str() {
                "recent" => a.monitor_recent(),
                "activity" => a.monitor_detail(id.as_deref().ok_or("activity_identity")?),
                _ => Err("monitor_view"),
            })
            .await
            .unwrap_or(Err("monitor_details_failed"))
            {
                Ok(v) => json!({"ok":true,"result":v}),
                Err(code) => error(code),
            }
        }
        Request::MonitorObserve {
            workspace_path,
            offset,
            limit,
        } => match host.monitor_observe(workspace_path.as_deref(), offset, limit) {
            Ok(v) => json!({"ok":true,"observation":v}),
            Err(code) => error(code),
        },
        Request::MonitorControl {
            instance,
            workspace_id,
            action,
            arguments,
        } => {
            let h = host.clone();
            let shutting_down = action == "shutdown";
            let result = tokio::task::spawn_blocking(move || {
                h.monitor_control(&instance, &workspace_id, &action, arguments)
            })
            .await
            .unwrap_or(Err("monitor_control_failed"));
            if shutting_down && host.shutting_down.load(Ordering::Acquire) {
                shutdown_deadline(shutdown);
            }
            match result {
                Ok(v) => {
                    json!({"ok":true,"result":v})
                }
                Err(code) => error(code),
            }
        }
        Request::OwnerSettingsUpdate { instance, update } => {
            if instance != host.instance {
                return error("instance_mismatch");
            }
            let h = host.clone();
            match tokio::task::spawn_blocking(move || {
                let value = h.compute.owner_update(update)?;
                h.manager.capacity_changed();
                Ok(value)
            })
            .await
            .unwrap_or(Err("owner_settings_worker_failed"))
            {
                Ok(value) => json!({"ok":true,"ownerSettings":value}),
                Err(code) => error(code),
            }
        }
        Request::OwnerShutdown { instance } => {
            let result = host.owner_shutdown(&instance);
            if host.shutting_down.load(Ordering::Acquire) {
                shutdown_deadline(shutdown);
            }
            if let Err(code) = result {
                return error(code);
            }
            json!({"ok":true,"shutdown":{"accepted":true,"scientificWorkCancelled":true,"nextStartPaused":true}})
        }
        Request::Research {
            access,
            tool,
            arguments,
        } => {
            let h = host.clone();
            match tokio::task::spawn_blocking(move || h.research(&access, &tool, &arguments))
                .await
                .unwrap_or(Err("research_worker_failed"))
            {
                Ok(value) => json!({"ok":true,"research":value}),
                Err(code) => error(code),
            }
        }

        archive @ (Request::RuntimeSessions { .. }
        | Request::ImplementationList { .. }
        | Request::ImplementationGet { .. }
        | Request::ImplementationPreserve { .. }
        | Request::ImplementationExport { .. }
        | Request::ArchiveStatus
        | Request::ArchiveList { .. }
        | Request::ArchiveAttempt { .. }
        | Request::ArchiveResult { .. }
        | Request::ArchiveChampion { .. }
        | Request::ArchiveOperation { .. }
        | Request::ArchiveRun { .. }
        | Request::ArchiveCancelPaused { .. }
        | Request::ArchiveVerify
        | Request::ArchiveBackup { .. }
        | Request::ArchiveRestore { .. }) => archive_api::dispatch(host, endpoint, archive).await,
        #[cfg(feature = "verification-fixtures")]
        archive @ (Request::ArchiveImportPrepare { .. } | Request::ArchiveSubmitDataset { .. }) => {
            archive_api::dispatch(host, endpoint, archive).await
        }
        Request::ApplicationCapabilities => {
            let h = host.clone();
            tokio::task::spawn_blocking(move || json!({"ok":true,"capabilities":h.capabilities()}))
                .await
                .unwrap_or_else(|_| error("capabilities_failed"))
        }
        Request::ApplicationSnapshot => {
            let h = host.clone();
            let ep = endpoint.clone();
            tokio::task::spawn_blocking(move || inventory_export(&h, &ep))
                .await
                .unwrap_or_else(|_| error("snapshot_failed"))
        }
        #[cfg(feature = "verification-fixtures")]
        Request::ApplicationBatchPrepare {
            instance,
            batch,
            workers,
            length,
            sha256,
        } => batch_prepare(
            host,
            endpoint,
            batch,
            length,
            sha256,
            Some((instance, workers)),
        ),
        #[cfg(feature = "verification-fixtures")]
        Request::PrepareChecked {
            instance,
            expected_job,
            replace_completed,
            job,
            length,
            sha256,
        } => prepare(
            host,
            endpoint,
            job,
            length,
            sha256,
            Some((&instance, &expected_job, replace_completed)),
        ),
        Request::StartChecked { instance, job } => {
            if instance != host.instance {
                error("instance_mismatch")
            } else {
                match host.start(&job) {
                    Ok(()) => json!({"ok":true,"status":host.snapshot()}),
                    Err(e) => error(e),
                }
            }
        }
        Request::CancelChecked { instance, job } => {
            if instance != host.instance {
                error("instance_mismatch")
            } else {
                match host.cancel(&job) {
                    Ok(()) => json!({"ok":true,"status":host.snapshot()}),
                    Err(e) => error(e),
                }
            }
        }
        Request::ManagerStatus => {
            let pending = host.batch_upload.lock().unwrap();
            json!({"ok":true,"instance":host.instance,"manager":host.manager.snapshot(),"pendingBatch":pending.as_ref().map(|p|&p.batch),"admissionError":*host.batch_error.lock().unwrap()})
        }
        Request::BatchStatus { batch } => match host.manager.batch_status(&batch) {
            Ok(v) => json!({"ok":true,"instance":host.instance,"batch":v}),
            Err(e) => error(e),
        },
        #[cfg(feature = "verification-fixtures")]
        Request::ManagerConfigure { workers } => {
            let pending = host.batch_upload.lock().unwrap();
            if pending.is_some() {
                error("transfer_busy")
            } else {
                action(host.manager.configure(workers))
            }
        }
        #[cfg(feature = "verification-fixtures")]
        Request::BatchPrepare {
            batch,
            length,
            sha256,
        } => batch_prepare(host, endpoint, batch, length, sha256, None),
        Request::JobStatus { job } => match host.manager.status(&job) {
            Ok(s) => json!({"ok":true,"instance":host.instance,"status":s}),
            Err(e) => error(e),
        },
        Request::JobCancel { instance, job } => {
            if instance != host.instance {
                error("instance_mismatch")
            } else {
                action(host.manager.cancel(&job))
            }
        }
        Request::BatchCancel { instance, batch } => {
            if instance != host.instance {
                return error("instance_mismatch");
            }
            let pending = host.batch_upload.lock().unwrap();
            if let Some(p) = pending.as_ref().filter(|p| p.batch == batch) {
                p.cancel.store(true, Ordering::Release);
                json!({"ok":true,"state":"stop_requested"})
            } else {
                action(host.manager.cancel_batch(&batch))
            }
        }
        Request::JobRelease { instance, job } => {
            if instance != host.instance {
                error("instance_mismatch")
            } else if host.exporting.load(Ordering::Acquire) {
                error("transfer_busy")
            } else {
                action(host.manager.release(&job))
            }
        }
        Request::JobMetadata { job } => match host.manager.metadata(&job) {
            Ok((body, sha)) => export(host, endpoint, body, sha),
            Err(e) => error(e),
        },
        Request::JobResult { job } => match host.manager.result(&job) {
            Ok((body, sha)) => export(host, endpoint, body, sha),
            Err(e) => error(e),
        },
        Request::Status => {
            let h = host.clone();
            tokio::task::spawn_blocking(move || json!({"ok":true,"status":h.snapshot()}))
                .await
                .unwrap_or_else(|_| error("status_failed"))
        }
        #[cfg(feature = "verification-fixtures")]
        Request::Prepare {
            job,
            length,
            sha256,
        } => prepare(host, endpoint, job, length, sha256, None),
        Request::Start { job } => match host.start(&job) {
            Ok(()) => json!({"ok":true,"status":host.snapshot()}),
            Err(e) => error(e),
        },
        Request::Cancel { job } => match host.cancel(&job) {
            Ok(()) => json!({"ok":true,"status":host.snapshot()}),
            Err(e) => error(e),
        },
        Request::Result { job } => {
            let (body, sha) = {
                let s = host.state.lock().unwrap();
                if s.job != job {
                    return error("unknown_job");
                }
                if s.phase != Phase::Completed {
                    return error("result_unavailable");
                }
                (s.result.as_ref().unwrap().clone(), s.result_digest.clone())
            };
            if host.exporting.swap(true, Ordering::AcqRel) {
                return error("transfer_busy");
            }
            match offer(endpoint, body.len(), sha) {
                Ok((o, mut pipe)) => {
                    let offered = o.clone();
                    let h = host.clone();
                    tokio::spawn(async move {
                        let transfer = async {
                            accept_bulk(&pipe, &AtomicBool::new(false)).await?;
                            header(&mut pipe, &offered.token).await?;
                            send_body(&mut pipe, &body).await
                        };
                        let _ = tokio::time::timeout(Duration::from_secs(10), transfer).await;
                        drop(pipe);
                        drop(body);
                        h.exporting.store(false, Ordering::Release);
                    });
                    json!({"ok":true,"download":o})
                }
                Err(_) => {
                    host.exporting.store(false, Ordering::Release);
                    error("bulk_endpoint")
                }
            }
        }
        Request::Shutdown => {
            if host
                .archive
                .as_ref()
                .is_some_and(|a| a.preparation_busy().unwrap_or(true))
            {
                return error("preparation_busy");
            }
            if host.resident {
                if let Err(code) = host.owner_shutdown(&host.instance) {
                    return error(code);
                }
            } else {
                host.cancel_all();
            }
            shutdown.store(true, Ordering::Release);
            json!({"ok":true,"status":host.snapshot()})
        }
        Request::ShutdownIfIdle {
            instance,
            job,
            discard_completed,
        } => {
            if let Err(e) = host.shutdown_if_idle(&instance, &job, discard_completed) {
                return error(e);
            }
            shutdown.store(true, Ordering::Release);
            json!({"ok":true,"status":host.snapshot()})
        }
    }
}
pub async fn serve(endpoint: Endpoint) -> io::Result<()> {
    serve_workspace(endpoint, None, None).await
}
pub async fn serve_workspace(
    endpoint: Endpoint,
    path: Option<std::path::PathBuf>,
    fault: Option<String>,
) -> io::Result<()> {
    serve_workspace_resident(endpoint, path, fault, false).await
}
pub async fn serve_workspace_resident(
    endpoint: Endpoint,
    path: Option<std::path::PathBuf>,
    fault: Option<String>,
    resident: bool,
) -> io::Result<()> {
    let mut listener = endpoint.listen(true)?;
    let root = archive_api::workspace_path(&endpoint, path).map_err(io::Error::other)?;
    let archive =
        crate::archive::Archive::open_with_fault(root, fault).map_err(io::Error::other)?;
    let compute = Arc::new(crate::resources::Computation::for_endpoint(
        endpoint.pipe_name(),
    )?);
    let host = Host::with_computation(Some(archive.clone()), resident, compute)?;
    archive
        .begin_session(&host.instance, resident)
        .map_err(io::Error::other)?;
    archive
        .sample_session(&host.instance, &host.operational_measurement(), None)
        .map_err(io::Error::other)?;
    crate::startup::send("ready", true);
    // Installed resident hosts may be started through CLI/MCP as well as the
    // desktop launcher. The optional sibling supplies a tray, never a WebView.
    // Absence/failure is deliberately nonfatal; runtime-only exports stay headless.
    if resident {
        if let (Ok(exe), Some((_, namespace))) =
            (std::env::current_exe(), endpoint.name.rsplit_once(".Test."))
        {
            if let Some(dir) = exe.parent() {
                let companion = dir.join("tournament-ai.exe");
                if companion.is_file() && dir.join("installation-manifest.json").is_file() {
                    use std::os::windows::process::CommandExt;
                    let _ = std::process::Command::new(companion)
                        .arg("--tray-attach")
                        .env("TOURNAMENTAI_SCIENCE_TEST_INSTANCE", namespace)
                        .env("TOURNAMENTAI_RESEARCH_WORKSPACE", &archive.root)
                        .env_remove(crate::startup::ENV)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .creation_flags(0x08000000)
                        .spawn();
                }
            }
        }
    }
    let mut sample_work: Option<tokio::task::JoinHandle<()>> = None;
    let mut last_sample = std::time::Instant::now();
    let shutdown = Arc::new(AtomicBool::new(false));
    let slots = Arc::new(Semaphore::new(16));
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let outcome=async {loop {
        tokio::select! {
            r=listener.connect()=>{
                r?;let next=endpoint.listen(false)?;let mut pipe=std::mem::replace(&mut listener,next);
                let Ok(permit)=slots.clone().try_acquire_owned() else{continue;};
                let h=host.clone();let ep=endpoint.clone();let stop=shutdown.clone();
                tokio::spawn(async move {let _permit=permit;
                    let Ok(Ok(req))=tokio::time::timeout(Duration::from_secs(2),protocol::read::<Request>(&mut pipe)).await else{return;};
                    let duration=if matches!(req,Request::ArchiveBackup{..}|Request::ArchiveRestore{..}|Request::ArchiveVerify|Request::ImplementationPreserve{..}|Request::ImplementationExport{..}){Duration::from_secs(600)}else{Duration::from_secs(10)};
                    let _=tokio::time::timeout(duration,async {
                        let response=dispatch(&h,&ep,&stop,req).await;protocol::write(&mut pipe,&response).await
                    }).await;
                });
            },
            _=tick.tick()=>{
                if host.shutting_down.load(Ordering::Acquire) {shutdown_deadline(&shutdown);}
                if shutdown.load(Ordering::Acquire)||host.expired(){break;}
                if last_sample.elapsed()>=Duration::from_millis(crate::resources::SAMPLE_INTERVAL_MS)
                    && sample_work.as_ref().is_none_or(|h|h.is_finished()) {
                    if let Some(work)=sample_work.take(){let _=work.await;}
                    let a=archive.clone();let h=host.clone();let sample=h.operational_measurement();
                    sample_work=Some(tokio::task::spawn_blocking(move||{
                        let failed=a.sample_session(&h.instance,&sample,None).is_err();
                        h.measurement_persistence_error.store(failed,Ordering::Release);
                    }));last_sample=std::time::Instant::now();
                }
            }
        }
    } Ok::<_,io::Error>(()) }.await;
    drop(listener);
    // Do not tear down the Tokio runtime while the accepted shutdown request
    // is still writing its acknowledgement. Idle/half-open control peers are
    // bounded by their existing read/dispatch timeouts.
    let _drained = tokio::time::timeout(Duration::from_secs(12), slots.acquire_many(16)).await;
    if host.resident {
        // An unrecoverable listener error is not scientific cancellation. Stop
        // admission and finish already accepted queued/running work before exit.
        host.shutting_down.store(true, Ordering::Release);
        while host.active() || host.manager.busy() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    host.cancel_all();
    while host.active() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    host.join();
    if let Some(work) = sample_work {
        let _ = work.await;
    }
    let ending = if outcome.is_err() {
        "listener_error"
    } else if shutdown.load(Ordering::Acquire) {
        "owner_shutdown"
    } else {
        "legacy_idle_expiry"
    };
    let sample = host.operational_measurement();
    let id = host.instance.clone();
    tokio::task::spawn_blocking(move || archive.sample_session(&id, &sample, Some(ending)))
        .await
        .map_err(io::Error::other)?
        .map_err(io::Error::other)?;
    if outcome.is_ok() {
        host.compute.clean_exit()?;
    }
    outcome
}
