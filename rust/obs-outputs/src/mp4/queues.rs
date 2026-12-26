//! The packets that wait for their fragment, and the sample tables of those
//! that are written: `process_packets()` and `write_packets()` of
//! `mp4-mux.c.h`.
//!
//! A packet carries a `T` for its data. [`Queues`] never looks at it and only
//! hands it back: from [`Queue::take`], from [`Queues::pop`], or from a push
//! without a track.

use super::{
    Chunk, Codec, FragmentSample, Kind, MOVIE_TIMESCALE, SampleDelta, SampleOffset, mul_div,
};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug)]
pub struct Packet<T> {
    pub data: T,
    pub size: usize,
    /// In 1/`timebase_den` seconds, as `dts`.
    pub pts: i64,
    pub dts: i64,
    pub timebase_den: i32,
    pub keyframe: bool,
}

impl<T> Packet<T> {
    fn pts_usec(&self) -> i64 {
        self.pts
            .wrapping_mul(1_000_000)
            .checked_div(i64::from(self.timebase_den))
            .unwrap_or(0)
    }
}

/// What is known of a track before its first packet.
#[derive(Clone, Copy, Debug)]
pub struct TrackInfo {
    pub kind: Kind,
    pub codec: Codec,
    pub id: u32,
    pub timebase_num: u32,
    pub timebase_den: u32,
    pub timescale: u32,
    /// The size of every sample, or 0 if they differ.
    pub sample_size: u32,
    /// The audio frames of a packet, or 0.
    pub frame_size: u32,
}

#[derive(Debug)]
pub struct Queue<T> {
    pub info: TrackInfo,
    packets: VecDeque<Packet<T>>,
    /// The highest presentation time, in microseconds.
    last_pts_usec: i64,
    /// What negative composition offsets are relative to.
    dts_offset: i32,
    /// How many packets of the current chunk are not written yet.
    left: usize,

    pub samples: u64,
    pub duration: u64,
    pub first_pts: i64,
    pub needs_ctts: bool,
    pub sample_sizes: Vec<u32>,
    pub chunks: Vec<Chunk>,
    pub deltas: Vec<SampleDelta>,
    pub offsets: Vec<SampleOffset>,
    pub sync_samples: Vec<u32>,
    pub fragment_samples: Vec<FragmentSample>,
}

impl<T> Queue<T> {
    fn new(info: TrackInfo) -> Self {
        Self {
            info,
            packets: VecDeque::new(),
            last_pts_usec: 0,
            dts_offset: 0,
            left: 0,
            samples: 0,
            duration: 0,
            first_pts: 0,
            needs_ctts: false,
            sample_sizes: Vec::new(),
            chunks: Vec::new(),
            deltas: Vec::new(),
            offsets: Vec::new(),
            sync_samples: Vec::new(),
            fragment_samples: Vec::new(),
        }
    }

    pub fn queued(&self) -> usize {
        self.packets.len()
    }

    /// The composition offset of the track's first sample, or of the first
    /// packet that waits if none is written yet.
    pub fn first_offset(&self) -> Option<i64> {
        match (self.offsets.first(), self.packets.front()) {
            (Some(first), _) => Some(first.offset.into()),
            (None, Some(packet)) => Some(packet.pts.wrapping_sub(packet.dts)),
            (None, None) => None,
        }
    }

    fn push(&mut self, packet: Packet<T>) {
        self.last_pts_usec = self.last_pts_usec.max(packet.pts_usec());
        self.packets.push_back(packet);
    }

    /// The duration of a packet with none after it or before it in its fragment:
    /// that of the track's last sample, or one frame if it is the first.
    fn lone_duration(&self, packet: &Packet<T>) -> u32 {
        // The deltas of PCM are those of its samples, not of its packets.
        if let Some(samples) = packet.size.checked_div(self.info.sample_size as usize) {
            return samples as u32;
        }
        match self.deltas.last() {
            Some(last) => last.delta,
            None if self.info.kind == Kind::Audio => self.info.frame_size,
            None => self.info.timebase_num,
        }
    }

    /// Selects the packets before `next_frag_pts` for the next fragment and
    /// adds them to the tables. 0 is the final flush and selects all. Returns
    /// the size of their data.
    pub fn collect(&mut self, next_frag_pts: i64, negative_cts: bool) -> u64 {
        let is_final = next_frag_pts == 0;
        let is_video = self.info.kind == Kind::Video;
        let mut data_size = 0;

        // Until the final flush the last packet waits, because the one after it
        // gives its duration.
        let count = if is_final {
            self.packets.len()
        } else {
            self.packets.len().saturating_sub(1)
        };
        for (i, packet) in self.packets.iter().take(count).enumerate() {
            if !is_final && packet.pts_usec() >= next_frag_pts {
                break;
            }
            let duration = match (self.packets.get(i + 1), self.fragment_samples.last()) {
                (Some(next), _) => next.dts.wrapping_sub(packet.dts) as u32,
                (None, Some(previous)) => previous.duration,
                (None, None) => self.lone_duration(packet),
            };
            let size = packet.size as u32;
            let mut offset = packet.pts.wrapping_sub(packet.dts) as i32;
            if is_video && negative_cts {
                if self.offsets.is_empty() {
                    self.dts_offset = offset;
                }
                offset = offset.wrapping_sub(self.dts_offset);
            }
            self.fragment_samples.push(FragmentSample {
                size,
                offset,
                duration,
            });
            data_size += u64::from(size);

            self.duration += u64::from(duration);
            if self.samples == 0 {
                self.first_pts = packet.pts;
            }
            // Of samples with a fixed size, a packet has many.
            let (samples, delta) = match size.checked_div(self.info.sample_size) {
                Some(samples) => (samples, 1),
                None => (1, duration),
            };
            self.samples += u64::from(samples);
            match self.deltas.last_mut() {
                Some(last) if last.delta == delta => last.count = last.count.wrapping_add(samples),
                _ => self.deltas.push(SampleDelta {
                    count: samples,
                    delta,
                }),
            }
            if self.info.sample_size == 0 {
                self.sample_sizes.push(size);
            }

            if !is_video {
                continue;
            }
            if packet.keyframe {
                self.sync_samples.push(self.samples as u32);
            }
            self.needs_ctts |= offset != 0;
            match self.offsets.last_mut() {
                Some(last) if last.offset == offset => last.count = last.count.wrapping_add(1),
                _ => self.offsets.push(SampleOffset { count: 1, offset }),
            }
        }
        data_size
    }

