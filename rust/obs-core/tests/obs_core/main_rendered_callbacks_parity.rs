//! Exact pair/order parity of the main-rendered registration exports against
//! the original C (Refs #6327). Both run on independently owned cores with the
//! real private layout and recursive draw mutex; NULL callbacks are stored but
//! never dispatched. Invalid core pointers and shutdown races are C UB. An add
//! from inside dispatch is not exercised: the unchanged forward C loop then
//! revisits the shifted row forever, a dispatch property this port keeps.
use obs_core::ffi::main_rendered_callbacks::{
    Entry, Rendered, obs_add_main_rendered_callback, obs_remove_main_rendered_callback,
};
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;

unsafe extern "C" {
    fn oracle_main_rendered_callbacks_new() -> *mut c_void;
    fn oracle_main_rendered_callbacks_free(core: *mut c_void);
    fn oracle_main_rendered_callbacks_select(core: *mut c_void);
    fn oracle_core_initialized_set(core: *mut c_void);
    fn oracle_main_rendered_callbacks_num(core: *mut c_void) -> usize;
    fn oracle_main_rendered_callbacks_get(core: *mut c_void, index: usize) -> Entry;
    fn oracle_main_rendered_callbacks_layout(index: usize) -> usize;
    fn oracle_main_rendered_callbacks_dispatch(core: *mut c_void);
    fn oracle_obs_add_main_rendered_callback(rendered: Rendered, param: *mut c_void);
    fn oracle_obs_remove_main_rendered_callback(rendered: Rendered, param: *mut c_void);
}
thread_local! {
    static TRACE: RefCell<Vec<(u8, usize)>> = const { RefCell::new(Vec::new()) };
    static RUST: Cell<bool> = const { Cell::new(false) };
}
unsafe extern "C" fn first(param: *mut c_void) {
    TRACE.with_borrow_mut(|trace| trace.push((1, param as usize)));
}
unsafe extern "C" fn second(param: *mut c_void) {
    TRACE.with_borrow_mut(|trace| trace.push((2, param as usize)));
}
unsafe extern "C" fn remove_self(param: *mut c_void) {
    TRACE.with_borrow_mut(|trace| trace.push((3, param as usize)));
    // SAFETY: dispatch holds the live core's recursive draw mutex. Reentering
    // removal on that same thread must use that exact mutex and erase one row.
    unsafe {
        if RUST.get() {
            obs_remove_main_rendered_callback(Some(remove_self), param);
        } else {
            oracle_obs_remove_main_rendered_callback(Some(remove_self), param);
        }
    }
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
                c: oracle_main_rendered_callbacks_new(),
                rust: oracle_main_rendered_callbacks_new(),
            };
            assert!(!this.c.is_null() && !this.rust.is_null());
            oracle_main_rendered_callbacks_select(this.c);
            oracle_core_initialized_set(this.rust);
            this
        }
    }
    fn operation(&self, add: bool, entry: Entry) {
        // SAFETY: both selected cores are live; callback pointers are valid and
        // parameters are opaque identities, never dereferenced by these callbacks.
        unsafe {
            if add {
                oracle_obs_add_main_rendered_callback(entry.rendered, entry.param);
                obs_add_main_rendered_callback(entry.rendered, entry.param);
            } else {
                oracle_obs_remove_main_rendered_callback(entry.rendered, entry.param);
                obs_remove_main_rendered_callback(entry.rendered, entry.param);
            }
        }
        self.compare();
    }
    fn compare(&self) {
        // SAFETY: single-threaded isolated process owns both core arrays.
        unsafe {
            let count = oracle_main_rendered_callbacks_num(self.c);
            assert_eq!(count, oracle_main_rendered_callbacks_num(self.rust));
            for i in 0..count {
                let a = oracle_main_rendered_callbacks_get(self.c, i);
                let b = oracle_main_rendered_callbacks_get(self.rust, i);
                assert_eq!(
                    a.rendered.map(|f| f as usize),
                    b.rendered.map(|f| f as usize)
                );
                assert_eq!(a.param, b.param);
            }
        }
    }
    fn dispatch(&self) {
        TRACE.with_borrow_mut(Vec::clear);
        RUST.set(false);
        // SAFETY: all dispatched callbacks in this case are non-NULL and valid.
        unsafe { oracle_main_rendered_callbacks_dispatch(self.c) };
        let expected = TRACE.with_borrow(Clone::clone);
        TRACE.with_borrow_mut(Vec::clear);
        RUST.set(true);
        // SAFETY: same callbacks/parameters on the independently owned Rust core.
        unsafe { oracle_main_rendered_callbacks_dispatch(self.rust) };
        assert_eq!(TRACE.with_borrow(Clone::clone), expected);
        self.compare();
    }
}
impl Drop for Cores {
    fn drop(&mut self) {
        // SAFETY: clear globals before destroying the cores we exclusively own.
        unsafe {
            oracle_main_rendered_callbacks_select(std::ptr::null_mut());
            oracle_core_initialized_set(std::ptr::null_mut());
            oracle_main_rendered_callbacks_free(self.c);
            oracle_main_rendered_callbacks_free(self.rust);
        }
    }
}
fn entry(function: u8, param: u8) -> Entry {
    let rendered: Rendered = match function {
        0 => None,
        1 => Some(first),
        _ => Some(second),
    };
    Entry {
        rendered,
        param: std::ptr::without_provenance_mut(usize::from(param)),
    }
}

#[test]
fn original_c_registration_and_recursive_dispatch() {
    // Other modules mutate the global initialized-core slot. Re-exec this
    // exact case so its globals cannot overlap any other module.
    const CHILD: &str = "OBS_MAIN_RENDERED_CALLBACKS_CHILD";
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
        std::mem::offset_of!(Entry, rendered),
        std::mem::offset_of!(Entry, param),
    ];
    for (index, expected) in layout.into_iter().enumerate() {
        // SAFETY: oracle returns a scalar for every index.
        assert_eq!(
            unsafe { oracle_main_rendered_callbacks_layout(index) },
            expected
        );
    }
    {
        // The duplicates_and_first_match_removal sequence, then dispatch:
        // newest first, the first matching pair removed.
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
        assert_eq!(TRACE.with_borrow(Clone::clone), [(2, 2), (2, 1), (1, 1)]);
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
    {
        // A callback removing itself from inside dispatch.
        let cores = Cores::new();
        cores.operation(true, entry(1, 0));
        cores.operation(
            true,
            Entry {
                rendered: Some(remove_self),
                param: std::ptr::null_mut(),
            },
        );
        cores.operation(true, entry(2, 1));
        cores.dispatch();
        cores.dispatch();
        assert_eq!(TRACE.with_borrow(Clone::clone), [(2, 1), (1, 0)]);
    }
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
