//! FFmpeg and the C library behind [`obs_mux_helper::host`], through the
//! private C adapter `plugins/obs-ffmpeg/ffmpeg-mux/mux-ffmpeg.h`, and the
//! entry point the C host files call.
//!
//! FFmpeg calls back into Rust for writes and seeks. A panic there is caught
//! and becomes a write error, so none crosses C.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{NonNull, null, null_mut};
use std::ffi::CString;
use std::io::BufReader;
use std::mem::ManuallyDrop;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use obs_mux_helper::args::{Audio, Video};
use obs_mux_helper::host::{
    Buffer, Container, File, Host, Log, Output, OutputError, Packet, Setting, StreamError,
};
use obs_mux_helper::queue::Queue;
use obs_mux_helper::run::{ERROR, run};
use obs_mux_helper::uploads::Uploads;

type Raw = *mut c_void;

/// `struct obs_mux_video`.
#[repr(C)]
struct RawVideo {
    codec: *const c_char,
    bit_rate: i32,
    width: i32,
    height: i32,
    color_primaries: i32,
    color_trc: i32,
    colorspace: i32,
    color_range: i32,
    chroma_sample_location: i32,
    max_luminance: i32,
    fps_num: i32,
    fps_den: i32,
    codec_tag: i32,
}

/// `struct obs_mux_audio`.
#[repr(C)]
struct RawAudio {
    codec: *const c_char,
    name: *const c_char,
    bit_rate: i32,
    sample_rate: i32,
    frame_size: i32,
    initial_padding: i32,
    channels: i32,
}

/// `struct obs_mux_packet`.
#[repr(C)]
struct RawPacket {
    pts: i64,
    dts: i64,
    stream: i32,
    size: i32,
    time_base_num: i32,
    time_base_den: i32,
    keyframe: bool,
}

/// `struct obs_mux_file`.
#[repr(C)]
struct RawFile {
    url: *const c_char,
    method: *const c_char,
    user_agent: *const c_char,
    data: *const u8,
    size: usize,
}

const NO_MUXER: c_int = 1;
const NO_PACKET: c_int = 1;
const NO_DESCRIPTOR: c_int = -1;
const NO_ENCODER: c_int = -2;

type WriteFn = unsafe extern "C" fn(Raw, *const u8, c_int) -> c_int;
type SeekFn = unsafe extern "C" fn(Raw, i64, c_int) -> i64;
type SyncFn = unsafe extern "C" fn(Raw) -> bool;
type UploadFn = unsafe extern "C" fn(Raw, *const RawFile);

