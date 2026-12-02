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
    serde_json::from_value(v.clone()).map_err(|_| "evaluation_schema")
}
impl Host {
    pub fn evaluation_research(
        self: &Arc<Self>,
        access: &Access,
        tool: &str,
        args: &Value,
    ) -> Result<Value> {
        let a = self.archive.as_ref().ok_or("archive_unavailable")?;
        let reply = |data: Value| -> Result<Value> {
            let v = self.research_reply(a, data);
            if serde_json::to_vec(&v)
                .map_err(|_| "evaluation_encoding")?
                .len()
                > crate::research::MAX_REPLY
            {
                return Err("evaluation_response_limit");
            }
            Ok(v)
        };
        if tool == "tournamentai_evaluation_inspect" {
            let q: Inspect = decode(args)?;
            return reply(a.evaluation_inspect(&q, access.evaluation_results)?);
        }
        if tool == "tournamentai_evaluation_check" {
            let q: Check = decode(args)?;
            let mut checked = a.evaluation_check(&q.spec)?;
            checked.as_object_mut().unwrap().remove("definition");
            return reply(checked);
        }
        if !access.operate {
            return Err("observe_only");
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
        if a.maintenance.load(Ordering::Acquire) {
            return Err("archive_maintenance_busy");
        }
        match tool {
            "tournamentai_evaluation_submit" => {
                let q: Submit = decode(args)?;
                if let Some(job) = a.evaluation_admit(&op, &q.spec, &q.expected_check_digest)? {
                    self.spawn_evaluation(job);
                }
            }
            "tournamentai_evaluation_control" => {
                let q: Control = decode(args)?;
                let job = a.evaluation_control(&op, &q.attempt_id, &q.action)?;
                if q.action == "cancel" {
                    if let Some(c) = self.evaluation_controls.lock().unwrap().get(&q.attempt_id) {
                        c.store(true, Ordering::Release);
                    }
                }
                if let Some(job) = job {
                    self.spawn_evaluation(job);
                }
            }
            _ => return Err("evaluation_tool"),
        };
        reply(a.public_lookup(&op)?.ok_or("archive_operation")?)
    }
    fn spawn_evaluation(self: &Arc<Self>, job: Job) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.evaluation_controls
            .lock()
            .unwrap()
            .insert(job.id.clone(), cancel.clone());
        let host = self.clone();
        let fallback = job.clone();
        let activity =
            self.compute
                .activity
                .track(job.id.clone(), "exhibition", "", cancel.clone());
        let operation = activity.clone();
        let started = std::thread::Builder::new()
            .name("local-exhibition".into())
            .spawn(move || {
                let a = host.archive.as_ref().unwrap();
                let mut lease = None;
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || -> std::result::Result<(Value, Value), worker::Failure> {
                        while !a.evaluation_turn(&job.id)? {
                            if cancel.load(Ordering::Acquire) {
                                return Err("cancelled".into());
                            }
                            std::thread::sleep(std::time::Duration::from_millis(50));
                        }
                        lease = Some(host.compute.evaluation_for(&cancel, Some(&operation))?);
                        a.evaluation_state(&job, "running")?;
                        worker::execute(a, &job, &cancel, lease.as_ref().unwrap().slot)
                    },
                ));
                let (result, measurement, class) = match outcome {
                    Ok(Ok((v, m))) => (Ok(v), m, None),
                    Ok(Err(e)) => (Err(e.code), e.measurement, Some(e.class)),
                    Err(_) => (
                        Err("evaluation_worker_panic"),
                        Value::Null,
                        Some("operational"),
                    ),
                };
                let error = result.as_ref().err().copied();
                let publication_failed = a
                    .evaluation_finish(&job, result, measurement, class)
                    .is_err();
                if publication_failed {
                    let _ = a.evaluation_interrupt(&job.id);
                }
                drop(lease);
                operation.finish(if publication_failed {
                    Some("publication_failed")
                } else {
                    error
                });
                host.evaluation_controls.lock().unwrap().remove(&job.id);
            });
        if started.is_err() {
            activity.finish(Some("worker_spawn"));
            let _ = self.archive.as_ref().unwrap().evaluation_finish(
                &fallback,
                Err("worker_spawn"),
                Value::Null,
                Some("operational"),
            );
            self.evaluation_controls
                .lock()
                .unwrap()
                .remove(&fallback.id);
        }
    }
}
