//! Exact pair/order parity of the main-render registration exports against
//! the original C (Refs #6347). Both run on independently owned cores with the
//! real private layout and recursive draw mutex; NULL callbacks are stored but
//! never dispatched. Invalid core pointers and shutdown races are C UB. The
//! unchanged C dispatch walks the array from the end, so a callback that
//! removes itself or adds another from inside dispatch terminates; both are
//! compared.
use obs_core::ffi::main_render_callbacks::{
    Draw, Entry, obs_add_main_render_callback, obs_remove_main_render_callback,
};
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;

unsafe extern "C" {
    fn oracle_main_render_callbacks_new() -> *mut c_void;
    fn oracle_main_render_callbacks_free(core: *mut c_void);
    fn oracle_main_render_callbacks_select(core: *mut c_void);
    fn oracle_core_initialized_set(core: *mut c_void);
    fn oracle_main_render_callbacks_num(core: *mut c_void) -> usize;
    fn oracle_main_render_callbacks_get(core: *mut c_void, index: usize) -> Entry;
    fn oracle_main_render_callbacks_layout(index: usize) -> usize;
    fn oracle_main_render_callbacks_dispatch(core: *mut c_void, cx: u32, cy: u32);
    fn oracle_obs_add_main_render_callback(draw: Draw, param: *mut c_void);
    fn oracle_obs_remove_main_render_callback(draw: Draw, param: *mut c_void);
}
thread_local! {
    static TRACE: RefCell<Vec<(u8, usize, u32, u32)>> = const { RefCell::new(Vec::new()) };
    static RUST: Cell<bool> = const { Cell::new(false) };
}
fn record(id: u8, param: *mut c_void, cx: u32, cy: u32) {
    TRACE.with_borrow_mut(|trace| trace.push((id, param as usize, cx, cy)));
}
unsafe extern "C" fn first(param: *mut c_void, cx: u32, cy: u32) {
    record(1, param, cx, cy);
}
unsafe extern "C" fn second(param: *mut c_void, cx: u32, cy: u32) {
    record(2, param, cx, cy);
}
/// Reentrant registration from inside dispatch, on the same thread that holds
/// the recursive draw mutex, through whichever implementation owns the core.
fn reenter(add: bool, entry: Entry) {
    // SAFETY: dispatch holds the live core's recursive draw mutex; reentering
    // registration on that thread must use that exact mutex.
    unsafe {
        match (RUST.get(), add) {
            (true, true) => obs_add_main_render_callback(entry.draw, entry.param),
            (true, false) => obs_remove_main_render_callback(entry.draw, entry.param),
            (false, true) => oracle_obs_add_main_render_callback(entry.draw, entry.param),
            (false, false) => oracle_obs_remove_main_render_callback(entry.draw, entry.param),
        }
    }
}
unsafe extern "C" fn remove_self(param: *mut c_void, cx: u32, cy: u32) {
    record(3, param, cx, cy);
    reenter(
        false,
        Entry {
            draw: Some(remove_self),
            param,
        },
    );
}
unsafe extern "C" fn add_second(param: *mut c_void, cx: u32, cy: u32) {
    record(4, param, cx, cy);
    reenter(true, entry(2, 7));
}
struct Cores {
    c: *mut c_void,
    rust: *mut c_void,
}
impl Cores {
    fn new() -> Self {
        // SAFETY: oracle allocates initialized, independently owned cores.
        unsafe {
            let this = Self {
                c: oracle_main_render_callbacks_new(),
                rust: oracle_main_render_callbacks_new(),
            };
            assert!(!this.c.is_null() && !this.rust.is_null());
            oracle_main_render_callbacks_select(this.c);
            oracle_core_initialized_set(this.rust);
            this
        }
    }
    fn operation(&self, add: bool, entry: Entry) {
        // SAFETY: both selected cores are live; callback pointers are valid and
        // parameters are opaque identities, never dereferenced by these callbacks.
        unsafe {
            if add {
                oracle_obs_add_main_render_callback(entry.draw, entry.param);
                obs_add_main_render_callback(entry.draw, entry.param);
            } else {
                oracle_obs_remove_main_render_callback(entry.draw, entry.param);
                obs_remove_main_render_callback(entry.draw, entry.param);
            }
        }
        self.compare();
    }
    fn compare(&self) {
        // SAFETY: single-threaded isolated process owns both core arrays.
        unsafe {
            let count = oracle_main_render_callbacks_num(self.c);
            assert_eq!(count, oracle_main_render_callbacks_num(self.rust));
            for i in 0..count {
                let a = oracle_main_render_callbacks_get(self.c, i);
                let b = oracle_main_render_callbacks_get(self.rust, i);
                assert_eq!(a.draw.map(|f| f as usize), b.draw.map(|f| f as usize));
                assert_eq!(a.param, b.param);
            }
        }
    }
    fn dispatch(&self) {
        TRACE.with_borrow_mut(Vec::clear);
        RUST.set(false);
        // SAFETY: all dispatched callbacks in this case are non-NULL and valid.
        unsafe { oracle_main_render_callbacks_dispatch(self.c, 1920, 1080) };
        let expected = TRACE.with_borrow(Clone::clone);
        TRACE.with_borrow_mut(Vec::clear);
        RUST.set(true);
        // SAFETY: same callbacks/parameters on the independently owned Rust core.
        unsafe { oracle_main_render_callbacks_dispatch(self.rust, 1920, 1080) };
        assert_eq!(TRACE.with_borrow(Clone::clone), expected);
        self.compare();
    }
}
impl Drop for Cores {
    fn drop(&mut self) {
        // SAFETY: clear globals before destroying the cores we exclusively own.
        unsafe {
            oracle_main_render_callbacks_select(std::ptr::null_mut());
            oracle_core_initialized_set(std::ptr::null_mut());
            oracle_main_render_callbacks_free(self.c);
            oracle_main_render_callbacks_free(self.rust);
        }
    }
}
fn entry(function: u8, param: u8) -> Entry {
    let draw: Draw = match function {
        0 => None,
        1 => Some(first),
        _ => Some(second),
    };
    Entry {
        draw,
        param: std::ptr::without_provenance_mut(usize::from(param)),
    }
}
fn trace() -> Vec<(u8, usize)> {
    TRACE.with_borrow(|trace| {
        trace
            .iter()
            .map(|&(id, param, cx, cy)| {
                assert_eq!((cx, cy), (1920, 1080));
                (id, param)
            })
            .collect()
    })
}

