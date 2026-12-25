//! Tier 1 mirrors of the unchanged C lifecycle tests for the canvas
//! construction, destruction and save/load unit (#6116):
//! `test_canvas_public_constructors`, `test_canvas_save_load`,
//! `test_get_main_canvas`, the deterministic parts of
//! `test_canvas_destroy_scene_refs`, `test_canvas_signals`,
//! `test_canvas_clear_mix` and the internal half of
//! `test_canvas_reset_video_entry`.
//!
//! The fixture owns what the C owns: the canvas allocations and their
//! contexts, the UUID and name tables, the unnamed counter, the view, the mix
//! list, the signal calls, the source list and its mutex, the scene flag and
//! the strong references, and the saved data's keys. Every assertion the C
//! test makes deterministically is mirrored here; the cases that need a
//! graphics device or a live core stay in Tier 2.
use obs_core::canvas_lifecycle::{self, Host};
use obs_core::canvas_rules::{ACTIVATE, EPHEMERAL, MAIN, PROGRAM, REMOVED, SCENE_REF};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Name,
    Uuid,
    Private,
    Flags,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    Alloc,
    SetFlags(u32),
    ContextInit,
    ContextFree,
    Signals,
    Mutex,
    View(bool),
    Control,
    Info(u32),
    Mix,
    InsertUuid,
    InsertName,
    Create,
    LogCreated(bool),
    Destroy,
    ClearMix,
    Head,
    HashClear,
    Next(usize),
    WaitCanvas(usize),
    WaitGlobal(usize),
    Unlisted(usize),
    Lock,
    Unlock,
    IsScene(usize),
    Release(usize),
    RemoveUuid,
    Private(bool),
    RemoveName,
    LogDestroyed,
    WaitForSizeReads,
    DestroyMutex,
    ViewFree,
    Free,
    VideoReset,
    HasMix(bool),
    Data,
    Save(Key, Option<&'static str>),
    SaveFlag(u32),
    SavePrivate(bool),
    Load(Key),
    MainName,
    MainUuid,
}

struct Canvas {
    flags: u32,
    name: Option<&'static str>,
    uuid: Option<&'static str>,
    private: bool,
    mix: Option<usize>,
    sources: Vec<usize>,
    alive: bool,
}

struct Data {
    name: Option<&'static str>,
    uuid: Option<&'static str>,
    private: bool,
    flags: i64,
    keys: Vec<Key>,
}

struct Fixture {
    canvases: Vec<Canvas>,
    data: Vec<Data>,
    uuid_table: Vec<Option<usize>>,
    name_table: Vec<(Option<&'static str>, usize)>,
    mixes: Vec<usize>,
    next_mix: usize,
    next_uuid: u32,
    unnamed: u32,
    next_link: Vec<Option<usize>>,
    waits_on_canvas: Vec<usize>,
    scene: Vec<bool>,
    refs: Vec<i32>,
    /// A source freed by the release of the scene whose item owned it.
    freed: Vec<bool>,
    /// The canvas whose list is locked.
    locked: Option<usize>,
    /// The last reference of this source goes in the "destroy" signal, on
    /// another thread (#7744).
    released_in_signal: Option<usize>,
    /// The source a scene's item keeps alive: the last scene release frees it.
    owns: Vec<Option<usize>>,
    events: Vec<Event>,
    /// This is the graphics or audio thread, `mixes_mutex` is held, and the
    /// destruction queue takes tasks (#7763).
    media_thread: bool,
    mixes_held: bool,
    queue_works: bool,
    queued: Vec<usize>,
    mix_works: bool,
    context_fails: bool,
    signal_fails: bool,
    mutex_fails: bool,
    data_fails: bool,
    main_name: &'static str,
    main_uuid: &'static str,
}

impl Fixture {
    fn new() -> Self {
        Self {
            canvases: Vec::new(),
            data: Vec::new(),
            uuid_table: Vec::new(),
            name_table: Vec::new(),
            mixes: Vec::new(),
            next_mix: 0,
            next_uuid: 0,
            unnamed: 0,
            next_link: Vec::new(),
            waits_on_canvas: Vec::new(),
            scene: Vec::new(),
            refs: Vec::new(),
            freed: Vec::new(),
            locked: None,
            released_in_signal: None,
            owns: Vec::new(),
            events: Vec::new(),
            media_thread: false,
            mixes_held: false,
            queue_works: true,
            queued: Vec::new(),
            mix_works: true,
            context_fails: false,
            signal_fails: false,
            mutex_fails: false,
            data_fails: false,
            main_name: "Main",
            main_uuid: "6c69626f-6273-4c00-9d88-c5136d61696e",
        }
    }