    /// Starts the chunk of the selected packets at `pos` in the file. `false`
    /// if there are none.
    pub fn begin_chunk(&mut self, pos: u64) -> bool {
        self.left = self.fragment_samples.len().min(self.packets.len());
        if self.left == 0 {
            return false;
        }
        self.chunks.push(Chunk {
            offset: pos,
            size: 0,
            samples: self.fragment_samples.len() as u32,
        });
        true
    }

    /// The next packet of the chunk.
    pub fn take(&mut self) -> Option<Packet<T>> {
        self.left = self.left.checked_sub(1)?;
        self.packets.pop_front()
    }

    /// Ends the chunk at `pos` in the file.
    pub fn end_chunk(&mut self, pos: u64) {
        if let Some(chunk) = self.chunks.last_mut() {
            chunk.size = pos.wrapping_sub(chunk.offset) as u32;
            if let Some(samples) = chunk.size.checked_div(self.info.sample_size) {
                chunk.samples = samples;
            }
        }
        self.fragment_samples.clear();
    }
}

/// The number of a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackId {
    Media(usize),
    Chapters,
}

/// The queues of all tracks of a muxer.
#[derive(Debug)]
pub struct Queues<T> {
    negative_cts: bool,
    media: Vec<Queue<T>>,
    chapters: Option<Queue<T>>,
}

impl<T> Queues<T> {
    /// `negative_cts` is `MP4_USE_NEGATIVE_CTS`.
    pub fn new(negative_cts: bool) -> Self {
        Self {
            negative_cts,
            media: Vec::new(),
            chapters: None,
        }
    }

    /// A second track of chapters is the same as the first.
    pub fn add_track(&mut self, info: TrackInfo) -> TrackId {
        if info.kind == Kind::Chapters {
            self.chapters.get_or_insert_with(|| Queue::new(info));
            return TrackId::Chapters;
        }
        self.media.push(Queue::new(info));
        TrackId::Media(self.media.len() - 1)
    }

    pub fn get(&self, track: TrackId) -> Option<&Queue<T>> {
        match track {
            TrackId::Media(index) => self.media.get(index),
            TrackId::Chapters => self.chapters.as_ref(),
        }
    }

    pub fn get_mut(&mut self, track: TrackId) -> Option<&mut Queue<T>> {
        match track {
            TrackId::Media(index) => self.media.get_mut(index),
            TrackId::Chapters => self.chapters.as_mut(),
        }
    }

    /// Gives the packet back if there is no such track.
    pub fn push(&mut self, track: TrackId, packet: Packet<T>) -> Result<(), Packet<T>> {
        match self.get_mut(track) {
            Some(queue) => {
                queue.push(packet);
                Ok(())
            }
            None => Err(packet),
        }
    }

    /// Any packet that still waits.
    pub fn pop(&mut self) -> Option<Packet<T>> {
        self.media
            .iter_mut()
            .chain(&mut self.chapters)
            .find_map(|queue| queue.packets.pop_front())
    }

    /// Whether every track has reached the time of the next keyframe, in
    /// microseconds. 0 means that no keyframe came yet.
    pub fn ready(&self, next_frag_pts: i64) -> bool {
        next_frag_pts > 0
            && self
                .media
                .iter()
                .all(|queue| queue.last_pts_usec >= next_frag_pts)
    }

    /// The duration of the longest track in milliseconds.
    pub fn duration(&self) -> u64 {
        self.media
            .iter()
            .map(|queue| mul_div(queue.duration, MOVIE_TIMESCALE, queue.info.timebase_den))
            .max()
            .unwrap_or(0)
    }

    /// [`Queue::collect`], or 0 without such a track.
    pub fn collect(&mut self, track: TrackId, next_frag_pts: i64) -> u64 {
        let negative_cts = self.negative_cts;
        self.get_mut(track)
            .map_or(0, |queue| queue.collect(next_frag_pts, negative_cts))
    }
}

/// The header of a media data box of `size` bytes, or, if that needs more than
/// 32 bits, of `large_size` bytes.
pub fn data_header(size: u64, large_size: u64) -> ([u8; 16], usize) {
    let mut header = *b"\0\0\0\x01mdat\0\0\0\0\0\0\0\0";
    if let Ok(size) = u32::try_from(size) {
        header[..4].copy_from_slice(&size.to_be_bytes());
        return (header, 8);
    }
    header[8..].copy_from_slice(&large_size.to_be_bytes());
    (header, 16)
}

/// The empty box that a [`data_header`] replaces at the end.
pub fn placeholder(mov: bool) -> &'static [u8; 16] {
    if mov {
        b"\0\0\0\x10wide\0\0\0\0\0\0\0\0"
    } else {
        b"\0\0\0\x10free\0\0\0\0\0\0\0\0"
    }
}
