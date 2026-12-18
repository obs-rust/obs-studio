//! Safe mirrors of the active-state bookkeeping in `obs-video-active-states.c.h`
//! over a recording host: the mix list, its mutex, each mix's three was-active
//! flags, atomic counters and frame-data clears. Pins the full flag/counter
//! matrix against `video_output_step::activation`, plus what the C makes hard
//! to see: the lock brackets every read, clear and write-back and is released
//! on every path, the count is read once, the read order
//! (raw_was, gpu_was, was, raw count, GPU count), the clear order
//! (base, raw, GPU, with two `deque_free` calls on the raw path), the write-back
//! order (gpu_was, raw_was, was), duplicate list entries and handles forwarded
//! unchanged from `mix_at`.
use core::ffi::c_long;
use obs_core::video_active_states::{Host as _HostTrait, update_active_states};
use obs_core::video_output_step::{Activation, ActivationInput, activation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Deque {
    Buffer,
    Gpu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Lock,
    Unlock,
    Count,
    At { index: usize, mix: usize },
    RawWas(usize),
    GpuWas(usize),
    Was(usize),
    RawActive(usize),
    GpuEncoderActive(usize),
    ClearBase(usize),
    DequeFree { mix: usize, deque: Deque },
    ClearRaw(usize),
    MemsetTextures(usize),
    ClearGpu(usize),
    SetGpuWas(usize, bool),
    SetRawWas(usize, bool),
    SetWas(usize, bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Mix {
    raw_was: bool,
    gpu_was: bool,
    was: bool,
    raw: c_long,
    gpu: c_long,
    texture_rendered: bool,
    texture_converted: bool,
    textures_copied: [bool; 2],
    cur_texture: i32,
    buffer_frees: u32,
    gpu_frees: u32,
    sentinel: u64,
}

impl Mix {
    fn new(raw_was: bool, gpu_was: bool, was: bool, raw: c_long, gpu: c_long) -> Self {
        Mix {
            raw_was,
            gpu_was,
            was,
            raw,
            gpu,
            texture_rendered: true,
            texture_converted: true,
            textures_copied: [true, true],
            cur_texture: 1,
            buffer_frees: 0,
            gpu_frees: 0,
            sentinel: 0xA5A5_5A5A_DEAD_BEEF,
        }
    }
}

#[derive(Default)]
struct Host {
    mixes: Vec<Mix>,
    /// Pool indices in list order; duplicate handles are allowed.
    list: Vec<usize>,
    locked: bool,
    events: Vec<Event>,
}

impl Host {
    fn new(mixes: Vec<Mix>, list: Vec<usize>) -> Self {
        Host {
            mixes,
            list,
            ..Host::default()
        }
    }

    /// Runs `update_active_states()` once and checks the lock and count
    /// invariants every call must satisfy; returns the recorded events.
    fn step(&mut self) -> Vec<Event> {
        self.events.clear();
        update_active_states(self);
        assert!(
            self.mixes
                .iter()
                .all(|mix| mix.sentinel == 0xA5A5_5A5A_DEAD_BEEF),
            "no mix field outside the port's reach changed"
        );
        assert_eq!(self.events.first(), Some(&Event::Lock));
        assert_eq!(self.events.last(), Some(&Event::Unlock));
        assert_eq!(
            self.events
                .iter()
                .filter(|event| matches!(event, Event::Lock))
                .count(),
            1,
            "the mutex is locked exactly once"
        );
        assert_eq!(
            self.events
                .iter()
                .filter(|event| matches!(event, Event::Unlock))
                .count(),
            1,
            "the mutex is unlocked exactly once"
        );
        assert_eq!(
            self.events
                .iter()
                .filter(|event| matches!(event, Event::Count))
                .count(),
            1,
            "the mix count is read exactly once"
        );
        self.events.clone()
    }
}

impl _HostTrait for Host {
    type Mix = usize;

    fn lock_mixes(&mut self) {
        assert!(!self.locked, "recursive lock");
        self.locked = true;
        self.events.push(Event::Lock);
    }

    fn unlock_mixes(&mut self) {
        assert!(self.locked, "unlock without lock");
        self.locked = false;
        self.events.push(Event::Unlock);
    }

    fn mix_count(&mut self) -> usize {
        assert!(self.locked, "mix count read outside the lock");
        self.events.push(Event::Count);
        self.list.len()
    }

    fn mix_at(&mut self, index: usize) -> Self::Mix {
        assert!(self.locked, "mix list read outside the lock");
        assert!(index < self.list.len(), "read past the mix list");
        let mix = self.list[index];
        assert!(mix < self.mixes.len(), "list entry outside the mix pool");
        self.events.push(Event::At { index, mix });
        mix
    }

    fn raw_was_active(&mut self, mix: Self::Mix) -> bool {
        assert!(self.locked, "raw_was_active read outside the lock");
        self.events.push(Event::RawWas(mix));
        self.mixes[mix].raw_was
    }

    fn gpu_was_active(&mut self, mix: Self::Mix) -> bool {
        assert!(self.locked, "gpu_was_active read outside the lock");
        self.events.push(Event::GpuWas(mix));
        self.mixes[mix].gpu_was
    }

    fn was_active(&mut self, mix: Self::Mix) -> bool {
        assert!(self.locked, "was_active read outside the lock");
        self.events.push(Event::Was(mix));
        self.mixes[mix].was
    }

    fn raw_active(&mut self, mix: Self::Mix) -> c_long {
        assert!(self.locked, "raw_active read outside the lock");
        self.events.push(Event::RawActive(mix));
        self.mixes[mix].raw
    }

    fn gpu_encoder_active(&mut self, mix: Self::Mix) -> c_long {
        assert!(self.locked, "gpu_encoder_active read outside the lock");
        self.events.push(Event::GpuEncoderActive(mix));
        self.mixes[mix].gpu
    }

    fn clear_base_frame_data(&mut self, mix: Self::Mix) {
        assert!(self.locked, "base frame clear outside the lock");
        self.events.push(Event::ClearBase(mix));
        let state = &mut self.mixes[mix];
        state.texture_rendered = false;
        state.texture_converted = false;
        state.buffer_frees += 1;
        self.events.push(Event::DequeFree {
            mix,
            deque: Deque::Buffer,
        });
        state.cur_texture = 0;
    }

    fn clear_raw_frame_data(&mut self, mix: Self::Mix) {
        assert!(self.locked, "raw frame clear outside the lock");
        self.events.push(Event::ClearRaw(mix));
        self.events.push(Event::MemsetTextures(mix));
        let state = &mut self.mixes[mix];
        state.textures_copied = [false, false];
        state.buffer_frees += 1;
        self.events.push(Event::DequeFree {
            mix,
            deque: Deque::Buffer,
        });
    }

    fn clear_gpu_frame_data(&mut self, mix: Self::Mix) {
        assert!(self.locked, "GPU frame clear outside the lock");
        self.events.push(Event::ClearGpu(mix));
        self.mixes[mix].gpu_frees += 1;
        self.events.push(Event::DequeFree {
            mix,
            deque: Deque::Gpu,
        });
    }

    fn set_gpu_was_active(&mut self, mix: Self::Mix, active: bool) {
        assert!(self.locked, "gpu_was_active write outside the lock");
        self.events.push(Event::SetGpuWas(mix, active));
        self.mixes[mix].gpu_was = active;
    }

    fn set_raw_was_active(&mut self, mix: Self::Mix, active: bool) {
        assert!(self.locked, "raw_was_active write outside the lock");
        self.events.push(Event::SetRawWas(mix, active));
        self.mixes[mix].raw_was = active;
    }

    fn set_was_active(&mut self, mix: Self::Mix, active: bool) {
        assert!(self.locked, "was_active write outside the lock");
        self.events.push(Event::SetWas(mix, active));
        self.mixes[mix].was = active;
    }
}

fn expected_events(step: &Activation, mix: usize) -> Vec<Event> {
    let mut events = vec![
        Event::Lock,
        Event::Count,
        Event::At { index: 0, mix },
        Event::RawWas(mix),
        Event::GpuWas(mix),
        Event::Was(mix),
        Event::RawActive(mix),
        Event::GpuEncoderActive(mix),
    ];
    if step.clear_base {
        events.push(Event::ClearBase(mix));
        events.push(Event::DequeFree {
            mix,
            deque: Deque::Buffer,
        });
    }
    if step.clear_raw {
        events.push(Event::ClearRaw(mix));
        events.push(Event::MemsetTextures(mix));
        events.push(Event::DequeFree {
            mix,
            deque: Deque::Buffer,
        });
    }
    if step.clear_gpu {
        events.push(Event::ClearGpu(mix));
        events.push(Event::DequeFree {
            mix,
            deque: Deque::Gpu,
        });
    }
    events.push(Event::SetGpuWas(mix, step.gpu_active));
    events.push(Event::SetRawWas(mix, step.raw_active));
    events.push(Event::SetWas(mix, step.active));
    events.push(Event::Unlock);
    events
}

fn expected_mix(before: &Mix, step: &Activation) -> Mix {
    let mut after = before.clone();
    if step.clear_base {
        after.texture_rendered = false;
        after.texture_converted = false;
        after.buffer_frees += 1;
        after.cur_texture = 0;
    }
    if step.clear_raw {
        after.textures_copied = [false, false];
        after.buffer_frees += 1;
    }
    if step.clear_gpu {
        after.gpu_frees += 1;
    }
    after.gpu_was = step.gpu_active;
    after.raw_was = step.raw_active;
    after.was = step.active;
    after
}

fn activation_for(mix: &Mix) -> Activation {
    activation(&ActivationInput {
        raw_was_active: mix.raw_was,
        gpu_was_active: mix.gpu_was,
        was_active: mix.was,
        raw_active: mix.raw,
        gpu_encoder_active: mix.gpu,
    })
}

#[test]
fn empty_list_reads_only_its_count() {
    let mut host = Host::new(Vec::new(), Vec::new());
    assert_eq!(
        host.step(),
        [Event::Lock, Event::Count, Event::Unlock],
        "an empty list takes the lock, reads the count once and unlocks"
    );
    assert!(host.mixes.is_empty());
}

#[test]
fn full_flag_counter_matrix_matches_activation() {
    let extremes: [c_long; 5] = [c_long::MIN, -1, 0, 1, c_long::MAX];
    for raw_was in [false, true] {
        for gpu_was in [false, true] {
            for was in [false, true] {
                for &raw in &extremes {
                    for &gpu in &extremes {
                        let before = Mix::new(raw_was, gpu_was, was, raw, gpu);
                        let expected_activation = activation_for(&before);
                        let expected_state = expected_mix(&before, &expected_activation);
                        let mut host = Host::new(vec![before], vec![0]);
                        let events = host.step();
                        let context = format!(
                            "raw_was={raw_was} gpu_was={gpu_was} was={was} raw={raw} gpu={gpu}"
                        );
                        assert_eq!(
                            events,
                            expected_events(&expected_activation, 0),
                            "event order for {context}"
                        );
                        assert_eq!(host.mixes[0], expected_state, "state for {context}");
                    }
                }
            }
        }
    }
}

#[test]
fn read_and_write_back_orders_are_exact() {
    let mut host = Host::new(vec![Mix::new(true, true, false, 0, 0)], vec![0]);
    let events = host.step();
    assert_eq!(
        events,
        [
            Event::Lock,
            Event::Count,
            Event::At { index: 0, mix: 0 },
            Event::RawWas(0),
            Event::GpuWas(0),
            Event::Was(0),
            Event::RawActive(0),
            Event::GpuEncoderActive(0),
            Event::SetGpuWas(0, false),
            Event::SetRawWas(0, false),
            Event::SetWas(0, false),
            Event::Unlock,
        ],
        "was flags are read in order, then atomic raw and GPU counts, then gpu_was/raw_was/was are written"
    );
}

#[test]
fn all_three_clears_run_base_then_raw_then_gpu() {
    let before = Mix::new(false, false, false, 1, 1);
    let expected_activation = activation_for(&before);
    assert!(expected_activation.clear_base);
    assert!(expected_activation.clear_raw);
    assert!(expected_activation.clear_gpu);
    let expected_state = expected_mix(&before, &expected_activation);
    let mut host = Host::new(vec![before], vec![0]);
    let events = host.step();
    assert_eq!(events, expected_events(&expected_activation, 0));
    let base = events
        .iter()
        .position(|event| *event == Event::ClearBase(0))
        .unwrap();
    let raw = events
        .iter()
        .position(|event| *event == Event::ClearRaw(0))
        .unwrap();
    let gpu = events
        .iter()
        .position(|event| *event == Event::ClearGpu(0))
        .unwrap();
    assert!(base < raw && raw < gpu, "base, then raw, then GPU clears");
    let free_buffer: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, event)| {
            **event
                == Event::DequeFree {
                    mix: 0,
                    deque: Deque::Buffer,
                }
        })
        .map(|(index, _)| index)
        .collect();
    assert_eq!(free_buffer.len(), 2, "base and raw each free the raw deque");
    assert!(
        free_buffer[0] < gpu && free_buffer[1] < gpu,
        "both raw-deque frees happen before the GPU clear"
    );
    assert_eq!(host.mixes[0], expected_state);
    assert_eq!(host.mixes[0].buffer_frees, 2);
    assert_eq!(host.mixes[0].gpu_frees, 1);
}

#[test]
fn raw_only_clear_frees_the_raw_deque_once() {
    let before = Mix::new(false, true, true, 1, 0);
    let expected_activation = activation_for(&before);
    assert!(!expected_activation.clear_base);
    assert!(expected_activation.clear_raw);
    assert!(!expected_activation.clear_gpu);
    let expected_state = expected_mix(&before, &expected_activation);
    let mut host = Host::new(vec![before], vec![0]);
    let events = host.step();
    assert_eq!(events, expected_events(&expected_activation, 0));
    assert_eq!(
        events
            .iter()
            .filter(|event| **event == Event::ClearRaw(0))
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| {
                **event
                    == Event::DequeFree {
                        mix: 0,
                        deque: Deque::Buffer,
                    }
            })
            .count(),
        1
    );
    assert_eq!(host.mixes[0], expected_state);
    assert_eq!(host.mixes[0].buffer_frees, 1);
    assert_eq!(host.mixes[0].gpu_frees, 0);
    assert!(host.mixes[0].texture_rendered);
    assert!(host.mixes[0].texture_converted);
    assert_eq!(host.mixes[0].cur_texture, 1);
}

