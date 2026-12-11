//! Tier 1 for `obs_output::encoder_create` (#6612): the cases of
//! `test/cmocka/test_encoder_create.c` on a model, plus the init failure,
//! the deprecation warning and the full order of every step.
use obs_output::encoder_create::{
    Create, Kind, OBS_ENCODER_AUDIO, OBS_ENCODER_CAP_DEPRECATED, OBS_ENCODER_VIDEO, admitted,
    create,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Find,
    InfoType,
    Alloc(usize),
    LogNotFound,
    OwnId(i32),
    CopyInfo,
    Init,
    LogFailed,
    Destroy,
    SetOwner,
    Serial,
    InitControl,
    Insert,
    FrameRateDivisor,
    LogCreated,
    InfoCaps,
    LogDeprecated,
}

/// What the encoder ends up with, as `check_created()` reads it.
#[derive(Debug, Default)]
struct Encoder {
    encoder_type: Option<i32>,
    owns_info_id: bool,
    mixer_idx: usize,
    frame_rate_divisor: u32,
    control: bool,
    listed: bool,
}

#[derive(Debug)]
struct Model {
    /// The registered type, if the id is registered.
    registered: Option<i32>,
    caps: u32,
    init_fails: bool,
    encoder: Option<Encoder>,
    calls: Vec<Call>,
}

impl Model {
    fn new(registered: Option<i32>) -> Self {
        Self {
            registered,
            caps: 0,
            init_fails: false,
            encoder: None,
            calls: Vec::new(),
        }
    }

    fn run(mut self, kind: Kind) -> (bool, Option<Encoder>, Vec<Call>) {
        let returned = create(&mut self, kind);
        (returned, self.encoder, self.calls)
    }

    fn encoder(&mut self) -> &mut Encoder {
        self.encoder.as_mut().expect("allocated")
    }
}

impl Create for Model {
    fn find_info(&mut self) -> bool {
        self.calls.push(Call::Find);
        self.registered.is_some()
    }
    fn info_type(&mut self) -> i32 {
        self.calls.push(Call::InfoType);
        self.registered.expect("registered")
    }
    fn alloc(&mut self, mixer_idx: usize) {
        self.calls.push(Call::Alloc(mixer_idx));
        self.encoder = Some(Encoder {
            mixer_idx,
            ..Encoder::default()
        });
    }
    fn log_not_found(&mut self) {
        self.calls.push(Call::LogNotFound);
    }
    fn own_id(&mut self, encoder_type: i32) {
        self.calls.push(Call::OwnId(encoder_type));
        let encoder = self.encoder();
        encoder.encoder_type = Some(encoder_type);
        encoder.owns_info_id = true;
    }
    fn copy_info(&mut self) {
        self.calls.push(Call::CopyInfo);
        let registered = self.registered;
        self.encoder().encoder_type = registered;
    }
    fn init(&mut self) -> bool {
        self.calls.push(Call::Init);
        !self.init_fails
    }
    fn log_create_failed(&mut self) {
        self.calls.push(Call::LogFailed);
    }
    fn destroy(&mut self) {
        self.calls.push(Call::Destroy);
        self.encoder = None;
    }
    fn set_owner(&mut self) {
        self.calls.push(Call::SetOwner);
    }
    fn assign_serial(&mut self) {
        self.calls.push(Call::Serial);
    }
    fn init_control(&mut self) {
        self.calls.push(Call::InitControl);
        self.encoder().control = true;
    }
    fn insert(&mut self) {
        self.calls.push(Call::Insert);
        self.encoder().listed = true;
    }
    fn set_frame_rate_divisor(&mut self) {
        self.calls.push(Call::FrameRateDivisor);
        self.encoder().frame_rate_divisor = 1;
    }
    fn log_created(&mut self) {
        self.calls.push(Call::LogCreated);
    }
    fn info_caps(&mut self) -> u32 {
        self.calls.push(Call::InfoCaps);
        self.caps
    }
    fn log_deprecated(&mut self) {
        self.calls.push(Call::LogDeprecated);
    }
}

/// `test_encoder_create.c` `null_admission`: a NULL id, name or both is
/// refused before anything runs.
#[test]
fn test_encoder_create_null_admission() {
    assert!(!admitted(false, true));
    assert!(!admitted(true, false));
    assert!(!admitted(false, false));
    assert!(admitted(true, true));
}

/// `wrong_type`: a registered type of the other kind is refused right after
/// the lookup, so nothing is allocated or listed.
#[test]
fn test_encoder_create_wrong_type() {
    let (returned, encoder, calls) = Model::new(Some(OBS_ENCODER_AUDIO)).run(Kind::Video);
    assert!(!returned);
    assert!(encoder.is_none());
    assert_eq!(calls, [Call::Find, Call::InfoType]);

    let (returned, encoder, calls) = Model::new(Some(OBS_ENCODER_VIDEO)).run(Kind::Audio(3));
    assert!(!returned);
    assert!(encoder.is_none());
    assert_eq!(calls, [Call::Find, Call::InfoType]);
}

