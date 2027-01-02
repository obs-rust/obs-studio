//! The limits of an HLS stream's uploads, and which losses are an error
//! (#8322).

use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;

use obs_mux_helper::host::Log;
use obs_mux_helper::uploads::{Limits, Uploads};

use super::stand_in::StandIn;

const PART: &str = "Couldn't upload a part of the stream: ";
const END: &str = "Couldn't upload the end of the stream: ";

fn uploads(host: &StandIn, each: u64, end: u64) -> Uploads {
    let limits = Limits {
        each: Duration::from_millis(each),
        end: Duration::from_millis(end),
    };
    Uploads::new(Arc::clone(&host.messages) as Arc<dyn Log>, limits)
}

/// The time `uploads` gives the next file, `None` when it is not sent.
fn given(uploads: &Uploads) -> Option<Duration> {
    let given = Cell::new(None);
    uploads.put(|limit| {
        given.set(Some(limit));
        Ok(())
    });
    given.get()
}

fn lose(uploads: &Uploads, reason: &str) {
    uploads.put(|_| Err(reason.into()));
}

#[test]
fn the_limits_are_15_seconds() {
    let limit = Duration::from_secs(15);
    let expected = Limits {
        each: limit,
        end: limit,
    };
    assert_eq!(Limits::default(), expected);
}

#[test]
fn the_end_of_the_stream_has_one_limit_for_all_files() {
    let host = StandIn::default();
    let stream = uploads(&host, 60_000, 90_000);
    let each = Duration::from_secs(60);
    for _ in 0..3 {
        assert_eq!(given(&stream), Some(each), "before the end");
    }
    stream.end();
    assert_eq!(given(&stream), Some(each), "90 s are left");

    let stream = uploads(&host, 60_000, 30_000);
    stream.end();
    let first = given(&stream).unwrap();
    assert!(first <= Duration::from_secs(30), "{first:?}");
    std::thread::sleep(Duration::from_millis(2));
    assert!(given(&stream).unwrap() < first, "the limit starts again");
    assert!(stream.end_arrived());
    assert_eq!(host.errors(), "");
}

#[test]
fn nothing_is_sent_without_time_left() {
    let host = StandIn::default();
    let stream = uploads(&host, 60_000, 0);
    stream.end();
    assert_eq!(given(&stream), None);
    assert!(!stream.end_arrived());
    assert_eq!(host.errors(), format!("{END}no time left\n"));
}

#[test]
fn only_a_loss_at_the_end_is_an_error() {
    let host = StandIn::default();
    let stream = uploads(&host, 1000, 1000);
    lose(&stream, "first");
    lose(&stream, "second");
    assert!(stream.end_arrived(), "the stream goes on");
    assert!(given(&stream).is_some());
    lose(&stream, "third");
    // One message for each series.
    let parts = format!("{PART}first\n{PART}third\n");
    assert_eq!(host.errors(), parts);

    stream.end();
    assert!(stream.end_arrived());
    lose(&stream, "segment");
    lose(&stream, "playlist");
    assert!(given(&stream).is_some());
    assert!(!stream.end_arrived(), "a later file does not replace it");
    assert_eq!(host.errors(), format!("{parts}{END}segment\n"));
}

#[test]
fn a_panic_is_a_lost_file() {
    let host = StandIn::default();
    let stream = uploads(&host, 1000, 1000);
    stream.end();
    stream.put(|_| panic!("planted"));
    assert!(!stream.end_arrived());
    let expected = format!("{END}internal error in the muxer\n");
    assert_eq!(host.errors(), expected);
}
