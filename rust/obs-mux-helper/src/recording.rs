//! One output file: its streams, its writer and its packets.

use std::ffi::CStr;
use std::sync::Arc;

use obs_mux_protocol::message::{PacketInfo, PacketType};

use crate::args::Params;
use crate::host::{
    Buffer, Container, Host, INVALID_ARGUMENT, INVALID_DATA, Log, Output, OutputError, PADDING,
    Packet, Rational, StreamError,
};
use crate::queue::Queue;
use crate::run::{ERROR, UNSUPPORTED};
use crate::uploads::{Limits, Uploads};
use crate::writer::Writer;

/// The codec extradata OBS sends before the packets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Headers {
    pub video: Vec<u8>,
    /// One for each audio track.
    pub audio: Vec<Vec<u8>>,
}

#[derive(Clone, Copy)]
struct Stream {
    index: i32,
    /// The unit of the timestamps OBS sends.
    time_base: Rational,
}

/// An open output. [`Recording::finish`] completes the file; dropping it
/// closes the file as it is.
pub struct Recording<H: Host> {
    // Dropped in this order: the output uses the writer's queue.
    output: H::Output,
    writer: Option<Writer>,
    /// HLS over HTTP.
    uploads: Option<Arc<Uploads>>,
    video: Option<Stream>,
    audio: Vec<Stream>,
    /// For messages.
    file: Vec<u8>,
    network: bool,
    log: Arc<dyn Log>,
}

/// Whether `file` is a network address for FFmpeg, by the start of its name.
fn is_network(file: &CStr) -> bool {
    ["srt", "udp", "tcp", "http", "rist"]
        .iter()
        .any(|scheme| file.to_bytes().starts_with(scheme.as_bytes()))
}

impl<H: Host> Recording<H> {
    /// Open the output and write its header. The error is the exit code.
    pub fn open(host: &H, params: &Params, headers: &Headers) -> Result<Self, i32> {
        let log = host.log();
        let file = params.printable_file();
        let network = is_network(&params.file);
        if network {
            host.network_init();
        }
        let container = if network && !params.file.to_bytes().starts_with(b"http") {
            Container::MpegTs
        } else {
            Container::FromName
        };
        let output = host.output(container, &params.file).map_err(|error| {
            log.error(&match error {
                OutputError::NoMuxer => [
                    b"Couldn't find an appropriate muxer for '",
                    &file[..],
                    b"'\n",
                ]
                .concat(),
                OutputError::Failed(error) => [
                    b"Couldn't initialize output context: ",
                    &host.error_text(error)[..],
                    b"\n",
                ]
                .concat(),
            });
            ERROR
        })?;
        let mut recording = Self {
            output,
            writer: None,
            uploads: None,
            video: None,
            audio: Vec::new(),
            file: file.to_vec(),
            network,
            log,
        };
        recording.add_streams(params, headers);
        if recording.video.is_none() && recording.audio.is_empty() {
            return Err(ERROR);
        }
        if recording.output.needs_file() {
            recording.open_file(host, params, network, &file)?;
        } else if params.file.to_bytes().starts_with(b"http") {
            let uploads = Uploads::new(Arc::clone(&recording.log), Limits::default());
            let uploads = Arc::new(uploads);
            recording.output.upload_to(&uploads);
            recording.uploads = Some(uploads);
        }
        recording.write_header(host, params, &file)?;
        Ok(recording)
    }

    /// A track the container or FFmpeg does not support is left out.
    fn add_streams(&mut self, params: &Params, headers: &Headers) {
        if let Some(video) = &params.video {
            match self.output.add_video(video, &headers.video) {
                Ok(index) => {
                    self.video = Some(Stream {
                        index,
                        time_base: Rational {
                            num: video.fps_den,
                            den: video.fps_num,
                        },
                    });
                }
                Err(error) => self.report_stream(&video.codec, error, true),
            }
        }
        for (track, audio) in params.audio.iter().enumerate() {
            let extradata = headers.audio.get(track).map_or(&[][..], Vec::as_slice);
            match self.output.add_audio(&params.audio_codec, audio, extradata) {
                Ok(index) => self.audio.push(Stream {
                    index,
                    time_base: Rational {
                        num: 1,
                        den: audio.sample_rate,
                    },
                }),
                Err(error) => self.report_stream(&params.audio_codec, error, false),
            }
        }
    }

    fn report_stream(&self, codec: &CStr, error: StreamError, video: bool) {
        let what: &[u8] = match error {
            StreamError::NoDescriptor if !video => b"Couldn't find codec descriptor '",
            StreamError::NoDescriptor | StreamError::NoEncoder => b"Couldn't find codec '",
            StreamError::NoStream => b"Couldn't create stream for encoder '",
        };
        self.log.error(&[what, codec.to_bytes(), b"'\n"].concat());
    }

