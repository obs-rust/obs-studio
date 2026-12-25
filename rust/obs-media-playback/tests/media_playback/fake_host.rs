//! A [`Host`] in safe Rust for the Tier 1 tests: a codec that makes of each
//! packet what the test wrote on it, and owned objects that count themselves.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::ffi::CStr;
use std::rc::Rc;

use obs_media_playback::decode::{
    CodecKind, FrameInfo, Host, HwConfig, NO_PTS, Rational, SideData, Status, Warning,
};

/// Pixel format of frames in memory; device N's frames are `DEVICE + N`.
pub const MEMORY: i32 = 0;
pub const DEVICE: i32 = 100;

/// How many of each kind of object exist.
#[derive(Clone, Default)]
pub struct Live(Rc<RefCell<BTreeMap<&'static str, usize>>>);

impl Live {
    fn add(&self, kind: &'static str) -> Owned {
        *self.0.borrow_mut().entry(kind).or_default() += 1;
        Owned {
            live: self.clone(),
            kind,
        }
    }

    pub fn count(&self, kind: &'static str) -> usize {
        self.0.borrow().get(kind).copied().unwrap_or(0)
    }

    pub fn total(&self) -> usize {
        self.0.borrow().values().sum()
    }
}

/// One object of a kind, for as long as it exists.
pub struct Owned {
    live: Live,
    kind: &'static str,
}

impl Drop for Owned {
    fn drop(&mut self) {
        *self.live.0.borrow_mut().get_mut(self.kind).unwrap() -= 1;
    }
}

/// What the codec makes of a packet.
#[derive(Debug, Clone)]
pub struct Spec {
    pub size: i32,
    pub key: bool,
    pub send: Status,
    pub frames: Vec<Result<FrameInfo, Status>>,
    pub download: Result<(), i32>,
}

impl Spec {
    /// A packet with frames at `pts`, 40 ms each, in milliseconds.
    pub fn frames(pts: &[i64]) -> Self {
        Self {
            size: 100,
            key: false,
            send: Status::Done,
            frames: pts.iter().map(|&pts| Ok(frame(pts, 40))).collect(),
            download: Ok(()),
        }
    }

    pub fn damaged(send: Status, receive: Option<Status>) -> Self {
        Self {
            send,
            frames: receive.map(Err).into_iter().collect(),
            ..Self::frames(&[])
        }
    }
}

pub fn frame(pts: i64, duration: i64) -> FrameInfo {
    FrameInfo {
        best_effort_timestamp: pts,
        duration,
        nb_samples: 480,
        sample_rate: 48_000,
        format: MEMORY,
    }
}

pub struct Packet {
    _object: Owned,
    data: Option<(Rc<Spec>, Owned)>,
    size: i32,
    key: Option<bool>,
}

pub struct Frame {
    _object: Owned,
    id: u32,
    data: Option<(FrameInfo, Owned)>,
    download: Result<(), i32>,
}

pub struct Context {
    _object: Owned,
    _device: Option<Owned>,
    threads: i32,
    ready: VecDeque<(Result<FrameInfo, Status>, Result<(), i32>)>,
    draining: bool,
}

pub struct Device {
    _object: Owned,
}

pub struct FakeHost {
    pub live: Live,
    pub at_end: bool,
    pub speed: i32,
    pub low_latency: bool,
    pub next_pts: i64,
    pub has_stream: bool,
    pub kind: CodecKind,
    pub time_base: Rational,
    pub alpha: bool,
    pub side_data: Vec<SideData>,
    /// `None`: no codec at all.
    pub codec: Option<&'static str>,
    pub by_name: bool,
    pub hw_configs: Vec<HwConfig>,
    /// Which of `HW_PRIORITY` exist here.
    pub devices: Vec<usize>,
    /// Frames the codec holds back until it is drained.
    pub delay: usize,
    /// A step of opening that fails.
    pub fails: Option<&'static str>,
    pub threads: i32,

    pub recycled: usize,
    /// In order: devices tried, settings made and warnings given.
    pub events: Vec<String>,
    pub frames_made: u32,
    pub packets_made: u32,
}

impl Default for FakeHost {
    fn default() -> Self {
        Self {
            live: Live::default(),
            at_end: false,
            speed: 100,
            low_latency: false,
            next_pts: 0,
            has_stream: true,
            kind: CodecKind::Other,
            time_base: Rational { num: 1, den: 1000 },
            alpha: false,
            side_data: Vec::new(),
            codec: Some("native"),
            by_name: true,
            hw_configs: Vec::new(),
            devices: Vec::new(),
            delay: 0,
            fails: None,
            threads: 1,
            recycled: 0,
            events: Vec::new(),
            frames_made: 0,
            packets_made: 0,
        }
    }
}

impl FakeHost {
    pub fn packet(&self, spec: Spec) -> Packet {
        Packet {
            _object: self.live.add("packet"),
            size: spec.size,
            data: Some((Rc::new(spec), self.live.add("packet data"))),
            key: None,
        }
    }

    fn event(&mut self, event: impl Into<String>) {
        self.events.push(event.into());
    }

    fn fails(&self, step: &str) -> bool {
        self.fails == Some(step)
    }
}

impl Host for FakeHost {
    type Stream = ();
    type Codec = &'static str;
    type FrameRef = u32;
    type Context = Context;
    type Device = Device;
    type Packet = Packet;
    type Frame = Frame;

    fn at_end(&mut self) -> bool {
        self.at_end
    }
    fn speed(&mut self) -> i32 {
        self.speed
    }
    fn low_latency(&mut self) -> bool {
        self.low_latency
    }
    fn publish_next_pts(&mut self, next_pts: i64) {
        self.next_pts = next_pts;
    }
    fn next_pts(&mut self) -> i64 {
        self.next_pts
    }
    fn recycle(&mut self, _packet: Packet) {
        self.recycled += 1;
    }

    fn find_stream(&mut self, _audio: bool) -> Option<()> {
        self.has_stream.then_some(())
    }
    fn codec_kind(&mut self, (): ()) -> CodecKind {
        self.kind
    }
    fn time_base(&mut self, (): ()) -> Rational {
        self.time_base
    }
    fn has_alpha(&mut self, (): ()) -> bool {
        self.alpha
    }
    fn side_data(&mut self, (): (), index: i32) -> Option<SideData> {
        self.side_data.get(index as usize).copied()
    }
    fn find_codec(&mut self, (): ()) -> Option<&'static str> {
        self.codec
    }
    fn find_codec_by_name(&mut self, name: &CStr) -> Option<&'static str> {
        self.event(format!("codec {}", name.to_str().unwrap()));
        self.by_name.then_some("libvpx")
    }
    fn is_libvpx(&mut self, codec: &'static str) -> bool {
        codec == "libvpx"
    }
    fn hw_config(&mut self, _codec: &'static str, index: i32) -> Option<HwConfig> {
        self.hw_configs.get(index as usize).copied()
    }
    fn open_device(&mut self, priority: usize) -> Option<Device> {
        self.event(format!("device {priority}"));
        self.devices.contains(&priority).then(|| Device {
            _object: self.live.add("device"),
        })
    }

    fn new_context(&mut self, _codec: &'static str) -> Option<Context> {
        if self.fails("context") {
            return None;
        }
        Some(Context {
            _object: self.live.add("context"),
            _device: None,
            threads: self.threads,
            ready: VecDeque::new(),
            draining: false,
        })
    }
    fn set_parameters(&mut self, _context: &mut Context, (): ()) -> Result<(), i32> {
        if self.fails("parameters") {
            return Err(-22);
        }
        Ok(())
    }
    fn copy_opaque(&mut self, _context: &mut Context) {
        self.event("copy opaque");
    }
    fn use_device(&mut self, context: &mut Context, _device: &Device) {
        context._device = Some(self.live.add("device"));
    }
    fn threads(&mut self, context: &Context) -> i32 {
        context.threads
    }
    fn auto_threads(&mut self, context: &mut Context) {
        context.threads = 0;
        self.event("auto threads");
    }
    fn low_delay(&mut self, _context: &mut Context) {
        self.event("low delay");
    }
    fn open(&mut self, context: &mut Context, _codec: &'static str) -> Result<(), i32> {
        if self.fails("open") || (self.fails("open with device") && context._device.is_some()) {
            return Err(-13);
        }
        Ok(())
    }
    fn flush(&mut self, context: &mut Context) {
        context.ready.clear();
        context.draining = false;
    }
    fn context_time_base(&mut self, _context: &Context) -> Rational {
        Rational { num: 1, den: 25 }
    }
    fn send(&mut self, context: &mut Context, packet: &Packet) -> Status {
        if context.draining {
            return Status::End;
        }
        let Some((spec, _)) = &packet.data else {
            context.draining = true;
            return Status::Done;
        };
        if spec.send == Status::Done {
            let frames = spec.frames.iter().map(|&frame| (frame, spec.download));
            context.ready.extend(frames);
        }
        spec.send
    }
    fn receive(&mut self, context: &mut Context, frame: &mut Frame) -> Status {
        frame.data = None;
        let held = if context.draining { 0 } else { self.delay };
        if context.ready.len() <= held {
            return if context.draining {
                Status::End
            } else {
                Status::Again
            };
        }
        match context.ready.pop_front().unwrap() {
            (Ok(info), download) => {
                frame.data = Some((info, self.live.add("frame data")));
                frame.download = download;
                Status::Done
            }
            (Err(status), _) => status,
        }
    }

    fn new_packet(&mut self) -> Option<Packet> {
        self.packets_made += 1;
        if self.fails(["packet 1", "packet 2"][self.packets_made as usize - 1]) {
            return None;
        }
        Some(Packet {
            _object: self.live.add("packet"),
            data: None,
            size: 0,
            key: None,
        })
    }
    fn unref_packet(&mut self, packet: &mut Packet) {
        packet.data = None;
        packet.size = 0;
    }
    fn share_packet(&mut self, to: &mut Packet, from: &Packet) {
        assert!(to.data.is_none(), "overwrites data that is still in use");
        let (spec, _) = from.data.as_ref().unwrap();
        to.data = Some((spec.clone(), self.live.add("packet data")));
        to.size = from.size;
    }
    fn packet_size(&mut self, packet: &Packet) -> i32 {
        packet.size
    }
    fn advance_packet(&mut self, packet: &mut Packet, size: i32) {
        packet.size -= size;
    }
    fn end_packet(&mut self, packet: &mut Packet) {
        assert!(packet.data.is_none(), "drops data that is still in use");
    }
    fn tag_key(&mut self, packet: &mut Packet) {
        let key = packet.data.as_ref().unwrap().0.key;
        packet.key = Some(key);
        self.event(format!("tag {key}"));
    }

    fn new_frame(&mut self) -> Option<Frame> {
        self.frames_made += 1;
        if self.fails(["frame 1", "frame 2"][self.frames_made as usize - 1]) {
            return None;
        }
        Some(Frame {
            _object: self.live.add("frame"),
            id: self.frames_made,
            data: None,
            download: Ok(()),
        })
    }
    fn unref_frame(&mut self, frame: &mut Frame) {
        frame.data = None;
    }
    fn frame_info(&mut self, frame: &Frame) -> FrameInfo {
        frame.data.as_ref().unwrap().0
    }
    fn frame_ref(&mut self, frame: &Frame) -> u32 {
        frame.id
    }
    fn download(&mut self, to: &mut Frame, from: &Frame) -> Result<(), i32> {
        assert!(to.data.is_none(), "overwrites data that is still in use");
        from.download?;
        let info = FrameInfo {
            format: MEMORY,
            ..from.data.as_ref().unwrap().0
        };
        to.data = Some((info, self.live.add("frame data")));
        Ok(())
    }

    /// Rounds to nearest, for positive values.
    fn rescale(&mut self, value: i64, from: Rational, to: Rational) -> i64 {
        assert_ne!(value, NO_PTS);
        let numerator = i128::from(value) * i128::from(from.num) * i128::from(to.den);
        let denominator = i128::from(from.den) * i128::from(to.num);
        ((numerator + denominator / 2) / denominator) as i64
    }
    fn warn(&mut self, audio: bool, warning: Warning) {
        self.event(format!("warn audio={audio} {warning:?}"));
    }
}

impl Frame {
    pub fn info(&self) -> Option<FrameInfo> {
        self.data.as_ref().map(|(info, _)| *info)
    }
}