/// `check_created()` on what the model built.
fn check_created(kind: Kind, unknown: bool) {
    let audio = matches!(kind, Kind::Audio(_));
    let registered = (!unknown).then_some(kind.encoder_type());
    let (returned, encoder, _) = Model::new(registered).run(kind);
    assert!(returned);
    let encoder = encoder.expect("returned");
    let expected_type = if audio {
        OBS_ENCODER_AUDIO
    } else {
        OBS_ENCODER_VIDEO
    };
    assert_eq!(encoder.encoder_type, Some(expected_type));
    assert_eq!(encoder.owns_info_id, unknown);
    assert_eq!(
        encoder.mixer_idx,
        match kind {
            Kind::Audio(mixer) => mixer,
            Kind::Video => 0,
        }
    );
    assert_eq!(encoder.frame_rate_divisor, if audio { 0 } else { 1 });
    assert!(encoder.control);
    assert!(encoder.listed);
}

const MAX_AUDIO_MIXES: usize = 6;

/// `registered_creation`: video, and audio with every mixer index the C
/// test uses (out-of-range storage is characterized, not endorsed).
#[test]
fn test_encoder_create_registered_creation() {
    for _supplied in 0..2 {
        check_created(Kind::Video, false);
        for mixer in [0, 3, MAX_AUDIO_MIXES - 1, MAX_AUDIO_MIXES, usize::MAX] {
            check_created(Kind::Audio(mixer), false);
        }
    }
}

/// `unknown_creation`: an unknown id gives a usable placeholder, not NULL.
#[test]
fn test_encoder_create_unknown_creation() {
    for _supplied in 0..2 {
        check_created(Kind::Video, true);
        check_created(Kind::Audio(usize::MAX), true);
    }
}

#[test]
fn registered_video_runs_every_step_in_order() {
    let (returned, _, calls) = Model::new(Some(OBS_ENCODER_VIDEO)).run(Kind::Video);
    assert!(returned);
    assert_eq!(
        calls,
        [
            Call::Find,
            Call::InfoType,
            Call::Alloc(0),
            Call::CopyInfo,
            Call::Init,
            Call::SetOwner,
            Call::Serial,
            Call::InitControl,
            Call::Insert,
            Call::FrameRateDivisor,
            Call::LogCreated,
            Call::InfoCaps,
        ]
    );
}

#[test]
fn unknown_audio_logs_and_owns_its_id() {
    let (returned, _, calls) = Model::new(None).run(Kind::Audio(4));
    assert!(returned);
    assert_eq!(
        calls,
        [
            Call::Find,
            Call::Alloc(4),
            Call::LogNotFound,
            Call::OwnId(OBS_ENCODER_AUDIO),
            Call::Init,
            Call::Serial,
            Call::InitControl,
            Call::Insert,
            Call::LogCreated,
        ]
    );
}

#[test]
fn unknown_video_owns_its_id_with_the_video_type() {
    let (returned, _, calls) = Model::new(None).run(Kind::Video);
    assert!(returned);
    assert_eq!(
        calls,
        [
            Call::Find,
            Call::Alloc(0),
            Call::LogNotFound,
            Call::OwnId(OBS_ENCODER_VIDEO),
            Call::Init,
            Call::Serial,
            Call::InitControl,
            Call::Insert,
            Call::FrameRateDivisor,
            Call::LogCreated,
        ]
    );
}

#[test]
fn a_failed_init_logs_destroys_and_returns_null() {
    for registered in [Some(OBS_ENCODER_VIDEO), None] {
        let mut model = Model::new(registered);
        model.init_fails = true;
        let (returned, encoder, calls) = model.run(Kind::Video);
        assert!(!returned);
        assert!(encoder.is_none());
        let tail = &calls[calls.len() - 3..];
        assert_eq!(tail, [Call::Init, Call::LogFailed, Call::Destroy]);
        assert!(!calls.contains(&Call::Insert));
        assert!(!calls.contains(&Call::SetOwner));
    }
}

#[test]
fn a_deprecated_type_warns_after_the_created_line() {
    for kind in [Kind::Video, Kind::Audio(0)] {
        let mut model = Model::new(Some(kind.encoder_type()));
        model.caps = OBS_ENCODER_CAP_DEPRECATED | 1 << 4;
        let (returned, _, calls) = model.run(kind);
        assert!(returned);
        assert_eq!(
            &calls[calls.len() - 3..],
            [Call::LogCreated, Call::InfoCaps, Call::LogDeprecated]
        );
    }
}

#[test]
fn other_caps_do_not_warn() {
    let mut model = Model::new(Some(OBS_ENCODER_AUDIO));
    model.caps = !OBS_ENCODER_CAP_DEPRECATED;
    let (_, _, calls) = model.run(Kind::Audio(1));
    assert!(!calls.contains(&Call::LogDeprecated));
}

#[test]
fn kind_maps_type_and_mixer() {
    assert_eq!(Kind::Video.encoder_type(), OBS_ENCODER_VIDEO);
    assert_eq!(Kind::Video.mixer_idx(), 0);
    assert_eq!(Kind::Audio(7).encoder_type(), OBS_ENCODER_AUDIO);
    assert_eq!(Kind::Audio(7).mixer_idx(), 7);
}
