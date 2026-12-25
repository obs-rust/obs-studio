use obs_mux_helper::host::Host;
use obs_mux_helper::writer::Writer;

use super::stand_in::{Fault, StandIn};

fn start(host: &StandIn) -> Option<Writer> {
    let file = host.create(c"out.mkv").unwrap();
    Writer::start(host, file, b"out.mkv".to_vec())
}

#[test]
fn the_file_is_complete_and_closed_after_finish() {
    let host = StandIn::default();
    let mut writer = start(&host).unwrap();
    assert!(writer.queue().write(b"size=???? data"));
    assert_eq!(writer.queue().seek(5, 0), Some(5));
    assert!(writer.queue().write(b"0014"));
    writer.finish();
    writer.finish();
    assert_eq!(host.disk(0).text(), "size=0014 data");
    assert!(!writer.queue().panicked());
    drop(writer);
    host.assert_nothing_left();
}

/// `movflags=faststart` reads the file back while it is still open (#7970).
/// Even the small writes that wait to be joined are in it then.
#[test]
fn a_sync_puts_everything_in_the_file() {
    let host = StandIn::default();
    let mut writer = start(&host).unwrap();
    let mut expected = String::new();
    for part in ["one ", "two ", "three"] {
        assert!(writer.queue().write(part.as_bytes()));
        expected.push_str(part);
        assert!(writer.queue().sync());
        assert_eq!(host.disk(0).text(), expected);
        assert_eq!(host.disk(0).flushed(), expected.len(), "still in memory");
    }
    // With nothing new, and with a write elsewhere.
    assert!(writer.queue().sync());
    assert_eq!(writer.queue().seek(0, 0), Some(0));
    assert!(writer.queue().write(b"ONE"));
    assert!(writer.queue().sync());
    assert_eq!(host.disk(0).text(), "ONE two three");
    writer.finish();
    host.assert_nothing_left();
}

/// A muxer that waits for a writer which cannot write goes on, with an error.
#[test]
fn a_sync_fails_with_the_writer() {
    for fault in [Fault::Disk(0), Fault::PanicInDisk(0), Fault::Flush] {
        let host = StandIn::with(fault);
        let mut writer = start(&host).unwrap();
        writer.queue().write(b"data");
        assert!(!writer.queue().sync(), "{fault:?}");
        assert!(!writer.queue().sync(), "{fault:?}");
        writer.finish();
        host.assert_nothing_left();
    }
}

/// Retired C case `test_writer_event_init_failure` (#2164): the writer cannot
/// start, nothing runs, and the file is closed.
#[test]
fn a_writer_that_cannot_start_closes_the_file() {
    let host = StandIn::with(Fault::SpawnFails);
    assert!(start(&host).is_none());
    host.assert_nothing_left();
}

#[test]
fn a_disk_error_is_reported_and_stops_the_muxer() {
    let host = StandIn::with(Fault::Disk(1));
    let mut writer = start(&host).unwrap();
    let block = [b'x'; 70_000];
    while writer.queue().write(&block) {
        std::thread::yield_now();
    }
    writer.finish();
    assert_eq!(
        host.errors(),
        "Error writing to 'out.mkv', No space left on device\n"
    );
    assert!(!writer.queue().panicked());
    host.assert_nothing_left();
}

#[test]
fn a_panic_in_the_writer_is_an_error_and_closes_the_file() {
    let host = StandIn::with(Fault::PanicInDisk(0));
    let mut writer = start(&host).unwrap();
    let block = [b'x'; 70_000];
    while writer.queue().write(&block) {
        std::thread::yield_now();
    }
    writer.finish();
    assert!(writer.queue().panicked());
    host.assert_nothing_left();
}
