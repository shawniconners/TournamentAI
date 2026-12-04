//! Operational units and measurements. Never scientific inputs or fingerprints.
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Condvar, Mutex,
};

/// Small shared computational lease. League, preparation and Exhibition remain
/// exclusive classes; one acquisition may coexist within the same owner target.
pub struct Computation {
    pub activity: Arc<crate::observation::Tracker>,
    state: Mutex<ComputeState>,
    changed: Condvar,
    logical_cpus: usize,
    system_cpus: Option<usize>,
    supported: usize,
    store: Option<crate::owner_settings::Store>,
}
struct ComputeState {
    settings: crate::owner_settings::Settings,
    science: usize,
    science_waiting: usize,
    evaluation: bool,
    evaluation_waiting: usize,
    acquisition: bool,
    acquisition_waiting: usize,
    preparation: usize,
    slots: std::collections::BTreeSet<usize>,
    waiting: usize,
}
impl Default for Computation {
    fn default() -> Self {
        let cpus = supported_capacity();
        let mut settings = crate::owner_settings::Settings::initial(cpus);
        settings.paused = false; // Nonpersistent, isolated in-process hosts.
        Self::new(cpus, settings, None)
    }
}
pub struct Lease {
    operation: Option<crate::observation::Operation>,
    owner: Arc<Computation>,
    preparation: bool,
    evaluation: bool,
    acquisition: bool,
    pub slot: usize,
}
impl Computation {
    fn new(
        logical_cpus: usize,
        settings: crate::owner_settings::Settings,
        store: Option<crate::owner_settings::Store>,
    ) -> Self {
        Self {
            activity: Arc::new(crate::observation::Tracker::default()),
            state: Mutex::new(ComputeState {
                settings,
                science: 0,
                science_waiting: 0,
                evaluation: false,
                evaluation_waiting: 0,
                acquisition: false,
                acquisition_waiting: 0,
                preparation: 0,
                slots: Default::default(),
                waiting: 0,
            }),
            changed: Condvar::new(),
            logical_cpus,
            system_cpus: system_logical_cpus(),
            supported: logical_cpus,
            store,
        }
    }
    pub fn for_endpoint(endpoint: &str) -> std::io::Result<Self> {
        let cpus = supported_capacity();
        let (store, settings) = crate::owner_settings::Store::for_endpoint(endpoint, cpus)?;
        Ok(Self::new(cpus, settings, Some(store)))
    }
    fn occupied(s: &ComputeState) -> usize {
        s.science + s.preparation + usize::from(s.evaluation) + usize::from(s.acquisition)
    }
    fn full(&self, s: &ComputeState) -> bool {
        s.settings.paused
            || Self::occupied(s) >= s.settings.computational_workers.min(self.supported)
    }
    pub fn admission_capacity(&self) -> usize {
        let s = self.state.lock().unwrap();
        if s.settings.paused {
            0
        } else {
            s.settings.computational_workers.min(self.supported)
        }
    }
    pub fn dispatch(&self, paused: bool) -> Result<(), &'static str> {
        let mut s = self.state.lock().unwrap();
        let mut next = s.settings.clone();
        next.paused = paused;
        if let Some(store) = &self.store {
            store
                .persist(&next)
                .map_err(|_| "pause_persistence_failed")?;
            if !paused {
                store
                    .clear_pause_request()
                    .map_err(|_| "pause_persistence_failed")?;
            }
        }
        s.settings = next;
        self.changed.notify_all();
        drop(s);
        self.activity.invalidate();
        Ok(())
    }
    pub fn clean_exit(&self) -> std::io::Result<()> {
        self.store
            .as_ref()
            .map_or(Ok(()), |store| store.clean_exit())
    }
    pub fn monitor(&self, offset: usize, limit: usize) -> Result<Value, &'static str> {
        if limit == 0
            || limit > crate::observation::PAGE_SIZE
            || offset > crate::observation::MAX_OPERATIONS
        {
            return Err("monitor_page_limit");
        }
        let mut cached = self.activity.cache.lock().unwrap();
        if cached
            .as_ref()
            .is_none_or(|c| !crate::observation::Tracker::fresh(c))
        {
            if let Ok(s) = self.state.try_lock() {
                *cached = Some(
                    self.activity
                        .sample(self.settings_locked(&s), s.settings.paused),
                );
            }
        }
        Ok(cached.as_ref().map_or_else(||json!({"observationPending":true,"observationAgeMs":0,"dispatchPaused":false,"problems":[],"operations":[],"operationCount":0,"ownerSettings":Value::Null}),|c|crate::observation::Tracker::page(c,offset,limit)))
    }
    pub fn authorized_capacity(&self) -> usize {
        self.state
            .lock()
            .unwrap()
            .settings
            .computational_workers
            .min(self.supported)
    }
    fn reserve_slot(s: &mut ComputeState) -> usize {
        let slot = (0..).find(|i| !s.slots.contains(i)).unwrap();
        s.slots.insert(slot);
        slot
    }
    pub fn owner_update(
        &self,
        update: crate::owner_settings::Update,
    ) -> Result<Value, &'static str> {
        let mut s = self.state.lock().unwrap();
        if update.expected_revision != s.settings.revision {
            return Err("owner_settings_revision_conflict");
        }
        let next = crate::owner_settings::Settings {
            version: crate::owner_settings::VERSION,
            revision: s
                .settings
                .revision
                .checked_add(1)
                .ok_or("owner_settings_revision_limit")?,
            computational_workers: update.computational_workers,
            paused: s.settings.paused,
        };
        next.validate(self.supported)?;
        self.store
            .as_ref()
            .ok_or("owner_settings_persistence_unavailable")?
            .persist(&next)
            .map_err(|_| "owner_settings_persistence_failed")?;
        s.settings = next;
        let value = self.settings_locked(&s);
        self.changed.notify_all();
        drop(s);
        self.activity.invalidate();
        Ok(value)
    }
    fn settings_locked(&self, s: &ComputeState) -> Value {
        let occupied = Self::occupied(s);
        let target = s.settings.computational_workers.min(self.supported);
        json!({"settingsApi":2,"paused":s.settings.paused,"recovery":self.store.as_ref().and_then(|s|s.recovery),"revision":s.settings.revision,"scope":self.store.as_ref().map_or("ephemeral-test",|s|s.scope),"mcpWritable":false,
          "computation":{"systemLogicalCpus":self.system_cpus,"availableLogicalCpus":self.logical_cpus,"cpuCountSample":"runtime startup; available parallelism intersected with current processor-group process affinity","minimumCapacity":1,"supportedMaximum":self.supported,"implementationMaximum":self.supported,
            "capacityBasis":"available logical CPUs; on Windows limited to the current processor-group affinity mask; no fixed worker ceiling","crossProcessorGroupCapacity":false,
            "requestedCapacity":s.settings.computational_workers,"authorizedCapacity":target,"effectiveCapacity":target.max(occupied),"hardwareClamped":s.settings.computational_workers>self.supported,
            "occupiedSlots":occupied,"availableSlots":target.saturating_sub(occupied),"pendingReduction":if occupied>target{Some(json!({"targetCapacity":target,"drainingSlots":occupied-target}))}else{None},
            "occupancy":{"league":s.science,"preparation":s.preparation,"exhibition":usize::from(s.evaluation),"acquisition":usize::from(s.acquisition)},
            "waiting":{"league":s.science_waiting,"preparation":s.waiting,"exhibition":s.evaluation_waiting,"acquisition":s.acquisition_waiting},
            "enforced":true,"reductionPolicy":"natural draining; no new lease above configured capacity","effectiveCapacityMeaning":"temporary envelope including existing holders while draining; never permission for new admissions","availabilityGuaranteesCategoryEligibility":false,"dispatchPaused":s.settings.paused}})
    }
    pub fn owner_settings(&self) -> Value {
        self.settings_locked(&self.state.lock().unwrap())
    }
    pub fn scientific(self: &Arc<Self>, cancel: &AtomicBool) -> Result<Lease, &'static str> {
        self.scientific_for(cancel, None)
    }
    pub fn scientific_for(
        self: &Arc<Self>,
        cancel: &AtomicBool,
        operation: Option<&crate::observation::Operation>,
    ) -> Result<Lease, &'static str> {
        if let Some(o) = operation {
            o.waiting();
        }
        let mut s = self.state.lock().unwrap();
        s.science_waiting += 1;
        while self.full(&s)
            || s.preparation > 0
            || s.waiting > 0
            || s.evaluation
            || s.evaluation_waiting > 0
            || s.acquisition_waiting > 0
        {
            if cancel.load(Ordering::Acquire) {
                s.science_waiting -= 1;
                self.changed.notify_all();
                return Err("cancelled");
            }
            s = self
                .changed
                .wait_timeout(s, std::time::Duration::from_millis(100))
                .unwrap()
                .0;
        }
        s.science_waiting -= 1;
        if cancel.load(Ordering::Acquire) {
            self.changed.notify_all();
            return Err("cancelled");
        }
        s.science += 1;
        let slot = Self::reserve_slot(&mut s);
        if let Some(o) = operation {
            o.acquired(slot);
        }
        Ok(Lease {
            operation: operation.cloned(),
            owner: self.clone(),
            preparation: false,
            evaluation: false,
            acquisition: false,
            slot,
        })
    }
    pub fn preparation(
        self: &Arc<Self>,
        cancel: &AtomicBool,
        concurrency: usize,
    ) -> Result<Lease, &'static str> {
        self.preparation_for(cancel, concurrency, None)
    }
    pub fn preparation_for(
        self: &Arc<Self>,
        cancel: &AtomicBool,
        concurrency: usize,
        operation: Option<&crate::observation::Operation>,
    ) -> Result<Lease, &'static str> {
        if let Some(o) = operation {
            o.waiting();
        }
        let mut s = self.state.lock().unwrap();
        s.waiting += 1;
        while self.full(&s)
            || s.science > 0
            || s.preparation >= concurrency
            || s.evaluation
            || s.evaluation_waiting > 0
            || s.acquisition_waiting > 0
        {
            if cancel.load(Ordering::Acquire) {
                s.waiting -= 1;
                self.changed.notify_all();
                return Err("cancelled");
            }
            s = self
                .changed
                .wait_timeout(s, std::time::Duration::from_millis(100))
                .unwrap()
                .0;
        }
        s.waiting -= 1;
        if cancel.load(Ordering::Acquire) {
            self.changed.notify_all();
            return Err("cancelled");
        }
        let slot = Self::reserve_slot(&mut s);
        s.preparation += 1;
        if let Some(o) = operation {
            o.acquired(slot);
        }
        Ok(Lease {
            operation: operation.cloned(),
            owner: self.clone(),
            preparation: true,
            evaluation: false,
            acquisition: false,
            slot,
        })
    }
    pub fn evaluation(self: &Arc<Self>, cancel: &AtomicBool) -> Result<Lease, &'static str> {
        self.evaluation_for(cancel, None)
    }
    pub fn evaluation_for(
        self: &Arc<Self>,
        cancel: &AtomicBool,
        operation: Option<&crate::observation::Operation>,
    ) -> Result<Lease, &'static str> {
        if let Some(o) = operation {
            o.waiting();
        }
        let mut s = self.state.lock().unwrap();
        s.evaluation_waiting += 1;
        while self.full(&s)
            || s.science > 0
            || s.preparation > 0
            || s.evaluation
            || s.acquisition_waiting > 0
        {
            if cancel.load(Ordering::Acquire) {
                s.evaluation_waiting -= 1;
                self.changed.notify_all();
                return Err("cancelled");
            }
            s = self
                .changed
                .wait_timeout(s, std::time::Duration::from_millis(50))
                .unwrap()
                .0;
        }
        s.evaluation_waiting -= 1;
        if cancel.load(Ordering::Acquire) {
            self.changed.notify_all();
            return Err("cancelled");
        }
        s.evaluation = true;
        let slot = Self::reserve_slot(&mut s);
        if let Some(o) = operation {
            o.acquired(slot);
        }
        Ok(Lease {
            operation: operation.cloned(),
            owner: self.clone(),
            preparation: false,
            evaluation: true,
            acquisition: false,
            slot,
        })
    }
    pub fn acquisition(self: &Arc<Self>, cancel: &AtomicBool) -> Result<Lease, &'static str> {
        self.acquisition_for(cancel, None)
    }
    pub fn acquisition_for(
        self: &Arc<Self>,
        cancel: &AtomicBool,
        operation: Option<&crate::observation::Operation>,
    ) -> Result<Lease, &'static str> {
        if let Some(o) = operation {
            o.waiting();
        }
        let mut s = self.state.lock().unwrap();
        s.acquisition_waiting += 1;
        while self.full(&s) || s.acquisition {
            if cancel.load(Ordering::Acquire) {
                s.acquisition_waiting -= 1;
                self.changed.notify_all();
                return Err("cancelled");
            }
            s = self
                .changed
                .wait_timeout(s, std::time::Duration::from_millis(50))
                .unwrap()
                .0;
        }
        s.acquisition_waiting -= 1;
        if cancel.load(Ordering::Acquire) {
            self.changed.notify_all();
            return Err("cancelled");
        }
        s.acquisition = true;
        let slot = Self::reserve_slot(&mut s);
        if let Some(o) = operation {
            o.acquired(slot);
        }
        Ok(Lease {
            operation: operation.cloned(),
            owner: self.clone(),
            preparation: false,
            evaluation: false,
            acquisition: true,
            slot,
        })
    }
    pub fn snapshot(&self) -> Value {
        let s = self.state.lock().unwrap();
        json!({"scientificComputing":s.science,"scientificWaiting":s.science_waiting,"evaluationComputing":s.evaluation,"evaluationWaiting":s.evaluation_waiting,"acquisitionComputing":s.acquisition,"acquisitionWaiting":s.acquisition_waiting,"preparationComputing":s.preparation,"preparationWaiting":s.waiting,"ownerSettings":self.settings_locked(&s),"policy":"owner lease capacity; one acquisition may overlap League, preparation or Exhibition; other category exclusions unchanged"})
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let mut s = self.owner.state.lock().unwrap();
        if self.acquisition {
            s.acquisition = false;
        } else if self.evaluation {
            s.evaluation = false;
        } else if self.preparation {
            s.preparation -= 1;
        } else {
            s.science -= 1;
        }
        s.slots.remove(&self.slot);
        if let Some(o) = &self.operation {
            o.released();
        }
        self.owner.changed.notify_all();
    }
}

