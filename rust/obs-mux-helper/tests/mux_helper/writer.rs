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
