//! Tier 1 for `obs_output::profiler_enum` (#6655): the encoder and output
//! walks of the source profiler on a model list. The unchanged
//! `test_source_profiler_outputs` and the other `test_source_profiler*`
//! cmocka tests read them through the real library; here, what they cannot
//! see: the order of the entries and of every read, the NULL owner, the kind
//! bit, the slowest call put back to 0, the empty list and the lock held
//! across every read and callback.
use obs_output::profiler_enum::{
    Info, List, OBS_ENCODER_VIDEO, OBS_OUTPUT_ENCODED, ProfilerList, profiler_enum,
};

/// One listed object.
#[derive(Clone, Debug)]
struct Object {
    serial: u64,
    name: &'static str,
    /// The owner's index in [`MODULES`].
    owner: Option<usize>,
    kind_word: u32,
    ns: u32,
    calls: u32,
    max_ns: u32,
}

/// The owning modules' `mod_name`s.
const MODULES: [&str; 2] = ["obs-x264", "obs-outputs"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Lock,
    Unlock,
    First,
    Next(usize),
    Owner(usize),
    Serial(usize),
    Name(usize),
    ModName(usize),
    KindWord(usize),
    Ns(usize),
    Calls(usize),
    TakeMaxNs(usize),
    Report(u64),
}

#[derive(Debug, Default)]
struct Model {
    objects: Vec<Object>,
    depth: u32,
    calls: Vec<Call>,
    /// Each call made without the lock.
    unlocked: Vec<Call>,
    reports: Vec<Info<&'static str>>,
}

impl Model {
    fn new(objects: Vec<Object>) -> Self {
        Self {
            objects,
            ..Self::default()
        }
    }

    fn record(&mut self, call: Call) {
        if self.depth == 0 {
            self.unlocked.push(call);
        }
        self.calls.push(call);
    }

    fn walk(&mut self, list: List) {
        profiler_enum(self, list);
    }
}

impl ProfilerList for Model {
    type Entry = usize;
    type Owner = usize;
    type Text = &'static str;
    fn lock(&mut self) {
        self.depth += 1;
        self.calls.push(Call::Lock);
    }
    fn unlock(&mut self) {
        self.calls.push(Call::Unlock);
        self.depth = self.depth.checked_sub(1).expect("unlocked once too often");
    }
    fn first(&mut self) -> Option<usize> {
        self.record(Call::First);
        (!self.objects.is_empty()).then_some(0)
    }
    fn next(&mut self, entry: usize) -> Option<usize> {
        self.record(Call::Next(entry));
        (entry + 1 < self.objects.len()).then_some(entry + 1)
    }
    fn owner(&mut self, entry: usize) -> Option<usize> {
        self.record(Call::Owner(entry));
        self.objects[entry].owner
    }
    fn serial(&mut self, entry: usize) -> u64 {
        self.record(Call::Serial(entry));
        self.objects[entry].serial
    }
    fn name(&mut self, entry: usize) -> &'static str {
        self.record(Call::Name(entry));
        self.objects[entry].name
    }
    fn mod_name(&mut self, owner: usize) -> &'static str {
        self.record(Call::ModName(owner));
        MODULES[owner]
    }
    fn kind_word(&mut self, entry: usize) -> u32 {
        self.record(Call::KindWord(entry));
        self.objects[entry].kind_word
    }
    fn ns(&mut self, entry: usize) -> u32 {
        self.record(Call::Ns(entry));
        self.objects[entry].ns
    }
    fn calls(&mut self, entry: usize) -> u32 {
        self.record(Call::Calls(entry));
        self.objects[entry].calls
    }
    fn take_max_ns(&mut self, entry: usize) -> u32 {
        self.record(Call::TakeMaxNs(entry));
        std::mem::take(&mut self.objects[entry].max_ns)
    }
    fn report(&mut self, info: &Info<&'static str>) {
        self.record(Call::Report(info.serial));
        self.reports.push(*info);
    }
}

fn object(serial: u64, name: &'static str, owner: Option<usize>, kind_word: u32) -> Object {
    Object {
        serial,
        name,
        owner,
        kind_word,
        ns: u32::try_from(serial).expect("small serial") * 1000,
        calls: u32::try_from(serial).expect("small serial") * 3,
        max_ns: u32::try_from(serial).expect("small serial") * 100 + 7,
    }
}

/// The reads and the callback for one entry, in the original's order: the
/// owner first, then the info's fields as declared, the callback, the next.
fn entry_calls(i: usize, serial: u64, owner: Option<usize>) -> Vec<Call> {
    let mut calls = vec![Call::Owner(i), Call::Serial(i), Call::Name(i)];
    if let Some(owner) = owner {
        calls.push(Call::ModName(owner));
    }
    calls.extend([
        Call::KindWord(i),
        Call::Ns(i),
        Call::Calls(i),
        Call::TakeMaxNs(i),
        Call::Report(serial),
        Call::Next(i),
    ]);
    calls
}

#[test]
fn the_empty_list_locks_reads_the_head_and_unlocks() {
    for list in [List::Encoders, List::Outputs] {
        let mut model = Model::new(Vec::new());
        model.walk(list);
        assert_eq!(model.calls, [Call::Lock, Call::First, Call::Unlock]);
        assert!(model.reports.is_empty());
        assert!(model.unlocked.is_empty());
        assert_eq!(model.depth, 0);
    }
}

