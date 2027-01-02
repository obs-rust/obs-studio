//! Vertex buffers, index buffers and GPU timers against the C: the same GL
//! calls in the same order, the same log and the same results, also when any
//! one of the calls fails.

use core::ffi::{c_int, c_void};
use core::ptr;

use obs_c_oracle::gl_buffers::{CHECKED, GlBuffers, RELEASE};
use obs_util::ffi::darray::bmalloc;

use super::gl_port::PORT;
use super::gl_port::buffers::{gs_tvertarray, gs_vb_data};
use super::recorder::{Failure, Recording, TOO_MANY_ERRORS, assert_same, note, record};

const GS_DYNAMIC: u32 = 2;

/// A copy from libobs's allocator, which the buffers take over.
pub fn block<T: Copy>(values: &[T]) -> *mut c_void {
    let size = size_of_val(values);
    // SAFETY: a new block of that size.
    unsafe {
        let block = bmalloc(size.max(1)).cast::<u8>();
        ptr::copy_nonoverlapping(values.as_ptr().cast(), block, size);
        block.cast()
    }
}

#[derive(Clone, Debug)]
pub struct Vertices {
    pub num: usize,
    pub points: bool,
    pub normals: bool,
    pub tangents: bool,
    pub colors: bool,
    /// The floats per vertex of each set of texture coordinates.
    pub textures: Vec<usize>,
    /// Makes the numbers differ from those of other vertices.
    pub seed: u8,
}

impl Vertices {
    fn floats(&self, set: usize, width: usize) -> Vec<f32> {
        (0..self.num * width)
            .map(|i| (usize::from(self.seed) * 1000 + set * 100 + i) as f32)
            .collect()
    }

    /// The content of the buffer for an attribute type and number.
    pub fn content(&self, ty: c_int, index: usize) -> Vec<u8> {
        let floats = match ty {
            3 => return vec![self.seed; self.num * 4],
            4 => self.floats(4 + index, self.textures[index]),
            _ => self.floats(ty as usize, 4),
        };
        floats
            .iter()
            .flat_map(|value| value.to_ne_bytes())
            .collect()
    }

    /// A `struct gs_vb_data`, all from libobs's allocator.
    pub fn data(&self) -> *mut c_void {
        let array = |present: bool, ty: c_int| {
            if present {
                block(&self.content(ty, 0))
            } else {
                ptr::null_mut()
            }
        };
        let textures: Vec<_> = (0..self.textures.len())
            .map(|index| gs_tvertarray {
                width: self.textures[index],
                array: block(&self.content(4, index)),
            })
            .collect();
        let data = gs_vb_data {
            num: self.num,
            points: array(self.points, 0),
            normals: array(self.normals, 1),
            tangents: array(self.tangents, 2),
            colors: array(self.colors, 3).cast(),
            num_tex: textures.len(),
            tvarray: if textures.is_empty() {
                ptr::null_mut()
            } else {
                block(&textures).cast()
            },
        };
        block(&[data_copy(&data)])
    }
}

/// The struct as plain words, which `block` can copy.
fn data_copy(data: &gs_vb_data) -> [usize; 7] {
    [
        data.num,
        data.points.addr(),
        data.normals.addr(),
        data.tangents.addr(),
        data.colors.addr(),
        data.num_tex,
        data.tvarray.addr(),
    ]
}

/// Frees a `struct gs_vb_data` that no buffer took over.
pub fn free_data(data: *mut c_void) {
    use obs_util::ffi::darray::bfree;
    // SAFETY: made by `Vertices::data`.
    unsafe {
        let data = data.cast::<gs_vb_data>();
        for texture in 0..(*data).num_tex {
            bfree((*(*data).tvarray.add(texture)).array);
        }
        for block in [
            (*data).points,
            (*data).normals,
            (*data).tangents,
            (*data).colors.cast(),
            (*data).tvarray.cast(),
            data.cast(),
        ] {
            bfree(block);
        }
    }
}

type Steps<'a> = &'a dyn Fn(&GlBuffers, *mut c_void);

