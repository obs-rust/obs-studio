//! Tier 1: the source type owner registry, the cases of
//! test_source_owner_registry.c and test_source_owner_script.c.
use obs_source::source_owners::{Owners, owner_mod_name};
use std::cell::Cell;
use std::ffi::CStr;

fn get<'a>(owners: &'a Owners, id: &str) -> Option<&'a str> {
    owners
        .get(id.as_bytes())
        .map(|owner| owner.to_str().unwrap())
}

#[test]
fn a_registered_owner_is_found_by_its_id() {
    let mut owners = Owners::new();
    owners.register(b"type", Some(c"script late_line_test.lua"));
    assert_eq!(get(&owners, "type"), Some("script late_line_test.lua"));
    assert_eq!(get(&owners, "other"), None);
}

#[test]
fn a_second_owner_replaces_the_first() {
    let mut owners = Owners::new();
    owners.register(b"type", Some(c"script one.lua"));
    owners.register(b"type", Some(c"script two.lua"));
    assert_eq!(get(&owners, "type"), Some("script two.lua"));
}

#[test]
fn a_cleared_owner_can_be_set_again() {
    let mut owners = Owners::new();
    owners.register(b"type", Some(c"script one.lua"));
    owners.register(b"type", None);
    assert_eq!(get(&owners, "type"), None);
    owners.register(b"type", Some(c"script three.lua"));
    assert_eq!(get(&owners, "type"), Some("script three.lua"));
}

#[test]
fn a_null_owner_for_an_unknown_id_adds_nothing() {
    let mut owners = Owners::new();
    owners.register(b"type", None);
    assert_eq!(get(&owners, "type"), None);
    owners.register(b"type", Some(c"script late.lua"));
    assert_eq!(get(&owners, "type"), Some("script late.lua"));
}

#[test]
fn an_empty_id_is_ignored() {
    let mut owners = Owners::new();
    owners.register(b"", Some(c"script empty.lua"));
    assert_eq!(owners.get(b""), None);
}

#[test]
fn ids_compare_bytewise() {
    let mut owners = Owners::new();
    owners.register(b"owner_a", Some(c"script a.lua"));
    owners.register(b"owner_ab", Some(c"script ab.lua"));
    owners.register(b"\xff\x01", Some(c"script bytes.lua"));
    assert_eq!(get(&owners, "owner_a"), Some("script a.lua"));
    assert_eq!(get(&owners, "owner_ab"), Some("script ab.lua"));
    assert_eq!(get(&owners, "Owner_a"), None);
    assert_eq!(get(&owners, "owner_"), None);
    assert_eq!(
        owners.get(b"\xff\x01").map(CStr::to_bytes),
        Some(&b"script bytes.lua"[..])
    );
}

#[test]
fn clear_drops_every_registration() {
    let mut owners = Owners::new();
    owners.register(b"a", Some(c"script a.lua"));
    owners.register(b"b", Some(c"script b.lua"));
    owners.clear();
    assert_eq!(get(&owners, "a"), None);
    assert_eq!(get(&owners, "b"), None);
    owners.register(b"a", Some(c"script after.lua"));
    assert_eq!(get(&owners, "a"), Some("script after.lua"));
    owners.clear();
    owners.clear();
    assert_eq!(get(&owners, "a"), None);
}

#[test]
fn an_owner_keeps_its_address_while_other_ids_register() {
    let mut owners = Owners::new();
    owners.register(b"kept", Some(c"script kept.lua"));
    let before = owners.get(b"kept").unwrap().as_ptr();
    for i in 0..256 {
        let id = format!("other_{i}");
        owners.register(id.as_bytes(), Some(c"script other.lua"));
        owners.register(b"other_0", None);
    }
    assert_eq!(owners.get(b"kept").unwrap().as_ptr(), before);
    assert_eq!(get(&owners, "kept"), Some("script kept.lua"));
}

#[test]
fn the_registered_owner_wins_over_the_module() {
    let module_asked = Cell::new(false);
    let name = owner_mod_name(
        Some(b"type".as_slice()),
        |id| {
            assert_eq!(id, b"type");
            Some("script")
        },
        || {
            module_asked.set(true);
            Some("module")
        },
    );
    assert_eq!(name, Some("script"));
    assert!(!module_asked.get());
}

#[test]
fn no_registration_falls_back_to_the_module() {
    assert_eq!(
        owner_mod_name(Some(b"type".as_slice()), |_| None, || Some("module")),
        Some("module")
    );
    assert_eq!(
        owner_mod_name::<&str>(Some(b"type".as_slice()), |_| None, || None),
        None
    );
}

#[test]
fn a_null_type_id_asks_only_the_module() {
    let name = owner_mod_name(
        None,
        |_| -> Option<&str> { panic!("a NULL ID is not looked up") },
        || Some("module"),
    );
    assert_eq!(name, Some("module"));
}
