//! Tier 1 mirrors test_scene_type_create.c through the safe core. The model
//! is one source (of the group type or not), the record it allocates, the two
//! mutex initializations (each succeeding or failing) and the core's private
//! "AbsoluteCoordinates". Every step is recorded, so the order and the steps
//! the original skips after a failure are pinned too. The real records,
//! signal handlers, mutexes and private data stay Tier 2 and Tier 3.
use obs_scene::scene_type_create::{Create, Mutex, group_name, scene_create, scene_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Alloc,
    IsGroupType,
    MarkGroup(u32),
    AddSignals,
    InitMutex(u32, Mutex),
    LogInitFailed(Mutex),
    AbsoluteCoordinates,
    SetAbsoluteCoordinates(u32, bool),
    Free(u32),
}

/// The record the model allocates.
const SCENE: u32 = 7;

#[derive(Default)]
struct Model {
    group: bool,
    audio_fails: bool,
    video_fails: bool,
    absolute: bool,
    calls: Vec<Call>,
}

impl Create for Model {
    type Scene = u32;

    fn alloc(&mut self) -> u32 {
        self.calls.push(Call::Alloc);
        SCENE
    }

    fn is_group_type(&mut self) -> bool {
        self.calls.push(Call::IsGroupType);
        self.group
    }

    fn mark_group(&mut self, scene: u32) {
        self.calls.push(Call::MarkGroup(scene));
    }

    fn add_signals(&mut self) {
        self.calls.push(Call::AddSignals);
    }

    fn init_mutex(&mut self, scene: u32, mutex: Mutex) -> bool {
        self.calls.push(Call::InitMutex(scene, mutex));
        match mutex {
            Mutex::Audio => !self.audio_fails,
            Mutex::Video => !self.video_fails,
        }
    }

    fn log_init_failed(&mut self, mutex: Mutex) {
        self.calls.push(Call::LogInitFailed(mutex));
    }

    fn absolute_coordinates(&mut self) -> bool {
        self.calls.push(Call::AbsoluteCoordinates);
        self.absolute
    }

    fn set_absolute_coordinates(&mut self, scene: u32, value: bool) {
        self.calls.push(Call::SetAbsoluteCoordinates(scene, value));
    }

    fn free(&mut self, scene: u32) {
        self.calls.push(Call::Free(scene));
    }
}

fn run(model: &mut Model) -> Option<u32> {
    scene_create(model)
}

#[test]
fn display_names() {
    assert_eq!(scene_name(), c"Scene");
    assert_eq!(group_name(), c"Group");
}

#[test]
fn a_scene_is_created() {
    let mut model = Model::default();
    assert_eq!(run(&mut model), Some(SCENE));
    assert_eq!(
        model.calls,
        [
            Call::Alloc,
            Call::IsGroupType,
            Call::AddSignals,
            Call::InitMutex(SCENE, Mutex::Audio),
            Call::InitMutex(SCENE, Mutex::Video),
            Call::AbsoluteCoordinates,
            Call::SetAbsoluteCoordinates(SCENE, false),
        ]
    );
}

#[test]
fn a_group_is_marked_before_its_signals() {
    let mut model = Model {
        group: true,
        ..Model::default()
    };
    assert_eq!(run(&mut model), Some(SCENE));
    assert_eq!(
        model.calls,
        [
            Call::Alloc,
            Call::IsGroupType,
            Call::MarkGroup(SCENE),
            Call::AddSignals,
            Call::InitMutex(SCENE, Mutex::Audio),
            Call::InitMutex(SCENE, Mutex::Video),
            Call::AbsoluteCoordinates,
            Call::SetAbsoluteCoordinates(SCENE, false),
        ]
    );
}

#[test]
fn absolute_coordinates_are_read_last() {
    for group in [false, true] {
        let mut model = Model {
            group,
            absolute: true,
            ..Model::default()
        };
        assert_eq!(run(&mut model), Some(SCENE));
        assert_eq!(
            model.calls.last(),
            Some(&Call::SetAbsoluteCoordinates(SCENE, true))
        );
        assert_eq!(
            model.calls[model.calls.len() - 2],
            Call::AbsoluteCoordinates
        );
    }
}

#[test]
fn an_audio_mutex_failure_frees_the_record() {
    let mut model = Model {
        audio_fails: true,
        absolute: true,
        ..Model::default()
    };
    assert_eq!(run(&mut model), None);
    assert_eq!(
        model.calls,
        [
            Call::Alloc,
            Call::IsGroupType,
            Call::AddSignals,
            Call::InitMutex(SCENE, Mutex::Audio),
            Call::LogInitFailed(Mutex::Audio),
            Call::Free(SCENE),
        ]
    );
}

#[test]
fn a_video_mutex_failure_frees_the_record() {
    let mut model = Model {
        group: true,
        video_fails: true,
        ..Model::default()
    };
    assert_eq!(run(&mut model), None);
    // The audio mutex stays initialized: the original frees the record
    // without destroying it.
    assert_eq!(
        model.calls,
        [
            Call::Alloc,
            Call::IsGroupType,
            Call::MarkGroup(SCENE),
            Call::AddSignals,
            Call::InitMutex(SCENE, Mutex::Audio),
            Call::InitMutex(SCENE, Mutex::Video),
            Call::LogInitFailed(Mutex::Video),
            Call::Free(SCENE),
        ]
    );
}

/// The original's steps, written out, for every combination.
fn expected(model: &Model) -> (Option<u32>, Vec<Call>) {
    let mut calls = vec![Call::Alloc, Call::IsGroupType];
    if model.group {
        calls.push(Call::MarkGroup(SCENE));
    }
    calls.push(Call::AddSignals);
    calls.push(Call::InitMutex(SCENE, Mutex::Audio));
    if model.audio_fails {
        calls.extend([Call::LogInitFailed(Mutex::Audio), Call::Free(SCENE)]);
        return (None, calls);
    }
    calls.push(Call::InitMutex(SCENE, Mutex::Video));
    if model.video_fails {
        calls.extend([Call::LogInitFailed(Mutex::Video), Call::Free(SCENE)]);
        return (None, calls);
    }
    calls.extend([
        Call::AbsoluteCoordinates,
        Call::SetAbsoluteCoordinates(SCENE, model.absolute),
    ]);
    (Some(SCENE), calls)
}

#[test]
fn every_combination_follows_the_original() {
    for bits in 0..16u8 {
        let mut model = Model {
            group: bits & 1 != 0,
            audio_fails: bits & 2 != 0,
            video_fails: bits & 4 != 0,
            absolute: bits & 8 != 0,
            calls: Vec::new(),
        };
        let (answer, calls) = expected(&model);
        assert_eq!(run(&mut model), answer, "bits {bits:#06b}");
        assert_eq!(model.calls, calls, "bits {bits:#06b}");
    }
}
