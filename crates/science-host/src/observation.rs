//! Bounded, process-local operational metadata. No archive reads, artifacts or writes.
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

pub const MAX_OPERATIONS: usize = 512;
pub const PAGE_SIZE: usize = 32;
pub struct Tracker {
    state: Mutex<State>,
    pub(crate) cache: Mutex<Option<Cache>>,
}
struct State {
    operations: BTreeMap<String, Entry>,
    omitted: usize,
    problems: VecDeque<Value>,
}
struct Entry {
    kind: &'static str,
    task: String,
    began: Instant,
    phase: &'static str,
    slot: Option<usize>,
    cancel: Arc<AtomicBool>,
    detail: Value,
    progress: Value,
}
pub(crate) struct Cache {
    pub at: Instant,
    pub owner: Value,
    pub paused: bool,
    pub operations: Vec<Value>,
    pub omitted: usize,
    pub problems: Vec<Value>,
}
#[derive(Clone)]
pub struct Operation(Arc<Ticket>);
struct Ticket {
    tracker: Arc<Tracker>,
    id: String,
    listed: bool,
    finished: AtomicBool,
}
impl Default for Tracker {
    fn default() -> Self {
        Self {
            state: Mutex::new(State {
                operations: BTreeMap::new(),
                omitted: 0,
                problems: VecDeque::new(),
            }),
            cache: Mutex::new(None),
        }
    }
}
impl Tracker {
    pub fn track(
        self: &Arc<Self>,
        id: String,
        kind: &'static str,
        task: &str,
        cancel: Arc<AtomicBool>,
    ) -> Operation {
        let mut s = self.state.lock().unwrap();
        let listed = s.operations.len() < MAX_OPERATIONS;
        if listed {
            s.operations.insert(
                id.clone(),
                Entry {
                    kind,
                    task: task.chars().take(32).collect(),
                    began: Instant::now(),
                    phase: "queued",
                    slot: None,
                    cancel,
                    detail: Value::Null,
                    progress: Value::Null,
                },
            );
        } else {
            s.omitted += 1;
        }
        Operation(Arc::new(Ticket {
            tracker: self.clone(),
            id,
            listed,
            finished: AtomicBool::new(false),
        }))
    }
    pub fn kind(&self, id: &str) -> Option<&'static str> {
        self.state
            .lock()
            .unwrap()
            .operations
            .get(id)
            .map(|e| e.kind)
    }
    pub fn clear_problems(&self) {
        self.state.lock().unwrap().problems.clear();
        self.invalidate();
    }
    pub fn invalidate(&self) {
        *self.cache.lock().unwrap() = None;
    }
    pub(crate) fn sample(&self, owner: Value, paused: bool) -> Cache {
        let s = self.state.lock().unwrap();
        let operations=s.operations.iter().map(|(id,e)|{
   let reason=if e.slot.is_some()||e.phase=="publishing"{None}else if e.phase=="preparing"{Some("input_transfer")}else if e.phase=="ready"{Some("waiting_for_start")}else if paused{Some("dispatch_paused")}else if owner["computation"]["availableSlots"]==0{Some(if !owner["computation"]["pendingReduction"].is_null(){"capacity_draining"}else{"owner_capacity"})}else if e.phase=="queued"{Some(if e.kind=="league"{"league_pool_queue"}else{"category_queue"})}else {
    let o=&owner["computation"]["occupancy"];let w=&owner["computation"]["waiting"];
    Some(if e.kind=="acquisition"{"previous_acquisition"}else if w["acquisition"].as_u64().unwrap_or(0)>0{"acquisition_priority"}else if e.kind!="league"&&o["league"].as_u64().unwrap_or(0)>0{"league_exclusion"}else if e.kind!="preparation"&&(o["preparation"].as_u64().unwrap_or(0)>0||w["preparation"].as_u64().unwrap_or(0)>0){"preparation_exclusion"}else if e.kind!="exhibition"&&(o["exhibition"].as_u64().unwrap_or(0)>0||w["exhibition"].as_u64().unwrap_or(0)>0){"exhibition_exclusion"}else if e.kind=="preparation"&&o["preparation"].as_u64().unwrap_or(0)>0{"preparation_policy_limit"}else{"awaiting_dispatch"})
   };
   json!({"id":id,"kind":e.kind,"task":e.task,"label":e.detail["label"],"decisionId":e.detail["decisionId"],"createdAt":e.detail["createdAt"],"progress":e.progress,"state":if e.cancel.load(Ordering::Acquire){"stop_requested"}else{e.phase},"occupied":e.slot.is_some(),"slot":e.slot,"elapsedMs":e.began.elapsed().as_millis() as u64,"waitingReason":reason})
  }).collect();
        Cache {
            at: Instant::now(),
            owner,
            paused,
            operations,
            omitted: s.omitted,
            problems: s.problems.iter().cloned().collect(),
        }
    }
    pub(crate) fn page(cache: &Cache, offset: usize, limit: usize) -> Value {
        let end = (offset.saturating_add(limit)).min(cache.operations.len());
        let start = offset.min(end);
        json!({"ownerSettings":cache.owner,"dispatchPaused":cache.paused,"observationAgeMs":cache.at.elapsed().as_millis() as u64,"cacheIntervalMs":1000,"operations":cache.operations[start..end],"operationCount":cache.operations.len()+cache.omitted,"omittedOperations":cache.omitted,"offset":start,"nextOffset":if end<cache.operations.len(){Some(end)}else{None},"problems":cache.problems})
    }
    pub(crate) fn fresh(cache: &Cache) -> bool {
        cache.at.elapsed() < Duration::from_secs(1)
    }
}
impl Operation {
    pub fn describe(&self, detail: Value) {
        if let Some(e) = self
            .0
            .tracker
            .state
            .lock()
            .unwrap()
            .operations
            .get_mut(&self.0.id)
        {
            e.detail = detail;
        }
    }
    pub fn progress(&self, progress: Value) {
        if let Some(e) = self
            .0
            .tracker
            .state
            .lock()
            .unwrap()
            .operations
            .get_mut(&self.0.id)
        {
            e.progress = progress;
        }
    }