unsafe extern "C" {
    fn obs_mux_stdio_init();
    fn obs_mux_print(error: bool, text: *const c_char, size: usize);
    fn obs_mux_error_text(error: c_int, text: *mut c_char, size: usize);
    fn obs_mux_log_init(stream_key: *const c_char);
    fn obs_mux_network_init();
    fn obs_mux_output_new(mpegts: bool, file: *const c_char, output: *mut Raw) -> c_int;
    fn obs_mux_output_free(output: Raw, network: bool);
    fn obs_mux_output_needs_file(output: Raw) -> bool;
    fn obs_mux_output_add_video(
        output: Raw,
        video: *const RawVideo,
        extradata: *const u8,
        size: c_int,
    ) -> c_int;
    fn obs_mux_output_add_audio(
        output: Raw,
        audio: *const RawAudio,
        extradata: *const u8,
        size: c_int,
    ) -> c_int;
    fn obs_mux_output_set_writer(
        output: Raw,
        opaque: Raw,
        write: WriteFn,
        seek: SeekFn,
        sync: SyncFn,
    ) -> bool;
    fn obs_mux_output_set_uploader(output: Raw, opaque: Raw, upload: UploadFn);
    fn obs_mux_http_new() -> Raw;
    fn obs_mux_http_free(http: Raw);
    fn obs_mux_http_send(
        http: Raw,
        file: *const RawFile,
        limit_ms: i32,
        reason: *mut c_char,
        reason_size: usize,
    ) -> bool;
    fn obs_mux_output_open_network(output: Raw, url: *const c_char) -> c_int;
    fn obs_mux_output_write_header(output: Raw, settings: Raw) -> c_int;
    fn obs_mux_output_write_packet(output: Raw, buffer: Raw, packet: *const RawPacket) -> c_int;
    fn obs_mux_output_write_held(output: Raw) -> c_int;
    fn obs_mux_output_write_trailer(output: Raw) -> c_int;
    fn obs_mux_settings_parse(text: *const c_char, settings: *mut Raw) -> c_int;
    fn obs_mux_settings_next(
        settings: Raw,
        previous: *const c_void,
        key: *mut *const c_char,
        value: *mut *const c_char,
    ) -> *const c_void;
    fn obs_mux_settings_free(settings: Raw);
    fn obs_mux_buffer_new(size: usize) -> Raw;
    fn obs_mux_buffer_free(buffer: Raw);
    fn obs_mux_buffer_size(buffer: Raw) -> usize;
    fn obs_mux_buffer_data(buffer: Raw) -> *mut u8;
    fn obs_mux_file_create(path: *const c_char, reason: *mut c_char, size: usize) -> Raw;
    fn obs_mux_file_seek(file: Raw, offset: i64);
    fn obs_mux_file_write(
        file: Raw,
        data: *const u8,
        size: usize,
        reason: *mut c_char,
        reason_size: usize,
    ) -> bool;
    fn obs_mux_file_flush(file: Raw, reason: *mut c_char, reason_size: usize) -> bool;
    fn obs_mux_file_close(file: Raw, reason: *mut c_char, reason_size: usize) -> bool;
}

/// A text the C writes into a buffer of ours.
struct Text([u8; 256]);

impl Text {
    const fn new() -> Self {
        Self([0; 256])
    }

    fn pointer(&mut self) -> *mut c_char {
        self.0.as_mut_ptr().cast()
    }

    const fn size(&self) -> usize {
        self.0.len()
    }

    fn into_bytes(self) -> Vec<u8> {
        CStr::from_bytes_until_nul(&self.0)
            .map_or_else(|_| Vec::new(), |text| text.to_bytes().to_vec())
    }
}

/// The process's stdout and stderr.
struct Stdio;

impl Log for Stdio {
    fn print(&self, text: &[u8]) {
        // SAFETY: `text` is readable for its length.
        unsafe { obs_mux_print(false, text.as_ptr().cast(), text.len()) }
    }

    fn error(&self, text: &[u8]) {
        // SAFETY: `text` is readable for its length.
        unsafe { obs_mux_print(true, text.as_ptr().cast(), text.len()) }
    }
}

/// A `FILE *`.
pub struct CFile(NonNull<c_void>);

// SAFETY: a FILE may be used from any thread, and this value is its only user.
unsafe impl Send for CFile {}

impl File for CFile {
    fn seek(&mut self, offset: u64) {
        if let Ok(offset) = i64::try_from(offset) {
            // SAFETY: the file is open until this value is dropped.
            unsafe { obs_mux_file_seek(self.0.as_ptr(), offset) }
        }
    }

    fn write(&mut self, data: &[u8]) -> Result<(), Vec<u8>> {
        if data.is_empty() {
            return Ok(());
        }
        let mut reason = Text::new();
        let size = reason.size();
        // SAFETY: the file is open, `data` is readable and `reason` writable
        // for the given sizes.
        let written = unsafe {
            obs_mux_file_write(
                self.0.as_ptr(),
                data.as_ptr(),
                data.len(),
                reason.pointer(),
                size,
            )
        };
        if written {
            Ok(())
        } else {
            Err(reason.into_bytes())
        }
    }

    fn close(self) -> Result<(), Vec<u8>> {
        ManuallyDrop::new(self).close_once()
    }

