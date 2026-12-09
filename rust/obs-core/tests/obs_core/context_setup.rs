//! Tier 1: the context setup trio (#6406) over a host that records every
//! call and can fail any of the three creating steps.

use obs_core::context_setup::{
    OBJ_TYPE_CANVAS, OBJ_TYPE_SOURCE, ObjType, Setup, SetupHost, free, init, init_control,
};

/// `OBS_OBJ_TYPE_INVALID`, `_OUTPUT`, `_ENCODER`, `_SERVICE`.
const OTHER_TYPES: [ObjType; 4] = [0, 2, 3, 4];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Reset(ObjType, bool),
    InitMutex,
    CreateSignals,
    CreateProcs,
    UuidIsFull(&'static str),
    CopyUuid(&'static str),
    GenerateUuid,
    AssignName(Option<&'static str>),
    TakeSettings(Option<u32>),
    TakeHotkeyData(Option<u32>),
    ReleaseHotkeys,
    DestroySignals,
    DestroyProcs,
    ReleaseSettings,
    Remove,
    DestroyMutex,
    FreeName,
    FreeUuid,
    CachedNames,
    FreeCachedName(usize),
    FreeRenameCache,
    Clear,
    CreateControl(u32),
    SetDestroy(u32),
}

/// One context (`0`). `fail` names the creating step that fails: 1 the
/// mutex, 2 the signal handler, 3 the proc handler.
#[derive(Default)]
struct Host {
    fail: u8,
    cache: usize,
    calls: Vec<Call>,
}

impl Host {
    fn failing(fail: u8) -> Self {
        Self {
            fail,
            ..Self::default()
        }
    }
}

impl SetupHost for Host {
    type Context = u8;
    type Uuid = &'static str;
    type Name = &'static str;
    type Data = u32;
    type Object = u32;
    type Destroy = u32;

    fn reset(&mut self, _: u8, kind: ObjType, private: bool) {
        self.calls.push(Call::Reset(kind, private));
    }
    fn init_rename_mutex(&mut self, _: u8) -> bool {
        self.calls.push(Call::InitMutex);
        self.fail != 1
    }
    fn create_signals(&mut self, _: u8) -> bool {
        self.calls.push(Call::CreateSignals);
        self.fail != 2
    }
    fn create_procs(&mut self, _: u8) -> bool {
        self.calls.push(Call::CreateProcs);
        self.fail != 3
    }
    fn uuid_is_full(&mut self, uuid: &'static str) -> bool {
        self.calls.push(Call::UuidIsFull(uuid));
        uuid.len() == 36
    }
    fn copy_uuid(&mut self, _: u8, uuid: &'static str) {
        self.calls.push(Call::CopyUuid(uuid));
    }
    fn generate_uuid(&mut self, _: u8) {
        self.calls.push(Call::GenerateUuid);
    }
    fn assign_name(&mut self, _: u8, name: Option<&'static str>) {
        self.calls.push(Call::AssignName(name));
    }
    fn take_settings(&mut self, _: u8, settings: Option<u32>) {
        self.calls.push(Call::TakeSettings(settings));
    }
    fn take_hotkey_data(&mut self, _: u8, hotkey_data: Option<u32>) {
        self.calls.push(Call::TakeHotkeyData(hotkey_data));
    }
    fn release_hotkeys(&mut self, _: u8) {
        self.calls.push(Call::ReleaseHotkeys);
    }
    fn destroy_signals(&mut self, _: u8) {
        self.calls.push(Call::DestroySignals);
    }
    fn destroy_procs(&mut self, _: u8) {
        self.calls.push(Call::DestroyProcs);
    }
    fn release_settings(&mut self, _: u8) {
        self.calls.push(Call::ReleaseSettings);
    }
    fn remove(&mut self, _: u8) {
        self.calls.push(Call::Remove);
    }
    fn destroy_rename_mutex(&mut self, _: u8) {
        self.calls.push(Call::DestroyMutex);
    }
    fn free_name(&mut self, _: u8) {
        self.calls.push(Call::FreeName);
    }
    fn free_uuid(&mut self, _: u8) {
        self.calls.push(Call::FreeUuid);
    }
    fn cached_names(&mut self, _: u8) -> usize {
        self.calls.push(Call::CachedNames);
        self.cache
    }
    fn free_cached_name(&mut self, _: u8, index: usize) {
        self.calls.push(Call::FreeCachedName(index));
    }
    fn free_rename_cache(&mut self, _: u8) {
        self.calls.push(Call::FreeRenameCache);
    }
    fn clear(&mut self, _: u8) {
        self.calls.push(Call::Clear);
    }
    fn create_control(&mut self, _: u8, object: u32) {
        self.calls.push(Call::CreateControl(object));
    }
    fn set_destroy(&mut self, _: u8, destroy: u32) {
        self.calls.push(Call::SetDestroy(destroy));
    }
}

const FULL: &str = "01234567-89ab-cdef-0123-456789abcdef";

fn setup(kind: ObjType, uuid: Option<&'static str>, private: bool) -> Setup<Host> {
    Setup {
        kind,
        settings: Some(7),
        name: Some("name"),
        uuid,
        hotkey_data: None,
        private,
    }
}

/// The teardown with an empty rename cache.
fn teardown() -> Vec<Call> {
    vec![
        Call::ReleaseHotkeys,
        Call::DestroySignals,
        Call::DestroyProcs,
        Call::ReleaseSettings,
        Call::Remove,
        Call::DestroyMutex,
        Call::FreeName,
        Call::FreeUuid,
        Call::CachedNames,
        Call::FreeRenameCache,
        Call::Clear,
    ]
}

#[test]
fn init_runs_every_step_in_order() {
    let mut host = Host::default();
    assert!(init(
        &mut host,
        0,
        &setup(OBJ_TYPE_SOURCE, Some(FULL), true)
    ));
    assert_eq!(
        host.calls,
        [
            Call::Reset(OBJ_TYPE_SOURCE, true),
            Call::InitMutex,
            Call::CreateSignals,
            Call::CreateProcs,
            Call::UuidIsFull(FULL),
            Call::CopyUuid(FULL),
            Call::AssignName(Some("name")),
            Call::TakeSettings(Some(7)),
            Call::TakeHotkeyData(None),
        ]
    );
}

#[test]
fn a_failed_step_stops_and_frees_the_context() {
    for fail in 1..=3u8 {
        let mut host = Host::failing(fail);
        assert!(!init(&mut host, 0, &setup(OBJ_TYPE_SOURCE, None, false)));
        let mut expected = vec![Call::Reset(OBJ_TYPE_SOURCE, false), Call::InitMutex];
        if fail > 1 {
            expected.push(Call::CreateSignals);
        }
        if fail > 2 {
            expected.push(Call::CreateProcs);
        }
        expected.extend(teardown());
        assert_eq!(host.calls, expected, "failing step {fail}");
    }
}

#[test]
fn only_sources_and_canvases_get_a_generated_uuid() {
    for kind in [OBJ_TYPE_SOURCE, OBJ_TYPE_CANVAS] {
        for uuid in [
            None,
            Some(""),
            Some("short"),
            Some("01234567-89ab-cdef-0123-456789abcdef0"),
        ] {
            let mut host = Host::default();
            assert!(init(&mut host, 0, &setup(kind, uuid, false)));
            assert!(host.calls.contains(&Call::GenerateUuid), "{kind} {uuid:?}");
            assert!(!host.calls.iter().any(|c| matches!(c, Call::CopyUuid(_))));
        }
        let mut host = Host::default();
        assert!(init(&mut host, 0, &setup(kind, Some(FULL), false)));
        assert!(host.calls.contains(&Call::CopyUuid(FULL)));
        assert!(!host.calls.contains(&Call::GenerateUuid));
    }
    for kind in OTHER_TYPES {
        for uuid in [None, Some("short")] {
            let mut host = Host::default();
            assert!(init(&mut host, 0, &setup(kind, uuid, false)));
            assert!(!host.calls.contains(&Call::GenerateUuid), "{kind} {uuid:?}");
            assert!(!host.calls.iter().any(|c| matches!(c, Call::CopyUuid(_))));
        }
        // Any type takes a full-length UUID it is given.
        let mut host = Host::default();
        assert!(init(&mut host, 0, &setup(kind, Some(FULL), false)));
        assert!(host.calls.contains(&Call::CopyUuid(FULL)), "{kind}");
    }
}

#[test]
fn a_missing_uuid_is_never_measured() {
    let mut host = Host::default();
    assert!(init(&mut host, 0, &setup(OBJ_TYPE_SOURCE, None, false)));
    assert!(!host.calls.iter().any(|c| matches!(c, Call::UuidIsFull(_))));
}

#[test]
fn free_releases_everything_then_zeroes() {
    let mut host = Host::default();
    free(&mut host, 0);
    assert_eq!(host.calls, teardown());
}

#[test]
fn free_frees_every_cached_name() {
    let mut host = Host {
        cache: 3,
        ..Host::default()
    };
    free(&mut host, 0);
    let cache: Vec<_> = host
        .calls
        .iter()
        .skip_while(|c| **c != Call::FreeUuid)
        .skip(1)
        .cloned()
        .collect();
    assert_eq!(
        cache,
        [
            Call::CachedNames,
            Call::FreeCachedName(0),
            Call::CachedNames,
            Call::FreeCachedName(1),
            Call::CachedNames,
            Call::FreeCachedName(2),
            Call::CachedNames,
            Call::FreeRenameCache,
            Call::Clear,
        ]
    );
}

#[test]
fn init_control_creates_the_block_then_sets_destroy() {
    let mut host = Host::default();
    init_control(&mut host, 0, 11, 12);
    assert_eq!(host.calls, [Call::CreateControl(11), Call::SetDestroy(12)]);
}
