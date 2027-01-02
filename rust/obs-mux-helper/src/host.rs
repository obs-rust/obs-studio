//! What the helper needs from FFmpeg and the C library. [`crate::ffi`] is the
//! real one; the tests have a stand-in.

use std::ffi::CStr;
use std::io;
use std::sync::Arc;
use std::thread::JoinHandle;

use crate::args::{Audio, Video};
use crate::queue::Queue;
use crate::uploads::Uploads;

/// `AVERROR_INVALIDDATA`, `-MKTAG('I', 'N', 'D', 'A')`.
pub const INVALID_DATA: i32 = -0x4144_4e49;
/// `AVERROR(EINVAL)`; `EINVAL` is 22 on every supported OS.
pub const INVALID_ARGUMENT: i32 = -22;
/// `AV_INPUT_BUFFER_PADDING_SIZE`.
pub const PADDING: usize = 64;

/// Where the helper's messages go. OBS shows the last lines of `error`.
pub trait Log: Send + Sync {
    fn print(&self, text: &[u8]);
    fn error(&self, text: &[u8]);
}

/// The recording file. Dropping it closes the file.
pub trait File: Send + 'static {
    /// Move to `offset`. A failure is ignored, as the C did: the output may be
    /// a pipe.
    fn seek(&mut self, offset: u64);
    /// Write all of `data`, or return the system's error text.
    fn write(&mut self, data: &[u8]) -> Result<(), Vec<u8>>;
    /// Close the file. Its last data may only be written now.
    fn close(self) -> Result<(), Vec<u8>>;
    /// Let everybody who opens the file see what is written so far.
    fn flush(&mut self) -> Result<(), Vec<u8>>;
}

/// A reference counted packet buffer (`AVBufferRef`). FFmpeg holds a reference
/// to each packet it has not written yet.
pub trait Buffer {
    /// Its size with the padding.
    fn size(&self) -> usize;
    /// `None` while something else holds a reference.
    fn bytes(&mut self) -> Option<&mut [u8]>;
}

/// The container's choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    /// From the file name's extension.
    FromName,
    MpegTs,
}

/// Why an output context could not be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputError {
    NoMuxer,
    Failed(i32),
}

/// Why a track is left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamError {
    NoDescriptor,
    NoEncoder,
    NoStream,
}

/// `AVRational`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rational {
    pub num: i32,
    pub den: i32,
}

/// One packet for [`Output::write_packet`]. The timestamps are in `time_base`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet {
    pub stream: i32,
    pub size: i32,
    pub pts: i64,
    pub dts: i64,
    pub time_base: Rational,
    pub keyframe: bool,
}

/// `AVFormatContext`. Dropping it frees it, and closes a network connection.
pub trait Output {
    type Buffer: Buffer;

    /// Not `AVFMT_NOFILE`.
    fn needs_file(&self) -> bool;
    /// Add a stream and return its index.
    fn add_video(&mut self, video: &Video, extradata: &[u8]) -> Result<i32, StreamError>;
    fn add_audio(
        &mut self,
        codec: &CStr,
        audio: &Audio,
        extradata: &[u8],
    ) -> Result<i32, StreamError>;
    /// Send the muxer's writes and seeks to `queue`. A muxer that opens the
    /// file to read it waits for [`Queue::sync`] (#7970).
    fn write_to(&mut self, queue: &Arc<Queue>) -> bool;
    fn open_network(&mut self, url: &CStr) -> Result<(), i32>;
    /// Send each file the muxer opens itself with [`Uploads::put`].
    fn upload_to(&mut self, uploads: &Arc<Uploads>);
    /// Parse the muxer settings and keep them for [`Self::write_header`].
    /// Returns the keys and values.
    fn parse_settings(&mut self, settings: &CStr) -> Result<Vec<Setting>, i32>;
    /// An FFmpeg result: negative is an error.
    fn write_header(&mut self) -> i32;
    /// `None` when the packet could not be made; otherwise an FFmpeg result.
    fn write_packet(&mut self, buffer: &Self::Buffer, packet: &Packet) -> Option<i32>;
    /// Write the packets FFmpeg still holds to sort them. An FFmpeg result:
    /// negative is an error.
    fn write_held(&mut self) -> i32;
    /// An FFmpeg result, as above.
    fn write_trailer(&mut self) -> i32;
}

/// One muxer setting: key and value.
pub type Setting = (Vec<u8>, Vec<u8>);

/// FFmpeg and the C library.
pub trait Host {
    type Output: Output<Buffer = Self::Buffer>;
    type Buffer: Buffer;
    type File: File;

    fn log(&self) -> Arc<dyn Log>;
    /// Send FFmpeg's own messages where the build wants them, without `key`.
    fn hide_stream_key(&self, key: &CStr);
    fn network_init(&self);
    fn output(&self, container: Container, file: &CStr) -> Result<Self::Output, OutputError>;
    /// Create `path`, or return the system's error text.
    fn create(&self, path: &CStr) -> Result<Self::File, Vec<u8>>;
    /// A buffer of `size` zero bytes.
    fn buffer(&self, size: usize) -> Option<Self::Buffer>;
    /// `av_err2str()`.
    fn error_text(&self, error: i32) -> Vec<u8>;

    /// Start the writer thread.
    fn spawn(&self, body: Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>> {
        std::thread::Builder::new().spawn(body)
    }
}