    fn generate_uuid(&mut self) -> &'static str {
        self.next_uuid += 1;
        let text = format!("00000000-0000-4000-8000-{:012x}", self.next_uuid);
        Box::leak(text.into_boxed_str())
    }

    fn generate_name(&mut self) -> &'static str {
        let text = format!("__unnamed{:04}", self.unnamed);
        self.unnamed += 1;
        Box::leak(text.into_boxed_str())
    }

    fn add_source(&mut self, canvas: usize, is_scene: bool) {
        let source = self.scene.len();
        self.scene.push(is_scene);
        self.refs.push(1);
        self.freed.push(false);
        self.owns.push(None);
        self.next_link.push(None);
        self.waits_on_canvas.push(canvas);
        let previous = self.canvases[canvas].sources.last().copied();
        if let Some(previous) = previous {
            self.next_link[previous] = Some(source);
        }
        self.canvases[canvas].sources.push(source);
    }

    fn canvas(&self, index: usize) -> &Canvas {
        &self.canvases[index]
    }

    fn in_uuid_table(&self, index: usize) -> bool {
        self.uuid_table.contains(&Some(index))
    }

    fn in_name_table(&self, index: usize) -> bool {
        let name = self.canvases[index].name;
        self.name_table
            .iter()
            .any(|(entry, canvas)| *entry == name && *canvas == index)
    }

    fn data_keys(&self, index: usize) -> &[Key] {
        &self.data[index].keys
    }

    /// Panic like ASan would on a read of a freed source (#6439).
    fn live(&self, source: usize) {
        assert!(
            !self.freed[source],
            "source {source} read after it was freed"
        );
    }

    fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }
}

impl Host for Fixture {
    type Canvas = usize;
    type Info = u32;
    type Data = usize;
    type Str = Option<&'static str>;
    type Source = usize;

