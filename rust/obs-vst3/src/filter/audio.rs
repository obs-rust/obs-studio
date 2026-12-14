//! Planar packet assembly at the OBS filter boundary.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};

const DISCONTINUITY_NS: u64 = 1_000_000_000;
const AUDIO_ALIGNMENT: usize = 32;
const ALIGN_SAMPLES: usize = AUDIO_ALIGNMENT / std::mem::size_of::<f32>();

pub struct Packet<'a> {
    pub frames: usize,
    pub timestamp: u64,
    pub stride: usize,
    pub samples: &'a mut [f32],
}

/// One OBS capture callback publishes complete planar packets to one filter.
/// Clones share only atomic storage, including during disconnect/reset.
#[derive(Clone)]
pub struct AuxCapture(Arc<AuxQueue>);

struct AuxQueue {
    planes: Vec<Vec<AtomicU32>>,
    mask: usize,
    write: AtomicU64,
    read: AtomicU64,
    discard_before: AtomicU64,
    last_timestamp: AtomicU64,
}

#[derive(Default)]
struct AuxReader {
    boundary: u64,
    silence: usize,
}

impl AuxCapture {
    fn new(channels: usize, reserve: usize) -> Self {
        // Even tiny DSP blocks must accommodate a full OBS audio packet.
        let capacity = reserve.max(1024).next_power_of_two();
        Self(Arc::new(AuxQueue {
            planes: (0..channels)
                .map(|_| (0..capacity).map(|_| AtomicU32::new(0)).collect())
                .collect(),
            mask: capacity - 1,
            write: AtomicU64::new(0),
            read: AtomicU64::new(0),
            discard_before: AtomicU64::new(0),
            last_timestamp: AtomicU64::new(0),
        }))
    }

    pub fn push(&self, timestamp: u64, planes: &[&[f32]]) {
        let queue = &self.0;
        if discontinuous(
            queue.last_timestamp.swap(timestamp, Ordering::Relaxed),
            timestamp,
        ) {
            self.clear();
        }
        let write = queue.write.load(Ordering::Relaxed);
        let read = queue
            .read
            .load(Ordering::Acquire)
            .max(queue.discard_before.load(Ordering::Acquire));
        // Keep the oldest queued frames and drop excess input on overrun.
        let free = (queue.mask + 1).saturating_sub(write.saturating_sub(read) as usize);
        let Some(first) = planes.first() else { return };
        if planes.len() != queue.planes.len()
            || planes.iter().any(|plane| plane.len() != first.len())
        {
            return;
        }
        let frames = first.len().min(free);
        let start = write as usize & queue.mask;
        let leading = frames.min(queue.mask + 1 - start);
        // If clear reclaimed slots while the consumer was copying, its
        // acquire fence observes the discard boundary through any reused slot.
        fence(Ordering::Release);
        for (dst, src) in queue.planes.iter().zip(planes) {
            let (head, tail) = src[..frames].split_at(leading);
            for (slot, sample) in dst[start..].iter().zip(head) {
                slot.store(sample.to_bits(), Ordering::Relaxed);
            }
            for (slot, sample) in dst.iter().zip(tail) {
                slot.store(sample.to_bits(), Ordering::Relaxed);
            }
        }
        queue.write.store(write + frames as u64, Ordering::Release);
    }

    pub fn clear(&self) {
        let queue = &self.0;
        queue
            .discard_before
            .fetch_max(queue.write.load(Ordering::Acquire), Ordering::Release);
    }

    pub fn reset_timestamp(&self) {
        self.0.last_timestamp.store(0, Ordering::Relaxed);
    }
}

impl AuxReader {
    fn take_block(&mut self, capture: &AuxCapture, planes: &mut [Vec<f32>], frames: usize) {
        let queue = &capture.0;
        let boundary = queue.discard_before.load(Ordering::Acquire);
        if self.boundary != boundary {
            self.boundary = boundary;
            self.silence = 0;
        }
        let read = queue.read.load(Ordering::Relaxed).max(boundary);
        let available = queue.write.load(Ordering::Acquire).saturating_sub(read) as usize;
        let prefix = self.silence.min(frames);
        let count = available.min(frames - prefix);
        let start = read as usize & queue.mask;
        let leading = count.min(queue.mask + 1 - start);
        for (src, dst) in queue.planes.iter().zip(planes.iter_mut()) {
            dst.resize(frames, 0.0);
            dst[..prefix].fill(0.0);
            let (head, tail) = dst[prefix..prefix + count].split_at_mut(leading);
            for (slot, sample) in src[start..].iter().zip(head) {
                *sample = f32::from_bits(slot.load(Ordering::Relaxed));
            }
            for (slot, sample) in src.iter().zip(tail) {
                *sample = f32::from_bits(slot.load(Ordering::Relaxed));
            }
            dst[prefix + count..].fill(0.0);
        }
        // A producer clear can reclaim slots mid-copy. Never deliver a mixture
        // of two generations. Leave new samples for the next callback.
        fence(Ordering::Acquire);
        if queue.discard_before.load(Ordering::Acquire) != boundary {
            planes.iter_mut().for_each(|plane| plane.fill(0.0));
            return;
        }
        queue.read.store(read + count as u64, Ordering::Release);
        // On underrun the reference appends a *whole* silent block before
        // draining, so the original queue length survives as leading silence.
        self.silence = if prefix + count < frames {
            prefix + count
        } else {
            self.silence - prefix
        };
    }
}

