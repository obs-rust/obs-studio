//! A fake OpenGL that writes down every call, for comparing the port with the
//! C: the same steps must make the same calls with the same data, in the same
//! order, and log the same. Any one call can be made to fail.
//!
//! The functions go into the pointers of the glad loader, which both sides
//! call GL through. To record another function, add it to [`install`].

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::fmt::Debug;
use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::sync::Once;

use super::gl_port::gl::glad::*;

/// Which call fails, and how many errors it leaves in GL's queue.
#[derive(Clone, Copy, Debug)]
pub struct Failure {
    pub call: usize,
    pub errors: usize,
}

/// One more than the C reads before it gives up. Fewer would leave none for
/// that case, and more would stay in the queue.
pub const TOO_MANY_ERRORS: usize = 9;

#[derive(Default)]
struct Fake {
    trace: Vec<String>,
    failure: Option<Failure>,
    calls: usize,
    errors: VecDeque<c_uint>,
    last_name: c_uint,
    /// Every object that was made and not deleted: its kind and name.
    live: BTreeSet<(&'static str, c_uint)>,
    mapped: Vec<u8>,
    clock: u64,
    check_hot_calls: bool,
}

/// What a run did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Recording {
    /// The GL calls, log lines and notes, in order.
    pub trace: Vec<String>,
    /// The number of calls that could have failed.
    pub calls: usize,
    /// The objects that were not deleted.
    pub leaked: BTreeSet<(&'static str, c_uint)>,
}

thread_local! {
    static FAKE: RefCell<Fake> = RefCell::default();
}

fn with<T>(run: impl FnOnce(&mut Fake) -> T) -> T {
    FAKE.with_borrow_mut(run)
}

/// Records what `run` does with GL on this thread.
pub fn record(check_hot_calls: bool, failure: Option<Failure>, run: impl FnOnce()) -> Recording {
    install();
    with(|fake| {
        *fake = Fake {
            failure,
            check_hot_calls,
            ..Fake::default()
        };
    });
    run();
    with(|fake| Recording {
        trace: std::mem::take(&mut fake.trace),
        calls: fake.calls,
        leaked: std::mem::take(&mut fake.live),
    })
}

/// Writes down something else that must be the same, as a returned value.
pub fn note(text: String) {
    with(|fake| fake.trace.push(text));
}

pub fn check_hot_calls() -> bool {
    with(|fake| fake.check_hot_calls)
}

pub fn log(level: c_int, message: &str) {
    note(format!("log {level}: {message}"));
}

/// [`log`] for the C.
pub extern "C" fn c_log(level: c_int, message: *const c_char) {
    // SAFETY: the oracle passes a C string.
    let message = unsafe { CStr::from_ptr(message) };
    log(level, &message.to_string_lossy());
}

/// The bytes behind a pointer argument.
struct Bytes(*const c_void, isize);

impl Debug for Bytes {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0.is_null() {
            return f.write_str("null");
        }
        // SAFETY: GL reads this many bytes from the argument.
        let bytes = unsafe { core::slice::from_raw_parts(self.0.cast::<u8>(), self.1 as usize) };
        write!(f, "{bytes:02x?}")
    }
}

/// Writes down a call. False if it is the one that fails; it then has no other
/// effect than its errors.
fn call(name: &str, args: &[&dyn Debug]) -> bool {
    let args: Vec<_> = args.iter().map(|arg| format!("{arg:?}")).collect();
    with(|fake| {
        fake.trace.push(format!("{name}({})", args.join(", ")));
        let number = fake.calls;
        fake.calls += 1;
        match fake.failure {
            Some(failure) if failure.call == number => {
                const GL_OUT_OF_MEMORY: c_uint = 0x0505;
                fake.errors
                    .extend(core::iter::repeat_n(GL_OUT_OF_MEMORY, failure.errors));
                false
            }
            _ => true,
        }
    })
}

/// A `glGen*` function.
fn generate(function: &str, kind: &'static str, count: c_int, names: *mut c_uint) {
    if !call(function, &[&count]) {
        return;
    }
    with(|fake| {
        for index in 0..count as usize {
            fake.last_name += 1;
            fake.live.insert((kind, fake.last_name));
            // SAFETY: the caller has room for `count` names.
            unsafe { names.add(index).write(fake.last_name) };
        }
    });
}

/// A `glDelete*` function. GL deletes even when an older error is queued.
fn delete(function: &str, kind: &'static str, count: c_int, names: *const c_uint) {
    // SAFETY: the caller passes `count` names.
    let names = unsafe { core::slice::from_raw_parts(names, count as usize) };
    call(function, &[&count, &names]);
    with(|fake| {
        for &name in names {
            if !fake.live.remove(&(kind, name)) {
                fake.trace.push(format!("deleted a dead {kind}: {name}"));
            }
        }
    });
}

/// The fake functions.
mod gl {
    use super::{Bytes, c_int, c_uint, c_void, call, delete, generate, with};