    fn flush(&mut self) -> Result<(), Vec<u8>> {
        let mut reason = Text::new();
        let size = reason.size();
        // SAFETY: the file is open and `reason` writable for its size.
        let flushed = unsafe { obs_mux_file_flush(self.0.as_ptr(), reason.pointer(), size) };
        flushed.then_some(()).ok_or_else(|| reason.into_bytes())
    }
}

impl CFile {
    /// Only for `close` and `drop`: the file is gone afterwards.
    fn close_once(&mut self) -> Result<(), Vec<u8>> {
        let mut reason = Text::new();
        let size = reason.size();
        // SAFETY: the file is open, nothing uses it afterwards, and `reason`
        // is writable for its size.
        let closed = unsafe { obs_mux_file_close(self.0.as_ptr(), reason.pointer(), size) };
        closed.then_some(()).ok_or_else(|| reason.into_bytes())
    }
}

impl Drop for CFile {
    fn drop(&mut self) {
        // Only after an error that is already reported.
        let _ = self.close_once();
    }
}

/// An `AVBufferRef`.
pub struct AvBuffer(NonNull<c_void>);

impl Buffer for AvBuffer {
    fn size(&self) -> usize {
        // SAFETY: the reference is valid until this value is dropped.
        unsafe { obs_mux_buffer_size(self.0.as_ptr()) }
    }

    fn bytes(&mut self) -> Option<&mut [u8]> {
        let size = self.size();
        // SAFETY: as in `size`.
        let data = unsafe { obs_mux_buffer_data(self.0.as_ptr()) };
        // SAFETY: the data is `size` initialized bytes (it came from
        // calloc()), and with no second reference nothing else reads or
        // writes it while `self` is borrowed.
        (!data.is_null()).then(|| unsafe { core::slice::from_raw_parts_mut(data, size) })
    }
}

impl Drop for AvBuffer {
    fn drop(&mut self) {
        // SAFETY: this value owns the reference, and this is its end.
        unsafe { obs_mux_buffer_free(self.0.as_ptr()) }
    }
}

/// An `AVDictionary` that may be empty (NULL).
struct Settings(Raw);

impl Settings {
    const fn empty() -> Self {
        Self(null_mut())
    }

    fn take(&mut self) -> Raw {
        core::mem::replace(&mut self.0, null_mut())
    }
}

impl Drop for Settings {
    fn drop(&mut self) {
        // SAFETY: this value owns the dictionary; NULL is allowed.
        unsafe { obs_mux_settings_free(self.0) }
    }
}

/// An `AVFormatContext`.
pub struct AvOutput {
    raw: NonNull<c_void>,
    network: bool,
    settings: Settings,
    /// Keeps the callbacks' pointer valid as long as the context.
    queue: Option<Arc<Queue>>,
    /// The same for an HLS stream.
    uploader: Option<Rc<Uploader>>,
}

unsafe extern "C" fn write_queue(opaque: Raw, data: *const u8, size: c_int) -> c_int {
    let Ok(length) = usize::try_from(size) else {
        return -1;
    };
    // SAFETY: `opaque` is the queue `write_to` gave, alive in `AvOutput::queue`.
    let queue = unsafe { &*opaque.cast_const().cast::<Queue>() };
    let written = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: FFmpeg passes `size` readable bytes, and `from_raw_parts`
        // is not reached with a NULL pointer.
        length == 0 || queue.write(unsafe { core::slice::from_raw_parts(data, length) })
    }));
    match written {
        Ok(true) => size,
        Ok(false) => -1,
        Err(_) => {
            let _ = catch_unwind(AssertUnwindSafe(|| queue.fail()));
            -1
        }
    }
}

unsafe extern "C" fn seek_queue(opaque: Raw, offset: i64, whence: c_int) -> i64 {
    // SAFETY: as in `write_queue`.
    let queue = unsafe { &*opaque.cast_const().cast::<Queue>() };
    match catch_unwind(AssertUnwindSafe(|| queue.seek(offset, whence))) {
        Ok(position) => position.unwrap_or(-1),
        Err(_) => {
            let _ = catch_unwind(AssertUnwindSafe(|| queue.fail()));
            -1
        }
    }
}

