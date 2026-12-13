//! Tier 1 for `obs_output::encoder_do_encode` (#6690): one encode of one
//! frame on a model encoder. The profiler name stored once, a requested
//! reconfigure cleared and run once, the packet's timebase (with the frame
//! rate divisor, wrapping) and encoder, the request time read just before
//! the encode, the timing entry only with a frame timestamp (its complete
//! time read after the append on success, else 0), the hand-off of what the
//! encode returned and the return value, with the exact order of every
//! read, write and call.
use obs_output::encoder_do_encode::{DoEncode, Encoded, do_encode};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    ProfileStart,
    NameSet,
    StoreName,
    Reconfigure,
    ClearReconfigure,
    Update,
    TimebaseNum,
    TimebaseDen,
    Divisor,
    SetTimebase(i32, i32),
    SetEncoder,
    Now(u64),
    Encode,
    HasCts,
    PushTime,
    FillTime(u64, u64),
    SendOff(Encoded),
    ProfileEnd,
}

#[derive(Debug)]
struct Model {
    name_set: bool,
    reconfigure: bool,
    timebase_num: u32,
    timebase_den: u32,
    divisor: u32,
    clock: u64,
    result: Encoded,
    has_cts: bool,
    calls: Vec<Call>,
}

impl Model {
    fn new() -> Self {
        Self {
            name_set: true,
            reconfigure: false,
            timebase_num: 1,
            timebase_den: 30,
            divisor: 1,
            clock: 1000,
            result: Encoded {
                success: true,
                received: true,
            },
            has_cts: true,
            calls: Vec::new(),
        }
    }
}

impl DoEncode for Model {
    fn profile_start(&mut self) {
        self.calls.push(Call::ProfileStart);
    }
    fn encode_profile_name_set(&mut self) -> bool {
        self.calls.push(Call::NameSet);
        self.name_set
    }
    fn store_encode_profile_name(&mut self) {
        self.calls.push(Call::StoreName);
        self.name_set = true;
    }
    fn reconfigure_requested(&mut self) -> bool {
        self.calls.push(Call::Reconfigure);
        self.reconfigure
    }
    fn clear_reconfigure_requested(&mut self) {
        self.calls.push(Call::ClearReconfigure);
        self.reconfigure = false;
    }
    fn update(&mut self) {
        self.calls.push(Call::Update);
    }
    fn timebase_num(&mut self) -> u32 {
        self.calls.push(Call::TimebaseNum);
        self.timebase_num
    }
    fn timebase_den(&mut self) -> u32 {
        self.calls.push(Call::TimebaseDen);
        self.timebase_den
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        self.calls.push(Call::Divisor);
        self.divisor
    }
    fn set_packet_timebase(&mut self, num: i32, den: i32) {
        self.calls.push(Call::SetTimebase(num, den));
    }
    fn set_packet_encoder(&mut self) {
        self.calls.push(Call::SetEncoder);
    }
    fn now(&mut self) -> u64 {
        self.clock += 1000;
        self.calls.push(Call::Now(self.clock));
        self.clock
    }
    fn encode(&mut self) -> Encoded {
        self.calls.push(Call::Encode);
        self.result
    }
    fn has_frame_cts(&mut self) -> bool {
        self.calls.push(Call::HasCts);
        self.has_cts
    }
    fn push_time(&mut self) {
        self.calls.push(Call::PushTime);
    }
    fn fill_time(&mut self, ferc: u64, fer: u64) {
        self.calls.push(Call::FillTime(ferc, fer));
    }
    fn send_off(&mut self, encoded: Encoded) {
        self.calls.push(Call::SendOff(encoded));
    }
    fn profile_end(&mut self) {
        self.calls.push(Call::ProfileEnd);
    }
}

const OK: Encoded = Encoded {
    success: true,
    received: true,
};

/// The calls of a video frame (with a timestamp) that needs nothing first.
fn plain_video(result: Encoded, ferc: u64) -> Vec<Call> {
    vec![
        Call::ProfileStart,
        Call::NameSet,
        Call::Reconfigure,
        Call::TimebaseNum,
        Call::TimebaseDen,
        Call::Divisor,
        Call::SetTimebase(1, 30),
        Call::SetEncoder,
        Call::Now(2000),
        Call::Encode,
        Call::HasCts,
        Call::PushTime,
    ]
    .into_iter()
    .chain(if result.success {
        vec![Call::Now(3000), Call::FillTime(ferc, 2000)]
    } else {
        vec![Call::FillTime(ferc, 2000)]
    })
    .chain([Call::SendOff(result), Call::ProfileEnd])
    .collect()
}

