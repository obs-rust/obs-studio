//! A [`Host`] whose muxer writes each payload as it is, whose disk is memory,
//! and which counts what is still alive.

use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString};
use std::io;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use obs_mux_helper::args::{Audio, Video};
use obs_mux_helper::host::{
    Buffer, Container, File, Host, INVALID_ARGUMENT, Log, Output, OutputError, Packet, Setting,
    StreamError,
};
use obs_mux_helper::queue::Queue;
use obs_mux_helper::uploads::Uploads;
use obs_mux_protocol::message::{PacketInfo, PacketType};

/// What to break.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fault {
    #[default]
    None,
    NoMuxer,
    OutputFails,
    CreateFails,
    SpawnFails,
    SetWriterFails,
    NetworkFails,
    SettingsFail,
    HeaderFails(i32),
    /// The packet with this number, from 0, gives this result.
    Packet(usize, Option<i32>),
    PanicInPacket(usize),
    PanicInTrailer,
    /// The trailer of the output with this number, from 1, gives this result.
    Trailer(usize, i32),
    /// The uploads from this number on, from 0, fail. Each packet is one, and
    /// so is the trailer.
    Uploads(usize),
    /// Writing the held packets gives this result.
    Held(i32),
    /// The disk write with this number fails or panics.
    Disk(usize),
    PanicInDisk(usize),
    /// The C library's buffer cannot be written.
    Flush,
    /// The last data cannot be written: closing the file with this number,
    /// from 1, fails.
    Close(usize),
}

#[derive(Default)]
pub struct Messages {
    pub printed: Mutex<Vec<u8>>,
    pub errors: Mutex<Vec<u8>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Log for Messages {
    fn print(&self, text: &[u8]) {
        lock(&self.printed).extend_from_slice(text);
    }

    fn error(&self, text: &[u8]) {
        lock(&self.errors).extend_from_slice(text);
    }
}

/// A file on the stand-in disk.
#[derive(Default)]
pub struct Disk {
    pub name: CString,
    pub data: Mutex<Vec<u8>>,
    pub closed: AtomicUsize,
    writes: AtomicUsize,
    flushed: AtomicUsize,
}

impl Disk {
    pub fn text(&self) -> String {
        String::from_utf8(lock(&self.data).clone()).unwrap()
    }

    /// How much of the file another reader of it sees.
    pub fn flushed(&self) -> usize {
        self.flushed.load(Ordering::SeqCst)
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst) == 1
    }
}

pub struct Handle {
    disk: Arc<Disk>,
    number: usize,
    position: usize,
    fault: Fault,
}

impl File for Handle {
    fn seek(&mut self, offset: u64) {
        self.position = usize::try_from(offset).unwrap();
    }

    fn write(&mut self, data: &[u8]) -> Result<(), Vec<u8>> {
        let number = self.disk.writes.fetch_add(1, Ordering::SeqCst);
        if self.fault == Fault::Disk(number) {
            return Err(b"No space left on device".to_vec());
        }
        assert_ne!(self.fault, Fault::PanicInDisk(number), "planted");
        let mut file = lock(&self.disk.data);
        let end = self.position + data.len();
        let size = file.len().max(end);
        file.resize(size, b'.');
        file[self.position..end].copy_from_slice(data);
        self.position = end;
        Ok(())
    }