unsafe extern "C" fn sync_queue(opaque: Raw) -> bool {
    // SAFETY: as in `write_queue`.
    let queue = unsafe { &*opaque.cast_const().cast::<Queue>() };
    catch_unwind(AssertUnwindSafe(|| queue.sync())).unwrap_or(false)
}

/// The connection to the server. It stays open between files: a new one for
/// each takes too long when the server is far away.
struct Http(NonNull<c_void>);

impl Http {
    fn new() -> Option<Self> {
        // SAFETY: no requirements.
        NonNull::new(unsafe { obs_mux_http_new() }).map(Self)
    }

    /// # Safety
    ///
    /// `file` has valid C strings, and `size` readable bytes of data.
    unsafe fn send(&self, file: *const RawFile, limit: Duration) -> Result<(), Vec<u8>> {
        let limit = i32::try_from(limit.as_millis()).unwrap_or(i32::MAX);
        let mut reason = Text::new();
        let size = reason.size();
        // SAFETY: the handle is valid until this value is dropped, `file` is
        // the caller's guarantee, and `reason` is writable for its size.
        let sent =
            unsafe { obs_mux_http_send(self.0.as_ptr(), file, limit, reason.pointer(), size) };
        sent.then_some(()).ok_or_else(|| reason.into_bytes())
    }
}

impl Drop for Http {
    fn drop(&mut self) {
        // SAFETY: this value owns the handle, and this is its end.
        unsafe { obs_mux_http_free(self.0.as_ptr()) }
    }
}

/// What the upload callback needs. Only the thread that muxes uses it.
struct Uploader {
    uploads: Arc<Uploads>,
    http: Option<Http>,
}

unsafe extern "C" fn upload(opaque: Raw, file: *const RawFile) {
    // SAFETY: `opaque` is the uploader `upload_to` gave, alive in
    // `AvOutput::uploader`.
    let uploader = unsafe { &*opaque.cast_const().cast::<Uploader>() };
    // `put` catches a panic of the closure; this is for its own.
    let _ = catch_unwind(AssertUnwindSafe(|| {
        uploader.uploads.put(|limit| match &uploader.http {
            // SAFETY: the adapter passes a valid file.
            Some(http) => unsafe { http.send(file, limit) },
            None => Err(b"out of memory".to_vec()),
        });
    }));
}

/// The result of a function that adds a stream.
fn stream(result: c_int) -> Result<i32, StreamError> {
    match result {
        NO_DESCRIPTOR => Err(StreamError::NoDescriptor),
        NO_ENCODER => Err(StreamError::NoEncoder),
        ..0 => Err(StreamError::NoStream),
        index => Ok(index),
    }
}

/// Extradata's pointer and size. The protocol limits the size to an `int`.
fn extradata(data: &[u8]) -> (*const u8, c_int) {
    c_int::try_from(data.len()).map_or((null(), 0), |size| (data.as_ptr(), size))
}

impl Output for AvOutput {
    type Buffer = AvBuffer;

    fn needs_file(&self) -> bool {
        // SAFETY: the context is valid until this value is dropped.
        unsafe { obs_mux_output_needs_file(self.raw.as_ptr()) }
    }

    fn add_video(&mut self, video: &Video, data: &[u8]) -> Result<i32, StreamError> {
        let raw = RawVideo {
            codec: video.codec.as_ptr(),
            bit_rate: video.bit_rate,
            width: video.width,
            height: video.height,
            color_primaries: video.color_primaries,
            color_trc: video.color_trc,
            colorspace: video.colorspace,
            color_range: video.color_range,
            chroma_sample_location: video.chroma_sample_location,
            max_luminance: video.max_luminance,
            fps_num: video.fps_num,
            fps_den: video.fps_den,
            codec_tag: video.codec_tag,
        };
        let (data, size) = extradata(data);
        // SAFETY: the pointers are valid for the call, `data` for `size` bytes.
        stream(unsafe { obs_mux_output_add_video(self.raw.as_ptr(), &raw, data, size) })
    }