    fn open_file(
        &mut self,
        host: &H,
        params: &Params,
        network: bool,
        file: &[u8],
    ) -> Result<(), i32> {
        let could_not_open = |reason: &[u8]| {
            self.log
                .error(&[b"Couldn't open '", file, b"', ", reason, b"\n"].concat());
            ERROR
        };
        if network {
            return self
                .output
                .open_network(&params.file)
                .map_err(|error| could_not_open(&host.error_text(error)));
        }
        let handle = host
            .create(&params.file)
            .map_err(|reason| could_not_open(&reason))?;
        let writer = Writer::start(host, handle, file.to_vec())
            .filter(|writer| self.output.write_to(writer.queue()));
        if writer.is_none() {
            self.log
                .error(&[b"Couldn't start the writer for '", file, b"'\n"].concat());
            return Err(ERROR);
        }
        self.writer = writer;
        Ok(())
    }

    fn write_header(&mut self, host: &H, params: &Params, file: &[u8]) -> Result<(), i32> {
        let settings = match params.muxer_settings.as_deref() {
            None => Vec::new(),
            Some(text) => self.output.parse_settings(text).unwrap_or_else(|error| {
                let error = host.error_text(error);
                let message: [&[u8]; 5] = [
                    b"Failed to parse muxer settings: ",
                    &error,
                    b"\n",
                    text.to_bytes(),
                    b"\n",
                ];
                self.log.error(&message.concat());
                Vec::new()
            }),
        };
        if !settings.is_empty() {
            let mut text = b"Using muxer settings:".to_vec();
            for (key, value) in &settings {
                text.extend_from_slice(&[b"\n\t", &key[..], b"=", value].concat());
            }
            text.push(b'\n');
            self.log.print(&text);
        }
        let result = self.output.write_header();
        if result < 0 {
            let error = host.error_text(result);
            // Without a line end, as the C printed it.
            self.log
                .error(&[b"Error opening '", file, b"': ", &error].concat());
            return Err(if result == INVALID_ARGUMENT {
                UNSUPPORTED
            } else {
                ERROR
            });
        }
        Ok(())
    }

    /// Write one packet. False ends the recording.
    pub fn write_packet(&mut self, host: &H, info: &PacketInfo, buffer: &H::Buffer) -> bool {
        let stream = match info.kind {
            PacketType::Video => self.video,
            _ => usize::try_from(info.index)
                .ok()
                .and_then(|index| self.audio.get(index).copied()),
        };
        // The container may not support this track.
        let Some(Stream { index, time_base }) = stream else {
            return true;
        };
        let ticks = |value: i64| value.checked_div(i64::from(time_base.num));
        let (Some(pts), Some(dts), Ok(size)) =
            (ticks(info.pts), ticks(info.dts), i32::try_from(info.size))
        else {
            self.log.error(b"A packet has no valid time base\n");
            return false;
        };
        let packet = Packet {
            stream: index,
            size,
            pts,
            dts,
            time_base,
            keyframe: info.keyframe,
        };
        match self.output.write_packet(buffer, &packet) {
            None => false,
            // FFmpeg refused this packet only.
            Some(INVALID_DATA | INVALID_ARGUMENT) => true,
            Some(error @ ..0) => {
                let text = host.error_text(error);
                let code = error.to_string();
                let message: [&[u8]; 5] = [
                    b"av_interleaved_write_frame failed: ",
                    code.as_bytes(),
                    b": ",
                    &text,
                    b"\n",
                ];
                self.log.error(&message.concat());
                false
            }
            Some(_) => true,
        }
    }

    /// Write the trailer, everything queued, and close the file. False when
    /// the file is damaged (#7971).
    pub fn finish(mut self, host: &H) -> bool {
        if let Some(uploads) = &self.uploads {
            uploads.end();
        }
        let held = match self.output.write_held() {
            // FFmpeg refused this packet only, as in `write_packet`.
            INVALID_DATA | INVALID_ARGUMENT => 0,
            result => result,
        };
        let trailer = self.output.write_trailer();
        if let Some(writer) = &mut self.writer {
            writer.finish();
            // It said why.
            if writer.queue().failed() {
                return false;
            }
        }
        if let Some(uploads) = &self.uploads
            && !uploads.end_arrived()
        {
            // It said why.
            return false;
        }
        match if held < 0 { held } else { trailer } {
            0.. => true,
            // No file to lose. OBS would take the error for a lost connection
            // and connect again, also after a stop.
            _ if self.network => true,
            error => {
                let text = host.error_text(error);
                self.log.error(
                    &[b"Couldn't complete '", &self.file[..], b"', ", &text, b"\n"].concat(),
                );
                false
            }
        }
    }

    /// The writer's queue, when this output has one.
    #[must_use]
    pub fn queue(&self) -> Option<&Arc<Queue>> {
        self.writer.as_ref().map(Writer::queue)
    }
}

/// Make `buffer` fit `size` bytes and the padding, for a packet of its own.
///
/// FFmpeg may still hold the last packet, for example a large keyframe that
/// waits for audio. That one must not set the size of every packet after it.
pub fn prepare_buffer<H: Host>(host: &H, buffer: &mut Option<H::Buffer>, size: u32) -> bool {
    // `AVPacket::size` is an `int`.
    let Some(need) = usize::try_from(size)
        .ok()
        .and_then(|size| size.checked_add(PADDING))
        .filter(|need| i32::try_from(*need).is_ok())
    else {
        return false;
    };
    if let Some(current) = buffer
        && current.size() >= need
        && current.bytes().is_some()
    {
        return true;
    }
    *buffer = None;
    *buffer = host.buffer(need);
    buffer.is_some()
}
