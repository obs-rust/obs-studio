//! Tier 1 (#6285): `obs_encoder_initialize()` on a model encoder. Mirrors
//! the cases of `test_encoder_initialize.c` (no media, active and already
//! initialized short cuts, a create that returns NULL, reroute allowed only
//! inside the create, audio buffers for an audio encoder only, the
//! texture-only refusal), plus no create at all, a create that reroutes to
//! another type, the format read once before the refusal's shutdown, and the
//! full order of every call under the init mutex.
use core::ffi::c_char;
use obs_encoder::initialize::{AUDIO, Encoder, VIDEO, initialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    LockInit,
    LogNoMedia,
    Shutdown,
    GpuRescale,
    Reroute(bool),
    RestoreInfo,
    Create { reroute: bool, info_restored: bool },
    FormatName,
    LogTextureOnly(usize),
    TextureOnlyError(usize),
    InitAudio,
    SetInitialized,
    UnlockInit,
}

#[derive(Clone, Copy, Debug)]
struct Info {
    kind: i32,
    encode: bool,
}

#[derive(Debug)]
struct Model {
    calls: Vec<Call>,
    locked: bool,
    media: bool,
    active: bool,
    initialized: bool,
    create: bool,
    /// What the create returns: data, and the info it reroutes to.
    create_data: bool,
    reroute_to: Option<Info>,
    data: bool,
    info: Info,
    orig_info: Info,
    gpu: bool,
    reroute: bool,
    /// The format the media has now; the refusal's shutdown changes it.
    format: usize,
    /// Reads of `initialized` after `active` was true (the C never makes one).
    late_reads: usize,
}

const FORMATS: [&[u8]; 3] = [b"I420\0", b"NV12\0", b"unknown\0"];

fn format_index(format: *const c_char) -> usize {
    FORMATS
        .iter()
        .position(|f| f.as_ptr().cast::<c_char>() == format)
        .expect("a format name")
}

impl Model {
    fn new(kind: i32) -> Self {
        let info = Info { kind, encode: true };
        Self {
            calls: Vec::new(),
            locked: false,
            media: true,
            active: false,
            initialized: false,
            create: true,
            create_data: true,
            reroute_to: None,
            data: false,
            info: Info {
                kind: 7,
                encode: false,
            },
            orig_info: info,
            gpu: false,
            reroute: false,
            format: 0,
            late_reads: 0,
        }
    }

    fn held(&self) {
        assert!(self.locked, "outside the init mutex: {:?}", self.calls);
    }
}

impl Encoder for Model {
    fn lock_init(&mut self) {
        assert!(!self.locked);
        self.locked = true;
        self.calls.push(Call::LockInit);
    }
    fn has_media(&mut self) -> bool {
        self.held();
        self.media
    }
    fn log_no_media(&mut self) {
        self.held();
        self.calls.push(Call::LogNoMedia);
    }
    fn active(&mut self) -> bool {
        self.held();
        self.active
    }
    fn initialized(&mut self) -> bool {
        self.held();
        if self.active {
            self.late_reads += 1;
        }
        self.initialized
    }
    fn shutdown(&mut self) {
        self.held();
        // A GPU-rescaled encoder with plugin data gets its original video
        // back.
        if self.data {
            self.format = 1;
        }
        self.data = false;
        self.calls.push(Call::Shutdown);
    }
    fn gpu_rescale(&mut self) {
        self.held();
        self.calls.push(Call::GpuRescale);
    }
    fn has_create(&mut self) -> bool {
        self.held();
        self.create
    }
    fn set_reroute(&mut self, allowed: bool) {
        self.held();
        self.reroute = allowed;
        self.calls.push(Call::Reroute(allowed));
    }
    fn restore_info(&mut self) {
        self.held();
        self.info = self.orig_info;
        self.calls.push(Call::RestoreInfo);
    }
    fn plugin_create(&mut self) {
        self.held();
        let info_restored =
            self.info.kind == self.orig_info.kind && self.info.encode == self.orig_info.encode;
        self.calls.push(Call::Create {
            reroute: self.reroute,
            info_restored,
        });
        if let Some(info) = self.reroute_to {
            self.info = info;
        }
        self.data = self.create_data;
    }
    fn has_data(&mut self) -> bool {
        self.held();
        self.data
    }
    fn info_type(&mut self) -> i32 {
        self.held();
        self.info.kind
    }
    fn has_encode(&mut self) -> bool {
        self.held();
        self.info.encode
    }
    fn gpu_encode_available(&mut self) -> bool {
        self.held();
        self.gpu
    }
    fn format_name(&mut self) -> *const c_char {
        self.held();
        self.calls.push(Call::FormatName);
        FORMATS[self.format].as_ptr().cast()
    }
    fn log_texture_only(&mut self, format: *const c_char) {
        self.held();
        self.calls.push(Call::LogTextureOnly(format_index(format)));
    }
    fn texture_only_error(&mut self, format: *const c_char) {
        self.held();
        self.calls
            .push(Call::TextureOnlyError(format_index(format)));
    }
    fn orig_type(&mut self) -> i32 {
        self.held();
        self.orig_info.kind
    }
    fn init_audio(&mut self) {
        self.held();
        assert!(self.data, "audio buffers before the plugin's data");
        self.calls.push(Call::InitAudio);
    }
    fn set_initialized(&mut self) {
        self.held();
        self.initialized = true;
        self.calls.push(Call::SetInitialized);
    }
    fn unlock_init(&mut self) {
        self.held();
        self.locked = false;
        self.calls.push(Call::UnlockInit);
    }
}

