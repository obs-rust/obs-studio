//! Tier 1 tests for `obs_output::audio_encoder_worker` (Refs #6559, Refs #6569):
//! - RT producer returns immediately without blocking on a slow encoder consumer;
//! - 4 multi-track workers overlap concurrently in parallel rather than serially;
//! - Bounded SPSC ring drops cleanly on overflow with zero unbounded growth and
//!   recovers as soon as the consumer drains; the consumer gets silence for
//!   what was dropped, so that later audio keeps its position (#8173);
//! - Exact FIFO planar payload, timestamp, frame count, and null-plane parity;
//! - Graceful `StopMode::Drain` encodes every already-enqueued packet before join;
//! - `StopMode::Abort` skips remaining queued packets and handles self-stop
//!   from inside the worker callback without deadlocking;
//! - 100 rapid start/enqueue/stop cycles leak zero threads.

use obs_output::audio_encoder_worker::{
    AudioEncoderWorker, DEFAULT_RING_CAPACITY, EnqueueResult, StopMode,
};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

struct Gate {
    open: Mutex<bool>,
    cv: Condvar,
}

impl Gate {
    fn new() -> Self {
        Self {
            open: Mutex::new(false),
            cv: Condvar::new(),
        }
    }

    fn wait_timeout(&self, timeout: Duration) -> bool {
        let guard = self.open.lock().expect("gate lock");
        let (guard, _) = self
            .cv
            .wait_timeout_while(guard, timeout, |open| !*open)
            .expect("gate wait");
        *guard
    }

    fn signal(&self) {
        let mut guard = self.open.lock().expect("gate lock");
        *guard = true;
        self.cv.notify_all();
    }
}

#[test]
fn rt_enqueue_is_decoupled_from_slow_consumer() {
    let entered = Arc::new(Gate::new());
    let release = Arc::new(Gate::new());
    let consumer_tid = Arc::new(Mutex::new(None::<ThreadId>));

    let entered_c = Arc::clone(&entered);
    let release_c = Arc::clone(&release);
    let tid_c = Arc::clone(&consumer_tid);

    let worker = AudioEncoderWorker::spawn(DEFAULT_RING_CAPACITY, move |_pkt| {
        *tid_c.lock().expect("tid lock") = Some(thread::current().id());
        entered_c.signal();
        let _ = release_c.wait_timeout(Duration::from_millis(200));
    })
    .expect("spawn worker");

    let producer_tid = thread::current().id();
    assert_ne!(
        worker.worker_thread_id(),
        producer_tid,
        "worker must run on its own thread, not the RT producer thread"
    );

    let plane0 = [0x11u8; 4096];
    let plane1 = [0x22u8; 4096];
    let start = Instant::now();
    let res = worker.enqueue(2, 4096, 1024, 1_000_000, &[Some(&plane0), Some(&plane1)]);
    let elapsed = start.elapsed();

    assert_eq!(res, EnqueueResult::Enqueued);
    assert!(
        elapsed < Duration::from_millis(50),
        "RT enqueue blocked for {elapsed:?} waiting on a 200 ms consumer"
    );

    // Wait for consumer to enter, then release it cleanly.
    assert!(
        entered.wait_timeout(Duration::from_secs(2)),
        "worker did not pick up enqueued packet"
    );
    release.signal();
    let pending = worker.stop_and_join(StopMode::Drain);
    assert!(pending.is_none());

    let seen_tid = consumer_tid
        .lock()
        .expect("tid lock")
        .expect("consumer ran");
    assert_ne!(seen_tid, producer_tid);
    assert_eq!(worker.processed_packets(), 1);
}

