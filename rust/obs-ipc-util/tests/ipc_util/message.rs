//! Tier 1: one pipe message back together from its reads (#7695).

use obs_ipc_util::{MAX_MESSAGE_SIZE, MessageAssembler, READ_SIZE, Step};

/// The message of a finished step, with the byte after it.
fn finished(step: Step<'_>) -> (Vec<u8>, u8) {
    match step {
        Step::Message(message) => {
            let len = message.len();
            // SAFETY: push documents one NUL after the slice, inside its buffer.
            let after = unsafe { *message.as_mut_ptr().add(len) };
            (message.to_vec(), after)
        }
        other => panic!("expected a message, got {other:?}"),
    }
}

#[test]
fn a_message_in_one_read_is_handed_out_with_a_nul_after_it() {
    let mut assembler = MessageAssembler::new();
    assert_eq!(
        finished(assembler.push(b"hook loaded\0", true)),
        (b"hook loaded\0".to_vec(), 0)
    );
}

#[test]
fn a_message_without_its_terminator_still_ends_in_a_nul() {
    let mut assembler = MessageAssembler::new();
    assert_eq!(
        finished(assembler.push(b"cut off", true)),
        (b"cut off".to_vec(), 0)
    );
}

#[test]
fn a_message_over_several_reads_is_handed_out_whole() {
    let mut assembler = MessageAssembler::new();
    let message: Vec<u8> = (0..3 * READ_SIZE + 17)
        .map(|i| (i % 251) as u8 + 1)
        .collect();
    let mut chunks = message.chunks(READ_SIZE).peekable();
    while let Some(chunk) = chunks.next() {
        let last = chunks.peek().is_none();
        let step = assembler.push(chunk, last);
        if last {
            assert_eq!(finished(step), (message.clone(), 0));
        } else {
            assert_eq!(step, Step::Pending);
        }
    }
}

#[test]
fn each_message_starts_empty_after_the_one_before() {
    let mut assembler = MessageAssembler::new();
    assert_eq!(
        finished(assembler.push(b"a longer first line\0", true)).0,
        b"a longer first line\0"
    );
    assert_eq!(finished(assembler.push(b"two\0", true)).0, b"two\0");
    assert_eq!(assembler.push(b"thr", false), Step::Pending);
    assert_eq!(finished(assembler.push(b"ee\0", true)).0, b"three\0");
}

#[test]
fn a_message_at_the_limit_is_kept() {
    let mut assembler = MessageAssembler::new();
    let message = vec![b'x'; MAX_MESSAGE_SIZE];
    for chunk in message
        .chunks(READ_SIZE)
        .take(MAX_MESSAGE_SIZE / READ_SIZE - 1)
    {
        assert_eq!(assembler.push(chunk, false), Step::Pending);
    }
    let (kept, after) = finished(assembler.push(&message[MAX_MESSAGE_SIZE - READ_SIZE..], true));
    assert_eq!((kept.len(), after), (MAX_MESSAGE_SIZE, 0));
}

#[test]
fn a_message_over_the_limit_is_dropped_and_the_next_one_is_kept() {
    let mut assembler = MessageAssembler::new();
    let chunk = [b'y'; READ_SIZE];
    for _ in 0..MAX_MESSAGE_SIZE / READ_SIZE {
        assert_eq!(assembler.push(&chunk, false), Step::Pending);
    }
    assert_eq!(assembler.push(b"one byte too many", true), Step::Dropped);
    assert_eq!(
        finished(assembler.push(b"after\0", true)),
        (b"after\0".to_vec(), 0)
    );
}

#[test]
fn a_dropped_message_keeps_no_memory() {
    let mut assembler = MessageAssembler::new();
    for _ in 0..(2 * MAX_MESSAGE_SIZE) / READ_SIZE {
        assert_eq!(assembler.push(&[b'z'; READ_SIZE], false), Step::Pending);
    }
    assert_eq!(assembler.push(b"", true), Step::Dropped);
    assert_eq!(finished(assembler.push(b"", true)), (Vec::new(), 0));
}