#[test]
fn original_c_registration_and_recursive_dispatch() {
    // Other modules mutate the global initialized-core slot. Re-exec this
    // exact case so its globals cannot overlap any other module.
    const CHILD: &str = "OBS_MAIN_RENDER_CALLBACKS_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!(
            "{}::original_c_registration_and_recursive_dispatch",
            module_path!()
        );
        let name = name.split_once("::").unwrap().1;
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let layout = [
        size_of::<Entry>(),
        align_of::<Entry>(),
        std::mem::offset_of!(Entry, draw),
        std::mem::offset_of!(Entry, param),
    ];
    for (index, expected) in layout.into_iter().enumerate() {
        // SAFETY: oracle returns a scalar for every index.
        assert_eq!(
            unsafe { oracle_main_render_callbacks_layout(index) },
            expected
        );
    }
    {
        // The duplicates_and_first_match_removal sequence, then dispatch:
        // oldest first (reverse walk), the first matching pair removed.
        let cores = Cores::new();
        for (add, function, param) in [
            (false, 1, 0),
            (true, 1, 1),
            (true, 2, 1),
            (true, 1, 1),
            (true, 2, 2),
            (false, 1, 1),
            (false, 1, 2),
            (false, 2, 0),
        ] {
            cores.operation(add, entry(function, param));
        }
        cores.dispatch();
        assert_eq!(trace(), [(1, 1), (2, 1), (2, 2)]);
    }
    {
        // NULL function and NULL parameter are stored as data and removable.
        let cores = Cores::new();
        for (add, function, param) in [
            (true, 0, 0),
            (true, 1, 0),
            (true, 0, 1),
            (false, 0, 0),
            (false, 0, 1),
            (false, 1, 0),
        ] {
            cores.operation(add, entry(function, param));
        }
    }
    reentrant_dispatch();
    let mut runner = TestRunner::new(Config {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..Config::default()
    });
    runner
        .run(
            &prop::collection::vec((any::<bool>(), 0u8..3, 0u8..8), 0..96),
            |operations| {
                let cores = Cores::new();
                for (add, function, param) in operations {
                    cores.operation(add, entry(function, param));
                }
                Ok(())
            },
        )
        .unwrap();
}

/// Registration reentered from inside the unchanged reverse dispatch.
fn reentrant_dispatch() {
    {
        // A callback removing itself from inside dispatch.
        let cores = Cores::new();
        cores.operation(true, entry(1, 0));
        cores.operation(
            true,
            Entry {
                draw: Some(remove_self),
                param: std::ptr::null_mut(),
            },
        );
        cores.operation(true, entry(2, 1));
        cores.dispatch();
        assert_eq!(trace(), [(1, 0), (3, 0), (2, 1)]);
        cores.dispatch();
        assert_eq!(trace(), [(1, 0), (2, 1)]);
    }
    {
        // A callback adding another from inside dispatch: the new row lands
        // at index zero, below the reverse walk, so it first draws next frame.
        let cores = Cores::new();
        cores.operation(true, entry(1, 0));
        cores.operation(
            true,
            Entry {
                draw: Some(add_second),
                param: std::ptr::null_mut(),
            },
        );
        cores.dispatch();
        assert_eq!(trace(), [(1, 0), (4, 0)]);
        cores.operation(
            false,
            Entry {
                draw: Some(add_second),
                param: std::ptr::null_mut(),
            },
        );
        cores.dispatch();
        assert_eq!(trace(), [(1, 0), (2, 7)]);
    }
}