#[test]
fn multi_track_workers_overlap_in_parallel() {
    const TRACKS: usize = 4;
    let barrier = Arc::new(Barrier::new(TRACKS));
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak_in_flight = Arc::new(AtomicUsize::new(0));
    let completed = Arc::new(AtomicUsize::new(0));

    let mut workers = Vec::with_capacity(TRACKS);
    for _ in 0..TRACKS {
        let barrier_c = Arc::clone(&barrier);
        let in_flight_c = Arc::clone(&in_flight);
        let peak_c = Arc::clone(&peak_in_flight);
        let completed_c = Arc::clone(&completed);

        let w = AudioEncoderWorker::spawn(DEFAULT_RING_CAPACITY, move |_pkt| {
            let cur = in_flight_c.fetch_add(1, Ordering::AcqRel) + 1;
            peak_c.fetch_max(cur, Ordering::AcqRel);
            // Only unblocks when ALL 4 workers are inside the encode callback
            // simultaneously — impossible under serial execution.
            barrier_c.wait();
            in_flight_c.fetch_sub(1, Ordering::AcqRel);
            completed_c.fetch_add(1, Ordering::AcqRel);
        })
        .expect("spawn track worker");
        workers.push(w);
    }

    // Distinct worker threads.
    let producer_tid = thread::current().id();
    for (i, wi) in workers.iter().enumerate() {
        assert_ne!(wi.worker_thread_id(), producer_tid);
        for wj in &workers[i + 1..] {
            assert_ne!(wi.worker_thread_id(), wj.worker_thread_id());
        }
    }

    let plane = [0x5Au8; 4096];
    let dispatch_start = Instant::now();
    for w in &workers {
        assert_eq!(
            w.enqueue(2, 4096, 1024, 42_000_000, &[Some(&plane), Some(&plane)]),
            EnqueueResult::Enqueued
        );
    }
    let dispatch_elapsed = dispatch_start.elapsed();
    assert!(
        dispatch_elapsed < Duration::from_millis(50),
        "dispatching 4 tracks took {dispatch_elapsed:?}"
    );

    for w in &workers {
        assert!(w.stop_and_join(StopMode::Drain).is_none());
    }

    assert_eq!(peak_in_flight.load(Ordering::Acquire), TRACKS);
    assert_eq!(completed.load(Ordering::Acquire), TRACKS);
}