    fn allocate(&mut self) -> usize {
        self.events.push(Event::Alloc);
        let index = self.canvases.len();
        self.canvases.push(Canvas {
            flags: 0,
            name: None,
            uuid: None,
            private: false,
            mix: None,
            sources: Vec::new(),
            alive: true,
        });
        self.uuid_table.push(None);
        index
    }
    fn free(&mut self, canvas: usize) {
        self.events.push(Event::Free);
        self.canvases[canvas].alive = false;
    }
    fn set_flags(&mut self, canvas: usize, flags: u32) {
        self.events.push(Event::SetFlags(flags));
        self.canvases[canvas].flags = flags;
    }
    fn flags(&mut self, canvas: usize) -> u32 {
        self.canvases[canvas].flags
    }
    fn context_init(
        &mut self,
        canvas: usize,
        name: Self::Str,
        uuid: Self::Str,
        private: bool,
    ) -> bool {
        self.events.push(Event::ContextInit);
        if self.context_fails {
            // obs_context_data_init() already freed the context.
            return false;
        }
        let name = match (private, name) {
            (true, None) => None,
            (_, Some(name)) if !name.is_empty() => Some(name),
            _ => Some(self.generate_name()),
        };
        let uuid = match uuid {
            Some(uuid) if uuid.len() == 36 => Some(uuid),
            _ => Some(self.generate_uuid()),
        };
        let state = &mut self.canvases[canvas];
        state.name = name;
        state.uuid = uuid;
        state.private = private;
        true
    }
    fn context_free(&mut self, _canvas: usize) {
        self.events.push(Event::ContextFree);
    }
    fn add_signals(&mut self, _canvas: usize) -> bool {
        self.events.push(Event::Signals);
        !self.signal_fails
    }
    fn init_mutex(&mut self, _canvas: usize) -> bool {
        self.events.push(Event::Mutex);
        !self.mutex_fails
    }
    fn view_init(&mut self, _canvas: usize, main_view: bool) {
        self.events.push(Event::View(main_view));
    }
    fn init_control(&mut self, _canvas: usize) {
        self.events.push(Event::Control);
    }
    fn store_info(&mut self, _canvas: usize, info: u32) {
        self.events.push(Event::Info(info));
    }
    fn create_mix(&mut self, canvas: usize) {
        self.events.push(Event::Mix);
        if self.mix_works {
            let mix = self.next_mix;
            self.next_mix += 1;
            self.canvases[canvas].mix = Some(mix);
            self.mixes.push(mix);
        }
    }
    fn insert_uuid(&mut self, canvas: usize) {
        self.events.push(Event::InsertUuid);
        self.uuid_table[canvas] = Some(canvas);
    }
    fn insert_name(&mut self, canvas: usize) {
        self.events.push(Event::InsertName);
        let mut name = self.canvases[canvas].name;
        let mut suffix = 2;
        while self.name_table.iter().any(|(entry, _)| *entry == name) {
            let text = format!("{} {suffix}", name.unwrap_or(""));
            suffix += 1;
            name = Some(Box::leak(text.into_boxed_str()));
        }
        self.canvases[canvas].name = name;
        self.name_table.push((name, canvas));
    }
    fn signal_create(&mut self, _canvas: usize) {
        self.events.push(Event::Create);
    }
    fn log_created(&mut self, _canvas: usize, private: bool) {
        self.events.push(Event::LogCreated(private));
    }
    fn signal_destroy(&mut self, _canvas: usize) {
        self.events.push(Event::Destroy);
    }
    fn lock_sources(&mut self, canvas: usize) {
        self.events.push(Event::Lock);
        assert_eq!(self.locked.replace(canvas), None);
    }
    fn unlock_sources(&mut self, canvas: usize) {
        self.events.push(Event::Unlock);
        assert_eq!(self.locked.take(), Some(canvas));
    }
    /// A source being destroyed on another thread is freed as soon as it sees
    /// that it is out of the list.
    fn source_unlisted(&mut self, source: usize) {
        self.live(source);
        self.events.push(Event::Unlisted(source));
        if self.released_in_signal == Some(source) {
            self.freed[source] = true;
        }
    }
    fn clear_mix(&mut self, canvas: usize) {
        self.events.push(Event::ClearMix);
        if let Some(mix) = self.canvases[canvas].mix.take() {
            self.mixes.retain(|entry| *entry != mix);
        }
    }
    fn source_head(&mut self, canvas: usize) -> Option<usize> {
        self.events.push(Event::Head);
        assert_eq!(self.locked, Some(canvas), "the list is read unlocked");
        self.canvases[canvas].sources.first().copied()
    }
    fn hash_clear_sources(&mut self, canvas: usize) {
        self.events.push(Event::HashClear);
        self.canvases[canvas].sources.clear();
    }
    fn source_next(&mut self, source: usize) -> Option<usize> {
        self.live(source);
        let next = self.next_link[source];
        self.events.push(Event::Next(next.unwrap_or(usize::MAX)));
        next
    }
    fn source_waits_on_canvas(&mut self, source: usize, canvas: usize) -> bool {
        self.live(source);
        let waits = self.waits_on_canvas[source] == canvas;
        self.events.push(Event::WaitCanvas(source));
        waits
    }
    fn source_wait_on_global(&mut self, source: usize) {
        self.live(source);
        self.events.push(Event::WaitGlobal(source));
        self.waits_on_canvas[source] = usize::MAX;
    }
    fn source_is_scene(&mut self, source: usize) -> bool {
        self.live(source);
        self.events.push(Event::IsScene(source));
        self.scene[source]
    }
    fn release_source(&mut self, source: usize) {
        self.live(source);
        assert_eq!(self.locked, None, "a release runs callbacks");
        self.events.push(Event::Release(source));
        self.refs[source] -= 1;
        if self.refs[source] == 0 {
            self.freed[source] = true;
            // The scene's item drops the last reference to the source it
            // owns; the destruction task frees that source too.
            if let Some(owned) = self.owns[source].take() {
                self.refs[owned] -= 1;
                if self.refs[owned] == 0 {
                    self.freed[owned] = true;
                }
            }
        }
    }
    fn remove_uuid(&mut self, canvas: usize) {
        self.events.push(Event::RemoveUuid);
        self.uuid_table[canvas] = None;
    }
    fn is_private(&mut self, canvas: usize) -> bool {
        let private = self.canvases[canvas].private;
        self.events.push(Event::Private(private));
        private
    }
    fn remove_name(&mut self, canvas: usize) {
        self.events.push(Event::RemoveName);
        let name = self.canvases[canvas].name;
        self.name_table
            .retain(|(entry, index)| !(*entry == name && *index == canvas));
    }
    fn log_destroyed(&mut self, _canvas: usize) {
        self.events.push(Event::LogDestroyed);
    }
    fn wait_for_size_reads(&mut self) {
        self.events.push(Event::WaitForSizeReads);
    }
    fn on_media_thread(&mut self) -> bool {
        self.media_thread
    }
    fn mixes_held(&mut self) -> bool {
        self.mixes_held
    }
    fn queue_destroy(&mut self, canvas: usize) -> bool {
        if self.queue_works {
            self.queued.push(canvas);
        }
        self.queue_works
    }
    fn destroy_mutex(&mut self, _canvas: usize) {
        self.events.push(Event::DestroyMutex);
    }
    fn view_free(&mut self, _canvas: usize) {
        self.events.push(Event::ViewFree);
    }
    fn signal_video_reset(&mut self, _canvas: usize) {
        self.events.push(Event::VideoReset);
    }
    fn has_mix(&mut self, canvas: usize) -> bool {
        let has = self.canvases[canvas].mix.is_some();
        self.events.push(Event::HasMix(has));
        has
    }
    fn data_create(&mut self) -> Option<usize> {
        self.events.push(Event::Data);
        if self.data_fails {
            return None;
        }
        let index = self.data.len();
        self.data.push(Data {
            name: None,
            uuid: None,
            private: false,
            flags: 0,
            keys: Vec::new(),
        });
        Some(index)
    }
    fn save_name(&mut self, canvas: usize, data: usize) {
        let name = self.canvases[canvas].name;
        self.data[data].keys.push(Key::Name);
        self.data[data].name = name;
        self.events.push(Event::Save(Key::Name, name));
    }
    fn save_uuid(&mut self, canvas: usize, data: usize) {
        let uuid = self.canvases[canvas].uuid;
        self.data[data].keys.push(Key::Uuid);
        self.data[data].uuid = uuid;
        self.events.push(Event::Save(Key::Uuid, uuid));
    }
    fn save_private(&mut self, canvas: usize, data: usize) {
        let private = self.canvases[canvas].private;
        self.data[data].keys.push(Key::Private);
        self.data[data].private = private;
        self.events.push(Event::SavePrivate(private));
    }
    fn save_flags(&mut self, canvas: usize, data: usize) {
        let flags = self.canvases[canvas].flags;
        self.data[data].keys.push(Key::Flags);
        self.data[data].flags = i64::from(flags);
        self.events.push(Event::SaveFlag(flags));
    }
    fn load_name(&mut self, data: usize) -> Self::Str {
        self.events.push(Event::Load(Key::Name));
        self.data[data].name
    }
    fn load_uuid(&mut self, data: usize) -> Self::Str {
        self.events.push(Event::Load(Key::Uuid));
        self.data[data].uuid
    }
    fn load_private(&mut self, data: usize) -> bool {
        self.events.push(Event::Load(Key::Private));
        self.data[data].private
    }
    fn load_flags(&mut self, data: usize) -> i64 {
        self.events.push(Event::Load(Key::Flags));
        self.data[data].flags
    }
    fn main_name(&mut self) -> Self::Str {
        self.events.push(Event::MainName);
        Some(self.main_name)
    }
    fn main_uuid(&mut self) -> Self::Str {
        self.events.push(Event::MainUuid);
        Some(self.main_uuid)
    }
    fn null_str(&mut self) -> Self::Str {
        None
    }
}

