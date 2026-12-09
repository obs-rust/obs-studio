//! Loading one found module, from `libobs/obs-module-load-callback.c.h`
//! (#6379).
//!
//! [`load_all_callback`] is `load_all_callback()`, the callback module
//! discovery runs for every module it finds (`obs_load_all_modules2`,
//! `obs_load_core_modules`, `find_core_module`). It first walks the skip
//! ladder of [`skip_step`], making exactly the reads each step names, in that
//! order: whether the binary is an OBS plugin, the safe list, the disabled
//! list, the core module name list and an already loaded module of that name.
//! An empty safe list keeps every module and an empty disabled list disables
//! none. Each terminal step logs its line and stops; the safe-list and
//! disabled skips first make a disabled module.
//!
//! Otherwise it opens the module, logs a failed open at debug level and
//! follows [`open_route`]: a module that failed to open or has the wrong
//! version becomes a disabled module (a core module that failed to open
//! keeps its type and is logged as continuing without it), and a failure is
//! counted in the caller's fail info when it passed one. A module that opened
//! is initialized and follows [`init_route`]: one that failed to initialize
//! is freed and replaced by a disabled module of its type; one that
//! initialized takes its type.

use crate::module_load_rules::{
    List, MODULE_ERROR, MODULE_FAILED_TO_OPEN, MODULE_INCOMPATIBLE_VER, MODULE_MISSING_EXPORTS,
    STATE_DISABLED, STATE_DISABLED_SAFE, Skip, count_failure, disabled_list, init_route, is_core,
    open_route, safe_list, skip_step,
};

/// A line `load_all_callback()` logs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Log {
    /// `Skipping module '%s', not an OBS plugin` (warning, binary path).
    NotPlugin,
    /// `Skipping module '%s', not on safe list` (warning, name).
    NotSafe,
    /// `Skipping module '%s', is disabled` (warning, name).
    Disabled,
    /// `Skipping module '%s', is a legacy core module` (warning, name).
    LegacyCore,
    /// `Skipping core module '%s' at '%s', already loaded` (debug, name and
    /// binary path).
    LoadedCore,
    /// `Skipping legacy plugin '%s' at '%s', already loaded from '%s'`
    /// (warning, name, binary path and the loaded module's binary path).
    LoadedLegacy,
    /// `Skipping plugin '%s' at '%s', already loaded from '%s'` (warning,
    /// as [`Log::LoadedLegacy`]).
    LoadedPlugin,
    /// `Failed to load module file '%s', not an OBS plugin` (debug).
    MissingExports,
    /// `Failed to load module file '%s', module failed to open` (debug).
    FailedToOpen,
    /// `Failed to load module file '%s' (unknown error)` (debug).
    Error,
    /// `Failed to load module file '%s', incompatible version` (debug).
    IncompatibleVersion,
    /// `Core module '%s' could not be opened, continuing without it`
    /// (warning, name).
    CoreContinues,
}

/// What `load_all_callback()` reaches outside itself for the one module it
/// was given.
pub trait LoadCallbackEnv {
    /// A loaded or disabled `obs_module_t *`.
    type Module: Copy;

