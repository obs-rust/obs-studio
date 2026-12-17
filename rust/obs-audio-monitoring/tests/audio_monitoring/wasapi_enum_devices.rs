//! Tier 1 tests for `obs_audio_monitoring::wasapi_enum_devices`: the Windows
//! WASAPI monitor's device enumeration,
//! `libobs/audio-monitoring/win32/wasapi-enum-devices.c.h` (#7051).
//!
//! Each test drives the fake host (`wasapi_enum_fake.rs`) and asserts the C's
//! branch order, the strings the callback was given and what `devices_match()`
//! answered. The Tier 3 parity test compares the same scenarios against the
//! unchanged C original.

use obs_audio_monitoring::wasapi_enum_devices;

use super::wasapi_enum_fake::Fake;

#[test]
fn two_devices_are_walked_in_index_order() {
    let mut fake = Fake::new();

    wasapi_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "enum_endpoints",
            "endpoint_count",
            "item",
            "device_id",
            "open_property_store",
            "friendly_name",
            "callback:Speakers:id-0",
            "clear_name",
            "release_store",
            "release_device",
            "free_id",
            "item",
            "device_id",
            "open_property_store",
            "friendly_name",
            "callback:Headphones:id-1",
            "clear_name",
            "release_store",
            "release_device",
            "free_id",
            "release_enumerator",
            "release_collection",
        ]
    );
    assert_eq!(
        fake.callbacks,
        vec![
            ("Speakers".to_owned(), "id-0".to_owned()),
            ("Headphones".to_owned(), "id-1".to_owned()),
        ]
    );
}

#[test]
fn a_false_callback_ends_the_walk_after_the_first_device() {
    let mut fake = Fake::new();
    fake.callback_continue = false;

    wasapi_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "enum_endpoints",
            "endpoint_count",
            "item",
            "device_id",
            "open_property_store",
            "friendly_name",
            "callback:Speakers:id-0",
            "clear_name",
            "release_store",
            "release_device",
            "free_id",
            "release_enumerator",
            "release_collection",
        ]
    );
    assert_eq!(fake.callbacks.len(), 1);
}

#[test]
fn without_an_enumerator_nothing_else_runs() {
    let mut fake = Fake::new();
    fake.create_fails = true;

    wasapi_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(fake.trace, vec!["create_enumerator"]);
    assert!(fake.callbacks.is_empty());
}

#[test]
fn a_failing_endpoint_enumeration_releases_the_enumerator() {
    let mut fake = Fake::new();
    fake.enum_fails = true;

    wasapi_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(
        fake.trace,
        vec!["create_enumerator", "enum_endpoints", "release_enumerator"]
    );
    assert!(fake.callbacks.is_empty());
}

#[test]
fn a_failing_endpoint_count_releases_the_enumerator_before_the_collection() {
    let mut fake = Fake::new();
    fake.count_fails = true;

    wasapi_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "enum_endpoints",
            "endpoint_count",
            "release_enumerator",
            "release_collection",
        ]
    );
    assert!(fake.callbacks.is_empty());
}

#[test]
fn an_item_that_fails_skips_the_device_and_keeps_walking() {
    let mut fake = Fake::new();
    fake.item_fails[0] = true;

    wasapi_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "enum_endpoints",
            "endpoint_count",
            "item",
            "item",
            "device_id",
            "open_property_store",
            "friendly_name",
            "callback:Headphones:id-1",
            "clear_name",
            "release_store",
            "release_device",
            "free_id",
            "release_enumerator",
            "release_collection",
        ]
    );
    assert_eq!(
        fake.callbacks,
        vec![("Headphones".to_owned(), "id-1".to_owned())]
    );
}

#[test]
fn a_failing_id_read_skips_the_device_and_frees_nothing() {
    let mut fake = Fake::new();
    fake.get_id_fails[0] = true;

    wasapi_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "enum_endpoints",
            "endpoint_count",
            "item",
            "device_id",
            "release_device",
            "item",
            "device_id",
            "open_property_store",
            "friendly_name",
            "callback:Headphones:id-1",
            "clear_name",
            "release_store",
            "release_device",
            "free_id",
            "release_enumerator",
            "release_collection",
        ]
    );
    assert_eq!(fake.callbacks.len(), 1);
}

