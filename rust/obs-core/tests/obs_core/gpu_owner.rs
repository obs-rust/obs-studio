//! Tier 1 for `obs_gpu_owner_push()` / `obs_gpu_owner_pop()` and
//! `gpu_memory_hook` (#6470): the safe core over a recorder, the real shims
//! on fresh threads, and the hook body over recording [`Calls`]. Push hands
//! back the previous owner and pop restores it, nested; every thread starts
//! with none and never sees another thread's. A resource made with an owner
//! is filed under it with its name and plugin; without one under libobs
//! (owner, name and plugin NULL). The hook forwards `destroyed` unchanged.
use core::cell::Cell;
use core::ffi::{c_char, c_void};
use core::ptr;
use std::thread;

use obs_core::ffi::gpu_owner::{
    Calls, current, gpu_memory_created_with, gpu_memory_hook, obs_gpu_owner_pop, obs_gpu_owner_push,
};
use obs_core::ffi::source_profiler::source_profiler_gpu_destroy;
use obs_core::gpu_owner::{Table, created, pop, push};

fn source(addr: usize) -> *mut c_void {
    ptr::without_provenance_mut(addr)
}

#[test]
fn push_returns_the_previous_owner_and_pop_restores_it() {
    let owner = Cell::new(0_u8);
    assert_eq!(push(&owner, 1), 0);
    assert_eq!(push(&owner, 2), 1);
    assert_eq!(push(&owner, 3), 2);
    assert_eq!(owner.get(), 3);
    pop(&owner, 2);
    assert_eq!(owner.get(), 2);
    pop(&owner, 1);
    pop(&owner, 0);
    assert_eq!(owner.get(), 0);
}

#[test]
fn shims_nest_three_deep_on_a_fresh_thread() {
    thread::spawn(|| {
        assert!(current().is_null());
        let a = obs_gpu_owner_push(source(0x10));
        assert!(a.is_null());
        let b = obs_gpu_owner_push(source(0x20));
        assert_eq!(b, source(0x10));
        let c = obs_gpu_owner_push(source(0x30));
        assert_eq!(c, source(0x20));
        assert_eq!(current(), source(0x30));
        obs_gpu_owner_pop(c);
        assert_eq!(current(), source(0x20));
        obs_gpu_owner_pop(b);
        obs_gpu_owner_pop(a);
        assert!(current().is_null());
    })
    .join()
    .unwrap();
}

#[test]
fn a_thread_never_sees_another_threads_owner() {
    thread::spawn(|| {
        let previous = obs_gpu_owner_push(source(0x40));
        assert!(previous.is_null());
        thread::spawn(|| {
            assert!(current().is_null());
            assert!(obs_gpu_owner_push(source(0x50)).is_null());
            assert_eq!(current(), source(0x50));
        })
        .join()
        .unwrap();
        assert_eq!(current(), source(0x40));
        obs_gpu_owner_pop(previous);
        assert!(current().is_null());
    })
    .join()
    .unwrap();
}

#[derive(Debug, PartialEq, Eq)]
enum Filed {
    Owned(u8, u8, u64),
    Core(u8, u64),
}

#[derive(Default)]
struct Recorder(Vec<Filed>);

impl Table for Recorder {
    type Source = u8;
    type Resource = u8;
    fn create_owned(&mut self, resource: u8, owner: u8, bytes: u64) {
        self.0.push(Filed::Owned(resource, owner, bytes));
    }
    fn create_core(&mut self, resource: u8, bytes: u64) {
        self.0.push(Filed::Core(resource, bytes));
    }
}

#[test]
fn created_files_under_the_owner_or_libobs() {
    let mut r = Recorder::default();
    created(&mut r, Some(7), 1, 4096);
    created(&mut r, None, 2, 0);
    created(&mut r, Some(0), 3, u64::MAX);
    assert_eq!(
        r.0,
        [
            Filed::Owned(1, 7, 4096),
            Filed::Core(2, 0),
            Filed::Owned(3, 0, u64::MAX)
        ]
    );
}

#[derive(Debug, PartialEq, Eq)]
enum Call {
    Name(usize),
    Plugin(usize),
    Create(usize, usize, usize, usize, u64),
}

struct Calling {
    calls: Vec<Call>,
    name: *const c_char,
    plugin: *const c_char,
}

impl Calls for Calling {
    unsafe fn name(&mut self, owner: *const c_void) -> *const c_char {
        self.calls.push(Call::Name(owner.addr()));
        self.name
    }
    unsafe fn plugin(&mut self, owner: *const c_void) -> *const c_char {
        self.calls.push(Call::Plugin(owner.addr()));
        self.plugin
    }
    unsafe fn create(
        &mut self,
        resource: *const c_void,
        owner: *const c_void,
        name: *const c_char,
        plugin: *const c_char,
        bytes: u64,
    ) {
        self.calls.push(Call::Create(
            resource.addr(),
            owner.addr(),
            name.addr(),
            plugin.addr(),
            bytes,
        ));
    }
}

#[test]
fn hook_body_files_with_the_owners_name_and_plugin() {
    let name = c"Camera";
    let plugin = c"linux-v4l2";
    for plugin in [plugin.as_ptr(), ptr::null()] {
        let mut calls = Calling {
            calls: Vec::new(),
            name: name.as_ptr(),
            plugin,
        };
        // SAFETY: the recorder needs no live source.
        unsafe { gpu_memory_created_with(&mut calls, source(0x60), source(0x70), 1024) };
        assert_eq!(
            calls.calls,
            [
                Call::Name(0x60),
                Call::Plugin(0x60),
                Call::Create(0x70, 0x60, name.as_ptr().addr(), plugin.addr(), 1024)
            ]
        );
    }
}

#[test]
fn hook_body_files_under_libobs_without_an_owner() {
    let mut calls = Calling {
        calls: Vec::new(),
        name: c"unused".as_ptr(),
        plugin: c"unused".as_ptr(),
    };
    // SAFETY: no owner is read.
    unsafe { gpu_memory_created_with(&mut calls, ptr::null(), source(0x80), 64) };
    assert_eq!(calls.calls, [Call::Create(0x80, 0, 0, 0, 64)]);
}

#[test]
fn hook_destroyed_is_the_profilers_own() {
    let destroyed = gpu_memory_hook.destroyed.map(|f| f as usize);
    let own: unsafe extern "C" fn(*const c_void) = source_profiler_gpu_destroy;
    assert_eq!(destroyed, Some(own as usize));
    assert!(gpu_memory_hook.created.is_some());
}
