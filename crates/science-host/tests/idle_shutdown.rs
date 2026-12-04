use tournamentai_science_host::{
    core::{Host, Phase},
    digest,
};
#[test]
fn conditional_shutdown_is_identity_bound_and_prevents_late_starts() {
    let h = Host::new().unwrap();
    h.compute.dispatch(false).unwrap();
    assert!(h.compute.admission_capacity() > 0);
    assert!(h.shutdown_if_idle("wrong", "", false).is_err());
    h.shutdown_if_idle(&h.instance, "", false).unwrap();
    assert_eq!(h.compute.admission_capacity(), 0);
    assert!(h.reserve("late", 1, &digest(b"x")).is_err());
    let h = Host::new().unwrap();
    h.reserve("prepared", 1, &digest(b"x")).unwrap();
    assert!(h.shutdown_if_idle(&h.instance, "prepared", true).is_err());
    {
        let mut s = h.state.lock().unwrap();
        s.active = false;
        s.phase = Phase::Completed;
    }
    assert!(h.shutdown_if_idle(&h.instance, "prepared", false).is_err());
    h.shutdown_if_idle(&h.instance, "prepared", true).unwrap();
    assert!(h.start("prepared").is_err());
}

#[cfg(windows)]
#[test]
fn direct_idle_shutdown_persists_pause_for_the_next_runtime() {
    use std::sync::Arc;
    use tournamentai_science_host::{nonce, resources::Computation, windows::Endpoint};
    let endpoint =
        Endpoint::test_instance(&format!("desktop-test-8e-idle-{}", &nonce().unwrap()[..24])).unwrap();
    {
        let compute = Arc::new(Computation::for_endpoint(endpoint.pipe_name()).unwrap());
        compute.dispatch(false).unwrap();
        let h = Host::with_computation(None, false, compute.clone()).unwrap();
        h.shutdown_if_idle(&h.instance, "", false).unwrap();
        compute.clean_exit().unwrap();
    }
    let restarted = Computation::for_endpoint(endpoint.pipe_name()).unwrap();
    assert_eq!(restarted.admission_capacity(), 0);
    restarted.clean_exit().unwrap();
}
