//! Tier 1 for `reset_packet_data()`, `preserve_active()` and
//! `begin_delayed_capture()` (`libobs/obs-output-packet-reset.c.h`), on a
//! model that records every step: the reset's writes in the original's order
//! (the packet times in their own loop, then each video track's three fields,
//! then each audio track's offset, then the queue), which of them ran inside
//! `interleaved_mutex`, the preserve bit, and the two signals of a delayed
//! capture with the output's state as each sees it.

use obs_output::delay::OBS_OUTPUT_DELAY_PRESERVE;
use obs_output::interleave::{MAX_OUTPUT_AUDIO_ENCODERS, MAX_OUTPUT_VIDEO_ENCODERS};
use obs_output::packet_reset::{self, Output};

/// One step of the original, as the model saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    ClearReceivedAudio,
    ClearHighestAudioTs,
    ClearPacketTimes(usize),
    ClearReceivedVideo(usize),
    ClearVideoOffset(usize),
    SetLowestVideoTs(usize),
    ClearAudioOffset(usize),
    FreePackets,
    DelayFlags,
    DelayCapturing,
    Lock,
    Unlock,
    SetDelayCapturing,
    Reconnecting,
    SignalReconnectSuccess,
    ClearReconnecting,
    SignalStart,
}

#[derive(Clone, Copy, Debug)]
struct Event {
    call: Call,
    /// `interleaved_mutex`'s depth when the step ran.
    locked: usize,
}

/// `struct obs_output`, as the three functions see it, with the packet-time
/// rings as their `DARRAY`s: `num` is the length and the capacity is the
/// storage `num = 0` keeps.
#[derive(Clone, Debug)]
struct Model {
    received_audio: bool,
    highest_audio_ts: i64,
    packet_times: [Vec<i64>; MAX_OUTPUT_VIDEO_ENCODERS],
    received_video: [bool; MAX_OUTPUT_VIDEO_ENCODERS],
    video_offsets: [i64; MAX_OUTPUT_VIDEO_ENCODERS],
    highest_video_ts: [i64; MAX_OUTPUT_VIDEO_ENCODERS],
    audio_offsets: [i64; MAX_OUTPUT_AUDIO_ENCODERS],
    queued: Vec<i64>,
    delay_flags: u32,
    delay_capturing: bool,
    reconnecting: bool,
    locked: usize,
    log: Vec<Event>,
}

impl Model {
    /// Every field holding something a reset has to clear, two packet times
    /// on each video track and three packets in the queue.
    fn loaded() -> Self {
        Self {
            received_audio: true,
            highest_audio_ts: 7_000,
            packet_times: std::array::from_fn(|slot| vec![slot as i64 * 10, slot as i64 * 10 + 5]),
            received_video: [true; MAX_OUTPUT_VIDEO_ENCODERS],
            video_offsets: [11; MAX_OUTPUT_VIDEO_ENCODERS],
            highest_video_ts: [22; MAX_OUTPUT_VIDEO_ENCODERS],
            audio_offsets: [33; MAX_OUTPUT_AUDIO_ENCODERS],
            queued: vec![1, 2, 3],
            delay_flags: 0,
            delay_capturing: false,
            reconnecting: false,
            locked: 0,
            log: Vec::new(),
        }
    }

    fn note(&mut self, call: Call) {
        self.log.push(Event {
            call,
            locked: self.locked,
        });
    }

    fn calls(&self) -> Vec<Call> {
        self.log.iter().map(|event| event.call).collect()
    }

    /// `da_push_back_new(output->encoder_packet_times[slot])`: a packet-time
    /// ring keeps its storage, so the push after a reset overwrites entry 0.
    fn push_packet_time(&mut self, slot: usize, pts: i64) {
        self.packet_times[slot].push(pts);
    }
}

impl Output for Model {
    fn clear_received_audio(&mut self) {
        self.note(Call::ClearReceivedAudio);
        self.received_audio = false;
    }

    fn clear_highest_audio_ts(&mut self) {
        self.note(Call::ClearHighestAudioTs);
        self.highest_audio_ts = 0;
    }

    fn clear_packet_times(&mut self, slot: usize) {
        self.note(Call::ClearPacketTimes(slot));
        self.packet_times[slot].clear();
    }

    fn clear_received_video(&mut self, slot: usize) {
        self.note(Call::ClearReceivedVideo(slot));
        self.received_video[slot] = false;
    }

    fn clear_video_offset(&mut self, slot: usize) {
        self.note(Call::ClearVideoOffset(slot));
        self.video_offsets[slot] = 0;
    }

    fn set_lowest_video_ts(&mut self, slot: usize) {
        self.note(Call::SetLowestVideoTs(slot));
        self.highest_video_ts[slot] = i64::MIN;
    }

