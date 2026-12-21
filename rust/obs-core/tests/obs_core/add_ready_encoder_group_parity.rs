//! Tier 3: the original extracted `add_ready_encoder_group()` versus the
//! shim on one recording fixture core (oracle/add_ready_encoder_group.c),
//! through the real-named lock, unlock and list adapters and the real
//! `obs_encoder_get_weak_encoder()` export on a fixture encoder with a real
//! control (#7390). Compared: the trace of every core read, lock and unlock,
//! each with the weak count and list length it sees (so the weak reference
//! is taken before the lock and the append happens inside it), the list
//! left behind, the weak count, whether the list grew, and the untouched
//! bytes of the encoder, its control, the listed handles and the rest of the
//! core. Lists: empty, full (the append grows it), with room, NULL entries
//! and duplicates; encoders with and without a control.
//!
//! Excluded: a NULL encoder and an uninitialized core (outside the C's
//! domain). No intentional differences. Mutants show the probe catches each
//! broken step.
use core::ffi::{CStr, c_void};
use core::ptr::null_mut;
use obs_c_oracle::add_ready_encoder_group::{
    AddFn, ArCase, ArResult, LIST, NONE, oracle_add_ready_encoder_group_adapters,
    oracle_add_ready_encoder_group_original, oracle_add_ready_encoder_group_probe,
};
use obs_core::ffi::add_ready_encoder_group::add_ready_encoder_group;
use obs_util::ffi::darray::{darray, darray_insert, darray_push_back};
use proptest::prelude::*;

unsafe extern "C" {
    fn obs_encoder_get_weak_encoder(encoder: *mut c_void) -> *mut c_void;
    fn obs_encoder_weak_refs_control(encoder: *mut c_void) -> *mut c_void;
    fn obs_add_ready_encoder_group_lock();
    fn obs_add_ready_encoder_group_unlock();
    fn obs_add_ready_encoder_group_list() -> *mut darray;
}

fn case(list: &[u8], spare: u8, control: bool) -> ArCase {
    let mut case = ArCase {
        count: u8::try_from(list.len()).unwrap(),
        capacity: u8::try_from(list.len()).unwrap() + spare,
        control,
        weak_refs: 3,
        ..ArCase::default()
    };
    case.list[..list.len()].copy_from_slice(list);
    case
}

fn probe(candidate: AddFn, case: &ArCase) -> u32 {
    // SAFETY: the oracle owns the fixture core and encoder every adapter and
    // the export reach; the case outlives the call.
    unsafe { oracle_add_ready_encoder_group_probe(candidate, case) }
}

/// The original's trace without the core reads, the list it left, the weak
/// count it took and whether the list grew.
fn original(list: &[u8], spare: u8, control: bool) -> (String, String, i32, bool) {
    let mut out = ArResult::default();
    // SAFETY: the oracle writes one result for the case.
    unsafe { oracle_add_ready_encoder_group_original(&case(list, spare, control), &mut out) };
    assert!(out.untouched);
    // SAFETY: NUL-terminated by the oracle.
    let text = |buffer: &[core::ffi::c_char]| {
        unsafe { CStr::from_ptr(buffer.as_ptr()) }
            .to_str()
            .unwrap()
            .to_owned()
    };
    (
        text(&out.trace).replace('o', ""),
        text(&out.list),
        out.weak_delta,
        out.grown,
    )
}

#[test]
fn real_header_adapters() {
    // SAFETY: the oracle checks the adapters on its own fixture.
    assert!(unsafe { oracle_add_ready_encoder_group_adapters() });
}

#[test]
fn original_matches_the_characterization() {
    // Empty, unallocated list: weak taken before the lock, one entry
    // appended under it, the allocation grown.
    assert_eq!(
        original(&[], 0, true),
        ("LwaUwb".into(), "W".into(), 1, true)
    );
    // No control: a NULL entry is still appended; no weak count moves.
    assert_eq!(
        original(&[], 0, false),
        ("LaUb".into(), "-".into(), 0, true)
    );
    // Entries stay in place and in order, NULL and duplicates included;
    // room left means no growth.
    assert_eq!(
        original(&[1, NONE, 1], 2, true),
        ("LwdUwe".into(), "1-1W".into(), 1, false)
    );
    // A full list grows and keeps its entries.
    assert_eq!(
        original(&[0, 1, 2, 3], 0, true),
        ("LweUwf".into(), "0123W".into(), 1, true)
    );
}

const ALPHABET: [u8; 3] = [0, 1, NONE];

