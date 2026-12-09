//! Tier 1: `load_all_callback` (#6379) over a recording host: the skip
//! ladder's reads and logs, every `obs_open_module` code and both
//! `obs_init_module` results.

use obs_core::module_load_callback::{LoadCallbackEnv, Log, load_all_callback};
use obs_core::module_load_rules::{
    MODULE_ERROR, MODULE_FAILED_TO_OPEN, MODULE_HARDCODED_SKIP, MODULE_INCOMPATIBLE_VER,
    MODULE_MISSING_EXPORTS, MODULE_SUCCESS, STATE_DISABLED, STATE_DISABLED_SAFE,
    STATE_FAILED_TO_INITIALIZE, STATE_FAILED_TO_OPEN, TYPE_CORE, TYPE_LEGACY_PLUGIN, TYPE_PLUGIN,
};

/// A module handle: 1 the loaded module found by name, 2 the opened one,
/// 10 and up the disabled ones in creation order.
type Module = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Plugin,
    SafeCount,
    SafeListed,
    DisabledCount,
    DisabledListed,
    CoreName,
    Find,
    Log(Log, Option<Module>),
    Disable(u32),
    Open,
    Init(Option<Module>),
    Free(Option<Module>),
    SetType(Option<Module>),
    HasFailInfo,
    CountFailure,
}

struct Host {
    module_type: u32,
    plugin: bool,
    safe: usize,
    safe_listed: bool,
    disabled: usize,
    disabled_listed: bool,
    core_name: bool,
    loaded: bool,
    code: i32,
    init: bool,
    fail_info: bool,
    disabled_made: u32,
    calls: Vec<Call>,
}

impl Host {
    fn plugin(module_type: u32) -> Self {
        Self {
            module_type,
            plugin: true,
            safe: 0,
            safe_listed: false,
            disabled: 0,
            disabled_listed: false,
            core_name: false,
            loaded: false,
            code: MODULE_SUCCESS,
            init: true,
            fail_info: true,
            disabled_made: 0,
            calls: Vec::new(),
        }
    }

    fn run(mut self) -> Vec<Call> {
        load_all_callback(&mut self);
        self.calls
    }
}

impl LoadCallbackEnv for Host {
    type Module = Module;

    fn module_type(&mut self) -> u32 {
        self.module_type
    }
    fn plugin_info(&mut self) -> bool {
        self.calls.push(Call::Plugin);
        self.plugin
    }
    fn safe_count(&mut self) -> usize {
        self.calls.push(Call::SafeCount);
        self.safe
    }
    fn safe_listed(&mut self) -> bool {
        self.calls.push(Call::SafeListed);
        self.safe_listed
    }
    fn disabled_count(&mut self) -> usize {
        self.calls.push(Call::DisabledCount);
        self.disabled
    }
    fn disabled_listed(&mut self) -> bool {
        self.calls.push(Call::DisabledListed);
        self.disabled_listed
    }
    fn core_name(&mut self) -> bool {
        self.calls.push(Call::CoreName);
        self.core_name
    }
    fn find_loaded(&mut self) -> Option<Module> {
        self.calls.push(Call::Find);
        self.loaded.then_some(1)
    }
    fn log(&mut self, line: Log, existing: Option<Module>) {
        self.calls.push(Call::Log(line, existing));
    }
    fn create_disabled(&mut self, state: u32) -> Option<Module> {
        self.calls.push(Call::Disable(state));
        self.disabled_made += 1;
        Some(9 + self.disabled_made)
    }
    fn open(&mut self) -> (i32, Option<Module>) {
        self.calls.push(Call::Open);
        (self.code, (self.code == MODULE_SUCCESS).then_some(2))
    }
    fn init(&mut self, module: Option<Module>) -> bool {
        self.calls.push(Call::Init(module));
        self.init
    }
    fn free(&mut self, module: Option<Module>) {
        self.calls.push(Call::Free(module));
    }
    fn set_type(&mut self, module: Option<Module>) {
        self.calls.push(Call::SetType(module));
    }
    fn has_fail_info(&mut self) -> bool {
        self.calls.push(Call::HasFailInfo);
        self.fail_info
    }
    fn count_failure(&mut self) {
        self.calls.push(Call::CountFailure);
    }
}

use Call::*;

const SKIPS: [Call; 5] = [Plugin, SafeCount, DisabledCount, Find, Open];

#[test]
fn a_binary_that_is_not_a_plugin_is_logged_and_skipped() {
    let mut host = Host::plugin(TYPE_PLUGIN);
    host.plugin = false;
    assert_eq!(host.run(), [Plugin, Log(Log::NotPlugin, None)]);
}

#[test]
fn a_plugin_that_loads_takes_its_type() {
    assert_eq!(
        Host::plugin(TYPE_PLUGIN).run(),
        [
            Plugin,
            SafeCount,
            DisabledCount,
            Find,
            Open,
            Init(Some(2)),
            SetType(Some(2))
        ]
    );
    assert_eq!(&Host::plugin(TYPE_PLUGIN).run()[..5], SKIPS);
}