    fn clear_audio_offset(&mut self, slot: usize) {
        self.note(Call::ClearAudioOffset(slot));
        self.audio_offsets[slot] = 0;
    }

    fn free_packets(&mut self) {
        self.note(Call::FreePackets);
        // `da_free()`: the packets are released and the array is freed, not
        // emptied in place.
        self.queued = Vec::new();
    }

    fn delay_flags(&mut self) -> u32 {
        self.note(Call::DelayFlags);
        self.delay_flags
    }

    fn delay_capturing(&mut self) -> bool {
        self.note(Call::DelayCapturing);
        self.delay_capturing
    }

    fn lock_interleaved(&mut self) {
        self.note(Call::Lock);
        self.locked += 1;
    }

    fn unlock_interleaved(&mut self) {
        self.note(Call::Unlock);
        self.locked = self.locked.saturating_sub(1);
    }

    fn set_delay_capturing(&mut self) {
        self.note(Call::SetDelayCapturing);
        self.delay_capturing = true;
    }

    fn reconnecting(&mut self) -> bool {
        self.note(Call::Reconnecting);
        self.reconnecting
    }

    fn signal_reconnect_success(&mut self) {
        self.note(Call::SignalReconnectSuccess);
    }

    fn clear_reconnecting(&mut self) {
        self.note(Call::ClearReconnecting);
        self.reconnecting = false;
    }

    fn signal_start(&mut self) {
        self.note(Call::SignalStart);
    }
}

/// The steps of one `reset_packet_data()`, in the original's order.
fn reset_steps() -> Vec<Call> {
    let mut steps = vec![Call::ClearReceivedAudio, Call::ClearHighestAudioTs];
    steps.extend((0..MAX_OUTPUT_VIDEO_ENCODERS).map(Call::ClearPacketTimes));
    for slot in 0..MAX_OUTPUT_VIDEO_ENCODERS {
        steps.push(Call::ClearReceivedVideo(slot));
        steps.push(Call::ClearVideoOffset(slot));
        steps.push(Call::SetLowestVideoTs(slot));
    }
    steps.extend((0..MAX_OUTPUT_AUDIO_ENCODERS).map(Call::ClearAudioOffset));
    steps.push(Call::FreePackets);
    steps
}

/// The calls only a reset makes; a capture runs them inside the lock.
fn is_reset_step(call: Call) -> bool {
    reset_steps().contains(&call)
}

#[test]
fn the_reset_empties_every_track_and_the_queue_in_the_originals_order() {
    let mut output = Model::loaded();

    packet_reset::reset_packet_data(&mut output);

    assert_eq!(output.calls(), reset_steps());
    assert!(!output.received_audio);
    assert_eq!(output.highest_audio_ts, 0);
    assert!(output.packet_times.iter().all(Vec::is_empty));
    assert!(output.received_video.iter().all(|received| !received));
    assert!(output.video_offsets.iter().all(|&offset| offset == 0));
    assert!(
        output.highest_video_ts.iter().all(|&ts| ts == i64::MIN),
        "highest_video_ts is INT64_MIN, not 0"
    );
    assert_eq!(output.audio_offsets, [0; MAX_OUTPUT_AUDIO_ENCODERS]);
    assert!(output.queued.is_empty());
    assert_eq!(
        output.queued.capacity(),
        0,
        "free_packets() frees the queue, it does not truncate it"
    );
    assert_eq!(output.locked, 0, "the reset takes no lock itself");
}

#[test]
fn the_reset_keeps_the_packet_time_storage_so_the_next_packet_reuses_its_first_slot() {
    let mut output = Model::loaded();
    let capacities = std::array::from_fn::<_, MAX_OUTPUT_VIDEO_ENCODERS, _>(|slot| {
        output.packet_times[slot].capacity()
    });
    assert!(capacities.iter().all(|&capacity| capacity == 2));

    packet_reset::reset_packet_data(&mut output);

    assert_eq!(
        std::array::from_fn::<_, MAX_OUTPUT_VIDEO_ENCODERS, _>(|slot| {
            output.packet_times[slot].capacity()
        }),
        capacities,
        "num = 0 keeps the ring's storage"
    );
    output.push_packet_time(0, 99);
    assert_eq!(
        output.packet_times[0],
        [99],
        "the first packet after a reset overwrites entry 0"
    );
    assert_eq!(output.packet_times[0].capacity(), capacities[0]);
}

#[test]
fn a_reset_leaves_the_delay_flags_alone() {
    let mut output = Model::loaded();
    output.delay_flags = OBS_OUTPUT_DELAY_PRESERVE;

    packet_reset::reset_packet_data(&mut output);

    assert_eq!(output.delay_flags, OBS_OUTPUT_DELAY_PRESERVE);
    assert_eq!(
        output.calls(),
        reset_steps(),
        "the reset never reads or writes delay_flags"
    );
    assert!(
        packet_reset::preserve_active(&mut output),
        "the preserve bit survives the reset"
    );
}