#[test]
fn gpu_only_clear_frees_the_gpu_deque() {
    let before = Mix::new(true, false, true, 0, 1);
    let expected_activation = activation_for(&before);
    assert!(!expected_activation.clear_base);
    assert!(!expected_activation.clear_raw);
    assert!(expected_activation.clear_gpu);
    let expected_state = expected_mix(&before, &expected_activation);
    let mut host = Host::new(vec![before], vec![0]);
    let events = host.step();
    assert_eq!(events, expected_events(&expected_activation, 0));
    assert_eq!(host.mixes[0], expected_state);
    assert_eq!(host.mixes[0].buffer_frees, 0);
    assert_eq!(host.mixes[0].gpu_frees, 1);
    assert_eq!(host.mixes[0].textures_copied, [true, true]);
}

#[test]
fn base_only_clear_resets_base_fields_without_clearing_textures() {
    let before = Mix::new(true, true, false, 1, 0);
    let expected_activation = activation_for(&before);
    assert!(expected_activation.clear_base);
    assert!(!expected_activation.clear_raw);
    assert!(!expected_activation.clear_gpu);
    let expected_state = expected_mix(&before, &expected_activation);
    let mut host = Host::new(vec![before], vec![0]);
    let events = host.step();
    assert_eq!(events, expected_events(&expected_activation, 0));
    assert_eq!(host.mixes[0], expected_state);
    assert_eq!(host.mixes[0].buffer_frees, 1);
    assert_eq!(host.mixes[0].gpu_frees, 0);
    assert_eq!(host.mixes[0].textures_copied, [true, true]);
}

