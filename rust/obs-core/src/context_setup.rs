//! A context's setup and teardown (`libobs/obs-context-setup.c.h`, #6406).
//!
//! Every source, output, encoder, service and canvas embeds a context. Its
//! setup zeroes it, records the type and private flag, then creates in turn
//! the rename-cache mutex, the signal handler and the proc handler,
//! stopping at the first that fails; it then takes the caller's UUID when it
//! is exactly `UUID_STR_LENGTH` long, or else generates one for a source or
//! canvas only, names the context and takes references on its settings and
//! hotkey data. A failed setup tears down what was made. The teardown
//! releases the hotkeys, the handlers and the settings, takes the context out
//! of its list, destroys the mutex, frees the name, the UUID and every name
//! in the rename cache, then zeroes the context. The control step gives the
//! context its weak-reference control block and destroy callback.
//!
//! The context stays C-owned, as do the allocator, the handlers, the UUID
//! generator and the unnamed-name rule: [`SetupHost`] wraps the field reads
//! and writes and those calls; this module decides which calls are made,
//! and in which order.

/// `enum obs_obj_type`, as the C passes it.
pub type ObjType = i32;
/// `OBS_OBJ_TYPE_SOURCE`.
pub const OBJ_TYPE_SOURCE: ObjType = 1;
/// `OBS_OBJ_TYPE_CANVAS`.
pub const OBJ_TYPE_CANVAS: ObjType = 5;

/// The fields and calls the setup trio uses.
pub trait SetupHost {
    type Context: Copy;
    /// The caller's name, UUID, settings, hotkey data, object or destroy
    /// callback, passed through as given (never read here).
    type Uuid: Copy;
    type Name: Copy;
    type Data: Copy;
    type Object: Copy;
    type Destroy: Copy;

    /// `memset` to zero, then `private` and `type`.
    fn reset(&mut self, context: Self::Context, kind: ObjType, private: bool);
    /// Initialize `rename_cache_mutex`: `false` when it failed.
    fn init_rename_mutex(&mut self, context: Self::Context) -> bool;
    /// `signals = signal_handler_create()`: `false` when it failed.
    fn create_signals(&mut self, context: Self::Context) -> bool;
    /// `procs = proc_handler_create()`: `false` when it failed.
    fn create_procs(&mut self, context: Self::Context) -> bool;
    /// `strlen(uuid) == UUID_STR_LENGTH`.
    fn uuid_is_full(&mut self, uuid: Self::Uuid) -> bool;
    /// `uuid = bstrdup(uuid)`.
    fn copy_uuid(&mut self, context: Self::Context, uuid: Self::Uuid);
    /// `uuid = os_generate_uuid()`.
    fn generate_uuid(&mut self, context: Self::Context);
    /// `name = dup_name(name, private)`.
    fn assign_name(&mut self, context: Self::Context, name: Option<Self::Name>);
    /// `settings = obs_data_newref(settings)`.
    fn take_settings(&mut self, context: Self::Context, settings: Option<Self::Data>);
    /// `hotkey_data = obs_data_newref(hotkey_data)`.
    fn take_hotkey_data(&mut self, context: Self::Context, hotkey_data: Option<Self::Data>);

    /// `obs_hotkeys_context_release`.
    fn release_hotkeys(&mut self, context: Self::Context);
    /// `signal_handler_destroy(signals)`.
    fn destroy_signals(&mut self, context: Self::Context);
    /// `proc_handler_destroy(procs)`.
    fn destroy_procs(&mut self, context: Self::Context);
    /// `obs_data_release(settings)`.
    fn release_settings(&mut self, context: Self::Context);
    /// `obs_context_data_remove`.
    fn remove(&mut self, context: Self::Context);
    /// `pthread_mutex_destroy(&rename_cache_mutex)`.
    fn destroy_rename_mutex(&mut self, context: Self::Context);
    /// `bfree(name)`.
    fn free_name(&mut self, context: Self::Context);
    /// `bfree(uuid)`.
    fn free_uuid(&mut self, context: Self::Context);
    /// `rename_cache.num`.
    fn cached_names(&mut self, context: Self::Context) -> usize;
    /// `bfree(rename_cache.array[index])`.
    fn free_cached_name(&mut self, context: Self::Context, index: usize);
    /// `da_free(rename_cache)`.
    fn free_rename_cache(&mut self, context: Self::Context);
    /// `memset` to zero.
    fn clear(&mut self, context: Self::Context);

    /// `control = bzalloc(sizeof(obs_weak_object_t))`, `control->object =
    /// object`.
    fn create_control(&mut self, context: Self::Context, object: Self::Object);
    /// `destroy = destroy`.
    fn set_destroy(&mut self, context: Self::Context, destroy: Self::Destroy);
}

/// What the caller passes to [`init`].
pub struct Setup<H: SetupHost> {
    pub kind: ObjType,
    pub settings: Option<H::Data>,
    pub name: Option<H::Name>,
    pub uuid: Option<H::Uuid>,
    pub hotkey_data: Option<H::Data>,
    pub private: bool,
}

/// `obs_context_data_init_wrap`: the steps up to the first that fails.
fn init_steps<H: SetupHost>(host: &mut H, context: H::Context, setup: &Setup<H>) -> bool {
    host.reset(context, setup.kind, setup.private);

    if !host.init_rename_mutex(context)
        || !host.create_signals(context)
        || !host.create_procs(context)
    {
        return false;
    }

    match setup.uuid {
        Some(uuid) if host.uuid_is_full(uuid) => host.copy_uuid(context, uuid),
        // Only sources and canvases get a generated UUID.
        _ if setup.kind == OBJ_TYPE_SOURCE || setup.kind == OBJ_TYPE_CANVAS => {
            host.generate_uuid(context);
        }
        _ => {}
    }

    host.assign_name(context, setup.name);
    host.take_settings(context, setup.settings);
    host.take_hotkey_data(context, setup.hotkey_data);
    true
}

/// `obs_context_data_init`: set the context up; on a failed step, tear
/// down what was made and return `false`.
pub fn init<H: SetupHost>(host: &mut H, context: H::Context, setup: &Setup<H>) -> bool {
    if init_steps(host, context, setup) {
        true
    } else {
        free(host, context);
        false
    }
}

/// `obs_context_data_free`: release and free everything the context holds,
/// then zero it.
pub fn free<H: SetupHost>(host: &mut H, context: H::Context) {
    host.release_hotkeys(context);
    host.destroy_signals(context);
    host.destroy_procs(context);
    host.release_settings(context);
    host.remove(context);
    host.destroy_rename_mutex(context);
    host.free_name(context);
    host.free_uuid(context);

    // Read the count each time, as the C loop does.
    let mut index = 0;
    while index < host.cached_names(context) {
        host.free_cached_name(context, index);
        index += 1;
    }
    host.free_rename_cache(context);

    host.clear(context);
}

/// `obs_context_init_control`: the weak-reference control block, then the
/// destroy callback.
pub fn init_control<H: SetupHost>(
    host: &mut H,
    context: H::Context,
    object: H::Object,
    destroy: H::Destroy,
) {
    host.create_control(context, object);
    host.set_destroy(context, destroy);
}
