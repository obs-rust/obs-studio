//! The helper's command line, in the order `obs-ffmpeg-mux.c.h` builds it.

use std::ffi::{CStr, CString};

/// The video track's options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Video {
    pub codec: CString,
    /// kbit/s
    pub bit_rate: i32,
    pub width: i32,
    pub height: i32,
    pub color_primaries: i32,
    pub color_trc: i32,
    pub colorspace: i32,
    pub color_range: i32,
    pub chroma_sample_location: i32,
    /// 0 when the video is not HDR.
    pub max_luminance: i32,
    pub fps_num: i32,
    pub fps_den: i32,
    pub codec_tag: i32,
}

/// One audio track's options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Audio {
    pub name: CString,
    /// kbit/s
    pub bit_rate: i32,
    pub sample_rate: i32,
    pub frame_size: i32,
    pub initial_padding: i32,
    pub channels: i32,
}

/// The whole command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Params {
    pub file: CString,
    pub video: Option<Video>,
    /// Empty when there is no audio track.
    pub audio_codec: CString,
    pub audio: Vec<Audio>,
    pub stream_key: CString,
    pub muxer_settings: Option<CString>,
}

impl Params {
    /// The file name for messages: the stream key is replaced.
    #[must_use]
    pub fn printable_file(&self) -> Vec<u8> {
        self.file.to_bytes().to_vec()
    }
}

fn replace(text: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut result = Vec::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        if !from.is_empty() && rest.starts_with(from) {
            result.extend_from_slice(to);
            rest = &rest[from.len()..];
        } else {
            result.push(rest[0]);
            rest = &rest[1..];
        }
    }
    result
}

/// `atoi()`: leading white space, a sign and digits; 0 without digits. A
/// number outside `long` stops at its limit and is cut to `int`, as glibc does.
#[must_use]
pub fn int(text: &CStr) -> i32 {
    let _ = text;
    0
}

struct Reader<'a> {
    args: core::slice::Iter<'a, CString>,
    print: &'a mut dyn FnMut(&[u8]),
}

impl Reader<'_> {
    fn text(&mut self, what: &str) -> Option<CString> {
        let next = self.args.next().cloned();
        if next.is_none() {
            (self.print)(format!("Missing expected option: '{what}'\n").as_bytes());
        }
        next
    }

    fn number(&mut self, what: &str) -> Option<i32> {
        self.text(what).map(|text| int(&text))
    }

    fn video(&mut self) -> Option<Video> {
        Some(Video {
            codec: self.text("video codec")?,
            bit_rate: self.number("video bitrate")?,
            width: self.number("video width")?,
            height: self.number("video height")?,
            color_primaries: self.number("video color primaries")?,
            color_trc: self.number("video color trc")?,
            colorspace: self.number("video colorspace")?,
            color_range: self.number("video color range")?,
            chroma_sample_location: self.number("video chroma sample location")?,
            max_luminance: self.number("video max luminance")?,
            fps_num: self.number("video fps num")?,
            fps_den: self.number("video fps den")?,
            codec_tag: self.number("video codec tag").unwrap_or(0),
        })
    }

    fn audio(&mut self) -> Option<Audio> {
        Some(Audio {
            name: self.text("audio track name")?,
            bit_rate: self.number("audio bitrate")?,
            sample_rate: self.number("audio sample rate")?,
            frame_size: self.number("audio frame size")?,
            initial_padding: self.number("audio padding")?,
            channels: self.number("audio channels")?,
        })
    }
}

/// Read the arguments after the program name. `print` gets what the C printed
/// to stdout for a wrong command line.
pub fn parse(args: &[CString], print: &mut dyn FnMut(&[u8])) -> Option<Params> {
    let _ = (args, print);
    None
}