fn created(fixture: &Fixture, canvas: usize) -> &Canvas {
    fixture.canvas(canvas)
}

#[test]
fn public_create_forwards() {
    let mut f = Fixture::new();
    let canvas = canvas_lifecycle::create(
        &mut f,
        Some("ctor public"),
        None,
        PROGRAM | MAIN | (1 << 31) | (1 << 5),
    );
    let canvas = canvas.unwrap();
    let state = created(&f, canvas);
    assert_eq!(state.name, Some("ctor public"));
    assert!(!state.private);
    assert_eq!(
        state.flags, PROGRAM,
        "MAIN, REMOVED and unknown bits masked"
    );
    assert!(state.mix.is_none(), "no video info, no mix");
    assert_eq!(state.uuid.map(str::len), Some(36), "a fresh uuid");
    assert!(f.in_name_table(canvas));
    assert!(f.in_uuid_table(canvas));
    let events = f.take_events();
    assert_eq!(
        events
            .iter()
            .filter(|event| **event == Event::Create)
            .count(),
        1,
        "one global canvas_create"
    );
    // The caller owns the only reference: no acquire, no release happened.
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Release(_)))
    );
}

#[test]
fn private_create_forwards() {
    let mut f = Fixture::new();
    let canvas =
        canvas_lifecycle::create_private(&mut f, Some("ctor private"), None, 0xffff_ffff).unwrap();
    let state = created(&f, canvas);
    assert_eq!(state.name, Some("ctor private"));
    assert!(state.private);
    assert_eq!(state.flags, PROGRAM | EPHEMERAL);
    assert_eq!(state.uuid.map(str::len), Some(36));
    assert!(!f.in_name_table(canvas), "uuid table only");
    assert!(f.in_uuid_table(canvas));
    assert!(
        !f.take_events().contains(&Event::Create),
        "no global signal"
    );
}

#[test]
fn uuids_are_generated_per_call() {
    let mut f = Fixture::new();
    let a = canvas_lifecycle::create(&mut f, Some("ctor uuid"), None, 0).unwrap();
    let b = canvas_lifecycle::create_private(&mut f, Some("ctor uuid"), None, 0).unwrap();
    assert_eq!(f.canvas(a).uuid.map(str::len), Some(36));
    assert_eq!(f.canvas(b).uuid.map(str::len), Some(36));
    assert_ne!(f.canvas(a).uuid, f.canvas(b).uuid);
}