    fn add_audio(&mut self, codec: &CStr, audio: &Audio, data: &[u8]) -> Result<i32, StreamError> {
        let raw = RawAudio {
            codec: codec.as_ptr(),
            name: audio.name.as_ptr(),
            bit_rate: audio.bit_rate,
            sample_rate: audio.sample_rate,
            frame_size: audio.frame_size,
            initial_padding: audio.initial_padding,
            channels: audio.channels,
        };
        let (data, size) = extradata(data);
        // SAFETY: the pointers are valid for the call, `data` for `size` bytes.
        stream(unsafe { obs_mux_output_add_audio(self.raw.as_ptr(), &raw, data, size) })
    }

    fn write_to(&mut self, queue: &Arc<Queue>) -> bool {
        let opaque = Arc::as_ptr(queue).cast_mut().cast();
        self.queue = Some(Arc::clone(queue));
        // SAFETY: `opaque` stays valid while `self.queue` holds it, which is
        // as long as the context, and the callbacks only take a `&Queue`.
        unsafe {
            obs_mux_output_set_writer(
                self.raw.as_ptr(),
                opaque,
                write_queue,
                seek_queue,
                sync_queue,
            )
        }
    }

    fn open_network(&mut self, url: &CStr) -> Result<(), i32> {
        self.network = true;
        // SAFETY: the context and `url` are valid.
        let result = unsafe { obs_mux_output_open_network(self.raw.as_ptr(), url.as_ptr()) };
        if result < 0 { Err(result) } else { Ok(()) }
    }

    fn upload_to(&mut self, uploads: &Arc<Uploads>) {
        let uploader = Rc::new(Uploader {
            uploads: Arc::clone(uploads),
            http: Http::new(),
        });
        let opaque = Rc::as_ptr(&uploader).cast_mut().cast();
        self.uploader = Some(uploader);
        // SAFETY: `opaque` stays valid while `self.uploader` holds it, which
        // is as long as the context, and the callback only takes a reference.
        unsafe { obs_mux_output_set_uploader(self.raw.as_ptr(), opaque, upload) }
    }

    fn parse_settings(&mut self, text: &CStr) -> Result<Vec<Setting>, i32> {
        let mut settings = Settings::empty();
        // SAFETY: `text` is a C string and `settings` takes the result.
        let result = unsafe { obs_mux_settings_parse(text.as_ptr(), &mut settings.0) };
        if result != 0 {
            return Err(result);
        }
        let mut entries = Vec::new();
        let (mut entry, mut key, mut value) = (null(), null(), null());
        loop {
            // SAFETY: the dictionary is valid (or NULL) and not changed while
            // `entry` points into it.
            entry = unsafe { obs_mux_settings_next(settings.0, entry, &mut key, &mut value) };
            if entry.is_null() {
                break;
            }
            // SAFETY: an entry has two C strings that live as long as it does.
            let (key, value) = unsafe { (CStr::from_ptr(key), CStr::from_ptr(value)) };
            entries.push((key.to_bytes().to_vec(), value.to_bytes().to_vec()));
        }
        self.settings = settings;
        Ok(entries)
    }

    fn write_header(&mut self) -> i32 {
        // SAFETY: the context is valid, and the call takes the settings.
        unsafe { obs_mux_output_write_header(self.raw.as_ptr(), self.settings.take()) }
    }

    fn write_packet(&mut self, buffer: &AvBuffer, packet: &Packet) -> Option<i32> {
        let raw = RawPacket {
            pts: packet.pts,
            dts: packet.dts,
            stream: packet.stream,
            size: packet.size,
            time_base_num: packet.time_base.num,
            time_base_den: packet.time_base.den,
            keyframe: packet.keyframe,
        };
        // SAFETY: `packet.stream` is an index `add_video` or `add_audio`
        // returned for this context, and `buffer` holds `packet.size` bytes
        // and the padding. FFmpeg takes its own reference.
        let result =
            unsafe { obs_mux_output_write_packet(self.raw.as_ptr(), buffer.0.as_ptr(), &raw) };
        (result != NO_PACKET).then_some(result)
    }

