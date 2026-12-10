//! Tier 1 for the object data query: NULL object, empty and populated slots.
use obs_core::object_data::object_data;

#[test]
fn no_object_has_no_data() {
    assert!(object_data::<u64>(None).is_null());
}

#[test]
fn stored_data_is_returned_unchanged() {
    let mut payloads = [0u64, 42];
    let values = [
        core::ptr::null_mut(),
        &raw mut payloads[0],
        &raw mut payloads[1],
    ];
    for kind in 0..=5 {
        for data in values {
            let context = (kind, true, "object data sentinel", data);
            let before = context;
            assert_eq!(object_data(Some(context.3)), data);
            assert_eq!(object_data(Some(context.3)), data);
            assert_eq!(context, before);
        }
    }
    assert_eq!(payloads, [0, 42]);
}

#[test]
fn data_is_never_dereferenced() {
    let data = core::ptr::dangling_mut::<u8>();
    assert_eq!(object_data(Some(data)), data);
}