#[test]
fn blank_names() {
    let mut f = Fixture::new();
    // Public NULL and "" get a generated name; private "" does too, but a
    // private NULL name stays NULL.
    let pub_null = canvas_lifecycle::create(&mut f, None, None, 0).unwrap();
    let pub_empty = canvas_lifecycle::create(&mut f, Some(""), None, 0).unwrap();
    let priv_null = canvas_lifecycle::create_private(&mut f, None, None, 0).unwrap();
    let priv_empty = canvas_lifecycle::create_private(&mut f, Some(""), None, 0).unwrap();
    let public_null = f.canvas(pub_null).name.unwrap();
    let public_empty = f.canvas(pub_empty).name.unwrap();
    assert!(public_null.starts_with("__unnamed"));
    assert!(public_empty.starts_with("__unnamed"));
    assert_ne!(public_null, public_empty);
    assert_eq!(f.canvas(priv_null).name, None);
    assert!(f.canvas(priv_empty).name.unwrap().starts_with("__unnamed"));
    assert!(f.in_name_table(pub_null));
    assert!(f.in_name_table(pub_empty));
}

#[test]
fn video_info_is_forwarded() {
    let mut f = Fixture::new();
    f.mix_works = false; // An output width of 0 is refused before any graphics work.
    let public = canvas_lifecycle::create(
        &mut f,
        Some("ctor ovi public"),
        Some(32 | (48 << 8)),
        PROGRAM,
    )
    .unwrap();
    let private = canvas_lifecycle::create_private(
        &mut f,
        Some("ctor ovi private"),
        Some(32 | (48 << 8)),
        PROGRAM,
    )
    .unwrap();
    assert!(f.canvas(public).mix.is_none());
    assert!(f.canvas(private).mix.is_none());
    let events = f.take_events();
    assert!(events.contains(&Event::Info(32 | (48 << 8))));
    let mixes = events.iter().filter(|event| **event == Event::Mix).count();
    assert_eq!(mixes, 2, "each forwards its info into a mix attempt");
}

#[test]
fn save_key_order() {
    let mut f = Fixture::new();
    let canvas =
        canvas_lifecycle::create(&mut f, Some("save load order"), None, ACTIVATE | SCENE_REF)
            .unwrap();
    let data = canvas_lifecycle::save(&mut f, canvas).unwrap();
    assert_eq!(
        f.data_keys(data),
        &[Key::Name, Key::Uuid, Key::Private, Key::Flags]
    );
    assert_eq!(f.data[data].name, Some("save load order"));
    assert_eq!(f.data[data].uuid, f.canvas(canvas).uuid);
    assert!(!f.data[data].private);
    assert_eq!(f.data[data].flags, i64::from(ACTIVATE | SCENE_REF));

    // characterized, not endorsed: the main canvas saves, MAIN bit included
    let main_canvas = canvas_lifecycle::create_main(&mut f).unwrap();
    let data = canvas_lifecycle::save(&mut f, main_canvas).unwrap();
    assert_eq!(
        f.data_keys(data),
        &[Key::Name, Key::Uuid, Key::Private, Key::Flags]
    );
    assert_eq!(
        f.data[data].uuid,
        Some("6c69626f-6273-4c00-9d88-c5136d61696e")
    );
    assert_eq!(f.data[data].flags, i64::from(MAIN | PROGRAM));
}

#[test]
fn save_refusals() {
    let mut f = Fixture::new();
    let ephemeral = canvas_lifecycle::create(
        &mut f,
        Some("save load ephemeral"),
        None,
        EPHEMERAL | ACTIVATE,
    )
    .unwrap();
    let removed =
        canvas_lifecycle::create_private(&mut f, Some("save load removed"), None, SCENE_REF)
            .unwrap();
    f.canvases[removed].flags |= REMOVED;
    f.take_events();
    assert!(canvas_lifecycle::save(&mut f, ephemeral).is_none());
    assert!(canvas_lifecycle::save(&mut f, removed).is_none());
    assert!(!f.take_events().contains(&Event::Data), "no data created");
}

#[test]
fn uuid_passthrough() {
    let mut f = Fixture::new();
    let uuid = "5127c0de-0b5d-4c41-9a00-5a7e10adca01";
    let data = f.data_create().unwrap();
    f.data[data].name = Some("save load uuid");
    f.data[data].uuid = Some(uuid);
    f.data[data].private = true;
    f.data[data].flags = i64::from(SCENE_REF);
    let canvas = canvas_lifecycle::load(&mut f, data).unwrap();
    assert_eq!(f.canvas(canvas).uuid, Some(uuid));
    assert_eq!(f.canvas(canvas).name, Some("save load uuid"));
    assert!(f.canvas(canvas).private);
    assert!(f.canvas(canvas).mix.is_none());
    assert_eq!(f.canvas(canvas).flags, SCENE_REF);

    // The roundtrip writes the same uuid back.
    let saved = canvas_lifecycle::save(&mut f, canvas).unwrap();
    assert_eq!(f.data[saved].uuid, Some(uuid));
    assert!(f.data[saved].private);
}

