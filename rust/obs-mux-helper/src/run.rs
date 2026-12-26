//! The main loop: read a message, write a packet or open the next file.

use std::ffi::{CStr, CString};
use std::io::{ErrorKind, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};

use obs_mux_protocol::message::{PacketInfo, PacketType};
use obs_mux_protocol::reader::{Fill, fill, read_header, read_packet};

use crate::args::parse;
use crate::host::{Buffer, Host, Log, PADDING};
use crate::recording::{Headers, Recording, prepare_buffer};

/// `FFM_SUCCESS`, `FFM_ERROR` and `FFM_UNSUPPORTED`: the exit codes.
pub const SUCCESS: i32 = 0;
pub const ERROR: i32 = -1;
pub const UNSUPPORTED: i32 = -2;

/// How much of a payload is read at once.
const PIECE: usize = 1024 * 1024;

/// The pipe from OBS. A read error counts as its end.
struct Pipe<R>(R);

impl<R: Read> Pipe<R> {
    fn read(&mut self, buffer: &mut [u8]) -> usize {
        loop {
            match self.0.read(buffer) {
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                result => return result.unwrap_or(0),
            }
        }
    }

    fn fill(&mut self, buffer: &mut [u8]) -> bool {
        fill(buffer.len(), |at, _| self.read(&mut buffer[at..])) == Fill::Full
    }

    /// A message's payload. `None` when it is cut off or does not fit memory.
    fn payload(&mut self, info: &PacketInfo) -> Option<Vec<u8>> {
        let size = usize::try_from(info.size).ok()?;
        let mut data = Vec::new();
        // A damaged size must not cost its memory before the data arrives.
        while data.len() < size {
            let (start, piece) = (data.len(), PIECE.min(size - data.len()));
            data.try_reserve(piece).ok()?;
            data.resize(start + piece, 0);
            if !self.fill(&mut data[start..]) {
                return None;
            }
        }
        Some(data)
    }
}

struct Helper<'a, H: Host, R> {
    host: &'a H,
    log: &'a dyn Log,
    pipe: Pipe<R>,
    /// Kept out of the main loop, so that a panic there cannot lose it.
    recording: &'a mut Option<Recording<H>>,
    /// An earlier file of a split is damaged.
    damaged: bool,
}

/// The helper with `args` (the program's name first) and the pipe from OBS.
/// Returns the exit code.
pub fn run<H: Host>(host: &H, args: &[CString], pipe: impl Read) -> i32 {
    let log = host.log();
    let mut recording = None;
    let mut code = catch_unwind(AssertUnwindSafe(|| {
        Helper {
            host,
            log: log.as_ref(),
            pipe: Pipe(pipe),
            recording: &mut recording,
            damaged: false,
        }
        .record(args)
    }))
    .unwrap_or_else(|_| {
        log.error(b"The recording stopped: internal error in the muxer\n");
        ERROR
    });
    if let Some(recording) = recording {
        let finished = catch_unwind(AssertUnwindSafe(|| recording.finish(host)));
        if !finished.unwrap_or(false) {
            code = ERROR;
        }
    }
    code
}

impl<H: Host, R: Read> Helper<'_, H, R> {
    fn record(&mut self, args: &[CString]) -> i32 {
        let options = args.get(1..).unwrap_or_default();
        if let Err(code) = self.open(options) {
            self.log.error(b"Couldn't initialize muxer\n");
            return code;
        }
        let mut buffer = None;
        loop {
            let info = match read_packet(|bytes| self.pipe.read(bytes)) {
                Ok(Some(info)) => info,
                Ok(None) if self.damaged => return ERROR,
                Ok(None) => return SUCCESS,
                Err(_) => {
                    self.log
                        .error(b"Received a damaged or incomplete message from OBS\n");
                    return ERROR;
                }
            };
            let written = if info.kind == PacketType::ChangeFile {
                self.change_file(options, &info)
            } else {
                self.write_packet(&info, &mut buffer)
            };
            if !written {
                return ERROR;
            }
        }
    }

    fn open(&mut self, options: &[CString]) -> Result<(), i32> {
        let params = parse(options, &mut |text| self.log.print(text)).ok_or(ERROR)?;
        self.host.hide_stream_key(&params.stream_key);
        let headers = self.headers(params.video.is_some(), params.audio.len());
        let headers = headers.ok_or(ERROR)?;
        *self.recording = Some(Recording::open(self.host, &params, &headers)?);
        Ok(())
    }

    fn headers(&mut self, video: bool, tracks: usize) -> Option<Headers> {
        let mut headers = Headers {
            video: Vec::new(),
            audio: vec![Vec::new(); tracks],
        };
        let limit = u32::try_from(tracks).ok()?;
        for _ in 0..tracks + usize::from(video) {
            let info = read_header(|bytes| self.pipe.read(bytes), limit).ok()??;
            let data = self.pipe.payload(&info)?;
            if info.kind == PacketType::Video {
                headers.video = data;
            } else {
                *headers.audio.get_mut(usize::try_from(info.index).ok()?)? = data;
            }
        }
        Some(headers)
    }

    /// Complete this file and open the one the message names. OBS sends the
    /// codec headers again after it.
    fn change_file(&mut self, options: &[CString], info: &PacketInfo) -> bool {
        let Some(mut name) = self.pipe.payload(info) else {
            return false;
        };
        name.push(0);
        let Ok(name) = CStr::from_bytes_until_nul(&name) else {
            return false;
        };
        let mut options = options.to_vec();
        if let Some(file) = options.first_mut() {
            *file = name.to_owned();
        }
        if let Some(recording) = self.recording.take() {
            // The next file may be fine. OBS hears of this one at the end.
            self.damaged |= !recording.finish(self.host);
        }
        if self.open(&options).is_err() {
            self.log.error(b"Couldn't initialize muxer\n");
            return false;
        }
        true
    }

    fn write_packet(&mut self, info: &PacketInfo, buffer: &mut Option<H::Buffer>) -> bool {
        if !prepare_buffer(self.host, buffer, info.size) {
            return false;
        }
        let (Some(filled), Ok(size)) = (buffer.as_mut(), usize::try_from(info.size)) else {
            return false;
        };
        let Some(bytes) = filled.bytes() else {
            return false;
        };
        let Some((payload, rest)) = bytes.split_at_mut_checked(size) else {
            return false;
        };
        if !self.pipe.fill(payload) {
            return false;
        }
        if let Some(padding) = rest.get_mut(..PADDING) {
            padding.fill(0);
        }
        match self.recording.as_mut() {
            Some(recording) => recording.write_packet(self.host, info, filled),
            None => false,
        }
    }
}