    /// The module's `enum obs_runtime_module_type`.
    fn module_type(&mut self) -> u32;
    /// `get_plugin_info(bin_path)`: the binary is an OBS plugin.
    fn plugin_info(&mut self) -> bool;
    /// The length of the core's safe module list.
    fn safe_count(&mut self) -> usize;
    /// `obs_module_names_listed()` finds the name on the safe list.
    fn safe_listed(&mut self) -> bool;
    /// The length of the core's disabled module list.
    fn disabled_count(&mut self) -> usize;
    /// `obs_module_names_listed()` finds the name on the disabled list.
    fn disabled_listed(&mut self) -> bool;
    /// `obs_in_core_module_list(name)`.
    fn core_name(&mut self) -> bool;
    /// `obs_get_module(name)`.
    fn find_loaded(&mut self) -> Option<Self::Module>;
    /// Log `line`; the already loaded skips name `existing`'s binary path.
    fn log(&mut self, line: Log, existing: Option<Self::Module>);
    /// `obs_create_disabled_module()` for the module's paths in `state`.
    fn create_disabled(&mut self, state: u32) -> Option<Self::Module>;
    /// `obs_open_module()` for the module's paths: its code and the module
    /// it stored (only read on success).
    fn open(&mut self) -> (i32, Option<Self::Module>);
    /// `obs_init_module()`.
    fn init(&mut self, module: Option<Self::Module>) -> bool;
    /// `free_module()`.
    fn free(&mut self, module: Option<Self::Module>);
    /// Give `module` the module's type.
    fn set_type(&mut self, module: Option<Self::Module>);
    /// The caller passed fail info.
    fn has_fail_info(&mut self) -> bool;
    /// Append the name and `;` to the fail info's list and count it.
    fn count_failure(&mut self);
}

fn is_safe<E: LoadCallbackEnv>(env: &mut E) -> bool {
    match safe_list(env.safe_count()) {
        List::All => true,
        List::None => false,
        List::Match => env.safe_listed(),
    }
}

fn is_disabled<E: LoadCallbackEnv>(env: &mut E) -> bool {
    match disabled_list(env.disabled_count()) {
        List::All => true,
        List::None => false,
        List::Match => env.disabled_listed(),
    }
}

/// Same contract as C `load_all_callback`, for the one module `env` holds.
pub fn load_all_callback<E: LoadCallbackEnv>(env: &mut E) {
    let mut existing = None;
    let mut step = Skip::Start;
    let mut value = false;

    loop {
        let module_type = env.module_type();
        step = skip_step(step, module_type, value);
        match step {
            Skip::Load => break,
            Skip::Plugin => value = env.plugin_info(),
            Skip::Safe => value = is_safe(env),
            Skip::Disabled => value = is_disabled(env),
            Skip::CoreName => value = env.core_name(),
            Skip::Loaded => {
                existing = env.find_loaded();
                value = existing.is_some();
            }
            Skip::NotPlugin => return env.log(Log::NotPlugin, None),
            Skip::DisableSafe => {
                env.create_disabled(STATE_DISABLED_SAFE);
                return env.log(Log::NotSafe, None);
            }
            Skip::Disable => {
                env.create_disabled(STATE_DISABLED);
                return env.log(Log::Disabled, None);
            }
            Skip::LegacyCore => return env.log(Log::LegacyCore, None),
            Skip::LoadedCore => return env.log(Log::LoadedCore, None),
            Skip::LoadedLegacy => return env.log(Log::LoadedLegacy, existing),
            Skip::LoadedPlugin => return env.log(Log::LoadedPlugin, existing),
            // skip_step() never goes back to the start.
            Skip::Start => return,
        }
    }

    let (code, module) = env.open();
    let route = open_route(code);
    match code {
        MODULE_MISSING_EXPORTS => env.log(Log::MissingExports, None),
        MODULE_FAILED_TO_OPEN => env.log(Log::FailedToOpen, None),
        MODULE_ERROR => env.log(Log::Error, None),
        MODULE_INCOMPATIBLE_VER => env.log(Log::IncompatibleVersion, None),
        _ => {}
    }
    if let Some(state) = route.disable {
        let disabled = env.create_disabled(state);
        if route.core_continues && is_core(env.module_type()) {
            env.set_type(disabled);
            return env.log(Log::CoreContinues, None);
        }
    }
    if route.fail {
        if count_failure(env.has_fail_info()) {
            env.count_failure();
        }
        return;
    }
    if route.stop {
        return;
    }

    let route = init_route(env.init(module));
    if route.free {
        env.free(module);
    }
    if let Some(state) = route.disable {
        let disabled = env.create_disabled(state);
        if route.keep_type {
            env.set_type(disabled);
        }
    }
    if route.set_type {
        env.set_type(module);
    }
}