    fn write_held(&mut self) -> i32 {
        // SAFETY: the context is valid and its header is written.
        unsafe { obs_mux_output_write_held(self.raw.as_ptr()) }
    }

    fn write_trailer(&mut self) -> i32 {
        // SAFETY: the context is valid and its header is written.
        unsafe { obs_mux_output_write_trailer(self.raw.as_ptr()) }
    }
}

impl Drop for AvOutput {
    fn drop(&mut self) {
        // SAFETY: this value owns the context, and this is its end.
        unsafe { obs_mux_output_free(self.raw.as_ptr(), self.network) }
    }
}

/// The real [`Host`].
pub struct Ffmpeg;

impl Host for Ffmpeg {
    type Output = AvOutput;
    type Buffer = AvBuffer;
    type File = CFile;

    fn log(&self) -> Arc<dyn Log> {
        Arc::new(Stdio)
    }

    fn hide_stream_key(&self, key: &CStr) {
        // SAFETY: `key` is a C string, which the call copies.
        unsafe { obs_mux_log_init(key.as_ptr()) }
    }

    fn network_init(&self) {
        // SAFETY: no requirements.
        unsafe { obs_mux_network_init() }
    }

    fn output(&self, container: Container, file: &CStr) -> Result<AvOutput, OutputError> {
        let mut raw = null_mut();
        let mpegts = container == Container::MpegTs;
        // SAFETY: `file` is a C string and `raw` is writable.
        let result = unsafe { obs_mux_output_new(mpegts, file.as_ptr(), &mut raw) };
        match (result, NonNull::new(raw)) {
            (NO_MUXER, _) => Err(OutputError::NoMuxer),
            (0, Some(raw)) => Ok(AvOutput {
                raw,
                network: false,
                settings: Settings::empty(),
                queue: None,
                uploader: None,
            }),
            (error, _) => Err(OutputError::Failed(error)),
        }
    }

    fn create(&self, path: &CStr) -> Result<CFile, Vec<u8>> {
        let mut reason = Text::new();
        let size = reason.size();
        // SAFETY: `path` is a C string and `reason` is writable for its size.
        let file = unsafe { obs_mux_file_create(path.as_ptr(), reason.pointer(), size) };
        NonNull::new(file)
            .map(CFile)
            .ok_or_else(|| reason.into_bytes())
    }

    fn buffer(&self, size: usize) -> Option<AvBuffer> {
        // SAFETY: no requirements.
        NonNull::new(unsafe { obs_mux_buffer_new(size) }).map(AvBuffer)
    }

    fn error_text(&self, error: i32) -> Vec<u8> {
        let mut text = Text::new();
        let size = text.size();
        // SAFETY: `text` is writable for its size.
        unsafe { obs_mux_error_text(error, text.pointer(), size) };
        text.into_bytes()
    }
}

/// How much of the pipe is read at once.
const INPUT_BUFFER: usize = 256 * 1024;

/// The helper, called by the C host files: `main()` on POSIX, `wmain()` on
/// Windows. Returns the exit code.
///
/// # Safety
///
/// `argv` holds `argc` C strings that nothing changes during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ffmpeg_mux_main(argc: c_int, argv: *const *const c_char) -> c_int {
    catch_unwind(|| {
        // SAFETY: no requirements.
        unsafe { obs_mux_stdio_init() };
        let count = usize::try_from(argc).unwrap_or(0);
        let args: Vec<CString> = (0..count)
            // SAFETY: the caller's guarantee.
            .map(|index| unsafe { CStr::from_ptr(*argv.add(index)) }.to_owned())
            .collect();
        // Reads larger than its own buffer pass through `Stdin`.
        let pipe = BufReader::with_capacity(INPUT_BUFFER, std::io::stdin().lock());
        run(&Ffmpeg, &args, pipe)
    })
    .unwrap_or(ERROR)
}