#[test]
fn a_failing_property_store_skips_the_device_after_releasing_its_id() {
    let mut fake = Fake::new();
    fake.open_store_fails[0] = true;

    wasapi_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "enum_endpoints",
            "endpoint_count",
            "item",
            "device_id",
            "open_property_store",
            "release_device",
            "free_id",
            "item",
            "device_id",
            "open_property_store",
            "friendly_name",
            "callback:Headphones:id-1",
            "clear_name",
            "release_store",
            "release_device",
            "free_id",
            "release_enumerator",
            "release_collection",
        ]
    );
    assert_eq!(fake.callbacks.len(), 1);
}

#[test]
fn a_failing_friendly_name_skips_the_device_after_releasing_store_and_id() {
    let mut fake = Fake::new();
    fake.get_value_fails[0] = true;

    wasapi_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "enum_endpoints",
            "endpoint_count",
            "item",
            "device_id",
            "open_property_store",
            "friendly_name",
            "release_store",
            "release_device",
            "free_id",
            "item",
            "device_id",
            "open_property_store",
            "friendly_name",
            "callback:Headphones:id-1",
            "clear_name",
            "release_store",
            "release_device",
            "free_id",
            "release_enumerator",
            "release_collection",
        ]
    );
    assert_eq!(fake.callbacks.len(), 1);
}

#[test]
fn no_devices_only_releases_what_the_walk_created() {
    let mut fake = Fake::new();
    fake.devices.clear();

    wasapi_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "enum_endpoints",
            "endpoint_count",
            "release_enumerator",
            "release_collection",
        ]
    );
    assert!(fake.callbacks.is_empty());
}

#[test]
fn a_null_id_never_matches_and_asks_for_nothing() {
    let mut fake = Fake::new();

    assert!(!wasapi_enum_devices::devices_match(
        &mut fake,
        None,
        Some(b"id-0")
    ));
    assert!(!wasapi_enum_devices::devices_match(
        &mut fake,
        Some(b"id-0"),
        None
    ));
    assert!(!wasapi_enum_devices::devices_match(&mut fake, None, None));
    assert!(fake.trace.is_empty());
}

#[test]
fn equal_ids_match_and_different_ids_do_not() {
    let mut fake = Fake::new();

    assert!(wasapi_enum_devices::devices_match(
        &mut fake,
        Some(b"id-0"),
        Some(b"id-0")
    ));
    assert!(!wasapi_enum_devices::devices_match(
        &mut fake,
        Some(b"id-0"),
        Some(b"id-1")
    ));
    assert!(fake.trace.is_empty());
}

#[test]
fn the_default_alias_resolves_the_default_endpoint() {
    let mut fake = Fake::new();

    assert!(wasapi_enum_devices::devices_match(
        &mut fake,
        Some(b"default"),
        Some(b"id-0")
    ));
    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "default_endpoint",
            "device_id",
            "release_enumerator",
            "release_device",
            "free_id",
        ]
    );
}

#[test]
fn both_sides_default_resolve_the_endpoint_once() {
    let mut fake = Fake::new();

    assert!(wasapi_enum_devices::devices_match(
        &mut fake,
        Some(b"default"),
        Some(b"default")
    ));
    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "default_endpoint",
            "device_id",
            "release_enumerator",
            "release_device",
            "free_id",
        ]
    );
}

#[test]
fn a_failed_default_endpoint_lookup_is_the_empty_string() {
    let mut fake = Fake::new();
    fake.default_endpoint_fails = true;

    assert!(wasapi_enum_devices::devices_match(
        &mut fake,
        Some(b"default"),
        Some(b"")
    ));
    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "default_endpoint",
            "release_enumerator",
        ]
    );
}

#[test]
fn a_failed_default_id_read_is_the_empty_string() {
    let mut fake = Fake::new();
    fake.default_get_id_fails = true;

    assert!(wasapi_enum_devices::devices_match(
        &mut fake,
        Some(b"default"),
        Some(b"")
    ));
    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "default_endpoint",
            "device_id",
            "release_enumerator",
            "release_device",
        ]
    );
}

#[test]
fn without_an_enumerator_the_default_is_the_empty_string() {
    let mut fake = Fake::new();
    fake.create_fails = true;

    assert!(wasapi_enum_devices::devices_match(
        &mut fake,
        Some(b"default"),
        Some(b"")
    ));
    assert_eq!(fake.trace, vec!["create_enumerator"]);
}

#[test]
fn the_default_alias_that_resolves_to_nothing_does_not_match_another_id() {
    let mut fake = Fake::new();
    fake.default_endpoint_fails = true;

    assert!(!wasapi_enum_devices::devices_match(
        &mut fake,
        Some(b"default"),
        Some(b"id-0")
    ));
}

#[test]
fn windows_always_has_a_monitoring_device() {
    assert!(wasapi_enum_devices::available());
}