pub struct FilterAudio {
    input: Vec<VecDeque<f32>>,
    output: Vec<VecDeque<f32>>,
    aux: AuxCapture,
    reader: AuxReader,
    pending: VecDeque<(usize, u64)>,
    main_block: Vec<Vec<f32>>,
    aux_block: Vec<Vec<f32>>,
    packet: Vec<f32>,
    last_timestamp: u64,
    block_frames: usize,
    latency: u64,
    direct: bool,
}

impl FilterAudio {
    pub fn new(channels: usize, block_frames: usize, latency: u64) -> Self {
        assert!(channels > 0 && block_frames > 0);
        let reserve = block_frames * 8;
        // VecDeque::clone need not preserve spare capacity.
        let queues = || {
            (0..channels)
                .map(|_| VecDeque::with_capacity(reserve))
                .collect()
        };
        let block = || vec![vec![0.0; block_frames]; channels];
        Self {
            input: queues(),
            output: queues(),
            aux: AuxCapture::new(channels, reserve),
            reader: AuxReader::default(),
            pending: VecDeque::with_capacity(reserve),
            main_block: block(),
            aux_block: block(),
            packet: Vec::with_capacity(reserve * channels + ALIGN_SAMPLES - 1),
            last_timestamp: 0,
            block_frames,
            latency,
            direct: false,
        }
    }

    /// Direct low-latency mode (#6570): processes incoming packets up to
    /// `max_frames` immediately with zero reblocking latency (chunking larger
    /// packets to `<= max_frames`).
    pub fn new_direct(channels: usize, max_frames: usize) -> Self {
        assert!(channels > 0 && max_frames > 0);
        let aux_reserve = max_frames * 4;
        let block = || vec![vec![0.0; max_frames]; channels];
        Self {
            input: (0..channels).map(|_| VecDeque::new()).collect(),
            output: (0..channels).map(|_| VecDeque::new()).collect(),
            aux: AuxCapture::new(channels, aux_reserve),
            reader: AuxReader::default(),
            pending: VecDeque::new(),
            main_block: block(),
            aux_block: block(),
            packet: Vec::with_capacity(
                max_frames.next_multiple_of(ALIGN_SAMPLES) * channels + ALIGN_SAMPLES - 1,
            ),
            last_timestamp: 0,
            block_frames: max_frames,
            latency: 0,
            direct: true,
        }
    }

    pub fn aux_capture(&self) -> AuxCapture {
        self.aux.clone()
    }

    pub fn capture_aux(&self, timestamp: u64, planes: &[&[f32]]) {
        self.aux.push(timestamp, planes);
    }

    pub fn disconnect_aux(&self) {
        self.aux.clear();
    }

    fn filter_direct(
        &mut self,
        timestamp: u64,
        planes: &[&[f32]],
        aux_enabled: bool,
        mut process: impl FnMut(&mut [Vec<f32>], Option<&[Vec<f32>]>),
    ) -> Option<Packet<'_>> {
        let frames = planes.first()?.len();
        let channels = self.main_block.len();
        if planes.len() != channels || planes.iter().any(|plane| plane.len() != frames) {
            return None;
        }
        self.last_timestamp = timestamp;
        let stride = frames.next_multiple_of(ALIGN_SAMPLES);
        let samples = stride * channels;
        self.packet.resize(samples + ALIGN_SAMPLES - 1, 0.0);
        let base_offset = self.packet.as_ptr().align_offset(AUDIO_ALIGNMENT);
        let max_frames = self.block_frames;

        let mut done = 0;
        while done < frames {
            let chunk = (frames - done).min(max_frames);
            for (src, dst) in planes.iter().zip(&mut self.main_block) {
                dst.resize(chunk, 0.0);
                dst.copy_from_slice(&src[done..done + chunk]);
            }
            if aux_enabled {
                self.reader
                    .take_block(&self.aux, &mut self.aux_block, chunk);
            }
            process(
                &mut self.main_block,
                aux_enabled.then_some(self.aux_block.as_slice()),
            );
            let out_slice = &mut self.packet[base_offset..base_offset + samples];
            for (ch, src) in self.main_block.iter().enumerate() {
                let start = ch * stride + done;
                out_slice[start..start + chunk].copy_from_slice(&src[..chunk]);
            }
            done += chunk;
        }