#[test]
fn duplicate_entries_are_each_visited_with_their_handles() {
    let mixes = vec![
        Mix::new(true, true, false, 0, 0),
        Mix::new(false, false, false, 0, 0),
        Mix::new(false, false, false, 1, 0),
    ];
    // Handle 2 is visited twice; handle 1 is never listed; handle 0 once.
    let list = vec![2, 0, 2];
    let expected_second = {
        let before = mixes[2].clone();
        let first = activation_for(&before);
        let mid = expected_mix(&before, &first);
        let second = activation_for(&mid);
        expected_mix(&mid, &second)
    };
    let mut host = Host::new(mixes, list);
    let events = host.step();
    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                Event::At { index, mix } => Some((*index, *mix)),
                _ => None,
            })
            .collect::<Vec<_>>(),
        vec![(0, 2), (1, 0), (2, 2)],
        "list order and mapped handles are forwarded unchanged"
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| **event == Event::RawWas(2))
            .count(),
        2,
        "the second visit reads the twice-listed mix again"
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| **event == Event::RawWas(1))
            .count(),
        0,
        "an unlisted pool mix is never touched"
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, Event::At { mix, .. } if *mix == 1))
            .count(),
        0
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| **event == Event::Count)
            .count(),
        1
    );
    assert_eq!(host.mixes[2], expected_second);
    assert_eq!(
        host.mixes[2].buffer_frees, 2,
        "the first visit clears base and raw once"
    );
    assert_eq!(host.mixes[2].gpu_frees, 0);
    assert_eq!(host.mixes[0], {
        let before = Mix::new(true, true, false, 0, 0);
        let act = activation_for(&before);
        expected_mix(&before, &act)
    });
    assert_eq!(
        host.mixes[1],
        Mix::new(false, false, false, 0, 0),
        "unlisted mix stays untouched"
    );
}

