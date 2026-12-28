//! `oracle_*` builds of the vertex buffers, index buffers and GPU timers of
//! `libobs-opengl` (oracle/gl_buffers.c), and glad, the GL loader they use.
//!
//! [`RELEASE`] does not check the GL calls made on every draw, [`CHECKED`]
//! does, as a debug build of OBS.

use core::ffi::{c_char, c_int, c_void};

/// What glad calls to look up a GL function.
pub type GlLoader = unsafe extern "C" fn(*const c_char) -> *mut c_void;

unsafe extern "C" {
    /// Fills in glad's pointers. A context must be current.
    pub fn gladLoadGLLoader(load: GlLoader);
}

/// One build of the C. Handles are the C's pointers.
#[derive(Clone, Copy)]
pub struct GlBuffers {
    pub set_log: unsafe extern "C" fn(Option<extern "C" fn(c_int, *const c_char)>),
    pub device_new: unsafe extern "C" fn(bool) -> *mut c_void,
    pub device_free: unsafe extern "C" fn(*mut c_void),
    pub device_loaded: unsafe extern "C" fn(*const c_void, bool) -> *const c_void,
    /// `load_vb_buffers`, with the types, semantic numbers and locations of
    /// the inputs.
    pub load: unsafe extern "C" fn(
        *mut c_void,
        *mut c_void,
        *const c_int,
        *const usize,
        *const c_int,
        usize,
    ) -> bool,
    pub vertexbuffer_create: unsafe extern "C" fn(*mut c_void, *mut c_void, u32) -> *mut c_void,
    pub vertexbuffer_destroy: unsafe extern "C" fn(*mut c_void),
    pub vertexbuffer_flush: unsafe extern "C" fn(*mut c_void),
    pub vertexbuffer_flush_direct: unsafe extern "C" fn(*mut c_void, *const c_void),
    pub vertexbuffer_get_data: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    pub load_vertexbuffer: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub indexbuffer_create:
        unsafe extern "C" fn(*mut c_void, c_int, *mut c_void, usize, u32) -> *mut c_void,
    pub indexbuffer_destroy: unsafe extern "C" fn(*mut c_void),
    pub indexbuffer_flush: unsafe extern "C" fn(*mut c_void),
    pub indexbuffer_flush_direct: unsafe extern "C" fn(*mut c_void, *const c_void),
    pub indexbuffer_get_data: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    pub indexbuffer_get_num_indices: unsafe extern "C" fn(*const c_void) -> usize,
    pub indexbuffer_get_type: unsafe extern "C" fn(*const c_void) -> c_int,
    pub load_indexbuffer: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub timer_create: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub timer_destroy: unsafe extern "C" fn(*mut c_void),
    pub timer_begin: unsafe extern "C" fn(*mut c_void),
    pub timer_end: unsafe extern "C" fn(*mut c_void),
    pub timer_get_data: unsafe extern "C" fn(*mut c_void, *mut u64) -> bool,
    pub timer_range_create: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub timer_range_destroy: unsafe extern "C" fn(*mut c_void),
    pub timer_range_begin: unsafe extern "C" fn(*mut c_void),
    pub timer_range_end: unsafe extern "C" fn(*mut c_void),
    pub timer_range_get_data: unsafe extern "C" fn(*mut c_void, *mut bool, *mut u64) -> bool,
}