    fn close(self) -> Result<(), Vec<u8>> {
        if self.fault == Fault::Close(self.number) {
            return Err(b"No space left on device".to_vec());
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Vec<u8>> {
        if self.fault == Fault::Flush {
            return Err(b"No space left on device".to_vec());
        }
        let size = lock(&self.disk.data).len();
        self.disk.flushed.store(size, Ordering::SeqCst);
        Ok(())
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.disk.closed.fetch_add(1, Ordering::SeqCst);
    }
}

/// What the stand-in saw.
#[derive(Default)]
pub struct Seen {
    pub outputs_alive: Cell<usize>,
    pub outputs_made: Cell<usize>,
    pub containers: RefCell<Vec<Container>>,
    pub network_inits: Cell<usize>,
    pub uploads: Cell<usize>,
    pub keys: RefCell<Vec<CString>>,
    pub videos: RefCell<Vec<(Video, Vec<u8>)>>,
    pub audios: RefCell<Vec<(CString, Audio, Vec<u8>)>>,
    pub packets: RefCell<Vec<Packet>>,
    pub buffers: RefCell<Vec<usize>>,
    pub disks: RefCell<Vec<Arc<Disk>>>,
}

#[derive(Default)]
pub struct StandIn {
    pub fault: Fault,
    /// `AVFMT_NOFILE`.
    pub no_file: bool,
    /// Tracks the container refuses.
    pub no_video: Option<StreamError>,
    pub no_audio: Option<StreamError>,
    /// FFmpeg keeps the buffers of these packets.
    pub holds: Vec<usize>,
    pub messages: Arc<Messages>,
    pub seen: Rc<Seen>,
}

impl StandIn {
    pub fn with(fault: Fault) -> Self {
        Self {
            fault,
            ..Self::default()
        }
    }

    pub fn errors(&self) -> String {
        String::from_utf8(lock(&self.messages.errors).clone()).unwrap()
    }

    pub fn printed(&self) -> String {
        String::from_utf8(lock(&self.messages.printed).clone()).unwrap()
    }

    pub fn disk(&self, index: usize) -> Arc<Disk> {
        Arc::clone(&self.seen.disks.borrow()[index])
    }

    /// Every output is freed and every file closed exactly once.
    #[track_caller]
    pub fn assert_nothing_left(&self) {
        assert_eq!(self.seen.outputs_alive.get(), 0, "an output is not freed");
        for disk in self.seen.disks.borrow().iter() {
            assert!(disk.is_closed(), "{:?} is not closed", disk.name);
        }
    }
}

pub struct Shared(Arc<Vec<u8>>);

impl Shared {
    /// As `av_buffer_ref()`.
    pub fn reference(&self) -> Arc<Vec<u8>> {
        Arc::clone(&self.0)
    }
}

impl Buffer for Shared {
    fn size(&self) -> usize {
        self.0.len()
    }

    fn bytes(&mut self) -> Option<&mut [u8]> {
        Arc::get_mut(&mut self.0).map(Vec::as_mut_slice)
    }
}

pub struct Muxer {
    fault: Fault,
    number: usize,
    no_file: bool,
    no_video: Option<StreamError>,
    no_audio: Option<StreamError>,
    holds: Vec<usize>,
    held: Vec<Arc<Vec<u8>>>,
    streams: i32,
    queue: Option<Arc<Queue>>,
    uploads: Option<Arc<Uploads>>,
    seen: Rc<Seen>,
}

impl Muxer {
    fn upload(&self) {
        let Some(uploads) = &self.uploads else {
            return;
        };
        let number = self.seen.uploads.get();
        self.seen.uploads.set(number + 1);
        uploads.put(|_| match self.fault {
            Fault::Uploads(first) if number >= first => Err(b"planted".to_vec()),
            _ => Ok(()),
        });
    }

    fn write(&self, data: &[u8]) -> i32 {
        match &self.queue {
            Some(queue) if !queue.write(data) => -1,
            _ => 0,
        }
    }

    fn add(&mut self) -> i32 {
        self.streams += 1;
        self.streams - 1
    }
}

impl Output for Muxer {
    type Buffer = Shared;

    fn needs_file(&self) -> bool {
        !self.no_file
    }

    fn add_video(&mut self, video: &Video, extradata: &[u8]) -> Result<i32, StreamError> {
        let seen = (video.clone(), extradata.to_vec());
        self.seen.videos.borrow_mut().push(seen);
        self.no_video.map_or_else(|| Ok(self.add()), Err)
    }

    fn add_audio(
        &mut self,
        codec: &CStr,
        audio: &Audio,
        extradata: &[u8],
    ) -> Result<i32, StreamError> {
        let seen = (codec.to_owned(), audio.clone(), extradata.to_vec());
        self.seen.audios.borrow_mut().push(seen);
        self.no_audio.map_or_else(|| Ok(self.add()), Err)
    }

    fn write_to(&mut self, queue: &Arc<Queue>) -> bool {
        self.queue = Some(Arc::clone(queue));
        self.fault != Fault::SetWriterFails
    }

    fn open_network(&mut self, _url: &CStr) -> Result<(), i32> {
        if self.fault == Fault::NetworkFails {
            Err(-111)
        } else {
            Ok(())
        }
    }

    fn upload_to(&mut self, uploads: &Arc<Uploads>) {
        self.uploads = Some(Arc::clone(uploads));
    }

    fn parse_settings(&mut self, settings: &CStr) -> Result<Vec<Setting>, i32> {
        if self.fault == Fault::SettingsFail {
            return Err(INVALID_ARGUMENT);
        }
        let text = settings.to_str().unwrap();
        let entry = |entry: &str| {
            let (key, value) = entry.split_once('=').unwrap();
            (key.into(), value.into())
        };
        Ok(text.split_whitespace().map(entry).collect())
    }

    fn write_header(&mut self) -> i32 {
        match self.fault {
            Fault::HeaderFails(error) => error,
            _ => self.write(b"[head]"),
        }
    }

    fn write_packet(&mut self, buffer: &Shared, packet: &Packet) -> Option<i32> {
        let number = self.seen.packets.borrow().len();
        self.seen.packets.borrow_mut().push(*packet);
        self.seen.buffers.borrow_mut().push(buffer.size());
        assert_ne!(self.fault, Fault::PanicInPacket(number), "planted");
        if let Fault::Packet(at, result) = self.fault
            && at == number
        {
            return result;
        }
        self.upload();
        if self.holds.contains(&number) {
            self.held.push(Arc::clone(&buffer.0));
        }
        let size = usize::try_from(packet.size).unwrap();
        assert!(buffer.0[size..size + 64].iter().all(|byte| *byte == 0));
        Some(self.write(&buffer.0[..size]))
    }

    fn write_held(&mut self) -> i32 {
        match self.fault {
            Fault::Held(error) => error,
            _ => 0,
        }
    }

    fn write_trailer(&mut self) -> i32 {
        assert_ne!(self.fault, Fault::PanicInTrailer, "planted");
        self.upload();
        let result = self.write(b"[tail]");
        match self.fault {
            Fault::Trailer(number, error) if number == self.number => error,
            _ => result,
        }
    }
}

impl Drop for Muxer {
    fn drop(&mut self) {
        let alive = &self.seen.outputs_alive;
        alive.set(alive.get() - 1);
    }
}

impl Host for StandIn {
    type Output = Muxer;
    type Buffer = Shared;
    type File = Handle;

    fn log(&self) -> Arc<dyn Log> {
        Arc::clone(&self.messages) as Arc<dyn Log>
    }

    fn hide_stream_key(&self, key: &CStr) {
        self.seen.keys.borrow_mut().push(key.to_owned());
    }

    fn network_init(&self) {
        self.seen
            .network_inits
            .set(self.seen.network_inits.get() + 1);
    }

    fn output(&self, container: Container, _file: &CStr) -> Result<Muxer, OutputError> {
        self.seen.containers.borrow_mut().push(container);
        match self.fault {
            Fault::NoMuxer => return Err(OutputError::NoMuxer),
            Fault::OutputFails => return Err(OutputError::Failed(-12)),
            _ => {}
        }
        for count in [&self.seen.outputs_alive, &self.seen.outputs_made] {
            count.set(count.get() + 1);
        }
        Ok(Muxer {
            fault: self.fault,
            number: self.seen.outputs_made.get(),
            no_file: self.no_file,
            no_video: self.no_video,
            no_audio: self.no_audio,
            holds: self.holds.clone(),
            held: Vec::new(),
            streams: 0,
            queue: None,
            uploads: None,
            seen: Rc::clone(&self.seen),
        })
    }

    fn create(&self, path: &CStr) -> Result<Handle, Vec<u8>> {
        let missing = path.to_bytes().starts_with(b"/missing/");
        if self.fault == Fault::CreateFails || missing {
            return Err(b"No such file or directory".to_vec());
        }
        let disk = Arc::new(Disk {
            name: path.to_owned(),
            ..Disk::default()
        });
        self.seen.disks.borrow_mut().push(Arc::clone(&disk));
        Ok(Handle {
            disk,
            number: self.seen.disks.borrow().len(),
            position: 0,
            fault: self.fault,
        })
    }

    fn buffer(&self, size: usize) -> Option<Shared> {
        Some(Shared(Arc::new(vec![0; size])))
    }

    fn error_text(&self, error: i32) -> Vec<u8> {
        format!("error {error}").into_bytes()
    }

    fn spawn(&self, body: Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>> {
        if self.fault == Fault::SpawnFails {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        std::thread::Builder::new().spawn(body)
    }
}

/// `arguments("a b")` is the command line `helper a b`.
pub fn arguments(text: &str) -> Vec<CString> {
    core::iter::once("helper")
        .chain(text.split(' '))
        .map(|text| CString::new(text).unwrap())
        .collect()
}

/// One audio track to `out.mkv`.
pub const AUDIO: &str = "out.mkv 0 1 pcm a 128 48000 1024 0 2";
/// One video and two audio tracks.
pub const VIDEO: &str = "out.mkv 1 2 h264 6000 640 480 1 2 3 4 5 0 30000 1001 0 aac a 128 48000 1024 7 2 b 96 44100 1024 0 1";

/// One message of the pipe.
pub fn message(kind: PacketType, index: u32, pts: i64, payload: &[u8]) -> Vec<u8> {
    let info = PacketInfo {
        pts,
        dts: pts - 1001,
        size: u32::try_from(payload.len()).unwrap(),
        index,
        kind,
        keyframe: pts == 0,
    };
    [&info.encode()[..], payload].concat()
}

pub fn audio(payload: &str) -> Vec<u8> {
    message(PacketType::Audio, 0, 0, payload.as_bytes())
}