#[test]
fn preserve_active_is_the_preserve_bit_and_nothing_else() {
    for (flags, expected) in [
        (0, false),
        (OBS_OUTPUT_DELAY_PRESERVE, true),
        (OBS_OUTPUT_DELAY_PRESERVE | 0x2, true),
        (0x2, false),
        (u32::MAX, true),
    ] {
        let mut output = Model::loaded();
        output.delay_flags = flags;

        assert_eq!(
            packet_reset::preserve_active(&mut output),
            expected,
            "{flags:#x}"
        );
        assert_eq!(output.calls(), [Call::DelayFlags], "{flags:#x}");
        assert_eq!(output.delay_flags, flags, "{flags:#x}");
        assert_eq!(output.queued, [1, 2, 3], "{flags:#x}");
        assert_eq!(output.locked, 0, "{flags:#x}");
    }
}

#[test]
fn a_capture_already_running_is_refused_without_touching_anything() {
    let mut output = Model::loaded();
    output.delay_capturing = true;
    output.reconnecting = true;

    assert!(!packet_reset::begin_delayed_capture(&mut output));

    assert_eq!(
        output.calls(),
        [Call::DelayCapturing],
        "the answer comes before the lock, the reset and the signals"
    );
    assert!(output.delay_capturing);
    assert!(output.reconnecting);
    assert_eq!(output.queued, [1, 2, 3]);
    assert!(output.received_audio, "no packet data was reset");
    assert_eq!(output.locked, 0);
}

#[test]
fn the_capture_resets_inside_the_lock_and_signals_the_start() {
    let mut output = Model::loaded();

    assert!(packet_reset::begin_delayed_capture(&mut output));

    let mut expected = vec![Call::DelayCapturing, Call::Lock];
    expected.extend(reset_steps());
    expected.extend([
        Call::SetDelayCapturing,
        Call::Unlock,
        Call::Reconnecting,
        Call::SignalStart,
    ]);
    assert_eq!(output.calls(), expected);
    for event in &output.log {
        // The unlock is the step that ends the lock, so the model still holds it
        // when unlock_interleaved() is the step being recorded.
        let inside = is_reset_step(event.call)
            || matches!(event.call, Call::SetDelayCapturing | Call::Unlock);
        assert_eq!(event.locked, usize::from(inside), "{:?}", event.call);
    }
    assert_eq!(output.locked, 0);
    assert!(output.delay_capturing, "capturing after a successful begin");
    assert!(!output.reconnecting);
    assert!(output.queued.is_empty());
    assert!(!output.received_audio);
}

#[test]
fn the_capture_while_reconnecting_signals_the_reconnect_success() {
    let mut output = Model::loaded();
    output.reconnecting = true;

    assert!(packet_reset::begin_delayed_capture(&mut output));

    let mut expected = vec![Call::DelayCapturing, Call::Lock];
    expected.extend(reset_steps());
    expected.extend([
        Call::SetDelayCapturing,
        Call::Unlock,
        Call::Reconnecting,
        Call::SignalReconnectSuccess,
        Call::ClearReconnecting,
    ]);
    assert_eq!(output.calls(), expected);
    assert!(!output.calls().contains(&Call::SignalStart));
    let cleared = output
        .log
        .iter()
        .find(|event| event.call == Call::ClearReconnecting)
        .expect("reconnecting is cleared");
    assert_eq!(cleared.locked, 0, "the clear is outside the lock");
    assert!(!output.reconnecting);
    assert!(output.delay_capturing);
}

#[test]
fn the_decision_is_the_capturing_flag_and_the_route_is_the_reconnecting_one() {
    for capturing in [false, true] {
        for reconnecting in [false, true] {
            for flags in [0, OBS_OUTPUT_DELAY_PRESERVE, 0x6] {
                let mut output = Model::loaded();
                output.delay_capturing = capturing;
                output.reconnecting = reconnecting;
                output.delay_flags = flags;

                let began = packet_reset::begin_delayed_capture(&mut output);

                assert_eq!(began, !capturing, "{capturing} {reconnecting}");
                assert!(
                    output.delay_capturing,
                    "the begun route sets the flag, the refused one found it already set"
                );
                if capturing {
                    assert_eq!(output.calls(), [Call::DelayCapturing]);
                    continue;
                }
                assert!(output.queued.is_empty());
                assert!(!output.reconnecting);
                assert_eq!(
                    output.calls().contains(&Call::SignalReconnectSuccess),
                    reconnecting
                );
                assert_eq!(output.calls().contains(&Call::SignalStart), !reconnecting);
            }
        }
    }
}