/// `test_source_profiler_outputs`: each object once, in list order, with its
/// serial, name and plugin.
#[test]
fn test_source_profiler_outputs_every_object_in_list_order() {
    for list in [List::Encoders, List::Outputs] {
        let objects = vec![
            object(3, "Stream", Some(1), 0),
            object(1, "Record", Some(0), 0),
            object(2, "Virtual Camera", None, 0),
        ];
        let mut model = Model::new(objects);
        model.walk(list);
        let order: Vec<(u64, &str, Option<&str>)> = model
            .reports
            .iter()
            .map(|info| (info.serial, info.name, info.plugin))
            .collect();
        assert_eq!(
            order,
            [
                (3, "Stream", Some("obs-outputs")),
                (1, "Record", Some("obs-x264")),
                (2, "Virtual Camera", None),
            ]
        );

        let mut expected = vec![Call::Lock, Call::First];
        expected.extend(entry_calls(0, 3, Some(1)));
        expected.extend(entry_calls(1, 1, Some(0)));
        expected.extend(entry_calls(2, 2, None));
        expected.push(Call::Unlock);
        assert_eq!(model.calls, expected);
    }
}

#[test]
fn a_null_owner_gives_a_null_plugin_and_no_module_read() {
    for list in [List::Encoders, List::Outputs] {
        let mut model = Model::new(vec![object(9, "orphan", None, 0)]);
        model.walk(list);
        assert_eq!(model.reports.len(), 1);
        assert_eq!(model.reports[0].plugin, None);
        assert!(
            !model
                .calls
                .iter()
                .any(|call| matches!(call, Call::ModName(_)))
        );
    }
}

#[test]
fn the_kind_bit_is_a_video_encoder() {
    let words = [0, OBS_ENCODER_VIDEO, 2, 3, u32::MAX];
    let objects = words
        .iter()
        .enumerate()
        .map(|(i, &word)| object(u64::try_from(i).expect("small") + 1, "e", Some(0), word))
        .collect();
    let mut model = Model::new(objects);
    model.walk(List::Encoders);
    let kinds: Vec<bool> = model.reports.iter().map(|info| info.kind).collect();
    assert_eq!(kinds, [false, true, false, false, false]);
}

#[test]
fn the_kind_bit_is_an_encoded_output() {
    let words = [
        0,
        OBS_OUTPUT_ENCODED,
        1 | 2 | 8,
        OBS_OUTPUT_ENCODED | 1 | 8,
        u32::MAX,
        !OBS_OUTPUT_ENCODED,
    ];
    let objects = words
        .iter()
        .enumerate()
        .map(|(i, &word)| object(u64::try_from(i).expect("small") + 1, "o", None, word))
        .collect();
    let mut model = Model::new(objects);
    model.walk(List::Outputs);
    let kinds: Vec<bool> = model.reports.iter().map(|info| info.kind).collect();
    assert_eq!(kinds, [false, true, false, true, true, false]);
}

#[test]
fn list_kind_maps_each_word() {
    assert!(List::Encoders.kind(OBS_ENCODER_VIDEO));
    assert!(!List::Encoders.kind(0));
    assert!(!List::Encoders.kind(OBS_OUTPUT_ENCODED));
    assert!(List::Outputs.kind(OBS_OUTPUT_ENCODED));
    assert!(!List::Outputs.kind(OBS_ENCODER_VIDEO));
}

/// Each read reports the slowest call since the read before and puts it
/// back to 0; the totals are only loaded.
#[test]
fn the_slowest_call_is_put_back_to_zero() {
    for list in [List::Encoders, List::Outputs] {
        let mut model = Model::new(vec![object(1, "a", Some(0), 1), object(2, "b", None, 4)]);
        model.walk(list);
        let first: Vec<(u32, u32, u32)> = model
            .reports
            .iter()
            .map(|info| (info.ns, info.calls, info.max_ns))
            .collect();
        assert_eq!(first, [(1000, 3, 107), (2000, 6, 207)]);
        assert!(model.objects.iter().all(|object| object.max_ns == 0));
        assert_eq!(model.objects[0].ns, 1000);
        assert_eq!(model.objects[1].calls, 6);

        model.reports.clear();
        model.walk(list);
        let second: Vec<(u32, u32, u32)> = model
            .reports
            .iter()
            .map(|info| (info.ns, info.calls, info.max_ns))
            .collect();
        assert_eq!(second, [(1000, 3, 0), (2000, 6, 0)]);
    }
}

/// One hold of the mutex from the head to the last next: every read and
/// every callback is under it.
#[test]
fn the_lock_is_held_across_every_read_and_callback() {
    for list in [List::Encoders, List::Outputs] {
        let objects = (1..=5)
            .map(|serial| object(serial, "x", Some(1), 1))
            .collect();
        let mut model = Model::new(objects);
        model.walk(list);
        assert_eq!(model.reports.len(), 5);
        assert!(model.unlocked.is_empty(), "{:?}", model.unlocked);
        assert_eq!(model.calls.first(), Some(&Call::Lock));
        assert_eq!(model.calls.last(), Some(&Call::Unlock));
        let locks = model.calls.iter().filter(|c| **c == Call::Lock).count();
        let unlocks = model.calls.iter().filter(|c| **c == Call::Unlock).count();
        assert_eq!((locks, unlocks), (1, 1));
        assert_eq!(model.depth, 0);
    }
}

#[test]
fn the_extremes_pass_through_unchanged() {
    let mut model = Model::new(vec![Object {
        serial: u64::MAX,
        name: "",
        owner: Some(0),
        kind_word: OBS_ENCODER_VIDEO,
        ns: u32::MAX,
        calls: u32::MAX,
        max_ns: u32::MAX,
    }]);
    model.walk(List::Encoders);
    assert_eq!(
        model.reports,
        [Info {
            serial: u64::MAX,
            name: "",
            plugin: Some("obs-x264"),
            kind: true,
            ns: u32::MAX,
            calls: u32::MAX,
            max_ns: u32::MAX,
        }]
    );
}