macro_rules! build {
    ($table:ident, $($field:ident = $symbol:ident($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        pub const $table: GlBuffers = {
            unsafe extern "C" { $(fn $symbol($(_: $arg),*) $(-> $ret)?;)* }
            GlBuffers { $($field: $symbol),* }
        };
    };
}

build! {
    RELEASE,
    set_log = oracle_gl_set_log(Option<extern "C" fn(c_int, *const c_char)>);
    device_new = oracle_gl_device_new(bool) -> *mut c_void;
    device_free = oracle_gl_device_free(*mut c_void);
    device_loaded = oracle_gl_device_loaded(*const c_void, bool) -> *const c_void;
    load = oracle_gl_load(*mut c_void, *mut c_void, *const c_int, *const usize, *const c_int, usize) -> bool;
    vertexbuffer_create = oracle_gl_vertexbuffer_create(*mut c_void, *mut c_void, u32) -> *mut c_void;
    vertexbuffer_destroy = oracle_gl_vertexbuffer_destroy(*mut c_void);
    vertexbuffer_flush = oracle_gl_vertexbuffer_flush(*mut c_void);
    vertexbuffer_flush_direct = oracle_gl_vertexbuffer_flush_direct(*mut c_void, *const c_void);
    vertexbuffer_get_data = oracle_gl_vertexbuffer_get_data(*const c_void) -> *mut c_void;
    load_vertexbuffer = oracle_gl_load_vertexbuffer(*mut c_void, *mut c_void);
    indexbuffer_create = oracle_gl_indexbuffer_create(*mut c_void, c_int, *mut c_void, usize, u32) -> *mut c_void;
    indexbuffer_destroy = oracle_gl_indexbuffer_destroy(*mut c_void);
    indexbuffer_flush = oracle_gl_indexbuffer_flush(*mut c_void);
    indexbuffer_flush_direct = oracle_gl_indexbuffer_flush_direct(*mut c_void, *const c_void);
    indexbuffer_get_data = oracle_gl_indexbuffer_get_data(*const c_void) -> *mut c_void;
    indexbuffer_get_num_indices = oracle_gl_indexbuffer_get_num_indices(*const c_void) -> usize;
    indexbuffer_get_type = oracle_gl_indexbuffer_get_type(*const c_void) -> c_int;
    load_indexbuffer = oracle_gl_load_indexbuffer(*mut c_void, *mut c_void);
    timer_create = oracle_gl_timer_create(*mut c_void) -> *mut c_void;
    timer_destroy = oracle_gl_timer_destroy(*mut c_void);
    timer_begin = oracle_gl_timer_begin(*mut c_void);
    timer_end = oracle_gl_timer_end(*mut c_void);
    timer_get_data = oracle_gl_timer_get_data(*mut c_void, *mut u64) -> bool;
    timer_range_create = oracle_gl_timer_range_create(*mut c_void) -> *mut c_void;
    timer_range_destroy = oracle_gl_timer_range_destroy(*mut c_void);
    timer_range_begin = oracle_gl_timer_range_begin(*mut c_void);
    timer_range_end = oracle_gl_timer_range_end(*mut c_void);
    timer_range_get_data = oracle_gl_timer_range_get_data(*mut c_void, *mut bool, *mut u64) -> bool;
}

build! {
    CHECKED,
    set_log = oracle_glc_set_log(Option<extern "C" fn(c_int, *const c_char)>);
    device_new = oracle_glc_device_new(bool) -> *mut c_void;
    device_free = oracle_glc_device_free(*mut c_void);
    device_loaded = oracle_glc_device_loaded(*const c_void, bool) -> *const c_void;
    load = oracle_glc_load(*mut c_void, *mut c_void, *const c_int, *const usize, *const c_int, usize) -> bool;
    vertexbuffer_create = oracle_glc_vertexbuffer_create(*mut c_void, *mut c_void, u32) -> *mut c_void;
    vertexbuffer_destroy = oracle_glc_vertexbuffer_destroy(*mut c_void);
    vertexbuffer_flush = oracle_glc_vertexbuffer_flush(*mut c_void);
    vertexbuffer_flush_direct = oracle_glc_vertexbuffer_flush_direct(*mut c_void, *const c_void);
    vertexbuffer_get_data = oracle_glc_vertexbuffer_get_data(*const c_void) -> *mut c_void;
    load_vertexbuffer = oracle_glc_load_vertexbuffer(*mut c_void, *mut c_void);
    indexbuffer_create = oracle_glc_indexbuffer_create(*mut c_void, c_int, *mut c_void, usize, u32) -> *mut c_void;
    indexbuffer_destroy = oracle_glc_indexbuffer_destroy(*mut c_void);
    indexbuffer_flush = oracle_glc_indexbuffer_flush(*mut c_void);
    indexbuffer_flush_direct = oracle_glc_indexbuffer_flush_direct(*mut c_void, *const c_void);
    indexbuffer_get_data = oracle_glc_indexbuffer_get_data(*const c_void) -> *mut c_void;
    indexbuffer_get_num_indices = oracle_glc_indexbuffer_get_num_indices(*const c_void) -> usize;
    indexbuffer_get_type = oracle_glc_indexbuffer_get_type(*const c_void) -> c_int;
    load_indexbuffer = oracle_glc_load_indexbuffer(*mut c_void, *mut c_void);
    timer_create = oracle_glc_timer_create(*mut c_void) -> *mut c_void;
    timer_destroy = oracle_glc_timer_destroy(*mut c_void);
    timer_begin = oracle_glc_timer_begin(*mut c_void);
    timer_end = oracle_glc_timer_end(*mut c_void);
    timer_get_data = oracle_glc_timer_get_data(*mut c_void, *mut u64) -> bool;
    timer_range_create = oracle_glc_timer_range_create(*mut c_void) -> *mut c_void;
    timer_range_destroy = oracle_glc_timer_range_destroy(*mut c_void);
    timer_range_begin = oracle_glc_timer_range_begin(*mut c_void);
    timer_range_end = oracle_glc_timer_range_end(*mut c_void);
    timer_range_get_data = oracle_glc_timer_range_get_data(*mut c_void, *mut bool, *mut u64) -> bool;
}
