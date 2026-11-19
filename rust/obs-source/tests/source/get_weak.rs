//! Tier 1 mirrors test_source_get_weak.c without FFI or unsafe code.
use obs_source::get_weak::{Source, get_weak};
use std::cell::Cell;

struct Probe {
    control: Option<usize>,
    strong: Cell<i64>,
    weak: Cell<i64>,
    addrefs: Cell<usize>,
    bytes: [u8; 32],
}
impl Source for Probe {
    type Handle = usize;
    fn control(&self) -> Option<usize> {
        self.control
    }
    fn weak_addref(&self, weak: Option<usize>) {
        self.addrefs.set(self.addrefs.get() + 1);
        if weak.is_some() {
            assert_eq!(weak, self.control);
            self.weak.set(self.weak.get() + 1);
        }
    }
}
fn probe(control: Option<usize>) -> Probe {
    Probe {
        control,
        strong: Cell::new(7),
        weak: Cell::new(3),
        addrefs: Cell::new(0),
        bytes: [0xa5; 32],
    }
}
#[test]
fn test_source_get_weak_null_source() {
    assert_eq!(get_weak::<Probe>(None), None);
}
#[test]
fn test_source_get_weak_returns_control_with_one_weak_ref() {
    let source = probe(Some(42));
    let before = source.bytes;
    for i in 1..=3 {
        assert_eq!(get_weak(Some(&source)), Some(42));
        assert_eq!(source.weak.get(), 3 + i);
        assert_eq!(source.strong.get(), 7);
        assert_eq!(source.control, Some(42));
        assert_eq!(source.bytes, before);
    }
    assert_eq!(source.addrefs.get(), 3);
}
#[test]
fn test_source_get_weak_null_control() {
    let source = probe(None);
    assert_eq!(get_weak(Some(&source)), None);
    assert_eq!(source.control, None);
    assert_eq!(source.weak.get(), 3);
    assert_eq!(source.addrefs.get(), 1);
}
#[test]
fn test_source_get_weak_live_source() {
    let source = probe(Some(42));
    let first = get_weak(Some(&source));
    let second = get_weak(Some(&source));
    assert_eq!(first, source.control);
    assert_eq!(second, source.control);
    assert_eq!(source.strong.get(), 7);
    assert_eq!(source.weak.get(), 5);
    assert!(!obs_source::weak_predicates::expired(Some(
        source.strong.get()
    )));
    // Source teardown belongs to the existing owner, not acquisition.
    source.strong.set(-1);
    assert!(obs_source::weak_predicates::expired(Some(
        source.strong.get()
    )));
    assert_eq!(first, Some(42));
    source.weak.set(source.weak.get() - 1);
    assert_eq!(second, Some(42));
    assert!(obs_source::weak_predicates::expired(Some(
        source.strong.get()
    )));
    source.weak.set(source.weak.get() - 1);
    assert_eq!(source.weak.get(), 3);
}
