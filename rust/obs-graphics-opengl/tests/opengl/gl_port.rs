//! The parts of the port that call GL, built into the test program, and
//! [`PORT`]: their functions behind the same table as the C's.
#![allow(
    dead_code,
    non_camel_case_types,
    reason = "the crate's modules, of which the tests use a part"
)]

use core::ffi::{c_int, c_void};

use obs_c_oracle::gl_buffers::GlBuffers;

use self::buffers::{Attrib, AttribType, IndexBuffer};
use self::device::{CopyMethod, Device};
use self::gl::Gl;

#[path = "../../src/ffi/buffers.rs"]
pub mod buffers;
#[path = "../../src/ffi/device.rs"]
pub mod device;
#[path = "../../src/ffi/drawing.rs"]
pub mod drawing;
#[path = "../../src/ffi/formats.rs"]
pub mod formats;
#[path = "../../src/ffi/gl.rs"]
pub mod gl;
#[path = "../../src/ffi/params.rs"]
pub mod params;
#[path = "../../src/ffi/parser.rs"]
pub mod parser;
#[cfg(unix)]
#[path = "../../src/ffi/host.rs"]
mod real_host;
#[path = "../../src/ffi/samplers.rs"]
pub mod samplers;
#[path = "../../src/ffi/shaders.rs"]
pub mod shaders;
#[path = "../../src/ffi/stagesurf.rs"]
pub mod stagesurf;
#[path = "../../src/ffi/state.rs"]
pub mod state;
#[path = "../../src/ffi/targets.rs"]
pub mod targets;
#[path = "../../src/ffi/textures.rs"]
pub mod textures;
#[path = "../../src/ffi/timers.rs"]
pub mod timers;
#[path = "../../src/ffi/units.rs"]
pub mod units;

pub use super::glsl::port as shader_parser;

/// Stands in for `src/ffi/host.rs`.
pub mod host {
    use core::ffi::{c_int, c_void};

    pub const LOG_ERROR: c_int = 100;
    pub const LOG_WARNING: c_int = 200;
    pub const LOG_DEBUG: c_int = 400;

    pub use super::super::recorder::{check_hot_calls, log};

    /// # Safety
    /// As `bfree`.
    pub unsafe fn bfree(pointer: *mut c_void) {
        // SAFETY: as the caller promises.
        unsafe { obs_util::ffi::darray::bfree(pointer) };
    }

    /// # Safety
    /// As `bmalloc`.
    pub unsafe fn bmalloc(size: usize) -> *mut c_void {
        // SAFETY: as the caller promises.
        unsafe { obs_util::ffi::darray::bmalloc(size) }
    }

    /// The Rust parser of the hybrid libobs.
    pub fn parser_functions() -> Option<&'static super::parser::Functions> {
        super::super::parser_functions::get()
    }
}

unsafe extern "C" fn device_new(chained: bool) -> *mut c_void {
    // SAFETY: the tests put a fake or a real GL into glad's pointers first.
    let gl = unsafe { Gl::current() };
    Box::into_raw(Box::new(Device::new(gl, chained, CopyMethod::Arb))).cast()
}

unsafe extern "C" fn device_free(device: *mut c_void) {
    // SAFETY: made by `device_new`.
    drop(unsafe { Box::from_raw(device.cast::<Device>()) });
}

unsafe extern "C" fn device_loaded(device: *const c_void, index_buffer: bool) -> *const c_void {
    // SAFETY: made by `device_new`.
    let device = unsafe { &*device.cast::<Device>() };
    if index_buffer {
        device.index_buffer.cast()
    } else {
        device.vertex_buffer.cast()
    }
}

unsafe extern "C" fn load(
    vertices: *mut c_void,
    indices: *mut c_void,
    types: *const c_int,
    indexes: *const usize,
    locations: *const c_int,
    num: usize,
) -> bool {
    // SAFETY: live handles, and arrays of `num`.
    unsafe {
        let attribs: Vec<_> = (0..num)
            .map(|i| Attrib {
                ty: match *types.add(i) {
                    0 => AttribType::Position,
                    1 => AttribType::Normal,
                    2 => AttribType::Tangent,
                    3 => AttribType::Color,
                    4 => AttribType::Texcoord,
                    _ => AttribType::Target,
                },
                index: *indexes.add(i),
                location: *locations.add(i),
            })
            .collect();
        (*vertices.cast::<buffers::VertexBuffer>())
            .load(&attribs, indices.cast::<IndexBuffer>().as_ref())
    }
}