fn run(
    api: &GlBuffers,
    checked: bool,
    chained: bool,
    failure: Option<Failure>,
    steps: Steps<'_>,
) -> Recording {
    record(checked, failure, || {
        // SAFETY: a new device, freed after its last use.
        unsafe {
            let device = (api.device_new)(chained);
            steps(api, device);
            (api.device_free)(device);
        }
    })
}

fn compare_run(checked: bool, chained: bool, failure: Option<Failure>, steps: Steps<'_>) -> usize {
    let api = if checked { CHECKED } else { RELEASE };
    let c = run(&api, checked, chained, failure, steps);
    let port = run(&PORT, checked, chained, failure, steps);
    let context = format!("checked {checked}, chained {chained}, {failure:?}");
    // Also when GL fails a call: a texture coordinate buffer leaked (#7890).
    assert!(
        !c.leaked.iter().any(|(kind, _)| *kind == "buffer"),
        "{context}: {c:#?}"
    );
    assert_same(&context, port, &c);
    c.calls
}

/// Compares the steps without a failure, and with each call failing. Returns
/// the number of runs.
fn compare(chained: bool, steps: Steps<'_>) -> usize {
    let mut runs = 0;
    for checked in [false, true] {
        let calls = compare_run(checked, chained, None, steps);
        for call in 0..calls {
            for errors in [1, TOO_MANY_ERRORS] {
                compare_run(checked, chained, Some(Failure { call, errors }), steps);
            }
        }
        runs += 1 + 2 * calls;
    }
    runs
}

/// Points attribute locations at the buffers: type, semantic number, location.
fn load(
    api: &GlBuffers,
    vertices: *mut c_void,
    indices: *mut c_void,
    attribs: &[(c_int, usize, c_int)],
) {
    let types: Vec<_> = attribs.iter().map(|attrib| attrib.0).collect();
    let indexes: Vec<_> = attribs.iter().map(|attrib| attrib.1).collect();
    let locations: Vec<_> = attribs.iter().map(|attrib| attrib.2).collect();
    // SAFETY: live handles, and three arrays of the same length.
    let loaded = unsafe {
        (api.load)(
            vertices,
            indices,
            types.as_ptr(),
            indexes.as_ptr(),
            locations.as_ptr(),
            attribs.len(),
        )
    };
    note(format!("load = {loaded}"));
}

fn all_vertices() -> Vec<Vertices> {
    let mut all = Vec::new();
    for num in [0, 1, 3] {
        for arrays in 0..16 {
            for textures in [vec![], vec![2], vec![2, 4, 1, 3]] {
                all.push(Vertices {
                    num,
                    points: arrays & 8 == 0,
                    normals: arrays & 1 != 0,
                    tangents: arrays & 2 != 0,
                    colors: arrays & 4 != 0,
                    textures,
                    seed: 1,
                });
            }
        }
    }
    all
}

#[test]
fn vertex_buffers_make_the_same_calls() {
    let vertices_all = all_vertices();
    let last = vertices_all.len() - 1;
    let mut runs = 0;
    let mut idx = 0u64;
    for (vi, vertices) in vertices_all.into_iter().enumerate() {
        let edge = vi == 0 || vi == last;
        for flags in [0, GS_DYNAMIC, GS_DYNAMIC | 1] {
            idx += 1;
            if !edge && !obs_c_oracle::parity::keep(idx) {
                continue;
            }
            runs += compare(false, &|api, device| {
                // SAFETY: live handles, and data that the buffer takes over.
                unsafe {
                    let buffer = (api.vertexbuffer_create)(device, vertices.data(), flags);
                    note(format!("created = {}", !buffer.is_null()));
                    if buffer.is_null() {
                        return;
                    }
                    let data = (api.vertexbuffer_get_data)(buffer);
                    note(format!("data = {}", !data.is_null()));
                    // A static one logs an error (#7890).
                    (api.vertexbuffer_flush)(buffer);
                    (api.load_vertexbuffer)(device, buffer);
                    note(format!(
                        "loaded = {}",
                        (api.device_loaded)(device, false) == buffer.cast_const()
                    ));
                    (api.vertexbuffer_destroy)(buffer);
                }
            });
        }
    }
    let min_runs = obs_c_oracle::parity::scaled_size(10_000);
    assert!(runs > min_runs, "{runs} <= {min_runs}");
}

