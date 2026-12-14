//! Tier 1 (#6812): `start_raw_audio()` and `stop_raw_audio()` on a recording
//! model of their steps. With `raw_audio2`, each mix whose mask bit is set
//! is connected (or disconnected), the mask read once per mix and
//! `raw_audio` never asked; with only `raw_audio`, the first mixer of the
//! mask is; then the monitoring mix, asked only with
//! `raw_audio_monitoring`. A proptest runs any plugin, mask and monitoring
//! mix over a model of the C.
use obs_output::output_start_stop_raw_audio::{
    MAX_AUDIO_MIXES, StartStopRawAudioFields, start_raw_audio, stop_raw_audio,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    RawAudio2,
    RawAudio,
    Mask,
    Connect(usize),
    Disconnect(usize),
    RawAudioMonitoring,
    MonitoringMix,
    MonitoringConnect,
    MonitoringDisconnect,
}

#[derive(Clone, Copy, Debug, Default)]
struct Plugin {
    raw_audio2: bool,
    raw_audio: bool,
    raw_audio_monitoring: bool,
    monitoring_mix: bool,
    mask: usize,
}

#[derive(Clone, Debug, Default)]
struct Model {
    plugin: Plugin,
    ops: Vec<Op>,
}

impl StartStopRawAudioFields for Model {
    fn has_raw_audio2(&mut self) -> bool {
        self.ops.push(Op::RawAudio2);
        self.plugin.raw_audio2
    }
    fn has_raw_audio(&mut self) -> bool {
        self.ops.push(Op::RawAudio);
        self.plugin.raw_audio
    }
    fn mixer_mask(&mut self) -> usize {
        self.ops.push(Op::Mask);
        self.plugin.mask
    }
    fn connect(&mut self, mix_idx: usize) {
        self.ops.push(Op::Connect(mix_idx));
    }
    fn disconnect(&mut self, mix_idx: usize) {
        self.ops.push(Op::Disconnect(mix_idx));
    }
    fn has_raw_audio_monitoring(&mut self) -> bool {
        self.ops.push(Op::RawAudioMonitoring);
        self.plugin.raw_audio_monitoring
    }
    fn has_monitoring_mix(&mut self) -> bool {
        self.ops.push(Op::MonitoringMix);
        self.plugin.monitoring_mix
    }
    fn monitoring_connect(&mut self) {
        self.ops.push(Op::MonitoringConnect);
    }
    fn monitoring_disconnect(&mut self) {
        self.ops.push(Op::MonitoringDisconnect);
    }
}

fn run(plugin: Plugin, start: bool) -> Vec<Op> {
    let mut m = Model {
        plugin,
        ops: Vec::new(),
    };
    if start {
        start_raw_audio(&mut m);
    } else {
        stop_raw_audio(&mut m);
    }
    m.ops
}

/// The C, step by step.
fn expected(p: Plugin, start: bool) -> Vec<Op> {
    let link = |idx| {
        if start {
            Op::Connect(idx)
        } else {
            Op::Disconnect(idx)
        }
    };
    let mut ops = vec![Op::RawAudio2];
    if p.raw_audio2 {
        for idx in 0..MAX_AUDIO_MIXES {
            ops.push(Op::Mask);
            if u32::try_from(idx).is_ok_and(|i| p.mask.checked_shr(i).is_some_and(|m| m & 1 != 0)) {
                ops.push(link(idx));
            }
        }
    } else {
        ops.push(Op::RawAudio);
        if p.raw_audio {
            ops.push(Op::Mask);
            let first = (0..MAX_AUDIO_MIXES)
                .find(|&i| p.mask & (1 << i) != 0)
                .unwrap_or(0);
            ops.push(link(first));
        }
    }
    ops.push(Op::RawAudioMonitoring);
    if p.raw_audio_monitoring {
        ops.push(Op::MonitoringMix);
        if p.monitoring_mix {
            ops.push(if start {
                Op::MonitoringConnect
            } else {
                Op::MonitoringDisconnect
            });
        }
    }
    ops
}

#[test]
fn raw_audio2_links_each_mix_in_the_mask() {
    let p = Plugin {
        raw_audio2: true,
        raw_audio: true,
        mask: 0b10_0101,
        ..Plugin::default()
    };
    let mut want = vec![Op::RawAudio2];
    for idx in 0..MAX_AUDIO_MIXES {
        want.push(Op::Mask);
        if [0, 2, 5].contains(&idx) {
            want.push(Op::Connect(idx));
        }
    }
    want.push(Op::RawAudioMonitoring);
    assert_eq!(run(p, true), want);
    for op in &mut want {
        if let Op::Connect(idx) = *op {
            *op = Op::Disconnect(idx);
        }
    }
    assert_eq!(run(p, false), want);
}

#[test]
fn raw_audio2_ignores_bits_past_the_last_mix() {
    let p = Plugin {
        raw_audio2: true,
        mask: !0b11_1111,
        ..Plugin::default()
    };
    let ops = run(p, true);
    assert!(
        !ops.iter().any(|op| matches!(op, Op::Connect(_))),
        "{ops:?}"
    );
}

#[test]
fn raw_audio_links_the_first_mixer_only() {
    for (mask, first) in [
        (0, 0),
        (0b1, 0),
        (0b11_0100, 2),
        (0b10_0000, 5),
        (1 << 6, 0),
    ] {
        let p = Plugin {
            raw_audio: true,
            mask,
            ..Plugin::default()
        };
        let ops = [Op::RawAudio2, Op::RawAudio, Op::Mask];
        let tail = [Op::RawAudioMonitoring];
        assert_eq!(
            run(p, true),
            [&ops[..], &[Op::Connect(first)], &tail[..]].concat(),
            "{mask:#x}"
        );
        assert_eq!(
            run(p, false),
            [&ops[..], &[Op::Disconnect(first)], &tail[..]].concat(),
            "{mask:#x}"
        );
    }
}

#[test]
fn no_raw_audio_reads_no_mask() {
    let p = Plugin {
        mask: 0b11,
        ..Plugin::default()
    };
    for start in [false, true] {
        assert_eq!(
            run(p, start),
            [Op::RawAudio2, Op::RawAudio, Op::RawAudioMonitoring]
        );
    }
}

#[test]
fn monitoring_needs_the_callback_and_the_mix() {
    for (raw_audio_monitoring, monitoring_mix) in [(false, true), (true, false), (true, true)] {
        let p = Plugin {
            raw_audio_monitoring,
            monitoring_mix,
            ..Plugin::default()
        };
        let mut start = vec![Op::RawAudio2, Op::RawAudio, Op::RawAudioMonitoring];
        let mut stop = start.clone();
        if raw_audio_monitoring {
            start.push(Op::MonitoringMix);
            stop.push(Op::MonitoringMix);
            if monitoring_mix {
                start.push(Op::MonitoringConnect);
                stop.push(Op::MonitoringDisconnect);
            }
        }
        assert_eq!(run(p, true), start);
        assert_eq!(run(p, false), stop);
    }
}

proptest! {
    #[test]
    fn matches_a_model_of_the_c(
        raw_audio2 in any::<bool>(),
        raw_audio in any::<bool>(),
        raw_audio_monitoring in any::<bool>(),
        monitoring_mix in any::<bool>(),
        mask in prop_oneof![0usize..64, any::<usize>()],
        start in any::<bool>(),
    ) {
        let p = Plugin { raw_audio2, raw_audio, raw_audio_monitoring, monitoring_mix, mask };
        prop_assert_eq!(run(p, start), expected(p, start));
    }
}
