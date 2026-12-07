//! `obs_output_create()` (`libobs/obs-output-create.c.h`, #6268): the first
//! step of an output's life.
//!
//! The type is looked up before anything is allocated. The new output's
//! four mutexes (interleaved, delay, pause, packet callbacks) and its
//! stopping event are initialized in that order, then its context, which
//! gets the ten output signals. Any of those failing destroys the half-built
//! output and returns NULL. The stopping event is then signalled, so a stop
//! of an output that never started does not wait.
//!
//! An unknown id logs `Output ID '<id>' not found` and keeps an owned copy
//! of the id; a registered type's info is copied and its module becomes the
//! owner. A raw output (one whose copied flags lack `OBS_OUTPUT_ENCODED`,
//! so an unknown id too) takes core video, then core audio. The type's
//! `get_defaults`, when it has one, fills the output's settings. Then the
//! reconnect stop event is initialized (a failure destroys the output and
//! returns NULL), the reconnect defaults are set, the output becomes valid,
//! its control block points at it, it takes the next profiler serial and
//! goes to the head of the core output list.
//!
//! Only then, and only for a registered type, is the plugin's create called;
//! an output it gives no data logs `Failed to create output '<name>'!`, yet
//! is still returned. Every output returned logs its `created` debug line.
//!
//! Every read and write goes through [`Create`], in the original's order,
//! so the private layout, the list, the logs and the plugin call stay in C.

/// The four mutexes, in the order the output initializes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mutex {
    /// `output->interleaved_mutex`.
    Interleaved,
    /// `output->delay_mutex`.
    Delay,
    /// `output->pause.mutex`.
    Pause,
    /// `output->pkt_callbacks_mutex`.
    PktCallbacks,
}

impl Mutex {
    /// Every mutex, in the order they are initialized.
    pub const ALL: [Self; 4] = [
        Self::Interleaved,
        Self::Delay,
        Self::Pause,
        Self::PktCallbacks,
    ];

    /// The adapter's index of the mutex.
    #[must_use]
    pub const fn index(self) -> u32 {
        match self {
            Self::Interleaved => 0,
            Self::Delay => 1,
            Self::Pause => 2,
            Self::PktCallbacks => 3,
        }
    }
}

/// One `obs_output_create(id, name, settings, hotkey_data)` call, as the
/// constructor sees it.
pub trait Create {
    /// `info = find_output(id)`, kept for the later steps; true when the
    /// type is registered.
    fn find_info(&mut self) -> bool;
    /// `bzalloc(sizeof(struct obs_output))`, then
    /// `pthread_mutex_init_value()` on each of the four mutexes.
    fn alloc(&mut self);
    /// `pthread_mutex_init(mutex, NULL) == 0`.
    fn init_mutex(&mut self, mutex: Mutex) -> bool;
    /// `os_event_init(&output->stopping_event, OS_EVENT_TYPE_MANUAL) == 0`.
    fn init_stopping_event(&mut self) -> bool;
    /// `obs_context_data_init(&output->context, OBS_OBJ_TYPE_OUTPUT,
    /// settings, name, NULL, hotkey_data, false)`.
    fn init_context(&mut self) -> bool;
    /// `signal_handler_add_array(output->context.signals, output_signals)`.
    fn add_signals(&mut self);
    /// `os_event_signal(output->stopping_event)`.
    fn signal_stopping(&mut self);
    /// `blog(LOG_ERROR, "Output ID '%s' not found", id)`.
    fn log_not_found(&mut self);
    /// `output->info.id = bstrdup(id)`, `output->owns_info_id = true`.
    fn own_id(&mut self);
    /// `output->info = *info`.
    fn copy_info(&mut self);
    /// `output->context.owner = obs_output_get_module(info->id)`.
    fn set_owner(&mut self);
    /// `flag_encoded(output)`: the copied flags have `OBS_OUTPUT_ENCODED`.
    fn encoded(&mut self) -> bool;
    /// `output->video = obs_get_video()`.
    fn use_core_video(&mut self);
    /// `output->audio = obs_get_audio()`.
    fn use_core_audio(&mut self);
    /// `output->info.get_defaults` is not NULL.
    fn has_get_defaults(&mut self) -> bool;
    /// `output->info.get_defaults(output->context.settings)`.
    fn get_defaults(&mut self);
    /// `os_event_init(&output->reconnect_stop_event, OS_EVENT_TYPE_MANUAL)
    /// == 0`.
    fn init_reconnect_event(&mut self) -> bool;
    /// The reconnect defaults: 2 s, 20 retries, exponent `1.5f +
    /// rand_float(0) * 0.05f`.
    fn set_reconnect_defaults(&mut self);
    /// `output->valid = true`.
    fn set_valid(&mut self);
    /// `obs_context_init_control(&output->context, output,
    /// obs_output_destroy)`.
    fn init_control(&mut self);
    /// `output->profiler_serial` = the next output serial.
    fn assign_serial(&mut self);
    /// `obs_context_data_insert()` at the head of the core output list.
    fn insert(&mut self);
    /// `output->context.data = info->create(output->context.settings,
    /// output)`.
    fn plugin_create(&mut self);
    /// `output->context.data` is not NULL.
    fn has_data(&mut self) -> bool;
    /// `blog(LOG_ERROR, "Failed to create output '%s'!", name)`.
    fn log_create_failed(&mut self);
    /// `blog(LOG_DEBUG, "output '%s' (%s) created", name, id)`.
    fn log_created(&mut self);
    /// `obs_output_destroy(output)`: the failure path.
    fn destroy(&mut self);
}

/// `obs_output_create()`: true when the new output is returned, false when
/// it was destroyed and NULL is returned.
pub fn create<C: Create>(output: &mut C) -> bool {
    let registered = output.find_info();
    output.alloc();

    if !init_sync_and_context(output) {
        output.destroy();
        return false;
    }

    output.signal_stopping();

    if registered {
        output.copy_info();
        output.set_owner();
    } else {
        output.log_not_found();
        output.own_id();
    }
    if !output.encoded() {
        output.use_core_video();
        output.use_core_audio();
    }
    if output.has_get_defaults() {
        output.get_defaults();
    }

    if !output.init_reconnect_event() {
        output.destroy();
        return false;
    }

    output.set_reconnect_defaults();
    output.set_valid();
    output.init_control();
    output.assign_serial();
    output.insert();

    if registered {
        output.plugin_create();
    }
    if !output.has_data() {
        output.log_create_failed();
    }

    output.log_created();
    true
}

/// The mutexes, the stopping event, then the context and its signals; false
/// at the first that fails.
fn init_sync_and_context<C: Create>(output: &mut C) -> bool {
    for mutex in Mutex::ALL {
        if !output.init_mutex(mutex) {
            return false;
        }
    }
    if !output.init_stopping_event() || !output.init_context() {
        return false;
    }
    output.add_signals();
    true
}