/// The caller's data can have more or fewer arrays and vertices.
#[test]
fn a_direct_flush_makes_the_same_calls() {
    let full = Vertices {
        num: 3,
        points: true,
        normals: true,
        tangents: true,
        colors: true,
        textures: vec![2, 3],
        seed: 1,
    };
    let bare = Vertices {
        normals: false,
        tangents: false,
        colors: false,
        textures: vec![],
        ..full.clone()
    };
    let vertices_all = all_vertices();
    let last = vertices_all.len() - 1;
    let mut idx = 0u64;
    for own in [&full, &bare] {
        for (vi, mut other) in vertices_all.clone().into_iter().enumerate() {
            idx += 1;
            let edge = vi == 0 || vi == last;
            if !edge && !obs_c_oracle::parity::keep(idx) {
                continue;
            }
            other.seed = 2;
            compare(false, &|api, device| {
                // SAFETY: live handles, and data that the buffer takes over or
                // that lives for the call.
                unsafe {
                    let buffer = (api.vertexbuffer_create)(device, own.data(), GS_DYNAMIC);
                    if buffer.is_null() {
                        return;
                    }
                    let data = other.data();
                    (api.vertexbuffer_flush_direct)(buffer, data);
                    // A caller may also change the buffer's own data.
                    let own = (api.vertexbuffer_get_data)(buffer).cast::<gs_vb_data>();
                    (*own).num = (*own).num.min(1);
                    let textures = std::mem::take(&mut (*own).num_tex);
                    (api.vertexbuffer_flush)(buffer);
                    (api.vertexbuffer_flush_direct)(buffer, data);
                    (*own).num_tex = textures;
                    free_data(data);
                    (api.vertexbuffer_destroy)(buffer);
                }
            });
        }
    }
}

/// A shader's inputs, also ones the buffer does not have, and draws that
/// change them.
#[test]
fn loading_attributes_makes_the_same_calls() {
    let (position, normal, tangent, color, texcoord, target) = (0, 1, 2, 3, 4, 5);
    let all = [
        (position, 0, 0),
        (normal, 0, 1),
        (tangent, 0, 2),
        (color, 0, 3),
        (texcoord, 0, 4),
        (texcoord, 1, 15),
        (texcoord, 0, 16),
        (texcoord, 1, 40),
    ];
    let vertices_all = all_vertices();
    let last = vertices_all.len() - 1;
    for (vi, vertices) in vertices_all.into_iter().enumerate() {
        let edge = vi == 0 || vi == last;
        if !edge && !obs_c_oracle::parity::keep(u64::try_from(vi).unwrap()) {
            continue;
        }
        let indices = [1u16, 2, 3];
        compare(false, &|api, device| {
            // SAFETY: live handles, and data that the buffers take over.
            unsafe {
                let buffer = (api.vertexbuffer_create)(device, vertices.data(), 0);
                let index = (api.indexbuffer_create)(device, 0, block(&indices), 3, 0);
                if !buffer.is_null() {
                    for _ in 0..2 {
                        for &attrib in &all {
                            load(api, buffer, ptr::null_mut(), &[attrib]);
                        }
                    }
                    load(api, buffer, index, &all);
                    load(api, buffer, index, &all[..1]);
                    // Another buffer at the same location, and back.
                    load(api, buffer, index, &[(texcoord, 1, 0), (position, 0, 1)]);
                    load(api, buffer, index, &all[..2]);
                    load(api, buffer, index, &[]);
                    // Not read by the program, not in the buffer, not an input.
                    load(api, buffer, index, &[(position, 0, -1)]);
                    load(api, buffer, index, &[(texcoord, 7, 0)]);
                    load(api, buffer, index, &[(target, 0, 0)]);
                }
                (api.indexbuffer_destroy)(index);
                (api.vertexbuffer_destroy)(buffer);
            }
        });
    }
}

