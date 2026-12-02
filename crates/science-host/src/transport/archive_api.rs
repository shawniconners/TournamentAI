use super::*;
use crate::{
    archive::Archive,
    manager::{BatchSpec, JobSpec},
};
use std::path::{Path, PathBuf};

fn archive(host: &Shared) -> Result<Arc<Archive>, &'static str> {
    host.archive.clone().ok_or("archive_unavailable")
}
fn bytes(value: Value) -> Result<Vec<u8>, &'static str> {
    serde_json::to_vec(&value).map_err(|_| "archive_encoding")
}
async fn result(
    host: &Shared,
    endpoint: &Endpoint,
    work: impl FnOnce() -> Result<Vec<u8>, &'static str> + Send + 'static,
) -> Value {
    match tokio::task::spawn_blocking(work)
        .await
        .unwrap_or(Err("archive_worker_failed"))
    {
        Ok(body) => {
            let sha = digest(&body);
            export(host, endpoint, Arc::new(body), sha)
        }
        Err(code) => error(code),
    }
}
fn idle(host: &Shared) -> Result<crate::archive::Maintenance, &'static str> {
    let state = host.state.lock().unwrap();
    let pending = host.batch_upload.lock().unwrap();
    if host.shutting_down.load(Ordering::Acquire) {
        return Err("shutting_down");
    }
    if state.active
        || matches!(
            state.phase,
            Phase::Preparing | Phase::Ready | Phase::Running | Phase::StopRequested
        )
        || pending.is_some()
        || host.manager.busy()
        || host.archive_uploading.load(Ordering::Acquire)
    {
        return Err("runtime_busy");
    }
    archive(host)?.reserve_maintenance()
}
pub(super) async fn dispatch(host: &Shared, endpoint: &Endpoint, request: Request) -> Value {
    let store = match archive(host) {
        Ok(a) => a,
        Err(e) => return error(e),
    };
    match request {
        Request::RuntimeSessions { after, limit } => {
            result(host, endpoint, move || {
                bytes(store.sessions(&after, limit)?)
            })
            .await
        }
        Request::ImplementationList { after, limit } => {
            result(host, endpoint, move || {
                bytes(store.implementations(&after, limit)?)
            })
            .await
        }
        Request::ImplementationGet { id } => {
            result(host, endpoint, move || bytes(store.implementation(&id)?)).await
        }
        Request::ImplementationPreserve { instance } => {
            if instance != host.instance {
                return error("instance_mismatch");
            }
            let permit = match idle(host) {
                Ok(p) => p,
                Err(e) => return error(e),
            };
            result(host, endpoint, move || {
                let _permit = permit;
                bytes(store.preserve_implementation()?)
            })
            .await
        }
        Request::ImplementationExport {
            instance,
            request,
            id,
            destination,
        } => {
            if instance != host.instance {
                return error("instance_mismatch");
            }
            let permit = match idle(host) {
                Ok(p) => p,
                Err(e) => return error(e),
            };
            result(host, endpoint, move || {
                let _permit = permit;
                bytes(store.export_implementation(&request, &id, Path::new(&destination))?)
            })
            .await
        }
        Request::ArchiveStatus => json!({"ok":true,"workspace":store.info()}),
        Request::ArchiveCancelPaused { attempt } => {
            result(host, endpoint, move || {
                bytes(store.cancel_paused(&attempt)?)
            })
            .await
        }
        Request::ArchiveList {
            after,
            through,
            limit,
        } => {
            result(host, endpoint, move || {
                bytes(store.list(after, through, limit)?)
            })
            .await
        }
        Request::ArchiveAttempt { attempt } => {
            result(host, endpoint, move || bytes(store.attempt(&attempt)?)).await
        }
        Request::ArchiveResult { attempt } => {
            result(host, endpoint, move || store.result(&attempt)).await
        }
        Request::ArchiveChampion { champion } => {
            result(host, endpoint, move || bytes(store.champion(&champion)?)).await
        }
        Request::ArchiveOperation { request } => {
            result(host, endpoint, move || bytes(store.operation(&request)?)).await
        }
        Request::ArchiveRun {
            request,
            attempt,
            retry,
        } => {
            let h = host.clone();
            result(host, endpoint, move || {
                if let Some(mut outcome) = store.recovery_lookup(&request, &attempt, retry)? {
                    outcome["replayed"] = json!(true);
                    return bytes(outcome);
                }
                let state = h.state.lock().unwrap();
                let pending = h.batch_upload.lock().unwrap();
                if state.active
                    || matches!(
                        state.phase,
                        Phase::Preparing
                            | Phase::Ready
                            | Phase::Running
                            | Phase::StopRequested
                            | Phase::Completed
                    )
                    || pending.is_some()
                {
                    return Err("single_league_busy");
                }
                bytes(h.manager.run_archived(&request, &attempt, retry)?)
            })
            .await
        }
        Request::ArchiveSubmitDataset {
            request,
            dataset_version,
            seeds,
            mut config,
            workers,
        } => {
            let h = host.clone();
            result(host, endpoint, move || {
                if !crate::manager::valid_id(&request)
                    || seeds.is_empty()
                    || seeds.len() > crate::manager::MAX_JOBS
                    || !crate::application::valid_workers(workers, h.manager.cpu_limit)
                {
                    return Err("batch_schema");
                }
                config
                    .as_object_mut()
                    .ok_or("local_config")?
                    .insert("seed".into(), json!(seeds[0]));
                let package = store.dataset_package(&dataset_version, &config)?;
                let batch = format!("exp-{request}");
                let spec = BatchSpec {
                    batch: batch.clone(),
                    jobs: seeds
                        .into_iter()
                        .enumerate()
                        .map(|(i, seed)| JobSpec {
                            id: format!("{batch}-{i}"),
                            seed,
                            cycles: config["cycles"].as_u64().unwrap_or(0),
                        })
                        .collect(),
                };
                let commitment = crate::application::batch_commitment(
                    &digest(&crate::manager::encode(&spec, &package)),
                    workers,
                );
                if let Some(outcome) = store.request(&format!("batch:{batch}"), &commitment)? {
                    return bytes(outcome);
                }
                let state = h.state.lock().unwrap();
                let pending = h.batch_upload.lock().unwrap();
                if state.active
                    || matches!(
                        state.phase,
                        Phase::Preparing
                            | Phase::Ready
                            | Phase::Running
                            | Phase::StopRequested
                            | Phase::Completed
                    )
                    || pending.is_some()
                {
                    return Err("single_league_busy");
                }
                h.manager.submit_package(
                    spec,
                    package::admit_job(&package)?,
                    &commitment,
                    Some(workers),
                    &package,
                )?;
                bytes(store.operation(&format!("batch:{batch}"))?["outcome"].clone())
            })
            .await
        }
        Request::ArchiveLimit {
            instance,
            bytes: limit,
        } => {
            if instance != host.instance {
                return error("instance_mismatch");
            }
            result(host, endpoint, move || {
                store.set_limit(limit)?;
                bytes(json!({"artifactLimit":limit}))
            })
            .await
        }
        Request::ArchiveVerify => {
            let permit = match idle(host) {
                Ok(p) => p,
                Err(e) => return error(e),
            };
            result(host, endpoint, move || {
                bytes(store.verify_reserved(permit)?)
            })
            .await
        }
        Request::ArchiveBackup {
            instance,
            request,
            destination,
        } => {
            if instance != host.instance {
                return error("instance_mismatch");
            }
            let permit = match idle(host) {
                Ok(p) => p,
                Err(e) => return error(e),
            };
            result(host, endpoint, move || {
                bytes(store.backup_reserved(permit, &request, Path::new(&destination))?)
            })
            .await
        }
        Request::ArchiveRestore {
            instance,
            request,
            source,
            destination,
        } => {
            if instance != host.instance {
                return error("instance_mismatch");
            }
            let permit = match idle(host) {
                Ok(p) => p,
                Err(e) => return error(e),
            };
            result(host, endpoint, move || {
                bytes(store.restore_reserved(
                    permit,
                    &request,
                    Path::new(&source),
                    Path::new(&destination),
                )?)
            })
            .await
        }
        Request::ArchiveImportPrepare {
            request,
            length,
            sha256,
        } => {
            if !crate::manager::valid_id(&request)
                || length == 0
                || length > MAX_PACKAGE
                || !package::valid_digest(&sha256)
            {
                return error("import_schema");
            }
            {
                let _state = host.state.lock().unwrap();
                if host.shutting_down.load(Ordering::Acquire) {
                    return error("shutting_down");
                }
                if let Err(e) = store.check_available() {
                    return error(e);
                }
                if host.archive_uploading.swap(true, Ordering::AcqRel) {
                    return error("transfer_busy");
                }
            }
            let (offer, mut pipe) = match offer(endpoint, length, sha256) {
                Ok(v) => v,
                Err(_) => {
                    host.archive_uploading.store(false, Ordering::Release);
                    return error("bulk_endpoint");
                }
            };
            let offered = offer.clone();
            let h = host.clone();
            tokio::spawn(async move {
                let transfer = async {
                    accept_bulk(&pipe, &AtomicBool::new(false)).await?;
                    header(&mut pipe, &offered.token).await?;
                    let body = receive_body(&mut pipe, length, MAX_PACKAGE).await?;
                    if digest(&body) != offered.sha256 {
                        return Err(io::Error::other("package_digest"));
                    }
                    Ok(body)
                };
                let received = tokio::time::timeout(Duration::from_secs(10), transfer).await;
                let response = match received {
                    Ok(Ok(body)) => {
                        match tokio::task::spawn_blocking(move || store.import(&request, &body))
                            .await
                            .unwrap_or(Err("archive_worker_failed"))
                        {
                            Ok(value) => json!({"ok":true,"import":value}),
                            Err(e) => error(e),
                        }
                    }
                    _ => error("transfer_interrupted"),
                };
                let _ = tokio::time::timeout(
                    Duration::from_secs(1),
                    protocol::write(&mut pipe, &response),
                )
                .await;
                h.archive_uploading.store(false, Ordering::Release);
            });
            json!({"ok":true,"upload":offer})
        }
        _ => unreachable!(),
    }
}

pub(super) fn workspace_path(
    endpoint: &Endpoint,
    explicit: Option<PathBuf>,
) -> Result<PathBuf, &'static str> {
    explicit.map_or_else(
        || {
            crate::archive::default_path(
                endpoint
                    .pipe_name()
                    .rsplit(".Test.")
                    .next()
                    .ok_or("workspace_instance")?,
            )
        },
        Ok,
    )
}
