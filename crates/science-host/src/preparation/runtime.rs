use super::*;
use crate::{
    core::Host,
    research::{Access, PublicOperation},
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
type Result<T> = std::result::Result<T, &'static str>;
fn decode<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|_| "preparation_schema")
}
impl Host {
    pub fn preparation_research(
        self: &Arc<Self>,
        _access: &Access,
        tool: &str,
        args: &Value,
    ) -> Result<Value> {
        let a = self.archive.as_ref().ok_or("archive_unavailable")?;
        let reply = |data: Value| -> Result<Value> {
            let v = self.research_reply(a, data);
            if serde_json::to_vec(&v)
                .map_err(|_| "preparation_encoding")?
                .len()
                > MAX_REPLY
            {
                return Err("preparation_response_limit");
            }
            Ok(v)
        };
        if tool == "tournamentai_preparation_inspect" {
            let q: Inspect = decode(args)?;
            return reply(a.preparation_inspect(&q)?);
        }
        if tool == "tournamentai_preparation_check" {
            let q: Check = decode(args)?;
            return reply(a.preparation_check(&q)?);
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
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("shutting_down");
        }
        match tool {
            "tournamentai_preparation_define" => {
                a.preparation_define(&op, &decode::<Define>(args)?)?;
            }
            "tournamentai_preparation_execute" => {
                let q: Execute = decode(args)?;
                let check = Check {
                    workspace_id: q.workspace_id,
                    study_id: q.study_id,
                    task: q.task,
                    options: q.options,
                };
                let job = a.preparation_admit(&op, &check, &q.expected_check_digest)?;
                self.spawn_preparation(job);
            }
            _ => return Err("preparation_tool"),
        };
        reply(a.public_lookup(&op)?.ok_or("archive_operation")?)
    }
    pub fn preparation_attempt_mutation(
        self: &Arc<Self>,
        op: &PublicOperation,
        tool: &str,
        args: &Value,
    ) -> Result<Option<Value>> {
        let a = self.archive.as_ref().ok_or("archive_unavailable")?;
        let id = args["attemptId"].as_str().ok_or("preparation_record_id")?;
        if a.preparation_job(id).is_err() {
            return Ok(None);
        }
        if tool == "tournamentai_attempt_cancel" {
            let receipt = a.preparation_cancel(op, id)?;
            if let Some(c) = self.preparation_controls.lock().unwrap().get(id) {
                c.store(true, Ordering::Release);
            }
            return Ok(Some(receipt));
        }
        if tool == "tournamentai_attempt_recover" {
            let job = a.preparation_recover(
                op,
                id,
                args["action"].as_str().ok_or("preparation_retry_state")?,
            )?;
            self.spawn_preparation(job);
            return a.public_lookup(op);
        }
        Ok(None)
    }
    fn spawn_preparation(self: &Arc<Self>, job: Job) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.preparation_controls
            .lock()
            .unwrap()
            .insert(job.id.clone(), cancel.clone());
        let host = self.clone();
        let fallback = job.clone();
        let activity =
            self.compute
                .activity
                .track(job.id.clone(), "preparation", &job.task, cancel.clone());
        self.describe_activity(&activity, &job.id);
        let operation = activity.clone();
        let started = std::thread::Builder::new()
            .name("local-preparation".into())
            .spawn(move || {
                let a = host.archive.as_ref().unwrap();
                let mut held_lease = None;
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || -> std::result::Result<(Value, Value), worker::Failure> {
                        held_lease = Some(host.compute.preparation_for(
                            &cancel,
                            job.limits.concurrency,
                            Some(&operation),
                        )?);
                        if a.preparation_attempt(&job.id)?["state"] == "stopped" {
                            return Err("cancelled".into());
                        }
                        a.preparation_state(&job.id, "running")?;

                        worker::execute(a, &job, &cancel, held_lease.as_ref().unwrap().slot)
                    },
                ));
                let result = match outcome {
                    Ok(v) => v,
                    Err(_) => Err(worker::Failure::from("preparation_worker_panic")),
                };
                let (value, measurement, class) = match result {
                    Ok((v, m)) => (Ok(v), m, None),
                    Err(e) => (Err(e.code), e.measurement, Some(e.class)),
                };
                let error = value.as_ref().err().copied();
                let failed = a
                    .preparation_finish(&job, value, measurement, class)
                    .is_err();
                if failed {
                    let _ = a.preparation_state(&job.id, "interrupted");
                }
                drop(held_lease);
                operation.finish(if failed {
                    Some("publication_failed")
                } else {
                    error
                });
                host.preparation_controls.lock().unwrap().remove(&job.id);
            });
        if started.is_err() {
            activity.finish(Some("worker_spawn"));
            let a = self.archive.as_ref().unwrap();
            let _ = a.preparation_finish(
                &fallback,
                Err("worker_spawn"),
                Value::Null,
                Some("operational"),
            );
            self.preparation_controls
                .lock()
                .unwrap()
                .remove(&fallback.id);
        }
    }
}
