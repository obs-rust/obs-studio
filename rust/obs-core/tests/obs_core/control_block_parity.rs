//! Tier 3 for the shared control block (#7689): its layout against the six C
//! blocks it stands for, and its count steps against the original C service
//! primitives, which are libobs's own inline `obs_ref_*` and
//! `obs_weak_ref_*`. Counts wrap at the C long. Excluded: an upgrade at
//! `LONG_MAX`, signed overflow in C. The per-type exports have their own
//! parity tests.
use core::ffi::c_void;
use core::mem::size_of;
use core::ptr::NonNull;
use obs_core::control_block::Counts;
use obs_core::ffi::control_block::ControlBlock;
use obs_util::ffi::bmem::bnum_allocs;
use obs_util::platform::CLong;
use proptest::prelude::*;

/// `struct obs_weak_service`, filled by the tests.
#[repr(C)]
struct WeakService {
    counts: Counts,
    service: *mut c_void,
}

unsafe extern "C" {
    fn oracle_control_block_counts_layout(layout: *mut usize);
    fn oracle_control_block_layouts(layouts: *mut [usize; 4]);
    fn oracle_control_block_context_offsets(offsets: *mut usize);
    fn oracle_obs_weak_service_weak_get_ref(weak: *mut WeakService) -> bool;
    fn oracle_obs_weak_service_target(weak: *const WeakService) -> *mut c_void;
    fn oracle_obs_weak_service_strong_release(weak: *mut WeakService) -> bool;
    fn oracle_obs_weak_service_weak_addref(weak: *mut WeakService);
    fn oracle_obs_weak_service_weak_release(weak: *mut WeakService) -> bool;
    fn oracle_obs_weak_service_free(weak: *mut c_void);
}

#[test]
fn one_layout_stands_for_all_six_blocks() {
    let mut counts = [0; 4];
    let mut blocks = [[0; 4]; 6];
    let mut contexts = [usize::MAX; 5];
    // SAFETY: the probes write exactly these arrays.
    unsafe {
        oracle_control_block_counts_layout(counts.as_mut_ptr());
        oracle_control_block_layouts(blocks.as_mut_ptr());
        oracle_control_block_context_offsets(contexts.as_mut_ptr());
    }
    assert_eq!(counts, Counts::LAYOUT);
    assert_eq!(blocks, [ControlBlock::LAYOUT; 6]);
    assert_eq!(contexts, [0; 5], "an object pointer is a context pointer");
}

fn compare(strong: CLong, weak: CLong, named: bool, operations: &[u8]) {
    let mut marker = 0u8;
    let service = if named {
        core::ptr::from_mut(&mut marker).cast()
    } else {
        core::ptr::null_mut()
    };
    let rust = Counts::new(strong, weak);
    let mut c = WeakService {
        counts: Counts::new(strong, weak),
        service,
    };
    for op in operations {
        // SAFETY: the control has the real C layout (checked above) and stays
        // live; its target is never dereferenced.
        unsafe {
            match op % 4 {
                0 => assert_eq!(
                    rust.release(),
                    oracle_obs_weak_service_strong_release(&mut c)
                ),
                1 => {
                    rust.weak_addref();
                    oracle_obs_weak_service_weak_addref(&mut c);
                }
                2 => assert_eq!(
                    rust.weak_release(),
                    oracle_obs_weak_service_weak_release(&mut c)
                ),
                _ if rust.load().0 == CLong::MAX => {}
                _ => assert_eq!(
                    rust.try_upgrade(),
                    oracle_obs_weak_service_weak_get_ref(&mut c)
                ),
            }
            assert_eq!(oracle_obs_weak_service_target(&c), service);
        }
        assert_eq!(rust.load(), c.counts.load());
    }
}

#[test]
fn boundary_transitions_match_c() {
    let edges = [
        CLong::MIN,
        CLong::MIN + 1,
        -2,
        -1,
        0,
        1,
        CLong::MAX - 1,
        CLong::MAX,
    ];
    for strong in edges {
        for weak in edges {
            for named in [false, true] {
                compare(strong, weak, named, &[3, 0, 1, 2, 2, 3, 1, 0, 2, 0, 3]);
            }
        }
    }
}

fn allocations() -> core::ffi::c_long {
    // SAFETY: reads the allocation counter.
    unsafe { bnum_allocs() }
}

#[test]
fn a_block_is_a_libobs_allocation() {
    const CHILD: &str = "OBS_CONTROL_BLOCK_ALLOC_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!(
            "{}::a_block_is_a_libobs_allocation",
            module_path!().split_once("::").unwrap().1
        );
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name, "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        return;
    }
    let mut marker = 0u8;
    let object = core::ptr::from_mut(&mut marker).cast();
    let before = allocations();
    for c_frees in [false, true] {
        let block = ControlBlock::allocate(object);
        assert_eq!(allocations(), before + 1);
        // SAFETY: a fresh block with the C layout, freed exactly once, by
        // Rust or by the original C.
        unsafe {
            assert_eq!(
                ControlBlock::counts(NonNull::new(block).unwrap()).load(),
                (0, 0)
            );
            assert_eq!(oracle_obs_weak_service_target(block.cast()), object);
            if c_frees {
                oracle_obs_weak_service_free(block.cast());
            } else {
                ControlBlock::free(NonNull::new(block).unwrap());
            }
        }
        assert_eq!(allocations(), before);
    }
    assert_eq!(size_of::<WeakService>(), ControlBlock::LAYOUT[0]);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn operation_sequences_match_c(
        strong in prop_oneof![-4 as CLong..64, any::<CLong>()],
        weak in prop_oneof![-4 as CLong..64, any::<CLong>()],
        named in any::<bool>(),
        operations in prop::collection::vec(0u8..4, 1..64),
    ) {
        compare(strong, weak, named, &operations);
    }
}