#[test]
fn index_buffers_make_the_same_calls() {
    for ty in [0, 1, 7] {
        for num in [0usize, 1, 5] {
            for flags in [0, GS_DYNAMIC] {
                compare(false, &|api, device| {
                    let indices: Vec<u32> = (0..num as u32).map(|i| i * 0x0001_0003).collect();
                    let other: Vec<u32> = (0..num as u32).map(|i| !i).collect();
                    // SAFETY: live handles, and data that the buffer takes
                    // over or that lives for the call.
                    unsafe {
                        let buffer =
                            (api.indexbuffer_create)(device, ty, block(&indices), num, flags);
                        note(format!("created = {}", !buffer.is_null()));
                        if buffer.is_null() {
                            return;
                        }
                        note(format!(
                            "{} {} {}",
                            (api.indexbuffer_get_num_indices)(buffer),
                            (api.indexbuffer_get_type)(buffer),
                            (api.indexbuffer_get_data)(buffer).is_null()
                        ));
                        (api.indexbuffer_flush)(buffer);
                        (api.indexbuffer_flush_direct)(buffer, other.as_ptr().cast());
                        (api.load_indexbuffer)(device, buffer);
                        note(format!(
                            "loaded = {}",
                            (api.device_loaded)(device, true) == buffer.cast_const()
                        ));
                        (api.indexbuffer_destroy)(buffer);
                    }
                });
            }
        }
    }
}

#[test]
fn destroying_nothing_is_allowed() {
    compare(false, &|api, _| {
        // SAFETY: null is allowed.
        unsafe {
            (api.vertexbuffer_destroy)(ptr::null_mut());
            (api.indexbuffer_destroy)(ptr::null_mut());
            (api.timer_destroy)(ptr::null_mut());
            (api.timer_range_destroy)(ptr::null_mut());
        }
    });
}

/// A static buffer has no data any more. The C used to read through its null
/// pointer before it checked that the buffer is dynamic (#7890); now both
/// flushes log an error and upload nothing. A dynamic buffer flushes.
#[test]
fn flushing_a_static_vertex_buffer_is_an_error() {
    let vertices = &all_vertices()[0];
    let error = [
        "log 100: vertex buffer is not dynamic",
        "log 100: gs_vertexbuffer_flush (GL) failed",
    ];
    for (name, api) in [
        ("C release", RELEASE),
        ("C checked", CHECKED),
        ("port", PORT),
    ] {
        let checked = name == "C checked";
        for flags in [0, GS_DYNAMIC] {
            let recording = run(&api, checked, false, None, &|api, device| {
                // SAFETY: live handles, and data that the buffer takes over or
                // that lives for the call.
                unsafe {
                    let buffer = (api.vertexbuffer_create)(device, vertices.data(), flags);
                    note("flush".into());
                    (api.vertexbuffer_flush)(buffer);
                    let data = vertices.data();
                    (api.vertexbuffer_flush_direct)(buffer, data);
                    free_data(data);
                    note("done".into());
                    (api.vertexbuffer_destroy)(buffer);
                }
            });
            let from = recording.trace.iter().position(|line| line == "flush");
            let to = recording.trace.iter().position(|line| line == "done");
            let flushes = &recording.trace[from.unwrap() + 1..to.unwrap()];
            if flags == 0 {
                assert_eq!(flushes, [error, error].concat(), "{name}");
            } else {
                assert!(
                    flushes
                        .iter()
                        .any(|line| line.starts_with("glMapBufferRange")),
                    "{name}: {flushes:#?}"
                );
                assert!(
                    !flushes.iter().any(|line| line.starts_with("log")),
                    "{name}: {flushes:#?}"
                );
            }
            assert!(recording.leaked.is_empty(), "{name}: {recording:#?}");
        }
    }
}

fn ticks(api: &GlBuffers, timer: *mut c_void) {
    let mut ticks = 0;
    // SAFETY: a live timer and an out parameter.
    let known = unsafe { (api.timer_get_data)(timer, &raw mut ticks) };
    note(format!("ticks = {:?}", known.then_some(ticks)));
}

