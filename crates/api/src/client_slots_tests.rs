//! Unit tests for the per-client concurrency caps.

use super::ClientSlots;

#[test]
fn a_client_holds_at_most_its_slots() {
    let slots = ClientSlots::new(2);
    let first = slots.try_acquire("addr:192.0.2.1");
    let second = slots.try_acquire("addr:192.0.2.1");
    assert!(
        first.is_some() && second.is_some(),
        "two slots fit under a cap of two"
    );
    assert!(
        slots.try_acquire("addr:192.0.2.1").is_none(),
        "the third slot is refused"
    );
    assert!(
        slots.try_acquire("addr:192.0.2.2").is_some(),
        "another client has slots of its own"
    );
}

#[test]
fn dropping_a_slot_gives_it_back() {
    let slots = ClientSlots::new(1);
    let slot = slots.try_acquire("u1").expect("the first slot is free");
    assert!(slots.try_acquire("u1").is_none(), "the only slot is held");
    drop(slot);
    assert_eq!(slots.held_by("u1"), 0, "the slot came back");
    assert_eq!(slots.clients(), 0, "an idle client is forgotten");
    assert!(slots.try_acquire("u1").is_some(), "the slot is free again");
}

#[test]
fn clones_share_the_counts() {
    let slots = ClientSlots::new(1);
    let clone = slots.clone();
    let _slot = slots.try_acquire("u1").expect("the first slot is free");
    assert!(
        clone.try_acquire("u1").is_none(),
        "a clone sees the slot the original handed out"
    );
}