        let packet = &mut self.packet[base_offset..base_offset + samples];
        Some(Packet {
            frames,
            timestamp: timestamp.wrapping_sub(self.latency),
            stride,
            samples: packet,
        })
    }

    pub fn filter(
        &mut self,
        timestamp: u64,
        planes: &[&[f32]],
        aux_enabled: bool,
        mut process: impl FnMut(&mut [Vec<f32>], Option<&[Vec<f32>]>),
    ) -> Option<Packet<'_>> {
        if self.direct {
            return self.filter_direct(timestamp, planes, aux_enabled, process);
        }
        let frames = planes.first()?.len();
        if planes.len() != self.input.len() || planes.iter().any(|plane| plane.len() != frames) {
            return None;
        }
        if discontinuous(self.last_timestamp, timestamp) {
            clear_planes(&mut self.input);
            clear_planes(&mut self.output);
            self.pending.clear();
        }
        self.last_timestamp = timestamp;

        // Fast path: when queues are empty and the incoming packet already
        // matches `block_frames`, bypass the input/output VecDeques completely
        // (eliminates 4 of 6 per-sample copies with identical output).
        if frames == self.block_frames
            && self.input[0].is_empty()
            && self.output[0].is_empty()
            && self.pending.is_empty()
        {
            for (src, dst) in planes.iter().zip(&mut self.main_block) {
                dst.resize(frames, 0.0);
                dst.copy_from_slice(src);
            }
            if aux_enabled {
                self.reader
                    .take_block(&self.aux, &mut self.aux_block, frames);
            }
            process(
                &mut self.main_block,
                aux_enabled.then_some(self.aux_block.as_slice()),
            );
            let channels = self.output.len();
            let stride = frames.next_multiple_of(ALIGN_SAMPLES);
            let samples = stride * channels;
            self.packet.resize(samples + ALIGN_SAMPLES - 1, 0.0);
            let offset = self.packet.as_ptr().align_offset(AUDIO_ALIGNMENT);
            let packet = &mut self.packet[offset..offset + samples];
            if stride > 0 {
                for (src, plane) in self.main_block.iter().zip(packet.chunks_exact_mut(stride)) {
                    plane[..frames].copy_from_slice(&src[..frames]);
                }
            }
            return Some(Packet {
                frames,
                timestamp: timestamp.wrapping_sub(self.latency),
                stride,
                samples: packet,
            });
        }

        self.pending.push_back((frames, timestamp));
        append(&mut self.input, planes);

        while self.input[0].len() >= self.block_frames {
            let block_frames = self.block_frames;
            for (src, dst) in self.input.iter_mut().zip(&mut self.main_block) {
                dst.resize(block_frames, 0.0);
                drain_into_slice(src, dst);
            }
            if aux_enabled {
                self.reader
                    .take_block(&self.aux, &mut self.aux_block, block_frames);
            }
            process(
                &mut self.main_block,
                aux_enabled.then_some(self.aux_block.as_slice()),
            );
            for (dst, src) in self.output.iter_mut().zip(&self.main_block) {
                dst.extend(src);
            }
        }

        let &(frames, timestamp) = self.pending.front()?;
        if self.output[0].len() < frames {
            return None;
        }
        self.pending.pop_front();
        let channels = self.output.len();
        let (stride, packet) = alloc_aligned_packet(&mut self.packet, frames, channels);
        if stride > 0 {
            for (src, plane) in self.output.iter_mut().zip(packet.chunks_exact_mut(stride)) {
                drain_into_slice(src, &mut plane[..frames]);
            }
        }
        Some(Packet {
            frames,
            timestamp: timestamp.wrapping_sub(self.latency),
            stride,
            samples: packet,
        })
    }
}

fn alloc_aligned_packet(
    storage: &mut Vec<f32>,
    frames: usize,
    channels: usize,
) -> (usize, &mut [f32]) {
    let stride = frames.next_multiple_of(ALIGN_SAMPLES);
    let samples = stride * channels;
    // A Vec<f32> only promises f32 alignment. Reserve space to align
    // the actual OBS-visible slice, including after buffer growth.
    storage.resize(samples + ALIGN_SAMPLES - 1, 0.0);
    let offset = storage.as_ptr().align_offset(AUDIO_ALIGNMENT);
    (stride, &mut storage[offset..offset + samples])
}

fn drain_into_slice(src: &mut VecDeque<f32>, dst: &mut [f32]) {
    let n = dst.len();
    let (front, back) = src.as_slices();
    let first = front.len().min(n);
    dst[..first].copy_from_slice(&front[..first]);
    if first < n {
        dst[first..].copy_from_slice(&back[..n - first]);
    }
    drop(src.drain(..n));
}

fn discontinuous(last: u64, next: u64) -> bool {
    last != 0 && last.abs_diff(next) > DISCONTINUITY_NS
}

fn append(destination: &mut [VecDeque<f32>], source: &[&[f32]]) {
    for (to, from) in destination.iter_mut().zip(source) {
        to.extend(*from);
    }
}

fn clear_planes(planes: &mut [VecDeque<f32>]) {
    planes.iter_mut().for_each(VecDeque::clear);
}