use Call::*;

const CREATE: [Call; 6] = [
    Shutdown,
    GpuRescale,
    Reroute(true),
    RestoreInfo,
    Create {
        reroute: true,
        info_restored: true,
    },
    Reroute(false),
];

fn created(tail: &[Call]) -> Vec<Call> {
    let mut calls = vec![LockInit];
    calls.extend(CREATE);
    calls.extend_from_slice(tail);
    calls.push(UnlockInit);
    calls
}

#[test]
fn no_media_logs_and_fails() {
    let mut e = Model::new(VIDEO);
    e.media = false;
    e.active = true;
    e.initialized = true;
    assert!(!initialize(&mut e));
    assert_eq!(e.calls, [LockInit, LogNoMedia, UnlockInit]);
}

#[test]
fn active_succeeds_without_create() {
    let mut e = Model::new(AUDIO);
    e.active = true;
    assert!(initialize(&mut e));
    assert_eq!(e.calls, [LockInit, UnlockInit]);
    assert_eq!(e.late_reads, 0, "initialized read after active");
    assert!(!e.initialized);
}

#[test]
fn already_initialized_succeeds_without_create() {
    let mut e = Model::new(VIDEO);
    e.initialized = true;
    assert!(initialize(&mut e));
    assert_eq!(e.calls, [LockInit, UnlockInit]);
}

#[test]
fn null_create_fails_uninitialized() {
    let mut e = Model::new(AUDIO);
    e.create_data = false;
    assert!(!initialize(&mut e));
    assert_eq!(e.calls, created(&[]));
    assert!(!e.initialized);
    assert!(!e.reroute);
}

#[test]
fn no_create_fails_after_setup() {
    let mut e = Model::new(VIDEO);
    e.create = false;
    assert!(!initialize(&mut e));
    assert_eq!(e.calls, [LockInit, Shutdown, GpuRescale, UnlockInit]);
}

#[test]
fn reroute_allowed_only_inside_create() {
    let mut e = Model::new(VIDEO);
    assert!(initialize(&mut e));
    assert_eq!(e.calls, created(&[SetInitialized]));
    assert!(!e.reroute);
}

#[test]
fn audio_encoder_gets_audio_buffers() {
    let mut e = Model::new(AUDIO);
    assert!(initialize(&mut e));
    assert_eq!(e.calls, created(&[InitAudio, SetInitialized]));
    assert!(e.initialized);
}

#[test]
fn video_encoder_gets_no_audio_buffers() {
    let mut e = Model::new(VIDEO);
    assert!(initialize(&mut e));
    assert_eq!(e.calls, created(&[SetInitialized]));
}

#[test]
fn texture_only_with_gpu_textures_initializes() {
    let mut e = Model::new(VIDEO);
    e.orig_info.encode = false;
    e.gpu = true;
    assert!(initialize(&mut e));
    assert_eq!(e.calls, created(&[SetInitialized]));
}

#[test]
fn texture_only_without_gpu_textures_is_refused() {
    let mut e = Model::new(VIDEO);
    e.orig_info.encode = false;
    assert!(!initialize(&mut e));
    // The format is read once, before the shutdown gives the original video
    // back, and both messages name it.
    assert_eq!(
        e.calls,
        created(&[FormatName, LogTextureOnly(0), Shutdown, TextureOnlyError(0)])
    );
    assert!(!e.initialized);
    assert!(!e.data);
}

#[test]
fn texture_check_reads_the_rerouted_info() {
    // A video create that reroutes to a texture-only video type is refused.
    let mut e = Model::new(VIDEO);
    e.reroute_to = Some(Info {
        kind: VIDEO,
        encode: false,
    });
    e.format = 2;
    assert!(!initialize(&mut e));
    assert_eq!(
        e.calls,
        created(&[FormatName, LogTextureOnly(2), Shutdown, TextureOnlyError(2)])
    );

    // An audio type with no encode is never refused.
    let mut e = Model::new(AUDIO);
    e.orig_info.encode = false;
    assert!(initialize(&mut e));
    assert_eq!(e.calls, created(&[InitAudio, SetInitialized]));
}

#[test]
fn audio_buffers_follow_the_original_type() {
    // A video type rerouted to audio info gets no audio buffers ...
    let mut e = Model::new(VIDEO);
    e.reroute_to = Some(Info {
        kind: AUDIO,
        encode: true,
    });
    assert!(initialize(&mut e));
    assert_eq!(e.calls, created(&[SetInitialized]));

    // ... and an out-of-range original type neither.
    let mut e = Model::new(5);
    assert!(initialize(&mut e));
    assert_eq!(e.calls, created(&[SetInitialized]));
}
