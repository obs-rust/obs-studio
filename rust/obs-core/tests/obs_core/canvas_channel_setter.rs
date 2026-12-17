//! Tier 1: `obs_canvas_set_channel` (#7080) as the safe core decides it. The
//! host records every step, so each test asserts the original's order, the
//! `channel_change` payload and the reference bookkeeping, not only the
//! channel the call leaves behind.
use obs_core::canvas_channel_setter::{self as port, Host};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Canvas {
    Main,
    Public,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    MainView,
    AuxView,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    First,
    Second,
    Callback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Payload {
    canvas: Canvas,
    channel: u32,
    prev_source: Option<Source>,
    source: Option<Source>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    View,
    Lock,
    GetRef(Option<Source>, Option<Source>),
    Channel(u32, Option<Source>),
    Release(Option<Source>),
    Unlock,
    Data(Payload),
    Local(Canvas, Payload),
    Flags(u32),
    Global(Payload),
    Reread(Option<Source>, Option<Source>),
    SetChannel(u32, Option<Source>),
    FreeData,
    GetType(u32),
    Activate(Source, u32),
    Deactivate(Source, u32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RefMode {
    Identity,
    Refuse,
}

struct Recorder {
    ops: Vec<Op>,
    channels: [Option<Source>; 64],
    flags: u32,
    view_type: u32,
    ref_mode: RefMode,
    local_overrides: bool,
    local_flips_flags: bool,
}

impl Recorder {
    fn new() -> Self {
        Self {
            ops: Vec::new(),
            channels: [None; 64],
            flags: 0,
            view_type: 2,
            ref_mode: RefMode::Identity,
            local_overrides: false,
            local_flips_flags: false,
        }
    }
}

impl Host for Recorder {
    type Canvas = Canvas;
    type View = View;
    type Source = Source;
    type Data = Payload;

    fn view(&mut self, canvas: Canvas) -> Self::View {
        self.ops.push(Op::View);
        match canvas {
            Canvas::Main => View::MainView,
            Canvas::Public => View::AuxView,
        }
    }

    fn lock(&mut self, _view: Self::View) {
        self.ops.push(Op::Lock);
    }

    fn source_get_ref(&mut self, source: Option<Self::Source>) -> Option<Self::Source> {
        let retained = match self.ref_mode {
            RefMode::Identity => source,
            RefMode::Refuse => None,
        };
        self.ops.push(Op::GetRef(source, retained));
        retained
    }

    fn view_channel(&mut self, _view: Self::View, channel: u32) -> Option<Self::Source> {
        let previous = self.channels[channel as usize];
        self.ops.push(Op::Channel(channel, previous));
        previous
    }

    fn source_release(&mut self, source: Option<Self::Source>) {
        self.ops.push(Op::Release(source));
    }

    fn unlock(&mut self, _view: Self::View) {
        self.ops.push(Op::Unlock);
    }

    fn data(
        &mut self,
        canvas: Self::Canvas,
        channel: u32,
        prev_source: Option<Self::Source>,
        source: Option<Self::Source>,
    ) -> Self::Data {
        let data = Payload {
            canvas,
            channel,
            prev_source,
            source,
        };
        self.ops.push(Op::Data(data));
        data
    }

    fn signal_local(&mut self, canvas: Self::Canvas, data: &mut Self::Data) {
        self.ops.push(Op::Local(canvas, *data));
        if self.local_overrides {
            data.source = Some(Source::Callback);
        }
        if self.local_flips_flags {
            self.flags ^= 1;
        }
    }

    fn flags(&mut self, _canvas: Self::Canvas) -> u32 {
        self.ops.push(Op::Flags(self.flags));
        self.flags
    }

    fn signal_global(&mut self, data: &mut Self::Data) {
        self.ops.push(Op::Global(*data));
    }

    fn source_after_signals(
        &mut self,
        data: &Self::Data,
        current: Option<Self::Source>,
    ) -> Option<Self::Source> {
        let source = data.source;
        self.ops.push(Op::Reread(current, source));
        source
    }

    fn view_set_channel(&mut self, _view: Self::View, channel: u32, source: Option<Self::Source>) {
        self.channels[channel as usize] = source;
        self.ops.push(Op::SetChannel(channel, source));
    }

    fn free_data(&mut self, _data: Self::Data) {
        self.ops.push(Op::FreeData);
    }

    fn view_get_type(&mut self, _view: Self::View) -> u32 {
        self.ops.push(Op::GetType(self.view_type));
        self.view_type
    }

    fn source_activate(&mut self, source: Self::Source, view_type: u32) {
        self.ops.push(Op::Activate(source, view_type));
    }

    fn source_deactivate(&mut self, source: Self::Source, view_type: u32) {
        self.ops.push(Op::Deactivate(source, view_type));
    }
}

fn payload(
    canvas: Canvas,
    channel: u32,
    prev_source: Option<Source>,
    source: Option<Source>,
) -> Payload {
    Payload {
        canvas,
        channel,
        prev_source,
        source,
    }
}

#[test]
fn out_of_range_channels_are_refused_before_any_step() {
    for channel in [64, 65, 1_000, u32::MAX] {
        let mut host = Recorder::new();
        port::set_channel(&mut host, Canvas::Main, channel, Some(Source::First));
        assert!(host.ops.is_empty(), "channel {channel}");
        assert_eq!(host.channels, [None; 64], "channel {channel}");
    }
}

#[test]
fn main_canvas_signals_locally_then_globally() {
    let mut host = Recorder::new();
    host.flags = 1;
    host.channels[2] = Some(Source::First);
    port::set_channel(&mut host, Canvas::Main, 2, Some(Source::Second));
    let data = payload(Canvas::Main, 2, Some(Source::First), Some(Source::Second));
    assert_eq!(
        host.ops,
        [
            Op::View,
            Op::Lock,
            Op::GetRef(Some(Source::Second), Some(Source::Second)),
            Op::Channel(2, Some(Source::First)),
            Op::Data(data),
            Op::Local(Canvas::Main, data),
            Op::Flags(1),
            Op::Global(data),
            Op::Reread(Some(Source::Second), Some(Source::Second)),
            Op::SetChannel(2, Some(Source::Second)),
            Op::FreeData,
            Op::Unlock,
            Op::GetType(2),
            Op::Activate(Source::Second, 2),
            Op::GetType(2),
            Op::Deactivate(Source::First, 2),
            Op::Release(Some(Source::First)),
        ]
    );
    assert_eq!(host.channels[2], Some(Source::Second));
    assert_eq!(host.channels[5], None);
}

#[test]
fn a_public_canvas_signals_only_locally() {
    let mut host = Recorder::new();
    host.channels[0] = Some(Source::First);
    port::set_channel(&mut host, Canvas::Public, 0, Some(Source::Second));
    let data = payload(Canvas::Public, 0, Some(Source::First), Some(Source::Second));
    assert_eq!(
        host.ops,
        [
            Op::View,
            Op::Lock,
            Op::GetRef(Some(Source::Second), Some(Source::Second)),
            Op::Channel(0, Some(Source::First)),
            Op::Data(data),
            Op::Local(Canvas::Public, data),
            Op::Flags(0),
            Op::Reread(Some(Source::Second), Some(Source::Second)),
            Op::SetChannel(0, Some(Source::Second)),
            Op::FreeData,
            Op::Unlock,
            Op::GetType(2),
            Op::Activate(Source::Second, 2),
            Op::GetType(2),
            Op::Deactivate(Source::First, 2),
            Op::Release(Some(Source::First)),
        ]
    );
    assert!(!host.ops.contains(&Op::Global(data)));
}

#[test]
fn the_global_signal_follows_the_flags_the_local_signal_left() {
    let mut host = Recorder::new();
    host.flags = 1;
    host.local_flips_flags = true;
    host.channels[2] = Some(Source::First);
    port::set_channel(&mut host, Canvas::Main, 2, Some(Source::Second));
    assert!(host.ops.contains(&Op::Flags(0)));
    assert!(!host.ops.contains(&Op::Global(payload(
        Canvas::Main,
        2,
        Some(Source::First),
        Some(Source::Second)
    ))));
    assert_eq!(host.channels[2], Some(Source::Second));
}

#[test]
fn reinstalling_the_same_source_releases_and_unlocks_only() {
    let mut host = Recorder::new();
    host.flags = 1;
    host.channels[5] = Some(Source::First);
    port::set_channel(&mut host, Canvas::Main, 5, Some(Source::First));
    assert_eq!(
        host.ops,
        [
            Op::View,
            Op::Lock,
            Op::GetRef(Some(Source::First), Some(Source::First)),
            Op::Channel(5, Some(Source::First)),
            Op::Release(Some(Source::First)),
            Op::Unlock,
        ]
    );
    assert_eq!(host.channels[5], Some(Source::First));
}

#[test]
fn clearing_an_empty_channel_is_the_same_early_return() {
    let mut host = Recorder::new();
    port::set_channel(&mut host, Canvas::Public, 0, None);
    assert_eq!(
        host.ops,
        [
            Op::View,
            Op::Lock,
            Op::GetRef(None, None),
            Op::Channel(0, None),
            Op::Release(None),
            Op::Unlock,
        ]
    );
}

#[test]
fn a_refused_new_reference_still_replaces_the_channel() {
    let mut host = Recorder::new();
    host.ref_mode = RefMode::Refuse;
    host.flags = 1;
    host.channels[2] = Some(Source::Second);
    port::set_channel(&mut host, Canvas::Main, 2, Some(Source::First));
    let data = payload(Canvas::Main, 2, Some(Source::Second), None);
    assert_eq!(
        host.ops,
        [
            Op::View,
            Op::Lock,
            Op::GetRef(Some(Source::First), None),
            Op::Channel(2, Some(Source::Second)),
            Op::Data(data),
            Op::Local(Canvas::Main, data),
            Op::Flags(1),
            Op::Global(data),
            Op::Reread(None, None),
            Op::SetChannel(2, None),
            Op::FreeData,
            Op::Unlock,
            Op::GetType(2),
            Op::Deactivate(Source::Second, 2),
            Op::Release(Some(Source::Second)),
        ]
    );
    assert_eq!(host.channels[2], None);
}

#[test]
fn a_callback_source_override_is_reread_and_installed() {
    let mut host = Recorder::new();
    host.local_overrides = true;
    host.channels[2] = Some(Source::First);
    port::set_channel(&mut host, Canvas::Public, 2, Some(Source::Second));
    let data = payload(Canvas::Public, 2, Some(Source::First), Some(Source::Second));
    assert_eq!(
        host.ops,
        [
            Op::View,
            Op::Lock,
            Op::GetRef(Some(Source::Second), Some(Source::Second)),
            Op::Channel(2, Some(Source::First)),
            Op::Data(data),
            Op::Local(Canvas::Public, data),
            Op::Flags(0),
            Op::Reread(Some(Source::Second), Some(Source::Callback)),
            Op::SetChannel(2, Some(Source::Callback)),
            Op::FreeData,
            Op::Unlock,
            Op::GetType(2),
            Op::Activate(Source::Callback, 2),
            Op::GetType(2),
            Op::Deactivate(Source::First, 2),
            Op::Release(Some(Source::First)),
        ]
    );
    assert_eq!(host.channels[2], Some(Source::Callback));
}

#[test]
fn clearing_a_channel_deactivates_and_releases_only_the_previous_source() {
    let mut host = Recorder::new();
    host.flags = 1;
    host.view_type = 1;
    host.channels[5] = Some(Source::Second);
    port::set_channel(&mut host, Canvas::Main, 5, None);
    let data = payload(Canvas::Main, 5, Some(Source::Second), None);
    assert_eq!(
        host.ops,
        [
            Op::View,
            Op::Lock,
            Op::GetRef(None, None),
            Op::Channel(5, Some(Source::Second)),
            Op::Data(data),
            Op::Local(Canvas::Main, data),
            Op::Flags(1),
            Op::Global(data),
            Op::Reread(None, None),
            Op::SetChannel(5, None),
            Op::FreeData,
            Op::Unlock,
            Op::GetType(1),
            Op::Deactivate(Source::Second, 1),
            Op::Release(Some(Source::Second)),
        ]
    );
    assert_eq!(host.channels[5], None);
}

#[test]
fn the_activation_view_type_is_read_from_the_view() {
    let mut host = Recorder::new();
    host.view_type = 1;
    port::set_channel(&mut host, Canvas::Public, 63, Some(Source::Second));
    assert!(host.ops.contains(&Op::GetType(1)));
    assert!(host.ops.contains(&Op::Activate(Source::Second, 1)));
    assert_eq!(host.channels[63], Some(Source::Second));
}
