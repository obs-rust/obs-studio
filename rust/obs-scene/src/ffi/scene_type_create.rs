//! `scene_create`, `scene_getname` and `group_getname`, the `create` and
//! `get_name` callbacks of `scene_info` and `group_info`, over the private
//! adapter `libobs/obs-scene-type-create-fields.c.h`, which keeps the
//! record's layout and allocation, the group type comparison, the signal
//! array and handler, the mutexes, the log lines and the core's private data
//! in C. No layout is mirrored.
use crate::scene_type_create::{self, Create, Mutex};
use core::ffi::{c_char, c_int, c_void};
use core::ptr::{self, NonNull};

/// `OBS_SCENE_TYPE_CREATE_AUDIO` and `_VIDEO` of the adapter.
const AUDIO: c_int = 0;
const VIDEO: c_int = 1;

unsafe extern "C" {
    fn obs_scene_type_create_alloc(source: *mut c_void) -> *mut c_void;
    fn obs_scene_type_create_is_group(source: *const c_void) -> bool;
    fn obs_scene_type_create_mark_group(scene: *mut c_void);
    fn obs_scene_type_create_add_signals(source: *mut c_void);
    fn obs_scene_type_create_init_mutex(scene: *mut c_void, mutex: c_int) -> bool;
    fn obs_scene_type_create_log_init_failed(mutex: c_int);
    fn obs_scene_type_create_absolute() -> bool;
    fn obs_scene_type_create_set_absolute(scene: *mut c_void, value: bool);
    fn obs_scene_type_create_free(scene: *mut c_void);
}

/// A scene record from the adapter's allocation.
#[derive(Clone, Copy)]
struct Scene(NonNull<c_void>);

/// One call's source, passed through as given.
struct Libobs {
    source: *mut c_void,
}

fn which(mutex: Mutex) -> c_int {
    match mutex {
        Mutex::Audio => AUDIO,
        Mutex::Video => VIDEO,
    }
}

impl Create for Libobs {
    type Scene = Scene;

    fn alloc(&mut self) -> Scene {
        // SAFETY: the source being created, live for the call; `bzalloc`
        // aborts rather than answer NULL, as the original relies on.
        let scene = unsafe { obs_scene_type_create_alloc(self.source) };
        Scene(NonNull::new(scene).expect("bzalloc never answers NULL"))
    }

    fn is_group_type(&mut self) -> bool {
        // SAFETY: as in `alloc`; its type info's id is set.
        unsafe { obs_scene_type_create_is_group(self.source) }
    }

    fn mark_group(&mut self, scene: Scene) {
        // SAFETY: the record just allocated.
        unsafe { obs_scene_type_create_mark_group(scene.0.as_ptr()) }
    }

    fn add_signals(&mut self) {
        // SAFETY: as in `alloc`; its signal handler lives with it.
        unsafe { obs_scene_type_create_add_signals(self.source) }
    }

    fn init_mutex(&mut self, scene: Scene, mutex: Mutex) -> bool {
        // SAFETY: the record just allocated; each mutex initialized once.
        unsafe { obs_scene_type_create_init_mutex(scene.0.as_ptr(), which(mutex)) }
    }

    fn log_init_failed(&mut self, mutex: Mutex) {
        // SAFETY: logs a constant line.
        unsafe { obs_scene_type_create_log_init_failed(which(mutex)) }
    }

    fn absolute_coordinates(&mut self) -> bool {
        // SAFETY: reads the core's private data, which lives while libobs
        // is started, as the original does.
        unsafe { obs_scene_type_create_absolute() }
    }

    fn set_absolute_coordinates(&mut self, scene: Scene, value: bool) {
        // SAFETY: the record just allocated.
        unsafe { obs_scene_type_create_set_absolute(scene.0.as_ptr(), value) }
    }

    fn free(&mut self, scene: Scene) {
        // SAFETY: the record just allocated, freed once and not returned.
        unsafe { obs_scene_type_create_free(scene.0.as_ptr()) }
    }
}

/// `scene_create(settings, source)`, the `create` of `scene_info` and
/// `group_info`. Hidden (`rust-hidden.d`), as the C is not `EXPORT`.
///
/// # Safety
/// As the original: `source` is the live source being created, of a started
/// libobs. `settings` is unused.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn scene_create(settings: *mut c_void, source: *mut c_void) -> *mut c_void {
    let _ = settings;
    scene_type_create::scene_create(&mut Libobs { source })
        .map_or(ptr::null_mut(), |scene| scene.0.as_ptr())
}

/// `scene_getname(unused)`, the `get_name` of `scene_info`. Hidden
/// (`rust-hidden.d`), as the C is not `EXPORT`.
#[unsafe(no_mangle)]
pub extern "C" fn scene_getname(unused: *mut c_void) -> *const c_char {
    let _ = unused;
    scene_type_create::scene_name().as_ptr()
}

/// `group_getname(unused)`, the `get_name` of `group_info`. Hidden
/// (`rust-hidden.d`), as the C is not `EXPORT`.
#[unsafe(no_mangle)]
pub extern "C" fn group_getname(unused: *mut c_void) -> *const c_char {
    let _ = unused;
    scene_type_create::group_name().as_ptr()
}
