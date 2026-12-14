use std::sync::{Mutex, MutexGuard};

pub(super) struct Access<T>(Mutex<T>);

impl<T> Access<T> {
    pub(super) fn new(engine: T) -> Self {
        Self(Mutex::new(engine))
    }
    pub(super) fn gui(&self) -> Option<MutexGuard<'_, T>> {
        self.0.lock().ok()
    }
    pub(super) fn lifecycle(&self) -> Option<MutexGuard<'_, T>> {
        self.0.lock().ok()
    }
    pub(super) fn audio(&self) -> Option<MutexGuard<'_, T>> {
        self.0.try_lock().ok()
    }
}
