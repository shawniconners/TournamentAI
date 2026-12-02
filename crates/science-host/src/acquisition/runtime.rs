use super::*;
use crate::{
    core::Host,
    research::{Access, PublicOperation},
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
fn decode<T: serde::de::DeserializeOwned>(v: &Value) -> std::result::Result<T, &'static str> {
    serde_json::from_value(v.clone()).map_err(|_| "acquisition_schema")
}
impl Host {
    pub fn acquisition_owner(
        self: &Arc<Self>,
        action: &str,
        mut args: Value,
    ) -> std::result::Result<Value, &'static str> {
        let a = self.archive.as_ref().ok_or("archive_unavailable")?;
        let _state = self.state.lock().unwrap();
        if self.shutting_down.load(Ordering::Acquire) || a.maintenance.load(Ordering::Acquire) {
            return Err("runtime_busy");
        }
        match action {
            "acquisition_grant" => a.acquisition_grant(&decode::<Grant>(&args)?),
            "acquisition_status" => a.acquisition_status(),
            "acquisition_credential_set" => {
                crate::archive::preparation::object_keys(&args, &["bindingId", "secret"])?;
                let value = args["secret"].take();
                let Value::String(text) = value else {
                    return Err("acquisition_credential_invalid");
                };
                let secret = acquisition_secret(text)?;
                a.acquisition_credential(
                    args["bindingId"]
                        .as_str()
                        .ok_or("acquisition_credential_binding")?,
                    Some(&secret),
                )
            }
            "acquisition_credential_remove" => {
                crate::archive::preparation::object_keys(&args, &["bindingId"])?;
                a.acquisition_credential(
                    args["bindingId"]
                        .as_str()
                        .ok_or("acquisition_credential_binding")?,
                    None,
                )
            }
            _ => Err("acquisition_owner_action"),
        }
    }
    pub fn acquisition_research(
        self: &Arc<Self>,
        access: &Access,
        tool: &str,
        args: &Value,
    ) -> std::result::Result<Value, &'static str> {
        let a = self.archive.as_ref().ok_or("archive_unavailable")?;
        let reply = |v| {
            let value = self.research_reply(a, v);
            if serde_json::to_vec(&value)
                .map_err(|_| "acquisition_encoding")?
                .len()
                > crate::research::MAX_REPLY
            {
                return Err("acquisition_response_limit");
            }
            Ok(value)
        };
        if tool == "tournamentai_acquisition_inspect" {
            return reply(a.acquisition_inspect(&decode::<Inspect>(args)?)?);
        }
        if tool == "tournamentai_acquisition_check" {
            return reply(a.acquisition_check(&decode::<Check>(args)?.definition)?);
        }
        if !access.operate || !access.remote_acquisition {
            return Err("remote_acquisition_permission_required");
        }
        let op = PublicOperation::new(
            args["operationId"].as_str().ok_or("operation_identity")?,
            tool,
            args,
        )?;
        if let Some(mut old) = a.public_lookup(&op)? {
            old["replayed"] = json!(true);
            return reply(old);
        }
        let _state = self.state.lock().unwrap();
        if let Some(mut old) = a.public_lookup(&op)? {
            old["replayed"] = json!(true);
            return reply(old);
        }
        if self.shutting_down.load(Ordering::Acquire) || a.maintenance.load(Ordering::Acquire) {
            return Err("runtime_busy");
        }
        match tool {
            "tournamentai_acquisition_submit" => {
                let q: Submit = decode(args)?;
                let job = a.acquisition_admit(&op, &q.definition, &q.expected_check_digest)?;
                self.spawn_acquisition(job);
            }
            "tournamentai_acquisition_control" => {
                let q: Control = decode(args)?;
                let job = a.acquisition_control(&op, &q.attempt_id, &q.action)?;
                if q.action == "cancel" {
                    if let Some(c) = self.acquisition_controls.lock().unwrap().get(&q.attempt_id) {
                        c.store(true, Ordering::Release);
                    }
                }
                if let Some(job) = job {
                    self.spawn_acquisition(job);
                }
            }
            _ => return Err("acquisition_tool"),
        }
        reply(a.public_lookup(&op)?.ok_or("archive_operation")?)
    }
    fn spawn_acquisition(self: &Arc<Self>, job: Job) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.acquisition_controls
            .lock()
            .unwrap()
            .insert(job.id.clone(), cancel.clone());
        let host = self.clone();
        let fallback = job.clone();
        let activity =
            self.compute
                .activity
                .track(job.id.clone(), "acquisition", "", cancel.clone());
        let operation = activity.clone();
        let task = std::thread::Builder::new()
            .name("remote-acquisition".into())
            .spawn(move || {
                let a = host.archive.as_ref().unwrap();
                let mut lease = None;
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || -> std::result::Result<_, &'static str> {
                        while !a.acquisition_turn(&job.id)? {
                            if cancel.load(Ordering::Acquire) {
                                return Err("cancelled");
                            }
                            std::thread::sleep(std::time::Duration::from_millis(50));
                        }
                        lease = Some(host.compute.acquisition_for(&cancel, Some(&operation))?);
                        a.acquisition_running(&job)?;
                        Ok(supervisor::execute(
                            a,
                            &job,
                            &cancel,
                            lease.as_ref().unwrap().slot,
                        ))
                    },
                ));
                let (manifest, measurement, error) = match result {
                    Ok(Ok(v)) => v,
                    Ok(Err(code)) => (None, Value::Null, Some(code)),
                    Err(_) => (None, Value::Null, Some("acquisition_worker_panic")),
                };
                if measurement.is_object() {
                    let progress = &measurement["observedProgress"];
                    let _ = a.acquisition_measure(&job.id, &measurement, progress);
                }
                let publication_failed = a
                    .acquisition_finish(&job, manifest, measurement, error)
                    .is_err();
                if publication_failed {
                    let _ = a.acquisition_interrupt(&job.id);
                }
                drop(lease);
                operation.finish(if publication_failed {
                    Some("publication_failed")
                } else {
                    error
                });
                host.acquisition_controls.lock().unwrap().remove(&job.id);
            });
        if task.is_err() {
            activity.finish(Some("worker_spawn"));
            let a = self.archive.as_ref().unwrap();
            let _ = a.acquisition_finish(
                &fallback,
                None,
                Value::Null,
                Some("acquisition_worker_spawn"),
            );
            self.acquisition_controls
                .lock()
                .unwrap()
                .remove(&fallback.id);
        }
    }
}
fn acquisition_secret(s: String) -> std::result::Result<vault::Secret, &'static str> {
    vault::Secret::new(s)
}