#[test]
fn ring_overflow_drops_without_blocking_and_recovers() {
    let entered = Arc::new(Gate::new());
    let release = Arc::new(Gate::new());
    let received_ts = Arc::new(Mutex::new(Vec::<u64>::new()));

    let entered_c = Arc::clone(&entered);
    let release_c = Arc::clone(&release);
    let ts_c = Arc::clone(&received_ts);

    // Small capacity (4 slots) to exercise deterministic overflow.
    let worker = AudioEncoderWorker::spawn(4, move |pkt| {
        ts_c.lock().expect("ts lock").push(pkt.timestamp);
        if pkt.timestamp == 0 {
            entered_c.signal();
            let _ = release_c.wait_timeout(Duration::from_secs(2));
        }
    })
    .expect("spawn bounded worker");

    let plane = [0x33u8; 64];
    // Packet 0 wakes consumer and parks it inside callback.
    assert_eq!(
        worker.enqueue(1, 64, 16, 0, &[Some(&plane)]),
        EnqueueResult::Enqueued
    );
    assert!(entered.wait_timeout(Duration::from_secs(2)));

    // Push 8 more packets while consumer is parked: 4 fit in the ring, 4 drop.
    let mut enqueued_extra = 0usize;
    let mut dropped_extra = 0usize;
    for i in 1..=8u64 {
        match worker.enqueue(1, 64, 16, i, &[Some(&plane)]) {
            EnqueueResult::Enqueued => enqueued_extra += 1,
            EnqueueResult::Full => dropped_extra += 1,
            EnqueueResult::Stopped => panic!("unexpected Stopped"),
        }
    }

    assert_eq!(
        enqueued_extra, 4,
        "expected exactly ring capacity (4) queued"
    );
    assert_eq!(
        dropped_extra, 4,
        "expected remaining 4 packets dropped cleanly"
    );
    assert_eq!(worker.dropped_packets(), 4);

    release.signal();
    assert!(worker.stop_and_join(StopMode::Drain).is_none());

    // 5 to 8 are the silence for the dropped packets.
    let seen = received_ts.lock().expect("ts lock").clone();
    assert_eq!(seen, vec![0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(worker.enqueued_packets(), 5);
    assert_eq!(worker.processed_packets(), 5);
}

const FRAMES: u32 = 1024;
const PLANE_BYTES: usize = FRAMES as usize * 4;

/// What a consumer saw of one packet: its time, frames, and the first byte of
/// both planes when all bytes of a plane are the same.
type Seen = (u64, u32, [Option<u8>; 2]);

/// A worker with 4 slots whose consumer waits inside packet 0 until `release`.
fn stalled_worker(
    on_packet: impl Fn(&Seen) + Send + 'static,
) -> (Arc<AudioEncoderWorker>, Arc<Gate>, Arc<Mutex<Vec<Seen>>>) {
    let entered = Arc::new(Gate::new());
    let release = Arc::new(Gate::new());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (entered_c, release_c, seen_c) = (
        Arc::clone(&entered),
        Arc::clone(&release),
        Arc::clone(&seen),
    );
    let worker = AudioEncoderWorker::spawn(4, move |pkt| {
        let plane = |index| {
            let bytes = pkt.plane_bytes(index)?;
            let first = *bytes.first()?;
            bytes.iter().all(|&byte| byte == first).then_some(first)
        };
        let packet: Seen = (pkt.timestamp, pkt.frames, [plane(0), plane(1)]);
        seen_c.lock().expect("seen lock").push(packet);
        if packet.0 == 0 {
            entered_c.signal();
            let _ = release_c.wait_timeout(Duration::from_secs(5));
        }
        on_packet(&packet);
    })
    .expect("spawn stalled worker");
    let worker = Arc::new(worker);
    send(&worker, 0);
    assert!(entered.wait_timeout(Duration::from_secs(5)));
    (worker, release, seen)
}

/// Packet `index`: 1024 stereo frames of the byte `index + 1`, at a time that
/// is rounded as libobs does at 48 kHz.
fn send(worker: &AudioEncoderWorker, index: u64) -> EnqueueResult {
    let byte = u8::try_from(index + 1).expect("small index");
    let plane = vec![byte; PLANE_BYTES];
    worker.enqueue(
        2,
        PLANE_BYTES,
        FRAMES,
        time_of(index),
        &[Some(&plane), Some(&plane)],
    )
}

fn time_of(index: u64) -> u64 {
    index * u64::from(FRAMES) * 1_000_000_000 / 48_000
}

fn sound(index: u64) -> Seen {
    let byte = Some(u8::try_from(index + 1).expect("small index"));
    (time_of(index), FRAMES, [byte; 2])
}

/// The times of silence are computed, so they may be 1 ns off.
fn assert_silence(got: &Seen, index: u64) {
    assert!(got.0.abs_diff(time_of(index)) <= 1, "{got:?} for {index}");
    assert_eq!((got.1, got.2), (FRAMES, [Some(0); 2]), "packet {index}");
}

#[test]
fn audio_after_an_overflow_keeps_its_position() {
    let (worker, release, seen) = stalled_worker(|_| ());
    for index in 1..=4 {
        assert_eq!(send(&worker, index), EnqueueResult::Enqueued);
    }
    for index in 5..=11 {
        assert_eq!(send(&worker, index), EnqueueResult::Full);
    }
    release.signal();
    let deadline = Instant::now() + Duration::from_secs(5);
    while worker.processed_packets() < 5 {
        assert!(Instant::now() < deadline, "the worker did not catch up");
        thread::sleep(Duration::from_millis(1));
    }
    for index in 12..=14 {
        assert_eq!(send(&worker, index), EnqueueResult::Enqueued);
    }
    assert!(worker.stop_and_join(StopMode::Drain).is_none());

    let seen = seen.lock().expect("seen lock");
    assert_eq!(seen.len(), 15, "{seen:?}");
    for (index, got) in (0u64..).zip(seen.iter()) {
        if (5..=11).contains(&index) {
            assert_silence(got, index);
        } else {
            assert_eq!(*got, sound(index));
        }
    }
    assert_eq!(worker.dropped_packets(), 7);
    assert_eq!(worker.processed_packets(), 8);
}

/// Two overflows are two gaps, each at its own place.
#[test]
fn every_overflow_gets_its_own_silence() {
    let (worker, release, seen) = stalled_worker(|_| ());
    for index in 1..=5 {
        send(&worker, index);
    }
    release.signal();
    let deadline = Instant::now() + Duration::from_secs(5);
    while worker.processed_packets() < 5 {
        assert!(Instant::now() < deadline, "the worker did not catch up");
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(send(&worker, 6), EnqueueResult::Enqueued);
    assert!(worker.stop_and_join(StopMode::Drain).is_none());

    let seen = seen.lock().expect("seen lock");
    assert_eq!(seen.len(), 7, "{seen:?}");
    assert_silence(&seen[5], 5);
    assert_eq!(seen[6], sound(6));
}

/// An encoder that fails in the silence stops the worker from inside: nothing
/// after that may reach it.
#[test]
fn a_stop_in_the_silence_ends_it() {
    let slot: Arc<Mutex<Option<Arc<AudioEncoderWorker>>>> = Arc::new(Mutex::new(None));
    let slot_c = Arc::clone(&slot);
    let (worker, release, seen) = stalled_worker(move |packet| {
        if packet.2 == [Some(0); 2]
            && let Some(worker) = slot_c.lock().expect("slot lock").as_ref()
        {
            worker.signal_stop(StopMode::Abort);
        }
    });
    *slot.lock().expect("slot lock") = Some(Arc::clone(&worker));
    for index in 1..=8 {
        send(&worker, index);
    }
    release.signal();
    assert!(worker.stop_and_join(StopMode::Drain).is_none());
    slot.lock().expect("slot lock").take();

    let seen = seen.lock().expect("seen lock");
    assert_eq!(seen.len(), 6, "{seen:?}");
    assert_silence(&seen[5], 5);
}

#[test]
fn fifo_planar_payload_timestamps_and_null_planes_match_exact() {
    let seen = Arc::new(Mutex::new(Vec::<(
        u64,
        u32,
        usize,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
    )>::new()));
    let seen_c = Arc::clone(&seen);

    let worker = AudioEncoderWorker::spawn(16, move |pkt| {
        seen_c.lock().expect("seen lock").push((
            pkt.timestamp,
            pkt.frames,
            pkt.planes,
            pkt.plane_bytes(0).map(<[u8]>::to_vec),
            pkt.plane_bytes(1).map(<[u8]>::to_vec),
            pkt.plane_bytes(2).map(<[u8]>::to_vec),
        ));
    })
    .expect("spawn worker");

    for seq in 0..12u64 {
        let frames = if seq.is_multiple_of(3) {
            0
        } else {
            128 + (seq as u32) * 16
        };
        let bpp = (frames as usize) * 4;
        let p0: Vec<u8> = (0..bpp)
            .map(|i| ((i + seq as usize) & 0xFF) as u8)
            .collect();
        let p2: Vec<u8> = (0..bpp)
            .map(|i| ((i * 3 + seq as usize) & 0xFF) as u8)
            .collect();
        let res = worker.enqueue(
            3,
            bpp,
            frames,
            10_000_000 + seq * 21_333_333,
            &[Some(&p0), None, Some(&p2)],
        );
        assert_eq!(res, EnqueueResult::Enqueued);
    }

    assert!(worker.stop_and_join(StopMode::Drain).is_none());

    let got = seen.lock().expect("seen lock");
    assert_eq!(got.len(), 12);
    for (seq, entry) in got.iter().enumerate() {
        let seq_u64 = seq as u64;
        let frames = if seq_u64.is_multiple_of(3) {
            0
        } else {
            128 + (seq_u64 as u32) * 16
        };
        let bpp = (frames as usize) * 4;
        let expected_p0: Vec<u8> = (0..bpp).map(|i| ((i + seq) & 0xFF) as u8).collect();
        let expected_p2: Vec<u8> = (0..bpp).map(|i| ((i * 3 + seq) & 0xFF) as u8).collect();

        assert_eq!(entry.0, 10_000_000 + seq_u64 * 21_333_333);
        assert_eq!(entry.1, frames);
        assert_eq!(entry.2, 3);
        assert_eq!(entry.3.as_deref(), Some(expected_p0.as_slice()));
        assert_eq!(entry.4, None);
        assert_eq!(entry.5.as_deref(), Some(expected_p2.as_slice()));
    }
}

#[test]
fn abort_skips_queued_packets_and_supports_self_stop_without_deadlock() {
    let entered = Arc::new(Gate::new());
    let release = Arc::new(Gate::new());
    let processed = Arc::new(AtomicUsize::new(0));
    let worker_slot: Arc<Mutex<Option<Arc<AudioEncoderWorker>>>> = Arc::new(Mutex::new(None));
    let pending_handle = Arc::new(Mutex::new(None));
    let self_stopped = Arc::new(AtomicBool::new(false));

    let entered_c = Arc::clone(&entered);
    let release_c = Arc::clone(&release);
    let processed_c = Arc::clone(&processed);
    let slot_c = Arc::clone(&worker_slot);
    let pending_c = Arc::clone(&pending_handle);
    let self_stopped_c = Arc::clone(&self_stopped);

    let worker = Arc::new(
        AudioEncoderWorker::spawn(16, move |pkt| {
            processed_c.fetch_add(1, Ordering::AcqRel);
            if pkt.timestamp == 1 {
                entered_c.signal();
                let _ = release_c.wait_timeout(Duration::from_secs(2));
                // Simulate full_stop() -> remove_connection() on the worker thread itself!
                let maybe_w = slot_c.lock().expect("slot lock").clone();
                if let Some(w) = maybe_w {
                    assert!(w.is_current_thread());
                    let handle = w.stop_and_join(StopMode::Abort);
                    *pending_c.lock().expect("pending lock") = handle;
                    self_stopped_c.store(true, Ordering::Release);
                }
            }
        })
        .expect("spawn worker"),
    );
    *worker_slot.lock().expect("slot lock") = Some(Arc::clone(&worker));

    let plane = [0x77u8; 64];
    assert_eq!(
        worker.enqueue(1, 64, 16, 1, &[Some(&plane)]),
        EnqueueResult::Enqueued
    );
    assert!(entered.wait_timeout(Duration::from_secs(2)));

    // Queue 5 more packets while packet 1 is running; Abort must skip them.
    for ts in 2..=6u64 {
        assert_eq!(
            worker.enqueue(1, 64, 16, ts, &[Some(&plane)]),
            EnqueueResult::Enqueued
        );
    }

    release.signal();

    // Wait for self-stop to finish and reap the deferred JoinHandle on this thread.
    let deadline = Instant::now() + Duration::from_secs(2);
    while !self_stopped.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "self-stop timed out");
        thread::sleep(Duration::from_millis(1));
    }

    let deferred = pending_handle.lock().expect("pending lock").take();
    assert!(
        deferred.is_some(),
        "self-stop on worker thread must return deferred JoinHandle instead of self-joining"
    );
    deferred
        .expect("deferred handle")
        .join()
        .expect("reap worker");

    assert_eq!(processed.load(Ordering::Acquire), 1);
    assert_eq!(
        worker.enqueue(1, 64, 16, 99, &[Some(&plane)]),
        EnqueueResult::Stopped
    );
}

#[test]
fn restart_stress_100_cycles() {
    let plane = [0xABu8; 512];
    for cycle in 0..100u64 {
        let count = Arc::new(AtomicUsize::new(0));
        let count_c = Arc::clone(&count);
        let worker = AudioEncoderWorker::spawn(8, move |_pkt| {
            count_c.fetch_add(1, Ordering::Relaxed);
        })
        .expect("spawn stress worker");
        assert_ne!(worker.worker_thread_id(), thread::current().id());

        for i in 0..3u64 {
            assert_eq!(
                worker.enqueue(2, 512, 128, cycle * 10 + i, &[Some(&plane), Some(&plane)]),
                EnqueueResult::Enqueued
            );
        }
        assert!(worker.stop_and_join(StopMode::Drain).is_none());
        assert_eq!(count.load(Ordering::Acquire), 3);
    }
}