    pub extern "system" fn get_error() -> c_uint {
        with(|fake| {
            let error = fake.errors.pop_front().unwrap_or(0);
            fake.trace.push(format!("glGetError() = {error:#x}"));
            error
        })
    }
    pub extern "system" fn gen_buffers(count: c_int, names: *mut c_uint) {
        generate("glGenBuffers", "buffer", count, names);
    }
    pub extern "system" fn delete_buffers(count: c_int, names: *const c_uint) {
        delete("glDeleteBuffers", "buffer", count, names);
    }
    pub extern "system" fn bind_buffer(target: c_uint, name: c_uint) {
        call("glBindBuffer", &[&target, &name]);
    }
    pub extern "system" fn buffer_data(
        target: c_uint,
        size: isize,
        data: *const c_void,
        usage: c_uint,
    ) {
        call(
            "glBufferData",
            &[&target, &size, &Bytes(data, size), &usage],
        );
    }
    pub extern "system" fn map_buffer_range(
        target: c_uint,
        offset: isize,
        size: isize,
        access: c_uint,
    ) -> *mut c_void {
        if !call("glMapBufferRange", &[&target, &offset, &size, &access]) {
            return core::ptr::null_mut();
        }
        with(|fake| {
            fake.mapped = vec![0xcd; size as usize];
            fake.mapped.as_mut_ptr().cast()
        })
    }
    pub extern "system" fn unmap_buffer(target: c_uint) -> u8 {
        let mapped = with(|fake| std::mem::take(&mut fake.mapped));
        call("glUnmapBuffer", &[&target, &mapped]).into()
    }
    pub extern "system" fn gen_vertex_arrays(count: c_int, names: *mut c_uint) {
        generate("glGenVertexArrays", "vertex array", count, names);
    }
    pub extern "system" fn delete_vertex_arrays(count: c_int, names: *const c_uint) {
        delete("glDeleteVertexArrays", "vertex array", count, names);
    }
    pub extern "system" fn bind_vertex_array(name: c_uint) {
        call("glBindVertexArray", &[&name]);
    }
    pub extern "system" fn vertex_attrib_pointer(
        location: c_uint,
        width: c_int,
        ty: c_uint,
        normalized: u8,
        stride: c_int,
        offset: *const c_void,
    ) {
        call(
            "glVertexAttribPointer",
            &[&location, &width, &ty, &normalized, &stride, &offset],
        );
    }
    pub extern "system" fn enable_vertex_attrib_array(location: c_uint) {
        call("glEnableVertexAttribArray", &[&location]);
    }
    pub extern "system" fn gen_queries(count: c_int, names: *mut c_uint) {
        generate("glGenQueries", "query", count, names);
    }
    pub extern "system" fn delete_queries(count: c_int, names: *const c_uint) {
        delete("glDeleteQueries", "query", count, names);
    }
    pub extern "system" fn query_counter(name: c_uint, target: c_uint) {
        call("glQueryCounter", &[&name, &target]);
    }
    pub extern "system" fn begin_query(target: c_uint, name: c_uint) {
        call("glBeginQuery", &[&target, &name]);
    }
    pub extern "system" fn end_query(target: c_uint) {
        call("glEndQuery", &[&target]);
    }
    /// Not available on every third call, and each result is later.
    pub extern "system" fn get_query_object_iv(name: c_uint, what: c_uint, value: *mut c_int) {
        if call("glGetQueryObjectiv", &[&name, &what]) {
            let available = with(|fake| {
                fake.clock += 1;
                !fake.clock.is_multiple_of(3)
            });
            // SAFETY: an out parameter.
            unsafe { value.write(available.into()) };
        }
    }
    pub extern "system" fn get_query_object_ui64v(name: c_uint, what: c_uint, value: *mut u64) {
        if call("glGetQueryObjectui64v", &[&name, &what]) {
            let time = with(|fake| {
                fake.clock += 1;
                fake.clock * fake.clock
            });
            // SAFETY: an out parameter.
            unsafe { value.write(time) };
        }
    }
}

/// Puts the fake functions into glad's pointers. They keep their state per
/// thread, so tests can run side by side.
fn install() {
    static ONCE: Once = Once::new();

    // SAFETY: glad's pointers have these types, and no test of this process
    // uses them before this.
    ONCE.call_once(|| unsafe {
        glad_glGetError = Some(gl::get_error);
        glad_glGenBuffers = Some(gl::gen_buffers);
        glad_glDeleteBuffers = Some(gl::delete_buffers);
        glad_glBindBuffer = Some(gl::bind_buffer);
        glad_glBufferData = Some(gl::buffer_data);
        glad_glMapBufferRange = Some(gl::map_buffer_range);
        glad_glUnmapBuffer = Some(gl::unmap_buffer);
        glad_glGenVertexArrays = Some(gl::gen_vertex_arrays);
        glad_glDeleteVertexArrays = Some(gl::delete_vertex_arrays);
        glad_glBindVertexArray = Some(gl::bind_vertex_array);
        glad_glVertexAttribPointer = Some(gl::vertex_attrib_pointer);
        glad_glEnableVertexAttribArray = Some(gl::enable_vertex_attrib_array);
        glad_glGenQueries = Some(gl::gen_queries);
        glad_glDeleteQueries = Some(gl::delete_queries);
        glad_glQueryCounter = Some(gl::query_counter);
        glad_glBeginQuery = Some(gl::begin_query);
        glad_glEndQuery = Some(gl::end_query);
        glad_glGetQueryObjectiv = Some(gl::get_query_object_iv);
        glad_glGetQueryObjectui64v = Some(gl::get_query_object_ui64v);
    });
}
