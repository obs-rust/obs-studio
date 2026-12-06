//! Safe mirrors of the accessor's characterized behavior; the store stays in C.
use obs_core::profiler_name_store::store;
use proptest::prelude::*;

#[derive(Debug, PartialEq, Eq)]
struct NameStore {
    names: u32,
    active: bool,
}

fn expect_store(reported: &NameStore, names: u32, active: bool) {
    for _ in 0..32 {
        let actual = store(Some(reported)).expect("reported store");
        assert!(core::ptr::eq(actual, reported));
        assert_eq!(actual.names, names);
        assert_eq!(actual.active, active);
    }
    assert_eq!(reported.names, names);
    assert_eq!(reported.active, active);
}

#[test]
fn reports_the_global_field() {
    // obs_init() keeps the store the caller passed or one it created; either
    // way the accessor returns that same pointer without taking a reference.
    expect_store(
        &NameStore {
            names: 1,
            active: true,
        },
        1,
        true,
    );
    expect_store(
        &NameStore {
            names: 0,
            active: false,
        },
        0,
        false,
    );
}

#[test]
fn reports_a_null_field_as_null() {
    // The C returns obs->name_store as it stands; a host that reports the
    // empty field yields null instead of a fabricated store.
    for _ in 0..32 {
        assert!(store(None::<&NameStore>).is_none());
    }
}

#[test]
fn tracks_a_replaced_store() {
    // obs_startup may be given another store across restarts: never cache.
    let first = NameStore {
        names: 2,
        active: true,
    };
    let second = NameStore {
        names: 3,
        active: false,
    };
    for (reported, names, active) in [(&first, 2, true), (&second, 3, false), (&first, 2, true)] {
        expect_store(reported, names, active);
    }
}

#[test]
fn leaves_the_reported_store_unchanged() {
    let reported = NameStore {
        names: 7,
        active: true,
    };
    for _ in 0..64 {
        let actual = store(Some(&reported)).expect("reported store");
        assert!(core::ptr::eq(actual, &reported));
    }
    assert_eq!(
        reported,
        NameStore {
            names: 7,
            active: true
        }
    );
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn identity_for_every_token(names in any::<u32>(), active in any::<bool>()) {
        let reported = NameStore { names, active };
        let actual = store(Some(&reported)).expect("reported store");
        prop_assert!(core::ptr::eq(actual, &reported));
        prop_assert_eq!(actual.names, names);
        prop_assert_eq!(actual.active, active);
        prop_assert!(store(None::<&NameStore>).is_none());
    }
}
