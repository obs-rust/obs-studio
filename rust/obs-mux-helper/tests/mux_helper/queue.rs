use std::sync::Arc;
use std::thread;
use std::time::Duration;

use obs_mux_helper::queue::{Batch, CHUNK, Queue, Step};
use proptest::prelude::*;

const SET: i32 = 0;
const CUR: i32 = 1;
const END: i32 = 2;
const SIZE: i32 = 0x10000;
const FORCE: i32 = 0x20000;

/// Retired C case `test_seek_reports_position` (split from #1464).
#[test]
fn seek_reports_the_new_position() {
    let queue = Queue::new(1024);
    assert!(queue.write(b"0123456789"));
    assert_eq!(queue.seek(100, SET), Some(100));
    assert_eq!(queue.seek(0, CUR), Some(100));
    assert_eq!(queue.seek(-40, CUR), Some(60));
    assert_eq!(queue.seek(0, CUR), Some(60));
    assert_eq!(queue.seek(5, SET | FORCE), Some(5));
    assert_eq!(queue.seek(0, CUR), Some(5));
}

/// Retired C case `test_seek_rejects_unsupported` (split from #1464).
#[test]
fn seek_rejects_size_end_and_negative_positions() {
    let queue = Queue::new(1024);
    assert!(queue.write(b"0123456789"));
    for (offset, whence) in [(0, SIZE), (0, END), (-11, CUR), (-1, SET), (i64::MAX, CUR)] {
        assert_eq!(queue.seek(offset, whence), None, "{offset} {whence}");
        assert_eq!(queue.seek(0, CUR), Some(10), "the position moved");
    }
}

#[test]
fn nothing_works_after_a_failure() {
    let queue = Queue::new(1024);
    queue.fail();
    assert!(!queue.write(b"x"));
    assert_eq!(queue.seek(0, SET), None);
    assert!(!queue.panicked());
    queue.fail_after_panic();
    assert!(queue.panicked());
}

/// A small write waits for more data until the end of the recording.
#[test]
fn small_writes_are_joined() {
    let queue = Arc::new(Queue::new(1024));
    let reader = Arc::clone(&queue);
    let reader = thread::spawn(move || {
        let mut batch = Batch::new().unwrap();
        assert_eq!(reader.next(&mut batch), Step::Write);
        let first = (batch.offset(), batch.data().to_vec());
        batch.clear();
        (first, reader.next(&mut batch))
    });
    for part in ["abc", "def", "ghi"] {
        assert!(queue.write(part.as_bytes()));
        thread::sleep(Duration::from_millis(5));
    }
    queue.shut_down();
    let (first, more) = reader.join().unwrap();
    assert_eq!(first, (0, b"abcdefghi".to_vec()));
    assert_eq!(more, Step::End);
}

/// A full queue stops FFmpeg until the disk took something, or failed.
#[test]
fn a_full_queue_waits_for_the_writer() {
    for fails in [false, true] {
        let queue = Arc::new(Queue::new(10));
        assert!(queue.write(b"12345678"));
        let producer = Arc::clone(&queue);
        let producer = thread::spawn(move || producer.write(b"abc"));
        thread::sleep(Duration::from_millis(20));
        assert!(!producer.is_finished(), "it did not wait");
        if fails {
            queue.fail();
        } else {
            queue.shut_down();
            assert_eq!(queue.next(&mut Batch::new().unwrap()), Step::Write);
        }
        assert_eq!(producer.join().unwrap(), !fails);
    }
    // Larger than the limit, but nothing would ever make room for it.
    assert!(Queue::new(10).write(&[0; 11]));
}

#[derive(Clone, Debug)]
enum Action {
    Write(Vec<u8>),
    Seek(u16),
}

fn steps() -> impl Strategy<Value = Vec<Action>> {
    let step = prop_oneof![
        4 => (any::<u8>(), prop_oneof![1usize..200, 60_000usize..70_000])
            .prop_map(|(byte, size)| Action::Write(vec![byte; size])),
        1 => any::<u16>().prop_map(Action::Seek),
    ];
    prop::collection::vec(step, 0..60)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Whatever the writes and seeks, the batches rebuild the same file, in
    /// order and at most [`CHUNK`] at a time.
    #[test]
    fn batches_rebuild_the_file(steps in steps()) {
        let queue = Queue::new(usize::MAX);
        let mut expected = Vec::new();
        let mut at = 0;
        let put = |file: &mut Vec<u8>, at: usize, data: &[u8]| {
            let size = file.len().max(at + data.len());
            file.resize(size, 0);
            file[at..at + data.len()].copy_from_slice(data);
        };
        for step in steps {
            match step {
                Action::Write(data) => {
                    prop_assert!(queue.write(&data));
                    put(&mut expected, at, &data);
                    at += data.len();
                }
                Action::Seek(to) => {
                    prop_assert_eq!(queue.seek(to.into(), SET), Some(to.into()));
                    at = to.into();
                }
            }
        }
        queue.shut_down();
        let (mut file, mut batch) = (Vec::new(), Batch::new().unwrap());
        while queue.next(&mut batch) == Step::Write {
            prop_assert!((1..=CHUNK).contains(&batch.data().len()));
            put(&mut file, usize::try_from(batch.offset()).unwrap(), batch.data());
            batch.clear();
        }
        prop_assert!(file == expected);
    }
}