unsafe extern "C" fn timer_get_data(timer: *mut c_void, ticks: *mut u64) -> bool {
    // SAFETY: a live timer and an out parameter.
    unsafe {
        let time = timers::timer_ticks(timer.cast());
        time.inspect(|&time| ticks.write(time)).is_some()
    }
}

unsafe extern "C" fn timer_range_get_data(
    range: *mut c_void,
    disjoint: *mut bool,
    frequency: *mut u64,
) -> bool {
    // SAFETY: a live range and out parameters.
    unsafe {
        disjoint.write(timers::range_is_disjoint(range.cast()));
        frequency.write(1_000_000_000);
    }
    true
}

unsafe extern "C" fn set_log(_: Option<extern "C" fn(c_int, *const core::ffi::c_char)>) {}

/// `field = |args| call`, as functions of the C ABI.
macro_rules! table {
    ($($field:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)? = $call:expr;)*) => {
        $(unsafe extern "C" fn $field($($arg: $ty),*) $(-> $ret)? {
            // SAFETY: the tests keep the contract of the C functions.
            unsafe { $call }
        })*
        pub const PORT: GlBuffers = GlBuffers {
            set_log,
            device_new,
            device_free,
            device_loaded,
            load,
            timer_get_data,
            timer_range_get_data,
            $($field),*
        };
    };
}

/// The lookup that the module itself uses.
#[cfg(unix)]
#[test]
fn symbols_are_found_by_name() {
    // `malloc` stands in for the functions of libobs, which this program does
    // not export.
    assert!(real_host::symbol(c"malloc").is_some());
    assert_eq!(real_host::symbol(c"obs_no_such_function"), None);
    real_host::log(real_host::LOG_ERROR, "nobody gets this");
    // SAFETY: null is allowed.
    unsafe { real_host::bfree(core::ptr::null_mut()) };
}

type Handle = *mut c_void;

table! {
    vertexbuffer_create(device: Handle, data: Handle, flags: u32) -> Handle =
        buffers::vertexbuffer_create(device.cast(), data.cast(), flags).cast();
    vertexbuffer_destroy(buffer: Handle) = buffers::vertexbuffer_destroy(buffer.cast());
    vertexbuffer_flush(buffer: Handle) =
        buffers::vertexbuffer_flush(buffer.cast(), core::ptr::null());
    vertexbuffer_flush_direct(buffer: Handle, data: *const c_void) =
        buffers::vertexbuffer_flush(buffer.cast(), data.cast());
    vertexbuffer_get_data(buffer: *const c_void) -> Handle =
        buffers::vertexbuffer_data(buffer.cast()).cast();
    load_vertexbuffer(device: Handle, buffer: Handle) =
        buffers::load_vertexbuffer(device.cast(), buffer.cast());
    indexbuffer_create(device: Handle, ty: c_int, indices: Handle, num: usize, flags: u32) -> Handle =
        buffers::indexbuffer_create(device.cast(), ty, indices, num, flags).cast();
    indexbuffer_destroy(buffer: Handle) = buffers::indexbuffer_destroy(buffer.cast());
    indexbuffer_flush(buffer: Handle) = buffers::indexbuffer_flush(buffer.cast(), None);
    indexbuffer_flush_direct(buffer: Handle, data: *const c_void) =
        buffers::indexbuffer_flush(buffer.cast(), Some(data));
    indexbuffer_get_data(buffer: *const c_void) -> Handle =
        buffers::indexbuffer_data(buffer.cast());
    indexbuffer_get_num_indices(buffer: *const c_void) -> usize =
        buffers::indexbuffer_len(buffer.cast());
    indexbuffer_get_type(buffer: *const c_void) -> c_int =
        buffers::indexbuffer_type(buffer.cast());
    load_indexbuffer(device: Handle, buffer: Handle) =
        buffers::load_indexbuffer(device.cast(), buffer.cast());
    timer_create(device: Handle) -> Handle = timers::timer_create(device.cast()).cast();
    timer_destroy(timer: Handle) = timers::timer_destroy(timer.cast());
    timer_begin(timer: Handle) = timers::timer_begin(timer.cast());
    timer_end(timer: Handle) = timers::timer_end(timer.cast());
    timer_range_create(device: Handle) -> Handle = timers::range_create(device.cast()).cast();
    timer_range_destroy(range: Handle) = timers::range_destroy(range.cast());
    timer_range_begin(range: Handle) = timers::range_begin(range.cast());
    timer_range_end(range: Handle) = timers::range_end(range.cast());
}
