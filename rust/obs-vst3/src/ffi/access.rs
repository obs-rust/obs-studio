use std::sync::{Mutex, MutexGuard};

/// Drop controller references before the engine unloads the plugin module.
/// Only lifecycle operations take both guards, always GUI first.
pub(super) struct Access<T, G> {
    gui: Mutex<G>,
    engine: Mutex<T>,
}

impl<T, G> Access<T, G> {
    pub(super) fn new(engine: T, gui: G) -> Self {
        Self {
            gui: Mutex::new(gui),
            engine: Mutex::new(engine),
        }
    }
    pub(super) fn gui(&self) -> Option<MutexGuard<'_, G>> {
        self.gui.lock().ok()
    }
    pub(super) fn lifecycle(&self) -> Option<(MutexGuard<'_, G>, MutexGuard<'_, T>)> {
        Some((self.gui()?, self.engine.lock().ok()?))
    }
    pub(super) fn audio(&self) -> Option<MutexGuard<'_, T>> {
        self.engine.try_lock().ok()
    }
}