pub const SAMPLE_INTERVAL_MS: u64 = 5_000;
/// Preserve the existing contained-child affinity boundary. In particular, do
/// not advertise all Windows processor groups using a single-group mask API.
pub fn supported_capacity() -> usize {
    let available = std::thread::available_parallelism().map_or(1, usize::from);
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessAffinityMask};
        let (mut allowed, mut system) = (0usize, 0usize);
        // SAFETY: valid current-process pseudo handle and initialized outputs.
        if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut allowed, &mut system) } != 0
            && allowed != 0
        {
            return available.min(allowed.count_ones() as usize);
        }
        // An unavailable affinity query cannot justify extra contained workers.
        1
    }
    #[cfg(not(windows))]
    {
        available
    }
}
#[cfg(windows)]
fn system_logical_cpus() -> Option<usize> {
    use windows_sys::Win32::System::Threading::{GetActiveProcessorCount, ALL_PROCESSOR_GROUPS};
    // SAFETY: no pointers; query the active logical processor count in all groups.
    let count = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) } as usize;
    (count > 0).then_some(count)
}
#[cfg(not(windows))]
fn system_logical_cpus() -> Option<usize> {
    None
}
pub const RESULT_RESERVATION_BYTES: u64 = (2 * crate::package::MAX_RESULT) as u64;

