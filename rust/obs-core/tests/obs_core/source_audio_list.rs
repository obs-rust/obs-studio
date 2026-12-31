//! The owner of the core's audio source list
//! (`obs_core::ffi::source_audio_list`, #7708) on a C core with C sources: the
//! walk of the audio tick follows the links C made, and the mutex is held
//! exactly as long as the value lives. The steps that link and unlink are
//! tested in `obs-source` (`source_audio_list`) and compared with the original C
//! there (`source_init_finalize_parity`, `source_destroy_parity`), and whole
//! ticks in `audio_callback_parity`.

use std::ffi::{c_char, c_int, c_void};
use std::ptr::NonNull;

use obs_c_oracle::audio_callback::{self as c, CoreInit, SourceInit};
use obs_core::ffi::source_audio_list::AudioSources;

struct World(*mut c_void);

impl World {
    /// A core with `count` sources, those in `linked` on its list in that order.
    fn new(count: c_int, linked: &[c_int]) -> Self {
        let init = CoreInit::default();
        // SAFETY: a new world, made this thread's core, and valid arguments.
        unsafe {
            let world = c::oracle_tick_new(48_000, 2, &raw const init);
            for _ in 0..count {
                let source = SourceInit::default();
                c::oracle_tick_add_source(world, &raw const source);
            }
            c::oracle_tick_link_audio(world, linked.as_ptr(), linked.len());
            c::oracle_tick_use(world);
            Self(world)
        }
    }

    fn source(&self, id: c_int) -> NonNull<c_void> {
        // SAFETY: a live world and one of its sources.
        NonNull::new(unsafe { c::oracle_tick_source(self.0, id) }).unwrap()
    }

    /// Whether `audio_sources_mutex` is free.
    fn free(&self) -> bool {
        let mut out = vec![0u8; 65_536];
        // SAFETY: a live world and a buffer of `out.len()` bytes.
        let len =
            unsafe { c::oracle_tick_state(self.0, out.as_mut_ptr().cast::<c_char>(), out.len()) };
        out.truncate(len);
        let state = String::from_utf8(out).unwrap();
        // " tasks <size> <task_mutex> <audio_sources_mutex> <mixes_mutex>"
        let tasks = state.split(" tasks ").nth(1).unwrap();
        let mutexes: Vec<_> = tasks.split([' ', '|']).skip(1).take(3).collect();
        assert_eq!([mutexes[0], mutexes[2]], ["free", "free"], "{state}");
        mutexes[1] == "free"
    }
}

impl Drop for World {
    fn drop(&mut self) {
        // SAFETY: a live world, freed once.
        unsafe { c::oracle_tick_free(self.0) }
    }
}

fn lock(_core: &World) -> AudioSources {
    // SAFETY: the world is this thread's live core and outlives the value in
    // every test.
    unsafe { AudioSources::lock() }
}

#[test]
fn the_walk_follows_the_links_of_c() {
    for linked in [&[][..], &[1], &[2, 0], &[3, 1, 0, 2]] {
        let world = World::new(4, linked);
        let list = lock(&world);
        let mut walked = Vec::new();
        let mut at = list.first();
        while let Some(source) = at {
            walked.push(source);
            assert!(walked.len() <= linked.len());
            // SAFETY: the source came from this value.
            at = unsafe { list.next(source) };
        }
        let want: Vec<_> = linked.iter().map(|id| world.source(*id)).collect();
        assert_eq!(walked, want);
    }
}

#[test]
fn the_mutex_is_held_as_long_as_the_value_lives() {
    let world = World::new(1, &[0]);
    assert!(world.free());
    let list = lock(&world);
    assert!(!world.free());
    assert_eq!(list.first(), Some(world.source(0)));
    drop(list);
    assert!(world.free());
}

#[test]
fn the_walk_sees_what_the_owner_linked_and_unlinked() {
    let world = World::new(3, &[]);
    let mut list = lock(&world);
    // SAFETY: live sources on no list, taken off or gone with their core.
    unsafe {
        list.link_front(world.source(0));
        list.link_front(world.source(1));
        list.link_front(world.source(2));
        list.unlink(world.source(1));
        assert_eq!(list.first(), Some(world.source(2)));
        assert_eq!(list.next(world.source(2)), Some(world.source(0)));
        assert_eq!(list.next(world.source(0)), None);
    }
}