fn lists(max: usize) -> Vec<Vec<u8>> {
    let mut all = vec![Vec::new()];
    let mut layer = vec![Vec::new()];
    for _ in 0..max {
        layer = layer
            .iter()
            .flat_map(|list: &Vec<u8>| {
                ALPHABET.iter().map(move |&value| {
                    let mut next = list.clone();
                    next.push(value);
                    next
                })
            })
            .collect();
        all.extend(layer.iter().cloned());
    }
    all
}

#[test]
fn characterized_edges() {
    for list in lists(3) {
        for spare in [0, 1, 4] {
            for control in [true, false] {
                assert_eq!(
                    probe(add_ready_encoder_group, &case(&list, spare, control)),
                    0,
                    "{list:?} {spare} {control}"
                );
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn any_list_matches_c(
        list in prop::collection::vec(prop_oneof![9 => 0..4u8, 1 => Just(NONE)], 0..LIST),
        spare in 0..4u8,
        control: bool,
        weak_refs in 0..1000i32,
    ) {
        let mut case = case(&list, spare, control);
        case.weak_refs = weak_refs;
        prop_assert_eq!(probe(add_ready_encoder_group, &case), 0);
    }
}

// ---------------------------------------------------------------------------
// mutants, over the same adapters and export

/// The original's steps, with switches for each broken contract.
#[derive(Clone, Copy, Default)]
struct Breaks {
    weak_inside_lock: bool,
    skip_null: bool,
    push_after_unlock: bool,
    push_twice: bool,
    borrow_control: bool,
    weak_twice: bool,
    prepend: bool,
    no_lock: bool,
}

/// # Safety
/// The probe's live encoder and fixture core.
unsafe fn run(encoder: *mut c_void, b: Breaks) {
    // SAFETY: the caller's fixture; each adapter is used as the shim does.
    unsafe {
        let take = || {
            if b.borrow_control {
                obs_encoder_weak_refs_control(encoder)
            } else {
                obs_encoder_get_weak_encoder(encoder)
            }
        };
        let push = |weak: *mut c_void| {
            if b.skip_null && weak.is_null() {
                return;
            }
            let list = obs_add_ready_encoder_group_list();
            let item = (&raw const weak).cast();
            if b.prepend {
                darray_insert(size_of::<*mut c_void>(), list, 0, item);
            } else {
                darray_push_back(size_of::<*mut c_void>(), list, item);
            }
        };
        let mut weak = null_mut();
        if !b.weak_inside_lock {
            weak = take();
            if b.weak_twice {
                take();
            }
        }
        if !b.no_lock {
            obs_add_ready_encoder_group_lock();
        }
        if b.weak_inside_lock {
            weak = take();
        }
        if !b.push_after_unlock {
            push(weak);
            if b.push_twice {
                push(weak);
            }
        }
        if !b.no_lock {
            obs_add_ready_encoder_group_unlock();
        }
        if b.push_after_unlock {
            push(weak);
        }
    }
}

macro_rules! mutant {
    ($name:ident, $field:ident) => {
        unsafe extern "C" fn $name(encoder: *mut c_void) {
            // SAFETY: called only by the probe with its live encoder.
            unsafe {
                run(
                    encoder,
                    Breaks {
                        $field: true,
                        ..Breaks::default()
                    },
                )
            }
        }
    };
}

unsafe extern "C" fn unbroken(encoder: *mut c_void) {
    // SAFETY: called only by the probe with its live encoder.
    unsafe { run(encoder, Breaks::default()) }
}
mutant!(weak_inside_lock, weak_inside_lock);
mutant!(skip_null, skip_null);
mutant!(push_after_unlock, push_after_unlock);
mutant!(push_twice, push_twice);
mutant!(borrow_control, borrow_control);
mutant!(weak_twice, weak_twice);
mutant!(prepend, prepend);
mutant!(no_lock, no_lock);

#[test]
fn mutants_are_caught() {
    let sweep = |candidate: AddFn| {
        let mut diff = 0;
        for list in lists(2) {
            for spare in [0, 2] {
                for control in [true, false] {
                    diff |= probe(candidate, &case(&list, spare, control));
                }
            }
        }
        diff
    };
    // The unbroken model of the steps passes the same sweep.
    assert_eq!(sweep(unbroken), 0);
    for (name, mutant) in [
        ("weak_inside_lock", weak_inside_lock as AddFn),
        ("skip_null", skip_null),
        ("push_after_unlock", push_after_unlock),
        ("push_twice", push_twice),
        ("borrow_control", borrow_control),
        ("weak_twice", weak_twice),
        ("prepend", prepend),
        ("no_lock", no_lock),
    ] {
        assert_ne!(sweep(mutant), 0, "{name} survived");
    }
}