/// Windows accounts CPU over all threads, in 100 ns units. This is not elapsed
/// time, per-attempt attribution, an admission credit, or a hard CPU limit.
#[cfg(windows)]
pub fn process_cpu() -> std::io::Result<(u64, u64)> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: initialized output structures and a valid pseudo process handle.
    if unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error());
    }
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Ok((ticks(user), ticks(kernel)))
}
#[cfg(not(windows))]
pub fn process_cpu() -> std::io::Result<(u64, u64)> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "Windows process measurement only",
    ))
}
pub fn measurement(uptime_ms: u64) -> Value {
    let cpu = process_cpu().ok();
    json!({
        "scope":"runtime process, all threads; excludes clients and child processes",
        "uptimeMs":uptime_ms,
        "cpuUser100ns":cpu.map(|c| c.0),"cpuKernel100ns":cpu.map(|c| c.1),
        "cpuTotal100ns":cpu.map(|c|c.0.saturating_add(c.1)),
        "cpuAvailable":cpu.is_some(),"cpuAccountingUnitNanoseconds":100,
        "cpuResolutionIsNotGuaranteed":true,"perAttemptCpuAvailable":false,
        "strictScientificCpuLimit":false,"workerOccupancyIsNotCpuConsumption":true,
        "durableSampleIntervalMs":SAMPLE_INTERVAL_MS,
        "crashTail":"last checkpoint only; consumption after it is unknown"
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn high_capacity_slots_have_no_bit_width_ceiling_and_acquisition_shares_each_class() {
        let owner = Arc::new(Computation::new(
            64,
            crate::owner_settings::Settings::initial(60),
            None,
        ));
        let stop = AtomicBool::new(false);
        let mut held: Vec<_> = (0..59).map(|_| owner.scientific(&stop).unwrap()).collect();
        let acquisition = owner.acquisition(&stop).unwrap();
        assert_eq!(owner.owner_settings()["computation"]["occupiedSlots"], 60);
        assert_eq!(acquisition.slot, 59);
        drop(held.remove(32));
        let replacement = owner.scientific(&stop).unwrap();
        assert_eq!(replacement.slot, 32);
        drop(replacement);
        drop(held);
        let preparation = owner.preparation(&stop, 60).unwrap();
        assert_ne!(preparation.slot, acquisition.slot);
        drop(preparation);
        let exhibition = owner.evaluation(&stop).unwrap();
        assert_ne!(exhibition.slot, acquisition.slot);
        drop(exhibition);
        drop(acquisition);
        assert_eq!(owner.owner_settings()["computation"]["occupiedSlots"], 0);
        assert!(owner.state.lock().unwrap().slots.is_empty());
    }
    #[cfg(windows)]
    fn persistent(capacity: usize, cpus: usize) -> Arc<Computation> {
        let root = std::env::temp_dir().join(format!(
            "TournamentAI-capacity-unit-{}",
            crate::nonce().unwrap()
        ));
        let (store, mut settings) = crate::owner_settings::Store::open(root, "test", cpus).unwrap();
        settings.computational_workers = capacity;
        settings.paused = false;
        store.persist(&settings).unwrap();
        Arc::new(Computation::new(cpus, settings, Some(store)))
    }
    #[cfg(windows)]
    fn update(c: &Computation, capacity: usize, _bytes: Option<u64>) -> Value {
        c.owner_update(crate::owner_settings::Update {
            expected_revision: c.owner_settings()["revision"].as_u64().unwrap(),
            computational_workers: capacity,
        })
        .unwrap()
    }
    #[cfg(windows)]
    #[test]
    fn live_reduction_drains_real_leases_and_increase_wakes_waiters_without_interruption() {
        use std::{sync::mpsc::channel, time::Duration};
        let c = persistent(4, 8);
        let cancel = Arc::new(AtomicBool::new(false));
        let mut held: Vec<_> = (0..4).map(|_| c.scientific(&cancel).unwrap()).collect();
        let (got, rx) = channel();
        let mut tasks = Vec::new();
        let mut releases = Vec::new();
        for _ in 0..2 {
            let (c, stop, got) = (c.clone(), cancel.clone(), got.clone());
            let (tx, wait) = channel();
            releases.push(tx);
            tasks.push(std::thread::spawn(move || {
                let _lease = c.scientific(&stop).unwrap();
                got.send(()).unwrap();
                wait.recv().unwrap();
            }));
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while c.owner_settings()["computation"]["waiting"]["league"] != 2 {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        let v = update(&c, 2, Some(1));
        let s = &v["computation"];
        assert_eq!(s["requestedCapacity"], 2);
        assert_eq!(s["effectiveCapacity"], 4);
        assert_eq!(s["occupiedSlots"], 4);
        assert_eq!(s["availableSlots"], 0);
        assert_eq!(s["pendingReduction"]["drainingSlots"], 2);
        drop(held.pop());
        assert!(rx.recv_timeout(Duration::from_millis(40)).is_err());
        drop(held.pop());
        assert!(rx.recv_timeout(Duration::from_millis(40)).is_err());
        drop(held.pop());
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(c.owner_settings()["computation"]["occupiedSlots"], 2);
        assert!(c.owner_settings()["computation"]["pendingReduction"].is_null());
        update(&c, 5, None);
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(c.owner_settings()["computation"]["occupiedSlots"], 3);
        for tx in releases {
            tx.send(()).unwrap();
        }
        for task in tasks {
            task.join().unwrap();
        }
        drop(held);
        assert_eq!(c.owner_settings()["computation"]["occupiedSlots"], 0);
    }
    #[cfg(windows)]
    #[test]
    fn mixed_reduction_preserves_acquisition_and_drains_to_its_held_slot() {
        let c = persistent(3, 64);
        let stop = AtomicBool::new(false);
        let acquisition = c.acquisition(&stop).unwrap();
        let a = c.scientific(&stop).unwrap();
        let b = c.scientific(&stop).unwrap();
        let reduced = update(&c, 1, Some(1));
        assert_eq!(
            reduced["computation"]["pendingReduction"]["drainingSlots"],
            2
        );
        drop(a);
        assert_eq!(c.owner_settings()["computation"]["effectiveCapacity"], 2);
        drop(b);
        let state = c.owner_settings();
        assert_eq!(state["computation"]["occupiedSlots"], 1);
        assert_eq!(state["computation"]["availableSlots"], 0);
        assert!(state["computation"]["pendingReduction"].is_null());
        assert_eq!(state["computation"]["occupancy"]["acquisition"], 1);
        drop(acquisition);
        assert_eq!(c.owner_settings()["computation"]["availableSlots"], 1);
    }
    #[cfg(windows)]
    #[test]
    fn every_integer_and_hardware_clamp_are_independent_of_category_policy() {
        let c = persistent(8, 3);
        let s = c.owner_settings();
        assert_eq!(s["computation"]["requestedCapacity"], 8);
        assert_eq!(s["computation"]["authorizedCapacity"], 3);
        assert_eq!(s["computation"]["hardwareClamped"], true);
        assert!(c
            .owner_update(crate::owner_settings::Update {
                expected_revision: 1,
                computational_workers: 4,
            })
            .is_err());
        let c = persistent(1, 8);
        for n in 1..=8 {
            assert_eq!(update(&c, n, None)["computation"]["authorizedCapacity"], n);
        }
        let stop = AtomicBool::new(false);
        update(&c, 3, None);
        let leases: Vec<_> = (0..3).map(|_| c.preparation(&stop, 5).unwrap()).collect();
        assert_eq!(
            c.owner_settings()["computation"]["occupancy"]["preparation"],
            3
        );
        update(&c, 1, None);
        assert_eq!(
            c.owner_settings()["computation"]["pendingReduction"]["drainingSlots"],
            2
        );
        drop(leases);
        let lease = c.evaluation(&stop).unwrap();
        assert_eq!(
            c.owner_settings()["computation"]["occupancy"]["exhibition"],
            1
        );
        drop(lease);
        let lease = c.acquisition(&stop).unwrap();
        assert_eq!(
            c.owner_settings()["computation"]["occupancy"]["acquisition"],
            1
        );
        drop(lease);
        assert_eq!(c.owner_settings()["computation"]["occupiedSlots"], 0);
    }
    #[cfg(windows)]
    #[test]
    fn cancellation_releases_capacity_waiting_counts_and_stale_updates_change_nothing() {
        use std::time::{Duration, Instant};
        let c = persistent(1, 8);
        let stop = Arc::new(AtomicBool::new(false));
        let held = c.scientific(&stop).unwrap();
        let (o, cancel) = (c.clone(), stop.clone());
        let task = std::thread::spawn(move || o.scientific(&cancel).err());
        let deadline = Instant::now() + Duration::from_secs(2);
        while c.owner_settings()["computation"]["waiting"]["league"] != 1 {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        let before = c.owner_settings();
        assert_eq!(
            c.owner_update(crate::owner_settings::Update {
                expected_revision: 99,
                computational_workers: 8,
            })
            .unwrap_err(),
            "owner_settings_revision_conflict"
        );
        assert_eq!(c.owner_settings(), before);
        stop.store(true, Ordering::Release);
        assert_eq!(task.join().unwrap(), Some("cancelled"));
        assert_eq!(c.owner_settings()["computation"]["waiting"]["league"], 0);
        drop(held);
        assert_eq!(c.owner_settings()["computation"]["availableSlots"], 1);
    }
    #[test]
    fn capacity_one_serializes_acquisition_and_all_other_classes_with_cancellable_waiters() {
        use std::sync::mpsc::channel;
        use std::time::Duration;
        let owner = Arc::new(Computation::new(
            supported_capacity(),
            crate::owner_settings::Settings::initial(1),
            None,
        ));
        let cancel = Arc::new(AtomicBool::new(false));
        let science = owner.scientific(&cancel).unwrap();
        let (o, c) = (owner.clone(), cancel.clone());
        let (got, rx) = channel();
        let (release, wait) = channel();
        let task = std::thread::spawn(move || {
            let _lease = o.acquisition(&c).unwrap();
            got.send(()).unwrap();
            wait.recv().unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(80)).is_err());
        drop(science);
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(owner.snapshot()["acquisitionComputing"], true);
        let mut tasks = Vec::new();
        for class in 0..3 {
            let (o, c) = (owner.clone(), cancel.clone());
            tasks.push(std::thread::spawn(move || match class {
                0 => o.scientific(&c).err(),
                1 => o.preparation(&c, 1).err(),
                _ => o.evaluation(&c).err(),
            }));
        }
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(owner.snapshot()["scientificComputing"], 0);
        assert_eq!(owner.snapshot()["evaluationComputing"], false);
        assert_eq!(owner.snapshot()["preparationComputing"], 0);
        cancel.store(true, Ordering::Release);
        for t in tasks {
            assert_eq!(t.join().unwrap(), Some("cancelled"));
        }
        release.send(()).unwrap();
        task.join().unwrap();
        assert_eq!(owner.snapshot()["acquisitionComputing"], false);
    }
    #[test]
    fn exhibition_waits_for_existing_science_then_excludes_both_other_classes() {
        use std::{sync::mpsc::channel, time::Duration};
        let owner = Arc::new(Computation::default());
        let cancel = Arc::new(AtomicBool::new(false));
        let science = owner.scientific(&cancel).unwrap();
        let (got_eval, eval_rx) = channel();
        let (release_eval, eval_release) = channel();
        let o = owner.clone();
        let c = cancel.clone();
        let eval = std::thread::spawn(move || {
            let _lease = o.evaluation(&c).unwrap();
            got_eval.send(()).unwrap();
            let _ = eval_release.recv();
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while owner.snapshot()["evaluationWaiting"] != 1 {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let (got_prep, prep_rx) = channel();
        let (release_prep, prep_release) = channel();
        let o = owner.clone();
        let c = cancel.clone();
        let prep = std::thread::spawn(move || {
            let _lease = o.preparation(&c, 1).unwrap();
            got_prep.send(()).unwrap();
            let _ = prep_release.recv();
        });
        assert!(eval_rx.recv_timeout(Duration::from_millis(30)).is_err());
        assert_eq!(owner.snapshot()["scientificComputing"], 1);
        drop(science);
        eval_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(owner.snapshot()["evaluationComputing"], true);
        assert_eq!(owner.snapshot()["preparationComputing"], 0);
        let (got_science, science_rx) = channel();
        let o = owner.clone();
        let c = cancel.clone();
        let later = std::thread::spawn(move || {
            let _lease = o.scientific(&c).unwrap();
            got_science.send(()).unwrap();
        });
        assert!(prep_rx.recv_timeout(Duration::from_millis(30)).is_err());
        assert!(science_rx.recv_timeout(Duration::from_millis(30)).is_err());
        release_eval.send(()).unwrap();
        eval.join().unwrap();
        prep_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(science_rx.recv_timeout(Duration::from_millis(30)).is_err());
        release_prep.send(()).unwrap();
        prep.join().unwrap();
        science_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        later.join().unwrap();
    }
    #[test]
    fn preparation_leases_share_slots_and_exclude_science() {
        let owner = Arc::new(Computation::default());
        let cancel = Arc::new(AtomicBool::new(false));
        let first = owner.preparation(&cancel, 2).unwrap();
        let second = owner.preparation(&cancel, 2).unwrap();
        assert_ne!(first.slot, second.slot);
        let freed = first.slot;
        drop(first);
        let replacement = owner.preparation(&cancel, 2).unwrap();
        assert_eq!(replacement.slot, freed);
        let other = owner.clone();
        let stop = cancel.clone();
        let science = std::thread::spawn(move || other.scientific(&stop).err());
        std::thread::sleep(std::time::Duration::from_millis(150));
        assert_eq!(owner.snapshot()["scientificComputing"], 0);
        cancel.store(true, Ordering::Release);
        assert_eq!(science.join().unwrap(), Some("cancelled"));
        drop(second);
        drop(replacement);
        assert_eq!(owner.snapshot()["preparationComputing"], 0);
    }
}
#[cfg(test)]
mod monitor_tests {
    use super::*;
    #[test]
    fn cached_observation_tracks_actual_leases_and_dispatch_without_archive_access() {
        let owner = Arc::new(Computation::default());
        let stop = Arc::new(AtomicBool::new(false));
        let op = owner
            .activity
            .track("test-operation".into(), "league", "input", stop.clone());
        let held = owner.scientific_for(&stop, Some(&op)).unwrap();
        let view = owner.monitor(0, 32).unwrap();
        assert_eq!(view["ownerSettings"]["computation"]["occupiedSlots"], 1);
        assert_eq!(view["operations"][0]["slot"], held.slot);
        drop(held);
        // The cache remains a coherent historical observation until expiry/invalidation.
        assert_eq!(
            owner.monitor(0, 32).unwrap()["operations"][0]["occupied"],
            true
        );
        owner.dispatch(true).unwrap();
        let view = owner.monitor(0, 32).unwrap();
        assert_eq!(view["ownerSettings"]["computation"]["occupiedSlots"], 0);
        assert_eq!(view["operations"][0]["state"], "publishing");
        assert_eq!(owner.admission_capacity(), 0);
        let waiting =
            owner
                .activity
                .track("waiting-operation".into(), "acquisition", "", stop.clone());
        let compute = owner.clone();
        let ticket = waiting.clone();
        let cancel = stop.clone();
        let thread = std::thread::spawn(move || compute.acquisition_for(&cancel, Some(&ticket)));
        while owner.owner_settings()["computation"]["waiting"]["acquisition"] == 0 {
            std::thread::yield_now();
        }
        owner.activity.invalidate();
        let view = owner.monitor(0, 32).unwrap();
        assert!(view["operations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["waitingReason"] == "dispatch_paused"));
        owner.dispatch(false).unwrap();
        drop(thread.join().unwrap().unwrap());
        op.finish(None);
        waiting.finish(None);
        owner.activity.invalidate();
        assert_eq!(owner.monitor(0, 32).unwrap()["operationCount"], 0);
        assert!(owner.monitor(0, 33).is_err());
    }
    #[test]
    fn observation_is_bounded_paginated_and_finish_is_idempotent() {
        let tracker = Arc::new(crate::observation::Tracker::default());
        let tickets: Vec<_> = (0..520)
            .map(|n| {
                tracker.track(
                    format!("{n:04}"),
                    "preparation",
                    "task",
                    Arc::new(AtomicBool::new(false)),
                )
            })
            .collect();
        let sample = tracker.sample(json!({}), false);
        let page = crate::observation::Tracker::page(&sample, 0, 32);
        assert_eq!(page["operations"].as_array().unwrap().len(), 32);
        assert_eq!(page["operationCount"], 520);
        assert_eq!(page["omittedOperations"], 8);
        assert_eq!(page["nextOffset"], 32);
        for op in &tickets {
            op.finish(Some("test_problem"));
            op.finish(None);
        }
        let sample = tracker.sample(json!({}), false);
        let page = crate::observation::Tracker::page(&sample, 0, 32);
        assert_eq!(page["operationCount"], 0);
        assert_eq!(page["problems"].as_array().unwrap().len(), 8);
    }
}