fn range_data(api: &GlBuffers, range: *mut c_void) {
    let (mut disjoint, mut frequency) = (false, 0);
    // SAFETY: a live range and out parameters.
    let known = unsafe { (api.timer_range_get_data)(range, &raw mut disjoint, &raw mut frequency) };
    note(format!("range = {known} {disjoint} {frequency}"));
}

/// The use the source profiler makes of them: timers inside each other, two
/// frames, and the results read later.
#[test]
fn nested_timers_make_the_same_calls() {
    for chained in [false, true] {
        compare(chained, &|api, device| {
            // SAFETY: live handles.
            unsafe {
                let ranges = [0; 2].map(|_| (api.timer_range_create)(device));
                let timers = [0; 3].map(|_| (api.timer_create)(device));
                for frame in 0..3 {
                    let range = ranges[frame % 2];
                    (api.timer_range_begin)(range);
                    for &timer in timers.iter().filter(|timer| !timer.is_null()) {
                        (api.timer_begin)(timer);
                    }
                    for &timer in timers.iter().rev().filter(|timer| !timer.is_null()) {
                        (api.timer_end)(timer);
                    }
                    (api.timer_range_end)(range);
                    for _ in 0..2 {
                        range_data(api, range);
                        for &timer in timers.iter().filter(|timer| !timer.is_null()) {
                            ticks(api, timer);
                        }
                    }
                }
                for timer in timers {
                    (api.timer_destroy)(timer);
                }
                for range in ranges {
                    (api.timer_range_destroy)(range);
                }
            }
        });
    }
}

struct Random(u64);

impl Random {
    /// xorshift64.
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 32) as usize % limit
    }
}

/// Every order of calls that keeps the handles live, a wrong one included: an
/// end without a begin, a range in a range, a timer over two ranges.
#[test]
fn any_order_of_timer_calls_makes_the_same_calls() {
    let seeds = u64::from(obs_c_oracle::parity::cases(1500));
    for seed in 1..=seeds {
        let steps: Steps<'_> = &|api, device| {
            let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let mut timers = [ptr::null_mut::<c_void>(); 3];
            let mut ranges = [ptr::null_mut::<c_void>(); 3];
            // SAFETY: only live handles are used.
            unsafe {
                for _ in 0..40 {
                    let slot = random.below(3);
                    let action = random.below(12);
                    note(format!("{action} on {slot}"));
                    if action < 6 {
                        let timer = &mut timers[slot];
                        if timer.is_null() {
                            *timer = (api.timer_create)(device);
                            note(format!("created = {}", !timer.is_null()));
                            continue;
                        }
                        match action {
                            0 => {
                                (api.timer_destroy)(*timer);
                                *timer = ptr::null_mut();
                            }
                            1 | 2 => (api.timer_begin)(*timer),
                            3 | 4 => (api.timer_end)(*timer),
                            _ => ticks(api, *timer),
                        }
                    } else {
                        let range = &mut ranges[slot];
                        if range.is_null() {
                            *range = (api.timer_range_create)(device);
                            continue;
                        }
                        match action {
                            6 => {
                                (api.timer_range_destroy)(*range);
                                *range = ptr::null_mut();
                            }
                            7 | 8 => (api.timer_range_begin)(*range),
                            9 => (api.timer_range_end)(*range),
                            _ => range_data(api, *range),
                        }
                    }
                }
                for range in ranges {
                    (api.timer_range_destroy)(range);
                }
                for timer in timers {
                    (api.timer_destroy)(timer);
                }
            }
        };
        for checked in [false, true] {
            for chained in [false, true] {
                let calls = compare_run(checked, chained, None, steps);
                let mut random = Random(seed);
                for _ in 0..4.min(calls) {
                    let failure = Failure {
                        call: random.below(calls),
                        errors: 1,
                    };
                    compare_run(checked, chained, Some(failure), steps);
                }
            }
        }
    }
}