#[test]
fn missing_keys() {
    let mut f = Fixture::new();
    let data = f.data_create().unwrap();
    let canvas = canvas_lifecycle::load(&mut f, data).unwrap();
    let state = f.canvas(canvas);
    assert!(
        state.name.unwrap().starts_with("__unnamed"),
        "the empty name gets a generated one"
    );
    assert_eq!(state.uuid.map(str::len), Some(36), "and a fresh uuid");
    assert!(!state.private);
    assert!(state.mix.is_none());
    assert_eq!(state.flags, 0);
}

#[test]
fn saved_flags_truncate() {
    let mut f = Fixture::new();
    // characterized, not endorsed: the int64 is cut to uint32 before the
    // public mask, so high bits vanish and a negative value keeps its low
    // word.
    let saved = [
        (1_i64 << 32) | i64::from(EPHEMERAL),
        i64::MIN | i64::from(MAIN | ACTIVATE),
        -(1_i64 << 31),
        i64::from(SCENE_REF) | (1_i64 << 31),
    ];
    let kept = [EPHEMERAL, ACTIVATE, 0, SCENE_REF];
    for (saved, kept) in saved.into_iter().zip(kept) {
        let data = f.data_create().unwrap();
        f.data[data].name = Some("save load flags");
        f.data[data].private = true;
        f.data[data].flags = saved;
        let canvas = canvas_lifecycle::load(&mut f, data).unwrap();
        assert_eq!(f.canvas(canvas).flags, kept, "{saved}");
        assert_eq!(f.canvas(canvas).flags & REMOVED, 0);
    }
}

#[test]
fn main_canvas_static_identity() {
    let mut f = Fixture::new();
    let canvas = canvas_lifecycle::create_main(&mut f).unwrap();
    let state = f.canvas(canvas);
    assert_eq!(state.name, Some("Main"));
    assert_eq!(state.uuid, Some("6c69626f-6273-4c00-9d88-c5136d61696e"));
    assert_eq!(state.flags, MAIN | PROGRAM);
    assert!(!state.private);
    assert!(state.mix.is_none(), "no video info");
    assert!(f.in_name_table(canvas));
    assert!(f.in_uuid_table(canvas));
    assert_eq!(
        f.take_events()
            .iter()
            .filter(|event| **event == Event::Create)
            .count(),
        1
    );
}

/// The last reference went in a render, which holds the mix list (#7763):
/// nothing of the canvas is touched until the destruction queue runs.
#[test]
fn destroy_in_a_render_is_queued() {
    let mut f = Fixture::new();
    let canvas = canvas_lifecycle::create(&mut f, Some("rendered"), Some(1), PROGRAM).unwrap();
    f.take_events();
    f.media_thread = true;
    f.mixes_held = true;
    canvas_lifecycle::destroy(&mut f, canvas);
    assert_eq!(f.take_events(), [Event::HasMix(true)]);
    assert_eq!(f.queued, [canvas]);
    assert!(f.canvas(canvas).alive);

    // The queue's own thread.
    f.media_thread = false;
    canvas_lifecycle::destroy(&mut f, canvas);
    assert_eq!(f.queued, [canvas], "queued once");
    assert!(!f.canvas(canvas).alive);
}

/// Every other destroy still happens at once, on the calling thread.
#[test]
fn destroy_outside_a_render_is_not_queued() {
    for (media_thread, mixes_held, info, queue_works) in [
        (false, true, Some(1), true),
        (true, false, Some(1), true),
        (true, true, None, true),
        (true, true, Some(1), false),
    ] {
        let mut f = Fixture::new();
        let canvas = canvas_lifecycle::create(&mut f, Some("direct"), info, PROGRAM).unwrap();
        f.media_thread = media_thread;
        f.mixes_held = mixes_held;
        f.queue_works = queue_works;
        canvas_lifecycle::destroy(&mut f, canvas);
        assert!(f.queued.is_empty());
        assert!(!f.canvas(canvas).alive);
    }
}