#[test]
fn multiple_mixes_each_get_a_full_step_in_list_order() {
    let before0 = Mix::new(false, false, false, 1, 0);
    let before1 = Mix::new(true, true, false, 0, 0);
    let act0 = activation_for(&before0);
    let act1 = activation_for(&before1);
    let expected1 = expected_mix(&before1, &act1);
    let mut host = Host::new(vec![before0.clone(), before1], vec![0, 1, 0]);
    let events = host.step();
    assert_eq!(
        events
            .iter()
            .filter(|event| **event == Event::Count)
            .count(),
        1,
        "the count is read once for the whole walk"
    );
    let ats: Vec<(usize, usize)> = events
        .iter()
        .filter_map(|event| match event {
            Event::At { index, mix } => Some((*index, *mix)),
            _ => None,
        })
        .collect();
    assert_eq!(ats, vec![(0, 0), (1, 1), (2, 0)]);
    // First mix visited twice: its second visit sees the flags written by the
    // first, so the expected state is computed through two steps.
    let expected0_second = {
        let mid = expected_mix(&before0, &act0);
        let act_second = activation_for(&mid);
        expected_mix(&mid, &act_second)
    };
    assert_eq!(host.mixes[0], expected0_second);
    assert_eq!(host.mixes[1], expected1);
}