    pub fn id(&self) -> &str {
        &self.0.id
    }
    pub fn stage(&self, phase: &'static str) {
        if let Some(e) = self
            .0
            .tracker
            .state
            .lock()
            .unwrap()
            .operations
            .get_mut(&self.0.id)
        {
            e.phase = phase;
        }
    }
    pub fn waiting(&self) {
        if let Some(e) = self
            .0
            .tracker
            .state
            .lock()
            .unwrap()
            .operations
            .get_mut(&self.0.id)
        {
            e.phase = "waiting";
        }
    }
    pub fn acquired(&self, slot: usize) {
        if let Some(e) = self
            .0
            .tracker
            .state
            .lock()
            .unwrap()
            .operations
            .get_mut(&self.0.id)
        {
            e.slot = Some(slot);
            e.phase = "running";
        }
    }
    pub fn released(&self) {
        if let Some(e) = self
            .0
            .tracker
            .state
            .lock()
            .unwrap()
            .operations
            .get_mut(&self.0.id)
        {
            e.slot = None;
            e.phase = "publishing";
        }
    }
    pub fn finish(&self, error: Option<&str>) {
        self.0.finish(error);
    }
}
impl Ticket {
    fn finish(&self, error: Option<&str>) {
        if self.finished.swap(true, Ordering::AcqRel) {
            return;
        }
        let mut s = self.tracker.state.lock().unwrap();
        if self.listed {
            if s.operations.remove(&self.id).is_some() {
                if let Some(code) = error.filter(|e| *e != "cancelled") {
                    s.problems.push_front(json!({"operationId":self.id,"code":code.chars().take(80).collect::<String>()}));
                    s.problems.truncate(8);
                }
            }
        } else {
            s.omitted = s.omitted.saturating_sub(1);
        }
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        self.finish(None);
    }
}