#[test]
fn a_module_left_off_the_safe_list_is_disabled_as_safe() {
    let mut host = Host::plugin(TYPE_CORE);
    host.safe = 2;
    assert_eq!(
        host.run(),
        [
            Plugin,
            SafeCount,
            SafeListed,
            Disable(STATE_DISABLED_SAFE),
            Log(Log::NotSafe, None)
        ]
    );
}

#[test]
fn a_listed_safe_module_goes_on() {
    let mut host = Host::plugin(TYPE_PLUGIN);
    host.safe = 2;
    host.safe_listed = true;
    assert_eq!(
        &host.run()[..5],
        [Plugin, SafeCount, SafeListed, DisabledCount, Find]
    );
}

#[test]
fn a_core_module_never_reads_the_disabled_list() {
    let mut host = Host::plugin(TYPE_CORE);
    host.disabled = 3;
    host.disabled_listed = true;
    assert_eq!(&host.run()[..4], [Plugin, SafeCount, Find, Open]);
}

#[test]
fn a_disabled_plugin_is_made_disabled() {
    let mut host = Host::plugin(TYPE_PLUGIN);
    host.disabled = 1;
    host.disabled_listed = true;
    assert_eq!(
        host.run(),
        [
            Plugin,
            SafeCount,
            DisabledCount,
            DisabledListed,
            Disable(STATE_DISABLED),
            Log(Log::Disabled, None)
        ]
    );
}

#[test]
fn an_unlisted_plugin_is_not_disabled() {
    let mut host = Host::plugin(TYPE_PLUGIN);
    host.disabled = 1;
    assert_eq!(
        &host.run()[..5],
        [Plugin, SafeCount, DisabledCount, DisabledListed, Find]
    );
}

#[test]
fn a_legacy_plugin_with_a_core_name_is_skipped() {
    let mut host = Host::plugin(TYPE_LEGACY_PLUGIN);
    host.core_name = true;
    assert_eq!(
        host.run(),
        [
            Plugin,
            SafeCount,
            DisabledCount,
            CoreName,
            Log(Log::LegacyCore, None)
        ]
    );
    let host = Host::plugin(TYPE_LEGACY_PLUGIN);
    assert_eq!(
        &host.run()[..5],
        [Plugin, SafeCount, DisabledCount, CoreName, Find]
    );
}

#[test]
fn an_already_loaded_module_names_the_loaded_one() {
    for (module_type, line, existing) in [
        (TYPE_CORE, Log::LoadedCore, None),
        (TYPE_LEGACY_PLUGIN, Log::LoadedLegacy, Some(1)),
        (TYPE_PLUGIN, Log::LoadedPlugin, Some(1)),
    ] {
        let mut host = Host::plugin(module_type);
        host.loaded = true;
        let calls = host.run();
        assert_eq!(calls.last(), Some(&Log(line, existing)), "{module_type}");
        assert!(!calls.contains(&Open));
    }
}

#[test]
fn open_failures_are_logged_disabled_and_counted() {
    for (code, line, disable, counted) in [
        (
            MODULE_MISSING_EXPORTS,
            Some(Log::MissingExports),
            None,
            false,
        ),
        (
            MODULE_FAILED_TO_OPEN,
            Some(Log::FailedToOpen),
            Some(STATE_FAILED_TO_OPEN),
            true,
        ),
        (MODULE_ERROR, Some(Log::Error), None, true),
        (
            MODULE_INCOMPATIBLE_VER,
            Some(Log::IncompatibleVersion),
            Some(STATE_FAILED_TO_OPEN),
            true,
        ),
        (MODULE_HARDCODED_SKIP, None, None, false),
    ] {
        let mut host = Host::plugin(TYPE_PLUGIN);
        host.code = code;
        let mut want = SKIPS.to_vec();
        want.extend(line.map(|line| Log(line, None)));
        want.extend(disable.map(Disable));
        if counted {
            want.extend([HasFailInfo, CountFailure]);
        }
        assert_eq!(host.run(), want, "{code}");
    }
}

#[test]
fn a_failure_is_not_counted_without_fail_info() {
    let mut host = Host::plugin(TYPE_PLUGIN);
    host.code = MODULE_ERROR;
    host.fail_info = false;
    assert_eq!(host.run().last(), Some(&HasFailInfo));
}

#[test]
fn a_core_module_that_fails_to_open_continues_without_it() {
    let mut host = Host::plugin(TYPE_CORE);
    host.code = MODULE_FAILED_TO_OPEN;
    assert_eq!(
        &host.run()[3..],
        [
            Open,
            Log(Log::FailedToOpen, None),
            Disable(STATE_FAILED_TO_OPEN),
            SetType(Some(10)),
            Log(Log::CoreContinues, None)
        ]
    );
    // An incompatible core module still fails.
    let mut host = Host::plugin(TYPE_CORE);
    host.code = MODULE_INCOMPATIBLE_VER;
    assert_eq!(host.run().last(), Some(&CountFailure));
}

#[test]
fn a_module_that_fails_to_initialize_is_freed_and_disabled_with_its_type() {
    let mut host = Host::plugin(TYPE_PLUGIN);
    host.init = false;
    assert_eq!(
        &host.run()[4..],
        [
            Open,
            Init(Some(2)),
            Free(Some(2)),
            Disable(STATE_FAILED_TO_INITIALIZE),
            SetType(Some(10))
        ]
    );
}