#[test]
fn video_frame_appends_its_timing_and_hands_off() {
    let mut model = Model::new();
    assert!(do_encode(&mut model));
    assert_eq!(model.calls, plain_video(OK, 3000));
}

#[test]
fn failed_encode_times_complete_as_zero_and_returns_false() {
    let mut model = Model::new();
    let failed = Encoded {
        success: false,
        received: false,
    };
    model.result = failed;
    assert!(!do_encode(&mut model));
    assert_eq!(model.calls, plain_video(failed, 0));
}

#[test]
fn encode_that_receives_nothing_still_succeeds() {
    let mut model = Model::new();
    let nothing = Encoded {
        success: true,
        received: false,
    };
    model.result = nothing;
    assert!(do_encode(&mut model));
    assert_eq!(model.calls, plain_video(nothing, 3000));
}

#[test]
fn audio_frame_has_no_timing_entry() {
    let mut model = Model::new();
    model.has_cts = false;
    assert!(do_encode(&mut model));
    assert_eq!(
        model.calls,
        [
            Call::ProfileStart,
            Call::NameSet,
            Call::Reconfigure,
            Call::TimebaseNum,
            Call::TimebaseDen,
            Call::Divisor,
            Call::SetTimebase(1, 30),
            Call::SetEncoder,
            Call::Now(2000),
            Call::Encode,
            Call::HasCts,
            Call::SendOff(OK),
            Call::ProfileEnd,
        ]
    );
}

#[test]
fn first_encode_stores_the_profiler_name_once() {
    let mut model = Model::new();
    model.name_set = false;
    assert!(do_encode(&mut model));
    assert_eq!(
        &model.calls[..3],
        [Call::ProfileStart, Call::NameSet, Call::StoreName]
    );
    model.calls.clear();
    model.clock = 1000;
    assert!(do_encode(&mut model));
    assert_eq!(model.calls, plain_video(OK, 3000));
}

#[test]
fn requested_reconfigure_is_cleared_then_run_once_before_the_encode() {
    let mut model = Model::new();
    model.reconfigure = true;
    assert!(do_encode(&mut model));
    assert_eq!(
        &model.calls[..6],
        [
            Call::ProfileStart,
            Call::NameSet,
            Call::Reconfigure,
            Call::ClearReconfigure,
            Call::Update,
            Call::TimebaseNum,
        ]
    );
    assert!(!model.reconfigure);
    model.calls.clear();
    model.clock = 1000;
    assert!(do_encode(&mut model));
    assert_eq!(model.calls, plain_video(OK, 3000));
}

#[test]
fn timebase_takes_the_frame_rate_divisor_and_wraps() {
    for (num, den, divisor, want) in [
        (1u32, 60u32, 2u32, (2i32, 60i32)),
        (1001, 30_000, 3, (3003, 30_000)),
        (1, 48_000, 1, (1, 48_000)),
        (0x8000_0000, 0xffff_ffff, 1, (i32::MIN, -1)),
        (0x8000_0001, 7, 2, (2, 7)),
        (5, 0, 0, (0, 0)),
    ] {
        let mut model = Model::new();
        model.timebase_num = num;
        model.timebase_den = den;
        model.divisor = divisor;
        assert!(do_encode(&mut model));
        assert!(
            model.calls.contains(&Call::SetTimebase(want.0, want.1)),
            "{num}/{den} by {divisor}: {:?}",
            model.calls
        );
    }
}

#[test]
fn failed_audio_encode_returns_false_and_still_hands_off() {
    let mut model = Model::new();
    model.has_cts = false;
    let failed = Encoded {
        success: false,
        received: true,
    };
    model.result = failed;
    assert!(!do_encode(&mut model));
    assert_eq!(
        &model.calls[9..],
        [
            Call::Encode,
            Call::HasCts,
            Call::SendOff(failed),
            Call::ProfileEnd
        ]
    );
}
