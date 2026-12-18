//! Tier 1: `obs_util::device_enum`, the graphics device enumeration split from
//! `util/windows/device-enum.c.h` (#7145).
//!
//! Every case drives the safe core over the fake [`Host`] in
//! `device_enum_fake`, which records the three steps and the offers in one
//! trace, and pins the branches the C reference takes: a failed factory
//! creation returns without walking, an adapter whose description could not be
//! read is released and skipped without being offered, the callback's `false`
//! ends the walk before the next index is asked for, and the factory is
//! released on every path that created it. The index the callback is given is
//! the C loop's `i`, so it keeps counting across a skipped adapter.

use super::device_enum_fake::{Fake, luid, run};

/// The event the callback records for the adapter at `index`.
fn offer(index: usize) -> String {
    format!("offer:{index}:{}", luid(index))
}

#[test]
fn a_failed_factory_creation_returns_without_walking() {
    let mut host = Fake::new();
    host.factory_fails = true;

    assert!(!run(&mut host, None));
    assert_eq!(host.events(), ["factory:failed"]);
    assert!(host.offers().is_empty());
}

#[test]
fn a_factory_without_adapters_is_still_released() {
    let mut host = Fake::new();

    assert!(run(&mut host, None));
    assert_eq!(
        host.events(),
        ["factory:ok", "enum:0:end", "release-factory"]
    );
    assert!(host.offers().is_empty());
}

#[test]
fn one_adapter_is_offered_with_its_index_and_luid() {
    let mut host = Fake::with_adapters(vec![Some(luid(0))]);

    assert!(run(&mut host, None));
    assert_eq!(
        host.events(),
        [
            "factory:ok".to_string(),
            "enum:0:ok".to_string(),
            "desc:0:ok".to_string(),
            "release-adapter:0".to_string(),
            offer(0),
            "enum:1:end".to_string(),
            "release-factory".to_string(),
        ]
    );
    assert_eq!(host.offers(), [(0, luid(0))]);
}

#[test]
fn a_refused_adapter_ends_the_walk_before_the_next_index() {
    let mut host = Fake::with_adapters(vec![Some(luid(0)), Some(luid(1)), Some(luid(2))]);

    assert!(run(&mut host, Some(1)));
    assert_eq!(
        host.events(),
        [
            "factory:ok".to_string(),
            "enum:0:ok".to_string(),
            "desc:0:ok".to_string(),
            "release-adapter:0".to_string(),
            offer(0),
            "enum:1:ok".to_string(),
            "desc:1:ok".to_string(),
            "release-adapter:1".to_string(),
            offer(1),
            "release-factory".to_string(),
        ]
    );
    assert_eq!(host.offers(), [(0, luid(0)), (1, luid(1))]);
}

#[test]
fn an_undescribed_adapter_is_released_and_skipped() {
    let mut host = Fake::with_adapters(vec![None, Some(luid(1))]);

    assert!(run(&mut host, None));
    assert_eq!(
        host.events(),
        [
            "factory:ok".to_string(),
            "enum:0:ok".to_string(),
            "desc:0:failed".to_string(),
            "release-adapter:0".to_string(),
            "enum:1:ok".to_string(),
            "desc:1:ok".to_string(),
            "release-adapter:1".to_string(),
            offer(1),
            "enum:2:end".to_string(),
            "release-factory".to_string(),
        ]
    );
    assert_eq!(host.offers(), [(1, luid(1))]);
}

#[test]
fn every_adapter_is_offered_when_the_callback_accepts() {
    let mut host = Fake::with_adapters(vec![Some(luid(0)), Some(luid(1)), Some(luid(2))]);

    assert!(run(&mut host, None));
    assert_eq!(host.offers(), [(0, luid(0)), (1, luid(1)), (2, luid(2))]);
    assert_eq!(
        host.events().last().map(String::as_str),
        Some("release-factory")
    );
    assert_eq!(
        host.events()
            .iter()
            .filter(|event| *event == "release-factory")
            .count(),
        1
    );
}

#[test]
fn every_failed_description_is_skipped_and_the_factory_released() {
    let mut host = Fake::with_adapters(vec![None, None]);

    assert!(run(&mut host, None));
    assert!(host.offers().is_empty());
    assert_eq!(
        host.events(),
        [
            "factory:ok".to_string(),
            "enum:0:ok".to_string(),
            "desc:0:failed".to_string(),
            "release-adapter:0".to_string(),
            "enum:1:ok".to_string(),
            "desc:1:failed".to_string(),
            "release-adapter:1".to_string(),
            "enum:2:end".to_string(),
            "release-factory".to_string(),
        ]
    );
}

#[test]
fn the_index_keeps_counting_across_a_skipped_adapter() {
    let mut host = Fake::with_adapters(vec![None, Some(luid(1)), Some(luid(2))]);

    assert!(run(&mut host, Some(2)));
    assert_eq!(host.offers(), [(1, luid(1)), (2, luid(2))]);
    assert_eq!(
        host.events(),
        [
            "factory:ok".to_string(),
            "enum:0:ok".to_string(),
            "desc:0:failed".to_string(),
            "release-adapter:0".to_string(),
            "enum:1:ok".to_string(),
            "desc:1:ok".to_string(),
            "release-adapter:1".to_string(),
            offer(1),
            "enum:2:ok".to_string(),
            "desc:2:ok".to_string(),
            "release-adapter:2".to_string(),
            offer(2),
            "release-factory".to_string(),
        ]
    );
}
