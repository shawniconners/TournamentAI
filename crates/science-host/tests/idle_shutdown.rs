use tournamentai_science_host::{
    core::{Host, Phase},
    digest,
};
#[test]
fn conditional_shutdown_is_identity_bound_and_prevents_late_starts() {
    let h = Host::new().unwrap();
    assert!(h.shutdown_if_idle("wrong", "", false).is_err());
    h.shutdown_if_idle(&h.instance, "", false).unwrap();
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