#[test]
fn destroy_clears_mix_and_tables() {
    let mut f = Fixture::new();
    let canvas =
        canvas_lifecycle::create(&mut f, Some("destroy public"), Some(1), PROGRAM).unwrap();
    canvas_lifecycle::destroy(&mut f, canvas);
    assert!(f.mixes.is_empty(), "the mix was cleared");
    assert!(!f.in_name_table(canvas));
    assert!(!f.in_uuid_table(canvas));
    assert!(!f.canvas(canvas).alive, "the allocation was freed");
    let events = f.take_events();
    assert_eq!(
        events
            .iter()
            .filter(|event| **event == Event::Destroy)
            .count(),
        1
    );
    assert!(
        events
            .windows(2)
            .any(|pair| pair == [Event::Destroy, Event::ClearMix])
    );
    let tail = &events[events.len() - 6..];
    assert_eq!(
        tail,
        [
            Event::LogDestroyed,
            Event::WaitForSizeReads,
            Event::DestroyMutex,
            Event::ContextFree,
            Event::ViewFree,
            Event::Free
        ],
        "log, mutex, context, view and allocation, in the C's order"
    );
}

#[test]
fn destroy_releases_scene_refs_only_for_scene_ref() {
    let mut f = Fixture::new();
    let with_refs =
        canvas_lifecycle::create(&mut f, Some("destroy refs"), None, SCENE_REF).unwrap();
    f.add_source(with_refs, true);
    f.add_source(with_refs, false);
    canvas_lifecycle::destroy(&mut f, with_refs);
    assert_eq!(f.refs[0], 0, "a scene on a SCENE_REF canvas is released");
    assert_eq!(f.refs[1], 1, "a plain source is not");

    let without_refs = canvas_lifecycle::create(&mut f, Some("destroy no refs"), None, 0).unwrap();
    f.add_source(without_refs, true);
    canvas_lifecycle::destroy(&mut f, without_refs);
    assert_eq!(f.refs[2], 1, "no release without SCENE_REF");
}

#[test]
fn destroy_empties_the_list_first_and_hands_the_mutex_over() {
    let mut f = Fixture::new();
    let canvas =
        canvas_lifecycle::create(&mut f, Some("destroy handoff"), None, SCENE_REF).unwrap();
    f.add_source(canvas, true);
    f.add_source(canvas, true);
    f.add_source(canvas, true);
    canvas_lifecycle::destroy(&mut f, canvas);
    let events = f.take_events();
    let head = events
        .iter()
        .position(|event| *event == Event::Head)
        .unwrap();
    let clear = events
        .iter()
        .position(|event| *event == Event::HashClear)
        .unwrap();
    assert!(head < clear, "the list head is read before it is emptied");
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, Event::WaitGlobal(_)))
            .count(),
        3,
        "each source waiting on the canvas is handed to the core mutex"
    );
    // Every next link is read before the first release (#6439), and both
    // the walk and the releases are in list order.
    let walk: Vec<&Event> = events
        .iter()
        .skip(clear)
        .filter(|event| matches!(event, Event::Next(_) | Event::Release(_)))
        .collect();
    assert_eq!(
        walk,
        [
            &Event::Next(1),
            &Event::Next(2),
            &Event::Next(usize::MAX),
            &Event::Release(0),
            &Event::Release(1),
            &Event::Release(2)
        ]
    );
    assert!(f.canvases[canvas].sources.is_empty());
}

/// #6439: releasing a scene can free a listed group its item owned (on the
/// destruction task thread), so the walk must not read any entry after a
/// release. The nightly asan pass caught the single-pass walk reading the
/// freed group's next link at shutdown.
#[test]
fn destroy_never_reads_a_source_a_scene_release_freed() {
    let mut f = Fixture::new();
    let canvas =
        canvas_lifecycle::create(&mut f, Some("destroy owned group"), None, SCENE_REF).unwrap();
    f.add_source(canvas, true); // 0: scene
    f.add_source(canvas, false); // 1: group, owned by scene 0's item
    f.add_source(canvas, true); // 2: scene
    f.owns[0] = Some(1);
    canvas_lifecycle::destroy(&mut f, canvas);
    assert!(f.freed[0] && f.freed[1] && f.freed[2]);
    assert_eq!(
        f.waits_on_canvas,
        [usize::MAX; 3],
        "every listed source, the group included, was handed to the core mutex"
    );
    assert!(!f.canvas(canvas).alive);
}

/// #7744: a source whose last reference goes while the canvas is destroyed is
/// freed as soon as the walk has marked it, so the walk must be done with it.
#[test]
fn destroy_reads_nothing_of_a_source_it_marked_unlisted() {
    let mut f = Fixture::new();
    let canvas = canvas_lifecycle::create(&mut f, Some("destroy race"), None, SCENE_REF).unwrap();
    f.add_source(canvas, false);
    f.add_source(canvas, false);
    f.add_source(canvas, true);
    f.released_in_signal = Some(0);
    canvas_lifecycle::destroy(&mut f, canvas);
    let events = f.take_events();
    let at = |event: Event| events.iter().position(|e| *e == event).unwrap();
    for source in 0..3 {
        assert!(at(Event::Lock) < at(Event::Unlisted(source)));
        assert!(at(Event::Unlisted(source)) < at(Event::Unlock));
        assert!(at(Event::WaitGlobal(source)) < at(Event::Unlisted(source)));
    }
    assert!(at(Event::Unlock) < at(Event::Release(2)));
}

#[test]
fn private_destroy_skips_the_name_table() {
    let mut f = Fixture::new();
    let canvas =
        canvas_lifecycle::create_private(&mut f, Some("destroy private"), None, 0).unwrap();
    canvas_lifecycle::destroy(&mut f, canvas);
    let events = f.take_events();
    assert!(events.contains(&Event::RemoveUuid));
    assert!(
        !events.contains(&Event::RemoveName),
        "a private canvas is not named"
    );
}

#[test]
fn create_signal_is_public_only() {
    let mut f = Fixture::new();
    canvas_lifecycle::create(&mut f, Some("signal public"), None, 0).unwrap();
    assert_eq!(
        f.take_events()
            .iter()
            .filter(|event| **event == Event::Create)
            .count(),
        1
    );
    canvas_lifecycle::create_private(&mut f, Some("signal private"), None, 0).unwrap();
    assert!(!f.take_events().contains(&Event::Create));
}

#[test]
fn reset_clears_then_recreates_and_signals() {
    let mut f = Fixture::new();
    let canvas = canvas_lifecycle::create(&mut f, Some("reset"), Some(1), PROGRAM).unwrap();
    assert_eq!(f.canvases[canvas].mix, Some(0));
    f.take_events();
    assert!(canvas_lifecycle::reset_video_internal(&mut f, canvas, 7));
    let events = f.take_events();
    assert_eq!(
        events,
        [
            Event::ClearMix,
            Event::Info(7),
            Event::Mix,
            Event::VideoReset,
            Event::HasMix(true)
        ],
        "clear, store, create and list, signal, report"
    );
    assert_eq!(f.canvases[canvas].mix, Some(1));

    f.mix_works = false;
    f.take_events();
    assert!(!canvas_lifecycle::reset_video_internal(&mut f, canvas, 9));
    assert_eq!(f.canvases[canvas].mix, None);
    let events = f.take_events();
    assert_eq!(
        events,
        [
            Event::ClearMix,
            Event::Info(9),
            Event::Mix,
            Event::VideoReset,
            Event::HasMix(false)
        ],
        "a refused mix still clears the old one and signals"
    );
}

#[test]
fn create_failure_paths_free_what_c_freed() {
    let mut f = Fixture::new();
    f.context_fails = true;
    assert!(canvas_lifecycle::create(&mut f, Some("fail context"), None, 0).is_none());
    assert_eq!(
        f.take_events(),
        [
            Event::Alloc,
            Event::SetFlags(0),
            Event::ContextInit,
            Event::Free
        ]
    );

    f.context_fails = false;
    f.signal_fails = true;
    assert!(canvas_lifecycle::create(&mut f, Some("fail signals"), None, 0).is_none());
    assert_eq!(
        f.take_events(),
        [
            Event::Alloc,
            Event::SetFlags(0),
            Event::ContextInit,
            Event::Signals,
            Event::ContextFree,
            Event::Free
        ]
    );

    f.signal_fails = false;
    f.mutex_fails = true;
    assert!(canvas_lifecycle::create(&mut f, Some("fail mutex"), None, 0).is_none());
    assert_eq!(
        f.take_events(),
        [
            Event::Alloc,
            Event::SetFlags(0),
            Event::ContextInit,
            Event::Signals,
            Event::Mutex,
            Event::ContextFree,
            Event::Free
        ]
    );
}

#[test]
fn save_without_data_is_refused() {
    let mut f = Fixture::new();
    let canvas = canvas_lifecycle::create(&mut f, Some("save fail"), None, 0).unwrap();
    f.data_fails = true;
    f.take_events();
    assert!(canvas_lifecycle::save(&mut f, canvas).is_none());
    assert_eq!(f.take_events(), [Event::Data]);
}

#[test]
fn load_reads_the_four_keys_in_order() {
    let mut f = Fixture::new();
    let data = f.data_create().unwrap();
    f.data[data].name = Some("load order");
    f.take_events();
    let canvas = canvas_lifecycle::load(&mut f, data).unwrap();
    let events = f.take_events();
    assert_eq!(
        &events[..4],
        [
            Event::Load(Key::Name),
            Event::Load(Key::Uuid),
            Event::Load(Key::Private),
            Event::Load(Key::Flags)
        ]
    );
    assert_eq!(f.canvas(canvas).name, Some("load order"));
}
